//! The frame timing instrument of a window. A developer switch, on only when
//! `LUMEN_FRAME_STATS=<path>` is set: the window then writes `<path>.txt` and `<path>.json`. Unset,
//! the window holds no probe and each hook is one `Option` check.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use lumen_input::spans;
use winit::event::{ElementState, Ime, WindowEvent};

use crate::frame_stats::{Marks, Section, json_report, text_report};

/// An input event about to be handled.
#[derive(Clone, Copy)]
pub(super) struct Input {
    arrived: Instant,
    /// A key press or input-method text: the start of a key-to-frame sample.
    key: bool,
}

impl Input {
    pub(super) fn of(event: &WindowEvent) -> Option<Self> {
        let key = match event {
            WindowEvent::KeyboardInput { event, .. } => event.state == ElementState::Pressed,
            WindowEvent::Ime(Ime::Commit(_) | Ime::Preedit(..)) => true,
            WindowEvent::Ime(_)
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::PinchGesture { .. } => false,
            _ => return None,
        };
        Some(Self {
            arrived: Instant::now(),
            key,
        })
    }
}

pub(super) struct Probe {
    out: PathBuf,
    finished: Vec<Section>,
    /// The section being recorded and when it began; `None` while a script discards frames.
    current: Option<(Section, Instant)>,
    pub(super) marks: Marks,
    /// Input handling since the previous presented frame.
    input: Duration,
    /// The oldest key press that no frame has shown yet.
    key_at: Option<Instant>,
    window: String,
}

impl Probe {
    pub(super) fn from_env() -> Option<Box<Self>> {
        #[expect(
            clippy::disallowed_methods,
            reason = "a framework switch, not a login variable"
        )]
        let out = std::env::var_os("LUMEN_FRAME_STATS");
        Some(Box::new(Self::new(PathBuf::from(out?))))
    }

    fn new(out: PathBuf) -> Self {
        spans::enable();
        let now = Instant::now();
        Self {
            out,
            finished: Vec::new(),
            current: Some((Section::new("session"), now)),
            marks: Marks::at(now),
            input: Duration::ZERO,
            key_at: None,
            window: String::new(),
        }
    }

    /// Say what the frames are drawn on; kept in the report header.
    pub(super) fn describe(&mut self, window: impl FnOnce() -> String) {
        if self.window.is_empty() {
            self.window = window();
        }
    }

    pub(super) fn input(&mut self, spent: Duration) {
        self.input += spent;
    }

    /// `input` has been handled.
    pub(super) fn handled(&mut self, input: Input) {
        self.input(input.arrived.elapsed());
        if input.key {
            self.key(input.arrived);
        }
    }

    pub(super) fn key(&mut self, at: Instant) {
        self.key_at.get_or_insert(at);
    }

    /// A redraw begins.
    pub(super) fn start(&mut self) {
        self.marks = Marks::at(Instant::now());
    }

    /// The runtime's frame returned; its view tree was built at `committed`.
    pub(super) fn built(&mut self, committed: Option<Instant>) {
        self.marks.committed = committed.unwrap_or(self.marks.start);
        self.marks.built = Instant::now();
    }

    /// The frame of this redraw reached `present`.
    pub(super) fn presented(&mut self) {
        let spans = spans::take();
        let stages = self
            .marks
            .stages(Instant::now(), self.input, self.key_at.take(), spans);
        self.input = Duration::ZERO;
        if let Some((section, _)) = &mut self.current {
            section.add(stages, spans.counts);
        }
    }

    /// The redraw had nothing new to show. Without a further frame on the way, a waiting key press
    /// changed nothing on screen and is not a sample.
    pub(super) fn unchanged(&mut self, more_coming: bool) {
        if !more_coming {
            self.key_at = None;
            self.input = Duration::ZERO;
            spans::take();
        }
        if let Some((section, _)) = &mut self.current {
            section.unchanged += 1;
        }
    }

    pub(super) fn missed(&mut self) {
        if let Some((section, _)) = &mut self.current {
            section.missed += 1;
        }
    }

    /// End the current section, write the report, and begin `name` (empty: record nothing).
    pub(super) fn section(&mut self, name: &str) {
        self.finish();
        self.write();
        self.input = Duration::ZERO;
        self.key_at = None;
        spans::take();
        self.current = (!name.is_empty()).then(|| (Section::new(name), Instant::now()));
    }

    fn finish(&mut self) {
        if let Some((mut section, since)) = self.current.take() {
            section.seconds = since.elapsed().as_secs_f64();
            if section.frames > 0 {
                self.finished.push(section);
            }
        }
    }

    /// Write `<path>.txt` and `<path>.json` with the finished sections.
    fn write(&self) {
        for (extension, body) in [
            ("txt", text_report(&self.window, &self.finished)),
            ("json", json_report(&self.window, &self.finished)),
        ] {
            let path = self.out.with_extension(extension);
            if let Err(error) = std::fs::write(&path, body) {
                eprintln!("frame stats: cannot write {}: {error}", path.display());
            }
        }
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        self.finish();
        self.write();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe() -> (Probe, PathBuf) {
        let out = std::env::temp_dir().join(format!("lumen-probe-{}", std::process::id()));
        (Probe::new(out.clone()), out)
    }

    #[test]
    fn a_key_press_is_answered_by_the_next_presented_frame_only() {
        let (mut probe, out) = probe();
        let first = Instant::now();
        probe.key(first);
        probe.key(first + Duration::from_secs(1));
        assert_eq!(probe.key_at, Some(first), "the oldest press waits");
        probe.unchanged(true);
        assert_eq!(probe.key_at, Some(first), "another frame is on its way");
        probe.start();
        probe.presented();
        assert_eq!(probe.key_at, None);
        probe.key(first);
        probe.unchanged(false);
        assert_eq!(probe.key_at, None, "nothing on screen changed");
        probe.section("");
        probe.start();
        probe.presented();
        assert_eq!(probe.finished.len(), 1);
        assert_eq!(
            (probe.finished[0].frames, probe.finished[0].unchanged),
            (1, 2)
        );
        drop(probe);
        for extension in ["txt", "json"] {
            let path = out.with_extension(extension);
            assert!(std::fs::read_to_string(&path).unwrap().contains("session"));
            std::fs::remove_file(path).unwrap();
        }
    }
}
