use wallpaper_surface_sdk::{Completion, Extent, Surface, package::*, scene::*, texture::*};

const PIXELS: [u8; 8] = [255, 0, 0, 255, 0, 200, 0, 128];
fn fixture(version: &[u8; 9], b2: bool) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(version);
    out.extend_from_slice(b"TEXI0001\0");
    for word in [0u32, 0x23, 2, 1, 2, 1, 0] {
        out.extend_from_slice(&word.to_le_bytes());
    }
    out.extend_from_slice(if b2 { b"TEXB0002\0" } else { b"TEXB0001\0" });
    for word in [1u32, 1, 2, 1] {
        out.extend_from_slice(&word.to_le_bytes());
    }
    if b2 {
        for word in [0u32, 8] {
            out.extend_from_slice(&word.to_le_bytes());
        }
    }
    out.extend_from_slice(&8u32.to_le_bytes());
    out.extend_from_slice(&PIXELS);
    out
}
fn budget() -> TextureBudget {
    TextureBudget { rgba_bytes: 64 }
}
fn set_word(bytes: &mut [u8], position: usize, value: u32) {
    bytes[position..position + 4].copy_from_slice(&value.to_le_bytes());
}
fn expect(bytes: &[u8], error: TextureError) {
    assert!(
        matches!(Texture::parse(bytes,budget()),Err(e) if e==error),
        "expected {error:?}, got {:?}",
        Texture::parse(bytes, budget())
    );
}
#[test]
fn raw_supported_version_headers_and_borrowed_exact_pixels() {
    for (version, tag) in [
        (TextureVersion::V1, b"TEXV0001\0"),
        (TextureVersion::V2, b"TEXV0002\0"),
        (TextureVersion::V3, b"TEXV0003\0"),
        (TextureVersion::V4, b"TEXV0004\0"),
        (TextureVersion::V5, b"TEXV0005\0"),
    ] {
        for b2 in [false, true] {
            let bytes = fixture(tag, b2);
            let image = Texture::parse(&bytes, budget()).unwrap();
            assert_eq!(image.version(), version);
            assert_eq!(
                image.container(),
                if b2 {
                    ContainerVersion::B2
                } else {
                    ContainerVersion::B1
                }
            );
            assert_eq!(image.flags(), 0x23);
            assert_eq!(image.extent(), Extent::new(2, 1).unwrap());
            assert_eq!(image.pixels(), PIXELS);
            assert_eq!(
                image.pixels().as_ptr(),
                bytes[bytes.len() - PIXELS.len()..].as_ptr()
            );
            let resource = image.to_resource(77).unwrap();
            assert_eq!(resource.id, 77);
            assert_eq!(resource.pixels, PIXELS);
        }
    }
}
#[test]
fn every_truncated_prefix_and_trailing_section_rejected() {
    for b2 in [false, true] {
        let mut bytes = fixture(b"TEXV0005\0", b2);
        for prefix in 0..bytes.len() {
            expect(&bytes[..prefix], TextureError::Truncated);
        }
        bytes.extend_from_slice(b"TEXS0001\0");
        expect(&bytes, TextureError::TrailingData);
    }
}
#[test]
fn invalid_magic_versions_formats_flags_and_metadata_fail_closed() {
    let original = fixture(b"TEXV0005\0", false);
    let mut bytes = original.clone();
    bytes[8] = 1;
    expect(&bytes, TextureError::InvalidMagic);
    let mut bytes = original.clone();
    bytes[7] = b'6';
    expect(&bytes, TextureError::UnsupportedVersion);
    let mut bytes = original.clone();
    bytes[16] = b'2';
    expect(&bytes, TextureError::UnsupportedVersion);
    let mut bytes = original.clone();
    bytes[53] = b'3';
    expect(&bytes, TextureError::UnsupportedContainer);
    for id in [4, 6, 7, 8, 9, 99] {
        let mut bytes = original.clone();
        set_word(&mut bytes, 18, id);
        expect(&bytes, TextureError::UnsupportedFormat(id));
    }
    for flags in [4, 8, 16, 64, 128, 0x80000000] {
        let mut bytes = original.clone();
        set_word(&mut bytes, 22, flags);
        expect(&bytes, TextureError::UnsupportedFlags(flags));
    }
    let mut bytes = original.clone();
    set_word(&mut bytes, 42, 1);
    expect(&bytes, TextureError::UnsupportedMetadata(1));
}
#[test]
fn dimensions_counts_raw_lengths_and_grants_are_checked() {
    let original = fixture(b"TEXV0005\0", false);
    for (offset, value, error) in [
        (26, 0, TextureError::InvalidDimensions),
        (30, 0, TextureError::InvalidDimensions),
        (34, 3, TextureError::InvalidDimensions),
        (34, 1, TextureError::UnsupportedPadding),
        (55, 0, TextureError::UnsupportedImageCount(0)),
        (55, 2, TextureError::UnsupportedImageCount(2)),
        (59, 2, TextureError::UnsupportedMipCount(2)),
        (63, 1, TextureError::InvalidDimensions),
        (71, 7, TextureError::InvalidPayloadLength),
        (71, 9, TextureError::InvalidPayloadLength),
    ] {
        let mut bytes = original.clone();
        set_word(&mut bytes, offset, value);
        expect(&bytes, error);
    }
    let mut huge = original.clone();
    set_word(&mut huge, 26, u32::MAX);
    set_word(&mut huge, 30, u32::MAX);
    expect(&huge, TextureError::InvalidDimensions);
    assert!(matches!(
        Texture::parse(&original, TextureBudget { rgba_bytes: 7 }),
        Err(TextureError::BudgetExhausted)
    ));
    let mut b2 = fixture(b"TEXV0005\0", true);
    set_word(&mut b2, 71, 1);
    expect(&b2, TextureError::UnsupportedCompression(1));
    set_word(&mut b2, 71, 0);
    set_word(&mut b2, 75, 7);
    expect(&b2, TextureError::InvalidPayloadLength);
    set_word(&mut b2, 75, 0);
    assert_eq!(Texture::parse(&b2, budget()).unwrap().pixels(), PIXELS);
}
fn package(tex: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&8u32.to_le_bytes());
    b.extend_from_slice(b"PKGV0007");
    b.extend_from_slice(&1u32.to_le_bytes());
    let name = b"textures/fixture.tex";
    b.extend_from_slice(&(name.len() as u32).to_le_bytes());
    b.extend_from_slice(name);
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&(tex.len() as u32).to_le_bytes());
    b.extend_from_slice(tex);
    b
}
struct NoText;
impl TextRasterizer for NoText {
    fn rasterize(&mut self, _: u64, _: u32, _: &str) -> Result<Option<TextMask>, SceneError> {
        panic!("no text layer")
    }
}
#[test]
fn actual_pkg_texture_bytes_reach_scene_pixels_and_surface_lease() {
    let bytes = package(&fixture(b"TEXV0005\0", true));
    let p = Package::open(
        &bytes,
        IndexBudget {
            entries: 8,
            path_bytes: 128,
            index_bytes: 1024,
        },
    )
    .unwrap();
    let raw = p.asset("textures/fixture.tex").unwrap();
    let tex = Texture::parse(raw, budget()).unwrap();
    let extent = tex.extent();
    let scene = Scene::new(
        Manifest {
            version: VERSION,
            extent,
            layers: vec![Layer {
                id: 1,
                x: 0,
                y: 0,
                opacity: 255,
                content: Content::Image { resource: 10 },
            }],
            bindings: vec![],
        },
        vec![tex.to_resource(10).unwrap()],
    )
    .unwrap();
    let frame = scene.render(&mut NoText).unwrap();
    assert_eq!(frame.pixels, PIXELS);
    let surface = Surface::new(extent);
    let permit = surface.generation().unwrap();
    surface.publish(&permit, &frame.pixels).unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), PIXELS);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
}

