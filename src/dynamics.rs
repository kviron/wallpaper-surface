//! Data-only scene property bindings. No parser, author code execution, OS clock or I/O.
use std::{collections::HashSet, sync::Arc, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DynamicError {
    InvalidClock,
    InvalidBinding,
    RevokedSource,
    RegressedMonotonicTime,
    ElapsedOverflow,
}

/// A host-sampled UTC instant and the actual local UTC offset at that instant.
/// The host owns the timezone database and must resample the offset after DST changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CivilTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub millisecond: u16,
}
impl CivilTime {
    pub fn from_utc_millis(utc: i64, offset_minutes: i16) -> Result<Self, DynamicError> {
        if !(-1439..=1439).contains(&offset_minutes) {
            return Err(DynamicError::InvalidClock);
        }
        const DAY: i64 = 86_400_000;
        let local = utc
            .checked_add(i64::from(offset_minutes) * 60_000)
            .ok_or(DynamicError::InvalidClock)?;
        let days = local.div_euclid(DAY);
        // 0001-01-01 is 719162 days before 1970-01-01; bound to four-digit years.
        let absolute = days
            .checked_add(719_162)
            .ok_or(DynamicError::InvalidClock)?;
        if !(0..3_652_059).contains(&absolute) {
            return Err(DynamicError::InvalidClock);
        }
        let mut year = (absolute / 146_097) * 400 + 1;
        let mut remain = absolute % 146_097;
        loop {
            let count = if leap(year) { 366 } else { 365 };
            if remain < count {
                break;
            }
            remain -= count;
            year += 1;
        }
        let month_lengths = [
            31,
            if leap(year) { 29 } else { 28 },
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ];
        let mut month = 1;
        for count in month_lengths {
            if remain < count {
                break;
            }
            remain -= count;
            month += 1;
        }
        let ms = local.rem_euclid(DAY);
        Ok(Self {
            year: year as u16,
            month,
            day: (remain + 1) as u8,
            hour: (ms / 3_600_000) as u8,
            minute: (ms / 60_000 % 60) as u8,
            second: (ms / 1000 % 60) as u8,
            millisecond: (ms % 1000) as u16,
        })
    }
    pub fn day_fraction(self) -> f64 {
        (f64::from(self.hour) * 3600.0
            + f64::from(self.minute) * 60.0
            + f64::from(self.second)
            + f64::from(self.millisecond) / 1000.0)
            / 86400.0
    }
}
fn leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

