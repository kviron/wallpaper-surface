//! Original deterministic CPU reference subset: fixed-rate box emitter,
//! fixed lifetime, bounded admissions, analytic constant velocity/gravity,
//! seeded spawn attributes and solid/textured square sprites. No authored script.
use crate::{
    Extent,
    scene::{
        ImageResource, ImageSampling, SceneIdentity, SceneRenderPlan, blend, sample_image,
        scaled_alpha,
    },
    texture::SpriteRect,
};
use std::time::Duration;
const NS: u128 = 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleError {
    InvalidConfig,
    ElapsedOverflow,
    NonFiniteMotion,
    Budget,
    AllocationFailed,
    InvalidParticle,
    FrameLength,
}
impl std::fmt::Display for ParticleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ParticleError {}

#[derive(Clone, Copy, Debug)]
pub struct Emitter {
    pub seed: u64,
    pub rate_per_second: u32,
    pub max_count: u32,
    pub lifetime: Duration,
    pub prewarm: Duration,
    /// Top-left pixel coordinates. Spawn offsets are uniform in +/-half_extent.
    pub origin: [f64; 2],
    pub half_extent: [f64; 2],
    pub velocity_min: [f64; 2],
    pub velocity_max: [f64; 2],
    pub gravity: [f64; 2],
    pub size_px: u32,
    pub color: [u8; 4],
    pub fade_in_permille: u16,
    pub fade_out_start_permille: u16,
}
/// A normalized lifetime curve, constant outside the transition interval.
/// Equal endpoints in time mean an explicit step at that instant.
#[derive(Clone, Copy, Debug)]
pub struct LifetimeCurve<T> {
    pub start_permille: u16,
    pub end_permille: u16,
    pub before: T,
    pub after: T,
}
impl<T> LifetimeCurve<T> {
    fn valid(&self) -> bool {
        self.start_permille <= self.end_permille && self.end_permille <= 1000
    }
    fn weight(&self, fraction: f64) -> f64 {
        let start = f64::from(self.start_permille) / 1000.;
        let end = f64::from(self.end_permille) / 1000.;
        if fraction < start {
            0.
        } else if fraction >= end {
            1.
        } else {
            (fraction - start) / (end - start)
        }
    }
}
/// Optional analytic randomized initial attributes. Emitter lifetime/size are
/// the maximums; color is the first RGBA endpoint. RGB uses one interpolation
/// lane (primary to secondary, either order), alpha a separate lane.
/// Variable lifetime is admitted only if capacity provably never binds.
#[derive(Clone, Copy, Debug)]
pub struct ParticleVariation {
    pub lifetime_min: Duration,
    pub size_min: u32,
    pub color_end: [u8; 4],
    pub size_curve: Option<LifetimeCurve<f64>>,
    pub color_curve: Option<LifetimeCurve<[f64; 3]>>,
}
#[derive(Clone, Copy, Debug)]
pub struct ParticleProgram {
    emitter: Emitter,
    gap: u128,
    life_scaled: u128,
    disk: Option<[f64; 2]>,
    variation: Option<ParticleVariation>,
}
impl ParticleProgram {
    pub fn new(emitter: Emitter) -> Result<Self, ParticleError> {
        if emitter.lifetime.is_zero()
            || emitter.size_px == 0
            || emitter.fade_out_start_permille > 1000
            || emitter.fade_in_permille > emitter.fade_out_start_permille
        {
            return Err(ParticleError::InvalidConfig);
        }
        for axis in 0..2 {
            if ![
                emitter.origin[axis],
                emitter.half_extent[axis],
                emitter.velocity_min[axis],
                emitter.velocity_max[axis],
                emitter.gravity[axis],
            ]
            .iter()
            .all(|v| v.is_finite())
                || emitter.half_extent[axis] < 0.0
                || emitter.velocity_min[axis] > emitter.velocity_max[axis]
            {
                return Err(ParticleError::InvalidConfig);
            }
        }
        let life_scaled = emitter
            .lifetime
            .as_nanos()
            .checked_mul(u128::from(emitter.rate_per_second))
            .ok_or(ParticleError::ElapsedOverflow)?;
        Ok(Self {
            emitter,
            gap: life_scaled.div_ceil(NS),
            life_scaled,
            disk: None,
            variation: None,
        })
    }
    /// Original uniform-area XY annulus, independent of author RNG and
    /// frame cadence. Box half_extent must be zero; no radial motion inferred.
    pub fn new_disk(
        emitter: Emitter,
        min_radius: f64,
        max_radius: f64,
    ) -> Result<Self, ParticleError> {
        if emitter.half_extent != [0.; 2]
            || !min_radius.is_finite()
            || !max_radius.is_finite()
            || min_radius < 0.
            || max_radius < min_radius
        {
            return Err(ParticleError::InvalidConfig);
        }
        let mut p = Self::new(emitter)?;
        p.disk = Some([min_radius, max_radius]);
        Ok(p)
    }
    pub fn with_variation(mut self, v: ParticleVariation) -> Result<Self, ParticleError> {
        let e = self.emitter;
        if v.lifetime_min.is_zero()
            || v.lifetime_min > e.lifetime
            || v.size_min == 0
            || v.size_min > e.size_px
        {
            return Err(ParticleError::InvalidConfig);
        }
        // Every possible live event is within the maximum-lifetime window.
        // For random lifetime, no historical rejection may occur within that
        // bound, otherwise evaluating current survivors alone would be wrong.
        if v.lifetime_min != e.lifetime && self.gap > u128::from(e.max_count) {
            return Err(ParticleError::InvalidConfig);
        }
        if let Some(c) = v.size_curve
            && (!c.valid()
                || [c.before, c.after].into_iter().any(|factor| {
                    !factor.is_finite()
                        || factor < 0.
                        || factor * f64::from(e.size_px) > f64::from(u32::MAX)
                }))
        {
            return Err(ParticleError::InvalidConfig);
        }
        if let Some(c) = v.color_curve
            && (!c.valid()
                || c.before
                    .into_iter()
                    .chain(c.after)
                    .any(|x| !(0.0..=1.0).contains(&x)))
        {
            return Err(ParticleError::InvalidConfig);
        }
        self.variation = Some(v);
        Ok(self)
    }
    fn actual_life_scaled(&self, id: u128) -> u128 {
        let Some(v) = self.variation else {
            return self.life_scaled;
        };
        if v.lifetime_min == self.emitter.lifetime {
            return self.life_scaled;
        }
        // Exact 53-bit fractional interpolation in integer nanoseconds.
        // Split quotient/remainder to avoid multiplying an unbounded
        // Duration::MAX-sized u128 by a 53-bit number.
        let min = v.lifetime_min.as_nanos();
        let span = self.emitter.lifetime.as_nanos() - min;
        const DEN: u128 = 1 << 53;
        let u = u128::from(random_bits(self.emitter.seed, id, 4));
        let life = min + (span / DEN) * u + ((span % DEN) * u) / DEN;
        life * u128::from(self.emitter.rate_per_second)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    /// Exact sequence number of the admitted emission event; stable on seek.
    pub id: u128,
    pub center: [f64; 2],
    pub age_seconds: f64,
    pub size_px: u32,
    pub color: [u8; 4],
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SampleStats {
    pub complete_samples: u64,
    pub capacity_growths: u64,
    pub unchanged_playhead_hits: u64,
    pub generated_particles: u128,
    pub retained_capacity: usize,
}
#[derive(Debug)]
pub struct ParticleFrame<'a> {
    pub playhead: Duration,
    pub particles: &'a [Particle],
}
/// Immutable host-reviewed sprite material resource attached to an emitter.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SpriteBinding {
    pub id: u64,
    pub sampling: ImageSampling,
}
#[derive(Clone, Copy, Debug)]
pub struct ParticleSprite<'a> {
    pub image: &'a ImageResource,
    pub sampling: ImageSampling,
}
/// Opaque borrowed particle sample with exact same-scene resource provenance.
/// Only the authored scene adapter can construct this; no caller-provided
/// numeric IDs or mutable textures are trusted by the GPU cache.
pub struct ParticleSpriteFrame<'a> {
    base: SceneRenderPlan<'a>,
    sample: ParticleFrame<'a>,
    bindings: &'a [Option<SpriteBinding>],
}
impl<'a> ParticleSpriteFrame<'a> {
    #[cfg(feature = "scene-json")]
    pub(crate) fn new(
        base: SceneRenderPlan<'a>,
        sample: ParticleFrame<'a>,
        bindings: &'a [Option<SpriteBinding>],
    ) -> Self {
        Self {
            base,
            sample,
            bindings,
        }
    }
    pub fn identity(&self) -> SceneIdentity {
        self.base.identity()
    }
    pub fn extent(&self) -> Extent {
        self.base.extent()
    }
    pub fn playhead(&self) -> Duration {
        self.sample.playhead
    }
    pub fn len(&self) -> usize {
        self.sample.particles.len()
    }
    pub fn is_empty(&self) -> bool {
        self.sample.particles.is_empty()
    }
    pub fn items(
        &self,
    ) -> impl Iterator<Item = (&'a Particle, Option<ParticleSprite<'a>>)> + '_ + Clone {
        (0..self.len()).map(|i| self.item(i))
    }
    pub(crate) fn item(&self, i: usize) -> (&'a Particle, Option<ParticleSprite<'a>>) {
        let particle = &self.sample.particles[i];
        let ordinal = (particle.id % self.bindings.len() as u128) as usize;
        (
            particle,
            self.bindings[ordinal].map(|b| ParticleSprite {
                image: self
                    .base
                    .resource(b.id)
                    .expect("validated immutable sprite resource"),
                sampling: b.sampling,
            }),
        )
    }
}
/// Independent ordered emitters share exactly one retained live-state buffer.
/// The configured bound charges the maximum possible *admitted* particles,
/// not just the count at the first sampled instant.
#[derive(Clone, Copy, Debug)]
pub struct ParticleGroupBudget {
    pub emitters: usize,
    pub configured_live_particles: usize,
}
// Keep the legacy single-emitter constructor allocation-free; the group
// metadata is separately bounded and the inline profile is only 320 bytes.
#[allow(clippy::large_enum_variant)]
enum Programs {
    Single(ParticleProgram),
    Group(Box<[ParticleProgram]>),
}
impl Programs {
    fn as_slice(&self) -> &[ParticleProgram] {
        match self {
            Self::Single(p) => std::slice::from_ref(p),
            Self::Group(p) => p,
        }
    }
}
type EmissionWindow = (u128, [Option<(u128, u128)>; 2], usize);
impl ParticleProgram {
    pub(crate) fn max_live(&self) -> Result<usize, ParticleError> {
        usize::try_from(u128::from(self.emitter.max_count).min(self.gap))
            .map_err(|_| ParticleError::Budget)
    }
    fn window(&self, playhead: Duration) -> Result<EmissionWindow, ParticleError> {
        let p = self;
        let e = p.emitter;
        let t = playhead
            .checked_add(e.prewarm)
            .ok_or(ParticleError::ElapsedOverflow)?;
        let scaled = t
            .as_nanos()
            .checked_mul(u128::from(e.rate_per_second))
            .ok_or(ParticleError::ElapsedOverflow)?;
        let last = scaled / NS;
        let first = scaled.saturating_sub(p.life_scaled) / NS + 1;
        let cap = u128::from(e.max_count).min(p.gap);
        // Fixed lifetime/rate: a live admission holds a capacity slot for gap
        // emission intervals. Each cycle admits only its first cap events.
        // Over-cap events are rejected, not turned into early eviction.
        let mut spans = [None; 2];
        if cap > 0 && first <= last {
            let start_cycle = (first - 1) / p.gap;
            let end_cycle = (last - 1) / p.gap;
            // A live window spans at most one full cycle and can cross one boundary.
            debug_assert!(end_cycle - start_cycle <= 1);
            for (i, cycle) in (start_cycle..=end_cycle).enumerate() {
                let start = cycle
                    .checked_mul(p.gap)
                    .and_then(|v| v.checked_add(1))
                    .ok_or(ParticleError::ElapsedOverflow)?;
                let end = start
                    .checked_add(cap - 1)
                    .ok_or(ParticleError::ElapsedOverflow)?;
                let from = first.max(start);
                let to = last.min(end);
                if from <= to {
                    spans[i] = Some((from, to));
                }
            }
        }
        let total = spans
            .into_iter()
            .flatten()
            .map(|(a, b)| b - a + 1)
            .sum::<u128>();
        let total = usize::try_from(total).map_err(|_| ParticleError::Budget)?;
        Ok((scaled, spans, total))
    }
    fn append(
        &self,
        window: EmissionWindow,
        group_size: u128,
        ordinal: u128,
        output: &mut Vec<Particle>,
    ) -> Result<(), ParticleError> {
        let p = self;
        let e = p.emitter;
        let (scaled, spans, _) = window;
        for (from, to) in spans.into_iter().flatten() {
            for id in from..=to {
                let age_scaled = scaled - id * NS;
                let life_scaled = p.actual_life_scaled(id);
                if age_scaled >= life_scaled {
                    continue;
                }
                let seconds = age_scaled as f64 / (f64::from(e.rate_per_second) * 1_000_000_000.0);
                let fraction = age_scaled as f64 / life_scaled as f64;
                let disk_offset = p.disk.map(|[min, max]| {
                    let angle = std::f64::consts::TAU * random(e.seed, id, 0);
                    let ratio = if max == 0. { 0. } else { min / max };
                    let r =
                        max * (ratio * ratio + (1. - ratio * ratio) * random(e.seed, id, 1)).sqrt();
                    [r * angle.cos(), r * angle.sin()]
                });
                let mut center = [0.; 2];
                for (axis, value) in center.iter_mut().enumerate() {
                    let position_noise = disk_offset.map_or_else(
                        || (2.0 * random(e.seed, id, axis as u64) - 1.0) * e.half_extent[axis],
                        |xy| xy[axis],
                    );
                    let u = random(e.seed, id, (axis + 2) as u64);
                    let velocity = (e.velocity_min[axis] * (1.0 - u) + e.velocity_max[axis] * u)
                        .clamp(e.velocity_min[axis], e.velocity_max[axis]);
                    *value = e.origin[axis]
                        + position_noise
                        + velocity * seconds
                        + 0.5 * e.gravity[axis] * seconds * seconds;
                    if !value.is_finite() {
                        return Err(ParticleError::NonFiniteMotion);
                    }
                }
                let fade_in = f64::from(e.fade_in_permille) / 1000.0;
                let fade_out = f64::from(e.fade_out_start_permille) / 1000.0;
                let gain = if fade_in > 0.0 && fraction < fade_in {
                    fraction / fade_in
                } else if fade_out < 1.0 && fraction > fade_out {
                    (1.0 - fraction) / (1.0 - fade_out)
                } else {
                    1.0
                };
                let mut color = e.color;
                let mut size_px = e.size_px;
                if let Some(v) = p.variation {
                    let u = random(e.seed, id, 5);
                    let mut size = f64::from(v.size_min) * (1. - u) + f64::from(e.size_px) * u;
                    if let Some(c) = v.size_curve {
                        let w = c.weight(fraction);
                        size *= c.before * (1. - w) + c.after * w;
                    }
                    let size = size.round();
                    if !size.is_finite() || size < 0. || size > f64::from(u32::MAX) {
                        return Err(ParticleError::NonFiniteMotion);
                    }
                    size_px = (size as u32).max(1);
                    let rgb_weight = random(e.seed, id, 6);
                    let mut tint = [1.; 3];
                    if let Some(c) = v.color_curve {
                        let w = c.weight(fraction);
                        for (i, t) in tint.iter_mut().enumerate() {
                            *t = c.before[i] * (1. - w) + c.after[i] * w;
                        }
                    }
                    for i in 0..3 {
                        color[i] = ((f64::from(e.color[i]) * (1. - rgb_weight)
                            + f64::from(v.color_end[i]) * rgb_weight)
                            * tint[i])
                            .round() as u8;
                    }
                    let alpha_weight = random(e.seed, id, 7);
                    let alpha = f64::from(e.color[3]) * (1. - alpha_weight)
                        + f64::from(v.color_end[3]) * alpha_weight;
                    color[3] = if size == 0. {
                        0
                    } else {
                        (alpha * gain.clamp(0., 1.)).round() as u8
                    };
                } else {
                    color[3] = (f64::from(color[3]) * gain.clamp(0.0, 1.0)).round() as u8;
                }
                output.push(Particle {
                    id: id
                        .checked_mul(group_size)
                        .and_then(|n| n.checked_add(ordinal))
                        .ok_or(ParticleError::ElapsedOverflow)?,
                    center,
                    age_seconds: seconds,
                    size_px,
                    color,
                });
            }
        }
        Ok(())
    }
}
/// Reusable sampler; the grant is the current maximum live output count,
/// not an arbitrary frame-dependent lifetime cap. Random lifetime charges
/// the conservative maximum-life candidate window before any per-event work.
/// No work proportional to elapsed wall time or rejected historical emissions.
pub struct ParticleSampler {
    programs: Programs,
    output: Vec<Particle>,
    last: Option<Duration>,
    counts: SampleStats,
    completed_candidates: u128,
}
impl ParticleSampler {
    pub fn new(program: ParticleProgram) -> Self {
        Self::with_programs(Programs::Single(program))
    }
    pub fn new_group(
        programs: Vec<ParticleProgram>,
        budget: ParticleGroupBudget,
    ) -> Result<Self, ParticleError> {
        if programs.is_empty() || programs.len() > budget.emitters {
            return Err(ParticleError::Budget);
        }
        let mut max_live = 0usize;
        for program in &programs {
            max_live = max_live
                .checked_add(program.max_live()?)
                .ok_or(ParticleError::Budget)?;
            if max_live > budget.configured_live_particles {
                return Err(ParticleError::Budget);
            }
        }
        Ok(Self::with_programs(Programs::Group(
            programs.into_boxed_slice(),
        )))
    }
    fn with_programs(programs: Programs) -> Self {
        Self {
            programs,
            output: Vec::new(),
            last: None,
            counts: SampleStats::default(),
            completed_candidates: 0,
        }
    }
    /// Compute from the supplied animation playhead. Paused/seeked playheads
    /// produce the same state regardless of prior frame cadence. Group output
    /// preserves emitter order; IDs are local event number * group size + ordinal.
    pub fn sample(
        &mut self,
        playhead: Duration,
        live_particle_grant: usize,
    ) -> Result<ParticleFrame<'_>, ParticleError> {
        if self.last == Some(playhead) && self.output.capacity() <= live_particle_grant {
            self.counts.complete_samples = self.counts.complete_samples.saturating_add(1);
            self.counts.unchanged_playhead_hits =
                self.counts.unchanged_playhead_hits.saturating_add(1);
            return Ok(ParticleFrame {
                playhead,
                particles: &self.output,
            });
        }
        self.last = None;
        if self.output.capacity() > live_particle_grant {
            self.output = Vec::new();
        } else {
            self.output.clear();
        }
        let programs = self.programs.as_slice();
        let group_size = programs.len() as u128;
        let mut total = 0usize;
        let mut first_window = None;
        // The entire group is checked before any reserve or per-particle work.
        // Two bounded passes avoid retaining a separate emitter/sample buffer.
        for (ordinal, program) in programs.iter().enumerate() {
            let window = program.window(playhead)?;
            if ordinal == 0 {
                first_window = Some(window);
            }
            let (_, spans, count) = window;
            total = total.checked_add(count).ok_or(ParticleError::Budget)?;
            if total > live_particle_grant {
                return Err(ParticleError::Budget);
            }
            for (_, end) in spans.into_iter().flatten() {
                end.checked_mul(group_size)
                    .and_then(|n| n.checked_add(ordinal as u128))
                    .ok_or(ParticleError::ElapsedOverflow)?;
            }
        }
        if self.output.capacity() < total {
            self.output
                .try_reserve_exact(total)
                .map_err(|_| ParticleError::AllocationFailed)?;
            self.counts.capacity_growths = self.counts.capacity_growths.saturating_add(1);
        }
        if self.output.capacity() > live_particle_grant {
            self.output = Vec::new();
            return Err(ParticleError::Budget);
        }
        for (ordinal, program) in programs.iter().enumerate() {
            let window = if ordinal == 0 {
                Ok(first_window.expect("nonempty program set"))
            } else {
                program.window(playhead)
            };
            let result = window.and_then(|window| {
                program.append(window, group_size, ordinal as u128, &mut self.output)
            });
            if let Err(error) = result {
                self.output.clear();
                return Err(error);
            }
        }
        self.last = Some(playhead);
        self.counts.complete_samples = self.counts.complete_samples.saturating_add(1);
        self.counts.generated_particles = self
            .counts
            .generated_particles
            .saturating_add(self.output.len() as u128);
        self.completed_candidates = self.completed_candidates.saturating_add(total as u128);
        Ok(ParticleFrame {
            playhead,
            particles: &self.output,
        })
    }
    pub fn release(&mut self) {
        self.last = None;
        self.output = Vec::new();
    }
    /// Candidate events evaluated in successful samples, including expired
    /// random-lifetime candidates; cache hits do not add work.
    pub fn completed_candidate_events(&self) -> u128 {
        self.completed_candidates
    }
    pub fn stats(&self) -> SampleStats {
        SampleStats {
            retained_capacity: self.output.capacity(),
            ..self.counts
        }
    }
}
// Original deterministic per-emission integer mixer. Independent streams for
// position/velocity attributes; no runtime entropy, platform clock or mutable RNG.
fn random(seed: u64, id: u128, channel: u64) -> f64 {
    (random_bits(seed, id, channel) as f64) / 9_007_199_254_740_992.0
}
fn random_bits(seed: u64, id: u128, channel: u64) -> u64 {
    let mut x = seed
        ^ (id as u64).rotate_left(17)
        ^ ((id >> 64) as u64).rotate_left(37)
        ^ channel.wrapping_mul(0x9E3779B97F4A7C15);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58476D1CE4E5B9);
    x ^= x >> 32;
    x = x.wrapping_mul(0x94D049BB133111EB);
    x ^= x >> 31;
    x >> 11
}

