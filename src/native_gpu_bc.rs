//! Explicit raw BC native texture residency. No silent substitution for CPU scene resources.
use super::{GpuError, pop_scopes, push_scopes};
use crate::{
    Extent,
    texture::{StorageFormat, TextureFormat, TextureMipChain},
};
use wgpu;

#[derive(Clone, Copy, Debug)]
pub struct BcUploadBudget {
    pub mip_levels: usize,
    /// Total logical retained block payload, not measured physical GPU memory.
    pub block_bytes: usize,
}
#[derive(Debug)]
pub enum BcUploadError {
    UnsupportedDevice,
    UnsupportedFormat,
    UnsupportedStorage,
    UnalignedBase,
    Budget,
    Limits,
    Device(GpuError),
}
impl std::fmt::Display for BcUploadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for BcUploadError {}

/// Same-device immutable native BC texture, with explicit UNORM display-encoded
/// channels. The host chooses sampling/flags and exact fallback separately.
/// No authoritative expanded CPU RGBA copy or scene resource replacement.
pub struct NativeBcTexture {
    texture: wgpu::Texture,
    device: wgpu::Device,
    queue: wgpu::Queue,
    extent: Extent,
    format: TextureFormat,
    mip_levels: u32,
    uploaded_block_bytes: usize,
    submission: wgpu::SubmissionIndex,
}
impl NativeBcTexture {
    /// Upload only a validated raw canonical TEX mip chain. The supplied Device
    /// must have requested TEXTURE_COMPRESSION_BC, not merely adapter support.
    /// The caller owns its queue and serializes device error scope usage.
    pub async fn upload_display_encoded_unorm(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chain: &TextureMipChain<'_>,
        budget: BcUploadBudget,
    ) -> Result<Self, BcUploadError> {
        if !device
            .features()
            .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
        {
            return Err(BcUploadError::UnsupportedDevice);
        }
        let levels = chain.levels();
        if levels.is_empty() || levels.len() > budget.mip_levels {
            return Err(BcUploadError::Budget);
        }
        let format = levels[0].format();
        let (gpu_format, block_bytes) = match format {
            TextureFormat::Bc1 => (wgpu::TextureFormat::Bc1RgbaUnorm, 8usize),
            TextureFormat::Bc2 => (wgpu::TextureFormat::Bc2RgbaUnorm, 16usize),
            TextureFormat::Bc3 => (wgpu::TextureFormat::Bc3RgbaUnorm, 16usize),
            _ => return Err(BcUploadError::UnsupportedFormat),
        };
        let extent = levels[0].extent();
        if extent.width() & 3 != 0 || extent.height() & 3 != 0 {
            return Err(BcUploadError::UnalignedBase);
        }
        let limits = device.limits();
        if extent.width() > limits.max_texture_dimension_2d
            || extent.height() > limits.max_texture_dimension_2d
        {
            return Err(BcUploadError::Limits);
        }
        let mut bytes = 0usize;
        for level in levels {
            if level.storage() != StorageFormat::Raw {
                return Err(BcUploadError::UnsupportedStorage);
            }
            if level.format() != format {
                return Err(BcUploadError::UnsupportedFormat);
            }
            let e = level.extent();
            let len = (e.width().div_ceil(4) as usize)
                .checked_mul(e.height().div_ceil(4) as usize)
                .and_then(|n| n.checked_mul(block_bytes))
                .ok_or(BcUploadError::Budget)?;
            if len != level.encoded().len() {
                return Err(BcUploadError::Budget);
            }
            bytes = bytes.checked_add(len).ok_or(BcUploadError::Budget)?;
            if bytes > budget.block_bytes {
                return Err(BcUploadError::Budget);
            }
        }
        let mip_levels = u32::try_from(levels.len()).map_err(|_| BcUploadError::Limits)?;
        push_scopes(device);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("wallpaper native raw BC mips"),
            size: super::gpu_extent(extent),
            mip_level_count: mip_levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: gpu_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (i, level) in levels.iter().enumerate() {
            let e = level.extent();
            let x = e.width().div_ceil(4);
            let y = e.height().div_ceil(4);
            // wgpu validates compressed transfer against physical rounded block
            // extents; shader texture dimensions remain logical mip dimensions.
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: i as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                level.encoded(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(x * block_bytes as u32),
                    rows_per_image: Some(y),
                },
                wgpu::Extent3d {
                    width: x * 4,
                    height: y * 4,
                    depth_or_array_layers: 1,
                },
            );
        }
        let submission = queue.submit([]);
        pop_scopes(device).await.map_err(BcUploadError::Device)?;
        Ok(Self {
            texture,
            device: device.clone(),
            queue: queue.clone(),
            extent,
            format,
            mip_levels,
            uploaded_block_bytes: bytes,
            submission,
        })
    }
    pub(crate) fn same_owner(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        &self.device == device && &self.queue == queue
    }
    pub fn logical_extent(&self, mip: u32) -> Option<Extent> {
        (mip < self.mip_levels).then(|| {
            Extent::new(
                (self.extent.width() >> mip).max(1),
                (self.extent.height() >> mip).max(1),
            )
            .expect("validated mip extent")
        })
    }
    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }
    pub fn extent(&self) -> Extent {
        self.extent
    }
    pub fn format(&self) -> TextureFormat {
        self.format
    }
    pub fn mip_levels(&self) -> u32 {
        self.mip_levels
    }
    /// Exact submitted block bytes, no allocator/driver overhead.
    pub fn uploaded_block_bytes(&self) -> usize {
        self.uploaded_block_bytes
    }
    pub fn submission(&self) -> &wgpu::SubmissionIndex {
        &self.submission
    }
}
