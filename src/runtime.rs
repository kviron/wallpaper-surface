//! Runtime-neutral typed SceneScript-facing event and timer contract.
//! No JS interpreter, source text, eval, filesystem, network or audio capture.
//! A trusted host adapter may later bridge an independently isolated evaluator.
use crate::{
    dynamics::{LayerPatch, NumericField, Timing},
    scene::{PatchGrant, PatchProperty, PatchTarget, Scene, SceneError},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

#[derive(Clone, Debug, PartialEq)]
pub enum UserValue {
    Bool(bool),
    Number(f64),
    Text(String),
    Vec3([f64; 3]),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    Enter,
    Move,
    Down,
    Up,
    Click,
    Leave,
}
#[derive(Clone, Debug)]
pub enum HostEvent {
    Properties(Vec<(String, UserValue)>),
    Resize {
        width: u32,
        height: u32,
    },
    /// Normalized local coordinates and semantic event supplied by host hit-test.
    Pointer {
        kind: PointerKind,
        u: f64,
        v: f64,
    },
    /// Authorized host-provided normalized stereo spectral bands; no capture.
    Audio {
        left: Vec<f32>,
        right: Vec<f32>,
    },
    Media {
        title: String,
        playing: bool,
    },
}
#[derive(Clone, Copy, Debug)]
pub enum Event<'a> {
    Init,
    InitialProperties,
    Input(&'a HostEvent),
    Timer { id: u64, skipped: u128 },
    Update,
}
#[derive(Clone, Copy, Debug)]
pub struct Snapshot<'a> {
    pub timing: Timing,
    pub properties: &'a BTreeMap<String, UserValue>,
}
impl Snapshot<'_> {
    pub fn time_of_day(&self) -> f64 {
        self.timing.civil.day_fraction()
    }
    pub fn frame_time(&self) -> f64 {
        self.timing.frame_delta.as_secs_f64()
    }
    /// Documented five-day engine.runtime wrap. Timers use the full unwrapped
    /// active-running duration, not this presentation value.
    pub fn runtime(&self) -> f64 {
        (self.timing.running.as_secs() % 432_000) as f64
            + f64::from(self.timing.running.subsec_nanos()) / 1_000_000_000.0
    }
}
#[derive(Clone, Copy, Debug)]
pub enum TimerCommand {
    Schedule {
        id: u64,
        delay: Duration,
        repeat: Option<Duration>,
    },
    Cancel {
        id: u64,
    },
}
#[derive(Default, Debug)]
pub struct Actions {
    pub patches: Vec<LayerPatch>,
    pub timers: Vec<TimerCommand>,
}
/// Cooperative trusted host code, not a sandbox boundary. The future isolated
/// script backend must enforce its own execution, memory and capability limits.
pub trait RuntimeAdapter {
    fn handle(&mut self, snapshot: Snapshot<'_>, event: Event<'_>)
    -> Result<Actions, RuntimeError>;
    /// Final adapter cancellation/authority check before atomic patch publication.
    fn before_commit(&mut self) -> Result<(), RuntimeError> {
        Ok(())
    }
}
#[derive(Clone, Copy, Debug)]
pub struct RuntimeBudget {
    pub properties: usize,
    pub key_bytes: usize,
    pub text_bytes: usize,
    pub host_events: usize,
    pub audio_bands: usize,
    pub timers: usize,
    pub callbacks_per_frame: usize,
    pub actions_per_frame: usize,
}
#[derive(Debug, PartialEq, Eq)]
pub enum RuntimeError {
    Closed,
    Budget,
    InvalidProperty,
    InvalidInput,
    InvalidTimer,
    TimeRegression,
    TimeOverflow,
    Adapter,
    AdapterPanicked,
    Scene(SceneError),
}
impl From<SceneError> for RuntimeError {
    fn from(v: SceneError) -> Self {
        Self::Scene(v)
    }
}
impl std::fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for RuntimeError {}