fn block_fixture(format: u32, w: u32, h: u32, encoded: &[u8], b2: bool) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"TEXV0005\0TEXI0001\0");
    for word in [format, 0x20, w, h, w, h, 0] {
        out.extend_from_slice(&word.to_le_bytes());
    }
    out.extend_from_slice(if b2 { b"TEXB0002\0" } else { b"TEXB0001\0" });
    for word in [1u32, 1, w, h] {
        out.extend_from_slice(&word.to_le_bytes());
    }
    if b2 {
        for word in [0u32, encoded.len() as u32] {
            out.extend_from_slice(&word.to_le_bytes());
        }
    }
    out.extend_from_slice(&(encoded.len() as u32).to_le_bytes());
    out.extend_from_slice(encoded);
    out
}
fn color_block(a: u16, b: u16, codes: u32) -> [u8; 8] {
    let mut out = [0; 8];
    out[..2].copy_from_slice(&a.to_le_bytes());
    out[2..4].copy_from_slice(&b.to_le_bytes());
    out[4..].copy_from_slice(&codes.to_le_bytes());
    out
}
fn decode_fixture(id: u32, w: u32, h: u32, blocks: &[u8]) -> Vec<u8> {
    let data = block_fixture(id, w, h, blocks, true);
    let parsed = TextureAsset::parse(&data, TextureBudget { rgba_bytes: 4096 }).unwrap();
    assert_eq!(parsed.encoded(), blocks);
    assert_eq!(
        parsed.encoded().as_ptr(),
        data[data.len() - blocks.len()..].as_ptr()
    );
    assert_eq!(parsed.flags(), 0x20);
    parsed.to_resource(1).unwrap().pixels
}
#[test]
fn bc1_endpoint_order_four_colors_and_one_bit_alpha() {
    let four = color_block(0xf800, 0x001f, 0xe4e4e4e4);
    let pixels = decode_fixture(7, 4, 4, &four);
    assert_eq!(
        pixels,
        [
            255, 0, 0, 255, 0, 0, 255, 255, 170, 0, 85, 255, 85, 0, 170, 255
        ]
        .repeat(4)
    );
    let three = color_block(0x001f, 0xf800, 0xe4e4e4e4);
    assert_eq!(
        decode_fixture(7, 4, 4, &three),
        [0, 0, 255, 255, 255, 0, 0, 255, 128, 0, 128, 255, 0, 0, 0, 0].repeat(4)
    );
    let data = block_fixture(7, 4, 4, &four, false);
    let view = TextureAsset::parse(&data, budget()).unwrap();
    assert_eq!(view.format(), TextureFormat::Bc1);
    // Legacy raw API still refuses non-RGBA rather than returning blocks as pixels.
    assert!(matches!(
        Texture::parse(&data, budget()),
        Err(TextureError::UnsupportedFormat(7))
    ));
}
#[test]
fn bc2_explicit_alpha_and_forced_four_color_palette() {
    let mut block = vec![];
    block.extend_from_slice(&0xfedcba9876543210u64.to_le_bytes());
    block.extend_from_slice(&color_block(0x001f, 0xf800, 0xe4e4e4e4));
    let pixels = decode_fixture(6, 4, 4, &block);
    let rgb = [[0, 0, 255], [255, 0, 0], [85, 0, 170], [170, 0, 85]];
    for (i, p) in pixels.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(&p[..3], &rgb[i % 4]);
        assert_eq!(p[3], 17 * i as u8);
    }
}
#[test]
fn bc3_interpolated_alpha_both_modes_and_color_independence() {
    let codes = (0..16).fold(0u64, |acc, i| acc | ((i % 8) as u64) << (3 * i));
    for (a, b, expected) in [
        (255u8, 0u8, [255, 0, 219, 182, 146, 109, 73, 36]),
        (0, 255, [0, 255, 51, 102, 153, 204, 0, 255]),
    ] {
        let mut block = vec![a, b];
        block.extend_from_slice(&codes.to_le_bytes()[..6]);
        block.extend_from_slice(&color_block(0x001f, 0xf800, 0xe4e4e4e4));
        let pixels = decode_fixture(4, 4, 4, &block);
        let rgb = [[0, 0, 255], [255, 0, 0], [85, 0, 170], [170, 0, 85]];
        for (i, p) in pixels.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(&p[..3], &rgb[i % 4]);
            assert_eq!(p[3], expected[i % 8]);
        }
    }
}
#[test]
fn compressed_edge_blocks_exact_bounds_and_expanded_budget() {
    let a = color_block(0xf800, 0x001f, 0);
    let b = color_block(0x001f, 0xf800, 0);
    let data = [a, b].concat();
    let mut expected = Vec::new();
    for _ in 0..3 {
        expected.extend([255, 0, 0, 255].repeat(4));
        expected.extend_from_slice(&[0, 0, 255, 255]);
    }
    assert_eq!(decode_fixture(7, 5, 3, &data), expected);
    let bytes = block_fixture(7, 5, 3, &data, true);
    assert!(matches!(
        TextureAsset::parse(&bytes, TextureBudget { rgba_bytes: 59 }),
        Err(TextureError::BudgetExhausted)
    ));
    let view = TextureAsset::parse(&bytes, TextureBudget { rgba_bytes: 60 }).unwrap();
    assert_eq!(view.encoded().len(), 16);
    assert_eq!(view.to_resource(1).unwrap().pixels.len(), 60);
    let wrong = block_fixture(7, 5, 3, &data[..8], true);
    assert!(matches!(
        TextureAsset::parse(&wrong, budget()),
        Err(TextureError::InvalidPayloadLength)
    ));
    for prefix in 0..bytes.len() {
        assert!(matches!(
            TextureAsset::parse(&bytes[..prefix], budget()),
            Err(TextureError::Truncated)
        ));
    }
}

