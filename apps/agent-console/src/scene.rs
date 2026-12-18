//! LUMEN native control-room composition. Pure element tree; no GPU calls.

use lumen_agent_core::{ApprovalRequest, Run, RunStatus, Usd, Workspace};
use lumen_agent_runtime::Platform;
use lumen_ui::{Color, Edges, El, Scene, Size, Theme, tok};

// Palette comes from the shared Lumen dark theme and accent tokens; only the
// status hues (green/warn/danger) and the mono tint are local semantic colors.
const THEME: Theme = Theme::dark();
pub(crate) const BG: Color = THEME.bg;
pub(crate) const SIDEBAR: Color = THEME.bg;
pub(crate) const CARD: Color = THEME.surface;
pub(crate) const BORDER: Color = THEME.border;
pub(crate) const TEXT: Color = THEME.text;
pub(crate) const MUTED: Color = THEME.muted;
pub(crate) const ACCENT: Color = THEME.accent;
pub(crate) const BLUE: Color = tok::accent(1, true);
pub(crate) const GREEN: Color = Color::rgb(74, 222, 128);
pub(crate) const WARN: Color = tok::accent(3, true);
pub(crate) const DANGER: Color = Color::rgb(248, 113, 113);
pub(crate) const MONO: Color = BLUE;

pub(crate) fn control_room(platform: &Platform) -> El {
    El::row()
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .fill(BG)
        .child(sidebar(platform))
        .child(main(platform))
}

pub(crate) fn control_room_scene(platform: &Platform, width: f32, height: f32) -> Scene {
    lumen_ui::build_scene(&control_room(platform), width, height)
}

fn sidebar(platform: &Platform) -> El {
    let mut col = El::column()
        .size(Size::Fixed(280.0), Size::Grow(1.0))
        .fill(SIDEBAR)
        .border(BORDER, 1.0)
        .padding(Edges::xy(20.0, 24.0))
        .gap(12.0)
        .child(El::text("LUMEN", 27.0, TEXT))
        .child(El::text("Native Agent Runtime", 12.0, MUTED))
        .child(El::divider())
        .child(El::text("WORKSPACES", 11.0, MUTED));

    for workspace in &platform.workspaces {
        col = col.child(workspace_row(platform, workspace));
    }

    col.child(El::spacer())
        .child(El::divider())
        .child(El::mono("Rust / wgpu / glyphon", 11.0, MONO))
        .child(El::text("Native GPU control room", 11.0, MUTED))
}

fn workspace_row(platform: &Platform, workspace: &Workspace) -> El {
    let cost = platform.workspace_cost(workspace.id);
    El::row()
        .size(Size::Grow(1.0), Size::Fixed(28.0))
        .gap(8.0)
        .align(lumen_ui::Align::Center)
        .child(El::text(workspace.name.clone(), 13.0, TEXT))
        .child(
            El::mono(format_cost(cost), 11.0, MUTED)
                .width(Size::Fixed(72.0))
                .height(Size::Fixed(16.0)),
        )
}

fn main(platform: &Platform) -> El {
    El::column()
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .fill(BG)
        .padding(Edges::xy(24.0, 20.0))
        .gap(16.0)
        .child(header(platform))
        .child(body(platform))
}

fn header(platform: &Platform) -> El {
    let state_label = if platform.stopped { "STOPPED" } else { "LIVE" };
    let state_color = if platform.stopped { DANGER } else { GREEN };
    El::row()
        .size(Size::Grow(1.0), Size::Fixed(84.0))
        .fill(CARD)
        .border(BORDER, 1.0)
        .radius(14.0)
        .padding(Edges::xy(20.0, 12.0))
        .gap(16.0)
        .align(lumen_ui::Align::Center)
        .child(
            El::column()
                .size(Size::Grow(1.0), Size::Grow(1.0))
                .gap(2.0)
                .child(El::text("Control Room", 25.0, TEXT))
                .child(El::text(
                    "Isolated agent workspaces, policy, sandbox, cost",
                    12.0,
                    MUTED,
                )),
        )
        .child(
            El::row()
                .size(Size::Fixed(112.0), Size::Fixed(30.0))
                .fill(state_color.alpha(28))
                .border(state_color, 1.0)
                .radius(15.0)
                .padding(Edges::xy(12.0, 4.0))
                .align(lumen_ui::Align::Center)
                .child(El::text(state_label, 11.0, state_color).height(Size::Fixed(16.0))),
        )
}

