#![cfg(feature = "image-decode")]
#[allow(dead_code)]
mod media_fixture;
use media_fixture::*;
use wallpaper_surface_sdk::{
    Extent,
    media_image::{ImageDecodeBudget, StaticImageFormat},
    texture::{
        ContainerVersion, StorageFormat, TextureAsset, TextureBudget, TextureError, encoded::*,
    },
};
fn budget() -> EncodedTextureBudget {
    EncodedTextureBudget {
        stored_bytes: 4096,
        image: ImageDecodeBudget {
            encoded_bytes: 4096,
            width: 8,
            height: 8,
            work_bytes: 1024,
            decoder_alloc_bytes: 1_048_576,
        },
    }
}
#[test]
fn modern_encoded_png_jpeg_webp_envelopes_exact_and_old_raw_api_strict() {
    for (v, code, w, h, format, payload, expected) in [
        (
            3,
            13,
            2,
            2,
            StaticImageFormat::Png,
            png_rgba(),
            RGBA.to_vec(),
        ),
        (
            4,
            35,
            2,
            2,
            StaticImageFormat::WebP,
            webp_rgba(),
            RGBA.to_vec(),
        ),
        (
            4,
            2,
            4,
            4,
            StaticImageFormat::Jpeg,
            jpeg_gray(),
            [77, 77, 77, 255].repeat(16),
        ),
    ] {
        let bytes = encoded_tex(v, code, w, h, 0, 0, &payload);
        assert_eq!(
            TextureAsset::parse(&bytes, TextureBudget { rgba_bytes: 1024 }).unwrap_err(),
            TextureError::UnsupportedEncoding(code as i32)
        );
        let tex = EncodedTextureAsset::parse(&bytes, budget()).unwrap();
        assert_eq!(
            tex.container(),
            if v == 3 {
                ContainerVersion::B3
            } else {
                ContainerVersion::B4
            }
        );
        assert_eq!(tex.extent(), Extent::new(w, h).unwrap());
        assert_eq!(tex.flags(), 1);
        assert_eq!(tex.image_format(), format);
        assert_eq!(tex.storage(), StorageFormat::Raw);
        assert_eq!(tex.stored_payload(), payload);
        assert_eq!(tex.image_byte_len(), payload.len());
        assert_eq!(tex.to_resource(9).unwrap().pixels, expected);
    }
}
#[test]
fn encoded_envelope_bounds_and_actual_decoder_shape_are_strict() {
    let png = png_rgba();
    let bytes = encoded_tex(4, 13, 2, 2, 0, png.len() as u32, &png);
    assert!(matches!(
        EncodedTextureAsset::parse(
            &bytes,
            EncodedTextureBudget {
                stored_bytes: png.len() - 1,
                ..budget()
            }
        ),
        Err(EncodedTextureError::Budget)
    ));
    assert!(matches!(
        EncodedTextureAsset::parse(
            &bytes,
            EncodedTextureBudget {
                image: ImageDecodeBudget {
                    encoded_bytes: png.len() - 1,
                    ..budget().image
                },
                ..budget()
            }
        ),
        Err(EncodedTextureError::Budget)
    ));
    assert!(matches!(
        EncodedTextureAsset::parse(
            &bytes,
            EncodedTextureBudget {
                image: ImageDecodeBudget {
                    work_bytes: 15,
                    ..budget().image
                },
                ..budget()
            }
        ),
        Err(EncodedTextureError::Budget)
    ));
    let mismatch = encoded_tex(3, 13, 3, 2, 0, 0, &png);
    assert!(matches!(
        EncodedTextureAsset::parse(&mismatch, budget())
            .unwrap()
            .to_resource(1),
        Err(EncodedTextureError::DimensionMismatch)
    ));
    let wrong = encoded_tex(3, 2, 2, 2, 0, 0, &png);
    assert!(matches!(
        EncodedTextureAsset::parse(&wrong, budget())
            .unwrap()
            .to_resource(1),
        Err(EncodedTextureError::FormatMismatch)
    ));
    let animation = encoded_tex(3, 13, 2, 2, 0, 0, &apng());
    assert!(matches!(
        EncodedTextureAsset::parse(&animation, budget())
            .unwrap()
            .to_resource(1),
        Err(EncodedTextureError::UnsupportedAnimation)
    ));
    let unknown = encoded_tex(3, 25, 2, 2, 0, 0, &png);
    assert!(matches!(
        EncodedTextureAsset::parse(&unknown, budget()),
        Err(EncodedTextureError::Container(
            TextureError::UnsupportedEncoding(25)
        ))
    ));
    let declared = encoded_tex(3, 13, 2, 2, 0, png.len() as u32 + 1, &png);
    assert!(matches!(
        EncodedTextureAsset::parse(&declared, budget()),
        Err(EncodedTextureError::Container(
            TextureError::InvalidPayloadLength
        ))
    ));
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(matches!(
        EncodedTextureAsset::parse(&trailing, budget()),
        Err(EncodedTextureError::Container(TextureError::TrailingData))
    ));
    assert!(matches!(
        EncodedTextureAsset::parse(&bytes[..bytes.len() - 1], budget()),
        Err(EncodedTextureError::Container(TextureError::Truncated))
    ));
    let mut video = bytes.clone();
    video[63..67].copy_from_slice(&1u32.to_le_bytes());
    assert!(matches!(
        EncodedTextureAsset::parse(&video, budget()),
        Err(EncodedTextureError::Container(
            TextureError::UnsupportedVideo(1)
        ))
    ));
    let mut wrong_format = bytes.clone();
    wrong_format[18..22].copy_from_slice(&7u32.to_le_bytes());
    assert!(matches!(
        EncodedTextureAsset::parse(&wrong_format, budget()),
        Err(EncodedTextureError::WrongHeaderFormat)
    ));
}
#[cfg(feature = "texture-lz4")]
#[test]
fn lz4_storage_encoded_stream_distinct_from_rgba_work_budget() {
    let png = png_rgba();
    let packed = lz4_flex::block::compress(&png);
    let bytes = encoded_tex(4, 13, 2, 2, 1, png.len() as u32, &packed);
    let b = EncodedTextureBudget {
        stored_bytes: packed.len(),
        image: ImageDecodeBudget {
            encoded_bytes: png.len(),
            work_bytes: png.len() + 16,
            ..budget().image
        },
    };
    let tex = EncodedTextureAsset::parse(&bytes, b).unwrap();
    assert_eq!(tex.storage(), StorageFormat::Lz4);
    assert_eq!(tex.image_byte_len(), png.len());
    assert_eq!(tex.stored_payload(), packed);
    assert_eq!(tex.to_resource(1).unwrap().pixels, RGBA);
    assert!(matches!(
        EncodedTextureAsset::parse(
            &bytes,
            EncodedTextureBudget {
                image: ImageDecodeBudget {
                    work_bytes: png.len() + 15,
                    ..b.image
                },
                ..b
            }
        ),
        Err(EncodedTextureError::Budget)
    ));
    let malformed = encoded_tex(4, 13, 2, 2, 1, png.len() as u32, &[0, 0]);
    assert!(matches!(
        EncodedTextureAsset::parse(&malformed, b)
            .unwrap()
            .to_resource(1),
        Err(EncodedTextureError::Container(
            TextureError::InvalidCompressedData
        ))
    ));
}
#[cfg(not(feature = "texture-lz4"))]
#[test]
fn lz4_storage_is_explicitly_unavailable_without_feature() {
    let bytes = encoded_tex(3, 13, 2, 2, 1, 100, &[0, 0]);
    assert!(matches!(
        EncodedTextureAsset::parse(&bytes, budget()),
        Err(EncodedTextureError::Container(
            TextureError::UnsupportedCompression(1)
        ))
    ));
}
