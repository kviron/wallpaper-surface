#![cfg(feature = "animated-image")]
//! Original tiny synthetic color fixtures, no third-party media.
use image::{
    ExtendedColorType, ImageEncoder,
    codecs::{png::PngEncoder, webp::WebPEncoder},
};
pub const RED: [u8; 4] = [200, 30, 10, 255];
pub const GREEN: [u8; 4] = [20, 180, 30, 255];
pub const BLUE: [u8; 4] = [10, 40, 220, 255];
pub const CLEAR: [u8; 4] = [0; 4];
pub const TRANSLUCENT_BLUE: [u8; 4] = [10, 40, 220, 128];
fn crc(bytes: &[u8]) -> u32 {
    let mut value = !0u32;
    for &b in bytes {
        value ^= u32::from(b);
        for _ in 0..8 {
            value = (value >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(value & 1));
        }
    }
    !value
}
fn png_chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(name);
    out.extend(data);
    out.extend(crc(&out[start..]).to_be_bytes());
}
pub fn static_png(width: u32, color: [u8; 4]) -> Vec<u8> {
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(
            &color.repeat(width as usize),
            width,
            1,
            ExtendedColorType::Rgba8,
        )
        .unwrap();
    png
}
fn idat(width: u32, color: [u8; 4]) -> Vec<u8> {
    let png = static_png(width, color);
    let mut data = Vec::new();
    let mut pos = 8;
    while pos < png.len() {
        let n = u32::from_be_bytes(png[pos..pos + 4].try_into().unwrap()) as usize;
        if &png[pos + 4..pos + 8] == b"IDAT" {
            data.extend(&png[pos + 8..pos + 8 + n]);
        }
        pos += 12 + n;
    }
    assert!(!data.is_empty());
    data
}
pub fn apng(first_delay: u16) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend(2u32.to_be_bytes());
    ihdr.extend(1u32.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    png_chunk(&mut out, b"IHDR", &ihdr);
    let mut actl = 3u32.to_be_bytes().to_vec();
    actl.extend(0u32.to_be_bytes());
    png_chunk(&mut out, b"acTL", &actl);
    let mut sequence = 0u32;
    for (i, (width, x, color, delay, dispose)) in [
        (2u32, 0u32, RED, first_delay, 0u8),
        (1, 0, GREEN, 2, 2),
        (1, 1, BLUE, 3, 0),
    ]
    .into_iter()
    .enumerate()
    {
        let mut fc = sequence.to_be_bytes().to_vec();
        sequence += 1;
        for v in [width, 1, x, 0] {
            fc.extend(v.to_be_bytes());
        }
        fc.extend(delay.to_be_bytes());
        fc.extend(10u16.to_be_bytes());
        fc.extend([dispose, 0]);
        png_chunk(&mut out, b"fcTL", &fc);
        let frame = idat(width, color);
        if i == 0 {
            png_chunk(&mut out, b"IDAT", &frame);
        } else {
            let mut fd = sequence.to_be_bytes().to_vec();
            sequence += 1;
            fd.extend(frame);
            png_chunk(&mut out, b"fdAT", &fd);
        }
    }
    png_chunk(&mut out, b"IEND", &[]);
    out
}
fn gif_lzw(indices: &[u8]) -> Vec<u8> {
    // 2-bit palette, a clear code before each symbol keeps every code 3 bits.
    let mut bits = 0u32;
    let mut count = 0;
    let mut data = Vec::new();
    for code in indices.iter().flat_map(|&i| [4, i]).chain([5]) {
        bits |= u32::from(code) << count;
        count += 3;
        while count >= 8 {
            data.push(bits as u8);
            bits >>= 8;
            count -= 8;
        }
    }
    if count > 0 {
        data.push(bits as u8);
    }
    data
}
pub fn gif() -> Vec<u8> {
    let mut out = b"GIF89a".to_vec();
    out.extend([2, 0, 1, 0, 0x81, 0, 0]);
    out.extend(&RED[..3]);
    out.extend(&GREEN[..3]);
    out.extend(&BLUE[..3]);
    out.extend([0, 0, 0]);
    for (x, w, index, delay, dispose) in [
        (0u8, 2u8, 0u8, 10u8, 1u8),
        (0, 1, 1, 20, 3),
        (1, 1, 2, 30, 1),
    ] {
        out.extend([0x21, 0xf9, 4, dispose << 2, delay, 0, 0, 0]);
        out.extend([0x2c, x, 0, 0, 0, w, 0, 1, 0, 0]);
        let compressed = gif_lzw(&vec![index; w as usize]);
        out.extend([2, compressed.len() as u8]);
        out.extend(compressed);
        out.push(0);
    }
    out.push(0x3b);
    out
}
fn riff_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
    out.extend(tag);
    out.extend((payload.len() as u32).to_le_bytes());
    out.extend(payload);
    if !payload.len().is_multiple_of(2) {
        out.push(0);
    }
}
fn u24(out: &mut Vec<u8>, n: u32) {
    out.extend(&n.to_le_bytes()[..3]);
}
pub fn animated_webp() -> Vec<u8> {
    let mut body = b"WEBP".to_vec();
    let mut x = vec![0x12, 0, 0, 0];
    u24(&mut x, 3);
    u24(&mut x, 0);
    riff_chunk(&mut body, b"VP8X", &x);
    riff_chunk(&mut body, b"ANIM", &[0, 0, 0, 0, 0, 0]);
    for (x, width, color, delay, flag) in [
        (0u32, 4u32, RED, 100u32, 2u8),
        (0, 2, GREEN, 200, 3),
        (2, 2, TRANSLUCENT_BLUE, 300, 2),
    ] {
        let mut still = Vec::new();
        WebPEncoder::new_lossless(&mut still)
            .write_image(
                &color.repeat(width as usize),
                width,
                1,
                ExtendedColorType::Rgba8,
            )
            .unwrap();
        assert_eq!(&still[12..16], b"VP8L");
        let mut frame = Vec::new();
        for n in [x / 2, 0, width - 1, 0, delay] {
            u24(&mut frame, n);
        }
        frame.push(flag);
        frame.extend(&still[12..]);
        riff_chunk(&mut body, b"ANMF", &frame);
    }
    let mut out = b"RIFF".to_vec();
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body);
    out
}
