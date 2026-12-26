//! Owned native renderer for explicitly prepared authored scene scripts.
//! No CPU frame bytes, borrowed output cannot escape the consumer callback.
use super::*;
use crate::{
    effects::EffectPlan,
    native_gpu::{
        self, GpuBudget, GpuError, GpuFrame, GpuStats, GpuTextBudget, NativeRenderer,
        effects::{GpuEffectBudget, GpuEffectError, GpuEffectStats, NativeEffectExecutor},
        wgpu,
    },
};
use std::sync::atomic::Ordering;

#[derive(Debug)]
pub enum NativeScriptedStreamError {
    Scripted(ScriptedStreamError),
    Gpu(GpuError),
    Effect(GpuEffectError),
}
impl From<ScriptedStreamError> for NativeScriptedStreamError {
    fn from(e: ScriptedStreamError) -> Self {
        Self::Scripted(e)
    }
}
impl From<StreamError> for NativeScriptedStreamError {
    fn from(e: StreamError) -> Self {
        Self::Scripted(e.into())
    }
}
impl From<SceneScriptError> for NativeScriptedStreamError {
    fn from(e: SceneScriptError) -> Self {
        Self::Scripted(e.into())
    }
}
impl From<GpuError> for NativeScriptedStreamError {
    fn from(e: GpuError) -> Self {
        Self::Gpu(e)
    }
}
impl From<GpuEffectError> for NativeScriptedStreamError {
    fn from(e: GpuEffectError) -> Self {
        Self::Effect(e)
    }
}
impl std::fmt::Display for NativeScriptedStreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for NativeScriptedStreamError {}

