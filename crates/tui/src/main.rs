//! HEARTH TUI control room.
//!
//! One terminal surface over the local platform runtime: fleet overview,
//! cross-framework registry, runs, one-time approval inbox, policy and sandbox
//! boundaries, traces, and exact cost accounting.

use std::io;
use std::time::Duration;

use clap::Parser;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use hearth_core::{AgentFramework, PolicyDecision, RunId, RunStatus, ToolOutcome, TraceKind};
use hearth_runtime::{Platform, StepOutcome};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

#[derive(Debug, Parser)]
struct Args {
    /// Start with seeded workspaces/agents but no demo run or pending approval.
    #[arg(long)]
    empty: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Screen {
    Fleet,
    Agents,
    Sessions,
    Approvals,
    Policy,
    Sandbox,
    Traces,
    Costs,
}

impl Screen {
    const ALL: [Self; 8] = [
        Self::Fleet,
        Self::Agents,
        Self::Sessions,
        Self::Approvals,
        Self::Policy,
        Self::Sandbox,
        Self::Traces,
        Self::Costs,
    ];

    fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    fn title(self) -> &'static str {
        match self {
            Self::Fleet => "Fleet",
            Self::Agents => "Agents/Registry",
            Self::Sessions => "Sessions/Runs",
            Self::Approvals => "Approvals",
            Self::Policy => "Policy",
            Self::Sandbox => "Sandbox",
            Self::Traces => "Traces",
            Self::Costs => "Costs",
        }
    }