#[test]
fn bc_non_extreme_rgb565_two_dimensional_edges_and_equal_alpha_endpoints() {
    let a = (9u16 << 11) | (21 << 5) | 17;
    let b = (4u16 << 11) | (10 << 5) | 1;
    let block = color_block(a, b, 0xe4e4e4e4);
    assert_eq!(
        decode_fixture(7, 4, 4, &block),
        [
            74, 85, 140, 255, 33, 40, 8, 255, 60, 70, 96, 255, 47, 55, 52, 255
        ]
        .repeat(4)
    );
    let blocks = [
        color_block(0xf800, 0, 0),
        color_block(0x001f, 0, 0),
        color_block(0x07e0, 0, 0),
        color_block(0xffff, 0, 0),
    ]
    .concat();
    let mut expected = Vec::new();
    for y in 0..5 {
        for x in 0..5 {
            expected.extend_from_slice(&match (x == 4, y == 4) {
                (false, false) => [255, 0, 0, 255],
                (true, false) => [0, 0, 255, 255],
                (false, true) => [0, 255, 0, 255],
                (true, true) => [255, 255, 255, 255],
            });
        }
    }
    assert_eq!(decode_fixture(7, 5, 5, &blocks), expected);
    let indices = (0..16).fold(0u64, |acc, i| acc | ((i % 8) as u64) << (3 * i));
    let mut bc3 = vec![137, 137];
    bc3.extend_from_slice(&indices.to_le_bytes()[..6]);
    bc3.extend_from_slice(&color_block(0xf800, 0, 0));
    let decoded = decode_fixture(4, 4, 4, &bc3);
    assert_eq!(
        decoded
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[3])
            .collect::<Vec<_>>(),
        [137, 137, 137, 137, 137, 137, 0, 255].repeat(2)
    );
}

