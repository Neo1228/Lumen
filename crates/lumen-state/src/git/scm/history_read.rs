//! Reading history, commit detail, stashes and branches: parsers (pure, unit-tested) and the
//! worker-thread reads the depth views poll from `tick`.

use std::path::Path;
use std::time::Duration;

use lumen_core::jobs::{Job, JobPoll};

use super::history::{DepthJob, DepthRead};
use crate::State;
use lumen_git::scm::git_text;
use lumen_git::scm::graph;
use lumen_git::scm::graph::GraphInput;
use lumen_git::scm::history::{
    BranchInfo, CommitDetail, CommitRef, CommitRow, DepthConfirm, HistoryLoad, RefKind, ScmView,
    StashEntry,
};
use lumen_git::scm::{parse_name_status, parse_numstat};

const FS: char = '\u{1f}';
const RS: char = '\u{1e}';
/// Commits read per page of the History view.
pub(crate) const HISTORY_PAGE: usize = 120;

/// Parse the decoration list of `%D`.
pub(crate) fn parse_refs(raw: &str) -> Vec<CommitRef> {
    let mut refs = Vec::new();
    for part in raw.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        if let Some(branch) = part.strip_prefix("HEAD -> ") {
            refs.push(CommitRef {
                name: branch.to_owned(),
                kind: RefKind::Head,
            });
        } else if part == "HEAD" {
            refs.push(CommitRef {
                name: "HEAD".to_owned(),
                kind: RefKind::Head,
            });
        } else if let Some(tag) = part.strip_prefix("tag: ") {
            refs.push(CommitRef {
                name: tag.to_owned(),
                kind: RefKind::Tag,
            });
        } else if part.ends_with("/HEAD") {
            continue;
        } else if part.contains('/') && !part.starts_with("refs/") {
            // `origin/main`: a remote branch (a local branch named `a/b` shows the same;
            // the distinction only changes a colour).
            refs.push(CommitRef {
                name: part.to_owned(),
                kind: RefKind::Remote,
            });
        } else {
            refs.push(CommitRef {
                name: part.to_owned(),
                kind: RefKind::Branch,
            });
        }
    }
    refs
}

/// Parse `git log --format=%H%x1f%P%x1f%an%x1f%at%x1f%D%x1f%s%x1e`.
pub(crate) fn parse_log(out: &str) -> Vec<CommitRow> {
    let mut rows = Vec::new();
    let mut inputs = Vec::new();
    for record in out.split(RS) {
        let record = record.trim_matches(['\n', '\r']);
        if record.is_empty() {
            continue;
        }
        let mut f = record.split(FS);
        let (Some(id), Some(parents), Some(author), Some(time), Some(deco), Some(subject)) =
            (f.next(), f.next(), f.next(), f.next(), f.next(), f.next())
        else {
            continue;
        };
        let parents: Vec<String> = parents.split_whitespace().map(str::to_owned).collect();
        inputs.push(GraphInput {
            id: id.to_owned(),
            parents: parents.clone(),
        });
        rows.push(CommitRow {
            id: id.to_owned(),
            parents,
            author: author.to_owned(),
            time: time.trim().parse().unwrap_or(0),
            refs: parse_refs(deco),
            subject: subject.to_owned(),
            graph: Default::default(),
        });
    }
    for (row, laid) in rows.iter_mut().zip(graph::layout(&inputs)) {
        row.graph = laid;
    }
    rows
}

/// Parse `git stash list --format=%gd%x1f%gs%x1f%at`.
pub(crate) fn parse_stashes(out: &str) -> Vec<StashEntry> {
    out.lines()
        .filter_map(|line| {
            let mut f = line.split(FS);
            let name = f.next()?;
            let subject = f.next()?;
            let time = f.next().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
            let id = f.next().unwrap_or_default().trim().to_owned();
            let index = name
                .strip_prefix("stash@{")?
                .strip_suffix('}')?
                .parse()
                .ok()?;
            // "WIP on main: abc1234 subject" or "On main: message".
            let (branch, message) = subject
                .strip_prefix("WIP on ")
                .or_else(|| subject.strip_prefix("On "))
                .and_then(|rest| rest.split_once(": "))
                .map_or((String::new(), subject.to_owned()), |(b, m)| {
                    (b.to_owned(), m.to_owned())
                });
            Some(StashEntry {
                index,
                id,
                branch,
                message,
                time,
            })
        })
        .collect()
}