    fn next(self) -> Self {
        let index = self.index();
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn previous(self) -> Self {
        let index = self.index();
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

struct App {
    platform: Platform,
    screen: Screen,
    selected: usize,
    help: bool,
    should_quit: bool,
    status: String,
}

impl App {
    fn new(platform: Platform) -> Self {
        Self {
            platform,
            screen: Screen::Fleet,
            selected: 0,
            help: false,
            should_quit: false,
            status: "Ready. n starts a demo run; a/r decide approvals; ? help".to_owned(),
        }
    }

    fn item_count(&self) -> usize {
        match self.screen {
            Screen::Fleet => self.platform.workspaces.len(),
            Screen::Agents | Screen::Policy | Screen::Sandbox => self.platform.agents.len(),
            Screen::Sessions => self.platform.runs.len(),
            Screen::Approvals => self.platform.approvals.len(),
            Screen::Traces => self.platform.traces.len(),
            Screen::Costs => self.platform.costs.len(),
        }
    }

    fn clamp_selection(&mut self) {
        let count = self.item_count();
        if count == 0 {
            self.selected = 0;
        } else if self.selected >= count {
            self.selected = count - 1;
        }
    }

    fn set_screen(&mut self, screen: Screen) {
        self.screen = screen;
        self.selected = 0;
    }

    fn move_selection(&mut self, delta: isize) {
        let count = self.item_count();
        if count == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected.min(count - 1) as isize;
        let next = (current + delta).clamp(0, count as isize - 1);
        self.selected = next as usize;
    }

    fn selected_agent_index(&self) -> usize {
        if matches!(
            self.screen,
            Screen::Agents | Screen::Policy | Screen::Sandbox
        ) {
            self.selected
        } else {
            self.selected
                .min(self.platform.agents.len().saturating_sub(1))
        }
    }

    fn selected_run(&self) -> Option<RunId> {
        if self.screen == Screen::Sessions {
            self.platform.runs.get(self.selected).map(|r| r.id)
        } else {
            self.platform
                .runs
                .iter()
                .rev()
                .find(|r| r.status.active())
                .map(|r| r.id)
        }
    }

    fn approve_selected(&mut self) {
        let Some(approval) = self.platform.approvals.get(self.selected).map(|a| a.id) else {
            self.status = "No pending approval selected".to_owned();
            return;
        };
        match self.platform.approve(approval) {
            Ok(outcome) => self.status = format!("Approved {approval}: {}", outcome_label(outcome)),
            Err(error) => self.status = format!("Approval failed: {error}"),
        }
    }

    fn reject_selected(&mut self) {
        let Some(approval) = self.platform.approvals.get(self.selected).map(|a| a.id) else {
            self.status = "No pending approval selected".to_owned();
            return;
        };
        match self.platform.reject(approval) {
            Ok(()) => self.status = format!("Rejected {approval}"),
            Err(error) => self.status = format!("Reject failed: {error}"),
        }
    }

    fn start_demo(&mut self) {
        let agent = self
            .platform
            .agents
            .get(self.selected_agent_index())
            .cloned();
        let Some(agent) = agent else {
            self.status = "No agent available".to_owned();
            return;
        };
        let Some(skill) = agent.capabilities.first().map(|c| c.0.clone()) else {
            self.status = "Agent has no capability".to_owned();
            return;
        };
        match self
            .platform
            .start_demo_run(agent.workspace_id, agent.id, &skill)
        {
            Ok(run_id) => {
                let _ = self.platform.step_run(run_id);
                self.set_screen(Screen::Sessions);
                self.selected = self.platform.runs.len().saturating_sub(1);
                self.status = format!("Started run {run_id} for {} ({skill})", agent.name);
            }
            Err(error) => self.status = format!("Start failed: {error}"),
        }
    }

    fn step_selected(&mut self) {
        let Some(run_id) = self.selected_run() else {
            self.status = "No active run to step".to_owned();
            return;
        };
        match self.platform.step_run(run_id) {
            Ok(StepOutcome::Executed(outcome)) => {
                self.status = format!("Stepped {run_id}: {}", outcome_label(outcome));
            }
            Ok(StepOutcome::Waiting(approval)) => {
                self.status = format!("{run_id} is waiting for approval {approval}");
            }
            Ok(StepOutcome::Denied) => self.status = format!("{run_id}: policy denied a tool call"),
            Ok(StepOutcome::Completed) => self.status = format!("{run_id} completed"),
            Ok(StepOutcome::Noop) => {
                self.status = format!("{run_id}: advance the pending approval first")
            }
            Err(error) => self.status = format!("Step failed: {error}"),
        }
    }

    fn cancel_selected(&mut self) {
        let Some(run_id) = self.selected_run() else {
            self.status = "No active run to cancel".to_owned();
            return;
        };
        match self.platform.cancel_run(run_id) {
            Ok(()) => self.status = format!("Cancelled {run_id}"),
            Err(error) => self.status = format!("Cancel failed: {error}"),
        }
    }

    fn handle_key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('x') {
            self.platform.emergency_stop();
            self.status =
                "EMERGENCY STOP latched: active runs stopped, approvals cleared".to_owned();
            return;
        }
        if self.help {
            if matches!(
                key.code,
                KeyCode::Char('?') | KeyCode::Esc | KeyCode::Char('q')
            ) {
                self.help = false;
            }
            return;
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Tab => self.set_screen(self.screen.next()),
            KeyCode::BackTab => self.set_screen(self.screen.previous()),
            KeyCode::Right => self.set_screen(self.screen.next()),
            KeyCode::Left => self.set_screen(self.screen.previous()),
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => {
                self.clamp_selection();
                self.selected = self.item_count().saturating_sub(1);
            }
            KeyCode::Char(character @ '1'..='8') => {
                if let Some(index) = character
                    .to_digit(10)
                    .map(|d| d as usize)
                    .map(|d| d.saturating_sub(1))
                    && let Some(screen) = Screen::ALL.get(index)
                {
                    self.set_screen(*screen);
                }
            }
            KeyCode::Char('n') => self.start_demo(),
            KeyCode::Char('s') | KeyCode::Enter => self.step_selected(),
            KeyCode::Char('a') => self.approve_selected(),
            KeyCode::Char('r') => self.reject_selected(),
            KeyCode::Char('x') => self.cancel_selected(),
            KeyCode::Char('b') => {
                self.platform.resume_after_stop();
                self.status = "Emergency stop cleared".to_owned();
            }
            _ => {}
        }
    }
}

fn outcome_label(outcome: ToolOutcome) -> &'static str {
    match outcome {
        ToolOutcome::Verified(reason) => reason,
        ToolOutcome::Pending(_) => "pending approval",
        ToolOutcome::Denied => "denied",
        ToolOutcome::Rejected => "rejected",
        ToolOutcome::Failed(reason) => reason,
    }
}

fn decision_label(decision: PolicyDecision) -> String {
    format!("{} ({})", decision.label(), decision.rule())
}

fn trace_text(kind: TraceKind) -> String {
    match kind {
        TraceKind::Started => "run started".to_owned(),
        TraceKind::Tool {
            tool,
            decision,
            outcome,
        } => {
            format!(
                "tool {} · {} · {}",
                tool.name(),
                decision_label(decision),
                outcome_label(outcome)
            )
        }
        TraceKind::Approved(id) => format!("approved {id}"),
        TraceKind::Rejected(id) => format!("rejected {id}"),
        TraceKind::Finished(status) => format!("finished {}", status.label()),
    }
}

fn framework_label(framework: AgentFramework) -> &'static str {
    framework.name()
}