fn lz4_fixture(format: u32, width: u32, height: u32, decoded: u32, payload: &[u8]) -> Vec<u8> {
    let mut b = b"TEXV0005\0TEXI0001\0".to_vec();
    for word in [format, 0, width, height, width, height, 0] {
        b.extend_from_slice(&word.to_le_bytes());
    }
    b.extend_from_slice(b"TEXB0002\0");
    for word in [1, 1, width, height, 1, decoded, payload.len() as u32] {
        b.extend_from_slice(&word.to_le_bytes());
    }
    b.extend_from_slice(payload);
    b
}

#[test]
fn legacy_borrowed_wrapper_always_refuses_lz4() {
    let bytes = lz4_fixture(0, 2, 1, 8, &[0x80, 255, 0, 0, 255, 0, 200, 0, 128]);
    assert!(matches!(
        Texture::parse(&bytes, budget()),
        Err(TextureError::UnsupportedCompression(1))
    ));
    #[cfg(not(feature = "texture-lz4"))]
    assert!(matches!(
        TextureAsset::parse(&bytes, budget()),
        Err(TextureError::UnsupportedCompression(1))
    ));
}

#[cfg(feature = "texture-lz4")]
#[test]
fn independent_lz4_literal_and_match_decode_and_strict_length() {
    // Hand-authored raw LZ4 literal-only block, not a frame or prefixed size.
    let literal = lz4_fixture(0, 2, 1, 8, &[0x80, 255, 0, 0, 255, 0, 200, 0, 128]);
    let image = TextureAsset::parse(&literal, TextureBudget { rgba_bytes: 8 }).unwrap();
    assert_eq!(image.storage(), StorageFormat::Lz4);
    assert_eq!(image.texel_byte_len(), 8);
    assert_eq!(image.encoded(), &literal[literal.len() - 9..]);
    assert_eq!(image.to_resource(1).unwrap().pixels, PIXELS);
    assert!(matches!(
        image.texel_bytes().unwrap(),
        std::borrow::Cow::Owned(_)
    ));
    // One literal 0xAA, then offset=1 and 58 repeated bytes, then five literals.
    let repeated = lz4_fixture(
        0,
        4,
        4,
        64,
        &[0x1f, 0xaa, 1, 0, 39, 0x50, 0xaa, 0xaa, 0xaa, 0xaa, 0xaa],
    );
    let image = TextureAsset::parse(&repeated, budget()).unwrap();
    let mut witness = [0; 64];
    assert_eq!(
        lz4_flex::block::decompress_into(image.encoded(), &mut witness).unwrap(),
        64
    );
    assert_eq!(image.to_resource(2).unwrap().pixels, vec![0xaa; 64]);
    assert_eq!(image.encoded().len(), 11);
    for n in 0..repeated.len() {
        assert!(TextureAsset::parse(&repeated[..n], budget()).is_err());
    }
    let mut trailing = repeated.clone();
    trailing.push(0);
    assert!(matches!(
        TextureAsset::parse(&trailing, budget()),
        Err(TextureError::TrailingData)
    ));
    for size in [0, 63, 65, u32::MAX] {
        assert!(matches!(
            TextureAsset::parse(
                &lz4_fixture(0, 4, 4, size, &[0x50, 1, 2, 3, 4, 5]),
                budget()
            ),
            Err(TextureError::InvalidPayloadLength)
        ));
    }
    let malformed: &[&[u8]] = &[
        &[0x10, 0x55, 0, 0],
        &[0x10, 0x55, 2, 0],
        &[0x50, 1, 2, 3, 4, 5],
        &[0xff],
        &[0x1f, 0x55, 1, 0, 255, 255, 1, 0x50, 1, 2, 3, 4, 5],
    ];
    for payload in malformed {
        let bytes = lz4_fixture(0, 4, 4, 64, payload);
        let image = TextureAsset::parse(&bytes, budget()).unwrap();
        assert!(matches!(
            image.to_resource(3),
            Err(TextureError::InvalidCompressedData)
        ));
    }
}

