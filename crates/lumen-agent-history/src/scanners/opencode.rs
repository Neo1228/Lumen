//! OpenCode stores: `~/.local/share/opencode/opencode*.db` SQLite databases.
//!
//! v1 keeps `session`, `message` and `part` rows whose payload lives in JSON `data` columns; v2
//! keeps `session_v2` and `session_message`. Both schemas are read defensively by column presence.

use std::fs;
use std::path::{Path, PathBuf};

use lumen_core::session::Msg;
use rusqlite::Connection;
use serde_json::Value;

use crate::model::{ScanLimits, SessionMeta, Source, StoreKind};
use crate::scanners::sqlite::{column_exists, open_read_only, table_exists};
use crate::util::{content_text, millis_to_secs, str_of, title_text, u64_of};

/// Discover OpenCode sessions across all local databases.
pub(crate) fn discover(home: &Path, limits: &ScanLimits) -> Vec<SessionMeta> {
    let mut out = Vec::new();
    for path in database_paths(home) {
        let Some(conn) = open_read_only(&path) else {
            continue;
        };
        if table_exists(&conn, "session") {
            read_v1_sessions(&conn, &path, limits, &mut out);
        }
        if table_exists(&conn, "session_v2") {
            read_v2_sessions(&conn, &path, limits, &mut out);
        }
        if out.len() >= limits.max_sessions {
            break;
        }
    }
    out
}

/// Load messages of a SQLite-backed OpenCode session.
pub(crate) fn load(meta: &SessionMeta, limits: &ScanLimits) -> Option<Vec<Msg>> {
    let _ = limits;
    let conn = open_read_only(&meta.path)?;
    if table_exists(&conn, "message") && table_exists(&conn, "part") {
        return load_v1_messages(&conn, &meta.id);
    }
    if table_exists(&conn, "session_message") {
        return load_v2_messages(&conn, &meta.id);
    }
    None
}

fn database_paths(home: &Path) -> Vec<PathBuf> {
    let root = home.join(".local").join("share").join("opencode");
    let mut paths = Vec::new();
    let primary = root.join("opencode.db");
    if primary.is_file() {
        paths.push(primary);
    }
    if let Ok(entries) = fs::read_dir(&root) {
        let mut extra: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("");
                name.starts_with("opencode-") && name.ends_with(".db") && path.is_file()
            })
            .collect();
        extra.sort();
        paths.extend(extra);
    }
    paths.truncate(8);
    paths
}

fn text_column(conn: &Connection, table: &str, column: &str) -> String {
    if column_exists(conn, table, column) {
        column.to_string()
    } else {
        "NULL".to_owned()
    }
}

fn read_v1_sessions(
    conn: &Connection,
    path: &Path,
    limits: &ScanLimits,
    out: &mut Vec<SessionMeta>,
) {
    let columns = [
        text_column(conn, "session", "title"),
        text_column(conn, "session", "directory"),
        text_column(conn, "session", "model"),
        text_column(conn, "session", "parent_id"),
        "time_created".to_owned(),
        "time_updated".to_owned(),
        if column_exists(conn, "session", "tokens_input") {
            "tokens_input + tokens_output + tokens_reasoning + tokens_cache_read + tokens_cache_write".to_owned()
        } else {
            "0".to_owned()
        },
    ];
    let sql = format!(
        "SELECT id, {}, {}, {}, {}, {}, {}, {} FROM session ORDER BY time_updated DESC LIMIT ?1",
        columns[0], columns[1], columns[2], columns[3], columns[4], columns[5], columns[6]
    );
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return;
    };
    let limit = i64::try_from(limits.max_sessions).unwrap_or(i64::MAX);
    let Ok(rows) = stmt.query_map([limit], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<String>>(4)?,
            row.get::<_, Option<i64>>(5)?,
            row.get::<_, Option<i64>>(6)?,
            row.get::<_, Option<i64>>(7)?,
        ))
    }) else {
        return;
    };
    for row in rows.flatten() {
        let (id, title, directory, model_json, parent_id, created, updated, tokens) = row;
        // Child sessions are subagent runs; list only top-level chats.
        if parent_id.is_some() {
            continue;
        }
        let title = title
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| id.clone());
        let message_count = conn
            .query_row(
                "SELECT COUNT(*) FROM message WHERE session_id = ?1 \
                 AND json_extract(data, '$.role') IN ('user','assistant')",
                [&id],
                |row| row.get::<_, i64>(0),
            )
            .ok()
            .and_then(|count| usize::try_from(count).ok())
            .unwrap_or(0);
        let title = if title == id {
            preview_title(conn, &id, limits)
                .unwrap_or_else(|| title_text(&title, limits.max_title_chars))
        } else {
            title_text(&title, limits.max_title_chars)
        };
        out.push(SessionMeta {
            source: Source::OpenCode,
            id: id.clone(),
            title,
            cwd: directory.map(Into::into),
            path: path.to_path_buf(),
            sqlite_key: Some(id),
            store: StoreKind::Sqlite,
            branch: None,
            model: extract_model(model_json.as_deref()).unwrap_or_default(),
            created: created.map_or(0, |value| millis_to_secs(value.max(0) as u64)),
            updated: updated.map_or(0, |value| millis_to_secs(value.max(0) as u64)),
            message_count,
            tokens: tokens.map_or(0, |value| value.max(0) as u64),
        });
    }
}

