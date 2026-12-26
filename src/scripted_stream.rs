//! Explicit authored script source, existing SceneSession frame transport.
use super::*;
use crate::{
    runtime::{DispatchReport, HostEvent},
    scene_json::script_package::PreparedScriptScene,
    scene_script::{SceneScriptError, group::ScriptGroup},
};
use std::{sync::atomic::AtomicBool, time::Duration};
#[cfg(feature = "native-gpu")]
#[path = "native_scripted_stream.rs"]
pub(crate) mod native;

#[derive(Debug, PartialEq, Eq)]
pub enum ScriptedStreamError {
    Stream(StreamError),
    Script(SceneScriptError),
}
impl From<StreamError> for ScriptedStreamError {
    fn from(e: StreamError) -> Self {
        Self::Stream(e)
    }
}
impl From<SceneScriptError> for ScriptedStreamError {
    fn from(e: SceneScriptError) -> Self {
        Self::Script(e)
    }
}
impl std::fmt::Display for ScriptedStreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ScriptedStreamError {}

/// Scheduler event counts and actual attempted guest invocations are distinct
/// under script fanout. Local command count includes idempotent no-op cancels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptedDispatchReport {
    pub dispatch: DispatchReport,
    pub guest_invocations: usize,
    pub local_actions: usize,
}
/// The ordinary SceneSession's exact same scene, painter, stream, generation
/// and leases plus independently isolated package-bound scripts. No raw scene
/// access or bypass render method. Preparation is a separate explicit host step.
pub struct ScriptedSceneSession {
    base: SceneSession,
    scripts: ScriptGroup,
    resume: bool,
    clock_floor: Option<Duration>,
}
impl ScriptedSceneSession {
    pub fn new(
        prepared: PreparedScriptScene,
        source: StreamSource,
        size: StreamSize,
        stream_budget: StreamBudget,
        painter_budget: PainterBudget,
    ) -> Result<Self, ScriptedStreamError> {
        if !prepared.is_active() {
            return Err(SceneScriptError::Closed.into());
        }
        let PreparedScriptScene { scene, scripts } = prepared;
        let base = SceneSession::new(scene, source, size, stream_budget, painter_budget)?;
        Ok(Self {
            base,
            scripts,
            resume: true,
            clock_floor: None,
        })
    }
    pub fn permit(&self) -> Result<FramePermit, StreamError> {
        self.base.permit()
    }
    pub fn is_active(&self) -> bool {
        self.scripts.is_active()
    }
    /// Pause ticks no guest, no hidden render. Reveal arms a single Resume
    /// tick on the first newly permitted frame (no duplicate script update).
    pub fn set_visible(
        &mut self,
        visible: bool,
        input: ClockInput,
    ) -> Result<(), ScriptedStreamError> {
        self.base.stream.open()?;
        if self.base.stream.visible() == visible {
            return Ok(());
        }
        if !self.is_active() {
            return Err(SceneScriptError::Closed.into());
        }
        if self
            .clock_floor
            .is_some_and(|minimum| input.monotonic < minimum)
        {
            return Err(SceneScriptError::InvalidClock.into());
        }
        let result = (|| {
            if visible {
                // Validate civil time now; first frame may carry a fresher sample.
                crate::dynamics::CivilTime::from_utc_millis(input.utc_millis, input.offset_minutes)
                    .map_err(|_| SceneScriptError::InvalidClock)?;
                self.base.stream.set_visible(true)?;
                self.resume = true;
                self.clock_floor = Some(input.monotonic);
            } else {
                self.base.set_visible(false, input)?;
                self.resume = true;
                self.clock_floor = Some(input.monotonic);
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = self.close();
        }
        result
    }
    pub fn resize(&mut self, size: StreamSize) -> Result<(), ScriptedStreamError> {
        self.base.resize(size)?;
        Ok(())
    }
    /// New package scripts must already have been granted and prepared by the
    /// host. A rejected candidate does not revoke the current source.
    pub fn replace_scene(
        &mut self,
        prepared: PreparedScriptScene,
        source: StreamSource,
    ) -> Result<(), ScriptedStreamError> {
        if !prepared.is_active() {
            return Err(SceneScriptError::Closed.into());
        }
        let PreparedScriptScene { scene, scripts } = prepared;
        self.base.replace_scene(scene, source)?;
        self.scripts.close();
        self.scripts = scripts;
        self.resume = true;
        Ok(())
    }
    fn check_scripted_frame(
        &self,
        permit: &FramePermit,
        sequence: u64,
        input: ClockInput,
    ) -> Result<(), ScriptedStreamError> {
        self.base.stream.check(permit, sequence)?;
        if self
            .clock_floor
            .is_some_and(|minimum| input.monotonic < minimum)
        {
            return Err(SceneScriptError::InvalidClock.into());
        }
        Ok(())
    }
    fn advance_scripted_frame(
        &mut self,
        input: ClockInput,
        events: &[HostEvent],
        cancel: &AtomicBool,
    ) -> Result<(Timing, ScriptedDispatchReport), ScriptedStreamError> {
        let tick = if self.resume {
            Tick::Resume
        } else {
            Tick::Frame
        };
        let (timing, dispatch, guest_invocations, local_actions) =
            self.scripts
                .advance(&mut self.base.scene, input, tick, events, cancel)?;
        Ok((
            timing,
            ScriptedDispatchReport {
                dispatch,
                guest_invocations,
                local_actions,
            },
        ))
    }
    fn finish_scripted_frame(&mut self, input: ClockInput) {
        self.resume = false;
        self.clock_floor = Some(input.monotonic);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn render_frame(
        &mut self,
        permit: &FramePermit,
        sequence: u64,
        input: ClockInput,
        events: &[HostEvent],
        cancel: &AtomicBool,
        fonts: &mut impl TextRasterizer,
        font_revision: u64,
    ) -> Result<(FrameId, Timing, ScriptedDispatchReport), ScriptedStreamError> {
        self.check_scripted_frame(permit, sequence, input)?;
        let result = (|| {
            let (timing, report) = self.advance_scripted_frame(input, events, cancel)?;
            let frame = self
                .base
                .painter
                .render(&self.base.scene, fonts, font_revision)
                .map_err(StreamError::Scene)?;
            let id = self.base.stream.offer(permit, sequence, frame.pixels)?;
            self.finish_scripted_frame(input);
            Ok((id, timing, report))
        })();
        // A failed script transaction never reaches render or publication. A
        // later painter/offer failure is terminal too (no replay of committed JS).
        if result.is_err() {
            let _ = self.close();
        }
        result
    }
    pub fn acquire(&mut self) -> Result<Option<StreamLease>, StreamError> {
        self.base.acquire()
    }
    pub fn observe(&mut self, receipt: FrameReceipt) -> ReceiptObservation {
        self.base.observe(receipt)
    }
    pub fn close(&mut self) -> Result<(), StreamError> {
        self.scripts.close();
        self.base.close()
    }
}
impl Drop for ScriptedSceneSession {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
