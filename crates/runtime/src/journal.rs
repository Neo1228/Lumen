//! Host-owned journal. A single SQLite write transaction consumes approval and records intent.
use crate::{Error, Result, files::Files, random_id};
use hearth_core::{Entry, Instance, Invalid, Proposal, Receipt, valid_hex};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use std::time::Duration;

const APPLICATION_ID: i64 = 1_213_355_057;
pub const MAX_RUNS: usize = 1_024;

pub(crate) fn begin(db: &mut Connection) -> Result<Transaction<'_>> {
    Ok(db.transaction_with_behavior(TransactionBehavior::Immediate)?)
}

pub(crate) fn connect(files: &Files, create: bool) -> Result<(Connection, Instance)> {
    let mode = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let mut db = Connection::open_with_flags(files.db_path(), mode)?;
    db.busy_timeout(Duration::from_secs(2))?;
    db.execute_batch(
        "PRAGMA trusted_schema=OFF;
        PRAGMA foreign_keys=ON;
        PRAGMA temp_store=MEMORY;",
    )?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let application: i64 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    if (application, version) != if create { (0, 0) } else { (APPLICATION_ID, 1) } {
        return Err(Error::Corrupt);
    }
    let mode: String = db.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
    db.execute_batch(
        "PRAGMA synchronous=EXTRA;
        PRAGMA fullfsync=ON;
        PRAGMA max_page_count=32768;",
    )?;
    let num = |name: &str| db.pragma_query_value(None, name, |r| r.get::<_, i64>(0));
    if mode != "delete"
        || num("synchronous")? != 3
        || num("fullfsync")? != 1
        || num("foreign_keys")? != 1
        || num("trusted_schema")? != 0
        || num("max_page_count")? > 32768
        || num("page_size")? > 4096
    {
        return Err(Error::Corrupt);
    }
    if create {
        let instance = files.instance(&random_id()?)?;
        let tx = begin(&mut db)?;
        tx.execute_batch(include_str!("schema.sql"))?;
        tx.execute(
            "INSERT INTO identity VALUES(1, ?1)",
            [serde_json::to_string(&instance)?],
        )?;
        tx.commit()?;
    }
    let encoded: String = db.query_row(
        "SELECT instance FROM identity WHERE singleton = 1",
        [],
        |r| r.get(0),
    )?;
    let instance: Instance = serde_json::from_str(&encoded)?;
    if !valid_hex(&instance.id, 32) {
        return Err(Error::Corrupt);
    }
    files.check_instance(&instance)?;
    Ok((db, instance))
}

pub(crate) fn insert(tx: &Transaction<'_>, r: &Receipt, body: &[u8]) -> Result<()> {
    let count: u32 = tx.query_row("SELECT count(*) FROM runs", [], |r| r.get(0))?;
    if count as usize >= MAX_RUNS {
        return Err(Error::Quota);
    }
    tx.execute(
        "INSERT INTO runs VALUES(?1,?2,?3,?4)",
        params![
            &r.proposal.run_id,
            serde_json::to_string(&r.proposal)?,
            &r.proposal_digest,
            body
        ],
    )?;
    save_last(tx, r)
}

pub(crate) fn save_last(tx: &Transaction<'_>, r: &Receipt) -> Result<()> {
    let e = r.entries.last().ok_or(Error::Corrupt)?;
    let id = &r.proposal.run_id;
    let n = tx.execute(
        "INSERT INTO events VALUES(?1,?2,?3)",
        params![id, e.seq, serde_json::to_string(e)?],
    )?;
    let k = if e.seq == 1 {
        tx.execute(
            "INSERT INTO heads VALUES(?1,?2,?3)",
            params![id, e.seq, &e.hash],
        )?
    } else {
        tx.execute(
            "UPDATE heads SET seq=?2,tip=?3 WHERE id=?1 AND seq=?2-1 AND tip=?4",
            params![id, e.seq, &e.hash, &e.previous],
        )?
    };
    if n != 1 || k != 1 {
        return Err(Error::Corrupt);
    }
    Ok(())
}

pub(crate) fn ids(db: &Connection) -> Result<Vec<String>> {
    let mut statement = db.prepare("SELECT id FROM runs ORDER BY rowid DESC LIMIT ?1")?;
    let ids = statement
        .query_map([(MAX_RUNS + 1) as i64], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    if ids.len() > MAX_RUNS {
        return Err(Error::Quota);
    }
    Ok(ids)
}

pub(crate) fn load(db: &Connection, instance: &Instance, id: &str) -> Result<(Receipt, Vec<u8>)> {
    if !valid_hex(id, 32) {
        return Err(Invalid::Metadata.into());
    }
    let (encoded, digest, body) = db
        .query_row(
            "SELECT proposal,digest,body FROM runs WHERE id=?1",
            [id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                ))
            },
        )
        .optional()?
        .ok_or(Error::NotFound)?;
    let proposal: Proposal = serde_json::from_str(&encoded)?;
    if proposal.run_id != id || proposal.instance != *instance {
        return Err(Error::Corrupt);
    }
    proposal.verify_content(&body)?;
    let (count, tip): (u8, String) =
        db.query_row("SELECT seq,tip FROM heads WHERE id=?1", [id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
    let mut events =
        db.prepare("SELECT seq,record FROM events WHERE id=?1 ORDER BY seq LIMIT 5")?;
    let mut rows = events.query([id])?;
    let mut entries = Vec::with_capacity(4);
    while let Some(row) = rows.next()? {
        let encoded: String = row.get(1)?;
        let e: Entry = serde_json::from_str(&encoded)?;
        if e.seq != row.get::<_, u8>(0)? {
            return Err(Error::Corrupt);
        }
        entries.push(e);
    }
    let r = Receipt {
        proposal,
        proposal_digest: digest,
        entries,
    };
    r.audit()?;
    if r.entries.len() != count as usize || r.tip() != tip {
        return Err(Error::Corrupt);
    }
    Ok((r, body))
}