fn read_v2_sessions(
    conn: &Connection,
    path: &Path,
    limits: &ScanLimits,
    out: &mut Vec<SessionMeta>,
) {
    let title_col = text_column(conn, "session_v2", "title");
    let dir_col = text_column(conn, "session_v2", "directory");
    let parent_col = text_column(conn, "session_v2", "parent_id");
    let sql = format!(
        "SELECT id, {title_col}, {dir_col}, {parent_col}, time_created, time_updated FROM session_v2 ORDER BY time_updated DESC LIMIT ?1"
    );
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return;
    };
    let limit = i64::try_from(limits.max_sessions).unwrap_or(i64::MAX);
    let Ok(rows) = stmt.query_map([limit], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<i64>>(4)?,
            row.get::<_, Option<i64>>(5)?,
        ))
    }) else {
        return;
    };
    for row in rows.flatten() {
        let (id, title, directory, parent_id, created, updated) = row;
        if parent_id.is_some() {
            continue;
        }
        out.push(SessionMeta {
            source: Source::OpenCode,
            id: id.clone(),
            title: title
                .filter(|text| !text.trim().is_empty())
                .map(|text| title_text(&text, limits.max_title_chars))
                .unwrap_or_else(|| title_text(&id, limits.max_title_chars)),
            cwd: directory.map(Into::into),
            path: path.to_path_buf(),
            sqlite_key: Some(id),
            store: StoreKind::Sqlite,
            branch: None,
            model: String::new(),
            created: created.map_or(0, |value| millis_to_secs(value.max(0) as u64)),
            updated: updated.map_or(0, |value| millis_to_secs(value.max(0) as u64)),
            message_count: 0,
            tokens: 0,
        });
    }
}

fn extract_model(json: Option<&str>) -> Option<String> {
    let value: Value = serde_json::from_str(json?).ok()?;
    str_of(&value, "id")
        .or_else(|| str_of(&value, "modelID"))
        .map(str::to_owned)
}

fn preview_title(conn: &Connection, session_id: &str, limits: &ScanLimits) -> Option<String> {
    let sql = "SELECT p.data FROM message m JOIN part p ON p.message_id = m.id \
               WHERE m.session_id = ?1 AND json_extract(m.data, '$.role') = 'user' \
               AND json_extract(p.data, '$.type') = 'text' \
               ORDER BY m.time_created ASC, p.time_created ASC LIMIT 8";
    let mut stmt = conn.prepare(sql).ok()?;
    let rows = stmt
        .query_map([session_id], |row| row.get::<_, String>(0))
        .ok()?;
    let mut text = String::new();
    for raw in rows.flatten().take(8) {
        if let Ok(value) = serde_json::from_str::<Value>(&raw)
            && let Some(part) = value.get("text").and_then(Value::as_str)
        {
            text.push_str(part);
            text.push('\n');
        }
    }
    crate::util::prompt_title(&text, limits.max_title_chars)
}

