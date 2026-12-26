//! Minimal original typed scene and CPU offscreen compositor.
//! This is not a Wallpaper Engine JSON/package parser, script executor, or system font loader.
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use crate::{
    Extent,
    dynamics::{
        Binding, ClockInput, DynamicError, DynamicSource, LayerPatch, NumericField, SceneDynamics,
        Tick, Timing,
    },
    texture::{SpriteRect, SpriteTimeline},
};

pub const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneError {
    UnsupportedVersion,
    DuplicateResource,
    DuplicateLayer,
    MissingResource,
    MissingLayer,
    IncompatibleBinding,
    PatchDenied,
    InvalidPatch,
    InvalidPixelLength,
    RasterFailure,
    AllocationFailed,
    NotInitialized,
    Closed,
    Dynamics(DynamicError),
}
impl From<DynamicError> for SceneError {
    fn from(value: DynamicError) -> Self {
        Self::Dynamics(value)
    }
}
impl std::fmt::Display for SceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for SceneError {}

/// Pixels are exact tightly packed RGBA8, straight alpha. Host supplies already decoded, authorized media.
#[derive(Clone, Debug)]
pub struct ImageResource {
    pub id: u64,
    pub extent: Extent,
    pub pixels: Vec<u8>,
}

/// A host-supplied glyph-run raster (one coverage byte per pixel). No font file paths or URLs.
#[derive(Clone, Debug)]
pub struct TextMask {
    pub extent: Extent,
    pub coverage: Vec<u8>,
}
pub trait TextRasterizer {
    /// The host chooses the meaning of font id; None is an empty glyph run.
    /// The SDK does not load font files, shape glyphs, or rasterize arbitrary author code.
    fn rasterize(
        &mut self,
        font: u64,
        size_px: u32,
        text: &str,
    ) -> Result<Option<TextMask>, SceneError>;
}

#[derive(Clone, Debug)]
pub enum Content {
    Image {
        resource: u64,
    },
    Text {
        font: u64,
        size_px: u32,
        color: [u8; 4],
        text: String,
    },
}
/// Layer coordinates are top-left physical pixels. The list is back-to-front.
#[derive(Clone, Debug)]
pub struct Layer {
    pub id: u64,
    pub x: i32,
    pub y: i32,
    pub opacity: u8,
    pub content: Content,
}

