//! `lumen orchestrate trust`: review what a folder can run, and accept it at a terminal.

use lumen_orchestration::actor::Action;
use lumen_workspace::folder_review::{self, Change};

use super::*;

pub(crate) fn cmd_trust(rest: &[String], dir: &Path) -> Result<i32, CliError> {
    let args = Args::parse(rest, &["--folder"], &["--accept"])?;
    let folder = match args.value("--folder") {
        Some(folder) => PathBuf::from(folder),
        None => std::env::current_dir().map_err(|err| runtime(format!("cwd: {err}")))?,
    };
    let entries = folder_review::review(dir, &folder);
    let open: Vec<_> = entries
        .iter()
        .filter(|entry| entry.change != Change::Unchanged)
        .collect();
    if open.is_empty() {
        println!("nothing to review");
        return Ok(0);
    }
    for entry in &open {
        let change = match entry.change {
            Change::New => "new",
            Change::Changed => "changed",
            Change::Removed => "removed",
            Change::Unchanged => "unchanged",
        };
        println!("--- {change}: {}", entry.path);
        println!("{}", entry.text.trim());
    }
    if !args.switch("--accept") {
        println!("accept with: lumen orchestrate trust --accept");
        return Ok(2);
    }
    permit_approval(dir, None, Action::ReviewFolder, true)?;
    folder_review::record(dir, &folder, &entries).map_err(runtime)?;
    println!("accepted");
    Ok(0)
}
