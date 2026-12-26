//! Optional native, headless GPU image scene reference. No window/host capture,
//! no CPU readback in the renderer, no arbitrary author shaders or scripts.
use crate::{
    Extent,
    particles::{
        Particle, ParticleError, ParticleSprite, ParticleSpriteFrame, clipped_local_origin,
        rectangle,
    },
    scene::{
        Content, ImageSampling, Layer, RenderImage, RenderItem, SceneError, SceneIdentity,
        SceneRenderPlan, TextMask, TextRasterizer,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    num::NonZeroU64,
};
pub use wgpu;
#[path = "native_gpu_bc.rs"]
pub mod compressed;
#[path = "native_gpu_effects.rs"]
pub mod effects;
const PAINT: &str = include_str!("native_gpu_paint.wgsl");
const BC_PAINT: &str = include_str!("native_gpu_bc_paint.wgsl");
const PARTICLE: &str = include_str!("native_gpu_particle.wgsl");
const FINISH: &str = include_str!("native_gpu_finish.wgsl");
const PARAM_BYTES: u64 = 96;
const TILE: u32 = 8;

#[derive(Clone, Copy, Debug)]
pub struct GpuBudget {
    /// Host-defined frame slots; a slot is reused only after its prior submission completes.
    pub slots: usize,
    pub source_bytes: usize,
    /// Logical bytes of packed framebuffer + output texture + per-slot parameter buffer.
    pub work_bytes: usize,
    pub layers: usize,
    pub pixel_blends: u128,
}
#[derive(Clone, Copy, Debug)]
pub struct GpuTextBudget {
    pub entries: usize,
    pub coverage_bytes: usize,
    pub key_bytes: usize,
    /// Sum of logical UTF-8 bytes of the admitted text layers in one plan.
    pub frame_key_bytes: usize,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuStats {
    pub submitted_frames: u64,
    pub source_uploads: u64,
    pub uploaded_source_bytes: u128,
    pub layer_dispatches: u64,
    pub visited_pixels: u128,
    pub backdrop_dispatches: u64,
    pub backdrop_pixel_visits: u128,
    pub frame_slot_allocations: u64,
    pub parameter_allocations: u64,
    pub slot_waits: u64,
    pub retained_source_bytes: usize,
    pub retained_work_bytes: usize,
    pub bc_dispatches: u64,
    pub bc_pixel_visits: u128,
    /// Most recent accepted frame, host-owned resource payload, not renderer cache.
    pub borrowed_bc_bytes: usize,
    pub borrowed_bc_textures: usize,
    pub particle_dispatches: u64,
    pub particle_pixel_visits: u128,
    pub glyph_rasterizations: u64,
    pub glyph_cache_hits: u64,
    pub glyph_uploads: u64,
    pub uploaded_glyph_bytes: u128,
    pub glyph_evictions: u64,
    pub retained_glyph_entries: usize,
    pub retained_glyph_bytes: usize,
    pub retained_glyph_key_bytes: usize,
}
#[derive(Debug)]
pub enum GpuError {
    Budget,
    UnsupportedText,
    Raster(SceneError),
    Particle(ParticleError),
    ForeignTexture,
    InvalidMip,
    UnsupportedGeometry,
    Limits,
    Allocation,
    Device(String),
    Closed,
}
impl std::fmt::Display for GpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for GpuError {}
struct Source {
    texture: wgpu::Texture,
    extent: Extent,
}
struct Slot {
    packed: wgpu::Buffer,
    output: wgpu::Texture,
    params: wgpu::Buffer,
    param_bytes: u64,
    submission: Option<wgpu::SubmissionIndex>,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct GlyphKey {
    font: u64,
    size: u32,
    text: String,
}
struct GlyphSource {
    texture: Option<wgpu::Texture>,
    extent: Option<Extent>,
    bytes: usize,
}
/// Explicit host-owned static mip layer, drawn at native logical size.
/// No implicit substitution for a decoded Scene image or color-space transform.
pub struct GpuBcLayer<'a> {
    pub texture: &'a compressed::NativeBcTexture,
    pub mip_level: u32,
    pub x: i32,
    pub y: i32,
    pub opacity: u8,
}
pub struct GpuParticleOverlay<'a> {
    pub particles: &'a [Particle],
    /// Host-defined total live sample grant, including fully clipped particles.
    pub live_particles: usize,
}
enum ParticleOverlay<'a> {
    Solid(GpuParticleOverlay<'a>),
    Sprites {
        frame: &'a ParticleSpriteFrame<'a>,
        live_particles: usize,
    },
}
impl ParticleOverlay<'_> {
    fn len_and_grant(&self) -> (usize, usize) {
        match self {
            Self::Solid(o) => (o.particles.len(), o.live_particles),
            Self::Sprites {
                frame,
                live_particles,
            } => (frame.len(), *live_particles),
        }
    }
    fn item(&self, i: usize) -> (&Particle, Option<ParticleSprite<'_>>) {
        match self {
            Self::Solid(o) => (&o.particles[i], None),
            Self::Sprites { frame, .. } => frame.item(i),
        }
    }
}
struct TextInput<'a> {
    rasterizer: &'a mut dyn TextRasterizer,
    revision: u64,
    budget: GpuTextBudget,
}
#[derive(Clone, Debug)]
enum JobSource {
    Image(u64),
    Glyph(GlyphKey),
    Particle,
    Background,
    Bc(usize),
}
struct Job {
    source: JobSource,
    words: [u32; 24],
    dispatch: [u32; 2],
}
/// A borrowed native output on the same host device/queue. Submit consumer
/// commands before releasing this view or requesting another renderer frame;
/// retaining a clone for later use is not a GPU fence. No cross-process sharing.
pub struct GpuFrame<'a> {
    pub texture: &'a wgpu::Texture,
    pub extent: Extent,
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub submission: wgpu::SubmissionIndex,
    pub source: SceneIdentity,
}

