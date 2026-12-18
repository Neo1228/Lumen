//! Multi-repo project grouping: persisted project registry with repo members,
//! active-project selection, and bounded git status probing.

use crate::error::WorkspaceError;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::Duration;

use lumen_core::proc::{self, CaptureLimits, WaitOutcome};

use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "projects.json";
const MAX_NAME_CHARS: usize = 64;
const MAX_BASE_REF_CHARS: usize = 128;
const MAX_STATUS_BYTES: usize = 64 * 1024;
/// Longest `git status` failure detail shown in a workspace error, in characters.
const MAX_STATUS_DETAIL_CHARS: usize = 512;
const MAX_STORE_BYTES: u64 = 4 * 1024 * 1024;
const GIT_TIMEOUT: Duration = Duration::from_secs(5);
const GIT_OUTPUT_GRACE: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RepoMember {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub base_ref: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub task_root: String,
    pub members: Vec<RepoMember>,
}

#[derive(Clone, Debug, Default)]
pub struct ProjectStore {
    pub data_dir: PathBuf,
    pub projects: Vec<Project>,
    pub active: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct StoreFile {
    #[serde(default)]
    projects: Vec<Project>,
    #[serde(default)]
    active: Option<String>,
}

pub fn load(data_dir: &Path) -> ProjectStore {
    let empty = ProjectStore {
        data_dir: data_dir.to_path_buf(),
        projects: Vec::new(),
        active: None,
    };
    let path = data_dir.join(FILE_NAME);
    let Ok(file) = fs::File::open(&path) else {
        return empty;
    };
    let mut text = String::new();
    if file
        .take(MAX_STORE_BYTES.saturating_add(1))
        .read_to_string(&mut text)
        .is_err()
        || text.len() as u64 > MAX_STORE_BYTES
    {
        return empty;
    }
    match serde_json::from_str::<StoreFile>(&text) {
        Ok(file) => {
            let mut seen = std::collections::HashSet::new();
            let mut projects: Vec<Project> = Vec::with_capacity(file.projects.len());
            for project in file.projects {
                if !project.id.trim().is_empty() && seen.insert(project.id.clone()) {
                    projects.push(project);
                }
            }
            let active = file
                .active
                .filter(|id| projects.iter().any(|project| project.id == *id));
            ProjectStore {
                data_dir: data_dir.to_path_buf(),
                projects,
                active,
            }
        }
        Err(_) => {
            lumen_core::fsutil::preserve_corrupt(&path);
            empty
        }
    }
}

pub fn save(store: &ProjectStore) -> Result<(), String> {
    if !store.data_dir.as_os_str().is_empty() {
        fs::create_dir_all(&store.data_dir)
            .map_err(|error| format!("failed to create data directory: {error}"))?;
    }
    let file = StoreFile {
        projects: store.projects.clone(),
        active: store.active.clone(),
    };
    let mut text = serde_json::to_string_pretty(&file)
        .map_err(|error| format!("failed to serialize projects: {error}"))?;
    text.push('\n');
    lumen_core::fsutil::write_atomic(&store.data_dir.join(FILE_NAME), text)
        .map_err(|error| format!("failed to write projects file: {error}"))
}

pub fn create(store: &mut ProjectStore, name: &str, task_root: &str) -> Result<Project, String> {
    let name = name.trim();
    let name_len = name.chars().count();
    if name_len == 0 || name_len > MAX_NAME_CHARS {
        return Err(format!(
            "project name must be 1..{MAX_NAME_CHARS} characters"
        ));
    }
    let lowered = name.to_lowercase();
    if store
        .projects
        .iter()
        .any(|project| project.name.to_lowercase() == lowered)
    {
        return Err(format!("project name already exists: {name}"));
    }
    if !Path::new(task_root).is_dir() {
        return Err(format!("task root is not a directory: {task_root}"));
    }
    let base = slugify(name);
    let mut id = base.clone();
    let mut suffix = 2u64;
    while store.projects.iter().any(|project| project.id == id) {
        id = format!("{base}-{suffix}");
        suffix = suffix.saturating_add(1);
    }
    let project = Project {
        id,
        name: name.to_owned(),
        task_root: task_root.to_owned(),
        members: Vec::new(),
    };
    store.projects.push(project.clone());
    Ok(project)
}

pub fn add_member(
    store: &mut ProjectStore,
    selector: &str,
    name: &str,
    path: &str,
    base_ref: &str,
) -> Result<RepoMember, String> {
    let Some(project_id) = resolve(store, selector).map(|project| project.id.clone()) else {
        return Err(format!("project not found: {selector}"));
    };
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(format!(
            "member name must be 1..{MAX_NAME_CHARS} characters"
        ));
    }
    let base_ref = base_ref.trim();
    if base_ref.chars().count() > MAX_BASE_REF_CHARS {
        return Err(format!(
            "base ref must be at most {MAX_BASE_REF_CHARS} characters"
        ));
    }
    let path_ref = Path::new(path);
    if !path_ref.is_dir() {
        return Err(format!("repo path is not a directory: {path}"));
    }
    let Some(project) = store
        .projects
        .iter_mut()
        .find(|project| project.id == project_id)
    else {
        return Err(format!("project not found: {selector}"));
    };
    let lowered_member = name.to_lowercase();
    if project
        .members
        .iter()
        .any(|member| member.name.trim().to_lowercase() == lowered_member)
    {
        return Err(format!(
            "member name already exists in project {}: {name}",
            project.name
        ));
    }
    let resolved_path = match fs::canonicalize(path_ref) {
        Ok(canonical) => canonical.to_string_lossy().into_owned(),
        Err(_) => path.to_owned(),
    };
    let member = RepoMember {
        name: name.to_owned(),
        path: resolved_path,
        base_ref: base_ref.to_owned(),
    };
    project.members.push(member.clone());
    Ok(member)
}

