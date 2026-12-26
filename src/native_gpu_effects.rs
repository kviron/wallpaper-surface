//! Native shared typed effect DAG. Original integer shader, no authored code/readback.
use super::{
    GpuError, GpuFrame, buffer, check_extent, create_pipeline, groups, pop_scopes, push_scopes,
    texture,
};
use crate::{
    Extent,
    effects::{EffectPlan, Kind, Read},
};
use std::num::NonZeroU64;
const SHADER: &str = include_str!("native_gpu_effects.wgsl");
const BLUR_H: &str = include_str!("native_gpu_blur_h.wgsl");
const BLUR_V: &str = include_str!("native_gpu_blur_v.wgsl");
const PARAM_SIZE: u64 = 32;
#[derive(Clone, Copy, Debug)]
pub struct GpuEffectBudget {
    pub work_bytes: usize,
    pub passes: usize,
    pub pixel_visits: u128,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuEffectStats {
    pub frames: u64,
    pub passes: u64,
    pub pixel_visits: u128,
    pub blur_dispatches: u64,
    pub blur_scratch_allocations: u64,
    pub retained_blur_scratch_bytes: usize,
    pub target_allocations: u64,
    pub parameter_allocations: u64,
    pub submission_waits: u64,
    pub identity_frames: u64,
    pub retained_targets: usize,
    pub retained_work_bytes: usize,
}
#[derive(Debug)]
pub enum GpuEffectError {
    ForeignSource,
    Closed,
    Budget,
    Limits,
    Allocation,
    Device(GpuError),
}
impl std::fmt::Display for GpuEffectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for GpuEffectError {}

/// One reusable live target pool, same-device/queue native consumer. The host
/// submits consumption of borrowed output before release/reuse. No CPU readback.
pub struct NativeEffectExecutor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    blur_h: wgpu::ComputePipeline,
    blur_v: wgpu::ComputePipeline,
    scratch: Option<wgpu::Buffer>,
    extent: Option<Extent>,
    targets: Vec<wgpu::Texture>,
    params: Option<(wgpu::Buffer, u64)>,
    stride: u64,
    submission: Option<wgpu::SubmissionIndex>,
    stats: GpuEffectStats,
    closed: bool,
}
impl NativeEffectExecutor {
    pub async fn new(device: wgpu::Device, queue: wgpu::Queue) -> Result<Self, GpuEffectError> {
        let limits = device.limits();
        if limits.max_compute_invocations_per_workgroup < 64
            || limits.max_compute_workgroup_size_x < 8
            || limits.max_compute_workgroup_size_y < 8
            || u64::from(limits.max_uniform_buffer_binding_size) < PARAM_SIZE
        {
            return Err(GpuEffectError::Limits);
        }
        let alignment = u64::from(limits.min_uniform_buffer_offset_alignment.max(1));
        let stride = PARAM_SIZE.div_ceil(alignment) * alignment;
        push_scopes(&device);
        let pipeline = create_pipeline(&device, "wallpaper typed native effects", SHADER);
        let blur_h = create_pipeline(&device, "wallpaper rolling horizontal blur", BLUR_H);
        let blur_v = create_pipeline(&device, "wallpaper rolling vertical blur", BLUR_V);
        pop_scopes(&device).await.map_err(GpuEffectError::Device)?;
        Ok(Self {
            device,
            queue,
            pipeline,
            blur_h,
            blur_v,
            scratch: None,
            extent: None,
            targets: Vec::new(),
            params: None,
            stride,
            submission: None,
            stats: GpuEffectStats::default(),
            closed: false,
        })
    }
    pub fn stats(&self) -> GpuEffectStats {
        self.stats
    }
    fn wait(&mut self) {
        if let Some(submission) = self.submission.take() {
            let _ = self
                .device
                .poll(wgpu::Maintain::WaitForSubmissionIndex(submission));
            self.stats.submission_waits = self.stats.submission_waits.saturating_add(1);
        }
    }
    pub fn close(&mut self) {
        if !self.closed {
            self.wait();
            self.targets.clear();
            self.params = None;
            self.scratch = None;
            self.extent = None;
            self.stats.retained_blur_scratch_bytes = 0;
            self.stats.retained_targets = 0;
            self.stats.retained_work_bytes = 0;
            self.closed = true;
        }
    }
    pub async fn run<'a>(
        &'a mut self,
        source: &'a GpuFrame<'_>,
        plan: &EffectPlan,
        budget: GpuEffectBudget,
    ) -> Result<GpuFrame<'a>, GpuEffectError> {
        if self.closed {
            return Err(GpuEffectError::Closed);
        }
        if source.device != &self.device || source.queue != &self.queue {
            return Err(GpuEffectError::ForeignSource);
        }
        let extent = source.extent;
        let limits = self.device.limits();
        check_extent(extent, &limits).map_err(|_| GpuEffectError::Limits)?;
        if source.texture.format() != wgpu::TextureFormat::Rgba8Unorm
            || source.texture.size() != super::gpu_extent(extent)
            || !source
                .texture
                .usage()
                .contains(wgpu::TextureUsages::TEXTURE_BINDING)
        {
            return Err(GpuEffectError::ForeignSource);
        }
        let dispatch = [groups(extent.width()), groups(extent.height())];
        if dispatch
            .iter()
            .any(|&v| v > limits.max_compute_workgroups_per_dimension)
        {
            return Err(GpuEffectError::Limits);
        }
        let passes = plan.passes.len();
        let count = plan.stats().peak_targets;
        let blur_count = plan
            .passes
            .iter()
            .filter(|p| matches!(p.kind, Kind::Blur(_)))
            .count();
        let visits = (extent.byte_len() as u128 / 4)
            .checked_mul(
                (passes as u128)
                    .checked_add(blur_count as u128)
                    .ok_or(GpuEffectError::Budget)?,
            )
            .ok_or(GpuEffectError::Budget)?;
        let scratch_bytes = if blur_count == 0 {
            0
        } else {
            // Horizontal weighted sum per channel must fit u32; vertical sums
            // use u64 pairs. Logical index/count fit u32, radius is clamped.
            if u64::from(extent.width()) * 65025 > u64::from(u32::MAX)
                || u64::from(extent.width()) * u64::from(extent.height()) > u64::from(u32::MAX)
                || extent.width() > u32::MAX / 2
                || extent.height() > u32::MAX / 2
            {
                return Err(GpuEffectError::Limits);
            }
            let n = extent
                .byte_len()
                .checked_mul(4)
                .ok_or(GpuEffectError::Budget)?;
            if n as u64 > limits.max_buffer_size
                || n as u64 > u64::from(limits.max_storage_buffer_binding_size)
            {
                return Err(GpuEffectError::Limits);
            }
            n
        };
        if passes > budget.passes || visits > budget.pixel_visits {
            return Err(GpuEffectError::Budget);
        }
        let param_bytes = self
            .stride
            .checked_mul(u64::try_from(passes).map_err(|_| GpuEffectError::Budget)?)
            .ok_or(GpuEffectError::Budget)?;
        if param_bytes > limits.max_buffer_size {
            return Err(GpuEffectError::Limits);
        }
        let minimum_params = usize::try_from(param_bytes).map_err(|_| GpuEffectError::Budget)?;
        let target_bytes = count
            .checked_mul(extent.byte_len())
            .ok_or(GpuEffectError::Budget)?;
        let target_and_scratch = target_bytes
            .checked_add(scratch_bytes)
            .ok_or(GpuEffectError::Budget)?;
        if target_and_scratch
            .checked_add(minimum_params)
            .is_none_or(|n| n > budget.work_bytes)
        {
            return Err(GpuEffectError::Budget);
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(minimum_params)
            .map_err(|_| GpuEffectError::Allocation)?;
        bytes.resize(minimum_params, 0);
        for (i, p) in plan.passes.iter().enumerate() {
            let (kind, arg, c, s) = match p.kind {
                Kind::Opacity(v) => (0, u32::from(v), 0, 0),
                Kind::Mix(v) => (1, u32::from(v), 0, 0),
                Kind::Grade(v) => {
                    let (b, c, s) = v.parameters();
                    (2, i32::from(b) as u32, u32::from(c), u32::from(s))
                }
                Kind::Blur(radius) => (3, radius, 0, 0),
            };
            let words = [extent.width(), extent.height(), kind, arg, c, s, 0, 0];
            for (j, w) in words.iter().enumerate() {
                let off = i * self.stride as usize + j * 4;
                bytes[off..off + 4].copy_from_slice(&w.to_le_bytes());
            }
        }
        if self.targets.len() < count {
            self.targets
                .try_reserve_exact(count - self.targets.len())
                .map_err(|_| GpuEffectError::Allocation)?;
        }
        self.wait();
        if self.extent != Some(extent) {
            self.targets.clear();
            self.scratch = None;
            self.extent = Some(extent);
        }
        self.targets.truncate(count);
        if scratch_bytes == 0 {
            self.scratch = None;
        }
        if self.params.as_ref().is_some_and(|(_, cap)| {
            *cap < param_bytes
                || target_and_scratch
                    .checked_add(*cap as usize)
                    .is_none_or(|n| n > budget.work_bytes)
                || passes == 0
        }) {
            self.params = None;
        }
        if passes == 0 {
            self.stats.frames = self.stats.frames.saturating_add(1);
            self.stats.identity_frames = self.stats.identity_frames.saturating_add(1);
            self.stats.retained_targets = 0;
            self.stats.retained_blur_scratch_bytes = 0;
            self.stats.retained_work_bytes = 0;
            return Ok(GpuFrame {
                texture: source.texture,
                extent,
                device: &self.device,
                queue: &self.queue,
                submission: source.submission.clone(),
                source: source.source.clone(),
            });
        }
        push_scopes(&self.device);
        while self.targets.len() < count {
            self.targets.push(texture(
                &self.device,
                "wallpaper reusable effect target",
                extent,
                wgpu::TextureFormat::Rgba8Unorm,
                wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
            ));
            self.stats.target_allocations = self.stats.target_allocations.saturating_add(1);
        }
        if self.params.is_none() {
            self.params = Some((
                buffer(
                    &self.device,
                    "wallpaper effect parameters",
                    param_bytes,
                    wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                ),
                param_bytes,
            ));
            self.stats.parameter_allocations = self.stats.parameter_allocations.saturating_add(1);
        }
        if scratch_bytes > 0 && self.scratch.is_none() {
            self.scratch = Some(buffer(
                &self.device,
                "wallpaper reusable weighted blur scratch",
                scratch_bytes as u64,
                wgpu::BufferUsages::STORAGE,
            ));
            self.stats.blur_scratch_allocations =
                self.stats.blur_scratch_allocations.saturating_add(1);
        }
        let (params, capacity) = self.params.as_ref().expect("admitted params");
        self.queue.write_buffer(params, 0, &bytes);
        let read = |r| match r {
            Read::Source => source.texture,
            Read::Slot(i) => &self.targets[i],
        };
        let layout = self.pipeline.get_bind_group_layout(0);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        for (i, p) in plan.passes.iter().enumerate() {
            let a = read(p.a).create_view(&Default::default());
            if matches!(p.kind, Kind::Blur(_)) {
                let scratch = self.scratch.as_ref().expect("admitted blur scratch");
                let params_resource = || {
                    wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: params,
                        offset: self.stride * i as u64,
                        size: NonZeroU64::new(PARAM_SIZE),
                    })
                };
                let h = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("wallpaper horizontal weighted blur"),
                    layout: &self.blur_h.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&a),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: scratch.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: params_resource(),
                        },
                    ],
                });
                let out = self.targets[p.target].create_view(&Default::default());
                let v = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("wallpaper vertical weighted blur"),
                    layout: &self.blur_v.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: scratch.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&out),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: params_resource(),
                        },
                    ],
                });
                {
                    let mut pass = encoder.begin_compute_pass(&Default::default());
                    pass.set_pipeline(&self.blur_h);
                    pass.set_bind_group(0, &h, &[]);
                    pass.dispatch_workgroups(groups(extent.height()), 1, 1);
                }
                {
                    let mut pass = encoder.begin_compute_pass(&Default::default());
                    pass.set_pipeline(&self.blur_v);
                    pass.set_bind_group(0, &v, &[]);
                    pass.dispatch_workgroups(groups(extent.width()), 1, 1);
                }
                continue;
            }
            let b = read(p.b.unwrap_or(p.a)).create_view(&Default::default());
            let out = self.targets[p.target].create_view(&Default::default());
            let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("wallpaper effect graph pass"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&a),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&b),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&out),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: params,
                            offset: self.stride * i as u64,
                            size: NonZeroU64::new(PARAM_SIZE),
                        }),
                    },
                ],
            });
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(dispatch[0], dispatch[1], 1);
        }
        let submission = self.queue.submit([encoder.finish()]);
        self.submission = Some(submission.clone());
        let retained_work_bytes = target_and_scratch + *capacity as usize;
        if let Err(e) = pop_scopes(&self.device).await {
            self.close();
            return Err(GpuEffectError::Device(e));
        }
        self.stats.frames = self.stats.frames.saturating_add(1);
        self.stats.passes = self.stats.passes.saturating_add(passes as u64);
        self.stats.pixel_visits = self.stats.pixel_visits.saturating_add(visits);
        self.stats.blur_dispatches = self
            .stats
            .blur_dispatches
            .saturating_add((blur_count as u64).saturating_mul(2));
        self.stats.retained_blur_scratch_bytes = scratch_bytes;
        self.stats.retained_targets = self.targets.len();
        self.stats.retained_work_bytes = retained_work_bytes;
        Ok(GpuFrame {
            texture: match plan.output {
                Read::Source => source.texture,
                Read::Slot(i) => &self.targets[i],
            },
            extent,
            device: &self.device,
            queue: &self.queue,
            submission,
            source: source.source.clone(),
        })
    }
}
impl Drop for NativeEffectExecutor {
    fn drop(&mut self) {
        self.close();
    }
}
