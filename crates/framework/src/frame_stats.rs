//! Arithmetic of the frame timing instrument: the stages of one frame, percentiles, a histogram
//! and the two report forms (text and JSON).

use std::time::{Duration, Instant};

use lumen_input::spans::{Count, Span, Spans};
use serde_json::{Value, json};

const COUNT: usize = 16;

/// One measured part of a frame, in report order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Handling of the input events since the previous frame.
    Input,
    /// Tick, state sync and building the view tree.
    Update,
    /// `Runtime::commit`: the view function and the walk over its tree (inside `update`).
    View,
    /// Motion steps, layout and scene building.
    Scene,
    /// Placing and sizing elements, without paint list and text shaping.
    Layout,
    /// Pushing the scene's primitives and hit targets.
    PaintList,
    /// Shaping text: measure-cache misses and new renderer buffers.
    Shaping,
    /// `Layout` plus `Shaping`: what layout reuse could remove at most.
    LayoutShaping,
    /// Hover, cursor, input-method and accessibility sync after the scene.
    Sync,
    /// Hashing and scaling the scene, shaping text, filling buffers, encoding passes.
    Prepare,
    /// Waiting for a swapchain image.
    Acquire,
    /// `Queue::submit`.
    Submit,
    /// `Queue::present`.
    Present,
    /// Start of the redraw to the return of `present`.
    Total,
    /// A key press to the return of `present` of the first frame drawn after it.
    KeyToFrame,
    /// `Input` plus `Total` less `Acquire`: the processor's own time for one frame.
    Work,
}

impl Stage {
    pub(crate) const ALL: [Self; COUNT] = [
        Self::Input,
        Self::Update,
        Self::View,
        Self::Scene,
        Self::Layout,
        Self::PaintList,
        Self::Shaping,
        Self::LayoutShaping,
        Self::Sync,
        Self::Prepare,
        Self::Acquire,
        Self::Submit,
        Self::Present,
        Self::Total,
        Self::KeyToFrame,
        Self::Work,
    ];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Update => "update",
            Self::View => "view",
            Self::Scene => "scene",
            Self::Layout => "layout",
            Self::PaintList => "paint_list",
            Self::Shaping => "shaping",
            Self::LayoutShaping => "layout+shaping",
            Self::Sync => "sync",
            Self::Prepare => "prepare",
            Self::Acquire => "acquire",
            Self::Submit => "submit",
            Self::Present => "present",
            Self::Total => "total",
            Self::KeyToFrame => "key_to_frame",
            Self::Work => "work",
        }
    }
}

/// Upper bounds (ms) of the histogram buckets; a last bucket holds everything above.
pub(crate) const BUCKETS_MS: [f64; 9] = [0.5, 1.0, 2.0, 4.0, 8.33, 16.67, 33.33, 66.67, 133.33];

/// The time points of one redraw.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Marks {
    pub(crate) start: Instant,
    /// The view tree is built; layout begins.
    pub(crate) committed: Instant,
    /// The runtime's frame returned: the scene is built.
    pub(crate) built: Instant,
    /// The post-frame sync is done.
    pub(crate) advanced: Instant,
    pub(crate) acquiring: Instant,
    pub(crate) acquired: Instant,
    /// The command buffer is finished; `submit` is next.
    pub(crate) encoded: Instant,
    pub(crate) rendered: Instant,
}

impl Marks {
    pub(crate) const fn at(now: Instant) -> Self {
        Self {
            start: now,
            committed: now,
            built: now,
            advanced: now,
            acquiring: now,
            acquired: now,
            encoded: now,
            rendered: now,
        }
    }

    /// The stage durations of a frame presented at `presented`. `input` is the time spent on input
    /// events since the previous frame, `key` the oldest key press this frame answers.
    pub(crate) fn stages(
        &self,
        presented: Instant,
        input: Duration,
        key: Option<Instant>,
        spans: Spans,
    ) -> [Option<Duration>; COUNT] {
        let span = |from: Instant, to: Instant| to.saturating_duration_since(from);
        Stage::ALL.map(|stage| match stage {
            Stage::Input => (!input.is_zero()).then_some(input),
            Stage::Update => Some(span(self.start, self.committed)),
            Stage::View => Some(spans.time[Span::View as usize]),
            Stage::Scene => Some(span(self.committed, self.built)),
            Stage::Layout => Some(spans.time[Span::Layout as usize]),
            Stage::PaintList => Some(spans.time[Span::Paint as usize]),
            Stage::Shaping => Some(spans.time[Span::Shape as usize]),
            Stage::LayoutShaping => {
                Some(spans.time[Span::Layout as usize] + spans.time[Span::Shape as usize])
            }
            Stage::Sync => Some(span(self.built, self.advanced)),
            Stage::Prepare => {
                Some(span(self.advanced, self.acquiring) + span(self.acquired, self.encoded))
            }
            Stage::Acquire => Some(span(self.acquiring, self.acquired)),
            Stage::Submit => Some(span(self.encoded, self.rendered)),
            Stage::Present => Some(span(self.rendered, presented)),
            Stage::Total => Some(span(self.start, presented)),
            Stage::KeyToFrame => key.map(|at| span(at, presented)),
            Stage::Work => Some(
                (input + span(self.start, presented))
                    .saturating_sub(span(self.acquiring, self.acquired)),
            ),
        })
    }
}

