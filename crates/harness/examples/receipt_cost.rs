//! Measure the incremental cost of durable dispatch, not a speedup.
//! Only aggregate durations leave the temporary private directory.
use hearth_core::{Receipt, State};
use hearth_harness::{Evidence, Outcome, Scheduler};
use hearth_runtime::Store;
use serde_json::json;
use std::{error::Error, time::Instant};

fn main() -> Result<(), Box<dyn Error>> {
    let root = tempfile::tempdir()?;
    let mut store = Store::init(root.path().join("source"))?;
    let original = store.propose("example.txt", b"no side effects", 600)?;
    let pin = original.tip().to_owned();
    let bytes = serde_json::to_vec(&store.export(&original.proposal.run_id)?)?;
    let input = Evidence::new(&bytes, &pin)?;
    let mut q = Scheduler::init(root.path().join("queue"))?;
    let due = original.proposal.created_at;
    let mut direct = Vec::new();
    let mut queued = Vec::new();
    for i in 0..=32 {
        let job = format!("{i:032x}");
        let start = Instant::now();
        let historical = Receipt::check(&bytes, &pin)?.state()?;
        let baseline = start.elapsed().as_micros();
        let start = Instant::now();
        q.schedule(&job, input, due, due + 600)?;
        let lease = q
            .claim("11111111111111111111111111111111")?
            .ok_or("no job")?;
        let checked = q.check(&lease, input)?;
        let dispatched = start.elapsed().as_micros();
        assert_eq!(historical, State::Proposed);
        assert_eq!(checked.job, job);
        assert_eq!(
            q.history(&job)?.verify(checked.tip(), input)?,
            Outcome::Consistent {
                recorded: historical
            }
        );
        if i != 0 {
            direct.push(baseline);
            queued.push(dispatched);
        }
    }
    assert_eq!(store.export(&original.proposal.run_id)?, original);
    direct.sort_unstable();
    queued.sort_unstable();
    println!(
        "{}",
        json!({
            "pairs":direct.len(), "warmup":1, "unit":"us",
            "direct":{"p50":direct[15], "p95":direct[30]},
            "schedule_claim_check":{"p50":queued[15], "p95":queued[30]},
        })
    );
    Ok(())
}