#[cfg(feature = "texture-lz4")]
#[test]
fn lz4_bc_blocks_separate_gpu_payload_and_bound_cpu_peak() {
    let block = [0, 248, 0, 0, 0, 0, 0, 0];
    let payload = [0x80, 0, 248, 0, 0, 0, 0, 0, 0];
    let bytes = lz4_fixture(7, 4, 4, 8, &payload);
    assert!(matches!(
        TextureAsset::parse(&bytes, TextureBudget { rgba_bytes: 71 }),
        Err(TextureError::BudgetExhausted)
    ));
    let image = TextureAsset::parse(&bytes, TextureBudget { rgba_bytes: 72 }).unwrap();
    assert_eq!(image.encoded(), payload);
    assert_eq!(image.texel_bytes().unwrap().as_ref(), block);
    assert_eq!(
        image.to_resource(5).unwrap().pixels,
        [255, 0, 0, 255].repeat(16)
    );
    // 1x1 still needs full BC block storage, even though its RGBA output is 4 bytes.
    let edge = lz4_fixture(7, 1, 1, 8, &payload);
    assert!(matches!(
        TextureAsset::parse(&edge, TextureBudget { rgba_bytes: 11 }),
        Err(TextureError::BudgetExhausted)
    ));
    assert_eq!(
        TextureAsset::parse(&edge, TextureBudget { rgba_bytes: 12 })
            .unwrap()
            .to_resource(1)
            .unwrap()
            .pixels,
        [255, 0, 0, 255]
    );
}

