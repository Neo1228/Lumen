//! Which files a read shows as they lie on the disk, because the filter the repository has for them
//! did not run.

use std::collections::BTreeSet;
use std::path::Path;

use super::look::Look;
use super::{Entry, GitUse, Reach, guard_env, read_overrides};

/// The filters a read leaves out: defined by the repository, and not by the person as well.
pub(super) fn filters_left_out(settings: &[Entry]) -> Vec<String> {
    let kept = read_overrides(settings);
    let names: BTreeSet<&str> = settings
        .iter()
        .filter(|entry| !entry.value.is_empty())
        .filter_map(|entry| entry.key.strip_prefix("filter.")?.rsplit_once('.'))
        .filter(|(_, last)| matches!(*last, "clean" | "smudge" | "process"))
        .map(|(name, _)| name)
        .collect();
    let in_force = |name: &str, last: &str| {
        let key = format!("filter.{name}.{last}");
        let git_uses = settings.iter().rev().find(|entry| entry.key == key);
        let read_uses = kept.iter().find(|(kept, _)| *kept == key);
        let value = |found: Option<&str>| found.unwrap_or_default().to_owned();
        value(git_uses.map(|entry| entry.value.as_str()))
            == value(read_uses.map(|(_, value)| value.as_str()))
    };
    names
        .into_iter()
        .filter(|name| {
            !["clean", "smudge", "process"]
                .iter()
                .all(|last| in_force(name, last))
        })
        .map(str::to_owned)
        .collect()
}

/// Which of `paths` below `dir` have one of `filters`, those a read left out: what a read shows of
/// them is not what git would store. All of them when git cannot tell.
#[must_use]
pub fn with_filter(dir: &Path, filters: &[String], paths: &[&str]) -> BTreeSet<String> {
    /// Paths in one command line, which Windows limits.
    const AT_ONCE: usize = 100;

    if filters.is_empty() {
        return BTreeSet::new();
    }
    let look = Look::new();
    let mut found = BTreeSet::new();
    for some in paths.chunks(AT_ONCE) {
        let mut args = vec!["check-attr", "-z", "filter", "--"];
        args.extend(some);
        let Ok(out) = look.git(dir, &args) else {
            return paths.iter().map(|path| (*path).to_owned()).collect();
        };
        let text = String::from_utf8_lossy(&out).into_owned();
        let mut fields = text.split_terminator('\0');
        while let (Some(path), Some(_), Some(value)) = (fields.next(), fields.next(), fields.next())
        {
            if filters.iter().any(|name| name == value) {
                found.insert(path.to_owned());
            }
        }
    }
    found
}

/// Whether `path` below `dir` is read without the filter the repository has for it.
#[must_use]
pub fn is_read_unfiltered(dir: &Path, path: &str) -> bool {
    let filters = guard_env(dir, GitUse::Read, Reach::ALL).left_out;
    !with_filter(dir, &filters, &[path]).is_empty()
}