fn load_v1_messages(conn: &Connection, session_id: &str) -> Option<Vec<Msg>> {
    let sql = "SELECT json_extract(m.data, '$.role'), p.data, m.time_created \
               FROM message m JOIN part p ON p.message_id = m.id \
               WHERE m.session_id = ?1 \
               ORDER BY m.time_created ASC, p.time_created ASC LIMIT 4000";
    let mut stmt = conn.prepare(sql).ok()?;
    let rows = stmt
        .query_map([session_id], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<i64>>(2)?,
            ))
        })
        .ok()?;
    let mut out: Vec<Msg> = Vec::new();
    for row in rows.flatten() {
        let (role, part_raw, time) = row;
        let Some(role) = role else { continue };
        if role != "user" && role != "assistant" {
            continue;
        }
        let Ok(part) = serde_json::from_str::<Value>(&part_raw) else {
            continue;
        };
        if str_of(&part, "type") != Some("text") {
            continue;
        }
        let text = part
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        if text.is_empty() {
            continue;
        }
        let timestamp = time.map_or(0, |value| millis_to_secs(value.max(0) as u64));
        match out.last_mut() {
            Some(last) if last.role == role_kind(&role) && last.timestamp == timestamp => {
                last.text.push('\n');
                last.text.push_str(&text);
            }
            _ => {
                let mut msg = if role == "user" {
                    Msg::user(text)
                } else {
                    Msg::assistant(text)
                };
                msg.timestamp = timestamp;
                out.push(msg);
            }
        }
    }
    Some(out)
}

fn load_v2_messages(conn: &Connection, session_id: &str) -> Option<Vec<Msg>> {
    let has_data = column_exists(conn, "session_message", "data");
    let has_text = column_exists(conn, "session_message", "text");
    let has_type = column_exists(conn, "session_message", "type");
    let data_col = if has_data { "data" } else { "NULL" };
    let text_col = if has_text { "text" } else { "NULL" };
    let type_col = if has_type { "type" } else { "'message'" };
    let order = if column_exists(conn, "session_message", "time_created") {
        "time_created ASC, rowid ASC"
    } else {
        "rowid ASC"
    };
    let sql = format!(
        "SELECT {type_col}, {data_col}, {text_col} FROM session_message WHERE session_id = ?1 ORDER BY {order} LIMIT 4000"
    );
    let mut stmt = conn.prepare(&sql).ok()?;
    let rows = stmt
        .query_map([session_id], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })
        .ok()?;
    let mut out = Vec::new();
    for row in rows.flatten() {
        let (kind, data_raw, text_col) = row;
        let data: Option<Value> = data_raw.and_then(|raw| serde_json::from_str(&raw).ok());
        let kind = kind.unwrap_or_default();
        let role_from_data = data
            .as_ref()
            .and_then(|value| str_of(value, "role"))
            .map(str::to_owned);
        let role_from_type = if kind == "user" {
            Some("user".to_owned())
        } else if kind == "assistant" {
            Some("assistant".to_owned())
        } else {
            None
        };
        let Some(role) = role_from_data.or(role_from_type) else {
            continue;
        };
        let text = data
            .as_ref()
            .and_then(|value| value.get("text").or_else(|| value.get("content")))
            .map(content_text)
            .filter(|text| !text.trim().is_empty())
            .or(text_col)
            .unwrap_or_default();
        if text.trim().is_empty() {
            continue;
        }
        let mut msg = if role == "user" {
            Msg::user(text)
        } else {
            Msg::assistant(text)
        };
        msg.timestamp = data
            .as_ref()
            .and_then(|value| u64_of(value, "timestamp").or_else(|| u64_of(value, "time_created")))
            .map(millis_to_secs)
            .unwrap_or(0);
        out.push(msg);
    }
    Some(out)
}

fn role_kind(role: &str) -> lumen_core::session::RoleKind {
    if role == "user" {
        lumen_core::session::RoleKind::User
    } else {
        lumen_core::session::RoleKind::Assistant
    }
}
