//! Portable image-fit geometry and a reference RGBA8 CPU presenter.
//! Deliberately uses nearest-neighbor pixels, not browser/GPU filtering.

use crate::{Error, Extent};

/// A full target-sized image, centered and aspect-preserving. If aspect ratios
/// differ, the source is cropped rather than introducing letterbox space.
/// Samples source pixels at target pixel centers with nearest-neighbor filtering.
pub fn cover_rgba_into(
    source: Extent,
    source_pixels: &[u8],
    target: Extent,
    target_pixels: &mut [u8],
) -> Result<(), Error> {
    if source_pixels.len() != source.byte_len() || target_pixels.len() != target.byte_len() {
        return Err(Error::FrameLength);
    }
    if source == target {
        target_pixels.copy_from_slice(source_pixels);
        return Ok(());
    }
    let sw = i128::from(source.width());
    let sh = i128::from(source.height());
    let tw = i128::from(target.width());
    let th = i128::from(target.height());
    // Inverse of the larger of horizontal and vertical scale factors.
    let (numer, denom) = if tw * sh >= th * sw {
        (sw, tw)
    } else {
        (sh, th)
    };
    let horizontal = AxisSamples::new(sw, tw, numer, denom);
    let mut vertical = AxisSamples::new(sh, th, numer, denom);

    let src_stride = source.width() as usize * 4;
    let dst_stride = target.width() as usize * 4;
    for row in target_pixels.chunks_exact_mut(dst_stride) {
        let start = vertical.sample_and_advance() * src_stride;
        let src_row = source_pixels[start..start + src_stride].as_chunks::<4>().0;
        let mut x = horizontal;
        for pixel in row.as_chunks_mut::<4>().0.iter_mut() {
            *pixel = src_row[x.sample_and_advance()];
        }
    }
    Ok(())
}

/// Exact quotient/remainder progression through target pixel centers.
/// Setup divides once; advancing uses only additions and at most one carry.
/// For positive u32 extents the denominator is at most 2*(u32::MAX).
/// Source positions stay inside [0, source-1] for every valid target pixel
/// by the center-cover geometry; the final unused advance remains bounded.
#[derive(Clone, Copy)]
struct AxisSamples {
    whole: u64,
    rem: u64,
    step_whole: u64,
    step_rem: u64,
    divisor: u64,
    last: u64,
}
impl AxisSamples {
    fn new(source: i128, target: i128, numer: i128, denom: i128) -> Self {
        let first = source * denom + (1 - target) * numer;
        debug_assert!(first >= 0);
        let divisor = 2 * denom;
        let step = 2 * numer;
        Self::from_fraction(source, first, step, divisor)
    }
    fn from_fraction(source: i128, first: i128, step: i128, divisor: i128) -> Self {
        debug_assert!(first >= 0 && step > 0 && divisor > 0);
        Self {
            whole: (first / divisor) as u64,
            rem: (first % divisor) as u64,
            step_whole: (step / divisor) as u64,
            step_rem: (step % divisor) as u64,
            divisor: divisor as u64,
            last: (source - 1) as u64,
        }
    }
    #[inline]
    fn sample_and_advance(&mut self) -> usize {
        let current = self.whole.min(self.last) as usize;
        self.whole += self.step_whole;
        self.rem += self.step_rem;
        if self.rem >= self.divisor {
            self.rem -= self.divisor;
            self.whole += 1;
        }
        current
    }
}

/// Allocate a target frame, then perform centered-cover sampling.
/// Allocation failure follows the platform allocator; there is no product cap.
pub fn cover_rgba(source: Extent, source_pixels: &[u8], target: Extent) -> Result<Vec<u8>, Error> {
    if source_pixels.len() != source.byte_len() {
        return Err(Error::FrameLength);
    }
    let mut result = Vec::new();
    result
        .try_reserve_exact(target.byte_len())
        .map_err(|_| Error::AllocationFailed)?;
    result.resize(target.byte_len(), 0);
    cover_rgba_into(source, source_pixels, target, &mut result)?;
    Ok(result)
}

/// How source geometry fits its target. All options use nearest-neighbor pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FitMode {
    #[default]
    Cover,
    Contain,
    Stretch,
    Native,
}

