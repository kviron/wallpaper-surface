#![cfg(feature = "font-raster")]
//! Self-authored tiny synthetic TrueType fixture. Generic seven-segment digit
//! rectangles are constructed here from original coordinates; no font asset.
fn u16be(v: u16, data: &mut Vec<u8>) {
    data.extend_from_slice(&v.to_be_bytes());
}
fn i16be(v: i16, data: &mut Vec<u8>) {
    data.extend_from_slice(&v.to_be_bytes());
}
fn u32be(v: u32, data: &mut Vec<u8>) {
    data.extend_from_slice(&v.to_be_bytes());
}
fn put16(b: &mut [u8], i: usize, v: i16) {
    b[i..i + 2].copy_from_slice(&v.to_be_bytes());
}
fn put32(b: &mut [u8], i: usize, v: u32) {
    b[i..i + 4].copy_from_slice(&v.to_be_bytes());
}
fn checksum(b: &[u8]) -> u32 {
    b.chunks(4)
        .map(|p| {
            let mut v = [0; 4];
            v[..p.len()].copy_from_slice(p);
            u32::from_be_bytes(v)
        })
        .fold(0, u32::wrapping_add)
}
fn glyph(rects: &[[i16; 4]]) -> Vec<u8> {
    if rects.is_empty() {
        return Vec::new();
    }
    let mut b = Vec::new();
    i16be(rects.len() as i16, &mut b);
    for (i, min) in [(0, true), (1, true), (2, false), (3, false)] {
        let v = if min {
            rects.iter().map(|r| r[i]).min().unwrap()
        } else {
            rects.iter().map(|r| r[i]).max().unwrap()
        };
        i16be(v, &mut b);
    }
    let mut points = Vec::new();
    for (i, &[x0, y0, x1, y1]) in rects.iter().enumerate() {
        u16be((i * 4 + 3) as u16, &mut b);
        points.extend([[x0, y0], [x0, y1], [x1, y1], [x1, y0]]);
    }
    u16be(0, &mut b); // no hint instructions
    b.extend(std::iter::repeat_n(1u8, points.len())); // on-curve, signed i16 deltas
    for axis in 0..2 {
        let mut last = 0i16;
        for p in &points {
            i16be(p[axis] - last, &mut b);
            last = p[axis];
        }
    }
    while b.len() % 2 != 0 {
        b.push(0);
    }
    b
}
/// A minimal parser fixture, not a distributed/installed font. `variant`
/// changes outline geometry without changing glyph advances.
pub fn synthetic_ttf(variant: bool) -> Vec<u8> {
    let seg = [
        [100, 620, 500, 700],
        [520, 380, 600, 600],
        [520, 100, 600, 320],
        [100, 20, 500, 100],
        [0, 100, 80, 320],
        [0, 380, 80, 600],
        [100, 320, 500, 400],
    ];
    let masks = [0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f];
    let mut glyf = Vec::new();
    let mut loca = Vec::new();
    u32be(0, &mut loca); // .notdef empty
    for m in masks {
        u32be(glyf.len() as u32, &mut loca);
        let rects: Vec<_> = seg
            .iter()
            .enumerate()
            .filter(|(i, _)| m & (1 << i) != 0)
            .map(|(_, r)| {
                let mut r = *r;
                if variant {
                    r[0] += 40;
                    r[2] += 40;
                }
                r
            })
            .collect();
        glyf.extend(glyph(&rects));
    }
    u32be(glyf.len() as u32, &mut loca);
    glyf.extend(glyph(&[[260, 440, 340, 520], [260, 180, 340, 260]]));
    u32be(glyf.len() as u32, &mut loca); // space empty
    u32be(glyf.len() as u32, &mut loca); // terminal offset
    let mut head = vec![0; 54];
    put32(&mut head, 0, 0x00010000);
    put32(&mut head, 4, 0x00010000);
    put32(&mut head, 12, 0x5f0f3cf5);
    put16(&mut head, 18, 1000);
    put16(&mut head, 40, 640);
    put16(&mut head, 42, 700);
    put16(&mut head, 46, 8);
    put16(&mut head, 48, 2);
    put16(&mut head, 50, 1);
    let mut hhea = vec![0; 36];
    put32(&mut hhea, 0, 0x00010000);
    put16(&mut hhea, 4, 800);
    put16(&mut hhea, 6, -200);
    put16(&mut hhea, 10, 700);
    put16(&mut hhea, 16, 640);
    put16(&mut hhea, 18, 1);
    put16(&mut hhea, 34, 13);
    let mut maxp = vec![0; 32];
    put32(&mut maxp, 0, 0x00010000);
    put16(&mut maxp, 4, 13);
    put16(&mut maxp, 6, 28);
    put16(&mut maxp, 8, 7);
    put16(&mut maxp, 14, 2);
    let mut hmtx = Vec::new();
    for i in 0..13 {
        u16be(if i == 12 { 350 } else { 700 }, &mut hmtx);
        i16be(0, &mut hmtx);
    }
    let mut cmap = Vec::new();
    u16be(0, &mut cmap);
    u16be(1, &mut cmap);
    u16be(3, &mut cmap);
    u16be(1, &mut cmap);
    u32be(12, &mut cmap);
    for w in [
        4u16,
        40,
        0,
        6,
        4,
        1,
        2,
        32,
        58,
        65535,
        0,
        32,
        48,
        65535,
        (-20i16) as u16,
        (-47i16) as u16,
        1,
        0,
        0,
        0,
    ] {
        u16be(w, &mut cmap);
    }
    let tables = [
        (*b"cmap", cmap),
        (*b"glyf", glyf),
        (*b"head", head),
        (*b"hhea", hhea),
        (*b"hmtx", hmtx),
        (*b"loca", loca),
        (*b"maxp", maxp),
    ];
    let mut out = Vec::new();
    u32be(0x00010000, &mut out);
    for w in [7u16, 64, 2, 48] {
        u16be(w, &mut out);
    }
    out.resize(12 + 16 * tables.len(), 0);
    let mut head_offset = 0usize;
    for (i, (tag, data)) in tables.iter().enumerate() {
        let off = out.len();
        let d = 12 + 16 * i;
        out[d..d + 4].copy_from_slice(tag);
        put32(&mut out, d + 4, checksum(data));
        put32(&mut out, d + 8, off as u32);
        put32(&mut out, d + 12, data.len() as u32);
        if tag == b"head" {
            head_offset = off;
        }
        out.extend_from_slice(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    let adjust = 0xb1b0afbau32.wrapping_sub(checksum(&out));
    put32(&mut out, head_offset + 8, adjust);
    out
}
