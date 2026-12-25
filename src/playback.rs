//! Pure time policy. The platform owns clocks, frame readiness and device scheduling.
use std::{num::NonZeroU32, time::Duration};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresentationRate {
    #[default]
    Source,
    AtMost(NonZeroU32),
    Paused,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct FramePacer {
    rate: PresentationRate,
    last: Option<Duration>,
}
impl FramePacer {
    pub fn new(rate: PresentationRate) -> Self {
        Self { rate, last: None }
    }
    pub fn set_rate(&mut self, rate: PresentationRate) {
        if rate != self.rate {
            self.rate = rate;
        }
    }
    /// Offer only NEW frames. Never synthesizes frames. Dropped offers do not move the clock.
    /// Input is monotonic time since a host epoch; clock regression is ignored.
    pub fn admit(&mut self, now: Duration) -> bool {
        if self.rate == PresentationRate::Paused {
            return false;
        }
        if let Some(last) = self.last {
            let Some(dt) = now.checked_sub(last) else {
                return false;
            };
            if let PresentationRate::AtMost(hz) = self.rate
                && dt.as_nanos() * u128::from(hz.get()) < 1_000_000_000
            {
                return false;
            }
        }
        self.last = Some(now);
        true
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Easing {
    #[default]
    Linear,
    SmoothStep,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransitionState {
    Waiting,
    Mixing { incoming_permille: u16 },
    Complete,
}
/// The caller retains the old source until Complete. A failed candidate is discarded by
/// dropping this transition; the old source remains valid. No timer starts before readiness.
#[derive(Clone, Copy, Debug)]
pub struct Crossfade {
    duration: Duration,
    easing: Easing,
    start: Option<Duration>,
}
impl Crossfade {
    pub fn new(duration: Duration, easing: Easing) -> Self {
        Self {
            duration,
            easing,
            start: None,
        }
    }
    pub fn ready(&mut self, now: Duration) {
        self.start.get_or_insert(now);
    }
    pub fn at(&self, now: Duration) -> TransitionState {
        let Some(start) = self.start else {
            return TransitionState::Waiting;
        };
        let Some(dt) = now.checked_sub(start) else {
            return TransitionState::Waiting;
        };
        if dt >= self.duration {
            return TransitionState::Complete;
        }
        let q = (dt.as_nanos() * 1_000_000 / self.duration.as_nanos()) as u64;
        let p = match self.easing {
            Easing::Linear => (q + 500) / 1000,
            Easing::SmoothStep => {
                (q * q * (3_000_000 - 2 * q) + 500_000_000_000_000) / 1_000_000_000_000_000
            }
        };
        TransitionState::Mixing {
            incoming_permille: p.min(1000) as u16,
        }
    }
}
/// Reference crossfade of straight-alpha sRGB RGBA8 pixels in display-encoded space.
/// Endpoints preserve all source bytes (even transparent RGB).
pub fn mix_rgba(
    from: &[u8],
    to: &[u8],
    out: &mut [u8],
    incoming_permille: u16,
) -> Result<(), MixError> {
    if incoming_permille > 1000 {
        return Err(MixError::Weight);
    }
    if !from.len().is_multiple_of(4) || from.len() != to.len() || from.len() != out.len() {
        return Err(MixError::Length);
    }
    match incoming_permille {
        0 => {
            out.copy_from_slice(from);
            return Ok(());
        }
        1000 => {
            out.copy_from_slice(to);
            return Ok(());
        }
        _ => {}
    }
    let t = u32::from(incoming_permille);
    for ((a, b), c) in from
        .as_chunks::<4>()
        .0
        .iter()
        .zip(to.as_chunks::<4>().0.iter())
        .zip(out.as_chunks_mut::<4>().0.iter_mut())
    {
        let wa = (1000 - t) * u32::from(a[3]);
        let wb = t * u32::from(b[3]);
        let w = wa + wb;
        for i in 0..3 {
            c[i] = (wa * u32::from(a[i]) + wb * u32::from(b[i]) + w / 2)
                .checked_div(w)
                .unwrap_or(0) as u8;
        }
        c[3] = ((w + 500) / 1000) as u8;
    }
    Ok(())
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MixError {
    Length,
    Weight,
}