#[allow(clippy::too_many_arguments)] // Explicit binary format fields in synthetic fixture.
fn modern_fixture(
    b4: bool,
    format: u32,
    width: u32,
    height: u32,
    encoding: i32,
    video: u32,
    compression: u32,
    decoded: u32,
    payload: &[u8],
) -> Vec<u8> {
    let mut b = b"TEXV0005\0TEXI0001\0".to_vec();
    for word in [format, 0, width, height, width, height, 0] {
        b.extend_from_slice(&word.to_le_bytes());
    }
    b.extend_from_slice(if b4 { b"TEXB0004\0" } else { b"TEXB0003\0" });
    b.extend_from_slice(&1u32.to_le_bytes());
    b.extend_from_slice(&encoding.to_le_bytes());
    if b4 {
        b.extend_from_slice(&video.to_le_bytes());
    }
    for word in [1, width, height, compression, decoded, payload.len() as u32] {
        b.extend_from_slice(&word.to_le_bytes());
    }
    b.extend_from_slice(payload);
    b
}
#[test]
fn modern_raw_nonvideo_texb3_b4_and_grayscale_channel() {
    for b4 in [false, true] {
        let bytes = modern_fixture(b4, 0, 2, 1, -1, 0, 0, 0, &PIXELS);
        let texture = TextureAsset::parse(&bytes, budget()).unwrap();
        assert_eq!(
            texture.container(),
            if b4 {
                ContainerVersion::B4
            } else {
                ContainerVersion::B3
            }
        );
        assert_eq!(texture.to_resource(1).unwrap().pixels, PIXELS);
        assert!(matches!(
            Texture::parse(&bytes, budget()),
            Err(TextureError::UnsupportedContainer)
        ));
        for n in 0..bytes.len() {
            assert!(TextureAsset::parse(&bytes[..n], budget()).is_err());
        }
        let mut trailing = bytes;
        trailing.push(0);
        assert!(matches!(
            TextureAsset::parse(&trailing, budget()),
            Err(TextureError::TrailingData)
        ));
        let bc = modern_fixture(b4, 7, 4, 4, -1, 0, 0, 8, &[0, 248, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            TextureAsset::parse(&bc, budget())
                .unwrap()
                .to_resource(1)
                .unwrap()
                .pixels,
            [255, 0, 0, 255].repeat(16)
        );
        let r8 = modern_fixture(b4, 9, 3, 1, -1, 0, 0, 3, &[0, 128, 255]);
        let gray = TextureAsset::parse(&r8, TextureBudget { rgba_bytes: 12 }).unwrap();
        assert_eq!(gray.format(), TextureFormat::R8);
        assert_eq!(gray.encoded(), [0, 128, 255]);
        assert_eq!(
            gray.to_resource(1).unwrap().pixels,
            [0, 0, 0, 255, 128, 128, 128, 255, 255, 255, 255, 255]
        );
        for encoding in [0, 2, 13, 35, -2] {
            assert!(
                matches!(TextureAsset::parse(&modern_fixture(b4,0,2,1,encoding,0,0,0,&PIXELS),budget()),Err(TextureError::UnsupportedEncoding(n)) if n==encoding)
            );
        }
    }
    for video in [1, 2, u32::MAX] {
        assert!(
            matches!(TextureAsset::parse(&modern_fixture(true,0,2,1,-1,video,0,0,&PIXELS),budget()),Err(TextureError::UnsupportedVideo(n)) if n==video)
        );
    }
    assert!(matches!(
        TextureAsset::parse(
            &modern_fixture(false, 8, 2, 1, -1, 0, 0, 0, &[1, 2, 3, 4]),
            budget()
        ),
        Err(TextureError::UnsupportedFormat(8))
    ));
}
#[cfg(feature = "texture-lz4")]
#[test]
fn modern_lz4_gray_exact_peak_and_bc_storage() {
    let bytes = modern_fixture(true, 9, 2, 1, -1, 0, 1, 2, &[0x20, 17, 99]);
    assert!(matches!(
        TextureAsset::parse(&bytes, TextureBudget { rgba_bytes: 9 }),
        Err(TextureError::BudgetExhausted)
    ));
    let image = TextureAsset::parse(&bytes, TextureBudget { rgba_bytes: 10 }).unwrap();
    assert_eq!(
        image.to_resource(1).unwrap().pixels,
        [17, 17, 17, 255, 99, 99, 99, 255]
    );
    let bytes = modern_fixture(
        false,
        7,
        4,
        4,
        -1,
        0,
        1,
        8,
        &[0x80, 0, 248, 0, 0, 0, 0, 0, 0],
    );
    let image = TextureAsset::parse(&bytes, TextureBudget { rgba_bytes: 72 }).unwrap();
    assert_eq!(
        image.to_resource(1).unwrap().pixels,
        [255, 0, 0, 255].repeat(16)
    );
}

fn mip_fixture(format: u32, levels: &[(u32, u32, &[u8])]) -> Vec<u8> {
    let (width, height, _) = levels[0];
    let mut b = b"TEXV0005\0TEXI0001\0".to_vec();
    for word in [format, 0, width, height, width, height, 0] {
        b.extend_from_slice(&word.to_le_bytes());
    }
    b.extend_from_slice(b"TEXB0004\0");
    for word in [1u32, u32::MAX, 0, levels.len() as u32] {
        b.extend_from_slice(&word.to_le_bytes());
    }
    for (w, h, payload) in levels {
        for word in [*w, *h, 0, payload.len() as u32, payload.len() as u32] {
            b.extend_from_slice(&word.to_le_bytes());
        }
        b.extend_from_slice(payload);
    }
    b
}
#[test]
fn canonical_mip_chain_metadata_odd_dimensions_partial_and_exact_bc_blocks() {
    let a = [12u8; 60];
    let b = [34u8; 8];
    let c = [56u8; 4];
    let bytes = mip_fixture(0, &[(5, 3, &a), (2, 1, &b), (1, 1, &c)]);
    let budget = MipBudget {
        texture: TextureBudget { rgba_bytes: 60 },
        levels: 3,
    };
    let chain = TextureMipChain::parse(&bytes, budget).unwrap();
    assert_eq!(
        (
            chain.levels().len(),
            chain.stored_bytes(),
            chain.decoded_rgba_bytes()
        ),
        (3, 72, 72)
    );
    for (level, expected) in chain
        .levels()
        .iter()
        .zip([a.as_slice(), b.as_slice(), c.as_slice()])
    {
        assert_eq!(level.encoded(), expected);
        assert_eq!(level.to_resource(1).unwrap().pixels, expected);
        let offset = level.encoded().as_ptr() as usize - bytes.as_ptr() as usize;
        assert!(offset + expected.len() <= bytes.len());
    }
    assert!(matches!(
        TextureAsset::parse(&bytes, budget.texture),
        Err(TextureError::UnsupportedMipCount(3))
    ));
    let partial = mip_fixture(0, &[(5, 3, &a), (2, 1, &b)]);
    assert_eq!(
        TextureMipChain::parse(&partial, budget)
            .unwrap()
            .levels()
            .len(),
        2
    );
    assert!(matches!(
        TextureMipChain::parse(
            &bytes,
            MipBudget {
                levels: 2,
                ..budget
            }
        ),
        Err(TextureError::BudgetExhausted)
    ));
    assert!(matches!(
        TextureMipChain::parse(
            &bytes,
            MipBudget {
                texture: TextureBudget { rgba_bytes: 59 },
                ..budget
            }
        ),
        Err(TextureError::BudgetExhausted)
    ));
    for n in 0..bytes.len() {
        assert!(TextureMipChain::parse(&bytes[..n], budget).is_err());
    }
    let mut invalid = bytes.clone();
    invalid.push(0);
    assert!(matches!(
        TextureMipChain::parse(&invalid, budget),
        Err(TextureError::TrailingData)
    ));
    let invalid = mip_fixture(0, &[(5, 3, &a), (1, 2, &b)]);
    assert!(matches!(
        TextureMipChain::parse(&invalid, budget),
        Err(TextureError::InvalidDimensions)
    ));
    let invalid = mip_fixture(0, &[(5, 3, &a), (2, 1, &b), (1, 1, &c), (1, 1, &c)]);
    assert!(matches!(
        TextureMipChain::parse(
            &invalid,
            MipBudget {
                levels: 4,
                ..budget
            }
        ),
        Err(TextureError::UnsupportedMipCount(4))
    ));
    let block = [0, 248, 0, 0, 0, 0, 0, 0];
    let large = block.repeat(2);
    let bc = mip_fixture(
        7,
        &[
            (8, 4, &large),
            (4, 2, &block),
            (2, 1, &block),
            (1, 1, &block),
        ],
    );
    let bc = TextureMipChain::parse(
        &bc,
        MipBudget {
            texture: TextureBudget { rgba_bytes: 128 },
            levels: 4,
        },
    )
    .unwrap();
    assert_eq!((bc.stored_bytes(), bc.decoded_rgba_bytes()), (40, 172));
    for (level, count) in bc.levels().iter().zip([32, 8, 2, 1]) {
        assert_eq!(
            level.to_resource(1).unwrap().pixels,
            [255, 0, 0, 255].repeat(count)
        );
    }
}