/// Fixed-point alignment in integral thousandths (0 = near edge,
/// 500 = center, 1000 = far edge), independent of source/target resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    horizontal: u16,
    vertical: u16,
}
impl Anchor {
    pub const CENTER: Self = Self {
        horizontal: 500,
        vertical: 500,
    };
    pub const fn new(horizontal: u16, vertical: u16) -> Option<Self> {
        if horizontal <= 1000 && vertical <= 1000 {
            Some(Self {
                horizontal,
                vertical,
            })
        } else {
            None
        }
    }
    pub const fn horizontal(self) -> u16 {
        self.horizontal
    }
    pub const fn vertical(self) -> u16 {
        self.vertical
    }
}
impl Default for Anchor {
    fn default() -> Self {
        Self::CENTER
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FitOptions {
    pub mode: FitMode,
    pub anchor: Anchor,
    /// Straight RGBA8 fill for unoccupied target pixels in contain/native modes.
    /// No composition: source pixels replace the fill in their occupied region.
    pub background: [u8; 4],
}

/// Visible target span and the exact sample progression in that span.
#[derive(Clone, Copy)]
struct AxisSpan {
    start: usize,
    end: usize,
    samples: AxisSamples,
}
impl AxisSpan {
    fn new(source: i128, target: i128, numer: i128, denom: i128, anchor: u16) -> Option<Self> {
        // Source coordinate at target center zero:
        // ((src*denom-target*numer)*anchor/1000 + numer/2)/denom.
        // Multiplication by 2000 avoids all fractional rounding.
        let first = 2 * (source * denom - target * numer) * i128::from(anchor) + 1000 * numer;
        let step = 2000 * numer;
        let divisor = 2000 * denom;
        let ceil_div = |v: i128| v.div_euclid(step) + i128::from(v.rem_euclid(step) != 0);
        // Keep only centers that fall within [0, source). Every remaining
        // target coordinate advances through source pixels without division.
        let start = ceil_div(-first).clamp(0, target);
        let end = ceil_div(source * divisor - first).clamp(0, target);
        if start >= end {
            return None;
        }
        Some(Self {
            start: start as usize,
            end: end as usize,
            samples: AxisSamples::from_fraction(source, first + start * step, step, divisor),
        })
    }
}

/// Render source to exactly-sized target pixels. Cover preserves aspect ratio
/// by cropping, Contain preserves aspect ratio with letterbox/pillarbox fill,
/// Stretch scales axes independently (anchor ignored), Native uses 1:1 pixels
/// with anchor-controlled clipping/fill. No allocation by this function.
pub fn fit_rgba_into(
    source: Extent,
    source_pixels: &[u8],
    target: Extent,
    target_pixels: &mut [u8],
    options: FitOptions,
) -> Result<(), Error> {
    if source_pixels.len() != source.byte_len() || target_pixels.len() != target.byte_len() {
        return Err(Error::FrameLength);
    }
    if source == target {
        target_pixels.copy_from_slice(source_pixels);
        return Ok(());
    }
    if options.mode == FitMode::Cover && options.anchor == Anchor::CENTER {
        return cover_rgba_into(source, source_pixels, target, target_pixels);
    }
    let sw = i128::from(source.width());
    let sh = i128::from(source.height());
    let tw = i128::from(target.width());
    let th = i128::from(target.height());
    let horizontal_inverse = (sw, tw);
    let vertical_inverse = (sh, th);
    let (nx, dx, ny, dy) = match options.mode {
        FitMode::Cover | FitMode::Contain => {
            let horizontal_is_smaller = tw * sh >= th * sw;
            let (n, d) = if horizontal_is_smaller == (options.mode == FitMode::Cover) {
                horizontal_inverse
            } else {
                vertical_inverse
            };
            (n, d, n, d)
        }
        FitMode::Stretch => (sw, tw, sh, th),
        FitMode::Native => (1, 1, 1, 1),
    };
    let x = AxisSpan::new(sw, tw, nx, dx, options.anchor.horizontal());
    let y = AxisSpan::new(sh, th, ny, dy, options.anchor.vertical());
    let fill = |bytes: &mut [u8]| {
        for pixel in bytes.as_chunks_mut::<4>().0.iter_mut() {
            *pixel = options.background;
        }
    };
    let (Some(x), Some(mut y)) = (x, y) else {
        fill(target_pixels);
        return Ok(());
    };

    let src_stride = source.width() as usize * 4;
    let dst_stride = target.width() as usize * 4;
    fill(&mut target_pixels[..y.start * dst_stride]);
    fill(&mut target_pixels[y.end * dst_stride..]);
    for row in target_pixels[y.start * dst_stride..y.end * dst_stride].chunks_exact_mut(dst_stride)
    {
        let start = y.samples.sample_and_advance() * src_stride;
        let src_row = source_pixels[start..start + src_stride].as_chunks::<4>().0;
        fill(&mut row[..x.start * 4]);
        fill(&mut row[x.end * 4..]);
        let mut samples = x.samples;
        for pixel in row[x.start * 4..x.end * 4]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
        {
            *pixel = src_row[samples.sample_and_advance()];
        }
    }
    Ok(())
}

pub fn fit_rgba(
    source: Extent,
    source_pixels: &[u8],
    target: Extent,
    options: FitOptions,
) -> Result<Vec<u8>, Error> {
    if source_pixels.len() != source.byte_len() {
        return Err(Error::FrameLength);
    }
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(target.byte_len())
        .map_err(|_| Error::AllocationFailed)?;
    buffer.resize(target.byte_len(), 0);
    fit_rgba_into(source, source_pixels, target, &mut buffer, options)?;
    Ok(buffer)
}
