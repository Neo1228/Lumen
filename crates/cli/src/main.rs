//! Owner-operated local review CLI. No external agents run in this process.
use clap::{Args, Parser, Subcommand, error::ErrorKind};
use hearth_core::{Invalid, MAX_RECEIPT_BYTES, MAX_TEXT_BYTES, Receipt, State};
use hearth_runtime::{Error, Store, Verdict};
use serde::Serialize;
use serde_json::json;
use std::{
    io::{self, Read, Write},
    path::PathBuf,
    process::ExitCode,
};

#[derive(Parser)]
#[command(name="hearth",version,about="Review and stage one local UTF-8 note without replacing existing files.",color=clap::ColorChoice::Never)]
struct Cli {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Create a new, private store under an existing trusted parent.
    Init { store: PathBuf },
    /// Read a bounded UTF-8 note from stdin. Print a complete review, not an approval.
    Propose {
        store: PathBuf,
        target: String,
        #[arg(long, default_value_t = 900)]
        ttl: u64,
    },
    /// Discover run IDs after response loss, without exposing text or target names.
    List { store: PathBuf },
    /// Inspect the exact proposal and content. This prints potentially private text.
    Show(Run),
    /// Record a single-use grant for the reviewed proposal digest.
    Approve(Decision),
    /// Reject or withdraw consent before the execution fence.
    Reject(Decision),
    /// Consume a grant, create the staged file once, then re-read it.
    Apply(Run),
    /// Inspect a recorded intent after interruption. Never publishes or retries.
    Recover(Run),
    /// Compare the current object with the recorded observation.
    Verify(Run),
    /// Write only the receipt metadata to stdout. It contains no payload.
    Export(Run),
    /// Verify receipt metadata on stdin against an independently retained tip.
    Check { tip: String },
}

#[derive(Args)]
struct Run {
    store: PathBuf,
    id: String,
}

#[derive(Args)]
struct Decision {
    #[command(flatten)]
    run: Run,
    digest: String,
}

fn input(limit: usize, invalid: Invalid) -> Result<Vec<u8>, Error> {
    let mut buf = Vec::new();
    io::stdin()
        .lock()
        .take(limit as u64 + 1)
        .read_to_end(&mut buf)?;
    if buf.len() > limit {
        return Err(invalid.into());
    }
    Ok(buf)
}

fn emit(value: &impl Serialize, code: u8) -> Result<ExitCode, Error> {
    let mut bytes = serde_json::to_vec(value)?;
    bytes.push(b'\n');
    let mut output = io::stdout().lock();
    if output
        .write_all(&bytes)
        .and_then(|()| output.flush())
        .is_err()
    {
        let _ = writeln!(
            io::stderr().lock(),
            "hearth: output was not delivered; the action may have committed. Inspect hearth list STORE and hearth show STORE ID before retrying"
        );
        return Ok(ExitCode::from(5));
    }
    Ok(ExitCode::from(code))
}

fn result(r: &Receipt) -> Result<ExitCode, Error> {
    let state = r.state()?;
    let code = match state {
        State::Approved | State::Rejected | State::Verified => 0,
        State::Expired | State::Conflict => 3,
        _ => 4,
    };
    let e = r.entries.last().ok_or(Error::Corrupt)?;
    emit(
        &json!({
            "run_id":r.proposal.run_id,"state":state,"tip":r.tip(),"fact":e.fact
        }),
        code,
    )
}

fn run(action: Action) -> Result<ExitCode, Error> {
    match action {
        Action::Init { store } => {
            let handle = Store::init(store)?;
            let initialized = json!({"store":handle.instance(),"schema":1});
            drop(handle);
            emit(&initialized, 0)
        }
        Action::Propose { store, target, ttl } => {
            // A stalled pipe must not hold the exclusive owner lock.
            let body = input(MAX_TEXT_BYTES, Invalid::Text)?;
            let mut handle = Store::open(store)?;
            let r = handle.propose(&target, &body, ttl)?;
            let preview = handle.show(&r.proposal.run_id)?;
            drop(handle);
            emit(&preview, 0)
        }
        Action::List { store } => {
            let summaries = Store::open(store)?.list()?;
            emit(&summaries, 0)
        }
        Action::Show(p) => {
            let preview = Store::open(p.store)?.show(&p.id)?;
            emit(&preview, 0)
        }
        Action::Approve(d) => {
            let receipt = Store::open(d.run.store)?.approve(&d.run.id, &d.digest)?;
            result(&receipt)
        }
        Action::Reject(d) => {
            let receipt = Store::open(d.run.store)?.reject(&d.run.id, &d.digest)?;
            result(&receipt)
        }
        Action::Apply(p) => {
            let receipt = Store::open(p.store)?.apply(&p.id)?;
            result(&receipt)
        }
        Action::Recover(p) => {
            let receipt = Store::open(p.store)?.recover(&p.id)?;
            result(&receipt)
        }
        Action::Verify(p) => {
            let v = Store::open(p.store)?.verify(&p.id)?;
            emit(&v, if v.verdict == Verdict::Verified { 0 } else { 4 })
        }
        Action::Export(p) => {
            let receipt = Store::open(p.store)?.export(&p.id)?;
            emit(&receipt, 0)
        }
        Action::Check { tip } => {
            let r = Receipt::check(&input(MAX_RECEIPT_BYTES, Invalid::Evidence)?, &tip)?;
            emit(
                &json!({"chain_valid":true,"scope":"metadata_only","state":r.state()?,"tip":r.tip()}),
                0,
            )
        }
    }
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) => {
            return if e.print().is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
        Err(_) => {
            // Never interpolate untrusted flags, clipboard contents or paths into errors.
            let _ = writeln!(
                io::stderr().lock(),
                "hearth: invalid arguments; see hearth --help"
            );
            return ExitCode::from(2);
        }
    };
    match run(cli.action) {
        Ok(code) => code,
        Err(e) => {
            let code = match e {
                Error::Invalid(_) => 2,
                Error::Busy
                | Error::WrongState(_)
                | Error::WrongDigest
                | Error::NotFound
                | Error::Quota
                | Error::UnsafeStore
                | Error::Clock => 3,
                Error::Pending(_) => 4,
                _ => 1,
            };
            let _ = writeln!(io::stderr().lock(), "hearth: {e}");
            ExitCode::from(code)
        }
    }
}
