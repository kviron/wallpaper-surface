//! Portable frame transport and reference CPU cover sampling. No OS capture.
#[cfg(feature = "animated-image")]
pub mod animated_image;
mod blur;
pub mod dynamics;
pub mod effects;
#[cfg(all(feature = "external-video", not(target_arch = "wasm32")))]
pub mod external_video;
#[cfg(feature = "font-raster")]
pub mod font;
pub mod frame_stream;
#[cfg(feature = "image-decode")]
pub mod media_image;
#[cfg(all(feature = "native-gpu", not(target_arch = "wasm32")))]
pub mod native_gpu;
pub mod package;
pub mod particles;
pub mod runtime;
pub mod scene;
#[cfg(feature = "scene-json")]
pub mod scene_json;
#[cfg(all(feature = "scene-script", not(target_arch = "wasm32")))]
pub mod scene_script;
pub mod texture;
pub use blur::{blur_rgba, blur_rgba_into};
mod playback;
pub use playback::{
    Crossfade, Easing, FramePacer, MixError, PresentationRate, TransitionState, mix_rgba,
};
mod color;
pub use color::{GradeError, ImageGrade};
mod render;
pub use render::{
    Anchor, FitMode, FitOptions, cover_rgba, cover_rgba_into, fit_rgba, fit_rgba_into,
};
use std::{
    fmt,
    sync::{Arc, Mutex},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidExtent,
    FrameLength,
    Closed,
    StaleGeneration,
    Busy,
    SequenceExhausted,
    AllocationFailed,
    Poisoned,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Error {}

/// Tightly packed RGBA8, top-left origin, row-major, straight alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Extent {
    width: u32,
    height: u32,
    bytes: usize,
}
impl Extent {
    pub fn new(width: u32, height: u32) -> Result<Self, Error> {
        if width == 0 || height == 0 {
            return Err(Error::InvalidExtent);
        }
        let bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .filter(|&n| n <= isize::MAX as usize)
            .ok_or(Error::InvalidExtent)?;
        Ok(Self {
            width,
            height,
            bytes,
        })
    }
    pub const fn width(self) -> u32 {
        self.width
    }
    pub const fn height(self) -> u32 {
        self.height
    }
    pub const fn byte_len(self) -> usize {
        self.bytes
    }
}
#[derive(Debug)]
struct Epoch {
    number: u64,
    extent: Extent,
}

