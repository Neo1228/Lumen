//! What one nested repository names, remembered while its files stay as they are: a project can
//! have hundreds of them, and every action looks at each.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

use super::look::{FileMark, Look, Refused, check_files, marks_of_git};
use super::{links_in, names_a_program, present};

/// Answers kept; past this all are asked for again.
const MAX_KEPT: usize = 2000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Found {
    /// Its settings that name a program.
    pub(super) keys: Vec<String>,
    /// The repositories nested in it, as its index names them.
    pub(super) nested: Vec<PathBuf>,
}

impl Found {
    /// With those that are there now: one may come or go without a change of the index.
    fn now(&self) -> Self {
        Self {
            keys: self.keys.clone(),
            nested: present(self.nested.clone()),
        }
    }
}

type Known = HashMap<PathBuf, (Vec<FileMark>, Found)>;

static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);

pub(super) fn look_at(repository: &Path, look: &Look) -> Result<Found, Refused> {
    check_files(repository)?;
    // Taken first: what changes while git reads is not taken for known the next time.
    let marks = marks_of_git(repository);
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(marks) = &marks
        && let Some((then, found)) = known().get(repository)
        && then == marks
    {
        return Ok(found.now());
    }
    let names = look.git(repository, &["config", "--list", "-z", "--name-only"])?;
    let names = String::from_utf8_lossy(&names).into_owned();
    let names = || names.split_terminator('\0');
    let found = Found {
        keys: names()
            .filter(|key| names_a_program(key))
            .map(str::to_owned)
            .collect(),
        nested: links_in(repository, look)?,
    };
    // Settings from a file named in the settings can change without a mark.
    let includes = names().any(|key| key == "include.path" || key.starts_with("includeif."));
    if let Some(marks) = marks.filter(|_| !includes) {
        let mut known = known();
        if known.len() >= MAX_KEPT {
            known.clear();
        }
        known.insert(repository.to_path_buf(), (marks, found.clone()));
    }
    Ok(found.now())
}