fn body(platform: &Platform) -> El {
    let left = left_column(platform);
    let right = right_column(platform);
    El::row()
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .gap(16.0)
        .child(left)
        .child(right)
}

fn left_column(platform: &Platform) -> El {
    let active_runs = platform.runs.iter().filter(|r| r.status.active()).count();
    let kpis = El::row()
        .size(Size::Grow(1.0), Size::Fixed(104.0))
        .gap(14.0)
        .child(kpi(
            "WORKSPACES",
            &platform.workspaces.len().to_string(),
            "isolated",
            BLUE,
        ))
        .child(kpi(
            "AGENTS",
            &platform.agents.len().to_string(),
            "registered",
            ACCENT,
        ))
        .child(kpi(
            "ACTIVE RUNS",
            &active_runs.to_string(),
            "running / waiting",
            WARN,
        ))
        .child(kpi(
            "TOTAL COST",
            &format_cost(platform.total_cost()),
            "fixed-point USD",
            GREEN,
        ));

    let mut col = El::column()
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .gap(14.0)
        .child(kpis)
        .child(section_header(
            "PENDING APPROVALS",
            platform.approvals.len(),
            WARN,
        ));

    let approvals: Vec<&ApprovalRequest> = platform.approvals.iter().take(2).collect();
    if approvals.is_empty() {
        col = col.child(
            El::row()
                .size(Size::Grow(1.0), Size::Fixed(58.0))
                .fill(CARD)
                .border(BORDER, 1.0)
                .radius(12.0)
                .padding(Edges::xy(16.0, 10.0))
                .align(lumen_ui::Align::Center)
                .child(El::text("No pending approvals", 13.0, MUTED)),
        );
    } else {
        for approval in approvals {
            col = col.child(approval_card(platform, approval));
        }
    }

    col = col.child(section_header("AGENTS", platform.agents.len(), ACCENT));
    for agent in platform.agents.iter().take(4) {
        col = col.child(agent_row(platform, agent));
    }
    col
}

fn right_column(platform: &Platform) -> El {
    El::column()
        .size(Size::Fixed(360.0), Size::Grow(1.0))
        .gap(14.0)
        .child(run_card(platform))
        .child(policy_card())
        .child(sandbox_card(platform))
}

fn header_card() -> El {
    El::column()
        .size(Size::Grow(1.0), Size::Fixed(88.0))
        .fill(CARD)
        .border(BORDER, 1.0)
        .radius(12.0)
        .padding(Edges::xy(14.0, 10.0))
        .gap(2.0)
}

fn kpi(label: &str, value: &str, note: &str, accent: Color) -> El {
    El::column()
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .fill(CARD)
        .border(BORDER, 1.0)
        .radius(12.0)
        .padding(Edges::xy(16.0, 12.0))
        .gap(2.0)
        .child(El::text(label, 10.5, MUTED).height(Size::Fixed(15.0)))
        .child(El::text(value, 25.0, accent).height(Size::Fixed(34.0)))
        .child(El::text(note, 10.5, MUTED).height(Size::Fixed(15.0)))
}

fn section_header(label: &str, count: usize, accent: Color) -> El {
    El::row()
        .size(Size::Grow(1.0), Size::Fixed(22.0))
        .gap(8.0)
        .align(lumen_ui::Align::Center)
        .child(El::text(label, 11.5, MUTED).height(Size::Fixed(16.0)))
        .child(
            El::mono(format!("{count:02}"), 11.0, accent)
                .width(Size::Fixed(36.0))
                .height(Size::Fixed(16.0)),
        )
}