fn status_style(status: RunStatus) -> Style {
    let color = match status {
        RunStatus::Running => Color::Cyan,
        RunStatus::AwaitingApproval => Color::Yellow,
        RunStatus::Completed => Color::Green,
        RunStatus::Cancelled | RunStatus::Stopped => Color::Red,
        RunStatus::BudgetExceeded | RunStatus::Failed => Color::Magenta,
    };
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}

fn selected_line(text: String, selected: bool) -> Line<'static> {
    if selected {
        Line::from(vec![Span::styled(
            format!("▸ {text}"),
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )])
    } else {
        Line::from(format!("  {text}"))
    }
}

fn body_lines(app: &App) -> Vec<Line<'static>> {
    let platform = &app.platform;
    match app.screen {
        Screen::Fleet => {
            let mut lines = vec![Line::from(
                "Workspaces · multi-tenant isolation + spend limits",
            )];
            for (index, workspace) in platform.workspaces.iter().enumerate() {
                let agents = platform
                    .agents
                    .iter()
                    .filter(|a| a.workspace_id == workspace.id)
                    .count();
                let active = platform
                    .runs
                    .iter()
                    .filter(|r| r.workspace_id == workspace.id && r.status.active())
                    .count();
                let text = format!(
                    "{} {} · agents {} · active runs {} · spend {}/{}",
                    workspace.id,
                    workspace.name,
                    agents,
                    active,
                    platform.workspace_cost(workspace.id),
                    workspace.max_cost_usd
                );
                lines.push(selected_line(text, index == app.selected));
            }
            lines.push(Line::from(""));
            lines.push(Line::from(format!(
                "Registry cards: {} · total runs: {} · pending approvals: {} · total cost: {}",
                platform.registry.len(),
                platform.runs.len(),
                platform.approvals.len(),
                platform.total_cost()
            )));
            if platform.stopped {
                lines.push(Line::from(Span::styled(
                    "EMERGENCY STOP LATCHED — press b to clear after investigation",
                    Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                )));
            }
            lines
        }
        Screen::Agents => {
            let mut lines = vec![Line::from(
                "Agents + cross-framework registry (discovery by capability/framework)",
            )];
            for (index, agent) in platform.agents.iter().enumerate() {
                let caps = agent
                    .capabilities
                    .iter()
                    .map(|c| c.0.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let text = format!(
                    "{} {} [{}] ws {} · caps: {}",
                    agent.id,
                    agent.name,
                    framework_label(agent.framework),
                    agent.workspace_id,
                    caps
                );
                lines.push(selected_line(text, index == app.selected));
            }
            lines.push(Line::from(""));
            let ads = platform.discover(hearth_core::Discovery {
                capability: Some("ad-copy"),
                framework: None,
            });
            lines.push(Line::from(format!(
                "Discovery demo: capability=ad-copy -> {} cards across frameworks ({})",
                ads.len(),
                ads.iter()
                    .map(|c| framework_label(c.framework))
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
            lines
        }
        Screen::Sessions => {
            let mut lines = vec![Line::from(
                "Sessions / Runs · demo harness, policy, approvals, traces",
            )];
            if platform.runs.is_empty() {
                lines.push(Line::from("  No runs yet. Press n to start a demo run."));
            }
            for (index, run) in platform.runs.iter().enumerate() {
                let agent = platform
                    .agent(run.agent_id)
                    .map_or("?", |a| a.name.as_str());
                let session = platform.session(run.session_id);
                let skill = session.map_or("-", |s| s.skill.0.as_str());
                let text = format!(
                    "{} {} · {} / {} · skill {} · turns {}",
                    run.id,
                    run.status.label(),
                    agent,
                    run.workspace_id,
                    skill,
                    run.turns
                );
                if index == app.selected {
                    lines.push(Line::from(vec![Span::styled(
                        format!("▸ {text}"),
                        Style::default()
                            .fg(Color::Black)
                            .bg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    )]));
                } else {
                    lines.push(Line::from(vec![
                        Span::from("  "),
                        Span::styled(run.status.label().to_owned(), status_style(run.status)),
                        Span::from(format!(
                            " {} · {} / {} · skill {} · turns {}",
                            run.id, agent, run.workspace_id, skill, run.turns
                        )),
                    ]));
                }
            }
            lines
        }
        Screen::Approvals => {
            let mut lines = vec![Line::from(
                "Approval inbox · one-time, bound to exact agent/run/tool/args",
            )];
            if platform.approvals.is_empty() {
                lines.push(Line::from("  No pending approvals."));
            }
            for (index, approval) in platform.approvals.iter().enumerate() {
                let text = format!(
                    "{} run {} · {} · {} · {} for {}",
                    approval.id,
                    approval.run_id,
                    approval.agent_id,
                    approval.tool.name(),
                    decision_label(approval.decision),
                    approval.summary
                );
                lines.push(selected_line(text, index == app.selected));
            }
            lines.push(Line::from(""));
            lines.push(Line::from(
                "a approve · r reject · approval is eligible exactly once",
            ));
            lines
        }
        Screen::Policy => {
            let mut lines = vec![Line::from(
                "Policy engine · default deny, fail closed, per-call rules",
            )];
            lines.push(Line::from("  secret_read -> DENY (credential broker only)"));
            lines.push(Line::from("  unknown tool -> DENY"));
            lines.push(Line::from("  shell -> ASK"));
            lines.push(Line::from(
                "  http_get -> allow only net_allow; otherwise DENY",
            ));
            lines.push(Line::from(
                "  write_file -> ASK inside fs_write; outside/blocked DENY",
            ));
            lines.push(Line::from(""));
            for (index, agent) in platform.agents.iter().enumerate() {
                let text = format!(
                    "{} {} as {} · net_allow: {} · blocked: {}",
                    agent.id,
                    agent.name,
                    agent.framework.name(),
                    agent.sandbox.net_allow.join(", "),
                    agent.sandbox.blocked_paths.join(", ")
                );
                lines.push(selected_line(text, index == app.selected));
            }
            lines
        }
        Screen::Sandbox => {
            let mut lines = vec![Line::from(
                "Sandbox boundaries · per-agent workspace mount + FS/network split",
            )];
            for (index, agent) in platform.agents.iter().enumerate() {
                let text = format!(
                    "{} {} · root {} · read [{}] · write [{}] · block [{}] · net [{}] · {}ms",
                    agent.id,
                    agent.name,
                    agent.sandbox.workspace_root,
                    agent.sandbox.fs_read.join(", "),
                    agent.sandbox.fs_write.join(", "),
                    agent.sandbox.blocked_paths.join(", "),
                    agent.sandbox.net_allow.join(", "),
                    agent.sandbox.timeout_ms
                );
                lines.push(selected_line(text, index == app.selected));
            }
            lines.push(Line::from(""));
            lines.push(Line::from("Defense in depth: sandbox refuses out-of-scope paths/egress even if policy is bypassed."));
            lines
        }
        Screen::Traces => {
            let mut lines = vec![Line::from(
                "Traces · what each agent did, where it was blocked, and why",
            )];
            if platform.traces.is_empty() {
                lines.push(Line::from("  No trace events yet."));
            }
            for (index, trace) in platform.traces.iter().enumerate() {
                let text = format!(
                    "#{} {} {} / {} · turn {} · {}",
                    trace.sequence,
                    trace.run_id,
                    trace.agent_id,
                    trace.workspace_id,
                    trace.turn,
                    trace_text(trace.kind)
                );
                lines.push(selected_line(text, index == app.selected));
            }
            lines
        }
        Screen::Costs => {
            let mut lines = vec![Line::from(
                "Cost ledger · exact fixed-point USD per workspace/agent/run",
            )];
            for workspace in &platform.workspaces {
                let spent = platform.workspace_cost(workspace.id);
                lines.push(Line::from(format!(
                    "{} {} · spent {} / limit {}",
                    workspace.id, workspace.name, spent, workspace.max_cost_usd
                )));
            }
            lines.push(Line::from(""));
            for agent in &platform.agents {
                lines.push(Line::from(format!(
                    "{} {} · {}",
                    agent.id,
                    agent.name,
                    platform.agent_cost(agent.id)
                )));
            }
            lines.push(Line::from(""));
            for (index, cost) in platform.costs.iter().enumerate() {
                let text = format!(
                    "{} turn {} · in {} / out {} tok · {}",
                    cost.run_id, cost.turn, cost.input_tokens, cost.output_tokens, cost.cost_usd
                );
                lines.push(selected_line(text, index == app.selected));
            }
            lines
        }
    }
}

fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let chunks = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(5),
        Constraint::Length(2),
    ])
    .split(area);

    let header = Paragraph::new(Line::from(vec![
        Span::styled(
            " HEARTH ",
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!(
            " Agent Platform Runtime · {} workspaces · {} agents · {} runs · {} approvals · {}",
            app.platform.workspaces.len(),
            app.platform.agents.len(),
            app.platform.runs.len(),
            app.platform.approvals.len(),
            app.platform.total_cost()
        )),
    ]));
    frame.render_widget(header, chunks[0]);

    let tabs: Vec<Span> = Screen::ALL
        .iter()
        .enumerate()
        .flat_map(|(index, screen)| {
            let style = if *screen == app.screen {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::DarkGray)
            };
            vec![
                Span::raw(" "),
                Span::styled(format!("{} {}", index + 1, screen.title()), style),
                Span::raw(" "),
            ]
        })
        .collect();
    let body_chunks =
        Layout::vertical([Constraint::Length(1), Constraint::Min(3)]).split(chunks[1]);
    frame.render_widget(Paragraph::new(Line::from(tabs)), body_chunks[0]);
    let block = Block::bordered().title(format!(" {} ", app.screen.title()));
    let body = Paragraph::new(body_lines(app))
        .block(block)
        .wrap(Wrap { trim: false });
    frame.render_widget(body, body_chunks[1]);

    let footer_text = format!(
        " {} | Tab/1-8 screens · ↑↓ select · n new run · s step · a approve · r reject · x cancel · Ctrl+X e-stop · b resume · ? help · q quit",
        app.status
    );
    frame.render_widget(
        Paragraph::new(footer_text).wrap(Wrap { trim: false }),
        chunks[2],
    );

    if app.help {
        let popup = centered_rect(area, 76, 20);
        frame.render_widget(Clear, popup);
        let help = vec![
            Line::from(Span::styled(
                "HEARTH Control Room — keys",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from("Tab / Shift-Tab / ← → / 1-8 : switch screen"),
            Line::from("↑ ↓ / j k / Home End : move selection"),
            Line::from("n : start demo run on selected agent (or first)"),
            Line::from("s / Enter : advance selected or latest active run"),
            Line::from("a : approve selected pending tool call (one-time)"),
            Line::from("r : reject selected pending tool call"),
            Line::from("x : cancel selected active run"),
            Line::from("Ctrl+X : emergency stop (latches, clears approvals)"),
            Line::from("b : clear emergency stop latch"),
            Line::from("? / Esc : close help"),
            Line::from("q / Ctrl+C : quit and restore terminal"),
            Line::from(""),
            Line::from(
                "Screens: Fleet, Agents/Registry, Sessions/Runs, Approvals, Policy, Sandbox, Traces, Costs.",
            ),
        ];
        frame.render_widget(
            Paragraph::new(help)
                .block(Block::bordered().title(" Help "))
                .wrap(Wrap { trim: false }),
            popup,
        );
    }
}

fn centered_rect(area: Rect, width: u16, height: u16) -> Rect {
    let width = area.width.min(width);
    let height = area.height.min(height);
    Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    )
}