/// Explicit CPU reference half-pixel sampling for a flat static image placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageSampling {
    Nearest,
    Linear,
}
/// Optional per-layer placement, independent of the shared immutable source.
/// Layer x/y is the top-left of the rotated bounding rectangle. The scaled
/// extent is before counter-clockwise rotation; quarter_turns is 0..=3.
#[derive(Clone, Copy, Debug)]
pub struct ImagePlacement {
    pub layer: u64,
    pub scaled_extent: Extent,
    pub quarter_turns: u8,
    pub sampling: ImageSampling,
    pub tint: [u8; 3],
}
/// All layers using this exact resource ID share the validated sprite timeline.
#[derive(Clone, Debug)]
pub struct SpriteAssetBinding {
    pub resource: u64,
    pub timeline: SpriteTimeline,
}
/// Signed rational animation rate; no floating phase accumulation. A zero
/// numerator is a stationary playing rate, not an implicit pause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteRate {
    numerator: i32,
    denominator: u32,
}
impl SpriteRate {
    pub const ONE: Self = Self {
        numerator: 1,
        denominator: 1,
    };
    pub fn new(numerator: i32, denominator: u32) -> Result<Self, SceneError> {
        if denominator == 0 {
            return Err(SceneError::InvalidPatch);
        }
        Ok(Self {
            numerator,
            denominator,
        })
    }
    pub fn numerator(self) -> i32 {
        self.numerator
    }
    pub fn denominator(self) -> u32 {
        self.denominator
    }
    fn is_one(self) -> bool {
        self.numerator >= 0 && self.numerator as u32 == self.denominator
    }
}
#[derive(Clone, Copy, Debug)]
pub enum SpriteControl {
    Play,
    Pause,
    Stop,
    SetFrame(usize),
    SetRate(SpriteRate),
    Join,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteInfo {
    pub frame: usize,
    pub frame_count: usize,
    pub duration: Duration,
    pub shared: bool,
    pub playing: bool,
    pub rate: SpriteRate,
}
#[derive(Clone, Copy)]
struct DetachedSprite {
    anchor: Duration,
    position: Duration,
    rate: SpriteRate,
    playing: bool,
}
fn duration_from_nanos(n: u128) -> Duration {
    Duration::new((n / 1_000_000_000) as u64, (n % 1_000_000_000) as u32)
}
impl DetachedSprite {
    fn at(self, playhead: Duration, cycle: Duration) -> Duration {
        if !self.playing || self.rate.numerator == 0 {
            return self.position;
        }
        let forward = playhead >= self.anchor;
        let elapsed = if forward {
            playhead - self.anchor
        } else {
            self.anchor - playhead
        };
        // Duration::MAX nanos (<2^94) times an i32's absolute value (<=2^31)
        // fits u128. Reduce modulo before addition/subtraction.
        let step = elapsed.as_nanos() * u128::from(self.rate.numerator.unsigned_abs())
            / u128::from(self.rate.denominator);
        let period = cycle.as_nanos();
        let pos = self.position.as_nanos();
        let delta = step % period;
        let positive = forward == (self.rate.numerator > 0);
        duration_from_nanos(if positive {
            (pos + delta) % period
        } else {
            (pos + period - delta) % period
        })
    }
}
struct SpriteState {
    timeline: SpriteTimeline,
    rect: SpriteRect,
}
/// Own in-memory schema; not the proprietary Wallpaper Engine manifest.
#[derive(Clone, Debug)]
pub struct Manifest {
    pub version: u32,
    pub extent: Extent,
    pub layers: Vec<Layer>,
    pub bindings: Vec<Binding>,
}

#[derive(Debug)]
pub struct Frame {
    pub extent: Extent,
    pub pixels: Vec<u8>,
}
/// Opaque immutable resource-owner identity. Equal numeric image IDs in
/// another Scene are never a cache hit. No raw pointer or OS handle exposed.
#[derive(Clone, Debug)]
pub struct SceneIdentity(Arc<()>);
impl PartialEq for SceneIdentity {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for SceneIdentity {}
#[derive(Clone, Copy, Debug)]
pub struct RenderImage<'a> {
    pub layer: &'a Layer,
    pub image: &'a ImageResource,
    pub placement: Option<ImagePlacement>,
    pub sprite: Option<SpriteRect>,
}
impl RenderImage<'_> {
    pub fn source_rect(&self) -> SpriteRect {
        self.sprite.unwrap_or(SpriteRect {
            x: 0,
            y: 0,
            extent: self.image.extent,
        })
    }
    pub fn display_extent(&self) -> Extent {
        match self.placement {
            None => self.source_rect().extent,
            Some(p) if p.quarter_turns % 2 == 0 => p.scaled_extent,
            Some(p) => Extent::new(p.scaled_extent.height(), p.scaled_extent.width())
                .expect("same validated pixel count"),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub enum RenderItem<'a> {
    Image(RenderImage<'a>),
    Text(&'a Layer),
}
/// Borrowed current scene snapshot. It uses precisely the same validated
/// order, clipped text eligibility, sprite frame and placements as CPU paint.
/// The borrowing lifetime prevents concurrent mutation while encoding work.
pub struct SceneRenderPlan<'a> {
    scene: &'a Scene,
}
impl<'a> SceneRenderPlan<'a> {
    pub fn extent(&self) -> Extent {
        self.scene.extent
    }
    /// Explicit opaque clear background; None is the transparent default.
    pub fn clear_color(&self) -> Option<[u8; 3]> {
        self.scene.clear_color
    }
    pub fn identity(&self) -> SceneIdentity {
        SceneIdentity(self.scene.painter_owner.clone())
    }
    pub(crate) fn resource(&self, id: u64) -> Option<&'a ImageResource> {
        self.scene.images.get(&id)
    }
    pub fn items(&self) -> impl Iterator<Item = RenderItem<'a>> + '_ {
        self.scene.render_items()
    }
}
pub struct Scene {
    dynamic_targets: HashSet<PatchTarget>,
    patch_owners: HashMap<PatchTarget, Weak<PatchAuthority>>,
    painter_owner: Arc<()>,
    clear_color: Option<[u8; 3]>,
    extent: Extent,
    layers: Vec<Layer>,
    layer_index: HashMap<u64, usize>,
    images: HashMap<u64, ImageResource>,
    placements: HashMap<u64, ImagePlacement>,
    sprites: HashMap<u64, SpriteState>,
    sprite_overrides: HashMap<u64, DetachedSprite>,
    sprite_playhead: Duration,
    dynamics: SceneDynamics,
    source: DynamicSource,
    initialized: bool,
    clock_started: bool,
    closed: bool,
}
impl Scene {
    /// All resources, unique ids and binding targets are checked before returning a scene.
    /// No reads from the filesystem, network or host renderer occur.
    pub fn new(manifest: Manifest, resources: Vec<ImageResource>) -> Result<Self, SceneError> {
        Self::new_with_image_placements(manifest, resources, &[])
    }
    pub fn new_with_image_placements(
        manifest: Manifest,
        resources: Vec<ImageResource>,
        image_placements: &[ImagePlacement],
    ) -> Result<Self, SceneError> {
        Self::new_with_sprite_assets(manifest, resources, image_placements, &[])
    }
    pub fn new_with_sprite_assets(
        manifest: Manifest,
        resources: Vec<ImageResource>,
        image_placements: &[ImagePlacement],
        sprite_assets: &[SpriteAssetBinding],
    ) -> Result<Self, SceneError> {
        if manifest.version != VERSION {
            return Err(SceneError::UnsupportedVersion);
        }
        let mut images = HashMap::new();
        for image in resources {
            if image.pixels.len() != image.extent.byte_len() {
                return Err(SceneError::InvalidPixelLength);
            }
            if images.insert(image.id, image).is_some() {
                return Err(SceneError::DuplicateResource);
            }
        }
        let mut sprites = HashMap::new();
        for binding in sprite_assets {
            let image = images
                .get(&binding.resource)
                .ok_or(SceneError::MissingResource)?;
            if image.extent != binding.timeline.atlas_extent()
                || sprites.contains_key(&binding.resource)
            {
                return Err(SceneError::IncompatibleBinding);
            }
            sprites.insert(
                binding.resource,
                SpriteState {
                    timeline: binding.timeline.clone(),
                    rect: binding.timeline.rect_at(std::time::Duration::ZERO),
                },
            );
        }
        let mut layer_index = HashMap::new();
        for (i, layer) in manifest.layers.iter().enumerate() {
            if layer_index.insert(layer.id, i).is_some() {
                return Err(SceneError::DuplicateLayer);
            }
            match &layer.content {
                Content::Image { resource } if !images.contains_key(resource) => {
                    return Err(SceneError::MissingResource);
                }
                Content::Text { size_px, .. } if *size_px == 0 => {
                    return Err(SceneError::IncompatibleBinding);
                }
                _ => {}
            }
        }
        let mut placements = HashMap::new();
        for placement in image_placements {
            let index = *layer_index
                .get(&placement.layer)
                .ok_or(SceneError::MissingLayer)?;
            if placement.quarter_turns > 3
                || !matches!(manifest.layers[index].content, Content::Image { .. })
                || placements.insert(placement.layer, *placement).is_some()
            {
                return Err(SceneError::IncompatibleBinding);
            }
        }
        for binding in &manifest.bindings {
            let id = match binding {
                Binding::Text { layer, .. } | Binding::Numeric { layer, .. } => *layer,
            };
            let index = *layer_index.get(&id).ok_or(SceneError::MissingLayer)?;
            match binding {
                Binding::Text { .. }
                    if !matches!(manifest.layers[index].content, Content::Text { .. }) =>
                {
                    return Err(SceneError::IncompatibleBinding);
                }
                // This compositor supports opacity; unsupported numeric targets fail rather than freeze.
                Binding::Numeric { field, .. } if *field != NumericField::Opacity => {
                    return Err(SceneError::IncompatibleBinding);
                }
                _ => {}
            }
        }
        let initialized = manifest.bindings.is_empty();
        let dynamic_targets = manifest
            .bindings
            .iter()
            .map(|b| match b {
                Binding::Text { layer, .. } => PatchTarget {
                    layer: *layer,
                    property: PatchProperty::Text,
                },
                Binding::Numeric { layer, .. } => PatchTarget {
                    layer: *layer,
                    property: PatchProperty::Opacity,
                },
            })
            .collect();
        let mut dynamics = SceneDynamics::default();
        let source = dynamics.replace(manifest.bindings)?;
        Ok(Self {
            painter_owner: Arc::new(()),
            clear_color: None,
            dynamic_targets,
            patch_owners: HashMap::new(),
            extent: manifest.extent,
            layers: manifest.layers,
            layer_index,
            images,
            placements,
            sprites,
            sprite_overrides: HashMap::new(),
            sprite_playhead: Duration::ZERO,
            dynamics,
            source,
            initialized,
            clock_started: false,
            closed: false,
        })
    }

    /// Set immutable scene backdrop before the first tick. Existing typed
    /// scenes default to transparent, not an implicit authored clear color.
    pub fn set_clear_color(&mut self, color: Option<[u8; 3]>) -> Result<(), SceneError> {
        if self.closed {
            return Err(SceneError::Closed);
        }
        if self.clock_started {
            return Err(SceneError::InvalidPatch);
        }
        self.clear_color = color;
        Ok(())
    }
    pub(crate) fn fresh_for_session(&self) -> bool {
        !self.closed && !self.clock_started
    }

    /// Apply validated dynamics directly to this scene's typed layers.
    pub fn tick(&mut self, input: ClockInput, action: Tick) -> Result<Timing, SceneError> {
        if self.closed {
            return Err(SceneError::Closed);
        }
        let layers = &mut self.layers;
        let indices = &self.layer_index;
        let timing = self.dynamics.tick(&self.source, input, action, |patches| {
            for patch in patches {
                match patch {
                    LayerPatch::Text { layer, value } => {
                        if let Content::Text { text, .. } = &mut layers[indices[layer]].content {
                            text.clone_from(value);
                        }
                    }
                    LayerPatch::Numeric {
                        layer,
                        field: NumericField::Opacity,
                        value,
                    } => {
                        layers[indices[layer]].opacity = (value * 255.0).round() as u8;
                    }
                    LayerPatch::Numeric { .. } => {
                        unreachable!("unsupported bindings rejected at construction")
                    }
                }
            }
        })?;
        self.sprite_playhead = timing.playhead;
        for sprite in self.sprites.values_mut() {
            sprite.rect = sprite.timeline.rect_at(timing.playhead);
        }
        self.clock_started = true;
        self.initialized |= !timing.paused || matches!(action, Tick::Seek(_));
        Ok(timing)
    }

    fn sprite_for_layer(&self, layer: u64) -> Result<&SpriteState, SceneError> {
        if self.closed {
            return Err(SceneError::Closed);
        }
        let index = *self
            .layer_index
            .get(&layer)
            .ok_or(SceneError::MissingLayer)?;
        let Content::Image { resource } = self.layers[index].content else {
            return Err(SceneError::IncompatibleBinding);
        };
        self.sprites
            .get(&resource)
            .ok_or(SceneError::IncompatibleBinding)
    }
    /// Typed host animation state. `playing` is its logical local state;
    /// whole-scene pause/seek independently controls the shared animation clock.
    pub fn sprite_info(&self, layer: u64) -> Result<SpriteInfo, SceneError> {
        let sprite = self.sprite_for_layer(layer)?;
        let detached = self.sprite_overrides.get(&layer).copied();
        let position = detached.map_or(self.sprite_playhead, |s| {
            s.at(self.sprite_playhead, sprite.timeline.duration())
        });
        Ok(SpriteInfo {
            frame: sprite.timeline.frame_index(position),
            frame_count: sprite.timeline.frame_count(),
            duration: sprite.timeline.duration(),
            shared: detached.is_none(),
            playing: detached.is_none_or(|s| s.playing),
            rate: detached.map_or(SpriteRate::ONE, |s| s.rate),
        })
    }
    /// Explicit local control detaches only this image layer. `Join` resumes
    /// the exact shared timeline. No author script or texture reallocation.
    pub fn control_sprite(&mut self, layer: u64, action: SpriteControl) -> Result<(), SceneError> {
        let sprite = self.sprite_for_layer(layer)?;
        let cycle = sprite.timeline.duration();
        if matches!(action, SpriteControl::Join) {
            self.sprite_overrides.remove(&layer);
            return Ok(());
        }
        let previous = self.sprite_overrides.get(&layer).copied();
        if previous.is_none()
            && (matches!(action, SpriteControl::Play)
                || matches!(action,SpriteControl::SetRate(rate) if rate.is_one()))
        {
            return Ok(());
        }
        let mut detached = previous.unwrap_or(DetachedSprite {
            anchor: self.sprite_playhead,
            position: duration_from_nanos(self.sprite_playhead.as_nanos() % cycle.as_nanos()),
            rate: SpriteRate::ONE,
            playing: true,
        });
        detached.position = detached.at(self.sprite_playhead, cycle);
        detached.anchor = self.sprite_playhead;
        match action {
            SpriteControl::Play => detached.playing = true,
            SpriteControl::Pause => detached.playing = false,
            SpriteControl::Stop => {
                detached.playing = false;
                detached.position = Duration::ZERO;
            }
            SpriteControl::SetFrame(index) => {
                detached.position = sprite
                    .timeline
                    .frame_start(index)
                    .ok_or(SceneError::InvalidPatch)?
            }
            SpriteControl::SetRate(rate) => detached.rate = rate,
            SpriteControl::Join => unreachable!(),
        }
        self.sprite_overrides.insert(layer, detached);
        Ok(())
    }
    /// Resize the output viewport, preserving absolute pixel layer coordinates and clipping.
    /// This does not rescale textures, mutate resources or reset dynamics.
    pub fn resize(&mut self, extent: Extent) -> Result<(), SceneError> {
        if self.closed {
            return Err(SceneError::Closed);
        }
        self.extent = extent;
        Ok(())
    }
    fn renderable(&self) -> Result<(), SceneError> {
        if self.closed {
            return Err(SceneError::Closed);
        }
        if !self.initialized {
            return Err(SceneError::NotInitialized);
        }
        Ok(())
    }
    /// Render one complete offscreen frame. The owner may publish it via an existing
    /// Surface generation only on success. Failed rasterization does not expose partial pixels.
    pub fn render(&self, text: &mut impl TextRasterizer) -> Result<Frame, SceneError> {
        self.renderable()?;
        let mut out = Vec::new();
        out.try_reserve_exact(self.extent.byte_len())
            .map_err(|_| SceneError::AllocationFailed)?;
        out.resize(self.extent.byte_len(), 0);
        self.paint(&mut out, |out, dest, layer| {
            let Content::Text {
                font,
                size_px,
                text: content,
                ..
            } = &layer.content
            else {
                unreachable!()
            };
            let mask = text.rasterize(*font, *size_px, content)?;
            paint_mask(out, dest, layer, mask.as_ref())
        })?;
        Ok(Frame {
            extent: self.extent,
            pixels: out,
        })
    }
    pub fn render_plan(&self) -> Result<SceneRenderPlan<'_>, SceneError> {
        self.renderable()?;
        Ok(SceneRenderPlan { scene: self })
    }
    fn render_items(&self) -> impl Iterator<Item = RenderItem<'_>> {
        self.layers.iter().filter_map(|layer| {
            if layer.opacity == 0 {
                return None;
            }
            match &layer.content {
                Content::Image { resource } => {
                    let image = &self.images[resource];
                    let sprite = self.sprites.get(resource).map(|state| {
                        self.sprite_overrides
                            .get(&layer.id)
                            .map_or(state.rect, |detached| {
                                state.timeline.rect_at(
                                    detached.at(self.sprite_playhead, state.timeline.duration()),
                                )
                            })
                    });
                    Some(RenderItem::Image(RenderImage {
                        layer,
                        image,
                        placement: self.placements.get(&layer.id).copied(),
                        sprite,
                    }))
                }
                Content::Text { color, text, .. } => {
                    if text.is_empty()
                        || color[3] == 0
                        || i64::from(layer.x) >= i64::from(self.extent.width())
                        || i64::from(layer.y) >= i64::from(self.extent.height())
                    {
                        None
                    } else {
                        Some(RenderItem::Text(layer))
                    }
                }
            }
        })
    }
    fn paint(
        &self,
        out: &mut [u8],
        mut text: impl FnMut(&mut [u8], Extent, &Layer) -> Result<(), SceneError>,
    ) -> Result<(), SceneError> {
        if let Some([r, g, b]) = self.clear_color {
            for pixel in out.as_chunks_mut::<4>().0 {
                *pixel = [r, g, b, 255];
            }
        } else {
            out.fill(0);
        }
        for item in self.render_items() {
            match item {
                RenderItem::Image(RenderImage {
                    layer,
                    image,
                    placement,
                    sprite,
                }) => {
                    if let Some(placement) = placement {
                        let scaled = placement.scaled_extent;
                        let display = if placement.quarter_turns % 2 == 0 {
                            scaled
                        } else {
                            Extent::new(scaled.height(), scaled.width())
                                .expect("same validated pixel count")
                        };
                        composite(out, self.extent, display, layer, |i| {
                            let x = (i % display.width() as usize) as u32;
                            let y = (i / display.width() as usize) as u32;
                            let (x, y) = match placement.quarter_turns {
                                0 => (x, y),
                                1 => (scaled.width() - 1 - y, x),
                                2 => (scaled.width() - 1 - x, scaled.height() - 1 - y),
                                3 => (y, scaled.height() - 1 - x),
                                _ => unreachable!(),
                            };
                            let mut pixel = sample_image(
                                image,
                                sprite.unwrap_or(SpriteRect {
                                    x: 0,
                                    y: 0,
                                    extent: image.extent,
                                }),
                                scaled,
                                x,
                                y,
                                placement.sampling,
                            );
                            for (c, tint) in pixel[..3].iter_mut().zip(placement.tint) {
                                *c = ((u16::from(*c) * u16::from(tint) + 127) / 255) as u8;
                            }
                            pixel[3] = scaled_alpha(pixel[3], layer.opacity, 255);
                            pixel
                        });
                    } else if let Some(rect) = sprite {
                        composite(out, self.extent, rect.extent, layer, |i| {
                            let mut pixel = sample_image(
                                image,
                                rect,
                                rect.extent,
                                (i % rect.extent.width() as usize) as u32,
                                (i / rect.extent.width() as usize) as u32,
                                ImageSampling::Nearest,
                            );
                            pixel[3] = scaled_alpha(pixel[3], layer.opacity, 255);
                            pixel
                        });
                    } else {
                        composite(out, self.extent, image.extent, layer, |i| {
                            let src = &image.pixels[i * 4..i * 4 + 4];
                            [
                                src[0],
                                src[1],
                                src[2],
                                scaled_alpha(src[3], layer.opacity, 255),
                            ]
                        });
                    }
                }
                RenderItem::Text(layer) => text(out, self.extent, layer)?,
            }
        }
        Ok(())
    }
    /// Terminal and idempotent: cannot tick, resize or render afterwards.
    pub fn close(&mut self) {
        if !self.closed {
            let _ = self.dynamics.revoke(&self.source);
            self.layers.clear();
            self.images.clear();
            self.placements.clear();
            self.sprites.clear();
            self.sprite_overrides.clear();
            self.layer_index.clear();
            for owner in self.patch_owners.values().filter_map(Weak::upgrade) {
                owner.deactivate();
            }
            self.patch_owners.clear();
            self.dynamic_targets.clear();
            self.closed = true;
        }
    }
}
pub(crate) fn scaled_alpha(a: u8, opacity: u8, mask: u8) -> u8 {
    let product = u32::from(a) * u32::from(opacity) * u32::from(mask);
    ((product + 32_512) / 65_025) as u8
}
fn composite(
    out: &mut [u8],
    dest: Extent,
    src: Extent,
    layer: &Layer,
    pixel: impl Fn(usize) -> [u8; 4],
) {
    let x = i64::from(layer.x);
    let y = i64::from(layer.y);
    let left = x.max(0);
    let top = y.max(0);
    let right = (x + i64::from(src.width())).min(i64::from(dest.width()));
    let bottom = (y + i64::from(src.height())).min(i64::from(dest.height()));
    if left >= right || top >= bottom {
        return;
    }
    for yy in top..bottom {
        for xx in left..right {
            let si = (yy - y) as usize * src.width() as usize + (xx - x) as usize;
            let di = (yy as usize * dest.width() as usize + xx as usize) * 4;
            blend(&mut out[di..di + 4], pixel(si));
        }
    }
}
pub(crate) fn sample_image(
    image: &ImageResource,
    rect: SpriteRect,
    scaled: Extent,
    x: u32,
    y: u32,
    sampling: ImageSampling,
) -> [u8; 4] {
    let source = rect.extent;
    let at = |x: u32, y: u32| {
        let i = ((y + rect.y) as usize * image.extent.width() as usize + (x + rect.x) as usize) * 4;
        <[u8; 4]>::try_from(&image.pixels[i..i + 4]).expect("validated RGBA")
    };
    if scaled == source {
        return at(x, y);
    }
    let nearest = |i: u32, s: u32, d: u32| -> u32 {
        ((u128::from(i) * 2 + 1) * u128::from(s) / (u128::from(d) * 2)) as u32
    };
    match sampling {
        ImageSampling::Nearest => at(
            nearest(x, source.width(), scaled.width()),
            nearest(y, source.height(), scaled.height()),
        ),
        ImageSampling::Linear => {
            // Pixel centers with clamp-to-edge. Exact rational axis weights;
            // a single final rounding per channel in display-encoded RGBA8.
            let axis = |i: u32, s: u32, d: u32| {
                let den = i128::from(d) * 2;
                let n = (i128::from(i) * 2 + 1) * i128::from(s) - i128::from(d);
                let low = n.div_euclid(den);
                let frac = n.rem_euclid(den) as u128;
                let clamp = |v: i128| v.clamp(0, i128::from(s) - 1) as u32;
                (clamp(low), clamp(low + 1), frac, den as u128)
            };
            let (x0, x1, fx, dx) = axis(x, source.width(), scaled.width());
            let (y0, y1, fy, dy) = axis(y, source.height(), scaled.height());
            let values = [at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1)];
            let weights = [
                (dx - fx) * (dy - fy),
                fx * (dy - fy),
                (dx - fx) * fy,
                fx * fy,
            ];
            let den = dx * dy;
            std::array::from_fn(|c| {
                ((values
                    .iter()
                    .zip(weights)
                    .map(|(p, w)| u128::from(p[c]) * w)
                    .sum::<u128>()
                    + den / 2)
                    / den) as u8
            })
        }
    }
}
// Straight-alpha source-over, integer round-to-nearest in display-encoded color space.
pub(crate) fn blend(dst: &mut [u8], src: [u8; 4]) {
    let sa = u32::from(src[3]);
    if sa == 0 {
        return;
    }
    let da = u32::from(dst[3]);
    let total = sa * 255 + da * (255 - sa);
    for i in 0..3 {
        let n = u32::from(src[i]) * sa * 255 + u32::from(dst[i]) * da * (255 - sa);
        dst[i] = ((n + total / 2) / total) as u8;
    }
    dst[3] = ((total + 127) / 255) as u8;
}