fn approval_card(platform: &Platform, approval: &ApprovalRequest) -> El {
    let agent = platform
        .agent(approval.agent_id)
        .map(|a| a.name.as_str())
        .unwrap_or("unknown agent");
    let workspace = platform
        .workspace(approval.workspace_id)
        .map(|w| w.name.as_str())
        .unwrap_or("unknown workspace");
    El::row()
        .size(Size::Grow(1.0), Size::Fixed(72.0))
        .fill(CARD)
        .border(WARN.alpha(180), 1.0)
        .radius(12.0)
        .padding(Edges::xy(16.0, 10.0))
        .gap(14.0)
        .align(lumen_ui::Align::Center)
        .child(
            El::column()
                .size(Size::Grow(1.0), Size::Grow(1.0))
                .gap(2.0)
                .child(El::text(
                    format!("{} requested", approval.tool.name()),
                    14.0,
                    TEXT,
                ))
                .child(El::mono(
                    format!("{} · {}", approval.id, approval.summary),
                    11.0,
                    MUTED,
                )),
        )
        .child(
            El::column()
                .size(Size::Fixed(150.0), Size::Grow(1.0))
                .gap(2.0)
                .child(El::text(agent, 12.0, TEXT))
                .child(El::text(workspace, 10.5, MUTED)),
        )
        .child(badge("ASK", WARN))
}

fn agent_row(platform: &Platform, agent: &lumen_agent_core::AgentSpec) -> El {
    let workspace = platform
        .workspace(agent.workspace_id)
        .map(|w| w.name.as_str())
        .unwrap_or("unknown");
    let caps: Vec<&str> = agent.capabilities.iter().map(|c| c.0.as_str()).collect();
    let framework_color = match agent.framework {
        lumen_agent_core::AgentFramework::ClaudeCode => WARN,
        lumen_agent_core::AgentFramework::Codex => GREEN,
        lumen_agent_core::AgentFramework::OpenCode => BLUE,
        lumen_agent_core::AgentFramework::Native => ACCENT,
    };
    El::row()
        .size(Size::Grow(1.0), Size::Fixed(44.0))
        .fill(CARD)
        .border(BORDER, 1.0)
        .radius(10.0)
        .padding(Edges::xy(14.0, 6.0))
        .gap(12.0)
        .align(lumen_ui::Align::Center)
        .child(badge(agent.framework.name(), framework_color))
        .child(
            El::column()
                .size(Size::Grow(1.0), Size::Grow(1.0))
                .gap(0.0)
                .child(El::text(agent.name.clone(), 13.0, TEXT))
                .child(El::text(
                    format!("{workspace} · {}", caps.join(", ")),
                    10.5,
                    MUTED,
                )),
        )
        .child(El::mono(format!("{}", agent.id), 10.5, MUTED).width(Size::Fixed(40.0)))
}

fn badge(label: &str, color: Color) -> El {
    El::row()
        .size(Size::Fixed(72.0), Size::Fixed(26.0))
        .fill(color.alpha(26))
        .border(color.alpha(180), 1.0)
        .radius(13.0)
        .padding(Edges::xy(10.0, 4.0))
        .align(lumen_ui::Align::Center)
        .child(El::text(label, 10.5, color).height(Size::Fixed(15.0)))
}

fn run_card(platform: &Platform) -> El {
    let run = platform
        .runs
        .iter()
        .rev()
        .find(|r| r.status.active())
        .or_else(|| platform.runs.last());
    let mut card = header_card().child(El::text("RUN MONITOR", 11.0, MUTED));
    match run {
        Some(run) => {
            let status_color = status_color(run.status);
            card = card
                .child(
                    El::row()
                        .size(Size::Grow(1.0), Size::Fixed(24.0))
                        .gap(8.0)
                        .align(lumen_ui::Align::Center)
                        .child(El::mono(format!("{}", run.id), 13.0, TEXT).width(Size::Fixed(48.0)))
                        .child(badge(run.status.label(), status_color)),
                )
                .child(El::text(
                    format!("agent {} · workspace {}", run.agent_id, run.workspace_id),
                    11.0,
                    MUTED,
                ))
                .child(El::text(format!("turns {}", run.turns), 11.0, MUTED));
        }
        None => {
            card = card.child(El::text("No runs yet", 12.0, MUTED));
        }
    }
    card
}

