//! The line in `.git/info/exclude` that keeps an in-repository worktree folder out of status.

use super::*;

/// Keep a worktree folder inside the repository out of `git status` through `.git/info/exclude`.
pub(super) fn exclude_folder(root: &Path, folder: &str) {
    let Ok(out) = git_ok(root, &["rev-parse", "--git-path", "info/exclude"]) else {
        return;
    };
    let path = PathBuf::from(out.trim());
    let path = if path.is_absolute() {
        path
    } else {
        root.join(path)
    };
    let line = format!("/{}/", folder.trim_matches('/'));
    // Bytes: the person's own rules need not be UTF-8, and a file that cannot be read is
    // left as it is.
    let mut text = match fs::read(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(_) => return,
    };
    if text
        .split(|&byte| byte == b'\n')
        .any(|known| known.trim_ascii() == line.as_bytes())
    {
        return;
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if !text.is_empty() && !text.ends_with(b"\n") {
        text.push(b'\n');
    }
    text.extend_from_slice(line.as_bytes());
    text.push(b'\n');
    let _ = fs::write(&path, text);
}
