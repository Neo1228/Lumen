//! One dedicated, private queue. Never open or migrate a StageText database.
use crate::{
    Entry, Error, History, MAX_JOBS, Result,
    event::{MAX_EVENTS, Projection},
};
use hearth_core::{hex, valid_hex};
use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior, params};
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::Path,
    time::Duration,
};

pub(crate) fn connect(directory: &Path, create: bool) -> Result<Connection> {
    // Single trusted owner, trusted ancestors, no untrusted code sharing this UID.
    if create {
        DirBuilder::new().mode(0o700).create(directory)?;
    }
    let uid = rustix::process::geteuid().as_raw();
    let meta = directory.components().as_path().symlink_metadata()?;
    if !meta.is_dir() || meta.mode() & 0o7777 != 0o700 || meta.uid() != uid {
        return Err(Error::UnsafeStore);
    }
    let root = directory.canonicalize()?;
    let file = root.join("queue.sqlite3");
    if create {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&file)?
            .sync_all()?;
        File::open(&root)?.sync_all()?;
        File::open(root.parent().ok_or(Error::UnsafeStore)?)?.sync_all()?;
    }
    let meta = fs::symlink_metadata(&file)?;
    if !meta.is_file() || meta.mode() & 0o7777 != 0o600 || meta.uid() != uid || meta.nlink() != 1 {
        return Err(Error::UnsafeStore);
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let mut db = Connection::open_with_flags(file, flags)?;
    db.busy_timeout(Duration::from_secs(2))?;
    db.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY;",
    )?;
    let number = |name: &str| db.pragma_query_value(None, name, |r| r.get::<_, i64>(0));
    let identity = (number("application_id")?, number("user_version")?);
    if identity != if create { (0, 0) } else { (1_213_354_802, 1) } {
        return Err(Error::Corrupt);
    }
    let mode: String = db.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
    db.execute_batch("PRAGMA synchronous=EXTRA; PRAGMA fullfsync=ON; PRAGMA max_page_count=8192;")?;
    if mode != "delete"
        || number("synchronous")? != 3
        || number("fullfsync")? != 1
        || number("foreign_keys")? != 1
        || number("trusted_schema")? != 0
        || number("max_page_count")? > 8192
        || number("page_size")? > 4096
    {
        return Err(Error::Corrupt);
    }
    if create {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(include_str!("schema.sql"))?;
        tx.execute("INSERT INTO queue VALUES(1, ?1, 0)", [hex(&bytes)])?;
        tx.commit()?;
    }
    let tx = db.transaction()?;
    snapshot(&tx)?;
    tx.commit()?;
    Ok(db)
}

pub(crate) struct Job {
    pub history: History,
    pub projection: Projection,
}

pub(crate) struct Snapshot {
    pub id: String,
    pub watermark: u64,
    pub jobs: Vec<Job>,
}

pub(crate) fn snapshot(tx: &Transaction<'_>) -> Result<Snapshot> {
    let (id, watermark): (String, i64) = tx.query_row(
        "SELECT id, watermark FROM queue WHERE singleton=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let watermark = u64::try_from(watermark).map_err(|_| Error::Corrupt)?;
    if !valid_hex(&id, 32) {
        return Err(Error::Corrupt);
    }
    let mut jobs = Vec::new();
    let mut heads = tx.prepare("SELECT job,seq,tip FROM heads ORDER BY job LIMIT ?1")?;
    let mut entries =
        tx.prepare("SELECT seq,record FROM events WHERE job=?1 ORDER BY seq LIMIT ?2")?;
    let mut rows = heads.query([(MAX_JOBS + 1) as i64])?;
    while let Some(head) = rows.next()? {
        if jobs.len() == MAX_JOBS {
            return Err(Error::Corrupt);
        }
        let mut history = History::empty(id.clone(), head.get(0)?);
        let mut records = entries.query(params![&history.job, (MAX_EVENTS + 1) as i64])?;
        while let Some(row) = records.next()? {
            let encoded: String = row.get(1)?;
            let entry: Entry = serde_json::from_str(&encoded)?;
            if row.get::<_, u8>(0)? != entry.seq || entry.at > watermark {
                return Err(Error::Corrupt);
            }
            history.entries.push(entry);
        }
        let projection = history.fold()?;
        if history.entries.len() != head.get::<_, u8>(1)? as usize
            || history.tip() != head.get::<_, String>(2)?
        {
            return Err(Error::Corrupt);
        }
        jobs.push(Job {
            history,
            projection,
        });
    }
    Ok(Snapshot {
        id,
        watermark,
        jobs,
    })
}

pub(crate) fn save_last(tx: &Transaction<'_>, history: &History) -> Result<()> {
    let entry = history.entries.last().ok_or(Error::Corrupt)?;
    let n = if entry.seq == 1 {
        tx.execute(
            "INSERT INTO heads VALUES(?1,?2,?3)",
            params![&history.job, entry.seq, &entry.hash],
        )?
    } else {
        tx.execute(
            "UPDATE heads SET seq=?2,tip=?3 WHERE job=?1 AND seq=?2-1 AND tip=?4",
            params![&history.job, entry.seq, &entry.hash, &entry.previous],
        )?
    };
    if n != 1
        || tx.execute(
            "INSERT INTO events VALUES(?1,?2,?3)",
            params![&history.job, entry.seq, serde_json::to_string(entry)?],
        )? != 1
    {
        return Err(Error::Corrupt);
    }
    Ok(())
}
