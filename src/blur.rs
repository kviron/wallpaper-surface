//! Deterministic reference CPU blur of display-referred straight RGBA8 pixels.
use crate::{Error, Extent};

/// Allocate a blurred image without modifying the source.
pub fn blur_rgba(source: &[u8], extent: Extent, radius: u32) -> Result<Vec<u8>, Error> {
    if source.len() != extent.byte_len() {
        return Err(Error::FrameLength);
    }
    let mut result = Vec::new();
    result
        .try_reserve_exact(extent.byte_len())
        .map_err(|_| Error::AllocationFailed)?;
    result.resize(extent.byte_len(), 0);
    blur_rgba_into(source, extent, radius, &mut result)?;
    Ok(result)
}

/// A square box kernel of radius pixels, clipped at image edges and
/// renormalized by the number of included pixels. RGB is alpha-weighted;
/// alpha is averaged. Radius zero is an exact byte-for-byte copy.
pub fn blur_rgba_into(
    source: &[u8],
    extent: Extent,
    radius: u32,
    destination: &mut [u8],
) -> Result<(), Error> {
    blur_rgba_into_workspace(source, extent, radius, destination, &mut Vec::new())
}
/// Shared reference kernel for callers that own reusable scratch storage.
pub(crate) fn blur_rgba_into_workspace(
    source: &[u8],
    extent: Extent,
    radius: u32,
    destination: &mut [u8],
    sums: &mut Vec<[u128; 4]>,
) -> Result<(), Error> {
    let len = extent.byte_len();
    if source.len() != len || destination.len() != len {
        return Err(Error::FrameLength);
    }
    if radius == 0 {
        destination.copy_from_slice(source);
        return Ok(());
    }

    let width = extent.width() as usize;
    let height = extent.height() as usize;
    let radius = radius as usize;
    let stride = width * 4;
    // One vertical accumulator per x. Max sum is 255*255 pixels per
    // sample times at most (u32::MAX)^2 samples; u128 is exact.
    // try_reserve_exact also rejects capacity overflow.
    if sums.capacity() < width {
        sums.try_reserve_exact(width - sums.len())
            .map_err(|_| Error::AllocationFailed)?;
    }
    sums.resize(width, [0; 4]);
    sums.fill([0; 4]);

    let row = |y: usize| &source[y * stride..(y + 1) * stride];
    for y in 0..=radius.min(height - 1) {
        update_row(row(y), radius, sums, true);
    }
    for y in 0..height {
        let vertical_count = window_count(y, height, radius) as u128;
        let output = &mut destination[y * stride..(y + 1) * stride];
        for (x, (sum, pixel)) in sums.iter().zip(output.as_chunks_mut::<4>().0).enumerate() {
            let count = vertical_count * window_count(x, width, radius) as u128;
            let alpha = round_div(sum[3], count) as u8;
            // Do not leak arbitrary hidden RGB into zero-alpha samples.
            *pixel = if alpha == 0 {
                [0; 4]
            } else {
                [
                    round_div(sum[0], sum[3]) as u8,
                    round_div(sum[1], sum[3]) as u8,
                    round_div(sum[2], sum[3]) as u8,
                    alpha,
                ]
            };
        }
        // Move the clipped vertical window one row. Each source row enters
        // once and exits at most once (each horizontal pass is linear).
        if y >= radius {
            update_row(row(y - radius), radius, sums, false);
        }
        let entering = y.saturating_add(radius).saturating_add(1);
        if entering < height {
            update_row(row(entering), radius, sums, true);
        }
    }
    Ok(())
}

#[inline]
fn window_count(center: usize, len: usize, radius: usize) -> usize {
    center.saturating_add(radius).min(len - 1) - center.saturating_sub(radius) + 1
}

#[inline]
fn round_div(n: u128, d: u128) -> u128 {
    (n + d / 2) / d
}

#[inline]
fn weighted(pixel: &[u8; 4]) -> [u64; 4] {
    let a = pixel[3] as u64;
    [
        pixel[0] as u64 * a,
        pixel[1] as u64 * a,
        pixel[2] as u64 * a,
        a,
    ]
}

/// Compute horizontal window sums, updating the vertical accumulators in
/// place. Horizontal maxima are <= (u32::MAX)*255*255, so u64 suffices.
fn update_row(row: &[u8], radius: usize, sums: &mut [[u128; 4]], add: bool) {
    let pixels = row.as_chunks::<4>().0;
    let width = pixels.len();
    let mut horizontal = [0u64; 4];

    for p in &pixels[..=radius.min(width - 1)] {
        for (sum, value) in horizontal.iter_mut().zip(weighted(p)) {
            *sum += value;
        }
    }
    for (x, vertical) in sums.iter_mut().enumerate() {
        for (sum, value) in vertical.iter_mut().zip(horizontal) {
            if add {
                *sum += value as u128;
            } else {
                *sum -= value as u128;
            }
        }
        if x >= radius {
            for (sum, value) in horizontal.iter_mut().zip(weighted(&pixels[x - radius])) {
                *sum -= value;
            }
        }
        let entering = x.saturating_add(radius).saturating_add(1);
        if entering < width {
            for (sum, value) in horizontal.iter_mut().zip(weighted(&pixels[entering])) {
                *sum += value;
            }
        }
    }
}
