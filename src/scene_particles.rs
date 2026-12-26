//! Strict optional topmost authored particle layer; independent CPU reference.
//! Exact verified literal subset only. No particle shader/stock asset execution.
use super::user_properties::{self, PropertyBudget, PropertyController, PropertyGrant, Update};
use super::{
    AssetBudget, AssetError, AssetStats, PlainShaderGrant, ResolvedFlat, charge_json,
    material_texture_mode, resolve_flat_assets,
    scene_effects::{self, EffectBudget, EffectGrant, ImportStats},
};
use crate::{
    dynamics::{Binding, ClockInput, Tick, Timing},
    package::Package,
    particles::{
        Emitter, LifetimeCurve, PaintedParticles, ParticleError, ParticleFrame,
        ParticleGroupBudget, ParticlePaintBudget, ParticlePaintStats, ParticlePainter,
        ParticleProgram, ParticleSampler, ParticleSpriteFrame, ParticleVariation, SampleStats,
        SpriteBinding,
    },
    scene::{
        ImageSampling, PainterBudget, Scene, SceneError, ScenePainter, SceneRenderPlan,
        TextRasterizer,
    },
    scene_json::{
        FontGrant, ImportError, J, JsonBudget, Map, build_scene_with_geometry, done, normalized,
        parse_counted, required, triple,
    },
    texture::{TextureAsset, TextureBudget},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

/// The host reviewed this exact material and all transitive dependencies as a
/// solid white square sprite, nonrotated, normal straight-alpha source-over only.
/// A token/filename cannot establish equivalence. No shader/texture is loaded.
pub struct SolidMaterialGrant<'a> {
    pub path: &'a str,
    pub bytes: &'a [u8],
}
/// Host reviewed the exact translucent material and static TEX as a
/// square screen-aligned texture, tint/alpha multiplication and source-over.
/// No cutout, lighting, animation, refraction or custom shader execution.
pub struct TexturedMaterialGrant<'a> {
    pub material: PlainShaderGrant<'a>,
    pub texture: &'a str,
    pub texture_bytes: &'a [u8],
}
enum Material<'a> {
    Solid,
    Textured(&'a TexturedMaterialGrant<'a>),
}
#[derive(Clone, Copy, Debug)]
pub struct ParticleBudget {
    pub document: JsonBudget,
    pub seed: u64,
    pub glyphs: PainterBudget,
}
#[derive(Clone, Copy, Debug)]
pub struct ParticleGroupImportBudget {
    pub sampler: ParticleGroupBudget,
    /// Sum over every referencing layer, including repeated preset paths.
    pub preset_bytes: usize,
    pub preset_nodes: usize,
}
#[derive(Clone, Copy, Debug)]
pub struct FrameBudget {
    /// Both concurrently retained RGBA frame buffers (base + particle output).
    pub rgba_bytes: usize,
    pub live_particles: usize,
    pub pixel_blends: u128,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Asset(AssetError),
    Effect(scene_effects::Error),
    UserProperty(user_properties::Error),
    Input(ImportError),
    Scene(SceneError),
    Particle(ParticleError),
    MissingParticle,
    MissingMaterial,
    ForeignGrant,
    UnsupportedLayerOrder,
    UnsupportedValue(&'static str),
    DuplicateId,
    Hidden,
    TexturedPlanRequired,
    Budget,
}
impl From<user_properties::Error> for Error {
    fn from(v: user_properties::Error) -> Self {
        Self::UserProperty(v)
    }
}
impl From<scene_effects::Error> for Error {
    fn from(v: scene_effects::Error) -> Self {
        Self::Effect(v)
    }
}
impl From<AssetError> for Error {
    fn from(v: AssetError) -> Self {
        Self::Asset(v)
    }
}
impl From<ImportError> for Error {
    fn from(v: ImportError) -> Self {
        Self::Input(v)
    }
}
impl From<SceneError> for Error {
    fn from(v: SceneError) -> Self {
        Self::Scene(v)
    }
}
impl From<ParticleError> for Error {
    fn from(v: ParticleError) -> Self {
        Self::Particle(v)
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Error {}

/// Ordered topmost authored particle layers over the normal literal base scene.
/// Own lifetime and clock; no mutation of the base's playhead outside tick().
pub struct ParticleScene {
    base: Scene,
    properties: Option<PropertyController>,
    extent: crate::Extent,
    sampler: ParticleSampler,
    sprite_bindings: Vec<Option<SpriteBinding>>,
    has_textures: bool,
    background: ScenePainter,
    painter: ParticlePainter,
    last: Option<Duration>,
    visible: bool,
    paused: bool,
    resume_on_show: bool,
    closed: bool,
}
impl ParticleScene {
    pub fn tick(&mut self, input: ClockInput, action: Tick) -> Result<Timing, Error> {
        if self.closed {
            return Err(SceneError::Closed.into());
        }
        if !self.visible {
            return Err(Error::Hidden);
        }
        self.tick_inner(input, action)
    }
    fn tick_inner(&mut self, input: ClockInput, action: Tick) -> Result<Timing, Error> {
        let timing = self.base.tick(input, action)?;
        self.last = Some(timing.playhead);
        self.paused = timing.paused;
        Ok(timing)
    }
    /// Hidden sources cannot sample/draw or accept frame ticks. Preserve an
    /// existing explicit pause; reveal never catches up hidden elapsed time.
    pub fn set_visible(&mut self, visible: bool, input: ClockInput) -> Result<(), Error> {
        if self.closed {
            return Err(SceneError::Closed.into());
        }
        if self.visible == visible {
            return Ok(());
        }
        if visible {
            let action = if self.resume_on_show {
                Tick::Resume
            } else {
                Tick::Pause
            };
            self.tick_inner(input, action)?;
        } else {
            let was_running = !self.paused;
            self.tick_inner(input, Tick::Pause)?;
            self.resume_on_show = was_running;
        }
        self.visible = visible;
        Ok(())
    }
    /// Borrow the authored base and topmost deterministic sample without CPU pixel paint.
    /// Both views are scoped to this scene until released; hosts choose a backend.
    pub fn render_plan(
        &mut self,
        live_particles: usize,
    ) -> Result<(SceneRenderPlan<'_>, ParticleFrame<'_>), Error> {
        if self.closed {
            return Err(SceneError::Closed.into());
        }
        if !self.visible {
            return Err(Error::Hidden);
        }
        if self.has_textures {
            return Err(Error::TexturedPlanRequired);
        }
        let playhead = self.last.ok_or(SceneError::NotInitialized)?;
        let base = self.base.render_plan()?;
        let frame = self.sampler.sample(playhead, live_particles)?;
        Ok((base, frame))
    }
    /// Includes solid and textured sprites in exact authored order.
    pub fn render_sprite_plan(
        &mut self,
        live_particles: usize,
    ) -> Result<(SceneRenderPlan<'_>, ParticleSpriteFrame<'_>), Error> {
        if self.closed {
            return Err(SceneError::Closed.into());
        }
        if !self.visible {
            return Err(Error::Hidden);
        }
        let playhead = self.last.ok_or(SceneError::NotInitialized)?;
        let base = self.base.render_plan()?;
        let frame = ParticleSpriteFrame::new(
            self.base.render_plan()?,
            self.sampler.sample(playhead, live_particles)?,
            &self.sprite_bindings,
        );
        Ok((base, frame))
    }
    pub fn render<'a>(
        &'a mut self,
        fonts: &mut impl TextRasterizer,
        font_revision: u64,
        budget: FrameBudget,
    ) -> Result<PaintedParticles<'a>, Error> {
        if self.closed {
            return Err(SceneError::Closed.into());
        }
        if !self.visible {
            return Err(Error::Hidden);
        }
        let playhead = self.last.ok_or(SceneError::NotInitialized)?;
        let extent = self.extent;
        if extent
            .byte_len()
            .checked_mul(2)
            .is_none_or(|n| n > budget.rgba_bytes)
        {
            self.background.release_buffers();
            self.painter.release();
            return Err(Error::Budget);
        }
        let state = self.sampler.sample(playhead, budget.live_particles)?;
        let background = self.background.render(&self.base, fonts, font_revision)?;
        let paint = ParticlePaintBudget {
            rgba_bytes: extent.byte_len(),
            pixel_blends: budget.pixel_blends,
        };
        if self.has_textures {
            let frame =
                ParticleSpriteFrame::new(self.base.render_plan()?, state, &self.sprite_bindings);
            Ok(self
                .painter
                .render_sprite_frame(background.pixels, &frame, paint)?)
        } else {
            Ok(self
                .painter
                .render(extent, background.pixels, state.particles, paint)?)
        }
    }
    pub fn update_properties(&mut self, updates: &[Update<'_>]) -> Result<usize, Error> {
        if self.closed {
            return Err(SceneError::Closed.into());
        }
        match &self.properties {
            Some(controller) => Ok(controller.update(&mut self.base, updates)?),
            None if updates.is_empty() => Ok(0),
            None => Err(user_properties::Error::UnknownProperty.into()),
        }
    }
    pub fn sample_stats(&self) -> SampleStats {
        self.sampler.stats()
    }
    pub fn completed_candidate_events(&self) -> u128 {
        self.sampler.completed_candidate_events()
    }
    pub fn paint_stats(&self) -> ParticlePaintStats {
        self.painter.stats()
    }
    pub fn close(&mut self) {
        if let Some(mut controller) = self.properties.take() {
            controller.close();
        }
        self.base.close();
        self.sampler.release();
        self.sprite_bindings.clear();
        self.background.release_buffers();
        self.painter.release();
        self.last = None;
        self.closed = true;
    }
}
fn exactly_one(map: &mut Map, key: &'static str, name: &'static str) -> Result<Map, Error> {
    let mut list = required(map, key)?.array(key)?;
    if list.len() != 1 {
        return Err(Error::UnsupportedValue(key));
    }
    let mut entry = list.pop().unwrap().object(key)?;
    if required(&mut entry, "name")?.string("name")? != name {
        return Err(Error::UnsupportedValue(key));
    }
    Ok(entry)
}
fn scalar_range(entry: &mut Map, key: &'static str, profiled: bool) -> Result<[f64; 2], Error> {
    let lo = required(entry, "min")?.number(key)?;
    let hi = required(entry, "max")?.number(key)?;
    if !lo.is_finite() || !hi.is_finite() || lo > hi || !profiled && lo != hi {
        return Err(Error::UnsupportedValue(key));
    }
    Ok([lo, hi])
}
fn vec_range(entry: &mut Map, key: &'static str, profiled: bool) -> Result<[[f64; 3]; 2], Error> {
    let lo = triple(required(entry, "min")?, key)?;
    let hi = triple(required(entry, "max")?, key)?;
    if !profiled && lo != hi {
        return Err(Error::UnsupportedValue(key));
    }
    Ok([lo, hi])
}
fn component_id(entry: &mut Map, seen: &mut BTreeSet<u64>, profiled: bool) -> Result<(), Error> {
    if profiled
        && let Some(id) = entry.remove("id")
        && !seen.insert(id.u64("id")?)
    {
        return Err(Error::DuplicateId);
    }
    Ok(())
}
fn exponent(entry: &mut Map, profiled: bool) -> Result<(), Error> {
    if profiled
        && let Some(x) = entry.remove("exponent")
        && x.number("exponent")? != 1.
    {
        return Err(Error::UnsupportedValue("exponent"));
    }
    Ok(())
}
fn curve_time(entry: &mut Map) -> Result<(u16, u16), Error> {
    let start = required(entry, "starttime")?.number("starttime")?;
    let end = required(entry, "endtime")?.number("endtime")?;
    if !(0.0..=1.).contains(&start)
        || !(start..=1.).contains(&end)
        || (start * 1000.).fract() != 0.
        || (end * 1000.).fract() != 0.
    {
        return Err(Error::UnsupportedValue("curve time"));
    }
    Ok(((start * 1000.) as u16, (end * 1000.) as u16))
}
fn size_value(n: f64) -> Result<u32, Error> {
    if n.fract() != 0. || n <= 0. || n > f64::from(u32::MAX) {
        return Err(Error::UnsupportedValue("size"));
    }
    Ok(n as u32)
}
fn time(n: f64, field: &'static str) -> Result<Duration, Error> {
    Duration::try_from_secs_f64(n).map_err(|_| Error::UnsupportedValue(field))
}
fn unit_byte(n: f64) -> Result<u8, Error> {
    if n.fract() != 0. || !(0.0..=255.).contains(&n) {
        return Err(Error::UnsupportedValue("color"));
    }
    Ok(n as u8)
}
fn zero_vec(entry: &mut Map, key: &'static str) -> Result<(), Error> {
    if triple(required(entry, key)?, key)? != [0.; 3] {
        return Err(Error::UnsupportedValue(key));
    }
    Ok(())
}
fn zero_scalar(entry: &mut Map, key: &'static str) -> Result<(), Error> {
    if required(entry, key)?.number(key)? != 0. {
        return Err(Error::UnsupportedValue(key));
    }
    Ok(())
}

struct PresetWork {
    bytes_left: usize,
    nodes_left: usize,
}
impl PresetWork {
    fn parse(&mut self, bytes: &[u8], mut budget: JsonBudget) -> Result<J, Error> {
        self.bytes_left = self
            .bytes_left
            .checked_sub(bytes.len())
            .ok_or(Error::Budget)?;
        budget.nodes = budget.nodes.min(self.nodes_left);
        let (value, nodes) = parse_counted(bytes, budget)?;
        self.nodes_left -= nodes;
        Ok(value)
    }
}
#[derive(Clone, Copy)]
enum Profile {
    Point,
    Geometry,
    Variation,
}
/// Parse a single authored preset and its layer's literal origin. No implicit
/// defaults for active simulation parameters; all supported initializers must
/// be explicitly present. Fixed lifetime, size, tint and velocity only.
fn particle_program(
    package: &Package<'_>,
    budget: ParticleBudget,
    layer: Map,
    height: u32,
    materials: &BTreeMap<&str, Material<'_>>,
    work: &mut PresetWork,
    profile: Profile,
) -> Result<(ParticleProgram, String), Error> {
    let extended = !matches!(profile, Profile::Point);
    let profiled = matches!(profile, Profile::Variation);
    let mut object = layer;
    required(&mut object, "id")?.u64("id")?;
    if let Some(name) = object.remove("name") {
        name.string("name")?;
    }
    let object_origin = triple(required(&mut object, "origin")?, "origin")?;
    if object_origin[2] != 0. {
        return Err(Error::UnsupportedValue("origin"));
    }
    if let Some(scale) = object.remove("scale")
        && triple(scale, "scale")? != [1.; 3]
    {
        return Err(Error::UnsupportedValue("scale"));
    }
    if let Some(angles) = object.remove("angles")
        && triple(angles, "angles")? != [0.; 3]
    {
        return Err(Error::UnsupportedValue("angles"));
    }
    let visible = required(&mut object, "visible")?.boolean("visible")?;
    let layer_alpha = required(&mut object, "alpha")?.number("alpha")?;
    normalized(layer_alpha, "alpha")?;
    let path = required(&mut object, "particle")?.string("particle")?;
    if !path.starts_with("particles/") || !path.ends_with(".json") {
        return Err(Error::UnsupportedValue("particle path"));
    }
    done(object)?;
    let mut preset = work
        .parse(
            package.asset(&path).ok_or(Error::MissingParticle)?,
            budget.document,
        )?
        .object("particle preset")?;
    let material = required(&mut preset, "material")?.string("material")?;
    if !materials.contains_key(material.as_str()) {
        return Err(Error::MissingMaterial);
    }
    let max_count = required(&mut preset, "maxcount")?.u32("maxcount")?;
    let prewarm = time(
        required(&mut preset, "starttime")?.number("starttime")?,
        "starttime",
    )?;
    if let Some(flags) = preset.remove("flags")
        && flags.u32("flags")? != 0
    {
        return Err(Error::UnsupportedValue("flags"));
    }
    let mut emitters = required(&mut preset, "emitter")?.array("emitter")?;
    if emitters.len() != 1 {
        return Err(Error::UnsupportedValue("emitter"));
    }
    let mut emitter = emitters.pop().unwrap().object("emitter")?;
    let kind = required(&mut emitter, "name")?.string("name")?;
    let mut component_ids = BTreeSet::new();
    component_id(&mut emitter, &mut component_ids, profiled)?;
    let offset = triple(required(&mut emitter, "origin")?, "origin")?;
    if offset[2] != 0.
        || triple(required(&mut emitter, "directions")?, "directions")? != [1., 1., 0.]
    {
        return Err(Error::UnsupportedValue("emitter axes"));
    }
    let mut half_extent = [0.; 2];
    let mut disk = None;
    match kind.as_str() {
        "boxrandom" => {
            zero_vec(&mut emitter, "distancemin")?;
            let [x, y, z] = triple(required(&mut emitter, "distancemax")?, "distancemax")?;
            if z != 0. || x < 0. || y < 0. || !extended && (x != 0. || y != 0.) {
                return Err(Error::UnsupportedValue("distancemax"));
            }
            half_extent = [x, y];
        }
        "sphererandom" if extended => {
            zero_vec(&mut emitter, "sign")?;
            zero_scalar(&mut emitter, "cone")?;
            let min = required(&mut emitter, "distancemin")?.number("distancemin")?;
            let max = required(&mut emitter, "distancemax")?.number("distancemax")?;
            disk = Some([min, max]);
        }
        _ => return Err(Error::UnsupportedValue("emitter")),
    }
    zero_scalar(&mut emitter, "speedmin")?;
    zero_scalar(&mut emitter, "speedmax")?;
    let rate = required(&mut emitter, "rate")?.u32("rate")?;
    done(emitter)?;
    let mut life = None;
    let mut size = None;
    let mut rgb = None;
    let mut alpha = None;
    let mut velocity = None;
    for value in required(&mut preset, "initializer")?.array("initializer")? {
        let mut entry = value.object("initializer")?;
        component_id(&mut entry, &mut component_ids, profiled)?;
        exponent(&mut entry, profiled)?;
        let name = required(&mut entry, "name")?.string("name")?;
        match name.as_str() {
            "lifetimerandom" if life.is_none() => {
                let [lo, hi] = scalar_range(&mut entry, "lifetime", profiled)?;
                life = Some([time(lo, "lifetime")?, time(hi, "lifetime")?]);
            }
            "sizerandom" if size.is_none() => {
                let [lo, hi] = scalar_range(&mut entry, "size", profiled)?;
                size = Some([size_value(lo)?, size_value(hi)?]);
            }
            "colorrandom" if rgb.is_none() => {
                let [[r, g, b], [rr, gg, bb]] = vec_range(&mut entry, "color", profiled)?;
                rgb = Some([
                    [unit_byte(r)?, unit_byte(g)?, unit_byte(b)?],
                    [unit_byte(rr)?, unit_byte(gg)?, unit_byte(bb)?],
                ]);
            }
            "alpharandom" if alpha.is_none() => {
                let [lo, hi] = scalar_range(&mut entry, "alpha", profiled)?;
                normalized(lo, "alpha")?;
                normalized(hi, "alpha")?;
                alpha = Some([lo, hi]);
            }
            "velocityrandom" if velocity.is_none() => {
                let [[x, y, z], [xx, yy, zz]] = vec_range(&mut entry, "velocity", profiled)?;
                if z != 0. || zz != 0. || x > xx || y > yy {
                    return Err(Error::UnsupportedValue("velocity"));
                }
                velocity = Some([[x, -yy], [xx, -y]]);
            }
            _ => return Err(Error::UnsupportedValue("initializer")),
        }
        done(entry)?;
    }
    let velocity = velocity.ok_or(Error::UnsupportedValue("velocity"))?;
    let mut movement = false;
    let mut gravity = [0.; 2];
    let mut fade = None;
    let mut size_curve = None;
    let mut color_curve = None;
    for value in required(&mut preset, "operator")?.array("operator")? {
        let mut entry = value.object("operator")?;
        component_id(&mut entry, &mut component_ids, profiled)?;
        let name = required(&mut entry, "name")?.string("name")?;
        match name.as_str() {
            "movement" if !movement => {
                let [x, y, z] = triple(required(&mut entry, "gravity")?, "gravity")?;
                if z != 0. || !profiled && (x != 0. || y != 0.) {
                    return Err(Error::UnsupportedValue("gravity"));
                }
                gravity = [x, -y];
                zero_scalar(&mut entry, "drag")?;
                movement = true;
            }
            "alphafade" if fade.is_none() => {
                let a = required(&mut entry, "fadeintime")?.number("fadeintime")?;
                let b = required(&mut entry, "fadeouttime")?.number("fadeouttime")?;
                if !(0.0..=1.).contains(&a)
                    || !(a..=1.).contains(&b)
                    || (a * 1000.).fract() != 0.
                    || (b * 1000.).fract() != 0.
                {
                    return Err(Error::UnsupportedValue("fade"));
                }
                fade = Some(((a * 1000.) as u16, (b * 1000.) as u16));
            }
            "sizechange" if profiled && size_curve.is_none() => {
                let (start_permille, end_permille) = curve_time(&mut entry)?;
                size_curve = Some(LifetimeCurve {
                    start_permille,
                    end_permille,
                    before: required(&mut entry, "startvalue")?.number("startvalue")?,
                    after: required(&mut entry, "endvalue")?.number("endvalue")?,
                });
            }
            "colorchange" if profiled && color_curve.is_none() => {
                let (start_permille, end_permille) = curve_time(&mut entry)?;
                color_curve = Some(LifetimeCurve {
                    start_permille,
                    end_permille,
                    before: triple(required(&mut entry, "startvalue")?, "startvalue")?,
                    after: triple(required(&mut entry, "endvalue")?, "endvalue")?,
                });
            }
            _ => return Err(Error::UnsupportedValue("operator")),
        }
        done(entry)?;
    }
    if !movement && velocity != [[0.; 2]; 2] {
        return Err(Error::UnsupportedValue("movement"));
    }
    let mut renderer = exactly_one(&mut preset, "renderer", "sprite")?;
    component_id(&mut renderer, &mut component_ids, profiled)?;
    done(renderer)?;
    done(preset)?;
    let [[r, g, b], [rr, gg, bb]] = rgb.ok_or(Error::UnsupportedValue("color"))?;
    let [a, aa] = alpha.ok_or(Error::UnsupportedValue("alpha"))?;
    let a = normalized(a * layer_alpha, "alpha")?;
    let aa = normalized(aa * layer_alpha, "alpha")?;
    let [lifetime_min, lifetime_max] = life.ok_or(Error::UnsupportedValue("lifetime"))?;
    let [size_min, size_max] = size.ok_or(Error::UnsupportedValue("size"))?;
    let (fade_in_permille, fade_out_start_permille) = fade.unwrap_or((0, 1000));
    let origin = [
        object_origin[0] + offset[0],
        f64::from(height) - object_origin[1] - offset[1],
    ];
    let emitter = Emitter {
        seed: budget.seed,
        rate_per_second: if visible { rate } else { 0 },
        max_count,
        lifetime: lifetime_max,
        prewarm,
        origin,
        half_extent,
        velocity_min: velocity[0],
        velocity_max: velocity[1],
        gravity,
        size_px: size_max,
        color: [r, g, b, a],
        fade_in_permille,
        fade_out_start_permille,
    };
    let program = match disk {
        Some([min, max]) => ParticleProgram::new_disk(emitter, min, max)?,
        None => ParticleProgram::new(emitter)?,
    };
    let program = if profiled {
        program.with_variation(ParticleVariation {
            lifetime_min,
            size_min,
            color_end: [rr, gg, bb, aa],
            size_curve,
            color_curve,
        })?
    } else {
        program
    };
    Ok((program, material))
}

/// The only supported authored particle object must be the last object. Other
/// interleaving, transforms, instance overrides and multiple emitters are not
/// approximated. Explicit inputs and review grants are part of the contract.
#[allow(clippy::too_many_arguments)]
pub fn import_particle_scene(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    particle_budget: ParticleBudget,
    shaders: &[PlainShaderGrant<'_>],
    material: &SolidMaterialGrant<'_>,
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
) -> Result<(ParticleScene, AssetStats), Error> {
    let (scene, stats, _) = import_particle_scene_impl(
        package,
        scene_budget,
        asset_budget,
        particle_budget,
        shaders,
        std::slice::from_ref(material),
        &[],
        fonts,
        bindings,
        None,
        None,
        false,
        None,
        Profile::Point,
    )?;
    Ok((scene, stats))
}

/// Same topmost particle subset with host-reviewed static image effects below.
#[allow(clippy::too_many_arguments)]
pub fn import_particle_scene_with_effects(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    particle_budget: ParticleBudget,
    shaders: &[PlainShaderGrant<'_>],
    material: &SolidMaterialGrant<'_>,
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
    effect_budget: EffectBudget,
    effects: &[EffectGrant<'_>],
) -> Result<(ParticleScene, AssetStats, ImportStats), Error> {
    import_particle_scene_impl(
        package,
        scene_budget,
        asset_budget,
        particle_budget,
        shaders,
        std::slice::from_ref(material),
        &[],
        fonts,
        bindings,
        Some((effect_budget, effects)),
        None,
        false,
        None,
        Profile::Point,
    )
}

/// Combined literal user controls, static base image effects, and one topmost particle layer.
#[allow(clippy::too_many_arguments)]
pub fn import_particle_scene_with_effects_and_properties(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    particle_budget: ParticleBudget,
    shaders: &[PlainShaderGrant<'_>],
    material: &SolidMaterialGrant<'_>,
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
    effect_budget: EffectBudget,
    effects: &[EffectGrant<'_>],
    property_budget: PropertyBudget,
    properties: &[PropertyGrant<'_>],
) -> Result<(ParticleScene, AssetStats, ImportStats), Error> {
    import_particle_scene_impl(
        package,
        scene_budget,
        asset_budget,
        particle_budget,
        shaders,
        std::slice::from_ref(material),
        &[],
        fonts,
        bindings,
        Some((effect_budget, effects)),
        Some((property_budget, properties)),
        true,
        None,
        Profile::Point,
    )
}
/// Literal base image effects and user-property grants are optional; particle
/// instances themselves still require the supported fixed literal subset.
#[derive(Clone, Copy, Default)]
pub struct ParticleGroupBase<'a> {
    pub effects: Option<(EffectBudget, &'a [EffectGrant<'a>])>,
    pub properties: Option<(PropertyBudget, &'a [PropertyGrant<'a>])>,
}
/// Multiple independent, contiguous topmost particle layers, in author order.
/// One emitter per preset; no implicit global capacity, interleaving or child
/// semantics. Every material is explicitly reviewed against this package.
#[allow(clippy::too_many_arguments)]
pub fn import_particle_scene_group(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    particle_budget: ParticleBudget,
    group_budget: ParticleGroupImportBudget,
    shaders: &[PlainShaderGrant<'_>],
    materials: &[SolidMaterialGrant<'_>],
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
    base: ParticleGroupBase<'_>,
) -> Result<(ParticleScene, AssetStats, ImportStats), Error> {
    import_particle_scene_impl(
        package,
        scene_budget,
        asset_budget,
        particle_budget,
        shaders,
        materials,
        &[],
        fonts,
        bindings,
        base.effects,
        base.properties,
        true,
        Some(group_budget),
        Profile::Point,
    )
}
/// Ordered group with explicitly reviewed static textured sprite materials
/// and supported original nondegenerate XY emitter geometry.
#[allow(clippy::too_many_arguments)]
pub fn import_textured_particle_scene_group(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    particle_budget: ParticleBudget,
    group_budget: ParticleGroupImportBudget,
    shaders: &[PlainShaderGrant<'_>],
    solids: &[SolidMaterialGrant<'_>],
    textures: &[TexturedMaterialGrant<'_>],
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
    base: ParticleGroupBase<'_>,
) -> Result<(ParticleScene, AssetStats, ImportStats), Error> {
    import_particle_scene_impl(
        package,
        scene_budget,
        asset_budget,
        particle_budget,
        shaders,
        solids,
        textures,
        fonts,
        bindings,
        base.effects,
        base.properties,
        true,
        Some(group_budget),
        Profile::Geometry,
    )
}
/// Opt-in analytic variable-lifetime/appearance profile. Random lifetimes
/// require a provably non-binding maximum count. Curves and attribute ranges
/// are explicitly literal; all other particle operator behavior stays strict.
#[allow(clippy::too_many_arguments)]
pub fn import_profiled_particle_scene_group(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    particle_budget: ParticleBudget,
    group_budget: ParticleGroupImportBudget,
    shaders: &[PlainShaderGrant<'_>],
    solids: &[SolidMaterialGrant<'_>],
    textures: &[TexturedMaterialGrant<'_>],
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
    base: ParticleGroupBase<'_>,
) -> Result<(ParticleScene, AssetStats, ImportStats), Error> {
    import_particle_scene_impl(
        package,
        scene_budget,
        asset_budget,
        particle_budget,
        shaders,
        solids,
        textures,
        fonts,
        bindings,
        base.effects,
        base.properties,
        true,
        Some(group_budget),
        Profile::Variation,
    )
}
fn resolve_sprite(
    package: &Package<'_>,
    resolved: &mut ResolvedFlat,
    budget: AssetBudget,
    grant: &TexturedMaterialGrant<'_>,
) -> Result<SpriteBinding, Error> {
    if resolved.stats.material_documents >= budget.materials {
        return Err(Error::Budget);
    }
    charge_json(&mut resolved.stats, budget, grant.material.material_bytes)?;
    let path = material_texture_mode(
        grant.material.material_bytes,
        grant.material.shader,
        budget.document,
        true,
    )?;
    if path != grant.texture {
        return Err(Error::ForeignGrant);
    }
    resolved.stats.material_documents += 1;
    let id = if let Some(id) = resolved.texture_ids.get(&path) {
        resolved.stats.texture_reuses += 1;
        *id
    } else {
        if resolved.resources.len() >= budget.textures {
            return Err(Error::Budget);
        }
        let remaining = budget
            .rgba_bytes
            .checked_sub(resolved.stats.owned_rgba_bytes)
            .ok_or(Error::Budget)?;
        let tex = TextureAsset::parse(
            package.asset(&path).ok_or(AssetError::MissingTexture)?,
            TextureBudget {
                rgba_bytes: remaining,
            },
        )
        .map_err(AssetError::from)?;
        let id = u64::try_from(resolved.resources.len()).map_err(|_| Error::Budget)?;
        let resource = tex.to_resource(id).map_err(AssetError::from)?;
        resolved.stats.stored_texture_bytes = resolved
            .stats
            .stored_texture_bytes
            .checked_add(tex.encoded().len())
            .ok_or(Error::Budget)?;
        resolved.stats.owned_rgba_bytes = resolved
            .stats
            .owned_rgba_bytes
            .checked_add(resource.pixels.len())
            .ok_or(Error::Budget)?;
        if resolved.stats.owned_rgba_bytes > budget.rgba_bytes {
            return Err(Error::Budget);
        }
        resolved.stats.texture_decodes += 1;
        resolved.sampling.insert(
            id,
            if tex.flags() & 1 != 0 {
                ImageSampling::Nearest
            } else {
                ImageSampling::Linear
            },
        );
        resolved.resources.push(resource);
        resolved.texture_ids.insert(path, id);
        id
    };
    Ok(SpriteBinding {
        id,
        sampling: resolved.sampling[&id],
    })
}
#[allow(clippy::too_many_arguments)]
fn import_particle_scene_impl(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    particle_budget: ParticleBudget,
    shaders: &[PlainShaderGrant<'_>],
    materials: &[SolidMaterialGrant<'_>],
    sprite_materials: &[TexturedMaterialGrant<'_>],
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
    effect_input: Option<(EffectBudget, &[EffectGrant<'_>])>,
    property_input: Option<(PropertyBudget, &[PropertyGrant<'_>])>,
    transform_images: bool,
    group: Option<ParticleGroupImportBudget>,
    profile: Profile,
) -> Result<(ParticleScene, AssetStats, ImportStats), Error> {
    if shaders
        .len()
        .checked_add(fonts.len())
        .and_then(|n| n.checked_add(materials.len()))
        .and_then(|n| n.checked_add(sprite_materials.len()))
        .and_then(|n| n.checked_add(sprite_materials.len()))
        .and_then(|n| n.checked_add(effect_input.map_or(0, |(_, effects)| effects.len())))
        .and_then(|n| n.checked_add(property_input.map_or(0, |(_, properties)| properties.len())))
        .is_none_or(|n| n > scene_budget.grants)
    {
        return Err(Error::Budget);
    }
    let effect_review = match effect_input {
        None => None,
        Some((budget, effects)) => {
            if effects.len() > budget.grants {
                return Err(Error::Budget);
            }
            Some((
                budget,
                scene_effects::validate_effect_grants(package, effects)?,
            ))
        }
    };
    let mut material_map = BTreeMap::new();
    for grant in materials {
        if !grant.path.starts_with("materials/") || !grant.path.ends_with(".json") {
            return Err(Error::MissingMaterial);
        }
        if material_map.insert(grant.path, Material::Solid).is_some() {
            return Err(ImportError::DuplicateGrant.into());
        }
        let actual = package.asset(grant.path).ok_or(Error::MissingMaterial)?;
        if actual.is_empty() || !std::ptr::eq(actual, grant.bytes) {
            return Err(Error::ForeignGrant);
        }
    }
    for grant in sprite_materials {
        let material = &grant.material;
        if material.shader.is_empty()
            || !super::material_path(material.material)
            || !super::texture_path(grant.texture)
        {
            return Err(Error::MissingMaterial);
        }
        if material_map
            .insert(material.material, Material::Textured(grant))
            .is_some()
        {
            return Err(ImportError::DuplicateGrant.into());
        }
        let actual = package
            .asset(material.material)
            .ok_or(Error::MissingMaterial)?;
        let tex = package
            .asset(grant.texture)
            .ok_or(AssetError::MissingTexture)?;
        if actual.is_empty()
            || tex.is_empty()
            || !std::ptr::eq(actual, material.material_bytes)
            || !std::ptr::eq(tex, grant.texture_bytes)
        {
            return Err(Error::ForeignGrant);
        }
    }
    let mut resolved = resolve_flat_assets(package, scene_budget, asset_budget, shaders, fonts)?;
    let mut first_particle = None;
    let mut ids = BTreeSet::new();
    for (index, object) in resolved.objects.iter().enumerate() {
        let J::Object(fields) = object else {
            return Err(ImportError::WrongType("objects item").into());
        };
        let id = match fields.get("id") {
            Some(J::Unsigned(id)) => *id,
            _ => return Err(ImportError::WrongType("id").into()),
        };
        if !ids.insert(id) {
            return Err(Error::DuplicateId);
        }
        if fields.contains_key("particle") {
            first_particle.get_or_insert(index);
        } else if first_particle.is_some() {
            return Err(Error::UnsupportedLayerOrder);
        }
    }
    let first = first_particle.ok_or(if resolved.objects.is_empty() {
        Error::MissingParticle
    } else {
        Error::UnsupportedLayerOrder
    })?;
    let count = resolved.objects.len() - first;
    if group.is_none() && count != 1 {
        return Err(Error::UnsupportedLayerOrder);
    }
    if group.is_some_and(|g| count > g.sampler.emitters) {
        return Err(Error::Budget);
    }
    let mut work = PresetWork {
        bytes_left: group.map_or(particle_budget.document.bytes, |g| g.preset_bytes),
        nodes_left: group.map_or(particle_budget.document.nodes, |g| g.preset_nodes),
    };
    let mut programs = Vec::new();
    programs
        .try_reserve_exact(count)
        .map_err(|_| Error::Budget)?;
    let mut configured_live = 0usize;
    let layers = resolved.objects.split_off(first);
    let mut sprite_bindings = Vec::new();
    sprite_bindings
        .try_reserve_exact(count)
        .map_err(|_| Error::Budget)?;
    let mut sprite_cache = BTreeMap::<String, SpriteBinding>::new();
    for object in layers {
        let (program, material) = particle_program(
            package,
            particle_budget,
            object.object("particle layer")?,
            resolved.layout.extent.height(),
            &material_map,
            &mut work,
            profile,
        )?;
        if let Some(g) = group {
            configured_live = configured_live
                .checked_add(program.max_live()?)
                .ok_or(Error::Budget)?;
            if configured_live > g.sampler.configured_live_particles {
                return Err(Error::Budget);
            }
        }
        programs.push(program);
        let sprite = match &material_map[material.as_str()] {
            Material::Solid => None,
            Material::Textured(grant) => {
                let binding = if let Some(b) = sprite_cache.get(&material) {
                    *b
                } else {
                    let b = resolve_sprite(package, &mut resolved, asset_budget, grant)?;
                    sprite_cache.insert(material, b);
                    b
                };
                Some(binding)
            }
        };
        sprite_bindings.push(sprite);
    }
    let has_textures = sprite_bindings.iter().any(Option::is_some);
    let sampler = match group {
        Some(g) => ParticleSampler::new_group(programs, g.sampler)?,
        None => ParticleSampler::new(programs[0]),
    };
    let prepared = match property_input {
        None => None,
        Some((budget, grants)) => Some(user_properties::prepare_user_properties(
            &mut resolved,
            scene_budget,
            budget,
            grants,
        )?),
    };
    let placements = if transform_images {
        super::scene_transforms::prepare_placements(&mut resolved)?
    } else {
        Vec::new()
    };
    let (overrides, effect_stats) = match effect_review {
        None => (std::collections::BTreeMap::new(), ImportStats::default()),
        Some((budget, grants)) => scene_effects::bake_static_effects(
            package,
            &mut resolved,
            asset_budget,
            budget,
            &grants,
        )?,
    };
    let mut base = build_scene_with_geometry(
        resolved.layout,
        resolved.objects,
        resolved.model_ids,
        resolved.resources,
        fonts,
        bindings,
        &overrides,
        &placements,
    )?;
    let properties = match prepared {
        None => None,
        Some(prepared) => Some(prepared.attach(&mut base)?),
    };
    Ok((
        ParticleScene {
            properties,
            base,
            extent: resolved.layout.extent,
            sampler,
            sprite_bindings,
            has_textures,
            background: ScenePainter::new(particle_budget.glyphs),
            painter: ParticlePainter::default(),
            last: None,
            visible: true,
            paused: false,
            resume_on_show: false,
            closed: false,
        },
        resolved.stats,
        effect_stats,
    ))
}
