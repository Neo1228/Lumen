//! State shared between the handle and the worker thread.

use super::*;

pub(super) struct PendingFrame {
    pub(super) seq: u64,
    pub(super) bytes: Arc<[u8]>,
    pub(super) consumed: bool,
}

pub(super) struct SharedInner {
    pub(super) snapshot: LiveSnapshot,
    pub(super) frame: Option<PendingFrame>,
    pub(super) next_frame_seq: u64,
}

/// Shared snapshot + single pending frame slot read by the UI thread.
#[derive(Debug)]
pub struct LiveShared {
    pub(super) inner: Mutex<SharedInner>,
}

impl std::fmt::Debug for SharedInner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedInner")
            .field("snapshot", &self.snapshot)
            .field(
                "frame",
                &self
                    .frame
                    .as_ref()
                    .map(|frame| (frame.seq, frame.bytes.len())),
            )
            .field("next_frame_seq", &self.next_frame_seq)
            .finish()
    }
}

impl LiveShared {
    pub(super) fn new() -> Self {
        Self {
            inner: Mutex::new(SharedInner {
                snapshot: LiveSnapshot::default(),
                frame: None,
                next_frame_seq: 1,
            }),
        }
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, SharedInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Clone of the latest snapshot.
    pub fn snapshot(&self) -> LiveSnapshot {
        self.lock().snapshot.clone()
    }

    /// Revision number of the latest snapshot.
    pub fn revision(&self) -> u64 {
        self.lock().snapshot.revision
    }

    /// Whether the bridge currently holds a live page connection.
    pub fn status_connected(&self) -> bool {
        self.lock().snapshot.status.is_connected()
    }

    /// Sequence number of the pending frame slot, without consuming it.
    pub fn frame_seq(&self) -> Option<u64> {
        self.lock().frame.as_ref().map(|frame| frame.seq)
    }

    /// Latest pending frame bytes, marking the slot consumed. The view decodes
    /// it into its single `Image` cache entry and drops the previous decode.
    pub fn live_frame(&self) -> Option<(u64, Arc<[u8]>)> {
        let mut inner = self.lock();
        let frame = inner.frame.as_mut()?;
        frame.consumed = true;
        Some((frame.seq, Arc::clone(&frame.bytes)))
    }

    pub(super) fn update<R>(&self, edit: impl FnOnce(&mut LiveSnapshot) -> R) -> R {
        let mut inner = self.lock();
        let result = edit(&mut inner.snapshot);
        inner.snapshot.revision = inner.snapshot.revision.wrapping_add(1);
        result
    }

    pub(super) fn set_frame(&self, bytes: Vec<u8>) {
        let bytes: Arc<[u8]> = Arc::from(bytes);
        let mut inner = self.lock();
        let mut dropped = false;
        if let Some(previous) = &inner.frame
            && !previous.consumed
        {
            dropped = true;
        }
        let seq = inner.next_frame_seq;
        inner.next_frame_seq = seq.wrapping_add(1);
        inner.frame = Some(PendingFrame {
            seq,
            bytes,
            consumed: false,
        });
        if dropped {
            inner.snapshot.dropped_frames = inner.snapshot.dropped_frames.saturating_add(1);
            inner.snapshot.revision = inner.snapshot.revision.wrapping_add(1);
        }
    }

    pub(super) fn note_dropped_frame(&self) {
        let mut inner = self.lock();
        inner.snapshot.dropped_frames = inner.snapshot.dropped_frames.saturating_add(1);
        inner.snapshot.revision = inner.snapshot.revision.wrapping_add(1);
    }
}