/// What the samples of one stage amount to, in milliseconds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Summary {
    pub(crate) count: usize,
    pub(crate) median: f64,
    pub(crate) p95: f64,
    pub(crate) p99: f64,
    pub(crate) worst: f64,
    /// All samples added up.
    pub(crate) sum: f64,
    pub(crate) buckets: [usize; BUCKETS_MS.len() + 1],
}

/// Nearest-rank percentile of sorted microseconds, in milliseconds.
fn percentile(sorted: &[u32], percent: usize) -> f64 {
    let rank = (sorted.len() * percent).div_ceil(100).max(1);
    sorted
        .get(rank - 1)
        .map_or(0.0, |&us| f64::from(us) / 1000.0)
}

pub(crate) fn summarize(samples: &[u32]) -> Option<Summary> {
    if samples.is_empty() {
        return None;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let mut buckets = [0; BUCKETS_MS.len() + 1];
    for &us in &sorted {
        let ms = f64::from(us) / 1000.0;
        let index = BUCKETS_MS.partition_point(|&bound| bound < ms);
        if let Some(bucket) = buckets.get_mut(index) {
            *bucket += 1;
        }
    }
    Some(Summary {
        count: sorted.len(),
        median: percentile(&sorted, 50),
        p95: percentile(&sorted, 95),
        p99: percentile(&sorted, 99),
        worst: percentile(&sorted, 100),
        sum: sorted.iter().map(|&us| f64::from(us) / 1000.0).sum(),
        buckets,
    })
}

/// The samples of one named part of a run.
#[derive(Debug, Default)]
pub(crate) struct Section {
    pub(crate) name: String,
    samples: [Vec<u32>; COUNT],
    pub(crate) frames: u64,
    /// Redraws that ran the frame but had nothing new to present.
    pub(crate) unchanged: u64,
    /// Redraws the system gave no image for (occluded window or timeout).
    pub(crate) missed: u64,
    pub(crate) seconds: f64,
    /// Work counted over all frames, indexed by `lumen_input::spans::Count`.
    pub(crate) counts: [u64; 3],
}

impl Section {
    pub(crate) fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..Self::default()
        }
    }

    pub(crate) fn add(&mut self, stages: [Option<Duration>; COUNT], counts: [u64; 3]) {
        self.frames += 1;
        for (total, count) in self.counts.iter_mut().zip(counts) {
            *total += count;
        }
        for (samples, value) in self.samples.iter_mut().zip(stages) {
            if let Some(value) = value {
                samples.push(u32::try_from(value.as_micros()).unwrap_or(u32::MAX));
            }
        }
    }

    fn summaries(&self) -> impl Iterator<Item = (Stage, Summary)> {
        Stage::ALL
            .into_iter()
            .zip(&self.samples)
            .filter_map(|(stage, samples)| Some((stage, summarize(samples)?)))
    }

    fn text(&self, out: &mut String) {
        use std::fmt::Write as _;
        let _ = writeln!(
            out,
            "\n[{}] {:.1} s, {} frames, {} unchanged, {} missed",
            self.name, self.seconds, self.frames, self.unchanged, self.missed
        );
        let [nodes, sized, shaped] = self.counts;
        let _ = writeln!(
            out,
            "counted: {nodes} nodes laid out, {sized} sizes computed, {shaped} texts shaped"
        );
        let _ = write!(
            out,
            "{:<15}{:>7}{:>9}{:>9}{:>9}{:>9}  ",
            "stage (ms)", "n", "median", "p95", "p99", "worst"
        );
        for bound in BUCKETS_MS {
            let _ = write!(out, "{:>7}", format!("<={bound}"));
        }
        let _ = writeln!(out, "{:>7}", "more");
        for (stage, s) in self.summaries() {
            let _ = write!(
                out,
                "{:<15}{:>7}{:>9.3}{:>9.3}{:>9.3}{:>9.3}  ",
                stage.name(),
                s.count,
                s.median,
                s.p95,
                s.p99,
                s.worst
            );
            for count in s.buckets {
                let _ = write!(out, "{count:>7}");
            }
            out.push('\n');
        }
    }

    fn json(&self) -> Value {
        let stages: serde_json::Map<String, Value> = self
            .summaries()
            .map(|(stage, s)| {
                let value = json!({
                    "count": s.count,
                    "median_ms": s.median,
                    "p95_ms": s.p95,
                    "p99_ms": s.p99,
                    "worst_ms": s.worst,
                    "sum_ms": s.sum,
                    "histogram": s.buckets,
                });
                (stage.name().to_owned(), value)
            })
            .collect();
        json!({
            "name": self.name,
            "seconds": self.seconds,
            "frames": self.frames,
            "unchanged": self.unchanged,
            "missed": self.missed,
            "counts": {
                "nodes": self.counts[Count::Nodes as usize],
                "sized": self.counts[Count::Sized as usize],
                "shaped": self.counts[Count::Shaped as usize],
            },
            "stages": stages,
        })
    }
}