/// One native device and queue, immutable exact scene resource cache, bounded
/// GPU work slots. Host selects the adapter and owns presentation; output is
/// straight-alpha RGBA8Unorm for the same device, not a CPU Surface lease.
pub struct NativeRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    budget: GpuBudget,
    paint: wgpu::ComputePipeline,
    finish: wgpu::ComputePipeline,
    particle: wgpu::ComputePipeline,
    bc_paint: wgpu::ComputePipeline,
    identity: Option<SceneIdentity>,
    sources: HashMap<u64, Source>,
    glyphs: HashMap<GlyphKey, GlyphSource>,
    font_revision: Option<u64>,
    slots: Vec<Slot>,
    extent: Option<Extent>,
    next: usize,
    stride: u64,
    reserved_param_bytes: u64,
    stats: GpuStats,
    closed: bool,
}
fn gpu_extent(extent: Extent) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width: extent.width(),
        height: extent.height(),
        depth_or_array_layers: 1,
    }
}
fn groups(n: u32) -> u32 {
    n.div_ceil(TILE)
}
pub(crate) fn push_scopes(device: &wgpu::Device) {
    for filter in [
        wgpu::ErrorFilter::OutOfMemory,
        wgpu::ErrorFilter::Internal,
        wgpu::ErrorFilter::Validation,
    ] {
        device.push_error_scope(filter);
    }
}
pub(crate) async fn pop_scopes(device: &wgpu::Device) -> Result<(), GpuError> {
    let mut error = None;
    // Pop all scopes before the first await. Native wgpu24 pops synchronously.
    let scopes = [
        device.pop_error_scope(),
        device.pop_error_scope(),
        device.pop_error_scope(),
    ];
    for scope in scopes {
        if let Some(e) = scope.await {
            error.get_or_insert_with(|| e.to_string());
        }
    }
    error.map_or(Ok(()), |e| Err(GpuError::Device(e)))
}
fn create_pipeline(device: &wgpu::Device, label: &str, shader: &str) -> wgpu::ComputePipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(shader.into()),
    });
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(label),
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    })
}
fn buffer(
    device: &wgpu::Device,
    label: &str,
    size: u64,
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage,
        mapped_at_creation: false,
    })
}
fn texture(
    device: &wgpu::Device,
    label: &str,
    extent: Extent,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: gpu_extent(extent),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}