#[cfg(test)]
pub(crate) fn remove_member(
    store: &mut ProjectStore,
    selector: &str,
    member: &str,
) -> Result<(), String> {
    let Some(project_id) = resolve(store, selector).map(|project| project.id.clone()) else {
        return Err(format!("project not found: {selector}"));
    };
    let Some(project) = store
        .projects
        .iter_mut()
        .find(|project| project.id == project_id)
    else {
        return Err(format!("project not found: {selector}"));
    };
    let target = member.trim();
    if target.is_empty() {
        return Err("member name must not be empty".to_owned());
    }
    let lowered_target = target.to_lowercase();
    let Some(index) = project
        .members
        .iter()
        .position(|entry| entry.name.trim().to_lowercase() == lowered_target)
    else {
        return Err(format!(
            "member not found in project {}: {member}",
            project.name
        ));
    };
    project.members.remove(index);
    Ok(())
}

pub fn set_active(store: &mut ProjectStore, selector: Option<&str>) -> Result<(), String> {
    let Some(selector) = selector else {
        store.active = None;
        return Ok(());
    };
    let Some(project_id) = resolve(store, selector).map(|project| project.id.clone()) else {
        return Err(format!("project not found: {selector}"));
    };
    store.active = Some(project_id);
    Ok(())
}

pub fn resolve<'a>(store: &'a ProjectStore, selector: &str) -> Option<&'a Project> {
    let selector = selector.trim();
    if selector.is_empty() {
        return None;
    }
    if let Some(project) = store.projects.iter().find(|project| project.id == selector) {
        return Some(project);
    }
    let lowered = selector.to_lowercase();
    store
        .projects
        .iter()
        .find(|project| project.name.trim().to_lowercase() == lowered)
}

struct GitRun {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Run `git -C path args` bounded by `GIT_TIMEOUT` with both streams capped at
/// `MAX_STATUS_BYTES`. `what` names the command in error messages.
fn run_git(path: &str, args: &[&str], what: &str) -> Result<GitRun, WorkspaceError> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(path)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = proc::spawn_group(&mut command)
        .map_err(|error| format!("failed to run {what}: {error}"))?;
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout: GIT_TIMEOUT,
            max_bytes: MAX_STATUS_BYTES,
            grace: GIT_OUTPUT_GRACE,
            timeout_grace: GIT_OUTPUT_GRACE,
        },
    );
    match captured.outcome {
        WaitOutcome::Exited(_) if captured.incomplete => {
            Err(format!("{what} output was not fully read").into())
        }
        WaitOutcome::Exited(status) => Ok(GitRun {
            status,
            stdout: captured.stdout,
            stderr: captured.stderr,
        }),
        WaitOutcome::TimedOut => {
            Err(format!("{what} timed out after {}s", GIT_TIMEOUT.as_secs()).into())
        }
        WaitOutcome::Failed(error) => Err(format!("failed to wait for {what}: {error}").into()),
    }
}

