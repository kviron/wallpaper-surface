//! Explicit host-granted, bounded local animated image decoder.
//! No filesystem/URL, audio, scripts, implicit playback or video decoder.
use crate::{
    Extent, FrameId,
    frame_stream::{FramePermit, FrameStream, StreamError},
};
use image::{
    AnimationDecoder, ColorType, ImageDecoder, ImageFormat, Limits,
    codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder},
    metadata::Orientation,
};
use std::{io::Cursor, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimatedFormat {
    Gif,
    Apng,
    WebP,
}
/// Host policy: no implicit file-specific looping or minimum delay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Once,
    Loop,
}
#[derive(Clone, Copy, Debug)]
pub struct AnimationBudget {
    pub encoded_bytes: usize,
    pub max_width: u32,
    pub max_height: u32,
    pub max_frames: usize,
    /// Sum of accepted retained composited RGBA frames. One extra decoder output may be transient while detecting an over-limit stream.
    pub retained_bytes: usize,
    pub max_cycle: Duration,
    /// Decoder allocation limit is best-effort; not a sandbox or hard process cap.
    pub decoder_alloc_bytes: u64,
    /// Explicit nonzero substitute for a zero duration. None rejects zero.
    pub zero_delay: Option<Duration>,
    /// Explicit application WebP canvas/disposal background; not inferred from metadata.
    pub webp_background: [u8; 4],
}
#[derive(Debug)]
pub enum AnimationError {
    Budget,
    FormatMismatch,
    NotAnimated,
    UnsupportedColor,
    UnsupportedOrientation,
    InvalidFrame,
    InvalidDuration,
    Allocation,
    Decode(image::ImageError),
    Stream(StreamError),
}
impl std::fmt::Display for AnimationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for AnimationError {}
impl From<image::ImageError> for AnimationError {
    fn from(value: image::ImageError) -> Self {
        if matches!(value, image::ImageError::Limits(_)) {
            Self::Budget
        } else {
            Self::Decode(value)
        }
    }
}
impl From<StreamError> for AnimationError {
    fn from(value: StreamError) -> Self {
        Self::Stream(value)
    }
}
struct DecodedFrame {
    end: Duration,
    pixels: Vec<u8>,
}
/// Bounded immutable sequence of display-composited frames. The host owns the
/// elapsed clock, pause/seek policy and current source grant. No scheduler.
pub struct AnimatedImage {
    extent: Extent,
    frames: Vec<DecodedFrame>,
    cycle: Duration,
    retained_bytes: usize,
}
#[derive(Clone, Copy, Debug)]
pub struct AnimationSample<'a> {
    pub index: usize,
    pub extent: Extent,
    pub pixels: &'a [u8],
    pub finished: bool,
}
impl AnimatedImage {
    pub fn extent(&self) -> Extent {
        self.extent
    }
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }
    pub fn cycle(&self) -> Duration {
        self.cycle
    }
    pub fn retained_bytes(&self) -> usize {
        self.retained_bytes
    }
    /// Pure deterministic sample; repeat boundaries are half-open. Once holds the final image.
    /// No copying; repeated sampling of unchanged frame can be suppressed by the host.
    pub fn sample(&self, elapsed: Duration, repeat: Repeat) -> AnimationSample<'_> {
        let finished = repeat == Repeat::Once && elapsed >= self.cycle;
        let local = match repeat {
            Repeat::Once => elapsed,
            Repeat::Loop => {
                let nanos = elapsed.as_nanos() % self.cycle.as_nanos();
                // Modulo is bounded by the validated finite Duration cycle.
                Duration::new(
                    (nanos / 1_000_000_000) as u64,
                    (nanos % 1_000_000_000) as u32,
                )
            }
        };
        let index = self
            .frames
            .partition_point(|frame| frame.end <= local)
            .min(self.frames.len() - 1);
        AnimationSample {
            index,
            extent: self.extent,
            pixels: &self.frames[index].pixels,
            finished,
        }
    }
    /// Publish sampled local display bytes through an explicit current FramePermit.
    /// No implicit scaling, copying into GPU ownership or scheduling.
    pub fn offer_at(
        &self,
        stream: &mut FrameStream,
        permit: &FramePermit,
        sequence: u64,
        elapsed: Duration,
        repeat: Repeat,
    ) -> Result<(FrameId, usize), AnimationError> {
        if permit.size().extent != self.extent {
            return Err(AnimationError::InvalidFrame);
        }
        let sample = self.sample(elapsed, repeat);
        Ok((stream.offer(permit, sequence, sample.pixels)?, sample.index))
    }
}
fn checked_extent(w: u32, h: u32, b: AnimationBudget) -> Result<Extent, AnimationError> {
    if w > b.max_width || h > b.max_height {
        return Err(AnimationError::Budget);
    }
    let extent = Extent::new(w, h).map_err(|_| AnimationError::Budget)?;
    if extent.byte_len() > b.retained_bytes || extent.byte_len() as u64 > b.decoder_alloc_bytes {
        return Err(AnimationError::Budget);
    }
    Ok(extent)
}
fn limits(b: AnimationBudget) -> Limits {
    let mut l = Limits::no_limits();
    l.max_image_width = Some(b.max_width);
    l.max_image_height = Some(b.max_height);
    l.max_alloc = Some(b.decoder_alloc_bytes);
    l
}
fn validate_decoder<D: ImageDecoder>(
    decoder: &mut D,
    b: AnimationBudget,
) -> Result<Extent, AnimationError> {
    let (w, h) = decoder.dimensions();
    let extent = checked_extent(w, h, b)?;
    if !matches!(
        decoder.color_type(),
        ColorType::L8 | ColorType::La8 | ColorType::Rgb8 | ColorType::Rgba8
    ) {
        return Err(AnimationError::UnsupportedColor);
    }
    decoder.set_limits(limits(b))?;
    if decoder.orientation()? != Orientation::NoTransforms {
        return Err(AnimationError::UnsupportedOrientation);
    }
    Ok(extent)
}
/// Explicit format. Only complete composited 8-bit decoder frames are admitted.
/// Decoder limits are best-effort and host must grant trusted inputs; no claim
/// of sandboxing malformed third-party codecs. Container repeat is deliberately
/// not used: the host selects Once or Loop, independent of encoder conventions.
pub fn decode_animated(
    bytes: &[u8],
    format: AnimatedFormat,
    b: AnimationBudget,
) -> Result<AnimatedImage, AnimationError> {
    if bytes.len() > b.encoded_bytes
        || b.max_width == 0
        || b.max_height == 0
        || b.max_frames == 0
        || b.retained_bytes == 0
        || b.max_cycle.is_zero()
        || b.decoder_alloc_bytes == 0
        || b.zero_delay.is_some_and(|d| d.is_zero())
    {
        return Err(AnimationError::Budget);
    }
    let expected = match format {
        AnimatedFormat::Gif => ImageFormat::Gif,
        AnimatedFormat::Apng => ImageFormat::Png,
        AnimatedFormat::WebP => ImageFormat::WebP,
    };
    if image::guess_format(bytes).ok() != Some(expected) {
        return Err(AnimationError::FormatMismatch);
    }
    match format {
        AnimatedFormat::Gif => {
            let mut d = GifDecoder::new(Cursor::new(bytes))?;
            let extent = validate_decoder(&mut d, b)?;
            collect(d.into_frames(), extent, b)
        }
        AnimatedFormat::Apng => {
            let mut d = PngDecoder::with_limits(Cursor::new(bytes), limits(b))?;
            if !d.is_apng()? {
                return Err(AnimationError::NotAnimated);
            }
            let extent = validate_decoder(&mut d, b)?;
            collect(d.apng()?.into_frames(), extent, b)
        }
        AnimatedFormat::WebP => {
            let mut d = WebPDecoder::new(Cursor::new(bytes))?;
            if !d.has_animation() {
                return Err(AnimationError::NotAnimated);
            }
            let extent = validate_decoder(&mut d, b)?;
            // The upstream decoder does not automatically clear to the encoded
            // hint. Set the application's explicit canvas/disposal color.
            if d.color_type() == ColorType::Rgb8 && b.webp_background[3] != 255 {
                return Err(AnimationError::UnsupportedColor);
            }
            d.set_background_color(image::Rgba(b.webp_background))?;
            collect(d.into_frames(), extent, b)
        }
    }
}
fn duration(delay: image::Delay, b: AnimationBudget) -> Result<Duration, AnimationError> {
    let (n, d) = delay.numer_denom_ms();
    if d == 0 {
        return Err(AnimationError::InvalidDuration);
    }
    if n == 0 {
        return b.zero_delay.ok_or(AnimationError::InvalidDuration);
    }
    // Round up the rational millisecond interval to the first whole nanosecond.
    let nanos = (u64::from(n) * 1_000_000).div_ceil(u64::from(d));
    Ok(Duration::from_nanos(nanos))
}
fn collect(
    frames: image::Frames<'_>,
    extent: Extent,
    b: AnimationBudget,
) -> Result<AnimatedImage, AnimationError> {
    let mut out = Vec::new();
    let mut cycle = Duration::ZERO;
    let mut retained = 0usize;
    let per = extent.byte_len();
    for frame in frames {
        let f = frame?;
        if out.len() >= b.max_frames
            || retained
                .checked_add(per)
                .is_none_or(|n| n > b.retained_bytes)
        {
            return Err(AnimationError::Budget);
        }
        if f.left() != 0
            || f.top() != 0
            || f.buffer().dimensions() != (extent.width(), extent.height())
            || f.buffer().as_raw().len() != per
        {
            return Err(AnimationError::InvalidFrame);
        }
        let length = duration(f.delay(), b)?;
        cycle = cycle
            .checked_add(length)
            .filter(|n| *n <= b.max_cycle)
            .ok_or(AnimationError::Budget)?;
        out.try_reserve(1).map_err(|_| AnimationError::Allocation)?;
        let pixels = f.into_buffer().into_raw().into_boxed_slice().into_vec();
        out.push(DecodedFrame { end: cycle, pixels });
        retained += per;
    }
    if out.len() < 2 {
        return Err(AnimationError::NotAnimated);
    }
    Ok(AnimatedImage {
        extent,
        frames: out,
        cycle,
        retained_bytes: retained,
    })
}
