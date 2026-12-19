//! The desktop pet: a toggleable mascot that mirrors agent activity. The experimental
//! `pet_enabled` preference gates the feature; `pet_visible` is the
//! separate status-bar dismiss toggle. Both live in `pet.json` beside the session store.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;

const FILE: &str = "pet.json";
/// Larger than any real pet preference file; anything bigger is treated as damaged.
const MAX_BYTES: u64 = 16 * 1024;
const RUNNING_FRAME: Duration = Duration::from_millis(140);
const WAITING_FRAME: Duration = Duration::from_millis(360);
const IDLE_FRAME: Duration = Duration::from_millis(1200);

/// What the pet is doing, derived from live agent state:
/// waiting outranks running, running outranks a finished review, otherwise idle).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PetMood {
    Idle,
    Running,
    Waiting,
    Review,
}

impl PetMood {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Review => "review",
        }
    }

    fn frame_interval(self) -> Duration {
        match self {
            Self::Running => RUNNING_FRAME,
            Self::Waiting => WAITING_FRAME,
            Self::Idle | Self::Review => IDLE_FRAME,
        }
    }

    /// Only live activity advances the frame; idle scenes stay deterministic.
    fn animates(self) -> bool {
        matches!(self, Self::Running | Self::Waiting)
    }
}

/// ASCII case-insensitive substring test without allocating a lowered copy.
fn contains_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    let haystack = haystack.as_bytes();
    let needle = needle.as_bytes();
    if needle.is_empty() {
        return true;
    }
    haystack.len() >= needle.len()
        && haystack
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
struct PetPrefs {
    /// The Settings hook; off by default.
    pet_enabled: bool,
    /// Persisted visibility, independent of the feature gate.
    pet_visible: bool,
}

impl Default for PetPrefs {
    fn default() -> Self {
        Self {
            pet_enabled: false,
            pet_visible: true,
        }
    }
}

#[derive(Debug)]
pub(crate) struct PetState {
    prefs: PetPrefs,
    dir: PathBuf,
    frame: u32,
    since: Option<Instant>,
}

impl PetState {
    pub(crate) fn new(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        let prefs = if std::fs::metadata(&path).is_ok_and(|meta| meta.len() <= MAX_BYTES) {
            std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default()
        } else {
            PetPrefs::default()
        };
        Self {
            prefs,
            dir: data_dir.to_path_buf(),
            frame: 0,
            since: None,
        }
    }

    fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(&self.prefs).map_err(|err| err.to_string())?;
        std::fs::create_dir_all(&self.dir).map_err(|err| err.to_string())?;
        lumen_core::fsutil::write_atomic(&self.dir.join(FILE), text).map_err(|err| err.to_string())
    }
}

impl State {
    /// Whether the pet feature gate is on (the Settings `pet_enabled` hook).
    #[must_use]
    pub fn pet_enabled(&self) -> bool {
        self.pet.prefs.pet_enabled
    }

    /// Turn the pet feature on or off. The Settings pane calls this through the state hook.
    pub fn set_pet_enabled(&mut self, on: bool) {
        if self.pet.prefs.pet_enabled == on {
            return;
        }
        self.pet.prefs.pet_enabled = on;
        self.save_pet_prefs(if on {
            crate::i18n::tr("state.msg.pet_enabled")
        } else {
            crate::i18n::tr("state.msg.pet_disabled")
        });
    }

    /// Whether the pet overlay and its status segment are shown while enabled.
    #[must_use]
    pub fn pet_visible(&self) -> bool {
        self.pet.prefs.pet_visible
    }

    /// Dismiss or restore the pet without changing the feature gate (status-bar segment).
    pub fn toggle_pet_visible(&mut self) {
        self.pet.prefs.pet_visible = !self.pet.prefs.pet_visible;
        let visible = self.pet.prefs.pet_visible;
        self.save_pet_prefs(if visible {
            crate::i18n::tr("state.msg.pet_shown")
        } else {
            crate::i18n::tr("state.msg.pet_hidden")
        });
    }

