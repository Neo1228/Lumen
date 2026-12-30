use super::*;

/// Extract the path from an `@path` token, ignoring wrapping and trailing punctuation.
pub(super) fn mention_path(token: &str) -> Option<&str> {
    let token = token.trim_start_matches(['(', '[', '{', '"', '\'', '`', '<']);
    let rest = token.strip_prefix('@')?;
    let cleaned = rest.trim_end_matches([
        ',', '.', ')', ']', '}', ':', ';', '!', '?', '"', '\'', '`', '>',
    ]);
    (!cleaned.is_empty()).then_some(cleaned)
}

pub(crate) fn expand_mentions(raw: &str, cwd: &Path) -> String {
    let mut expanded = raw.to_owned();
    let mut attached = 0usize;
    let mut seen: HashSet<&str> = HashSet::new();
    let root_canon = lumen_common::paths::canonicalize(cwd).ok();
    for token in raw.split_whitespace() {
        if attached >= MAX_MENTION_ATTACHMENTS {
            break;
        }
        let Some(cleaned) = mention_path(token) else {
            continue;
        };
        if !seen.insert(cleaned) {
            continue;
        }
        let blocked = cleaned.split(['/', '\\']).any(is_secret_component);
        if blocked {
            expanded.push_str(&format!(
                "\n\n[attached file @{cleaned}: blocked sensitive path]\n"
            ));
            continue;
        }
        let requested = if Path::new(cleaned).is_absolute() {
            PathBuf::from(cleaned)
        } else {
            cwd.join(cleaned)
        };
        // Handles such as `@alice` are plain text: only attach paths that exist.
        let Ok(path) = lumen_common::paths::canonicalize(&requested) else {
            continue;
        };
        if let Some(root_canon) = &root_canon
            && !path.starts_with(root_canon)
        {
            expanded.push_str(&format!(
                "\n\n[attached file @{cleaned}: blocked outside workspace]\n"
            ));
            continue;
        }
        // The check above saw the name the user typed; a link can hide what it points at.
        if let Some(root_canon) = &root_canon
            && path.strip_prefix(root_canon).is_ok_and(is_secret_path)
        {
            expanded.push_str(&format!(
                "\n\n[attached file @{cleaned}: blocked sensitive path]\n"
            ));
            continue;
        }
        if path.is_dir() {
            expanded.push_str(&format!("\n\n[attached file @{cleaned}: is a directory]\n"));
            continue;
        }
        let content = (|| -> Option<String> {
            let file = fs::File::open(&path).ok()?;
            let mut bytes = Vec::new();
            file.take(ATTACH_BYTE_CAP).read_to_end(&mut bytes).ok()?;
            Some(String::from_utf8_lossy(&bytes).into_owned())
        })();
        match content {
            Some(content) => {
                let content = truncate_output(&content, ATTACH_CHAR_CAP);
                let fence = fence_for(&content);
                expanded.push_str(&format!(
                    "\n\n[attached file @{cleaned}]\n{fence}\n{content}\n{fence}\n"
                ));
                attached += 1;
            }
            None => {
                expanded.push_str(&format!("\n\n[attached file @{cleaned}: unreadable]\n"));
            }
        }
    }
    expanded
}
