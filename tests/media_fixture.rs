#![cfg(feature = "image-decode")]
//! Only self-authored synthetic color pixels are encoded here.
use image::{
    ExtendedColorType, ImageEncoder,
    codecs::{jpeg::JpegEncoder, png::PngEncoder, webp::WebPEncoder},
};
pub const RGBA: [u8; 16] = [
    220, 20, 10, 255, 1, 160, 40, 128, 0, 20, 240, 64, 80, 40, 12, 255,
];
pub fn png_rgba() -> Vec<u8> {
    let mut b = Vec::new();
    PngEncoder::new(&mut b)
        .write_image(&RGBA, 2, 2, ExtendedColorType::Rgba8)
        .unwrap();
    b
}
pub fn webp_rgba() -> Vec<u8> {
    let mut b = Vec::new();
    WebPEncoder::new_lossless(&mut b)
        .write_image(&RGBA, 2, 2, ExtendedColorType::Rgba8)
        .unwrap();
    b
}
pub fn jpeg_gray() -> Vec<u8> {
    let mut b = Vec::new();
    JpegEncoder::new_with_quality(&mut b, 100)
        .write_image(&[77; 16], 4, 4, ExtendedColorType::L8)
        .unwrap();
    b
}
pub fn gray_alpha_png() -> Vec<u8> {
    let mut b = Vec::new();
    PngEncoder::new(&mut b)
        .write_image(&[33, 128, 91, 255], 2, 1, ExtendedColorType::La8)
        .unwrap();
    b
}
pub fn png16() -> Vec<u8> {
    let mut b = Vec::new();
    PngEncoder::new(&mut b)
        .write_image(&0x1234u16.to_ne_bytes(), 1, 1, ExtendedColorType::L16)
        .unwrap();
    b
}
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320u32 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}
fn png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}
pub fn apng() -> Vec<u8> {
    let png = png_rgba();
    let mut b = png[..33].to_vec();
    png_chunk(&mut b, b"acTL", &[0, 0, 0, 1, 0, 0, 0, 0]);
    let mut f = Vec::new();
    for v in [0u32, 2, 2, 0, 0] {
        f.extend_from_slice(&v.to_be_bytes());
    }
    f.extend_from_slice(&[0, 1, 0, 30, 0, 0]);
    png_chunk(&mut b, b"fcTL", &f);
    b.extend_from_slice(&png[33..]);
    b
}
fn webp_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(tag);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    if data.len() & 1 != 0 {
        out.push(0);
    }
}
pub fn animated_webp() -> Vec<u8> {
    let source = webp_rgba();
    let mut pos = 12;
    let mut lossless = None;
    while pos + 8 <= source.len() {
        let n = u32::from_le_bytes(source[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let end = pos + 8 + n;
        if &source[pos..pos + 4] == b"VP8L" {
            lossless = Some(&source[pos..end + (n & 1)]);
            break;
        }
        pos = end + (n & 1);
    }
    let mut b = b"RIFF\0\0\0\0WEBP".to_vec();
    webp_chunk(&mut b, b"VP8X", &[0x12, 0, 0, 0, 1, 0, 0, 1, 0, 0]);
    webp_chunk(&mut b, b"ANIM", &[0, 0, 0, 0, 0, 0]);
    let mut frame = vec![0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 33, 0, 0, 2];
    frame.extend_from_slice(lossless.unwrap());
    webp_chunk(&mut b, b"ANMF", &frame);
    let size = (b.len() - 8) as u32;
    b[4..8].copy_from_slice(&size.to_le_bytes());
    b
}
pub fn oriented_jpeg() -> Vec<u8> {
    let jpg = jpeg_gray();
    let mut exif = b"Exif\0\0II\x2a\0\x08\0\0\0".to_vec();
    exif.extend_from_slice(&[1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0]);
    let mut b = jpg[..2].to_vec();
    b.extend_from_slice(&[0xff, 0xe1]);
    b.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
    b.extend_from_slice(&exif);
    b.extend_from_slice(&jpg[2..]);
    b
}
/// Self-authored modern encoded TEX envelope; actual image codec bytes are
/// generated from original pixels, never copied from a Workshop asset.
#[allow(dead_code)]
pub fn encoded_tex(
    version: u8,
    encoding: u32,
    width: u32,
    height: u32,
    compression: u32,
    declared: u32,
    payload: &[u8],
) -> Vec<u8> {
    let mut b = b"TEXV0005\0TEXI0001\0".to_vec();
    for w in [0u32, 1, width, height, width, height, 0] {
        b.extend_from_slice(&w.to_le_bytes());
    }
    b.extend_from_slice(b"TEXB0000\0");
    let last = b.len() - 2;
    b[last] = b'0' + version;
    for w in [1u32, encoding] {
        b.extend_from_slice(&w.to_le_bytes());
    }
    if version == 4 {
        b.extend_from_slice(&0u32.to_le_bytes());
    }
    for w in [
        1u32,
        width,
        height,
        compression,
        declared,
        payload.len() as u32,
    ] {
        b.extend_from_slice(&w.to_le_bytes());
    }
    b.extend_from_slice(payload);
    b
}