/// The text report. `window` describes what was measured on.
pub(crate) fn text_report(window: &str, sections: &[Section]) -> String {
    let mut out = format!("frame timing on {window}\n");
    for section in sections {
        section.text(&mut out);
    }
    out
}

/// The JSON report: the same numbers, with the histogram bounds once.
pub(crate) fn json_report(window: &str, sections: &[Section]) -> String {
    let value = json!({
        "window": window,
        "histogram_upper_bounds_ms": BUCKETS_MS,
        "sections": sections.iter().map(Section::json).collect::<Vec<_>>(),
    });
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_are_nearest_rank() {
        let samples: Vec<u32> = (1..=100).map(|ms| ms * 1000).rev().collect();
        let s = summarize(&samples).unwrap();
        assert_eq!(
            (s.count, s.median, s.p95, s.p99, s.worst),
            (100, 50.0, 95.0, 99.0, 100.0)
        );
        let one = summarize(&[2500]).unwrap();
        assert_eq!((one.median, one.p99, one.worst), (2.5, 2.5, 2.5));
        assert_eq!(summarize(&[]), None);
    }

    #[test]
    fn the_histogram_counts_each_sample_once_at_its_upper_bound() {
        let s = summarize(&[100, 500, 501, 8330, 9000, 500_000]).unwrap();
        assert_eq!(s.buckets, [2, 1, 0, 0, 1, 1, 0, 0, 0, 1]);
        assert_eq!(s.buckets.iter().sum::<usize>(), s.count);
    }

    #[test]
    fn stages_split_the_frame_without_gaps() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let marks = Marks {
            start,
            committed: at(1),
            built: at(3),
            advanced: at(4),
            acquiring: at(5),
            acquired: at(9),
            encoded: at(12),
            rendered: at(13),
        };
        let mut spans = Spans::default();
        spans.time[Span::View as usize] = Duration::from_millis(1);
        spans.time[Span::Layout as usize] = Duration::from_millis(1);
        spans.time[Span::Shape as usize] = Duration::from_millis(1);
        let stages = marks.stages(at(14), Duration::from_millis(2), Some(at(0)), spans);
        let ms: Vec<_> = stages.iter().map(|s| s.map(|d| d.as_millis())).collect();
        let expected = [2, 1, 1, 2, 1, 0, 1, 2, 1, 4, 4, 1, 1, 14, 14, 12].map(Some);
        assert_eq!(ms, expected);
        // Every stage inside the redraw adds up to the total.
        let at_stage = |stage: Stage| ms[stage as usize];
        let inside: u128 = [
            Stage::Update,
            Stage::Scene,
            Stage::Sync,
            Stage::Prepare,
            Stage::Acquire,
            Stage::Submit,
            Stage::Present,
        ]
        .into_iter()
        .filter_map(at_stage)
        .sum();
        assert_eq!(Some(inside), at_stage(Stage::Total));
        let idle = marks.stages(at(14), Duration::ZERO, None, Spans::default());
        assert_eq!(
            (
                idle[Stage::Input as usize],
                idle[Stage::KeyToFrame as usize]
            ),
            (None, None)
        );
    }

    #[test]
    fn both_reports_carry_the_same_numbers() {
        let mut section = Section::new("typing");
        let start = Instant::now();
        let presented = start + Duration::from_millis(3);
        let stages =
            Marks::at(start).stages(presented, Duration::ZERO, Some(start), Spans::default());
        section.add(stages, [4, 5, 6]);
        section.unchanged = 2;
        let text = text_report("test", std::slice::from_ref(&section));
        assert!(text.contains("[typing] 0.0 s, 1 frames, 2 unchanged, 0 missed"));
        assert!(text.contains("key_to_frame         1    3.000"), "{text}");
        assert!(
            !text.contains("\ninput "),
            "a stage with no sample has no row"
        );
        let json: Value = serde_json::from_str(&json_report("test", &[section])).unwrap();
        let stages = &json["sections"][0]["stages"];
        assert_eq!(stages["key_to_frame"]["median_ms"], 3.0);
        assert_eq!(stages["total"]["count"], 1);
        assert!(stages["input"].is_null());
        assert_eq!(json["sections"][0]["counts"]["shaped"], 6);
    }
}
