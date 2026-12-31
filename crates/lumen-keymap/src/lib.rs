//! Actions, chord resolution, keybindings.json and menu keys.
//!
//! [`table`] names every action and its default chords; [`Keymap`] is the effective map of the
//! user's bindings over it. Running an action belongs to the app.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).
#![warn(unused_qualifications, rust_2018_idioms, unreachable_pub)]
#![warn(missing_debug_implementations, redundant_imports)]

pub mod hold_key;
mod keymap;
pub mod menu_nav;
pub mod table;

pub use keymap::{KEYBINDINGS_FILE, Keymap, Resolved};

// trial