/// Parse `git for-each-ref --format=%(HEAD)%1f%(refname)%1f%(refname:short)%1f%(upstream:short)%1f%(upstream:track,nobracket)%1f%(contents:subject)%1f%(committerdate:unix)`.
pub(crate) fn parse_branches(out: &str) -> Vec<BranchInfo> {
    let mut branches: Vec<BranchInfo> = out
        .lines()
        .filter_map(|line| {
            let mut f = line.split(FS);
            let head = f.next()?;
            let full = f.next()?;
            let short = f.next()?;
            let upstream = f.next()?;
            let track = f.next()?;
            let subject = f.next()?;
            let time = f.next().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
            let remote = full.starts_with("refs/remotes/");
            if remote && short.ends_with("/HEAD") {
                return None;
            }
            let (mut ahead, mut behind) = (0, 0);
            for part in track.split(',') {
                let part = part.trim();
                if let Some(n) = part.strip_prefix("ahead ") {
                    ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix("behind ") {
                    behind = n.parse().unwrap_or(0);
                }
            }
            let id = f.next().unwrap_or_default().trim().to_owned();
            Some(BranchInfo {
                id,
                name: short.to_owned(),
                current: head.trim() == "*",
                remote,
                upstream: (!upstream.is_empty()).then(|| upstream.to_owned()),
                ahead,
                behind,
                subject: subject.to_owned(),
                time,
            })
        })
        .collect();
    // Current first, then local by recency, then remotes by name.
    branches.sort_by(|a, b| {
        b.current
            .cmp(&a.current)
            .then(a.remote.cmp(&b.remote))
            .then_with(|| {
                if a.remote {
                    a.name.cmp(&b.name)
                } else {
                    b.time.cmp(&a.time).then(a.name.cmp(&b.name))
                }
            })
    });
    branches
}

/// Parse the header of `git show -s --format=%H%x1f%an%x1f%ae%x1f%at%x1f%B`.
pub(crate) fn parse_detail_header(out: &str) -> Option<(String, String, String, i64, String)> {
    let mut f = out.splitn(5, FS);
    let id = f.next()?.trim().to_owned();
    let author = f.next()?.to_owned();
    let email = f.next()?.to_owned();
    let time = f.next()?.trim().parse().unwrap_or(0);
    let message = f.next().unwrap_or("").trim_end().to_owned();
    Some((id, author, email, time, message))
}

pub(crate) fn read_history(
    root: &Path,
    limit: usize,
    current_only: bool,
    timeout: Duration,
) -> Result<Vec<CommitRow>, String> {
    let count = format!("--max-count={}", limit + 1);
    let mut args = vec!["log", "--topo-order", "--no-color", &count];
    if !current_only {
        args.extend(["--branches", "--remotes", "--tags"]);
    }
    args.extend(["HEAD", "--format=%H%x1f%P%x1f%an%x1f%at%x1f%D%x1f%s%x1e"]);
    match git_text(root, &args, timeout) {
        Ok(out) => Ok(parse_log(&out)),
        Err(err) => {
            let said = err.to_string();
            // No commit yet: an empty history, not a failure.
            if said.contains("does not have any commits") || said.contains("unknown revision") {
                Ok(Vec::new())
            } else {
                Err(said)
            }
        }
    }
}

pub(crate) fn read_detail(
    root: &Path,
    id: &str,
    timeout: Duration,
) -> Result<CommitDetail, String> {
    let head = git_text(
        root,
        &[
            "show",
            "-s",
            "--no-color",
            "--format=%H%x1f%an%x1f%ae%x1f%at%x1f%B",
            id,
        ],
        timeout,
    )
    .map_err(|e| e.to_string())?;
    let (full, author, email, time, message) =
        parse_detail_header(&head).ok_or_else(|| lumen_i18n::tr("korean.msg.unreadable_commit"))?;
    let base = [
        "diff-tree",
        "--no-commit-id",
        "--root",
        "-r",
        "-M",
        "-m",
        "--first-parent",
        "--no-color",
    ];
    let mut numstat: Vec<&str> = base.to_vec();
    numstat.extend(["--numstat", "-z", id]);
    let mut names: Vec<&str> = base.to_vec();
    names.extend(["--name-status", "-z", id]);
    let counts = git_text(root, &numstat, timeout)
        .map(|out| parse_numstat(&out))
        .unwrap_or_default();
    let files = git_text(root, &names, timeout)
        .map(|out| parse_name_status(&out, &counts))
        .map_err(|e| e.to_string())?;
    Ok(CommitDetail {
        id: full,
        author,
        email,
        time,
        message,
        files,
        load: HistoryLoad::Ready,
    })
}

pub(crate) fn read_stashes(root: &Path, timeout: Duration) -> Result<Vec<StashEntry>, String> {
    git_text(
        root,
        &["stash", "list", "--format=%gd%x1f%gs%x1f%at%x1f%H"],
        timeout,
    )
    .map(|out| parse_stashes(&out))
    .map_err(|e| e.to_string())
}

pub(crate) fn read_branches(root: &Path, timeout: Duration) -> Result<Vec<BranchInfo>, String> {
    git_text(
        root,
        &[
            "for-each-ref",
            "--format=%(HEAD)%1f%(refname)%1f%(refname:short)%1f%(upstream:short)%1f%(upstream:track,nobracket)%1f%(contents:subject)%1f%(committerdate:unix)%1f%(objectname)",
            "refs/heads",
            "refs/remotes",
        ],
        timeout,
    )
    .map(|out| parse_branches(&out))
    .map_err(|e| e.to_string())
}

impl State {
    pub(crate) fn depth_spawn(
        &mut self,
        work: impl FnOnce(&Path, Duration) -> DepthRead + Send + 'static,
    ) {
        if self.scm.pinned {
            return;
        }
        let root = self.scm_root();
        let timeout = self.ws.shell_timeout;
        self.scm.depth.jobs.push(DepthJob {
            cwd: self.ws.cwd.clone(),
            job: Job::spawn(lumen_i18n::inherit(move || work(&root, timeout))),
        });
    }

    /// Switch the Source Control tab's sub-view; History, Stashes and Branches read on entry.
    pub fn scm_set_view(&mut self, view: ScmView) {
        self.scm.menu = None;
        self.scm.depth.confirm = None;
        self.scm.depth.branch_edit = None;
        self.scm.filter.set_text("");
        self.scm.filter_open = false;
        if self.scm.depth.view != view {
            self.scm.depth.view = view;
            self.scm.depth.scroll = 0.0;
        }
        self.scm_depth_refresh();
    }

    /// Read what the current sub-view shows.
    pub fn scm_depth_refresh(&mut self) {
        match self.scm.depth.view {
            ScmView::Changes => self.scm_refresh_now(),
            ScmView::History => self.scm_history_refresh(),
            ScmView::Stashes => {
                self.scm.depth.stashes_load = HistoryLoad::Loading;
                self.depth_spawn(|root, t| DepthRead::Stashes(read_stashes(root, t)));
            }
            ScmView::Branches => {
                self.scm.depth.branches_load = HistoryLoad::Loading;
                self.depth_spawn(|root, t| DepthRead::Branches(read_branches(root, t)));
            }
        }
    }

    /// Read the lists built from refs again, keeping what is on screen until the answer lands.
    pub(crate) fn scm_reread_ref_lists(&mut self) {
        match self.scm.depth.view {
            ScmView::Changes => {}
            ScmView::History if self.scm.depth.history_limit > 0 => {
                let limit = self.scm.depth.history_limit;
                let current = self.scm.depth.history_current_only;
                self.depth_spawn(move |root, t| {
                    DepthRead::History(read_history(root, limit, current, t))
                });
            }
            ScmView::History => {}
            ScmView::Stashes => {
                self.depth_spawn(|root, t| DepthRead::Stashes(read_stashes(root, t)));
            }
            ScmView::Branches => {
                self.depth_spawn(|root, t| DepthRead::Branches(read_branches(root, t)));
            }
        }
        if !self.scm.refs.is_empty() {
            self.scm_load_refs();
        }
    }

    /// Read the recent commits again (the first page, or as many as were loaded).
    pub fn scm_history_refresh(&mut self) {
        if self.scm.depth.history_limit == 0 {
            self.scm.depth.history_limit = HISTORY_PAGE;
        }
        self.scm.depth.history_load = HistoryLoad::Loading;
        let limit = self.scm.depth.history_limit;
        let current = self.scm.depth.history_current_only;
        self.depth_spawn(move |root, t| DepthRead::History(read_history(root, limit, current, t)));
    }

    /// Switch the graph between every branch and the current branch only.
    pub fn scm_history_toggle_scope(&mut self) {
        self.scm.depth.history_current_only = !self.scm.depth.history_current_only;
        self.scm.depth.scroll = 0.0;
        self.scm_history_refresh();
    }

    /// Read another page of commits.
    pub fn scm_history_more(&mut self) {
        self.scm.depth.history_limit += HISTORY_PAGE;
        self.scm_history_refresh();
    }

    /// Open the detail of a commit (a second click on it closes it).
    pub fn scm_select_commit(&mut self, id: &str) {
        if self.scm.depth.selected_commit.as_deref() == Some(id) {
            self.scm.depth.selected_commit = None;
            self.scm.depth.detail = None;
            self.scm.depth.scroll = self.scm.depth.saved_scroll;
            return;
        }
        self.scm.depth.saved_scroll = self.scm.depth.scroll;
        self.scm.depth.scroll = 0.0;
        self.scm.depth.selected_commit = Some(id.to_owned());
        self.scm.depth.detail = None;
        let id = id.to_owned();
        self.depth_spawn(move |root, t| DepthRead::Detail(id.clone(), read_detail(root, &id, t)));
    }

    /// Retry loading the selected commit's detail after a failed read.
    pub fn scm_retry_commit_detail(&mut self) {
        let Some(id) = self.scm.depth.selected_commit.clone() else {
            return;
        };
        self.scm.depth.detail = None;
        let read_id = id.clone();
        self.depth_spawn(move |root, t| {
            DepthRead::Detail(id.clone(), read_detail(root, &read_id, t))
        });
    }

    /// Land finished reads. `true` when something on screen changed.
    pub(crate) fn poll_depth(&mut self) -> bool {
        let mut changed = false;
        let jobs = std::mem::take(&mut self.scm.depth.jobs);
        for running in jobs {
            match running.job.poll() {
                JobPoll::Pending => self.scm.depth.jobs.push(running),
                JobPoll::Lost => {}
                JobPoll::Done(read) => {
                    if running.cwd == self.ws.cwd {
                        self.apply_depth_read(read);
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    fn apply_depth_read(&mut self, read: DepthRead) {
        let depth = &mut self.scm.depth;
        match read {
            DepthRead::History(Ok(mut rows)) => {
                depth.history_more = rows.len() > depth.history_limit;
                rows.truncate(depth.history_limit);
                depth.commits = rows;
                depth.history_load = HistoryLoad::Ready;
            }
            DepthRead::History(Err(e)) => {
                depth.history_load = HistoryLoad::Failed(lumen_i18n::error_text::localize(&e))
            }
            DepthRead::Detail(id, result) => {
                if depth.selected_commit.as_deref() == Some(id.as_str()) {
                    depth.detail = Some(match result {
                        Ok(detail) => detail,
                        Err(e) => CommitDetail {
                            id,
                            author: String::new(),
                            email: String::new(),
                            time: 0,
                            message: String::new(),
                            files: Vec::new(),
                            load: HistoryLoad::Failed(lumen_i18n::error_text::localize(&e)),
                        },
                    });
                }
            }
            DepthRead::Stashes(Ok(list)) => {
                // A waiting drop follows its stash to the row it has now.
                if let Some(DepthConfirm::DropStash(_)) = depth.confirm {
                    depth.confirm = list
                        .iter()
                        .find(|s| Some(&s.id) == depth.confirm_id.as_ref())
                        .map(|s| DepthConfirm::DropStash(s.index));
                }
                depth.stashes = list;
                depth.stashes_load = HistoryLoad::Ready;
            }
            DepthRead::Stashes(Err(e)) => {
                depth.stashes_load = HistoryLoad::Failed(lumen_i18n::error_text::localize(&e))
            }
            DepthRead::Branches(Ok(list)) => {
                depth.branches = list;
                depth.branches_load = HistoryLoad::Ready;
            }
            DepthRead::Branches(Err(e)) => {
                depth.branches_load = HistoryLoad::Failed(lumen_i18n::error_text::localize(&e))
            }
            DepthRead::PrFacts(result) => self.apply_pr_facts(result),
            DepthRead::Scope(scope, result) => self.apply_scope_read(scope, result),
        }
    }

    /// Scroll the active sub-view's list.
    pub fn scm_depth_scroll_by(&mut self, delta: f32) {
        let (content, view) = self.scm.depth.extent.get();
        let max = (content - view).max(0.0);
        self.scm.depth.scroll = (self.scm.depth.scroll - delta).clamp(0.0, max);
    }

    /// The view reports the list height and its window.
    pub fn report_scm_depth_extent(&self, content_h: f32, view_h: f32) {
        if content_h.is_finite() && view_h.is_finite() && view_h > 0.0 {
            self.scm.depth.extent.set((content_h, view_h));
        }
    }

    /// Copy a commit's full hash.
    pub fn scm_copy_commit_id(&mut self, id: &str) {
        self.status = crate::status::StatusMessage::from(if self.clipboard_set(id) {
            lumen_i18n::tr("git.commit.copied")
        } else {
            crate::status::copy_failed().to_owned()
        });
    }

    /// Open the diff of a file of the open commit.
    pub fn scm_open_commit_file(&mut self, index: usize) {
        let Some(detail) = self.scm.depth.detail.as_ref() else {
            return;
        };
        let (id, entry) = (detail.id.clone(), detail.files.get(index).cloned());
        let Some(entry) = entry else { return };
        self.open_diff_for(
            &entry.path,
            entry.old_path.as_deref(),
            lumen_git::diff::DiffSource::Commit(id),
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refs_split_by_kind() {
        let refs = parse_refs("HEAD -> main, origin/main, origin/HEAD, tag: v1.0, topic");
        let kinds: Vec<_> = refs.iter().map(|r| (r.name.as_str(), r.kind)).collect();
        assert_eq!(
            kinds,
            vec![
                ("main", RefKind::Head),
                ("origin/main", RefKind::Remote),
                ("v1.0", RefKind::Tag),
                ("topic", RefKind::Branch),
            ]
        );
    }

    #[test]
    fn stash_lines_parse_branch_and_message() {
        let out = "stash@{0}\u{1f}On main: save work\u{1f}1700000000\nstash@{1}\u{1f}WIP on dev: abc1234 fix\u{1f}1690000000\n";
        let list = parse_stashes(out);
        assert_eq!(list.len(), 2);
        assert_eq!(
            (list[0].branch.as_str(), list[0].message.as_str()),
            ("main", "save work")
        );
        assert_eq!(list[1].branch, "dev");
        assert_eq!(list[1].name(), "stash@{1}");
    }

    #[test]
    fn branches_sort_current_first_and_parse_track() {
        let f = FS;
        let out = format!(
            "{f}refs/heads/old{f}old{f}{f}{f}s{f}100\n*{f}refs/heads/main{f}main{f}origin/main{f}ahead 2, behind 1{f}top{f}50\n{f}refs/remotes/origin/HEAD{f}origin/HEAD{f}{f}{f}x{f}1\n{f}refs/remotes/origin/main{f}origin/main{f}{f}{f}y{f}1\n"
        );
        let list = parse_branches(&out);
        let names: Vec<_> = list.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["main", "old", "origin/main"]);
        assert_eq!((list[0].ahead, list[0].behind), (2, 1));
        assert!(list[2].remote);
    }
}
