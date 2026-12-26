#![cfg(feature = "image-decode")]
mod media_fixture;
use media_fixture::*;
use wallpaper_surface_sdk::{Completion, Extent, Surface, media_image::*, scene::*};
fn budget() -> ImageDecodeBudget {
    ImageDecodeBudget {
        encoded_bytes: 4096,
        width: 8,
        height: 8,
        work_bytes: 1024,
        decoder_alloc_bytes: 1_048_576,
    }
}
#[test]
fn host_static_formats_decode_and_flow_to_typed_scene_and_surface() {
    let png = decode_display_encoded(&png_rgba(), StaticImageFormat::Png, 1, budget()).unwrap();
    let webp = decode_display_encoded(&webp_rgba(), StaticImageFormat::WebP, 2, budget()).unwrap();
    let jpg = decode_display_encoded(&jpeg_gray(), StaticImageFormat::Jpeg, 3, budget()).unwrap();
    assert_eq!(png.pixels, RGBA);
    assert_eq!(webp.pixels, RGBA);
    assert_eq!(jpg.pixels, [77, 77, 77, 255].repeat(16));
    let la =
        decode_display_encoded(&gray_alpha_png(), StaticImageFormat::Png, 4, budget()).unwrap();
    assert_eq!(la.pixels, [33, 33, 33, 128, 91, 91, 91, 255]);
    let extent = Extent::new(8, 4).unwrap();
    let layers = [(1, 0), (2, 2), (3, 4)]
        .into_iter()
        .map(|(id, x)| Layer {
            id,
            x,
            y: 0,
            opacity: 255,
            content: Content::Image { resource: id },
        })
        .collect();
    let scene = Scene::new(
        Manifest {
            version: VERSION,
            extent,
            layers,
            bindings: vec![],
        },
        vec![png, webp, jpg],
    )
    .unwrap();
    struct NoText;
    impl TextRasterizer for NoText {
        fn rasterize(&mut self, _: u64, _: u32, _: &str) -> Result<Option<TextMask>, SceneError> {
            panic!("no strings")
        }
    }
    let rendered = scene.render(&mut NoText).unwrap();
    let surface = Surface::new(extent);
    surface
        .publish(&surface.generation().unwrap(), &rendered.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(
        &lease.pixels()[..16],
        &RGBA[..8]
            .iter()
            .chain(RGBA[..8].iter())
            .copied()
            .collect::<Vec<_>>()
    );
    assert_eq!(&lease.pixels()[16..32], &[77, 77, 77, 255].repeat(4));
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
}
#[test]
fn explicit_refusals_for_animated_oriented_high_depth_and_budgets() {
    let bytes = png_rgba();
    assert!(matches!(
        decode_display_encoded(&bytes, StaticImageFormat::WebP, 1, budget()),
        Err(ImageDecodeError::FormatMismatch)
    ));
    assert!(matches!(
        decode_display_encoded(
            &bytes,
            StaticImageFormat::Png,
            1,
            ImageDecodeBudget {
                encoded_bytes: bytes.len() - 1,
                ..budget()
            }
        ),
        Err(ImageDecodeError::Budget)
    ));
    assert!(matches!(
        decode_display_encoded(
            &bytes,
            StaticImageFormat::Png,
            1,
            ImageDecodeBudget {
                width: 1,
                ..budget()
            }
        ),
        Err(ImageDecodeError::Budget)
    ));
    assert!(matches!(
        decode_display_encoded(
            &bytes,
            StaticImageFormat::Png,
            1,
            ImageDecodeBudget {
                work_bytes: 15,
                ..budget()
            }
        ),
        Err(ImageDecodeError::Budget)
    ));
    assert!(matches!(
        decode_display_encoded(
            &gray_alpha_png(),
            StaticImageFormat::Png,
            1,
            ImageDecodeBudget {
                work_bytes: 11,
                ..budget()
            }
        ),
        Err(ImageDecodeError::Budget)
    ));
    assert!(matches!(
        decode_display_encoded(
            &bytes,
            StaticImageFormat::Png,
            1,
            ImageDecodeBudget {
                decoder_alloc_bytes: 1,
                ..budget()
            }
        ),
        Err(ImageDecodeError::Budget)
    ));
    assert!(matches!(
        decode_display_encoded(&png16(), StaticImageFormat::Png, 1, budget()),
        Err(ImageDecodeError::UnsupportedColor)
    ));
    assert!(matches!(
        decode_display_encoded(&apng(), StaticImageFormat::Png, 1, budget()),
        Err(ImageDecodeError::UnsupportedAnimation)
    ));
    assert!(matches!(
        decode_display_encoded(&animated_webp(), StaticImageFormat::WebP, 1, budget()),
        Err(ImageDecodeError::UnsupportedAnimation)
    ));
    assert!(matches!(
        decode_display_encoded(&oriented_jpeg(), StaticImageFormat::Jpeg, 1, budget()),
        Err(ImageDecodeError::UnsupportedOrientation)
    ));
    assert!(
        decode_display_encoded(
            &bytes[..bytes.len() / 2],
            StaticImageFormat::Png,
            1,
            budget()
        )
        .is_err()
    );
}
