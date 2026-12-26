//! Headless latest-wins RGBA frame/scene session. No window, IPC, GPU interop,
//! filesystem, script evaluation or implicit source loading.
use crate::{
    Completion, Error, Extent, FrameId, Generation, Lease, Surface,
    dynamics::{ClockInput, Tick, Timing},
    scene::{PainterBudget, Scene, SceneError, ScenePainter, TextRasterizer},
};
use std::sync::Arc;
#[cfg(all(
    feature = "scene-json",
    feature = "scene-script",
    not(target_arch = "wasm32")
))]
#[path = "scripted_stream.rs"]
mod scripted_stream;
#[cfg(all(
    feature = "scene-json",
    feature = "scene-script",
    feature = "native-gpu",
    not(target_arch = "wasm32")
))]
pub use scripted_stream::native::{
    NativeFrameMetadata, NativeScriptedConfig, NativeScriptedEffect, NativeScriptedFrame,
    NativeScriptedSceneSession, NativeScriptedStreamError,
};
#[cfg(all(
    feature = "scene-json",
    feature = "scene-script",
    not(target_arch = "wasm32")
))]
pub use scripted_stream::{ScriptedDispatchReport, ScriptedSceneSession, ScriptedStreamError};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamSource {
    pub id: u64,
    pub revision: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamSize {
    pub serial: u64,
    pub extent: Extent,
}
#[derive(Clone, Copy, Debug)]
pub struct StreamBudget {
    pub frame_bytes: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamError {
    Closed,
    Hidden,
    InvalidSource,
    SceneAlreadyStarted,
    StaleSource,
    StaleSize,
    ConflictingSize,
    InvalidSequence,
    StaleSequence,
    ForeignPermit,
    StalePermit,
    Budget,
    Transport(Error),
    Scene(SceneError),
    Invariant,
}
impl From<Error> for StreamError {
    fn from(v: Error) -> Self {
        Self::Transport(v)
    }
}
impl From<SceneError> for StreamError {
    fn from(v: SceneError) -> Self {
        Self::Scene(v)
    }
}
impl std::fmt::Display for StreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for StreamError {}
/// Unforgeable local production capability for current owner/source/size and
/// visibility generation. Capture before starting asynchronous work.
#[derive(Clone, Debug)]
pub struct FramePermit {
    owner: Arc<()>,
    generation: Generation,
    source: StreamSource,
    size: StreamSize,
}
impl FramePermit {
    pub fn source(&self) -> StreamSource {
        self.source
    }
    pub fn size(&self) -> StreamSize {
        self.size
    }
    pub fn generation(&self) -> u64 {
        self.generation.number()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptObservation {
    FirstPresented,
    Presented,
    Stale,
}
/// Authentic receipt from a consumed lease. Host must acknowledge only after
/// successful actual copy/submission, not just queueing work.
pub struct FrameReceipt {
    owner: Arc<()>,
    source: StreamSource,
    size: StreamSize,
    frame: FrameId,
    producer_sequence: u64,
    completion: Completion,
}
impl FrameReceipt {
    pub fn completion(&self) -> Completion {
        self.completion
    }
    pub fn source(&self) -> StreamSource {
        self.source
    }
    pub fn size(&self) -> StreamSize {
        self.size
    }
    pub fn frame_id(&self) -> FrameId {
        self.frame
    }
    pub fn producer_sequence(&self) -> u64 {
        self.producer_sequence
    }
}
/// Own the lease until consuming/copying it ends; drop for any non-presented
/// outcome. One old in-flight lease remains bounded across resize/replacement.
#[must_use = "acknowledge after presentation or drop to release"]
pub struct StreamLease {
    owner: Arc<()>,
    source: StreamSource,
    size: StreamSize,
    producer_sequence: u64,
    lease: Lease,
}
impl StreamLease {
    pub fn source(&self) -> StreamSource {
        self.source
    }
    pub fn size(&self) -> StreamSize {
        self.size
    }
    pub fn id(&self) -> FrameId {
        self.lease.id()
    }
    pub fn producer_sequence(&self) -> u64 {
        self.producer_sequence
    }
    pub fn pixels(&self) -> &[u8] {
        self.lease.pixels()
    }
    pub fn is_current(&self) -> Result<bool, StreamError> {
        Ok(self.lease.is_current()?)
    }
    pub fn acknowledge(self) -> Result<FrameReceipt, StreamError> {
        let frame = self.lease.id();
        let completion = self.lease.acknowledge()?;
        Ok(FrameReceipt {
            owner: self.owner,
            source: self.source,
            size: self.size,
            producer_sequence: self.producer_sequence,
            frame,
            completion,
        })
    }
}
/// Serialized host coordinator over the existing bounded Surface. Exactly one
/// pending latest frame and one borrowed owned lease across all generations.
/// Source revision and size serial are caller-owned; no ambient authority.
pub struct FrameStream {
    owner: Arc<()>,
    surface: Surface,
    generation: Generation,
    source: StreamSource,
    size: StreamSize,
    budget: StreamBudget,
    visible: bool,
    closed: bool,
    last_sequence: u64,
    pending: Option<(FrameId, u64)>,
    first_presented: bool,
}
impl FrameStream {
    pub fn new(
        source: StreamSource,
        size: StreamSize,
        budget: StreamBudget,
    ) -> Result<Self, StreamError> {
        validate_source(source)?;
        validate_size(size, budget)?;
        let surface = Surface::new(size.extent);
        let generation = surface.generation()?;
        Ok(Self {
            owner: Arc::new(()),
            surface,
            generation,
            source,
            size,
            budget,
            visible: false,
            closed: false,
            last_sequence: 0,
            pending: None,
            first_presented: false,
        })
    }
    fn open(&self) -> Result<(), StreamError> {
        if self.closed {
            Err(StreamError::Closed)
        } else {
            Ok(())
        }
    }
    fn invalidate(&mut self, extent: Extent) -> Result<(), StreamError> {
        self.generation = self.surface.resize(extent)?;
        self.last_sequence = 0;
        self.pending = None;
        self.first_presented = false;
        Ok(())
    }
    pub fn permit(&self) -> Result<FramePermit, StreamError> {
        self.open()?;
        if !self.visible {
            return Err(StreamError::Hidden);
        }
        Ok(FramePermit {
            owner: self.owner.clone(),
            generation: self.generation.clone(),
            source: self.source,
            size: self.size,
        })
    }
    pub fn visible(&self) -> bool {
        self.visible && !self.closed
    }
    pub fn source(&self) -> StreamSource {
        self.source
    }
    pub fn size(&self) -> StreamSize {
        self.size
    }
    pub fn set_visible(&mut self, visible: bool) -> Result<(), StreamError> {
        self.open()?;
        if self.visible != visible {
            self.invalidate(self.size.extent)?;
            self.visible = visible;
        }
        Ok(())
    }
    pub fn resize(&mut self, size: StreamSize) -> Result<(), StreamError> {
        self.open()?;
        validate_size(size, self.budget)?;
        if size.serial < self.size.serial {
            return Err(StreamError::StaleSize);
        }
        if size.serial == self.size.serial {
            if size != self.size {
                return Err(StreamError::ConflictingSize);
            }
            return Ok(());
        }
        self.invalidate(size.extent)?;
        self.size = size;
        Ok(())
    }
    /// Same ID must have strictly newer source revision. A different ID is an
    /// explicit selection and may use its own revision sequence.
    pub fn replace_source(&mut self, source: StreamSource) -> Result<(), StreamError> {
        self.open()?;
        validate_source(source)?;
        if source.id == self.source.id && source.revision <= self.source.revision {
            return Err(StreamError::StaleSource);
        }
        self.invalidate(self.size.extent)?;
        self.source = source;
        Ok(())
    }
    fn check(&self, permit: &FramePermit, sequence: u64) -> Result<(), StreamError> {
        self.open()?;
        if !Arc::ptr_eq(&self.owner, &permit.owner) {
            return Err(StreamError::ForeignPermit);
        }
        if permit.generation.number() != self.generation.number()
            || permit.source != self.source
            || permit.size != self.size
        {
            return Err(StreamError::StalePermit);
        }
        if !self.visible {
            return Err(StreamError::Hidden);
        }
        if sequence == 0 {
            return Err(StreamError::InvalidSequence);
        }
        if sequence <= self.last_sequence {
            return Err(StreamError::StaleSequence);
        }
        Ok(())
    }
    fn accepted(&mut self, frame: FrameId, sequence: u64) -> FrameId {
        self.last_sequence = sequence;
        self.pending = Some((frame, sequence));
        frame
    }
    /// Copy from a reusable painter/frame buffer into the bounded latest slot.
    pub fn offer(
        &mut self,
        permit: &FramePermit,
        sequence: u64,
        pixels: &[u8],
    ) -> Result<FrameId, StreamError> {
        self.check(permit, sequence)?;
        let id = self.surface.publish(&permit.generation, pixels)?;
        Ok(self.accepted(id, sequence))
    }
    /// Transfer owned CPU RGBA bytes. No implicit GPU resource import.
    pub fn offer_owned(
        &mut self,
        permit: &FramePermit,
        sequence: u64,
        pixels: Vec<u8>,
    ) -> Result<FrameId, StreamError> {
        self.check(permit, sequence)?;
        let id = self.surface.publish_owned(&permit.generation, pixels)?;
        Ok(self.accepted(id, sequence))
    }
    pub fn acquire(&mut self) -> Result<Option<StreamLease>, StreamError> {
        self.open()?;
        if !self.visible {
            return Err(StreamError::Hidden);
        }
        let Some(lease) = self.surface.acquire()? else {
            return Ok(None);
        };
        let (frame, sequence) = self.pending.take().ok_or(StreamError::Invariant)?;
        if frame != lease.id() {
            return Err(StreamError::Invariant);
        }
        Ok(Some(StreamLease {
            owner: self.owner.clone(),
            source: self.source,
            size: self.size,
            producer_sequence: sequence,
            lease,
        }))
    }
    /// Observe completion once. A late receipt from previous owner/source/size
    /// or hidden/closed generation cannot signal readiness for current content.
    pub fn observe(&mut self, receipt: FrameReceipt) -> ReceiptObservation {
        if self.closed
            || !self.visible
            || !Arc::ptr_eq(&self.owner, &receipt.owner)
            || receipt.frame.generation != self.generation.number()
            || receipt.source != self.source
            || receipt.size != self.size
            || receipt.completion != Completion::Presented
        {
            return ReceiptObservation::Stale;
        }
        if self.first_presented {
            ReceiptObservation::Presented
        } else {
            self.first_presented = true;
            ReceiptObservation::FirstPresented
        }
    }
    pub fn close(&mut self) -> Result<(), StreamError> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        self.visible = false;
        self.pending = None;
        self.surface.close()?;
        Ok(())
    }
}
impl Drop for FrameStream {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
fn validate_source(source: StreamSource) -> Result<(), StreamError> {
    if source.id == 0 || source.revision == 0 {
        Err(StreamError::InvalidSource)
    } else {
        Ok(())
    }
}
fn validate_size(size: StreamSize, budget: StreamBudget) -> Result<(), StreamError> {
    if size.serial == 0 {
        return Err(StreamError::StaleSize);
    }
    if size.extent.byte_len() > budget.frame_bytes {
        return Err(StreamError::Budget);
    }
    Ok(())
}
/// CPU reference scene producer wired to the exact same bounded stream. It
/// never renders hidden scenes or publishes a stale producer permit. Host
/// serializes real scene actions, clock inputs and consumer presentation.
pub struct SceneSession {
    scene: Scene,
    painter: ScenePainter,
    stream: FrameStream,
}
impl SceneSession {
    pub fn new(
        mut scene: Scene,
        source: StreamSource,
        size: StreamSize,
        stream_budget: StreamBudget,
        painter_budget: PainterBudget,
    ) -> Result<Self, StreamError> {
        if !scene.fresh_for_session() {
            return Err(StreamError::SceneAlreadyStarted);
        }
        let stream = FrameStream::new(source, size, stream_budget)?;
        scene.resize(size.extent)?;
        Ok(Self {
            scene,
            painter: ScenePainter::new(painter_budget),
            stream,
        })
    }
    pub fn permit(&self) -> Result<FramePermit, StreamError> {
        self.stream.permit()
    }
    pub fn set_visible(&mut self, visible: bool, input: ClockInput) -> Result<(), StreamError> {
        self.stream.open()?;
        if self.stream.visible() != visible {
            self.scene
                .tick(input, if visible { Tick::Resume } else { Tick::Pause })?;
            self.stream.set_visible(visible)?;
        }
        Ok(())
    }
    pub fn resize(&mut self, size: StreamSize) -> Result<(), StreamError> {
        self.stream.resize(size)?;
        self.scene.resize(size.extent)?;
        Ok(())
    }
    pub fn replace_scene(
        &mut self,
        mut scene: Scene,
        source: StreamSource,
    ) -> Result<(), StreamError> {
        if !scene.fresh_for_session() {
            return Err(StreamError::SceneAlreadyStarted);
        }
        scene.resize(self.stream.size.extent)?;
        self.stream.replace_source(source)?;
        self.scene.close();
        self.painter.release_buffers();
        self.scene = scene;
        Ok(())
    }
    pub fn render_frame(
        &mut self,
        permit: &FramePermit,
        sequence: u64,
        input: ClockInput,
        fonts: &mut impl TextRasterizer,
        font_revision: u64,
    ) -> Result<(FrameId, Timing), StreamError> {
        self.render_tick(permit, sequence, input, Tick::Frame, fonts, font_revision)
    }
    pub fn seek_frame(
        &mut self,
        permit: &FramePermit,
        sequence: u64,
        input: ClockInput,
        playhead: std::time::Duration,
        fonts: &mut impl TextRasterizer,
        font_revision: u64,
    ) -> Result<(FrameId, Timing), StreamError> {
        self.render_tick(
            permit,
            sequence,
            input,
            Tick::Seek(playhead),
            fonts,
            font_revision,
        )
    }
    fn render_tick(
        &mut self,
        permit: &FramePermit,
        sequence: u64,
        input: ClockInput,
        action: Tick,
        fonts: &mut impl TextRasterizer,
        font_revision: u64,
    ) -> Result<(FrameId, Timing), StreamError> {
        self.stream.check(permit, sequence)?;
        let timing = self.scene.tick(input, action)?;
        let frame = self.painter.render(&self.scene, fonts, font_revision)?;
        let id = self.stream.offer(permit, sequence, frame.pixels)?;
        Ok((id, timing))
    }
    pub fn acquire(&mut self) -> Result<Option<StreamLease>, StreamError> {
        self.stream.acquire()
    }
    pub fn observe(&mut self, receipt: FrameReceipt) -> ReceiptObservation {
        self.stream.observe(receipt)
    }
    pub fn close(&mut self) -> Result<(), StreamError> {
        self.scene.close();
        self.painter.release_buffers();
        self.stream.close()
    }
}
impl Drop for SceneSession {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
