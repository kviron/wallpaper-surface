//! Original read-only decoder for a documented static raw RGBA and BC TEX subset.
//! See docs/texture-format.md. No file I/O, script or video. Optional raw LZ4 storage; separate encoded-image API is opt-in.
use crate::{Extent, scene::ImageResource};
#[cfg(feature = "image-decode")]
#[path = "encoded_texture.rs"]
pub mod encoded;
use std::{borrow::Cow, sync::Arc, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureVersion {
    V1,
    V2,
    V3,
    V4,
    V5,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerVersion {
    B1,
    B2,
    B3,
    B4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureError {
    InvalidMagic,
    UnsupportedVersion,
    UnsupportedContainer,
    UnsupportedEncoding(i32),
    UnsupportedVideo(u32),
    UnsupportedFormat(u32),
    UnsupportedFlags(u32),
    UnsupportedMetadata(u32),
    UnsupportedImageCount(u32),
    UnsupportedMipCount(u32),
    UnsupportedCompression(u32),
    InvalidCompressedData,
    UnsupportedPadding,
    InvalidDimensions,
    BudgetExhausted,
    InvalidPayloadLength,
    Truncated,
    TrailingData,
    AllocationFailed,
    UnsupportedSpriteTable,
    InvalidSpriteFrame,
}
impl std::fmt::Display for TextureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for TextureError {}

#[derive(Clone, Copy, Debug)]
pub struct TextureBudget {
    /// Live decoded RGBA bytes, plus temporary decoded BC blocks or R8 texels for LZ4 storage.
    pub rgba_bytes: usize,
}

/// One validated raw or block-compressed image borrowed from an authorized
/// immutable package asset. Sampling flags are exposed as hints, not executed.
#[derive(Debug)]
pub struct TextureAsset<'a> {
    version: TextureVersion,
    container: ContainerVersion,
    flags: u32,
    format: TextureFormat,
    extent: Extent,
    encoded: &'a [u8],
    storage: StorageFormat,
    texel_len: usize,
}
impl<'a> TextureAsset<'a> {
    pub fn parse(bytes: &'a [u8], budget: TextureBudget) -> Result<Self, TextureError> {
        Self::parse_impl(bytes, budget, true)
    }
    fn parse_impl(
        bytes: &'a [u8],
        budget: TextureBudget,
        allow_blocks: bool,
    ) -> Result<Self, TextureError> {
        let (asset, rest) = Self::parse_prefix(bytes, budget, allow_blocks, false)?;
        if !rest.is_empty() {
            return Err(TextureError::TrailingData);
        }
        Ok(asset)
    }
    fn parse_prefix(
        bytes: &'a [u8],
        budget: TextureBudget,
        allow_blocks: bool,
        sprites: bool,
    ) -> Result<(Self, &'a [u8]), TextureError> {
        let mut reader = Reader { rest: bytes };
        let header = read_header(&mut reader, allow_blocks, sprites)?;
        let count = reader.word()?;
        if count != 1 {
            return Err(TextureError::UnsupportedMipCount(count));
        }
        let asset = read_mip(&mut reader, header, header.extent, budget, allow_blocks)?;
        Ok((asset, reader.rest))
    }
    pub fn version(&self) -> TextureVersion {
        self.version
    }
    pub fn container(&self) -> ContainerVersion {
        self.container
    }
    pub fn flags(&self) -> u32 {
        self.flags
    }
    pub fn extent(&self) -> Extent {
        self.extent
    }
    pub fn format(&self) -> TextureFormat {
        self.format
    }
    /// Exact stored payload. For LZ4 this is compressed storage, not GPU-ready blocks.
    pub fn encoded(&self) -> &'a [u8] {
        self.encoded
    }
    pub fn storage(&self) -> StorageFormat {
        self.storage
    }
    /// RGBA/R8 texels or BC payload after storage decode; raw storage borrows original bytes.
    /// For BC only, these bytes can be offered to a capable host GPU adapter.
    pub fn texel_bytes(&self) -> Result<Cow<'a, [u8]>, TextureError> {
        match self.storage {
            StorageFormat::Raw => Ok(Cow::Borrowed(self.encoded)),
            StorageFormat::Lz4 => {
                #[cfg(feature = "texture-lz4")]
                {
                    let mut out = Vec::new();
                    out.try_reserve_exact(self.texel_len)
                        .map_err(|_| TextureError::AllocationFailed)?;
                    out.resize(self.texel_len, 0);
                    let written = lz4_flex::block::decompress_into(self.encoded, &mut out)
                        .map_err(|_| TextureError::InvalidCompressedData)?;
                    if written != self.texel_len {
                        return Err(TextureError::InvalidCompressedData);
                    }
                    Ok(Cow::Owned(out))
                }
                #[cfg(not(feature = "texture-lz4"))]
                Err(TextureError::UnsupportedCompression(1))
            }
        }
    }
    pub fn texel_byte_len(&self) -> usize {
        self.texel_len
    }
    /// CPU reference decode; never implies actual GPU upload. Grant was checked
    /// against expanded RGBA bytes at parse time.
    pub fn to_resource(&self, id: u64) -> Result<ImageResource, TextureError> {
        let texels = self.texel_bytes()?;
        let pixels = if self.format == TextureFormat::Rgba8 {
            match texels {
                Cow::Owned(bytes) => bytes,
                Cow::Borrowed(bytes) => {
                    let mut pixels = Vec::new();
                    pixels
                        .try_reserve_exact(self.extent.byte_len())
                        .map_err(|_| TextureError::AllocationFailed)?;
                    pixels.extend_from_slice(bytes);
                    pixels
                }
            }
        } else {
            let mut pixels = Vec::new();
            pixels
                .try_reserve_exact(self.extent.byte_len())
                .map_err(|_| TextureError::AllocationFailed)?;
            pixels.resize(self.extent.byte_len(), 0);
            if self.format == TextureFormat::R8 {
                for (&value, output) in texels.iter().zip(pixels.as_chunks_mut::<4>().0) {
                    *output = [value, value, value, 255];
                }
            } else {
                decode_blocks(self.format, self.extent, &texels, &mut pixels);
            }
            pixels
        };
        Ok(ImageResource {
            id,
            extent: self.extent,
            pixels,
        })
    }
}
#[derive(Clone, Copy)]
struct TextureHeader {
    version: TextureVersion,
    container: ContainerVersion,
    flags: u32,
    format: TextureFormat,
    extent: Extent,
}
fn read_header(
    r: &mut Reader<'_>,
    allow_blocks: bool,
    sprites: bool,
) -> Result<TextureHeader, TextureError> {
    read_header_with_encoding(r, allow_blocks, sprites, false).map(|(header, _)| header)
}
fn read_header_with_encoding(
    r: &mut Reader<'_>,
    allow_blocks: bool,
    sprites: bool,
    allow_encoded: bool,
) -> Result<(TextureHeader, Option<i32>), TextureError> {
    let version = match r.tag(b"TEXV")? {
        b"0001" => TextureVersion::V1,
        b"0002" => TextureVersion::V2,
        b"0003" => TextureVersion::V3,
        b"0004" => TextureVersion::V4,
        b"0005" => TextureVersion::V5,
        _ => return Err(TextureError::UnsupportedVersion),
    };
    if r.tag(b"TEXI")? != b"0001" {
        return Err(TextureError::UnsupportedVersion);
    }
    let format = match r.word()? {
        0 => TextureFormat::Rgba8,
        7 if allow_blocks => TextureFormat::Bc1,
        6 if allow_blocks => TextureFormat::Bc2,
        4 if allow_blocks => TextureFormat::Bc3,
        9 if allow_blocks => TextureFormat::R8,
        id => return Err(TextureError::UnsupportedFormat(id)),
    };
    let flags = r.word()?;
    // Only sampling/clamp/sRGB hints. Animation, placeholder, video, 3D and
    // undefined bits have semantics this raw static decoder cannot supply.
    let allowed_flags = if sprites { 0x27 } else { 0x23 };
    if flags & !allowed_flags != 0 || sprites && flags & 4 == 0 {
        return Err(TextureError::UnsupportedFlags(flags));
    }
    let width = r.word()?;
    let height = r.word()?;
    let visible_width = r.word()?;
    let visible_height = r.word()?;
    let metadata = r.word()?;
    if metadata != 0 {
        return Err(TextureError::UnsupportedMetadata(metadata));
    }
    let extent = Extent::new(width, height).map_err(|_| TextureError::InvalidDimensions)?;
    if visible_width == 0 || visible_height == 0 || visible_width > width || visible_height > height
    {
        return Err(TextureError::InvalidDimensions);
    }
    // Padded allocations require verified visible-origin and UV semantics.
    if (width, height) != (visible_width, visible_height) {
        return Err(TextureError::UnsupportedPadding);
    }
    let container = match r.tag(b"TEXB")? {
        b"0001" => ContainerVersion::B1,
        b"0002" => ContainerVersion::B2,
        b"0003" if allow_blocks => ContainerVersion::B3,
        b"0004" if allow_blocks => ContainerVersion::B4,
        _ => return Err(TextureError::UnsupportedContainer),
    };
    let images = r.word()?;
    if images != 1 {
        return Err(TextureError::UnsupportedImageCount(images));
    }
    let mut image_encoding = None;
    if matches!(container, ContainerVersion::B3 | ContainerVersion::B4) {
        let encoding = r.word()? as i32;
        if encoding != -1 {
            if !allow_encoded {
                return Err(TextureError::UnsupportedEncoding(encoding));
            }
            image_encoding = Some(encoding);
        }
        if container == ContainerVersion::B4 {
            let video = r.word()?;
            if video != 0 {
                return Err(TextureError::UnsupportedVideo(video));
            }
        }
    }
    Ok((
        TextureHeader {
            version,
            container,
            flags,
            format,
            extent,
        },
        image_encoding,
    ))
}
fn read_mip<'a>(
    r: &mut Reader<'a>,
    header: TextureHeader,
    extent: Extent,
    budget: TextureBudget,
    allow_blocks: bool,
) -> Result<TextureAsset<'a>, TextureError> {
    let TextureHeader {
        version,
        container,
        flags,
        format,
        ..
    } = header;
    if extent.byte_len() > budget.rgba_bytes {
        return Err(TextureError::BudgetExhausted);
    }
    if (r.word()?, r.word()?) != (extent.width(), extent.height()) {
        return Err(TextureError::InvalidDimensions);
    }
    let mut declared_decoded = None;
    let mut storage = StorageFormat::Raw;
    if container != ContainerVersion::B1 {
        let compression = r.word()?;
        if compression == 1 && allow_blocks && cfg!(feature = "texture-lz4") {
            storage = StorageFormat::Lz4;
        } else if compression != 0 {
            return Err(TextureError::UnsupportedCompression(compression));
        }
        declared_decoded = Some(r.word()?);
    }
    let count = r.word()? as usize;
    let texel_len = format.encoded_length(extent)?;
    if storage == StorageFormat::Lz4 {
        if count == 0 || declared_decoded.map(|n| n as usize) != Some(texel_len) {
            return Err(TextureError::InvalidPayloadLength);
        }
        // RGBA decompresses directly into the final buffer. BC/R8 need temporary
        // decoded blocks/texels alongside their final RGBA resource; reserve that peak.
        if format != TextureFormat::Rgba8
            && extent
                .byte_len()
                .checked_add(texel_len)
                .is_none_or(|peak| peak > budget.rgba_bytes)
        {
            return Err(TextureError::BudgetExhausted);
        }
    } else if count != texel_len {
        return Err(TextureError::InvalidPayloadLength);
    }
    // Community notes identify this field for compressed records only.
    // On uncompressed records accept zero or the actual decoded byte count.
    if storage == StorageFormat::Raw
        && declared_decoded.is_some_and(|n| n != 0 && n as usize != count)
    {
        return Err(TextureError::InvalidPayloadLength);
    }
    let pixels = r.take(count)?;
    Ok(TextureAsset {
        version,
        container,
        flags,
        extent,
        encoded: pixels,
        storage,
        texel_len,
        format,
    })
}