#[derive(Clone, Copy, Debug)]
pub struct ClockInput {
    pub utc_millis: i64,
    pub offset_minutes: i16,
    /// Monotonic duration from a host-owned epoch (NOT wall time).
    pub monotonic: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFormat {
    Clock24 { seconds: bool },
    Clock12 { seconds: bool },
    IsoDate,
    DayMonthYear,
}
impl TextFormat {
    fn render(self, t: CivilTime) -> String {
        let clock = |h: u8, seconds: bool| {
            if seconds {
                format!("{h:02}:{:02}:{:02}", t.minute, t.second)
            } else {
                format!("{h:02}:{:02}", t.minute)
            }
        };
        match self {
            Self::Clock24 { seconds } => clock(t.hour, seconds),
            Self::Clock12 { seconds } => {
                let h = match t.hour % 12 {
                    0 => 12,
                    h => h,
                };
                let suffix = if t.hour < 12 { "AM" } else { "PM" };
                format!("{} {suffix}", clock(h, seconds))
            }
            Self::IsoDate => format!("{:04}-{:02}-{:02}", t.year, t.month, t.day),
            Self::DayMonthYear => format!("{:02}.{:02}.{:04}", t.day, t.month, t.year),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumericField {
    Opacity,
    RotationDegrees,
    Brightness,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimelineDomain {
    /// Key positions are fractions in [0,1) of the civil day.
    LocalDay { wrap: bool },
    /// Key positions are nonnegative seconds on the independent animation playhead.
    Playhead,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolation {
    Step,
    Linear,
}
#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub position: f64,
    pub value: f64,
}
#[derive(Clone, Debug)]
pub enum Binding {
    Text {
        layer: u64,
        format: TextFormat,
    },
    Numeric {
        layer: u64,
        field: NumericField,
        domain: TimelineDomain,
        interpolation: Interpolation,
        keys: Vec<Key>,
    },
}
#[derive(Clone, Debug, PartialEq)]
pub enum LayerPatch {
    Text {
        layer: u64,
        value: String,
    },
    Numeric {
        layer: u64,
        field: NumericField,
        value: f64,
    },
}

/// Opaque source identity. Cloning a token does not keep a revoked source active.
#[derive(Clone, Debug)]
pub struct DynamicSource(Arc<()>);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Frame,
    Pause,
    Resume,
    /// Explicit preview seek; real civil time is never sought. Valid even when paused.
    Seek(Duration),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    pub civil: CivilTime,
    pub running: Duration,
    pub playhead: Duration,
    pub frame_delta: Duration,
    pub paused: bool,
}

#[derive(Default)]
pub struct SceneDynamics {
    current: Option<Active>,
}
struct Active {
    source: DynamicSource,
    bindings: Vec<Binding>,
    previous: Vec<Option<LayerPatch>>,
    last: Option<Duration>,
    running: Duration,
    playhead: Duration,
    paused: bool,
}
impl SceneDynamics {
    /// Validate every binding before replacing a source. Failed replacement keeps the old source.
    pub fn replace(&mut self, bindings: Vec<Binding>) -> Result<DynamicSource, DynamicError> {
        let mut seen = HashSet::new();
        for b in &bindings {
            let target = match b {
                Binding::Text { layer, .. } => (*layer, None),
                Binding::Numeric {
                    layer,
                    field,
                    domain,
                    keys,
                    ..
                } => {
                    if keys.is_empty()
                        || keys.iter().any(|k| {
                            !k.position.is_finite()
                                || k.position < 0.0
                                || (matches!(domain, TimelineDomain::LocalDay { .. })
                                    && k.position >= 1.0)
                                || !k.value.is_finite()
                                || (*field == NumericField::Opacity
                                    && !(0.0..=1.0).contains(&k.value))
                        })
                        || keys.windows(2).any(|p| p[0].position >= p[1].position)
                    {
                        return Err(DynamicError::InvalidBinding);
                    }
                    (*layer, Some(*field))
                }
            };
            if !seen.insert(target) {
                return Err(DynamicError::InvalidBinding);
            }
        }
        let source = DynamicSource(Arc::new(()));
        let previous = vec![None; bindings.len()];
        self.current = Some(Active {
            source: source.clone(),
            bindings,
            previous,
            last: None,
            running: Duration::ZERO,
            playhead: Duration::ZERO,
            paused: false,
        });
        Ok(source)
    }
    pub fn revoke(&mut self, source: &DynamicSource) -> Result<(), DynamicError> {
        self.active(source)?;
        self.current = None;
        Ok(())
    }
    fn active(&mut self, source: &DynamicSource) -> Result<&mut Active, DynamicError> {
        self.current
            .as_mut()
            .filter(|a| Arc::ptr_eq(&a.source.0, &source.0))
            .ok_or(DynamicError::RevokedSource)
    }
    /// Host applies the scoped patches synchronously, never queues them across source changes.
    /// The first presentation and changed values are emitted; a paused frame emits nothing.
    /// If the sink unwinds, no SDK timing or previous-value state is committed. The host
    /// must retry the same input idempotently before advancing or replace a partially
    /// updated renderer.
    /// To initialize a renderer that lost its prior state, replace the source with a new token.
    pub fn tick(
        &mut self,
        source: &DynamicSource,
        input: ClockInput,
        action: Tick,
        mut apply: impl FnMut(&[LayerPatch]),
    ) -> Result<Timing, DynamicError> {
        let a = self.active(source)?;
        let civil = CivilTime::from_utc_millis(input.utc_millis, input.offset_minutes)?;
        let since = match a.last {
            Some(last) => input
                .monotonic
                .checked_sub(last)
                .ok_or(DynamicError::RegressedMonotonicTime)?,
            None => Duration::ZERO,
        };
        let active_delta = if a.paused { Duration::ZERO } else { since };
        let running = a
            .running
            .checked_add(active_delta)
            .ok_or(DynamicError::ElapsedOverflow)?;
        let playhead = match action {
            Tick::Seek(t) => t,
            _ => a
                .playhead
                .checked_add(active_delta)
                .ok_or(DynamicError::ElapsedOverflow)?,
        };
        let paused = match action {
            Tick::Pause => true,
            Tick::Resume => false,
            _ => a.paused,
        };
        let frame_delta = if action == Tick::Frame && !paused {
            active_delta
        } else {
            Duration::ZERO
        };
        let timing = Timing {
            civil,
            running,
            playhead,
            frame_delta,
            paused,
        };
        if !paused || matches!(action, Tick::Seek(_)) {
            let mut changes = Vec::new();
            let mut changed_indices = Vec::new();
            for (index, b) in a.bindings.iter().enumerate() {
                let patch = match b {
                    Binding::Text { layer, format } => LayerPatch::Text {
                        layer: *layer,
                        value: format.render(civil),
                    },
                    Binding::Numeric {
                        layer,
                        field,
                        domain,
                        interpolation,
                        keys,
                    } => {
                        let p = match domain {
                            TimelineDomain::LocalDay { .. } => civil.day_fraction(),
                            TimelineDomain::Playhead => playhead.as_secs_f64(),
                        };
                        let value = evaluate(keys, p, *domain, *interpolation);
                        LayerPatch::Numeric {
                            layer: *layer,
                            field: *field,
                            value,
                        }
                    }
                };
                if a.previous[index].as_ref() != Some(&patch) {
                    changed_indices.push(index);
                    changes.push(patch);
                }
            }
            if !changes.is_empty() {
                apply(&changes);
                for (index, patch) in changed_indices.into_iter().zip(changes) {
                    a.previous[index] = Some(patch);
                }
            }
        }
        a.last = Some(input.monotonic);
        a.running = running;
        a.playhead = playhead;
        a.paused = paused;
        Ok(timing)
    }
}
fn evaluate(keys: &[Key], p: f64, domain: TimelineDomain, interpolation: Interpolation) -> f64 {
    if keys.len() == 1 {
        return keys[0].value;
    }
    let first = keys[0];
    let last = keys[keys.len() - 1];
    let cyclic = matches!(domain, TimelineDomain::LocalDay { wrap: true });
    let (left, right, position) = if p < first.position {
        if !cyclic {
            return first.value;
        }
        (
            last,
            Key {
                position: first.position + 1.0,
                value: first.value,
            },
            p + 1.0,
        )
    } else if p >= last.position {
        if !cyclic || p == last.position {
            return last.value;
        }
        (
            last,
            Key {
                position: first.position + 1.0,
                value: first.value,
            },
            p,
        )
    } else {
        let i = keys.partition_point(|k| k.position <= p);
        (keys[i - 1], keys[i], p)
    };
    if interpolation == Interpolation::Step || position == left.position {
        return left.value;
    }
    let ratio = ((position - left.position) / (right.position - left.position)).clamp(0.0, 1.0);
    (left.value * (1.0 - ratio) + right.value * ratio)
        .clamp(left.value.min(right.value), left.value.max(right.value))
}
