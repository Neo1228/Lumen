//! Aggregation and the Markdown report.

use serde::Serialize;

use super::{Cache, RunRecord, repeat_name};

/// One arm in one cache state. Priming runs are not part of it.
#[derive(Clone, Debug, Serialize)]
pub struct Summary {
    pub arm: String,
    pub cache: Cache,
    pub runs: usize,
    pub successes: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    /// Spend of every measured run, failed ones included; `None` when a price is unknown.
    pub cost_usd: Option<f64>,
    /// `cost_usd` divided by the successes; `None` without a success or a price.
    pub cost_per_success: Option<f64>,
    pub median_seconds: f64,
}

/// Group the measured runs by arm and cache state, in the order they first appear.
#[must_use]
pub fn summarize(records: &[RunRecord]) -> Vec<Summary> {
    let mut keys: Vec<(&str, Cache)> = Vec::new();
    for record in records.iter().filter(|record| !record.priming) {
        let key = (record.arm.as_str(), record.cache);
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys.into_iter()
        .map(|(arm, cache)| {
            let runs: Vec<&RunRecord> = records
                .iter()
                .filter(|r| !r.priming && r.arm == arm && r.cache == cache)
                .collect();
            let successes = runs.iter().filter(|run| run.success).count();
            let cost_usd: Option<f64> = runs.iter().map(|run| run.cost_usd).sum();
            let mut seconds: Vec<f64> = runs.iter().map(|run| run.seconds).collect();
            seconds.sort_by(f64::total_cmp);
            let middle = seconds.len() / 2;
            let median_seconds = if seconds.len().is_multiple_of(2) && middle > 0 {
                (seconds[middle - 1] + seconds[middle]) / 2.0
            } else {
                seconds.get(middle).copied().unwrap_or_default()
            };
            Summary {
                arm: arm.to_owned(),
                cache,
                runs: runs.len(),
                successes,
                input_tokens: runs.iter().map(|run| run.input_tokens).sum(),
                output_tokens: runs.iter().map(|run| run.output_tokens).sum(),
                cached_tokens: runs.iter().map(|run| run.cached_tokens).sum(),
                cost_usd,
                cost_per_success: cost_usd
                    .filter(|_| successes > 0)
                    .map(|cost| cost / successes as f64),
                median_seconds,
            }
        })
        .collect()
}

fn money(value: Option<f64>) -> String {
    value.map_or_else(|| "n/a".to_owned(), |value| format!("${value:.5}"))
}

fn percent(part: u64, whole: u64) -> String {
    if whole == 0 {
        "0%".to_owned()
    } else {
        format!("{:.0}%", part as f64 * 100.0 / whole as f64)
    }
}

/// Relative difference of cost per success against the baseline.
fn difference(baseline: &Summary, other: &Summary) -> Option<f64> {
    let base = baseline.cost_per_success.filter(|base| *base > 0.0)?;
    Some((other.cost_per_success? - base) / base * 100.0)
}

/// What the comparison can and cannot say.
fn verdict(baseline: &Summary, noise: Option<f64>, other: &Summary) -> String {
    let rate = |summary: &Summary| format!("{}/{}", summary.successes, summary.runs);
    let Some(delta) = difference(baseline, other) else {
        return format!(
            "{} ({}): no cost per success to compare; successes {} against {}.",
            other.arm,
            other.cache.as_str(),
            rate(other),
            rate(baseline)
        );
    };
    let meaning = match noise {
        None => "there is no A/A measurement to compare it with",
        Some(noise) if delta.abs() <= noise.abs() => "not larger than the A/A noise",
        Some(_) if delta < 0.0 => "cheaper than the A/A noise explains",
        Some(_) => "dearer than the A/A noise explains",
    };
    format!(
        "{} ({}): {delta:+.1}% per success, {meaning}; successes {} against {}.",
        other.arm,
        other.cache.as_str(),
        rate(other),
        rate(baseline)
    )
}

/// The report: what ran, the table per arm and cache state, the comparison and the failures.
#[must_use]
pub fn markdown(heading: &str, records: &[RunRecord]) -> String {
    let summaries = summarize(records);
    let mut out = format!("# Cost per successful task\n\n{heading}\n\n");
    out.push_str(
        "| Arm | Cache | Runs | Succeeded | Cost, all runs | Cost per success | Input tokens \
         | Cached | Output tokens | Median s |\n\
         | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n",
    );
    for s in &summaries {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {:.2} |\n",
            s.arm,
            s.cache.as_str(),
            s.runs,
            s.successes,
            money(s.cost_usd),
            money(s.cost_per_success),
            s.input_tokens,
            percent(s.cached_tokens, s.input_tokens),
            s.output_tokens,
            s.median_seconds,
        ));
    }
    out.push_str("\n## Comparison\n\n");
    let baseline_name = records
        .iter()
        .map(|record| record.arm.as_str())
        .find(|arm| records.iter().any(|record| record.arm == repeat_name(arm)));
    for cache in [Cache::Cold, Cache::Warm] {
        let of = |arm: &str| summaries.iter().find(|s| s.arm == arm && s.cache == cache);
        let Some((name, baseline)) =
            baseline_name.and_then(|name| of(name).map(|summary| (name, summary)))
        else {
            continue;
        };
        let repeated = of(&repeat_name(name));
        let noise = repeated.and_then(|repeated| difference(baseline, repeated));
        match noise {
            Some(noise) => out.push_str(&format!(
                "- A/A ({}): the same setup measured twice differs by {noise:+.1}% per success.\n",
                cache.as_str()
            )),
            None => out.push_str(&format!(
                "- A/A ({}): no noise estimate, one of the two has no priced success.\n",
                cache.as_str()
            )),
        }
        for other in summaries
            .iter()
            .filter(|s| s.cache == cache && s.arm != name && s.arm != repeat_name(name))
        {
            out.push_str(&format!("- {}\n", verdict(baseline, noise, other)));
        }
    }
    out.push_str(
        "\nA single A/A pair is a rough floor, not a confidence interval. Repeat more and re-run \
         before acting on a small difference.\n",
    );
    let priming: Vec<&RunRecord> = records.iter().filter(|record| record.priming).collect();
    if !priming.is_empty() {
        let cost: Option<f64> = priming.iter().map(|run| run.cost_usd).sum();
        out.push_str(&format!(
            "\nCache priming: {} runs, {}, not part of the table.\n",
            priming.len(),
            money(cost)
        ));
    }
    let failures: Vec<&RunRecord> = records
        .iter()
        .filter(|record| !record.priming && !record.success)
        .collect();
    if !failures.is_empty() {
        out.push_str("\n## Failed runs\n\n");
        for run in failures {
            out.push_str(&format!(
                "- {} / {} / {} #{}: {} ({})\n",
                run.arm,
                run.task,
                run.cache.as_str(),
                run.repeat + 1,
                run.failure.replace('\n', " "),
                money(run.cost_usd)
            ));
        }
    }
    out
}
