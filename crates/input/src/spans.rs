//! Sub-frame spans for the frame timing instrument: view build, layout, paint list and text
//! shaping. Off unless [`enable`] ran; an off hook costs one relaxed atomic load.
//!
//! Times are exclusive: a span opened inside another one is not counted in the outer one.
//! They are kept per thread, so only work on the drawing thread is reported.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// A measured part of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    View,
    Layout,
    Paint,
    Shape,
}

/// Work counted per frame: nodes laid out, natural sizes computed, text runs shaped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    Nodes,
    Sized,
    Shaped,
}

/// What the thread did since the last [`take`], indexed by [`Span`] and [`Count`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Spans {
    pub time: [Duration; 4],
    pub counts: [u64; 3],
}

static ENABLED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static SPANS: Cell<Spans> = Cell::new(Spans::default());
    static INNER: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

pub fn enable() {
    ENABLED.store(true, Ordering::Relaxed);
}

#[inline]
fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Times a span until dropped.
#[derive(Debug)]
pub struct Guard {
    span: Span,
    start: Instant,
    outer_inner: Duration,
}

#[inline]
#[must_use]
pub fn span(span: Span) -> Option<Guard> {
    enabled().then(|| Guard {
        span,
        start: Instant::now(),
        outer_inner: INNER.with(|inner| inner.replace(Duration::ZERO)),
    })
}

impl Drop for Guard {
    fn drop(&mut self) {
        let total = self.start.elapsed();
        let inner = INNER.with(|inner| inner.replace(self.outer_inner + total));
        SPANS.with(|spans| {
            let mut value = spans.get();
            value.time[self.span as usize] += total.saturating_sub(inner);
            spans.set(value);
        });
    }
}

#[inline]
pub fn count(count: Count) {
    if enabled() {
        SPANS.with(|spans| {
            let mut value = spans.get();
            value.counts[count as usize] += 1;
            spans.set(value);
        });
    }
}

/// The spans since the last call, which are cleared.
pub fn take() -> Spans {
    SPANS.with(Cell::take)
}
