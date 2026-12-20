//! Contextual product tour: five short steps about Lumen's own surfaces, with persisted seen
//! state in `preferences.json`.

use lumen_input::KeyInput;

use crate::State;
use crate::i18n::{Arg, tr_args};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TourStep {
    #[default]
    Workspaces,
    Agents,
    Approvals,
    Terminal,
    Browser,
}

impl TourStep {
    pub const ALL: [Self; 5] = [
        Self::Workspaces,
        Self::Agents,
        Self::Approvals,
        Self::Terminal,
        Self::Browser,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Workspaces => 0,
            Self::Agents => 1,
            Self::Approvals => 2,
            Self::Terminal => 3,
            Self::Browser => 4,
        }
    }

    pub const fn next(self) -> Option<Self> {
        match self {
            Self::Workspaces => Some(Self::Agents),
            Self::Agents => Some(Self::Approvals),
            Self::Approvals => Some(Self::Terminal),
            Self::Terminal => Some(Self::Browser),
            Self::Browser => None,
        }
    }

    pub const fn previous(self) -> Option<Self> {
        match self {
            Self::Workspaces => None,
            Self::Agents => Some(Self::Workspaces),
            Self::Approvals => Some(Self::Agents),
            Self::Terminal => Some(Self::Approvals),
            Self::Browser => Some(Self::Terminal),
        }
    }

    pub fn title_id(self) -> &'static str {
        match self {
            Self::Workspaces => "tour.workspaces.title",
            Self::Agents => "tour.agents.title",
            Self::Approvals => "tour.approvals.title",
            Self::Terminal => "tour.terminal.title",
            Self::Browser => "tour.browser.title",
        }
    }

    pub fn body_id(self) -> &'static str {
        match self {
            Self::Workspaces => "tour.workspaces.body",
            Self::Agents => "tour.agents.body",
            Self::Approvals => "tour.approvals.body",
            Self::Terminal => "tour.terminal.body",
            Self::Browser => "tour.browser.body",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TourState {
    pub(crate) open: bool,
    pub(crate) step: TourStep,
}

impl State {
    pub fn tour_visible(&self) -> bool {
        self.tour.open
    }

    pub fn tour_step(&self) -> TourStep {
        self.tour.step
    }

    /// Reopen the tour from the command palette or Settings → General → Show tour again.
    pub fn show_tour_again(&mut self) {
        self.settings_ui.prefs.tour_seen = false;
        self.open_tour();
        self.save();
    }

    pub fn open_tour(&mut self) {
        if !self.feature_enabled(crate::FeatureFlag::Tour) {
            self.status = crate::status::StatusMessage::info(crate::i18n::tr("state.tour.off"));
            return;
        }
        self.tour.open = true;
        self.tour.step = TourStep::default();
        self.close_worker_sheet();
    }

    pub fn tour_next(&mut self) {
        if let Some(next) = self.tour.step.next() {
            self.tour.step = next;
        } else {
            self.tour_finish();
        }
    }

    pub fn tour_previous(&mut self) {
        if let Some(previous) = self.tour.step.previous() {
            self.tour.step = previous;
        }
    }

    pub fn tour_skip(&mut self) {
        self.tour_finish();
    }

    fn tour_finish(&mut self) {
        self.tour.open = false;
        self.tour.step = TourStep::default();
        self.settings_ui.prefs.tour_seen = true;
        self.save();
    }

    /// Keys while the tour is open: arrows/Enter advance, Esc skips.
    pub fn tour_key(&mut self, key: &KeyInput) -> bool {
        if !self.tour.open {
            return false;
        }
        match key {
            KeyInput::Escape => self.tour_skip(),
            KeyInput::Enter | KeyInput::Right | KeyInput::Down | KeyInput::Tab => self.tour_next(),
            KeyInput::Left | KeyInput::Up | KeyInput::BackTab => self.tour_previous(),
            _ => {}
        }
        true
    }

    /// Accessible progress label, "Step 1 of 5".
    pub fn tour_progress_label(&self) -> String {
        tr_args(
            "tour.step",
            &[
                ("current", Arg::Usize(self.tour.step.index() + 1)),
                ("total", Arg::Usize(TourStep::ALL.len())),
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    

}