fn git_top_level(path: &str) -> Result<String, WorkspaceError> {
    let run = run_git(path, lumen_core::git::REV_PARSE_TOPLEVEL, "git rev-parse")?;
    if !run.status.success() {
        return Err(WorkspaceError::Message(
            "path is not a git repository".to_owned(),
        ));
    }
    Ok(String::from_utf8_lossy(&run.stdout).into_owned())
}

pub fn member_status(member: &RepoMember) -> Result<String, WorkspaceError> {
    let top = git_top_level(&member.path)?;
    let top_path = fs::canonicalize(top.trim())
        .map_err(|error| format!("could not resolve repo root: {error}"))?;
    let member_path = fs::canonicalize(&member.path)
        .map_err(|error| format!("could not resolve member path: {error}"))?;
    if top_path != member_path {
        return Err(WorkspaceError::Message(
            "member path is not a git repository root".to_owned(),
        ));
    }
    let run = run_git(
        &member.path,
        lumen_core::git::STATUS_PORCELAIN,
        "git status",
    )?;
    if !run.status.success() {
        let code = run
            .status
            .code()
            .map(|code| code.to_string())
            .unwrap_or_else(|| "signal".to_owned());
        let detail: String = String::from_utf8_lossy(&run.stderr)
            .trim()
            .chars()
            .take(MAX_STATUS_DETAIL_CHARS)
            .collect();
        if detail.is_empty() {
            return Err(format!("git status failed with exit code {code}").into());
        }
        return Err(format!("git status failed with exit code {code}: {detail}").into());
    }
    Ok(String::from_utf8_lossy(&run.stdout).into_owned())
}

pub fn summary(store: &ProjectStore) -> String {
    if store.projects.is_empty() {
        return "No projects".to_owned();
    }
    let mut lines = Vec::with_capacity(store.projects.len());
    for project in &store.projects {
        let marker = if store.active.as_deref() == Some(project.id.as_str()) {
            "*"
        } else {
            " "
        };
        let count = project.members.len();
        let noun = if count == 1 { "member" } else { "members" };
        lines.push(format!(
            "{marker} {} [{}]: {count} {noun}",
            project.name, project.id
        ));
    }
    lines.join("\n")
}

fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut pending_dash = false;
    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            pending_dash = false;
            slug.push(character.to_ascii_lowercase());
        } else {
            pending_dash = true;
        }
    }
    if slug.is_empty() {
        "project".to_owned()
    } else {
        slug
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    fn temp_dir(tag: &str) -> TestDir {
        TestDir::new(tag)
    }

    #[test]
    fn create_validates_names_roots_and_slugs() {
        let root = temp_dir("create");
        let data = root.join("data");
        let mut store = load(&data);
        assert!(store.projects.is_empty());
        assert!(store.active.is_none());
        assert_eq!(store.data_dir, data);

        let root_text = root.to_string_lossy().into_owned();
        assert!(create(&mut store, "", &root_text).is_err());
        assert!(create(&mut store, "   ", &root_text).is_err());
        assert!(create(&mut store, &"x".repeat(65), &root_text).is_err());
        let missing = root.join("missing");
        assert!(create(&mut store, "Missing", &missing.to_string_lossy()).is_err());
        let file = root.join("file.txt");
        let _ = fs::write(&file, "x");
        assert!(create(&mut store, "FileRoot", &file.to_string_lossy()).is_err());

        let created = create(&mut store, "  My Project!  ", &root_text);
        assert!(created.is_ok());
        let Ok(project) = created else {
            return;
        };
        assert_eq!(project.name, "My Project!");
        assert_eq!(project.id, "my-project");
        assert_eq!(project.task_root, root_text);
        assert!(project.members.is_empty());
        assert!(create(&mut store, "my project!", &root_text).is_err());

        let created = create(&mut store, "my-project", &root_text);
        assert!(created.is_ok());
        let Ok(second) = created else {
            return;
        };
        assert_eq!(second.id, "my-project-2");

        let created = create(&mut store, "!!!", &root_text);
        assert!(created.is_ok());
        let Ok(third) = created else {
            return;
        };
        assert_eq!(third.id, "project");

        let max_name = "a".repeat(64);
        assert!(create(&mut store, &max_name, &root_text).is_ok());
        assert_eq!(store.projects.len(), 4);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn adds_validates_and_removes_members() {
        let root = temp_dir("members");
        let data = root.join("data");
        let mut store = load(&data);
        let root_text = root.to_string_lossy().into_owned();
        assert!(create(&mut store, "Alpha", &root_text).is_ok());

        let api = root.join("api");
        let web = root.join("web");
        let _ = fs::create_dir_all(&api);
        let _ = fs::create_dir_all(&web);
        let api_text = api.to_string_lossy().into_owned();
        let web_text = web.to_string_lossy().into_owned();

        let added = add_member(&mut store, "Alpha", "api", &api_text, "main");
        assert!(added.is_ok());
        let Ok(member) = added else {
            return;
        };
        assert_eq!(member.name, "api");
        assert_eq!(member.base_ref, "main");
        assert!(Path::new(&member.path).is_dir());
        if let Ok(canonical) = fs::canonicalize(&api) {
            assert_eq!(member.path, canonical.to_string_lossy());
        }

        assert!(add_member(&mut store, "alpha", "API", &api_text, "main").is_err());
        assert!(add_member(&mut store, "alpha", "", &api_text, "main").is_err());
        assert!(add_member(&mut store, "alpha", "api2", "", "main").is_err());
        let missing = root.join("missing");
        assert!(
            add_member(
                &mut store,
                "alpha",
                "bad",
                &missing.to_string_lossy(),
                "main"
            )
            .is_err()
        );
        let file = root.join("file.txt");
        let _ = fs::write(&file, "x");
        assert!(add_member(&mut store, "alpha", "bad2", &file.to_string_lossy(), "main").is_err());
        assert!(add_member(&mut store, "alpha", "longref", &web_text, &"r".repeat(129)).is_err());
        assert!(add_member(&mut store, "nope", "x", &web_text, "main").is_err());
        assert!(add_member(&mut store, "alpha", "longref", &web_text, &"r".repeat(128)).is_ok());
        assert!(add_member(&mut store, "alpha", "longref", &web_text, "dev").is_err());
        assert_eq!(store.projects[0].members.len(), 2);

        assert!(remove_member(&mut store, "alpha", "missing").is_err());
        assert!(remove_member(&mut store, "nope", "api").is_err());
        assert!(remove_member(&mut store, "alpha", "API").is_ok());
        assert_eq!(store.projects[0].members.len(), 1);
        assert_eq!(store.projects[0].members[0].name, "longref");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn persists_reloads_active_project_and_handles_corruption() {
        let root = temp_dir("persist");
        let data = root.join("nested").join("data");
        let root_text = root.to_string_lossy().into_owned();
        let mut store = load(&data);
        assert!(create(&mut store, "Alpha", &root_text).is_ok());
        let repo = root.join("repo");
        let _ = fs::create_dir_all(&repo);
        assert!(add_member(&mut store, "alpha", "repo", &repo.to_string_lossy(), "main").is_ok());
        assert!(set_active(&mut store, Some("ALPHA")).is_ok());
        assert_eq!(store.active.as_deref(), Some("alpha"));
        assert!(save(&store).is_ok());

        let reloaded = load(&data);
        assert_eq!(reloaded.projects.len(), 1);
        assert_eq!(reloaded.projects, store.projects);
        assert_eq!(reloaded.active.as_deref(), Some("alpha"));
        assert_eq!(reloaded.data_dir, data);
        let active = reloaded
            .active
            .as_deref()
            .and_then(|id| resolve(&reloaded, id));
        assert!(active.is_some());
        if let Some(project) = active {
            assert_eq!(project.name, "Alpha");
            assert_eq!(project.members.len(), 1);
        }

        let mut cleared = reloaded;
        assert!(set_active(&mut cleared, None).is_ok());
        assert!(cleared.active.is_none());
        assert!(save(&cleared).is_ok());
        let reloaded_clear = load(&data);
        assert!(reloaded_clear.active.is_none());

        assert!(fs::write(data.join(FILE_NAME), "{not valid json").is_ok());
        let corrupt = load(&data);
        assert!(corrupt.projects.is_empty());
        assert!(corrupt.active.is_none());
        assert_eq!(corrupt.data_dir, data);
        let kept = fs::read_to_string(lumen_core::fsutil::corrupt_copy_path(&data.join(FILE_NAME)));
        assert_eq!(kept.unwrap_or_default(), "{not valid json");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn load_clears_dangling_active_and_dedupes_ids() {
        let root = temp_dir("load-normalize");
        let body = r#"{
            "projects": [
                {"id": "p1", "name": "One", "task_root": "/tmp", "members": []},
                {"id": "p1", "name": "Duplicate", "task_root": "/tmp", "members": []}
            ],
            "active": "missing"
        }"#;
        let _ = fs::write(root.join(FILE_NAME), body);
        let store = load(&root);
        assert_eq!(store.projects.len(), 1);
        assert_eq!(store.projects[0].name, "One");
        assert!(store.active.is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn load_drops_empty_ids_and_keeps_first_duplicate() {
        let root = temp_dir("load-empty-id");
        let body = r#"{
            "projects": [
                {"id": "", "name": "Blank", "task_root": "/tmp", "members": []},
                {"id": "  ", "name": "Spaces", "task_root": "/tmp", "members": []},
                {"id": "p1", "name": "One", "task_root": "/tmp", "members": []}
            ],
            "active": "p1"
        }"#;
        let _ = fs::write(root.join(FILE_NAME), body);
        let store = load(&root);
        assert_eq!(store.projects.len(), 1);
        assert_eq!(store.projects[0].id, "p1");
        assert_eq!(store.active.as_deref(), Some("p1"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn resolves_projects_and_summarizes() {
        let root = temp_dir("resolve");
        let data = root.join("data");
        let mut store = load(&data);
        assert_eq!(summary(&store), "No projects");
        let root_text = root.to_string_lossy().into_owned();
        assert!(create(&mut store, "Alpha", &root_text).is_ok());
        assert!(create(&mut store, "Beta Two", &root_text).is_ok());

        assert_eq!(
            resolve(&store, "alpha").map(|p| p.id.as_str()),
            Some("alpha")
        );
        assert_eq!(
            resolve(&store, "ALPHA").map(|p| p.id.as_str()),
            Some("alpha")
        );
        assert_eq!(
            resolve(&store, "beta two").map(|p| p.id.as_str()),
            Some("beta-two")
        );
        assert_eq!(
            resolve(&store, "alpha").map(|p| p.name.as_str()),
            Some("Alpha")
        );
        assert!(resolve(&store, "gamma").is_none());
        assert!(resolve(&store, "").is_none());

        assert!(set_active(&mut store, Some("gamma")).is_err());
        assert!(store.active.is_none());
        assert!(set_active(&mut store, Some("beta two")).is_ok());
        assert_eq!(store.active.as_deref(), Some("beta-two"));
        let text = summary(&store);
        assert!(text.contains("Alpha"));
        assert!(text.contains("Beta Two"));
        assert!(text.contains("* Beta Two"));
        assert!(!text.contains("* Alpha"));
        let repo = root.join("repo");
        let _ = fs::create_dir_all(&repo);
        assert!(add_member(&mut store, "beta-two", "repo", &repo.to_string_lossy(), "").is_ok());
        let text = summary(&store);
        assert!(text.contains("1 member"));
        assert!(set_active(&mut store, None).is_ok());
        assert!(store.active.is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn member_status_errors_on_non_git_directory() {
        let root = temp_dir("status");
        let member = RepoMember {
            name: "plain".to_owned(),
            path: root.to_string_lossy().into_owned(),
            base_ref: String::new(),
        };
        assert!(member_status(&member).is_err());

        let missing = root.join("does-not-exist");
        let member = RepoMember {
            name: "missing".to_owned(),
            path: missing.to_string_lossy().into_owned(),
            base_ref: String::new(),
        };
        assert!(member_status(&member).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