fn paint_mask(
    out: &mut [u8],
    dest: Extent,
    layer: &Layer,
    mask: Option<&TextMask>,
) -> Result<(), SceneError> {
    let Content::Text { color, .. } = &layer.content else {
        unreachable!()
    };
    if let Some(mask) = mask {
        if mask.coverage.len() != mask.extent.byte_len() / 4 {
            return Err(SceneError::InvalidPixelLength);
        }
        composite(out, dest, mask.extent, layer, |i| {
            [
                color[0],
                color[1],
                color[2],
                scaled_alpha(color[3], layer.opacity, mask.coverage[i]),
            ]
        });
    }
    Ok(())
}

/// Host-granted limits on retained text keys and coverage buffers. Zero disables
/// retention. The host still owns transient font rasterizer work and frame grants.
#[derive(Clone, Copy, Debug)]
pub struct PainterBudget {
    pub glyph_entries: usize,
    pub glyph_bytes: usize,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PaintStats {
    pub frames: u64,
    pub glyph_rasterizations: u64,
    pub glyph_cache_hits: u64,
    pub frame_buffer_growths: u64,
    pub retained_glyph_entries: usize,
    pub retained_glyph_bytes: usize,
    pub retained_frame_capacity: usize,
}
/// Frame borrowing the painter's reusable buffer. The next mutable painter call
/// is unavailable while this borrow lives. Publish only a successfully returned view.
#[derive(Debug)]
pub struct FrameView<'a> {
    pub extent: Extent,
    pub pixels: &'a [u8],
}
struct CachedGlyph {
    font: u64,
    size: u32,
    text: String,
    mask: Option<TextMask>,
    bytes: usize,
}
struct GlyphCache {
    budget: PainterBudget,
    entries: VecDeque<CachedGlyph>,
    used: usize,
}
impl GlyphCache {
    fn clear(&mut self) {
        self.entries = VecDeque::new();
        self.used = 0;
    }
    fn paint(
        &mut self,
        stats: &mut PaintStats,
        out: &mut [u8],
        dest: Extent,
        layer: &Layer,
        fonts: &mut impl TextRasterizer,
    ) -> Result<(), SceneError> {
        let Content::Text {
            font,
            size_px,
            text,
            ..
        } = &layer.content
        else {
            unreachable!()
        };
        if let Some(i) = self
            .entries
            .iter()
            .position(|g| g.font == *font && g.size == *size_px && g.text == *text)
        {
            let hit = self.entries.remove(i).expect("matched index");
            stats.glyph_cache_hits = stats.glyph_cache_hits.saturating_add(1);
            let result = paint_mask(out, dest, layer, hit.mask.as_ref());
            self.entries.push_back(hit);
            return result;
        }
        stats.glyph_rasterizations = stats.glyph_rasterizations.saturating_add(1);
        let mask = fonts.rasterize(*font, *size_px, text)?;
        // Validate before entering the cache, preserving no-output-on-error.
        paint_mask(out, dest, layer, mask.as_ref())?;
        let mask_capacity = mask.as_ref().map_or(0, |m| m.coverage.capacity());
        let Some(minimum) = mask_capacity.checked_add(text.len()) else {
            return Ok(());
        };
        if self.budget.glyph_entries == 0 || minimum > self.budget.glyph_bytes {
            return Ok(());
        }
        let mut key = String::new();
        // Allocation failure only disables retention of the already-rendered glyph.
        if key.try_reserve_exact(text.len()).is_err() {
            return Ok(());
        }
        key.push_str(text);
        let Some(bytes) = mask_capacity.checked_add(key.capacity()) else {
            return Ok(());
        };
        if bytes > self.budget.glyph_bytes {
            return Ok(());
        }
        while self.entries.len() >= self.budget.glyph_entries
            || bytes > self.budget.glyph_bytes - self.used
        {
            let Some(old) = self.entries.pop_front() else {
                break;
            };
            self.used -= old.bytes;
        }
        if self.entries.try_reserve(1).is_ok() {
            self.used += bytes;
            self.entries.push_back(CachedGlyph {
                font: *font,
                size: *size_px,
                text: key,
                mask,
                bytes,
            });
        }
        Ok(())
    }
}
/// Optional CPU reference compositor retaining a glyph LRU and one output buffer.
/// Each instance belongs to a host rendering lane. Every render identifies its
/// scene and caller-provided font revision, which invalidate old glyph resources.
pub struct ScenePainter {
    owner: Option<Arc<()>>,
    font_revision: Option<u64>,
    cache: GlyphCache,
    frame: Vec<u8>,
    counts: PaintStats,
}
impl ScenePainter {
    pub fn new(budget: PainterBudget) -> Self {
        Self {
            owner: None,
            font_revision: None,
            cache: GlyphCache {
                budget,
                entries: VecDeque::new(),
                used: 0,
            },
            frame: Vec::new(),
            counts: PaintStats::default(),
        }
    }
    /// Reuse only within the same scene and font configuration. Caller must
    /// change font_revision whenever the meaning/coverage of a font ID changes
    /// (DPI, rasterizer, hinting, installed font, or host font mapping).
    /// On any scene replacement or revision change old glyphs and output are
    /// released. A render error never returns a partially drawn FrameView.
    pub fn render<'a>(
        &'a mut self,
        scene: &Scene,
        fonts: &mut impl TextRasterizer,
        font_revision: u64,
    ) -> Result<FrameView<'a>, SceneError> {
        if self
            .owner
            .as_ref()
            .is_none_or(|o| !Arc::ptr_eq(o, &scene.painter_owner))
            || self.font_revision != Some(font_revision)
        {
            self.release_buffers();
            self.owner = Some(scene.painter_owner.clone());
            self.font_revision = Some(font_revision);
        }
        if let Err(e) = scene.renderable() {
            self.release_buffers();
            return Err(e);
        }
        let length = scene.extent.byte_len();
        if self.frame.capacity() < length {
            self.frame
                .try_reserve_exact(length - self.frame.len())
                .map_err(|_| SceneError::AllocationFailed)?;
            self.counts.frame_buffer_growths = self.counts.frame_buffer_growths.saturating_add(1);
        }
        self.frame.resize(length, 0);
        let cache = &mut self.cache;
        let counts = &mut self.counts;
        scene.paint(&mut self.frame, |out, dest, layer| {
            cache.paint(counts, out, dest, layer, fonts)
        })?;
        self.counts.frames = self.counts.frames.saturating_add(1);
        Ok(FrameView {
            extent: scene.extent,
            pixels: &self.frame,
        })
    }
    /// Retire cached glyphs and the allocated output (e.g. on host hide/close).
    /// Diagnostic counters remain cumulative.
    pub fn release_buffers(&mut self) {
        self.owner = None;
        self.font_revision = None;
        self.cache.clear();
        self.frame = Vec::new();
    }
    pub fn stats(&self) -> PaintStats {
        PaintStats {
            retained_glyph_entries: self.cache.entries.len(),
            retained_glyph_bytes: self.cache.used,
            retained_frame_capacity: self.frame.capacity(),
            ..self.counts
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PatchProperty {
    Text,
    Opacity,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PatchTarget {
    pub layer: u64,
    pub property: PatchProperty,
}
struct PatchAuthority {
    active: Mutex<bool>,
    claimed: AtomicBool,
    targets: HashSet<PatchTarget>,
    text_bytes: usize,
}
/// Scene-owned scoped authority for the separate runtime adapter. Dropping
/// all clones retires ownership. Explicit revoke synchronizes with apply.
#[derive(Clone)]
pub struct PatchGrant {
    scene: Arc<()>,
    authority: Arc<PatchAuthority>,
}
impl PatchAuthority {
    fn deactivate(&self) {
        match self.active.lock() {
            Ok(mut active) => *active = false,
            Err(mut poisoned) => **poisoned.get_mut() = false,
        }
    }
}
impl PatchGrant {
    pub fn revoke(&self) {
        self.authority.deactivate();
    }
    pub fn is_active(&self) -> bool {
        self.authority.active.lock().is_ok_and(|v| *v)
    }
    // Exactly one RuntimeSession can claim this grant. Clones authorize
    // equivalent direct host writes but cannot start a second event source.
    pub(crate) fn claim_runtime(&self) -> Result<(), SceneError> {
        let active = self
            .authority
            .active
            .lock()
            .map_err(|_| SceneError::PatchDenied)?;
        if !*active
            || self
                .authority
                .claimed
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
        {
            return Err(SceneError::PatchDenied);
        }
        Ok(())
    }
}
impl Drop for Scene {
    fn drop(&mut self) {
        self.close();
    }
}
impl Scene {
    fn compatible_target(&self, target: PatchTarget) -> bool {
        self.layer_index
            .get(&target.layer)
            .is_some_and(|&index| match target.property {
                PatchProperty::Text => matches!(self.layers[index].content, Content::Text { .. }),
                PatchProperty::Opacity => true,
            })
    }
    /// The caller explicitly grants non-conflicting property targets to one
    /// runtime source. Dynamics-owned targets and active overlapping grants
    /// cannot be taken over. Limits are host grants, not author declarations.
    pub fn grant_patches(
        &mut self,
        targets: &[PatchTarget],
        text_bytes: usize,
    ) -> Result<PatchGrant, SceneError> {
        if self.closed {
            return Err(SceneError::Closed);
        }
        if targets.is_empty() {
            return Err(SceneError::PatchDenied);
        }
        let mut unique = HashSet::new();
        for &target in targets {
            if !self.compatible_target(target)
                || self.dynamic_targets.contains(&target)
                || !unique.insert(target)
            {
                return Err(SceneError::PatchDenied);
            }
            if let Some(owner) = self.patch_owners.get(&target).and_then(Weak::upgrade)
                && *owner.active.lock().map_err(|_| SceneError::PatchDenied)?
            {
                return Err(SceneError::PatchDenied);
            }
        }
        let authority = Arc::new(PatchAuthority {
            active: Mutex::new(true),
            claimed: AtomicBool::new(false),
            targets: unique,
            text_bytes,
        });
        for &target in targets {
            self.patch_owners.insert(target, Arc::downgrade(&authority));
        }
        Ok(PatchGrant {
            scene: self.painter_owner.clone(),
            authority,
        })
    }
    fn check_grant(&self, grant: &PatchGrant) -> Result<(), SceneError> {
        if self.closed {
            return Err(SceneError::Closed);
        }
        if !Arc::ptr_eq(&self.painter_owner, &grant.scene) {
            return Err(SceneError::PatchDenied);
        }
        Ok(())
    }
    fn check_batch(&self, grant: &PatchGrant, patches: &[LayerPatch]) -> Result<(), SceneError> {
        let mut seen = HashSet::new();
        for patch in patches {
            let target = match patch {
                LayerPatch::Text { layer, value } => {
                    if value.len() > grant.authority.text_bytes {
                        return Err(SceneError::InvalidPatch);
                    }
                    PatchTarget {
                        layer: *layer,
                        property: PatchProperty::Text,
                    }
                }
                LayerPatch::Numeric {
                    layer,
                    field: NumericField::Opacity,
                    value,
                } => {
                    if !value.is_finite() || !(0.0..=1.0).contains(value) {
                        return Err(SceneError::InvalidPatch);
                    }
                    PatchTarget {
                        layer: *layer,
                        property: PatchProperty::Opacity,
                    }
                }
                LayerPatch::Numeric { .. } => return Err(SceneError::InvalidPatch),
            };
            if !grant.authority.targets.contains(&target) || !seen.insert(target) {
                return Err(SceneError::PatchDenied);
            }
        }
        Ok(())
    }
    /// Validate without changing layer state. Apply validates again under the
    /// same scene grant so later revocation cannot authorize a stale write.
    pub fn validate_patches(
        &self,
        grant: &PatchGrant,
        patches: &[LayerPatch],
    ) -> Result<(), SceneError> {
        self.check_grant(grant)?;
        let active = grant
            .authority
            .active
            .lock()
            .map_err(|_| SceneError::PatchDenied)?;
        if !*active {
            return Err(SceneError::PatchDenied);
        }
        self.check_batch(grant, patches)
    }
    /// Read only the exact granted property for synchronous SceneScript update(value).
    #[cfg(all(feature = "scene-script", not(target_arch = "wasm32")))]
    pub(crate) fn granted_patch_value(
        &self,
        grant: &PatchGrant,
        target: PatchTarget,
        input_bytes: usize,
    ) -> Result<LayerPatch, SceneError> {
        self.check_grant(grant)?;
        let active = grant
            .authority
            .active
            .lock()
            .map_err(|_| SceneError::PatchDenied)?;
        if !*active || !grant.authority.targets.contains(&target) {
            return Err(SceneError::PatchDenied);
        }
        let index = *self
            .layer_index
            .get(&target.layer)
            .ok_or(SceneError::MissingLayer)?;
        let layer = &self.layers[index];
        let patch = match target.property {
            PatchProperty::Text => match &layer.content {
                Content::Text { text, .. } => {
                    if text.len() > grant.authority.text_bytes.min(input_bytes) {
                        return Err(SceneError::InvalidPatch);
                    }
                    LayerPatch::Text {
                        layer: target.layer,
                        value: text.clone(),
                    }
                }
                _ => return Err(SceneError::PatchDenied),
            },
            PatchProperty::Opacity => LayerPatch::Numeric {
                layer: target.layer,
                field: NumericField::Opacity,
                value: f64::from(layer.opacity) / 255.0,
            },
        };
        self.check_batch(grant, std::slice::from_ref(&patch))?;
        Ok(patch)
    }

    /// Atomic at the typed validation boundary. Input arrays come from a trusted
    /// host adapter; every target/payload is checked before layer mutation.
    pub fn apply_patches(
        &mut self,
        grant: &PatchGrant,
        patches: &[LayerPatch],
    ) -> Result<(), SceneError> {
        self.check_grant(grant)?;
        let active = grant
            .authority
            .active
            .lock()
            .map_err(|_| SceneError::PatchDenied)?;
        if !*active {
            return Err(SceneError::PatchDenied);
        }
        self.check_batch(grant, patches)?;
        for patch in patches {
            match patch {
                LayerPatch::Text { layer, value } => {
                    if let Content::Text { text, .. } =
                        &mut self.layers[self.layer_index[layer]].content
                    {
                        text.clone_from(value);
                    }
                }
                LayerPatch::Numeric {
                    layer,
                    field: NumericField::Opacity,
                    value,
                } => self.layers[self.layer_index[layer]].opacity = (value * 255.0).round() as u8,
                _ => unreachable!("validated patch"),
            }
        }
        Ok(())
    }
}
