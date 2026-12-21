//! Read-only SQLite access. Databases belong to other applications: Lumen never creates, writes
//! or runs extension SQL against them.

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

/// Open `path` read-only. Falls back to an immutable URI so a WAL database in a read-only folder
/// still opens; if both fail, returns `None` instead of surfacing driver detail.
pub(crate) fn open_read_only(path: &Path) -> Option<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if let Ok(conn) = Connection::open_with_flags(path, flags) {
        return Some(conn);
    }
    let encoded = path
        .to_string_lossy()
        .replace('\\', "/")
        .replace('?', "%3f")
        .replace('#', "%23");
    let uri = format!("file:{encoded}?mode=ro&immutable=1");
    Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()
}

/// Whether a table exists in `main`.
pub(crate) fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1 LIMIT 1",
        [table],
        |_| Ok(()),
    )
    .is_ok()
}

/// Whether a table has a column named `column`.
pub(crate) fn column_exists(conn: &Connection, table: &str, column: &str) -> bool {
    let pragma = format!("PRAGMA table_info({table})");
    let Ok(mut stmt) = conn.prepare(&pragma) else {
        return false;
    };
    let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(1)) else {
        return false;
    };
    rows.filter_map(Result::ok).any(|name| name == column)
}