/// Producer capability for exactly one surface generation. Cannot be forged.
#[derive(Debug, Clone)]
pub struct Generation(Arc<Epoch>);
impl Generation {
    pub fn number(&self) -> u64 {
        self.0.number
    }
    pub fn extent(&self) -> Extent {
        self.0.extent
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameId {
    pub generation: u64,
    pub sequence: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Completion {
    Presented,
    Stale,
}

struct Frame {
    id: FrameId,
    extent: Extent,
    bytes: Vec<u8>,
}
struct State {
    epoch: Arc<Epoch>,
    sequence: u64,
    pending: Option<Frame>,
    in_flight: Option<FrameId>,
    closed: bool,
}
/// Thread-safe hand-off for cooperative producer and consumer. Owns at most one
/// unleased latest frame. A lease holds the only possible outstanding frame.
/// Publishing replaces the pending slot; it never creates an unbounded queue.
pub struct Surface {
    state: Arc<Mutex<State>>,
}
impl Surface {
    pub fn new(extent: Extent) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                epoch: Arc::new(Epoch { number: 1, extent }),
                sequence: 0,
                pending: None,
                in_flight: None,
                closed: false,
            })),
        }
    }
    pub fn generation(&self) -> Result<Generation, Error> {
        let s = self.state.lock().map_err(|_| Error::Poisoned)?;
        if s.closed {
            return Err(Error::Closed);
        }
        Ok(Generation(s.epoch.clone()))
    }
    /// Invalidate every earlier producer permit and discard queued pixels.
    /// The outstanding lease remains bounded until its owner releases it.
    pub fn resize(&self, extent: Extent) -> Result<Generation, Error> {
        let mut s = self.state.lock().map_err(|_| Error::Poisoned)?;
        if s.closed {
            return Err(Error::Closed);
        }
        let number = s
            .epoch
            .number
            .checked_add(1)
            .ok_or(Error::SequenceExhausted)?;
        s.pending = None;
        s.epoch = Arc::new(Epoch { number, extent });
        Ok(Generation(s.epoch.clone()))
    }
    /// Caller supplies exact tightly-packed bytes. No other interpretation.
    /// Rejected submissions do not consume sequence IDs or replace a frame.
    pub fn publish(&self, generation: &Generation, bytes: &[u8]) -> Result<FrameId, Error> {
        let mut s = self.state.lock().map_err(|_| Error::Poisoned)?;
        if s.closed {
            return Err(Error::Closed);
        }
        if !Arc::ptr_eq(&s.epoch, &generation.0) {
            return Err(Error::StaleGeneration);
        }
        let extent = s.epoch.extent;
        if bytes.len() != extent.byte_len() {
            return Err(Error::FrameLength);
        }
        let sequence = s.sequence.checked_add(1).ok_or(Error::SequenceExhausted)?;
        let id = FrameId {
            generation: s.epoch.number,
            sequence,
        };
        // All pending frames belong to this epoch. Replace in-place.
        if let Some(frame) = s.pending.as_mut() {
            frame.bytes.copy_from_slice(bytes);
            frame.id = id;
        } else {
            let mut owned = Vec::new();
            owned
                .try_reserve_exact(bytes.len())
                .map_err(|_| Error::AllocationFailed)?;
            owned.extend_from_slice(bytes);
            s.pending = Some(Frame {
                id,
                extent,
                bytes: owned,
            });
        }
        s.sequence = sequence;
        Ok(id)
    }
    /// Transfer owned tightly-packed RGBA bytes without cloning the payload.
    /// A rejected offer drops the caller's owned bytes; the pending frame and
    /// sequence remain unchanged. The logical byte length, not capacity, is
    /// the frame contract. Oversized caller capacity is retired on admission.
    pub fn publish_owned(&self, generation: &Generation, bytes: Vec<u8>) -> Result<FrameId, Error> {
        let mut s = self.state.lock().map_err(|_| Error::Poisoned)?;
        if s.closed {
            return Err(Error::Closed);
        }
        if !Arc::ptr_eq(&s.epoch, &generation.0) {
            return Err(Error::StaleGeneration);
        }
        let extent = s.epoch.extent;
        if bytes.len() != extent.byte_len() {
            return Err(Error::FrameLength);
        }
        let sequence = s.sequence.checked_add(1).ok_or(Error::SequenceExhausted)?;
        let id = FrameId {
            generation: s.epoch.number,
            sequence,
        };
        let bytes = bytes.into_boxed_slice().into_vec();
        s.pending = Some(Frame { id, extent, bytes });
        s.sequence = sequence;
        Ok(id)
    }
    /// Non-blocking polling. At most one lease is outstanding, even after
    /// resize; a slow consumer observes only the newest queued frame.
    pub fn acquire(&self) -> Result<Option<Lease>, Error> {
        let mut s = self.state.lock().map_err(|_| Error::Poisoned)?;
        if s.closed {
            return Err(Error::Closed);
        }
        if s.in_flight.is_some() {
            return Err(Error::Busy);
        }
        Ok(s.pending.take().map(|frame| {
            s.in_flight = Some(frame.id);
            Lease {
                state: self.state.clone(),
                frame,
            }
        }))
    }
    /// Idempotent. No new frames or leases after close.
    pub fn close(&self) -> Result<(), Error> {
        let mut s = self.state.lock().map_err(|_| Error::Poisoned)?;
        s.closed = true;
        s.pending = None;
        Ok(())
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[must_use = "retain the lease until copying/presentation ends; acknowledge or drop it"]
pub struct Lease {
    state: Arc<Mutex<State>>,
    frame: Frame,
}
impl Lease {
    pub fn id(&self) -> FrameId {
        self.frame.id
    }
    pub fn extent(&self) -> Extent {
        self.frame.extent
    }
    pub fn pixels(&self) -> &[u8] {
        &self.frame.bytes
    }
    /// Advisory freshness check. Presentation and resize must be serialized
    /// by the embedding host; a check alone cannot prevent concurrent paint.
    pub fn is_current(&self) -> Result<bool, Error> {
        let s = self.state.lock().map_err(|_| Error::Poisoned)?;
        Ok(!s.closed && s.epoch.number == self.frame.id.generation)
    }
    /// Caller reports that copy/presentation finished. Does not itself paint.
    /// Acknowledgement after resize/close is stale; still releases the lease.
    pub fn acknowledge(mut self) -> Result<Completion, Error> {
        self.release()
    }
    fn release(&mut self) -> Result<Completion, Error> {
        let mut s = self.state.lock().map_err(|_| Error::Poisoned)?;
        let current = !s.closed && s.epoch.number == self.frame.id.generation;
        // Deallocate leased bytes before opening the slot to another consumer.
        drop(std::mem::take(&mut self.frame.bytes));
        if s.in_flight == Some(self.frame.id) {
            s.in_flight = None;
        }
        Ok(if current {
            Completion::Presented
        } else {
            Completion::Stale
        })
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let _ = self.release();
    }
}