#[derive(Clone, Copy, Debug)]
pub struct ParticlePaintBudget {
    pub rgba_bytes: usize,
    /// Bounds visible per-particle pixel blend operations, including overlaps.
    pub pixel_blends: u128,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParticlePaintStats {
    pub complete_frames: u64,
    pub frame_growths: u64,
    pub sprites_drawn: u128,
    pub pixels_blended: u128,
    pub retained_frame_capacity: usize,
}
#[derive(Debug)]
pub struct PaintedParticles<'a> {
    pub extent: Extent,
    pub pixels: &'a [u8],
}
/// Optional CPU solid-sprite painter. Render over an existing RGBA frame,
/// using the same straight-alpha reference compositor as image/text layers.
#[derive(Default)]
pub struct ParticlePainter {
    extent: Option<Extent>,
    frame: Vec<u8>,
    counts: ParticlePaintStats,
}
impl ParticlePainter {
    pub fn render<'a>(
        &'a mut self,
        extent: Extent,
        source: &[u8],
        particles: &[Particle],
        budget: ParticlePaintBudget,
    ) -> Result<PaintedParticles<'a>, ParticleError> {
        self.render_items(extent, source, particles.iter().map(|p| (p, None)), budget)
    }
    pub fn render_sprite_frame<'a>(
        &'a mut self,
        source: &[u8],
        frame: &ParticleSpriteFrame<'_>,
        budget: ParticlePaintBudget,
    ) -> Result<PaintedParticles<'a>, ParticleError> {
        self.render_items(frame.extent(), source, frame.items(), budget)
    }
    fn render_items<'a, 'p>(
        &'a mut self,
        extent: Extent,
        source: &[u8],
        particles: impl Iterator<Item = (&'p Particle, Option<ParticleSprite<'p>>)> + Clone,
        budget: ParticlePaintBudget,
    ) -> Result<PaintedParticles<'a>, ParticleError> {
        if source.len() != extent.byte_len() {
            return Err(ParticleError::FrameLength);
        }
        if source.len() > budget.rgba_bytes {
            return Err(ParticleError::Budget);
        }
        let mut pixels = 0u128;
        let mut sprites = 0u128;
        for (p, sprite) in particles.clone() {
            if !p.center.iter().all(|v| v.is_finite()) || p.size_px == 0 {
                return Err(ParticleError::InvalidParticle);
            }
            if sprite.is_some() && Extent::new(p.size_px, p.size_px).is_err() {
                return Err(ParticleError::InvalidParticle);
            }
            if let Some([l, t, r, b]) = rectangle(p, extent) {
                pixels = pixels
                    .checked_add(u128::from(r - l) * u128::from(b - t))
                    .ok_or(ParticleError::Budget)?;
                if pixels > budget.pixel_blends {
                    return Err(ParticleError::Budget);
                }
                sprites += 1;
            }
        }
        if self.extent != Some(extent) {
            self.release();
            self.extent = Some(extent);
        }
        let len = source.len();
        if self.frame.capacity() < len {
            self.frame
                .try_reserve_exact(len - self.frame.len())
                .map_err(|_| ParticleError::AllocationFailed)?;
            self.counts.frame_growths = self.counts.frame_growths.saturating_add(1);
        }
        self.frame.resize(len, 0);
        self.frame.copy_from_slice(source);
        let width = extent.width() as usize;
        for (p, sprite) in particles {
            if let Some([l, t, r, b]) = rectangle(p, extent) {
                let origin = sprite.map_or([0; 2], |_| clipped_local_origin(p, l, t));
                let scaled = sprite.map(|_| Extent::new(p.size_px, p.size_px).expect("preflight"));
                for y in t..b {
                    for x in l..r {
                        let i = (y as usize * width + x as usize) * 4;
                        let color = match sprite {
                            Some(sprite) => {
                                let mut color = sample_image(
                                    sprite.image,
                                    SpriteRect {
                                        x: 0,
                                        y: 0,
                                        extent: sprite.image.extent,
                                    },
                                    scaled.expect("preflight"),
                                    origin[0] + (x - l),
                                    origin[1] + (y - t),
                                    sprite.sampling,
                                );
                                for (c, tint) in color[..3].iter_mut().zip(p.color) {
                                    *c = ((u16::from(*c) * u16::from(tint) + 127) / 255) as u8;
                                }
                                color[3] = scaled_alpha(color[3], p.color[3], 255);
                                color
                            }
                            None => p.color,
                        };
                        blend(&mut self.frame[i..i + 4], color);
                    }
                }
            }
        }
        self.counts.complete_frames = self.counts.complete_frames.saturating_add(1);
        self.counts.sprites_drawn = self.counts.sprites_drawn.saturating_add(sprites);
        self.counts.pixels_blended = self.counts.pixels_blended.saturating_add(pixels);
        Ok(PaintedParticles {
            extent,
            pixels: &self.frame,
        })
    }
    pub fn release(&mut self) {
        self.extent = None;
        self.frame = Vec::new();
    }
    pub fn stats(&self) -> ParticlePaintStats {
        ParticlePaintStats {
            retained_frame_capacity: self.frame.capacity(),
            ..self.counts
        }
    }
}
pub(crate) fn rectangle(p: &Particle, e: Extent) -> Option<[u32; 4]> {
    if p.color[3] == 0 {
        return None;
    }
    let size = f64::from(p.size_px);
    let x = (p.center[0] - size / 2.0).floor();
    let y = (p.center[1] - size / 2.0).floor();
    let w = f64::from(e.width());
    let h = f64::from(e.height());
    let l = x.clamp(0.0, w) as u32;
    let t = y.clamp(0.0, h) as u32;
    let r = (x + size).clamp(0.0, w) as u32;
    let b = (y + size).clamp(0.0, h) as u32;
    (l < r && t < b).then_some([l, t, r, b])
}

/// For an intersecting rectangle, the integer origin lies within one diameter
/// of the canvas. Recover clipped source-local coordinates without i32 casts.
pub(crate) fn clipped_local_origin(p: &Particle, left: u32, top: u32) -> [u32; 2] {
    let size = f64::from(p.size_px);
    [
        (f64::from(left) - (p.center[0] - size / 2.).floor()) as u32,
        (f64::from(top) - (p.center[1] - size / 2.).floor()) as u32,
    ]
}