fn status_color(status: RunStatus) -> Color {
    match status {
        RunStatus::Running => BLUE,
        RunStatus::AwaitingApproval => WARN,
        RunStatus::Completed => GREEN,
        RunStatus::Cancelled
        | RunStatus::Stopped
        | RunStatus::BudgetExceeded
        | RunStatus::Failed => DANGER,
    }
}

fn policy_card() -> El {
    El::column()
        .size(Size::Grow(1.0), Size::Fixed(198.0))
        .fill(CARD)
        .border(BORDER, 1.0)
        .radius(12.0)
        .padding(Edges::xy(14.0, 10.0))
        .gap(3.0)
        .child(El::text("POLICY ENGINE", 11.0, MUTED).height(Size::Fixed(16.0)))
        .child(El::mono("default: deny", 12.0, ACCENT).height(Size::Fixed(18.0)))
        .child(El::mono("fs.read  allow inside read scope", 10.5, MUTED).height(Size::Fixed(16.0)))
        .child(El::mono("fs.write ask inside write scope", 10.5, MUTED).height(Size::Fixed(16.0)))
        .child(El::mono("fs.*     deny blocked paths", 10.5, MUTED).height(Size::Fixed(16.0)))
        .child(El::mono("net      allowlist only", 10.5, MUTED).height(Size::Fixed(16.0)))
        .child(El::mono("secrets  never exposed to tools", 10.5, MUTED).height(Size::Fixed(16.0)))
        .child(
            El::mono("shell    requires one-shot approval", 10.5, MUTED).height(Size::Fixed(16.0)),
        )
        .child(El::mono("approval single-use · fail-closed", 10.5, WARN).height(Size::Fixed(16.0)))
}

fn sandbox_card(platform: &Platform) -> El {
    let agent = platform.agents.first();
    let mut card = El::column()
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .fill(CARD)
        .border(BORDER, 1.0)
        .radius(12.0)
        .padding(Edges::xy(14.0, 10.0))
        .gap(3.0)
        .child(El::text("SANDBOX PROFILE", 11.0, MUTED).height(Size::Fixed(16.0)));
    if let Some(agent) = agent {
        let s = &agent.sandbox;
        card = card
            .child(El::text(format!("agent {}", agent.id), 12.0, TEXT).height(Size::Fixed(18.0)))
            .child(
                El::mono(format!("root {}", s.workspace_root), 10.5, MONO)
                    .height(Size::Fixed(16.0)),
            )
            .child(
                El::mono(format!("read {}", s.fs_read.join(" ")), 10.5, MUTED)
                    .height(Size::Fixed(16.0)),
            )
            .child(
                El::mono(format!("write {}", s.fs_write.join(" ")), 10.5, MUTED)
                    .height(Size::Fixed(16.0)),
            )
            .child(
                El::mono(format!("deny {}", s.blocked_paths.join(" ")), 10.5, DANGER)
                    .height(Size::Fixed(16.0)),
            )
            .child(
                El::mono(format!("net {}", s.net_allow.join(" ")), 10.5, MUTED)
                    .height(Size::Fixed(16.0)),
            )
            .child(
                El::mono(format!("timeout {} ms", s.timeout_ms), 10.5, MUTED)
                    .height(Size::Fixed(16.0)),
            )
            .child(
                El::mono(
                    format!("limit {}", format_cost(s.max_cost_usd)),
                    10.5,
                    MUTED,
                )
                .height(Size::Fixed(16.0)),
            )
            .child(
                El::text("isolation: per-agent fs + network policy", 10.5, ACCENT)
                    .height(Size::Fixed(16.0)),
            );
    }
    card
}

fn format_cost(usd: Usd) -> String {
    format!("${:.4}", usd.0 as f64 / 1_000_000.0)
}

#[allow(dead_code)]
fn _keep_types(_: &Run, _: &Workspace) {}