#[derive(Clone, Copy, Debug)]
pub struct MipBudget {
    pub levels: usize,
    /// A grant for decoding one selected level, including any storage scratch.
    /// Retaining multiple expanded levels is the host's aggregate decision.
    pub texture: TextureBudget,
}
/// Metadata and borrowed payloads for all canonical levels of a single image.
/// No texture payload is expanded during parsing. Partial chains are supported;
/// each next extent is half the previous one rounded down, clamped to 1x1.
#[derive(Debug)]
pub struct TextureMipChain<'a> {
    levels: Vec<TextureAsset<'a>>,
    stored_bytes: usize,
    decoded_rgba_bytes: usize,
}
impl<'a> TextureMipChain<'a> {
    pub fn parse(bytes: &'a [u8], budget: MipBudget) -> Result<Self, TextureError> {
        let mut reader = Reader { rest: bytes };
        let header = read_header(&mut reader, true, false)?;
        let count = reader.word()?;
        let max = 32
            - header
                .extent
                .width()
                .max(header.extent.height())
                .leading_zeros();
        if count == 0 || count > max {
            return Err(TextureError::UnsupportedMipCount(count));
        }
        if count as usize > budget.levels {
            return Err(TextureError::BudgetExhausted);
        }
        let mut levels = Vec::new();
        levels
            .try_reserve_exact(count as usize)
            .map_err(|_| TextureError::AllocationFailed)?;
        let mut extent = header.extent;
        let mut stored_bytes = 0usize;
        let mut decoded_rgba_bytes = 0usize;
        for _ in 0..count {
            let level = read_mip(&mut reader, header, extent, budget.texture, true)?;
            stored_bytes = stored_bytes
                .checked_add(level.encoded().len())
                .ok_or(TextureError::BudgetExhausted)?;
            decoded_rgba_bytes = decoded_rgba_bytes
                .checked_add(extent.byte_len())
                .ok_or(TextureError::BudgetExhausted)?;
            levels.push(level);
            extent = Extent::new((extent.width() / 2).max(1), (extent.height() / 2).max(1))
                .expect("half validated positive dimensions");
        }
        if !reader.rest.is_empty() {
            return Err(TextureError::TrailingData);
        }
        Ok(Self {
            levels,
            stored_bytes,
            decoded_rgba_bytes,
        })
    }
    pub fn levels(&self) -> &[TextureAsset<'a>] {
        &self.levels
    }
    pub fn stored_bytes(&self) -> usize {
        self.stored_bytes
    }
    pub fn decoded_rgba_bytes(&self) -> usize {
        self.decoded_rgba_bytes
    }
}
/// Explicit atlas/table grants. Texture grant covers decoded atlas storage;
/// record and table bytes limit admission before parsed metadata allocation.
#[derive(Clone, Copy, Debug)]
pub struct SpriteBudget {
    pub texture: TextureBudget,
    pub frames: usize,
    pub table_bytes: usize,
}
/// A validated top-left unrotated rectangle in one atlas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteRect {
    pub x: u32,
    pub y: u32,
    pub extent: Extent,
}
#[derive(Clone, Copy, Debug)]
struct TimedFrame {
    rect: SpriteRect,
    end: Duration,
}
#[derive(Debug)]
struct TimelineData {
    atlas: Extent,
    frame_extent: Extent,
    frames: Vec<TimedFrame>,
    duration: Duration,
}
/// Immutable shared timeline; cloning does not duplicate frame metadata.
#[derive(Clone, Debug)]
pub struct SpriteTimeline(Arc<TimelineData>);
impl SpriteTimeline {
    pub fn atlas_extent(&self) -> Extent {
        self.0.atlas
    }
    pub fn frame_extent(&self) -> Extent {
        self.0.frame_extent
    }
    pub fn frame_count(&self) -> usize {
        self.0.frames.len()
    }
    pub fn duration(&self) -> Duration {
        self.0.duration
    }
    /// Loop on the supplied playhead. Exact boundaries select the next frame;
    /// seeking far ahead uses modulo+binary search, never iterates past cycles.
    pub fn frame_index(&self, playhead: Duration) -> usize {
        let t = playhead.as_nanos() % self.0.duration.as_nanos();
        self.0.frames.partition_point(|f| f.end.as_nanos() <= t)
    }
    pub fn frame_start(&self, index: usize) -> Option<Duration> {
        if index >= self.frame_count() {
            return None;
        }
        Some(if index == 0 {
            Duration::ZERO
        } else {
            self.0.frames[index - 1].end
        })
    }
    pub fn rect_at(&self, playhead: Duration) -> SpriteRect {
        self.0.frames[self.frame_index(playhead)].rect
    }
}
/// Supported animation table layouts; all share one exact axis-aligned atlas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpriteTableVersion {
    V1,
    V2,
    V3,
}
/// TEXS0001/2/3 single-atlas axis-aligned same-size integral sprite frames.
/// No fractional coordinates, UV shear/rotation, multi-image or video variants.
#[derive(Debug)]
pub struct SpriteSheet<'a> {
    atlas: TextureAsset<'a>,
    timeline: SpriteTimeline,
    table_version: SpriteTableVersion,
    table_bytes: usize,
}
impl<'a> SpriteSheet<'a> {
    pub fn parse(bytes: &'a [u8], budget: SpriteBudget) -> Result<Self, TextureError> {
        let (atlas, rest) = TextureAsset::parse_prefix(bytes, budget.texture, true, true)?;
        let mut reader = Reader { rest };
        let table_version = match reader.tag(b"TEXS")? {
            b"0001" => SpriteTableVersion::V1,
            b"0002" => SpriteTableVersion::V2,
            b"0003" => SpriteTableVersion::V3,
            _ => return Err(TextureError::UnsupportedSpriteTable),
        };
        let count = reader.word()? as usize;
        if count == 0 {
            return Err(TextureError::InvalidSpriteFrame);
        }
        let bytes = count.checked_mul(32).ok_or(TextureError::BudgetExhausted)?;
        let table_bytes = bytes
            .checked_add(if table_version == SpriteTableVersion::V3 {
                8
            } else {
                0
            })
            .ok_or(TextureError::BudgetExhausted)?;
        if count > budget.frames || table_bytes > budget.table_bytes {
            return Err(TextureError::BudgetExhausted);
        }
        let canvas = if table_version == SpriteTableVersion::V3 {
            Some(
                Extent::new(reader.word()?, reader.word()?)
                    .map_err(|_| TextureError::InvalidSpriteFrame)?,
            )
        } else {
            None
        };
        let records = reader.take(bytes)?;
        if !reader.rest.is_empty() {
            return Err(TextureError::TrailingData);
        }
        let mut reader = Reader { rest: records };
        let mut frames = Vec::new();
        frames
            .try_reserve_exact(count)
            .map_err(|_| TextureError::AllocationFailed)?;
        let mut frame_extent = None;
        let mut duration = Duration::ZERO;
        for _ in 0..count {
            if reader.word()? != 0 {
                return Err(TextureError::InvalidSpriteFrame);
            }
            let seconds = f64::from(f32::from_bits(reader.word()?));
            let delay = Duration::try_from_secs_f64(seconds)
                .map_err(|_| TextureError::InvalidSpriteFrame)?;
            if delay.is_zero() {
                return Err(TextureError::InvalidSpriteFrame);
            }
            duration = duration
                .checked_add(delay)
                .ok_or(TextureError::InvalidSpriteFrame)?;
            let x = sprite_coordinate(reader.word()?, table_version)?;
            let y = sprite_coordinate(reader.word()?, table_version)?;
            let width = sprite_coordinate(reader.word()?, table_version)?;
            let width_y = reader.word()?;
            let height_x = reader.word()?;
            let is_zero = |word| {
                if table_version == SpriteTableVersion::V1 {
                    word == 0
                } else {
                    f32::from_bits(word) == 0.0
                }
            };
            if !is_zero(width_y) || !is_zero(height_x) {
                return Err(TextureError::UnsupportedSpriteTable);
            }
            let height = sprite_coordinate(reader.word()?, table_version)?;
            let extent =
                Extent::new(width, height).map_err(|_| TextureError::InvalidSpriteFrame)?;
            if x.checked_add(width)
                .is_none_or(|right| right > atlas.extent.width())
                || y.checked_add(height)
                    .is_none_or(|bottom| bottom > atlas.extent.height())
                || frame_extent.is_some_and(|prev| prev != extent)
                || canvas.is_some_and(|logical| logical != extent)
            {
                return Err(TextureError::InvalidSpriteFrame);
            }
            frame_extent = Some(extent);
            frames.push(TimedFrame {
                rect: SpriteRect { x, y, extent },
                end: duration,
            });
        }
        Ok(Self {
            timeline: SpriteTimeline(Arc::new(TimelineData {
                atlas: atlas.extent,
                frame_extent: frame_extent.expect("nonempty validated table"),
                frames,
                duration,
            })),
            atlas,
            table_version,
            table_bytes,
        })
    }
    pub fn table_version(&self) -> SpriteTableVersion {
        self.table_version
    }
    /// Bytes of frame records plus TEXS0003 logical canvas dimensions.
    /// Excludes common magic/count, consistent with prior TEXS0001 grant.
    pub fn table_bytes(&self) -> usize {
        self.table_bytes
    }
    pub fn atlas(&self) -> &TextureAsset<'a> {
        &self.atlas
    }
    pub fn timeline(&self) -> SpriteTimeline {
        self.timeline.clone()
    }
    pub fn to_resource(&self, id: u64) -> Result<ImageResource, TextureError> {
        self.atlas.to_resource(id)
    }
}
/// Compatibility wrapper: legacy Texture accepts only raw RGBA and preserves
/// the exact borrowed-pixel API. Use TextureAsset for BC block storage.
fn sprite_coordinate(word: u32, version: SpriteTableVersion) -> Result<u32, TextureError> {
    if version == SpriteTableVersion::V1 {
        return u32::try_from(word as i32).map_err(|_| TextureError::InvalidSpriteFrame);
    }
    let v = f64::from(f32::from_bits(word));
    if !v.is_finite() || v < 0.0 || v > f64::from(u32::MAX) || v.fract() != 0.0 {
        return Err(TextureError::InvalidSpriteFrame);
    }
    Ok(v as u32)
}
/// Legacy Texture accepts only raw RGBA and preserves the exact borrowed-pixel API.
/// Use TextureAsset for BC block storage.
#[derive(Debug)]
pub struct Texture<'a> {
    inner: TextureAsset<'a>,
}
impl<'a> Texture<'a> {
    pub fn parse(bytes: &'a [u8], budget: TextureBudget) -> Result<Self, TextureError> {
        Ok(Self {
            inner: TextureAsset::parse_impl(bytes, budget, false)?,
        })
    }
    pub fn version(&self) -> TextureVersion {
        self.inner.version()
    }
    pub fn container(&self) -> ContainerVersion {
        self.inner.container()
    }
    pub fn flags(&self) -> u32 {
        self.inner.flags()
    }
    pub fn extent(&self) -> Extent {
        self.inner.extent()
    }
    pub fn pixels(&self) -> &'a [u8] {
        self.inner.encoded()
    }
    pub fn to_resource(&self, id: u64) -> Result<ImageResource, TextureError> {
        self.inner.to_resource(id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageFormat {
    Raw,
    Lz4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureFormat {
    Rgba8,
    R8,
    Bc1,
    Bc2,
    Bc3,
}
impl TextureFormat {
    fn block_bytes(self) -> usize {
        match self {
            Self::Bc1 => 8,
            Self::Bc2 | Self::Bc3 => 16,
            Self::Rgba8 | Self::R8 => unreachable!(),
        }
    }
    fn encoded_length(self, e: Extent) -> Result<usize, TextureError> {
        if self == Self::Rgba8 {
            return Ok(e.byte_len());
        }
        if self == Self::R8 {
            return Ok(e.byte_len() / 4);
        }
        (e.width() as usize)
            .div_ceil(4)
            .checked_mul((e.height() as usize).div_ceil(4))
            .and_then(|n| n.checked_mul(self.block_bytes()))
            .ok_or(TextureError::InvalidDimensions)
    }
}
// CPU reference from the BC mathematical endpoint interpolation rules in
// Khronos Data Format Specification chapter 18. Quantize normalized values to
// nearest RGBA8 here; hardware endpoint interpolation precision can vary.
fn rounded(n: u32, d: u32) -> u8 {
    ((n + d / 2) / d) as u8
}
fn endpoint_mix(a: u16, b: u16, wa: u32, wb: u32, d: u32) -> [u8; 4] {
    let mut out = [0, 0, 0, 255];
    for (i, (shift, max)) in [(11, 31u32), (5, 63), (0, 31)].into_iter().enumerate() {
        let x = (u32::from(a) >> shift) & max;
        let y = (u32::from(b) >> shift) & max;
        out[i] = rounded((x * wa + y * wb) * 255, max * d);
    }
    out
}
fn decode_color(block: &[u8], allow_transparent: bool) -> [[u8; 4]; 16] {
    let a = u16::from_le_bytes([block[0], block[1]]);
    let b = u16::from_le_bytes([block[2], block[3]]);
    let mut palette = [[0; 4]; 4];
    palette[0] = endpoint_mix(a, b, 1, 0, 1);
    palette[1] = endpoint_mix(a, b, 0, 1, 1);
    if allow_transparent && a <= b {
        palette[2] = endpoint_mix(a, b, 1, 1, 2);
        // Code 3 is transparent black in BC1 RGBA mode.
    } else {
        palette[2] = endpoint_mix(a, b, 2, 1, 3);
        palette[3] = endpoint_mix(a, b, 1, 2, 3);
    }
    let indices = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
    std::array::from_fn(|i| palette[((indices >> (i * 2)) & 3) as usize])
}
fn decode_block(format: TextureFormat, block: &[u8]) -> [[u8; 4]; 16] {
    if format == TextureFormat::Bc1 {
        return decode_color(block, true);
    }
    let mut colors = decode_color(&block[8..], false);
    if format == TextureFormat::Bc2 {
        let alpha = u64::from_le_bytes(block[..8].try_into().expect("verified block length"));
        for (i, p) in colors.iter_mut().enumerate() {
            p[3] = (((alpha >> (4 * i)) & 15) * 17) as u8;
        }
    } else {
        let a = u32::from(block[0]);
        let b = u32::from(block[1]);
        let mut palette = [0; 8];
        palette[0] = a as u8;
        palette[1] = b as u8;
        if a > b {
            for (i, v) in palette.iter_mut().enumerate().skip(2) {
                let i = i as u32;
                *v = rounded(a * (8 - i) + b * (i - 1), 7);
            }
        } else {
            for (i, v) in palette.iter_mut().enumerate().take(6).skip(2) {
                let i = i as u32;
                *v = rounded(a * (6 - i) + b * (i - 1), 5);
            }
            palette[7] = 255;
        }
        let mut indices = 0u64;
        for (i, byte) in block[2..8].iter().enumerate() {
            indices |= u64::from(*byte) << (8 * i);
        }
        for (i, p) in colors.iter_mut().enumerate() {
            p[3] = palette[((indices >> (3 * i)) & 7) as usize];
        }
    }
    colors
}
fn decode_blocks(format: TextureFormat, extent: Extent, encoded: &[u8], out: &mut [u8]) {
    let width = extent.width() as usize;
    let height = extent.height() as usize;
    let columns = width.div_ceil(4);
    for (index, block) in encoded.chunks_exact(format.block_bytes()).enumerate() {
        let texels = decode_block(format, block);
        let x0 = (index % columns) * 4;
        let y0 = (index / columns) * 4;
        for y in 0..4.min(height - y0) {
            for x in 0..4.min(width - x0) {
                let dst = ((y0 + y) * width + x0 + x) * 4;
                out[dst..dst + 4].copy_from_slice(&texels[y * 4 + x]);
            }
        }
    }
}
struct Reader<'a> {
    rest: &'a [u8],
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], TextureError> {
        let slice = self.rest.get(..n).ok_or(TextureError::Truncated)?;
        self.rest = &self.rest[n..];
        Ok(slice)
    }
    fn word(&mut self) -> Result<u32, TextureError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn tag(&mut self, prefix: &[u8; 4]) -> Result<&'a [u8], TextureError> {
        let b = self.take(9)?;
        if &b[..4] != prefix || b[8] != 0 || !b[4..8].iter().all(u8::is_ascii_digit) {
            return Err(TextureError::InvalidMagic);
        }
        Ok(&b[4..8])
    }
}
