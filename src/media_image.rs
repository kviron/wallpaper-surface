//! Optional static host-granted image bytes to existing straight RGBA8 scene resource.
//! No file paths, network, download, media playback, animation or author script.
use crate::{Extent, scene::ImageResource};
use image::{
    ColorType, ImageDecoder, ImageFormat, Limits,
    codecs::{jpeg::JpegDecoder, png::PngDecoder, webp::WebPDecoder},
    metadata::Orientation,
};
use std::io::Cursor;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaticImageFormat {
    Png,
    Jpeg,
    WebP,
}
#[derive(Clone, Copy, Debug)]
pub struct ImageDecodeBudget {
    pub encoded_bytes: usize,
    pub width: u32,
    pub height: u32,
    /// SDK-owned decoded source plus final RGBA bytes while converting.
    pub work_bytes: usize,
    /// Request to decoder. Codec internal allocations are best-effort, not a
    /// sandbox limit; only use host-reviewed authorized inputs.
    pub decoder_alloc_bytes: u64,
}
#[derive(Debug)]
pub enum ImageDecodeError {
    Budget,
    FormatMismatch,
    UnsupportedAnimation,
    UnsupportedOrientation,
    UnsupportedColor,
    DimensionMismatch,
    InvalidData(image::ImageError),
    Allocation,
}
impl std::fmt::Display for ImageDecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ImageDecodeError {}
impl From<image::ImageError> for ImageDecodeError {
    fn from(e: image::ImageError) -> Self {
        if matches!(e, image::ImageError::Limits(_)) {
            Self::Budget
        } else {
            Self::InvalidData(e)
        }
    }
}
fn limits(b: ImageDecodeBudget) -> Limits {
    let mut limits = Limits::no_limits();
    limits.max_image_width = Some(b.width);
    limits.max_image_height = Some(b.height);
    limits.max_alloc = Some(b.decoder_alloc_bytes);
    limits
}
/// Decode explicit single static image, in encoded display channel order (no
/// ICC/color profile conversion, no EXIF rotation). Nontrivial orientation,
/// animation and non-8-bit decoded pixels are explicitly unsupported.
/// The trusted host owns source authorization and decoded resource lifetime.
pub fn decode_display_encoded(
    bytes: &[u8],
    format: StaticImageFormat,
    id: u64,
    budget: ImageDecodeBudget,
) -> Result<ImageResource, ImageDecodeError> {
    decode_impl(bytes, format, id, budget, None)
}
pub(crate) fn decode_exact_extent(
    bytes: &[u8],
    format: StaticImageFormat,
    id: u64,
    budget: ImageDecodeBudget,
    expected: Extent,
) -> Result<ImageResource, ImageDecodeError> {
    decode_impl(bytes, format, id, budget, Some(expected))
}
fn decode_impl(
    bytes: &[u8],
    format: StaticImageFormat,
    id: u64,
    budget: ImageDecodeBudget,
    expected: Option<Extent>,
) -> Result<ImageResource, ImageDecodeError> {
    if bytes.len() > budget.encoded_bytes
        || budget.width == 0
        || budget.height == 0
        || budget.work_bytes == 0
        || budget.decoder_alloc_bytes == 0
    {
        return Err(ImageDecodeError::Budget);
    }
    let expected_format = match format {
        StaticImageFormat::Png => ImageFormat::Png,
        StaticImageFormat::Jpeg => ImageFormat::Jpeg,
        StaticImageFormat::WebP => ImageFormat::WebP,
    };
    if image::guess_format(bytes).ok() != Some(expected_format) {
        return Err(ImageDecodeError::FormatMismatch);
    }
    match format {
        StaticImageFormat::Png => {
            let decoder = PngDecoder::with_limits(Cursor::new(bytes), limits(budget))?;
            if decoder.is_apng()? {
                return Err(ImageDecodeError::UnsupportedAnimation);
            }
            convert(decoder, id, budget, expected)
        }
        StaticImageFormat::Jpeg => {
            convert(JpegDecoder::new(Cursor::new(bytes))?, id, budget, expected)
        }
        StaticImageFormat::WebP => {
            let decoder = WebPDecoder::new(Cursor::new(bytes))?;
            if decoder.has_animation() {
                return Err(ImageDecodeError::UnsupportedAnimation);
            }
            convert(decoder, id, budget, expected)
        }
    }
}
fn convert<D: ImageDecoder>(
    mut decoder: D,
    id: u64,
    budget: ImageDecodeBudget,
    expected: Option<Extent>,
) -> Result<ImageResource, ImageDecodeError> {
    let (w, h) = decoder.dimensions();
    if expected.is_some_and(|e| (w, h) != (e.width(), e.height())) {
        return Err(ImageDecodeError::DimensionMismatch);
    }
    if w > budget.width || h > budget.height || w == 0 || h == 0 {
        return Err(ImageDecodeError::Budget);
    }
    let extent = Extent::new(w, h).map_err(|_| ImageDecodeError::Budget)?;
    let color = decoder.color_type();
    let channels = match color {
        ColorType::L8 => 1,
        ColorType::La8 => 2,
        ColorType::Rgb8 => 3,
        ColorType::Rgba8 => 4,
        _ => return Err(ImageDecodeError::UnsupportedColor),
    };
    let n = extent.byte_len() / 4;
    let raw_len = n.checked_mul(channels).ok_or(ImageDecodeError::Budget)?;
    if decoder.total_bytes() != raw_len as u64 {
        return Err(ImageDecodeError::Budget);
    }
    let peak = if channels == 4 {
        raw_len
    } else {
        raw_len
            .checked_add(extent.byte_len())
            .ok_or(ImageDecodeError::Budget)?
    };
    if peak > budget.work_bytes || raw_len as u64 > budget.decoder_alloc_bytes {
        return Err(ImageDecodeError::Budget);
    }
    decoder.set_limits(limits(budget))?;
    if decoder.orientation()? != Orientation::NoTransforms {
        return Err(ImageDecodeError::UnsupportedOrientation);
    }
    let mut raw = Vec::new();
    raw.try_reserve_exact(raw_len)
        .map_err(|_| ImageDecodeError::Allocation)?;
    raw.resize(raw_len, 0);
    decoder.read_image(&mut raw)?;
    let pixels = if channels == 4 {
        raw
    } else {
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(extent.byte_len())
            .map_err(|_| ImageDecodeError::Allocation)?;
        for p in raw.chunks_exact(channels) {
            let rgba = match color {
                ColorType::L8 => [p[0], p[0], p[0], 255],
                ColorType::La8 => [p[0], p[0], p[0], p[1]],
                ColorType::Rgb8 => [p[0], p[1], p[2], 255],
                _ => unreachable!(),
            };
            pixels.extend_from_slice(&rgba);
        }
        pixels
    };
    Ok(ImageResource { id, extent, pixels })
}