    fn save_pet_prefs(&mut self, message: String) {
        self.status = match self.pet.save() {
            Ok(()) => StatusMessage::info(message),
            Err(err) => StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_save_pet_preferences_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            )),
        };
    }

    /// True when the overlay should draw: feature enabled and not dismissed.
    #[must_use]
    pub fn pet_shown(&self) -> bool {
        self.pet.prefs.pet_enabled && self.pet.prefs.pet_visible
    }

    /// The pet's current reaction to agent state.
    #[must_use]
    pub fn pet_mood(&self) -> PetMood {
        let status = self.status.text();
        if self.approval.gate.pending_count() > 0 || contains_ascii_ignore_case(status, "approval")
        {
            return PetMood::Waiting;
        }
        if self.is_active() {
            return PetMood::Running;
        }
        if self.unread_count() > 0 || contains_ascii_ignore_case(status, "done") {
            return PetMood::Review;
        }
        PetMood::Idle
    }

    /// Frame counter of the pet animation, bumped by `poll_pet`.
    #[must_use]
    pub fn pet_frame(&self) -> u32 {
        self.pet.frame
    }

    /// Advance the animation frame while the pet is on screen and reacting to live work.
    pub(super) fn poll_pet(&mut self) -> bool {
        if self.headless || !self.pet_shown() || self.reduce_motion_effective() {
            return false;
        }
        let mood = self.pet_mood();
        if !mood.animates() {
            self.pet.since = None;
            return false;
        }
        let now = self.store.clock.now();
        let due = self
            .pet
            .since
            .is_none_or(|since| self.store.clock.since(since) >= mood.frame_interval());
        if !due {
            return false;
        }
        self.pet.since = Some(now);
        self.pet.frame = self.pet.frame.wrapping_add(1);
        true
    }

    /// Caption of the status-bar pet segment (`Pet` / `Pet hidden`), `None` when disabled.
    #[must_use]
    pub fn pet_segment_label(&self) -> Option<String> {
        if !self.pet.prefs.pet_enabled {
            return None;
        }
        Some(if self.pet.prefs.pet_visible {
            "Pet".to_owned()
        } else {
            "Pet hidden".to_owned()
        })
    }

    /// Scene: the pet enabled and reacting to a running subagent.
    pub(crate) fn scene_pet(&mut self) {
        self.scene_multi_agent();
        self.set_pet_enabled(true);
        self.status =
            StatusMessage::info(crate::i18n::tr("state.msg.reviewing_sidebar_ordering_race"));
        // The pet's frame follows the store clock: stopped, the scene shows one fixed frame
        // (the poll that follows lands on the fourth) however long the snapshot takes, instead
        // of one more frame per interval.
        self.pet.frame = 3;
        self.store.clock.freeze();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> lumen_core::testutil::TestDir {
        lumen_core::testutil::TestDir::with_prefix("lumen-pet", name)
    }

    #[test]
    fn pet_preferences_default_off_and_round_trip() {
        let dir = dir("prefs");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(!state.pet_enabled());
        assert!(state.pet_visible());
        assert!(!state.pet_shown());
        assert_eq!(state.pet_segment_label(), None);

        state.set_pet_enabled(true);
        assert!(state.pet_enabled());
        assert!(state.pet_shown());
        assert_eq!(state.pet_segment_label().as_deref(), Some("Pet"));

        state.toggle_pet_visible();
        assert!(!state.pet_visible());
        assert!(!state.pet_shown());
        assert_eq!(state.pet_segment_label().as_deref(), Some("Pet hidden"));

        let reloaded = State::new_with_data_dir(dir.to_path_buf());
        assert!(reloaded.pet_enabled());
        assert!(!reloaded.pet_visible());
    }

    #[test]
    fn pet_mood_follows_agents_approvals_and_unread_inbox() {
        let dir = dir("mood");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert_eq!(state.pet_mood(), PetMood::Idle);

        state.scene_multi_agent();
        assert_eq!(state.pet_mood(), PetMood::Running);

        state.scene_approval();
        assert_eq!(state.pet_mood(), PetMood::Waiting);

        let mut review = State::new_with_data_dir(dir.to_path_buf());
        review.push_inbox("Done", "Finished", "turn", "s1");
        assert_eq!(review.pet_mood(), PetMood::Review);
    }

    #[test]
    fn pet_scene_animates_frames_only_while_reacting() {
        let dir = dir("frames");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.scene_pet();
        assert!(state.pet_shown());
        assert_eq!(state.pet_mood(), PetMood::Running);
        let before = state.pet_frame();
        assert!(state.poll_pet());
        assert_eq!(state.pet_frame(), before + 1);
    }
}