fn run(terminal: &mut ratatui::DefaultTerminal, app: &mut App) -> io::Result<()> {
    loop {
        terminal.draw(|frame| draw(frame, app))?;
        if event::poll(Duration::from_millis(250))?
            && let Event::Key(key) = event::read()?
        {
            app.handle_key(key);
        }
        if app.should_quit {
            break;
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let args = Args::parse();
    let platform = if args.empty {
        Platform::seeded()
    } else {
        Platform::demo()
    };
    let mut app = App::new(platform);
    let mut terminal = ratatui::try_init()?;
    let result = run(&mut terminal, &mut app);
    ratatui::restore();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn screen_text(width: u16, height: u16, app: &App) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(_) => return String::new(),
        };
        let _ = terminal.draw(|frame| draw(frame, app));
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<Vec<_>>()
            .join("")
    }

    #[test]
    fn renders_all_screens_at_two_terminal_sizes() {
        let mut app = App::new(Platform::demo());
        for screen in Screen::ALL {
            app.set_screen(screen);
            let wide = screen_text(120, 36, &app);
            let narrow = screen_text(80, 24, &app);
            assert!(wide.contains("HEARTH"), "missing header on {:?}", screen);
            assert!(
                wide.contains(screen.title()),
                "missing title on {:?}",
                screen
            );
            assert!(!narrow.is_empty(), "empty narrow render on {:?}", screen);
        }
    }

    #[test]
    fn help_overlay_toggles_and_quit_works() {
        let mut app = App::new(Platform::demo());
        app.handle_key(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE));
        assert!(app.help);
        let text = screen_text(120, 36, &app);
        assert!(text.contains("Control Room"));
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!app.help);
        app.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
        assert!(app.should_quit);
    }

    #[test]
    fn keys_navigate_screens_and_move_selection() {
        let mut app = App::new(Platform::seeded());
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.screen, Screen::Agents);
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.selected, 1);
        app.handle_key(KeyEvent::new(KeyCode::Char('5'), KeyModifiers::NONE));
        assert_eq!(app.screen, Screen::Policy);
    }

    #[test]
    fn approving_via_key_updates_runtime_state() {
        let mut app = App::new(Platform::demo());
        app.set_screen(Screen::Approvals);
        let pending_before = app.platform.approvals.len();
        app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
        assert_eq!(pending_before, 1);
        assert!(app.platform.approvals.is_empty());
        assert!(app.status.contains("Approved"));
    }

    #[test]
    fn emergency_stop_key_latches_and_b_clears() {
        let mut app = App::new(Platform::demo());
        app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL));
        assert!(app.platform.stopped);
        app.handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));
        assert!(!app.platform.stopped);
    }

    #[test]
    fn start_demo_key_creates_a_run() {
        let mut app = App::new(Platform::seeded());
        let before = app.platform.runs.len();
        app.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
        assert!(app.platform.runs.len() > before);
        assert_eq!(app.screen, Screen::Sessions);
    }
}