fn check_extent(extent: Extent, limits: &wgpu::Limits) -> Result<(), GpuError> {
    if extent.width() > limits.max_texture_dimension_2d
        || extent.height() > limits.max_texture_dimension_2d
    {
        return Err(GpuError::Limits);
    }
    Ok(())
}
fn plan_job(
    image: RenderImage<'_>,
    extent: Extent,
    limits: &wgpu::Limits,
) -> Result<Option<Job>, GpuError> {
    let rect = image.source_rect();
    let display = image.display_extent();
    let scaled = image.placement.map_or(rect.extent, |p| p.scaled_extent);
    let turn = image.placement.map_or(0, |p| u32::from(p.quarter_turns));
    let sampling = image
        .placement
        .map_or(ImageSampling::Nearest, |p| p.sampling);
    let tint = image.placement.map_or([255; 3], |p| p.tint);
    let x = i64::from(image.layer.x);
    let y = i64::from(image.layer.y);
    let l = x.max(0);
    let t = y.max(0);
    let r = (x + i64::from(display.width())).min(i64::from(extent.width()));
    let b = (y + i64::from(display.height())).min(i64::from(extent.height()));
    if l >= r || t >= b {
        return Ok(None);
    }
    check_extent(image.image.extent, limits)?;
    if image.image.extent.width().checked_mul(4).is_none() {
        return Err(GpuError::Limits);
    }
    if scaled != rect.extent {
        let dx = u64::from(scaled.width()) * 2;
        let dy = u64::from(scaled.height()) * 2;
        // WGSL nearest/linear coordinate products and axis weights use u32;
        // check representability, not an arbitrary smaller viewport cap.
        if dx > u64::from(u32::MAX)
            || dy > u64::from(u32::MAX)
            || (dx - 1) * u64::from(rect.extent.width()) > u64::from(u32::MAX)
            || (dy - 1) * u64::from(rect.extent.height()) > u64::from(u32::MAX)
            || sampling == ImageSampling::Linear
                && dx.checked_mul(dy).is_none_or(|n| n > u64::from(u32::MAX))
        {
            return Err(GpuError::UnsupportedGeometry);
        }
    }
    let width = (r - l) as u32;
    let height = (b - t) as u32;
    let dispatch = [groups(width), groups(height)];
    if dispatch
        .iter()
        .any(|&n| n > limits.max_compute_workgroups_per_dimension)
    {
        return Err(GpuError::Limits);
    }
    Ok(Some(Job {
        source: JobSource::Image(image.image.id),
        dispatch,
        words: [
            extent.width(),
            extent.height(),
            l as u32,
            t as u32,
            width,
            height,
            (l - x) as u32,
            (t - y) as u32,
            rect.x,
            rect.y,
            rect.extent.width(),
            rect.extent.height(),
            scaled.width(),
            scaled.height(),
            turn,
            u32::from(sampling == ImageSampling::Linear),
            u32::from(tint[0]),
            u32::from(tint[1]),
            u32::from(tint[2]),
            u32::from(image.layer.opacity),
            0,
            255,
            0,
            0,
        ],
    }))
}
fn text_job(
    layer: &Layer,
    key: GlyphKey,
    mask: Extent,
    canvas: Extent,
    limits: &wgpu::Limits,
) -> Result<Option<Job>, GpuError> {
    let Content::Text { color, .. } = layer.content else {
        unreachable!()
    };
    let x = i64::from(layer.x);
    let y = i64::from(layer.y);
    let l = x.max(0);
    let t = y.max(0);
    let r = (x + i64::from(mask.width())).min(i64::from(canvas.width()));
    let b = (y + i64::from(mask.height())).min(i64::from(canvas.height()));
    if l >= r || t >= b {
        return Ok(None);
    }
    check_extent(mask, limits)?;
    let width = (r - l) as u32;
    let height = (b - t) as u32;
    let dispatch = [groups(width), groups(height)];
    if dispatch
        .iter()
        .any(|&n| n > limits.max_compute_workgroups_per_dimension)
    {
        return Err(GpuError::Limits);
    }
    Ok(Some(Job {
        source: JobSource::Glyph(key),
        dispatch,
        words: [
            canvas.width(),
            canvas.height(),
            l as u32,
            t as u32,
            width,
            height,
            (l - x) as u32,
            (t - y) as u32,
            0,
            0,
            mask.width(),
            mask.height(),
            mask.width(),
            mask.height(),
            0,
            0,
            u32::from(color[0]),
            u32::from(color[1]),
            u32::from(color[2]),
            u32::from(layer.opacity),
            1,
            u32::from(color[3]),
            0,
            0,
        ],
    }))
}
impl NativeRenderer {
    pub async fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        budget: GpuBudget,
    ) -> Result<Self, GpuError> {
        Self::new_with_parameter_reserve(device, queue, budget, 0).await
    }
    /// Optional host-selected per-slot visible draw capacity. Includes one
    /// additional output pass; memory is charged to the normal work grant.
    /// Default constructor grows parameter buffers only when needed.
    pub async fn new_with_parameter_reserve(
        device: wgpu::Device,
        queue: wgpu::Queue,
        budget: GpuBudget,
        parameter_jobs: usize,
    ) -> Result<Self, GpuError> {
        if budget.slots == 0 || parameter_jobs > budget.layers {
            return Err(GpuError::Budget);
        }
        let limits = device.limits();
        if limits.max_compute_invocations_per_workgroup < TILE * TILE
            || limits.max_compute_workgroup_size_x < TILE
            || limits.max_compute_workgroup_size_y < TILE
            || limits.max_uniform_buffer_binding_size < u32::try_from(PARAM_BYTES).unwrap()
        {
            return Err(GpuError::Limits);
        }
        let alignment = u64::from(limits.min_uniform_buffer_offset_alignment.max(1));
        let stride = PARAM_BYTES.div_ceil(alignment) * alignment;
        let reserved_param_bytes = if parameter_jobs == 0 {
            0
        } else {
            stride
                .checked_mul(
                    u64::try_from(parameter_jobs)
                        .map_err(|_| GpuError::Budget)?
                        .checked_add(1)
                        .ok_or(GpuError::Budget)?,
                )
                .ok_or(GpuError::Budget)?
        };
        if reserved_param_bytes > limits.max_buffer_size {
            return Err(GpuError::Limits);
        }
        if usize::try_from(reserved_param_bytes)
            .ok()
            .and_then(|n| n.checked_mul(budget.slots))
            .is_none_or(|n| n > budget.work_bytes)
        {
            return Err(GpuError::Budget);
        }
        push_scopes(&device);
        let paint = create_pipeline(&device, "wallpaper native source-over", PAINT);
        let finish = create_pipeline(&device, "wallpaper native RGBA output", FINISH);
        let particle = create_pipeline(&device, "wallpaper native solid particle", PARTICLE);
        let bc_paint = create_pipeline(&device, "wallpaper native BC source-over", BC_PAINT);
        pop_scopes(&device).await?;
        Ok(Self {
            device,
            queue,
            budget,
            paint,
            finish,
            particle,
            bc_paint,
            identity: None,
            sources: HashMap::new(),
            glyphs: HashMap::new(),
            font_revision: None,
            slots: Vec::new(),
            extent: None,
            next: 0,
            stride,
            reserved_param_bytes,
            stats: GpuStats::default(),
            closed: false,
        })
    }
    fn wait_slot(&mut self, index: usize) {
        if let Some(submission) = self.slots[index].submission.take() {
            let _ = self
                .device
                .poll(wgpu::Maintain::WaitForSubmissionIndex(submission));
            self.stats.slot_waits = self.stats.slot_waits.saturating_add(1);
        }
    }
    fn wait_all(&mut self) {
        for index in 0..self.slots.len() {
            self.wait_slot(index);
        }
    }
    #[cfg(all(feature = "scene-json", feature = "scene-script"))]
    pub(crate) fn retire_scene_resources(&mut self) {
        self.wait_all();
        self.sources.clear();
        self.glyphs.clear();
        self.font_revision = None;
        self.identity = None;
        self.stats.retained_source_bytes = 0;
        self.stats.retained_glyph_entries = 0;
        self.stats.retained_glyph_bytes = 0;
        self.stats.retained_glyph_key_bytes = 0;
    }
    pub fn close(&mut self) {
        if !self.closed {
            self.wait_all();
            self.slots.clear();
            self.sources.clear();
            self.glyphs.clear();
            self.font_revision = None;
            self.stats.retained_glyph_entries = 0;
            self.stats.retained_glyph_bytes = 0;
            self.stats.retained_glyph_key_bytes = 0;
            self.identity = None;
            self.extent = None;
            self.stats.retained_source_bytes = 0;
            self.stats.borrowed_bc_bytes = 0;
            self.stats.borrowed_bc_textures = 0;
            self.stats.retained_work_bytes = 0;
            self.closed = true;
        }
    }
    pub fn stats(&self) -> GpuStats {
        self.stats
    }
    pub async fn render<'a>(
        &'a mut self,
        plan: &SceneRenderPlan<'_>,
    ) -> Result<GpuFrame<'a>, GpuError> {
        self.render_impl(plan, None, None, &[]).await
    }
    /// Explicit text-capable native path. Host supplies glyph masks, not author
    /// font files or code. Font revision invalidates exact text cache keys.
    pub async fn render_with_text<'a>(
        &'a mut self,
        plan: &SceneRenderPlan<'_>,
        rasterizer: &mut impl TextRasterizer,
        font_revision: u64,
        budget: GpuTextBudget,
    ) -> Result<GpuFrame<'a>, GpuError> {
        self.render_impl(
            plan,
            Some(TextInput {
                rasterizer,
                revision: font_revision,
                budget,
            }),
            None,
            &[],
        )
        .await
    }
    /// Draw topmost typed solid particles; no sprite texture or pixel uploads.
    pub async fn render_with_particles<'a>(
        &'a mut self,
        plan: &SceneRenderPlan<'_>,
        overlay: GpuParticleOverlay<'_>,
    ) -> Result<GpuFrame<'a>, GpuError> {
        self.render_impl(plan, None, Some(ParticleOverlay::Solid(overlay)), &[])
            .await
    }
    /// Draw text/image scene and an explicitly admitted topmost particle sample.
    pub async fn render_with_text_and_particles<'a>(
        &'a mut self,
        plan: &SceneRenderPlan<'_>,
        rasterizer: &mut impl TextRasterizer,
        font_revision: u64,
        budget: GpuTextBudget,
        overlay: GpuParticleOverlay<'_>,
    ) -> Result<GpuFrame<'a>, GpuError> {
        self.render_impl(
            plan,
            Some(TextInput {
                rasterizer,
                revision: font_revision,
                budget,
            }),
            Some(ParticleOverlay::Solid(overlay)),
            &[],
        )
        .await
    }
    /// Draw an immutable same-scene authored solid/textured particle sample.
    /// Uses the existing exact integer image pipeline and owner-scoped texture
    /// residency. No CPU frame copy or per-particle pixel upload.
    pub async fn render_with_particle_sprites<'a>(
        &'a mut self,
        plan: &SceneRenderPlan<'_>,
        frame: &ParticleSpriteFrame<'_>,
        live_particles: usize,
    ) -> Result<GpuFrame<'a>, GpuError> {
        self.render_impl(
            plan,
            None,
            Some(ParticleOverlay::Sprites {
                frame,
                live_particles,
            }),
            &[],
        )
        .await
    }
    pub async fn render_with_text_and_particle_sprites<'a>(
        &'a mut self,
        plan: &SceneRenderPlan<'_>,
        rasterizer: &mut impl TextRasterizer,
        font_revision: u64,
        budget: GpuTextBudget,
        frame: &ParticleSpriteFrame<'_>,
        live_particles: usize,
    ) -> Result<GpuFrame<'a>, GpuError> {
        self.render_impl(
            plan,
            Some(TextInput {
                rasterizer,
                revision: font_revision,
                budget,
            }),
            Some(ParticleOverlay::Sprites {
                frame,
                live_particles,
            }),
            &[],
        )
        .await
    }
    /// Append ordered native BC mip layers to the existing image scene. A
    /// borrowed immutable same-device texture is sampled directly, without
    /// uploading or manufacturing an expanded CPU ImageResource.
    pub async fn render_with_bc_layers<'a>(
        &'a mut self,
        plan: &SceneRenderPlan<'_>,
        layers: &[GpuBcLayer<'_>],
    ) -> Result<GpuFrame<'a>, GpuError> {
        self.render_impl(plan, None, None, layers).await
    }
    async fn render_impl<'a>(
        &'a mut self,
        plan: &SceneRenderPlan<'_>,
        mut text: Option<TextInput<'_>>,
        overlay: Option<ParticleOverlay<'_>>,
        bc_layers: &[GpuBcLayer<'_>],
    ) -> Result<GpuFrame<'a>, GpuError> {
        if self.closed {
            return Err(GpuError::Closed);
        }
        let extent = plan.extent();
        if let Some(overlay) = &overlay {
            let (len, grant) = overlay.len_and_grant();
            if len > grant || len > self.budget.layers {
                return Err(GpuError::Budget);
            }
            if let ParticleOverlay::Sprites { frame, .. } = overlay
                && (frame.identity() != plan.identity() || frame.extent() != extent)
            {
                return Err(GpuError::ForeignTexture);
            }
        }
        let limits = self.device.limits();
        check_extent(extent, &limits)?;
        let bytes = extent.byte_len();
        if bytes as u64 > limits.max_buffer_size
            || bytes as u64 > u64::from(limits.max_storage_buffer_binding_size)
            || groups(extent.width()) > limits.max_compute_workgroups_per_dimension
            || groups(extent.height()) > limits.max_compute_workgroups_per_dimension
        {
            return Err(GpuError::Limits);
        }
        let new_owner = self.identity.as_ref() != Some(&plan.identity());
        let mut jobs = Vec::new();
        let mut images = BTreeMap::new();
        let mut seen_layers = 0usize;
        let mut visits = 0u128;
        let backdrop = plan.clear_color();
        let backdrop_visits = if let Some([r, g, b]) = backdrop {
            let pixels = u128::from(extent.width()) * u128::from(extent.height());
            if pixels > self.budget.pixel_blends {
                return Err(GpuError::Budget);
            }
            let dispatch = [groups(extent.width()), groups(extent.height())];
            if dispatch
                .iter()
                .any(|&v| v > limits.max_compute_workgroups_per_dimension)
            {
                return Err(GpuError::Limits);
            }
            let mut words = [0; 24];
            words[..12].copy_from_slice(&[
                extent.width(),
                extent.height(),
                0,
                0,
                extent.width(),
                extent.height(),
                0,
                0,
                u32::from(r),
                u32::from(g),
                u32::from(b),
                255,
            ]);
            jobs.try_reserve(1).map_err(|_| GpuError::Allocation)?;
            jobs.push(Job {
                source: JobSource::Background,
                words,
                dispatch,
            });
            visits = pixels;
            pixels
        } else {
            0
        };
        let mut source_bytes = if new_owner {
            0
        } else {
            self.stats.retained_source_bytes
        };
        let revision = text.as_ref().map(|t| t.revision);
        let valid_glyph_cache = !new_owner && revision.is_some() && self.font_revision == revision;
        let mut pending = BTreeMap::<GlyphKey, Option<TextMask>>::new();
        let mut needed = BTreeSet::<GlyphKey>::new();
        let mut frame_key = 0usize;
        let mut staged_bytes = 0usize;
        let mut rasters = 0u64;
        let mut hits = 0u64;
        for item in plan.items() {
            seen_layers = seen_layers.checked_add(1).ok_or(GpuError::Budget)?;
            if seen_layers > self.budget.layers {
                return Err(GpuError::Budget);
            }
            let job = match item {
                RenderItem::Image(image) => {
                    let job = plan_job(image, extent, &limits)?;
                    if job.is_some()
                        && (new_owner || !self.sources.contains_key(&image.image.id))
                        && !images.contains_key(&image.image.id)
                    {
                        source_bytes = source_bytes
                            .checked_add(image.image.extent.byte_len())
                            .ok_or(GpuError::Budget)?;
                        if source_bytes > self.budget.source_bytes {
                            return Err(GpuError::Budget);
                        }
                        images.insert(image.image.id, image.image);
                    }
                    job
                }
                RenderItem::Text(layer) => {
                    let Some(input) = text.as_mut() else {
                        return Err(GpuError::UnsupportedText);
                    };
                    let Content::Text {
                        font,
                        size_px,
                        text,
                        ..
                    } = &layer.content
                    else {
                        unreachable!()
                    };
                    frame_key = frame_key.checked_add(text.len()).ok_or(GpuError::Budget)?;
                    if frame_key > input.budget.frame_key_bytes {
                        return Err(GpuError::Budget);
                    }
                    let mut owned = String::new();
                    owned
                        .try_reserve_exact(text.len())
                        .map_err(|_| GpuError::Allocation)?;
                    owned.push_str(text);
                    let key = GlyphKey {
                        font: *font,
                        size: *size_px,
                        text: owned,
                    };
                    let mask_extent =
                        if let Some(source) = self.glyphs.get(&key).filter(|_| valid_glyph_cache) {
                            hits = hits.saturating_add(1);
                            source.extent
                        } else if let Some(mask) = pending.get(&key) {
                            hits = hits.saturating_add(1);
                            mask.as_ref().map(|m| m.extent)
                        } else {
                            if pending.len() >= input.budget.entries {
                                return Err(GpuError::Budget);
                            }
                            let mask = input
                                .rasterizer
                                .rasterize(*font, *size_px, text)
                                .map_err(GpuError::Raster)?;
                            rasters = rasters.saturating_add(1);
                            if let Some(mask) = &mask {
                                if mask.coverage.len() != mask.extent.byte_len() / 4 {
                                    return Err(GpuError::Raster(SceneError::InvalidPixelLength));
                                }
                                check_extent(mask.extent, &limits)?;
                                if mask.coverage.len() > input.budget.coverage_bytes {
                                    return Err(GpuError::Budget);
                                }
                            }
                            staged_bytes = staged_bytes
                                .checked_add(mask.as_ref().map_or(0, |m| m.coverage.len()))
                                .ok_or(GpuError::Budget)?;
                            if staged_bytes > input.budget.coverage_bytes
                                || source_bytes
                                    .checked_add(staged_bytes)
                                    .is_none_or(|n| n > self.budget.source_bytes)
                            {
                                return Err(GpuError::Budget);
                            }
                            let size = mask.as_ref().map(|m| m.extent);
                            pending.insert(key.clone(), mask);
                            size
                        };
                    needed.insert(key.clone());
                    match mask_extent {
                        None => None,
                        Some(mask) => text_job(layer, key, mask, extent, &limits)?,
                    }
                }
            };
            if let Some(job) = job {
                visits = visits
                    .checked_add(u128::from(job.words[4]) * u128::from(job.words[5]))
                    .ok_or(GpuError::Budget)?;
                if visits > self.budget.pixel_blends {
                    return Err(GpuError::Budget);
                }
                jobs.try_reserve(1).map_err(|_| GpuError::Allocation)?;
                jobs.push(job);
            }
        }
        let mut bc_visits = 0u128;
        let mut bc_dispatches = 0u64;
        let mut bc_seen = BTreeSet::new();
        let mut bc_bytes = 0usize;
        seen_layers = seen_layers
            .checked_add(bc_layers.len())
            .ok_or(GpuError::Budget)?;
        if seen_layers > self.budget.layers {
            return Err(GpuError::Budget);
        }
        for (i, layer) in bc_layers.iter().enumerate() {
            if !layer.texture.same_owner(&self.device, &self.queue) {
                return Err(GpuError::ForeignTexture);
            }
            let mip = layer
                .texture
                .logical_extent(layer.mip_level)
                .ok_or(GpuError::InvalidMip)?;
            if bc_seen.insert(std::ptr::from_ref(layer.texture).addr()) {
                bc_bytes = bc_bytes
                    .checked_add(layer.texture.uploaded_block_bytes())
                    .ok_or(GpuError::Budget)?;
            }
            let x = i64::from(layer.x);
            let y = i64::from(layer.y);
            let l = x.max(0);
            let t = y.max(0);
            let r = (x + i64::from(mip.width())).min(i64::from(extent.width()));
            let b = (y + i64::from(mip.height())).min(i64::from(extent.height()));
            if l >= r || t >= b || layer.opacity == 0 {
                continue;
            }
            let w = (r - l) as u32;
            let h = (b - t) as u32;
            let dispatch = [groups(w), groups(h)];
            if dispatch
                .iter()
                .any(|&v| v > limits.max_compute_workgroups_per_dimension)
            {
                return Err(GpuError::Limits);
            }
            let pixels = u128::from(w) * u128::from(h);
            visits = visits.checked_add(pixels).ok_or(GpuError::Budget)?;
            if visits > self.budget.pixel_blends {
                return Err(GpuError::Budget);
            }
            bc_visits = bc_visits.checked_add(pixels).ok_or(GpuError::Budget)?;
            bc_dispatches = bc_dispatches.saturating_add(1);
            let mut words = [0; 24];
            words[..12].copy_from_slice(&[
                extent.width(),
                extent.height(),
                l as u32,
                t as u32,
                w,
                h,
                (l - x) as u32,
                (t - y) as u32,
                layer.mip_level,
                u32::from(layer.opacity),
                0,
                0,
            ]);
            jobs.try_reserve(1).map_err(|_| GpuError::Allocation)?;
            jobs.push(Job {
                source: JobSource::Bc(i),
                words,
                dispatch,
            });
        }
        source_bytes = source_bytes.checked_add(bc_bytes).ok_or(GpuError::Budget)?;
        if source_bytes > self.budget.source_bytes {
            return Err(GpuError::Budget);
        }
        let mut particle_visits = 0u128;
        let mut particle_dispatches = 0u64;
        if let Some(overlay) = &overlay {
            let (count, grant) = overlay.len_and_grant();
            if count > grant
                || seen_layers
                    .checked_add(count)
                    .is_none_or(|n| n > self.budget.layers)
            {
                return Err(GpuError::Budget);
            }
            for i in 0..count {
                let (p, sprite) = overlay.item(i);
                if p.size_px == 0 || !p.center.iter().all(|v| v.is_finite()) {
                    return Err(GpuError::Particle(ParticleError::InvalidParticle));
                }
                if sprite.is_some() && Extent::new(p.size_px, p.size_px).is_err() {
                    return Err(GpuError::Particle(ParticleError::InvalidParticle));
                }
                let Some([l, t, r, b]) = rectangle(p, extent) else {
                    continue;
                };
                let w = r - l;
                let h = b - t;
                let dispatch = [groups(w), groups(h)];
                if dispatch
                    .iter()
                    .any(|&v| v > limits.max_compute_workgroups_per_dimension)
                {
                    return Err(GpuError::Limits);
                }
                let pixels = u128::from(w) * u128::from(h);
                visits = visits.checked_add(pixels).ok_or(GpuError::Budget)?;
                if visits > self.budget.pixel_blends {
                    return Err(GpuError::Budget);
                }
                particle_visits = particle_visits
                    .checked_add(pixels)
                    .ok_or(GpuError::Budget)?;
                particle_dispatches = particle_dispatches.saturating_add(1);
                let mut words = [0; 24];
                words[..8].copy_from_slice(&[extent.width(), extent.height(), l, t, w, h, 0, 0]);
                let source = if let Some(sprite) = sprite {
                    let image = sprite.image;
                    check_extent(image.extent, &limits)?;
                    if image.extent.width().checked_mul(4).is_none() {
                        return Err(GpuError::Limits);
                    }
                    let side = u64::from(p.size_px) * 2;
                    if (image.extent.width() != p.size_px || image.extent.height() != p.size_px)
                        && (side > u64::from(u32::MAX)
                            || (side - 1) * u64::from(image.extent.width()) > u64::from(u32::MAX)
                            || (side - 1) * u64::from(image.extent.height()) > u64::from(u32::MAX)
                            || sprite.sampling == ImageSampling::Linear
                                && side
                                    .checked_mul(side)
                                    .is_none_or(|n| n > u64::from(u32::MAX)))
                    {
                        return Err(GpuError::UnsupportedGeometry);
                    }
                    let [x, y] = clipped_local_origin(p, l, t);
                    words[6..24].copy_from_slice(&[
                        x,
                        y,
                        0,
                        0,
                        image.extent.width(),
                        image.extent.height(),
                        p.size_px,
                        p.size_px,
                        0,
                        u32::from(sprite.sampling == ImageSampling::Linear),
                        u32::from(p.color[0]),
                        u32::from(p.color[1]),
                        u32::from(p.color[2]),
                        u32::from(p.color[3]),
                        0,
                        255,
                        0,
                        0,
                    ]);
                    if (new_owner || !self.sources.contains_key(&image.id))
                        && !images.contains_key(&image.id)
                    {
                        source_bytes = source_bytes
                            .checked_add(image.extent.byte_len())
                            .ok_or(GpuError::Budget)?;
                        if source_bytes > self.budget.source_bytes {
                            return Err(GpuError::Budget);
                        }
                        images.insert(image.id, image);
                    }
                    JobSource::Image(image.id)
                } else {
                    for (i, c) in p.color.iter().enumerate() {
                        words[8 + i] = u32::from(*c);
                    }
                    JobSource::Particle
                };
                jobs.try_reserve(1).map_err(|_| GpuError::Allocation)?;
                jobs.push(Job {
                    source,
                    words,
                    dispatch,
                });
            }
        }
        let mut evict_all = !valid_glyph_cache && !self.glyphs.is_empty();
        let mut evict_unused = false;
        if let Some(input) = &text {
            let mut required_bytes = 0usize;
            let mut required_keys = 0usize;
            for key in &needed {
                required_keys = required_keys
                    .checked_add(key.text.len())
                    .ok_or(GpuError::Budget)?;
                let bytes = if let Some(mask) = pending.get(key) {
                    mask.as_ref().map_or(0, |m| m.coverage.len())
                } else {
                    self.glyphs[key].bytes
                };
                required_bytes = required_bytes.checked_add(bytes).ok_or(GpuError::Budget)?;
            }
            if needed.len() > input.budget.entries
                || required_keys > input.budget.key_bytes
                || required_bytes > input.budget.coverage_bytes
                || source_bytes
                    .checked_add(required_bytes)
                    .is_none_or(|n| n > self.budget.source_bytes)
            {
                return Err(GpuError::Budget);
            }
            if valid_glyph_cache {
                let mut all_bytes = required_bytes;
                let mut all_keys = required_keys;
                let mut all_count = needed.len();
                for (key, value) in &self.glyphs {
                    if !needed.contains(key) {
                        all_bytes = all_bytes.checked_add(value.bytes).ok_or(GpuError::Budget)?;
                        all_keys = all_keys
                            .checked_add(key.text.len())
                            .ok_or(GpuError::Budget)?;
                        all_count = all_count.checked_add(1).ok_or(GpuError::Budget)?;
                    }
                }
                evict_unused = all_count > input.budget.entries
                    || all_keys > input.budget.key_bytes
                    || all_bytes > input.budget.coverage_bytes
                    || source_bytes
                        .checked_add(all_bytes)
                        .is_none_or(|n| n > self.budget.source_bytes);
            }
        } else {
            evict_all = !self.glyphs.is_empty();
        }
        let param_bytes = self
            .stride
            .checked_mul(
                u64::try_from(jobs.len())
                    .map_err(|_| GpuError::Budget)?
                    .checked_add(1)
                    .ok_or(GpuError::Budget)?,
            )
            .ok_or(GpuError::Budget)?;
        if param_bytes > limits.max_buffer_size {
            return Err(GpuError::Limits);
        }
        let param_len = usize::try_from(param_bytes).map_err(|_| GpuError::Budget)?;
        let allocated_param_bytes = param_bytes.max(self.reserved_param_bytes);
        let allocated_param_len =
            usize::try_from(allocated_param_bytes).map_err(|_| GpuError::Budget)?;
        let new_extent = self.extent != Some(extent);
        let frame_bytes = bytes
            .checked_mul(2)
            .and_then(|n| n.checked_mul(self.budget.slots))
            .ok_or(GpuError::Budget)?;
        // If a larger parameter buffer is needed, charge worst-case slots at
        // that capacity; actual retained bytes below are reported separately.
        let max_params = if new_extent {
            allocated_param_len
        } else {
            self.slots
                .iter()
                .map(|s| s.param_bytes as usize)
                .max()
                .unwrap_or(0)
                .max(allocated_param_len)
        };
        if frame_bytes
            .checked_add(
                max_params
                    .checked_mul(self.budget.slots)
                    .ok_or(GpuError::Budget)?,
            )
            .is_none_or(|n| n > self.budget.work_bytes)
        {
            return Err(GpuError::Budget);
        }
        let mut params = Vec::new();
        params
            .try_reserve_exact(param_len)
            .map_err(|_| GpuError::Allocation)?;
        params.resize(param_len, 0);
        let write = |params: &mut [u8], index: usize, words: &[u32]| {
            let offset = index * self.stride as usize;
            for (i, word) in words.iter().enumerate() {
                params[offset + i * 4..offset + i * 4 + 4].copy_from_slice(&word.to_le_bytes());
            }
        };
        for (i, job) in jobs.iter().enumerate() {
            write(&mut params, i, &job.words);
        }
        write(
            &mut params,
            jobs.len(),
            &[extent.width(), extent.height(), 0, 0],
        );
        if new_extent {
            self.slots
                .try_reserve_exact(self.budget.slots.saturating_sub(self.slots.len()))
                .map_err(|_| GpuError::Allocation)?;
        }
        self.glyphs
            .try_reserve(pending.len())
            .map_err(|_| GpuError::Allocation)?;
        self.sources
            .try_reserve(images.len())
            .map_err(|_| GpuError::Allocation)?;
        if new_owner || new_extent || evict_all || evict_unused {
            self.wait_all();
        }
        if new_owner {
            self.sources.clear();
            self.identity = Some(plan.identity());
        }
        let old_glyphs = self.glyphs.len();
        if evict_all {
            self.glyphs.clear();
        } else if evict_unused {
            self.glyphs.retain(|key, _| needed.contains(key));
        }
        self.stats.glyph_evictions = self
            .stats
            .glyph_evictions
            .saturating_add((old_glyphs - self.glyphs.len()) as u64);
        self.font_revision = revision;
        // All validation and logical budget checks happened before modifying live GPU state.
        push_scopes(&self.device);
        for (id, image) in images {
            let tex = texture(
                &self.device,
                "wallpaper immutable RGBA source",
                image.extent,
                wgpu::TextureFormat::Rgba8Uint,
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            );
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &image.pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(image.extent.width() * 4),
                    rows_per_image: Some(image.extent.height()),
                },
                gpu_extent(image.extent),
            );
            self.sources.insert(
                id,
                Source {
                    texture: tex,
                    extent: image.extent,
                },
            );
            self.stats.source_uploads = self.stats.source_uploads.saturating_add(1);
            self.stats.uploaded_source_bytes = self
                .stats
                .uploaded_source_bytes
                .saturating_add(image.extent.byte_len() as u128);
        }
        for (key, mask) in pending {
            let entry = match mask {
                None => GlyphSource {
                    texture: None,
                    extent: None,
                    bytes: 0,
                },
                Some(mask) => {
                    let tex = texture(
                        &self.device,
                        "wallpaper cached glyph coverage",
                        mask.extent,
                        wgpu::TextureFormat::R8Uint,
                        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    );
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &tex,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        &mask.coverage,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(mask.extent.width()),
                            rows_per_image: Some(mask.extent.height()),
                        },
                        gpu_extent(mask.extent),
                    );
                    self.stats.glyph_uploads = self.stats.glyph_uploads.saturating_add(1);
                    self.stats.uploaded_glyph_bytes = self
                        .stats
                        .uploaded_glyph_bytes
                        .saturating_add(mask.coverage.len() as u128);
                    GlyphSource {
                        texture: Some(tex),
                        extent: Some(mask.extent),
                        bytes: mask.coverage.len(),
                    }
                }
            };
            self.glyphs.insert(key, entry);
        }
        if new_extent {
            self.slots.clear();
            self.next = 0;
            self.extent = Some(extent);
            for _ in 0..self.budget.slots {
                let packed = buffer(
                    &self.device,
                    "wallpaper packed blend target",
                    bytes as u64,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                );
                let output = texture(
                    &self.device,
                    "wallpaper native output",
                    extent,
                    wgpu::TextureFormat::Rgba8Unorm,
                    wgpu::TextureUsages::STORAGE_BINDING
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_SRC,
                );
                let params = buffer(
                    &self.device,
                    "wallpaper layer params",
                    allocated_param_bytes,
                    wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                );
                self.slots.push(Slot {
                    packed,
                    output,
                    params,
                    param_bytes: allocated_param_bytes,
                    submission: None,
                });
                self.stats.frame_slot_allocations =
                    self.stats.frame_slot_allocations.saturating_add(1);
                self.stats.parameter_allocations =
                    self.stats.parameter_allocations.saturating_add(1);
            }
        }
        let index = self.next;
        self.next = (self.next + 1) % self.slots.len();
        self.wait_slot(index);
        let slot = &mut self.slots[index];
        if slot.param_bytes < allocated_param_bytes {
            slot.params = buffer(
                &self.device,
                "wallpaper layer params",
                allocated_param_bytes,
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            );
            slot.param_bytes = allocated_param_bytes;
            self.stats.parameter_allocations = self.stats.parameter_allocations.saturating_add(1);
        }
        self.queue.write_buffer(&slot.params, 0, &params);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("wallpaper native frame"),
            });
        if backdrop.is_none() {
            encoder.clear_buffer(&slot.packed, 0, None);
        }
        let paint_layout = self.paint.get_bind_group_layout(0);
        let particle_layout = self.particle.get_bind_group_layout(0);
        let bc_layout = self.bc_paint.get_bind_group_layout(0);
        for (i, job) in jobs.iter().enumerate() {
            if let JobSource::Bc(layer) = job.source {
                let view = bc_layers[layer]
                    .texture
                    .texture()
                    .create_view(&Default::default());
                let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("wallpaper native BC mip"),
                    layout: &bc_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: slot.packed.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &slot.params,
                                offset: self.stride * i as u64,
                                size: NonZeroU64::new(48),
                            }),
                        },
                    ],
                });
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("wallpaper ordered BC mip"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.bc_paint);
                pass.set_bind_group(0, &bind, &[]);
                pass.dispatch_workgroups(job.dispatch[0], job.dispatch[1], 1);
                continue;
            }
            if matches!(job.source, JobSource::Particle | JobSource::Background) {
                let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("wallpaper native solid particle"),
                    layout: &particle_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: slot.packed.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &slot.params,
                                offset: self.stride * i as u64,
                                size: NonZeroU64::new(48),
                            }),
                        },
                    ],
                });
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("wallpaper ordered solid particle"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.particle);
                pass.set_bind_group(0, &bind, &[]);
                pass.dispatch_workgroups(job.dispatch[0], job.dispatch[1], 1);
                continue;
            }
            let source = match &job.source {
                JobSource::Particle | JobSource::Background | JobSource::Bc(_) => unreachable!(),
                JobSource::Image(id) => &self.sources[id].texture,
                JobSource::Glyph(key) => self.glyphs[key]
                    .texture
                    .as_ref()
                    .expect("admitted nonempty mask"),
            };
            let view = source.create_view(&wgpu::TextureViewDescriptor::default());
            let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("wallpaper native image"),
                layout: &paint_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: slot.packed.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &slot.params,
                            offset: self.stride * i as u64,
                            size: NonZeroU64::new(PARAM_BYTES),
                        }),
                    },
                ],
            });
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("wallpaper source-over"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.paint);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(job.dispatch[0], job.dispatch[1], 1);
        }
        let output = slot
            .output
            .create_view(&wgpu::TextureViewDescriptor::default());
        let finish_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("wallpaper native present"),
            layout: &self.finish.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: slot.packed.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&output),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &slot.params,
                        offset: self.stride * jobs.len() as u64,
                        size: NonZeroU64::new(16),
                    }),
                },
            ],
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("wallpaper RGBA output"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.finish);
            pass.set_bind_group(0, &finish_bind, &[]);
            pass.dispatch_workgroups(groups(extent.width()), groups(extent.height()), 1);
        }
        slot.submission = Some(self.queue.submit([encoder.finish()]));
        if let Err(error) = pop_scopes(&self.device).await {
            self.close();
            return Err(error);
        }
        self.stats.bc_dispatches = self.stats.bc_dispatches.saturating_add(bc_dispatches);
        self.stats.bc_pixel_visits = self.stats.bc_pixel_visits.saturating_add(bc_visits);
        self.stats.borrowed_bc_bytes = bc_bytes;
        self.stats.borrowed_bc_textures = bc_seen.len();
        self.stats.particle_dispatches = self
            .stats
            .particle_dispatches
            .saturating_add(particle_dispatches);
        self.stats.particle_pixel_visits = self
            .stats
            .particle_pixel_visits
            .saturating_add(particle_visits);
        self.stats.glyph_rasterizations = self.stats.glyph_rasterizations.saturating_add(rasters);
        self.stats.glyph_cache_hits = self.stats.glyph_cache_hits.saturating_add(hits);
        self.stats.retained_glyph_entries = self.glyphs.len();
        self.stats.retained_glyph_bytes = self.glyphs.values().map(|g| g.bytes).sum();
        self.stats.retained_glyph_key_bytes = self.glyphs.keys().map(|g| g.text.len()).sum();
        self.stats.submitted_frames = self.stats.submitted_frames.saturating_add(1);
        self.stats.layer_dispatches = self
            .stats
            .layer_dispatches
            .saturating_add(jobs.len() as u64 - u64::from(backdrop.is_some()));
        self.stats.backdrop_dispatches = self
            .stats
            .backdrop_dispatches
            .saturating_add(u64::from(backdrop.is_some()));
        self.stats.backdrop_pixel_visits = self
            .stats
            .backdrop_pixel_visits
            .saturating_add(backdrop_visits);
        self.stats.visited_pixels = self.stats.visited_pixels.saturating_add(visits);
        self.stats.retained_source_bytes = self.sources.values().map(|s| s.extent.byte_len()).sum();
        self.stats.retained_work_bytes = frame_bytes
            + self
                .slots
                .iter()
                .map(|s| s.param_bytes as usize)
                .sum::<usize>();
        Ok(GpuFrame {
            texture: &self.slots[index].output,
            extent,
            device: &self.device,
            queue: &self.queue,
            submission: self.slots[index]
                .submission
                .as_ref()
                .expect("accepted GPU frame")
                .clone(),
            source: self
                .identity
                .as_ref()
                .expect("accepted scene identity")
                .clone(),
        })
    }
}
