//! Cheaper models for side work. Off until the user picks one on the Usage settings pane. A pick
//! names a provider and a model and applies only to work on that provider, so no turn gains a new
//! endpoint or key.

use lumen_provider::Routing;

use crate::State;

/// The models one turn's side work goes to.
#[derive(Debug, Default)]
pub(crate) struct TurnModels {
    pub(crate) routing: Routing,
    pub(crate) side: Option<String>,
}

/// Which pick a setting row edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutedWork {
    /// The read-only exploration subagent.
    Explore,
    /// Context summaries and commit messages.
    Side,
}

impl State {
    /// The stored `provider/model` pick for `work`; empty when off.
    #[must_use]
    pub fn routed_model(&self, work: RoutedWork) -> &str {
        match work {
            RoutedWork::Explore => &self.pane_prefs().explore_model,
            RoutedWork::Side => &self.pane_prefs().side_model,
        }
    }

    /// Use the model selected in the composer for `work`, or turn routing off.
    pub fn set_routed_model(&mut self, work: RoutedWork, use_selected: bool) {
        let pick = if use_selected {
            format!("{}/{}", self.models.provider, self.models.model)
        } else {
            String::new()
        };
        self.edit_pane_prefs(|prefs| match work {
            RoutedWork::Explore => prefs.explore_model = pick,
            RoutedWork::Side => prefs.side_model = pick,
        });
    }

    /// The model id picked for `work` on `provider`, when there is one.
    pub(crate) fn routed_on(&self, work: RoutedWork, provider: &str) -> Option<String> {
        self.routed_model(work)
            .strip_prefix(provider)?
            .strip_prefix('/')
            .filter(|model| !model.is_empty())
            .map(str::to_owned)
    }

    /// Scene: the routing rows of the Usage settings, one pick made.
    pub(crate) fn scene_settings_routing(&mut self) {
        self.edit_pane_prefs(|prefs| prefs.explore_model = "openai/gpt-small".to_owned());
        self.show_settings_anchor(crate::SettingsPane::Usage, "usage-route-explore");
    }

    /// A turn of `session` is about to be sent: record its prompt and pick its side models.
    pub(crate) fn turn_started(
        &mut self,
        session: &str,
        prompt: &str,
        provider: &str,
        model: &str,
    ) -> TurnModels {
        self.evidence_prompt(session, prompt, provider, model);
        TurnModels {
            routing: self.turn_routing(provider),
            side: self.routed_on(RoutedWork::Side, provider),
        }
    }

    /// What a turn on `provider` routes elsewhere.
    pub(crate) fn turn_routing(&self, provider: &str) -> Routing {
        let explore = self
            .routed_on(RoutedWork::Explore, provider)
            .filter(|model| {
                self.models
                    .providers
                    .find(provider, model)
                    .is_some_and(|spec| spec.available)
            });
        Routing {
            explore_model: explore.unwrap_or_default(),
            isolated: false,
        }
    }
}