#[derive(Clone, Copy)]
struct Timer {
    serial: u64,
    due: Duration,
    repeat: Option<Duration>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DispatchReport {
    pub paused: bool,
    pub callbacks: usize,
    pub timer_callbacks: usize,
    pub skipped_intervals: u128,
    pub actions: usize,
    pub committed_patches: usize,
    pub active_timers: usize,
}
pub struct RuntimeSession {
    grant: PatchGrant,
    budget: RuntimeBudget,
    properties: BTreeMap<String, UserValue>,
    timers: BTreeMap<u64, Timer>,
    timer_serial: u64,
    initialized: bool,
    last_running: Option<Duration>,
    closed: bool,
}
impl RuntimeSession {
    pub fn new(
        grant: PatchGrant,
        budget: RuntimeBudget,
        properties: BTreeMap<String, UserValue>,
    ) -> Result<Self, RuntimeError> {
        if !grant.is_active() {
            return Err(RuntimeError::Closed);
        }
        if properties.len() > budget.properties {
            return Err(RuntimeError::Budget);
        }
        for (key, value) in &properties {
            validate_property(key, value, budget)?;
        }
        grant.claim_runtime()?;
        Ok(Self {
            grant,
            budget,
            properties,
            timers: BTreeMap::new(),
            timer_serial: 0,
            initialized: false,
            last_running: None,
            closed: false,
        })
    }
    /// Synchronously dispatch one admitted visible frame. Initial events are
    /// Init then InitialProperties. Host events, previously-due timers, then
    /// Update follow. Timer commands created now cannot run in this same call.
    /// Paused inputs are not consumed; caller may retain/coalesce them.
    /// Any failed adapter/validation revokes the session: unknown adapter state
    /// is never silently resumed and no partial scene patch batch is applied.
    pub fn advance(
        &mut self,
        scene: &mut Scene,
        timing: Timing,
        inputs: &[HostEvent],
        adapter: &mut impl RuntimeAdapter,
    ) -> Result<DispatchReport, RuntimeError> {
        if self.closed || !self.grant.is_active() {
            self.close();
            return Err(RuntimeError::Closed);
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.advance_inner(scene, timing, inputs, adapter)
        }))
        .unwrap_or(Err(RuntimeError::AdapterPanicked));
        if result.is_err() {
            self.close();
        }
        result
    }
    fn advance_inner(
        &mut self,
        scene: &mut Scene,
        timing: Timing,
        inputs: &[HostEvent],
        adapter: &mut impl RuntimeAdapter,
    ) -> Result<DispatchReport, RuntimeError> {
        scene.validate_patches(&self.grant, &[])?;
        if self.last_running.is_some_and(|last| timing.running < last) {
            return Err(RuntimeError::TimeRegression);
        }
        if timing.paused {
            return Ok(DispatchReport {
                paused: true,
                active_timers: self.timers.len(),
                ..DispatchReport::default()
            });
        }
        if inputs.len() > self.budget.host_events {
            return Err(RuntimeError::Budget);
        }
        for event in inputs {
            self.validate_input(event)?;
        }
        let now = timing.running;
        let mut due: Vec<_> = self
            .timers
            .iter()
            .filter(|(_, t)| t.due <= now)
            .map(|(&id, t)| (t.due, id, t.serial))
            .collect();
        due.sort_unstable();
        let mut report = DispatchReport::default();
        let mut output = BTreeMap::new();
        if !self.initialized {
            self.dispatch(
                scene,
                timing,
                Event::Init,
                adapter,
                &mut report,
                &mut output,
            )?;
            self.dispatch(
                scene,
                timing,
                Event::InitialProperties,
                adapter,
                &mut report,
                &mut output,
            )?;
        }
        for event in inputs {
            if let HostEvent::Properties(delta) = event {
                // Update only declared keys and preserve fixed value types.
                for (key, value) in delta {
                    self.properties
                        .get_mut(key)
                        .expect("prevalidated key")
                        .clone_from(value);
                }
            }
            self.dispatch(
                scene,
                timing,
                Event::Input(event),
                adapter,
                &mut report,
                &mut output,
            )?;
        }
        for (_, id, serial) in due {
            let Some(timer) = self.timers.get(&id).copied() else {
                continue;
            };
            if timer.serial != serial {
                continue;
            }
            let mut skipped = 0;
            if let Some(period) = timer.repeat {
                let overdue = now - timer.due;
                skipped = overdue.as_nanos() / period.as_nanos();
                let steps = skipped.checked_add(1).ok_or(RuntimeError::TimeOverflow)?;
                let increment = period
                    .as_nanos()
                    .checked_mul(steps)
                    .ok_or(RuntimeError::TimeOverflow)?;
                let next = timer
                    .due
                    .as_nanos()
                    .checked_add(increment)
                    .ok_or(RuntimeError::TimeOverflow)?;
                let next = Duration::new(
                    u64::try_from(next / 1_000_000_000).map_err(|_| RuntimeError::TimeOverflow)?,
                    (next % 1_000_000_000) as u32,
                );
                self.timers.insert(id, Timer { due: next, ..timer });
            } else {
                self.timers.remove(&id);
            }
            report.timer_callbacks += 1;
            report.skipped_intervals = report
                .skipped_intervals
                .checked_add(skipped)
                .ok_or(RuntimeError::TimeOverflow)?;
            self.dispatch(
                scene,
                timing,
                Event::Timer { id, skipped },
                adapter,
                &mut report,
                &mut output,
            )?;
        }
        self.dispatch(
            scene,
            timing,
            Event::Update,
            adapter,
            &mut report,
            &mut output,
        )?;
        let patches: Vec<_> = output.into_values().collect();
        // Last value per target wins within this ordered frame. The scene
        // validates the final scoped batch again before applying anything.
        adapter.before_commit()?;
        scene.apply_patches(&self.grant, &patches)?;
        self.initialized = true;
        self.last_running = Some(now);
        report.committed_patches = patches.len();
        report.active_timers = self.timers.len();
        Ok(report)
    }
    fn validate_input(&self, event: &HostEvent) -> Result<(), RuntimeError> {
        match event {
            HostEvent::Properties(delta) => {
                if delta.len() > self.budget.properties {
                    return Err(RuntimeError::Budget);
                }
                let mut keys = BTreeSet::new();
                for (key, value) in delta {
                    validate_property(key, value, self.budget)?;
                    let old = self
                        .properties
                        .get(key)
                        .ok_or(RuntimeError::InvalidProperty)?;
                    if !keys.insert(key)
                        || std::mem::discriminant(old) != std::mem::discriminant(value)
                    {
                        return Err(RuntimeError::InvalidProperty);
                    }
                }
            }
            HostEvent::Resize { width, height } => {
                if *width == 0 || *height == 0 {
                    return Err(RuntimeError::InvalidInput);
                }
            }
            HostEvent::Pointer { u, v, .. } => {
                if !u.is_finite()
                    || !v.is_finite()
                    || !(0.0..=1.0).contains(u)
                    || !(0.0..=1.0).contains(v)
                {
                    return Err(RuntimeError::InvalidInput);
                }
            }
            HostEvent::Audio { left, right } => {
                if left.len() > self.budget.audio_bands || right.len() > self.budget.audio_bands {
                    return Err(RuntimeError::Budget);
                }
                if left.len() != right.len()
                    || ![16, 32, 64].contains(&left.len())
                    || left
                        .iter()
                        .chain(right)
                        .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
                {
                    return Err(RuntimeError::InvalidInput);
                }
            }
            HostEvent::Media { title, .. } => {
                if title.len() > self.budget.text_bytes {
                    return Err(RuntimeError::Budget);
                }
            }
        }
        Ok(())
    }
    fn dispatch(
        &mut self,
        scene: &Scene,
        timing: Timing,
        event: Event<'_>,
        adapter: &mut impl RuntimeAdapter,
        report: &mut DispatchReport,
        output: &mut BTreeMap<PatchTarget, LayerPatch>,
    ) -> Result<(), RuntimeError> {
        if report.callbacks >= self.budget.callbacks_per_frame {
            return Err(RuntimeError::Budget);
        }
        report.callbacks += 1;
        let actions = adapter.handle(
            Snapshot {
                timing,
                properties: &self.properties,
            },
            event,
        )?;
        let count = actions
            .patches
            .len()
            .checked_add(actions.timers.len())
            .ok_or(RuntimeError::Budget)?;
        report.actions = report
            .actions
            .checked_add(count)
            .ok_or(RuntimeError::Budget)?;
        if report.actions > self.budget.actions_per_frame {
            return Err(RuntimeError::Budget);
        }
        if actions
            .patches
            .iter()
            .any(|p| matches!(p,LayerPatch::Text{value,..} if value.len()>self.budget.text_bytes))
        {
            return Err(RuntimeError::Budget);
        }
        scene.validate_patches(&self.grant, &actions.patches)?;
        for p in actions.patches {
            let target = match &p {
                LayerPatch::Text { layer, .. } => PatchTarget {
                    layer: *layer,
                    property: PatchProperty::Text,
                },
                LayerPatch::Numeric {
                    layer,
                    field: NumericField::Opacity,
                    ..
                } => PatchTarget {
                    layer: *layer,
                    property: PatchProperty::Opacity,
                },
                _ => unreachable!("scene validated target"),
            };
            output.insert(target, p);
        }
        for command in actions.timers {
            match command {
                TimerCommand::Schedule { id, delay, repeat } => {
                    if repeat.is_some_and(|p| p.is_zero()) || self.timers.contains_key(&id) {
                        return Err(RuntimeError::InvalidTimer);
                    }
                    if self.timers.len() >= self.budget.timers {
                        return Err(RuntimeError::Budget);
                    }
                    self.timer_serial = self
                        .timer_serial
                        .checked_add(1)
                        .ok_or(RuntimeError::TimeOverflow)?;
                    let due = timing
                        .running
                        .checked_add(delay)
                        .ok_or(RuntimeError::TimeOverflow)?;
                    self.timers.insert(
                        id,
                        Timer {
                            serial: self.timer_serial,
                            due,
                            repeat,
                        },
                    );
                }
                TimerCommand::Cancel { id } => {
                    self.timers.remove(&id);
                }
            }
        }
        Ok(())
    }
    pub fn close(&mut self) {
        self.grant.revoke();
        self.timers.clear();
        self.closed = true;
    }
}
impl Drop for RuntimeSession {
    fn drop(&mut self) {
        self.close();
    }
}
fn validate_property(
    key: &str,
    value: &UserValue,
    budget: RuntimeBudget,
) -> Result<(), RuntimeError> {
    if key.len() > budget.key_bytes {
        return Err(RuntimeError::Budget);
    }
    if key.is_empty() || key.chars().any(char::is_control) {
        return Err(RuntimeError::InvalidProperty);
    }
    match value {
        UserValue::Bool(_) => {}
        UserValue::Number(n) => {
            if !n.is_finite() {
                return Err(RuntimeError::InvalidProperty);
            }
        }
        UserValue::Text(s) => {
            if s.len() > budget.text_bytes {
                return Err(RuntimeError::Budget);
            }
        }
        UserValue::Vec3(v) => {
            if !v.iter().all(|n| n.is_finite()) {
                return Err(RuntimeError::InvalidProperty);
            }
        }
    }
    Ok(())
}
