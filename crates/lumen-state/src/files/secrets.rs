//! Which workspace paths hold credentials and must never reach the model or the viewer.
//!
//! The rule is by path component, so it is checked on the *canonical* path relative to the
//! workspace root: a link named `notes.txt` that points at `.env` is still refused, and so is
//! anything below `.ssh/`.

pub(crate) use lumen_common::secret_paths::{is_secret_component, is_secret_path};