pub struct NativeScriptedEffect {
    pub plan: EffectPlan,
    pub budget: GpuEffectBudget,
}
pub struct NativeScriptedConfig {
    pub stream: StreamBudget,
    pub renderer: GpuBudget,
    pub text: GpuTextBudget,
    /// Explicit host-approved typed whole-frame effect; not author shader code.
    pub effect: Option<NativeScriptedEffect>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeFrameMetadata {
    pub id: FrameId,
    pub source: StreamSource,
    pub size: StreamSize,
    pub producer_sequence: u64,
}
/// Native production consumed synchronously, no CPU pending/acquire slot.
/// Receipt exists only after the wrapper's actual same-queue command submission.
pub struct NativeScriptedFrame {
    pub metadata: NativeFrameMetadata,
    pub timing: Timing,
    pub report: ScriptedDispatchReport,
    pub receipt: Option<FrameReceipt>,
}
struct Effect {
    executor: NativeEffectExecutor,
    config: NativeScriptedEffect,
}
/// Uses the identical scripted scene core and admission metadata. Rendering
/// directly consumes the shared GPU plan. Owns all native renderer caches and
/// does not expose a CPU renderer/acquire method or a detachable texture lease.
pub struct NativeScriptedSceneSession {
    core: ScriptedSceneSession,
    renderer: NativeRenderer,
    text: GpuTextBudget,
    effect: Option<Effect>,
    device: wgpu::Device,
    consumer_submission: Option<wgpu::SubmissionIndex>,
}
impl NativeScriptedSceneSession {
    /// Host must prepare scripts and renderer off the UI/render callback thread.
    /// The device and its matching queue are supplied by the trusted host.
    pub async fn new(
        prepared: PreparedScriptScene,
        source: StreamSource,
        size: StreamSize,
        device: wgpu::Device,
        queue: wgpu::Queue,
        config: NativeScriptedConfig,
    ) -> Result<Self, NativeScriptedStreamError> {
        let core = ScriptedSceneSession::new(
            prepared,
            source,
            size,
            config.stream,
            PainterBudget {
                glyph_entries: 0,
                glyph_bytes: 0,
            },
        )?;
        let renderer = NativeRenderer::new(device.clone(), queue.clone(), config.renderer).await?;
        let effect = if let Some(config) = config.effect {
            Some(Effect {
                executor: NativeEffectExecutor::new(device.clone(), queue).await?,
                config,
            })
        } else {
            None
        };
        Ok(Self {
            core,
            renderer,
            text: config.text,
            effect,
            device,
            consumer_submission: None,
        })
    }
    pub fn permit(&self) -> Result<FramePermit, StreamError> {
        self.core.permit()
    }
    pub fn is_active(&self) -> bool {
        self.core.is_active()
    }
    pub fn renderer_stats(&self) -> GpuStats {
        self.renderer.stats()
    }
    pub fn effect_stats(&self) -> Option<GpuEffectStats> {
        self.effect.as_ref().map(|e| e.executor.stats())
    }
    pub fn set_visible(
        &mut self,
        visible: bool,
        input: ClockInput,
    ) -> Result<(), NativeScriptedStreamError> {
        let result = self.core.set_visible(visible, input);
        if result.is_err() && !self.core.is_active() {
            let _ = self.close();
        }
        Ok(result?)
    }
    pub fn resize(&mut self, size: StreamSize) -> Result<(), NativeScriptedStreamError> {
        Ok(self.core.resize(size)?)
    }
    fn wait_consumer(&mut self) {
        if let Some(submission) = self.consumer_submission.take() {
            let _ = self
                .device
                .poll(wgpu::Maintain::WaitForSubmissionIndex(submission));
        }
    }
    pub fn replace_scene(
        &mut self,
        prepared: PreparedScriptScene,
        source: StreamSource,
    ) -> Result<(), NativeScriptedStreamError> {
        // If admission fails, existing generation, scripts and GPU caches are unchanged.
        self.core.replace_scene(prepared, source)?;
        self.wait_consumer();
        self.renderer.retire_scene_resources();
        Ok(())
    }
    /// The callback encodes consumption of this exact same-device texture and
    /// returns one command buffer; None explicitly drops the frame. The wrapper
    /// submits the command itself, then issues a one-use receipt. The trusted
    /// host must not clone/retain the borrowed texture for later commands or
    /// submit it independently. This is GPU submission, not display scanout.
    #[allow(clippy::too_many_arguments)]
    pub async fn render_frame(
        &mut self,
        permit: &FramePermit,
        sequence: u64,
        input: ClockInput,
        events: &[HostEvent],
        cancel: &AtomicBool,
        fonts: &mut impl TextRasterizer,
        font_revision: u64,
        consume: impl FnOnce(&GpuFrame<'_>, NativeFrameMetadata) -> Option<wgpu::CommandBuffer>,
    ) -> Result<NativeScriptedFrame, NativeScriptedStreamError> {
        // Non-admitted stale inputs cannot advance any script or GPU state.
        self.core.check_scripted_frame(permit, sequence, input)?;
        let metadata = NativeFrameMetadata {
            id: FrameId {
                generation: permit.generation(),
                sequence,
            },
            source: permit.source(),
            size: permit.size(),
            producer_sequence: sequence,
        };
        // Any return/panic/cancel/drop after tick begins is terminal unless the
        // frame has explicitly completed or been dropped by the consumer.
        let mut guard = CloseOnFailure {
            session: self,
            complete: false,
        };
        let s = &mut *guard.session;
        let (timing, report) = s.core.advance_scripted_frame(input, events, cancel)?;
        let plan = s
            .core
            .base
            .scene
            .render_plan()
            .map_err(StreamError::Scene)?;
        let source = s
            .renderer
            .render_with_text(&plan, fonts, font_revision, s.text)
            .await?;
        let chosen = if let Some(effect) = &mut s.effect {
            Some(
                effect
                    .executor
                    .run(&source, &effect.config.plan, effect.config.budget)
                    .await?,
            )
        } else {
            None
        };
        let output = chosen.as_ref().unwrap_or(&source);
        if cancel.load(Ordering::Acquire) {
            return Err(SceneScriptError::Cancelled.into());
        }
        let scope = ConsumerScopes::new(output.device);
        let command = consume(output, metadata);
        if cancel.load(Ordering::Acquire) {
            return Err(SceneScriptError::Cancelled.into());
        }
        // Same queue and the borrowed frame are alive across the actual submit.
        let submitted = if let Some(command) = command {
            s.consumer_submission = Some(output.queue.submit([command]));
            true
        } else {
            false
        };
        scope.finish().await?;
        // No CPU Surface publish / placeholder pixels. The native-only stream
        // has no pending CPU lease; producer sequence is its unique frame ID.
        s.core.base.stream.last_sequence = sequence;
        s.core.finish_scripted_frame(input);
        let receipt = submitted.then(|| FrameReceipt {
            owner: s.core.base.stream.owner.clone(),
            source: metadata.source,
            size: metadata.size,
            frame: metadata.id,
            producer_sequence: sequence,
            completion: Completion::Presented,
        });
        guard.complete = true;
        Ok(NativeScriptedFrame {
            metadata,
            timing,
            report,
            receipt,
        })
    }
    pub fn observe(&mut self, receipt: FrameReceipt) -> ReceiptObservation {
        self.core.observe(receipt)
    }
    pub fn close(&mut self) -> Result<(), StreamError> {
        let result = self.core.close();
        self.wait_consumer();
        if let Some(effect) = &mut self.effect {
            effect.executor.close();
        }
        self.renderer.close();
        result
    }
}
impl Drop for NativeScriptedSceneSession {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
struct CloseOnFailure<'a> {
    session: &'a mut NativeScriptedSceneSession,
    complete: bool,
}
impl Drop for CloseOnFailure<'_> {
    fn drop(&mut self) {
        if !self.complete {
            let _ = self.session.close();
        }
    }
}
// On pinned native wgpu, pop_error_scope pops synchronously and returns a
// ready future. Balance all three scopes even if the host consumer panics.
struct ConsumerScopes {
    device: wgpu::Device,
    active: bool,
}
impl ConsumerScopes {
    fn new(device: &wgpu::Device) -> Self {
        native_gpu::push_scopes(device);
        Self {
            device: device.clone(),
            active: true,
        }
    }
    async fn finish(mut self) -> Result<(), GpuError> {
        self.active = false;
        native_gpu::pop_scopes(&self.device).await
    }
}
impl Drop for ConsumerScopes {
    fn drop(&mut self) {
        if self.active {
            for _ in 0..3 {
                drop(self.device.pop_error_scope());
            }
        }
    }
}
