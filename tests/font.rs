#![cfg(feature = "font-raster")]
mod font_fixture;
use font_fixture::synthetic_ttf;
use std::time::Duration;
use wallpaper_surface_sdk::{
    Extent,
    dynamics::{Binding, ClockInput, TextFormat, Tick},
    font::{FontBudget, FontError, FontRasterizer},
    scene::*,
};
fn budget() -> FontBudget {
    FontBudget {
        fonts: 1,
        font_bytes: 4096,
        glyphs_per_run: 8,
        size_px: 40,
        width: 120,
        height: 40,
        working_bytes: 32768,
    }
}
#[test]
fn actual_synthetic_outline_clock_mask_and_scoped_font_revision() {
    let bytes = synthetic_ttf(false);
    let mut raster = FontRasterizer::new(budget());
    raster.set_font(7, bytes.clone()).unwrap();
    let first_revision = raster.revision();
    assert_ne!(first_revision, 0);
    assert_eq!(raster.retained_font_bytes(), bytes.len());
    let zero = raster.rasterize_checked(7, 20, "0").unwrap().unwrap();
    let one = raster.rasterize_checked(7, 20, "1").unwrap().unwrap();
    assert_eq!(zero.extent, Extent::new(14, 20).unwrap());
    assert_eq!(one.extent, zero.extent);
    assert_eq!(zero.coverage[2 * 14 + 4], 255);
    assert_eq!(one.coverage[2 * 14 + 4], 0);
    assert_eq!(zero.coverage[9 * 14 + 5], 0);
    assert_ne!(zero.coverage, one.coverage);
    assert_eq!(zero.coverage[3 * 14 + 4], 153);
    assert!(raster.rasterize_checked(7, 20, " ").unwrap().is_none());
    let result = raster
        .rasterize_checked(7, 20, "00:00:00")
        .unwrap()
        .unwrap();
    assert_eq!(result.extent, Extent::new(112, 20).unwrap());
    let mut scene = Scene::new(
        Manifest {
            version: VERSION,
            extent: Extent::new(112, 20).unwrap(),
            layers: vec![Layer {
                id: 1,
                x: 0,
                y: 0,
                opacity: 255,
                content: Content::Text {
                    font: 7,
                    size_px: 20,
                    color: [200, 50, 100, 255],
                    text: String::new(),
                },
            }],
            bindings: vec![Binding::Text {
                layer: 1,
                format: TextFormat::Clock24 { seconds: true },
            }],
        },
        vec![],
    )
    .unwrap();
    let input = |ms| ClockInput {
        utc_millis: ms,
        offset_minutes: 0,
        monotonic: Duration::from_millis(ms as u64),
    };
    scene.tick(input(0), Tick::Frame).unwrap();
    let a = scene.render(&mut raster).unwrap();
    assert_eq!(
        &a.pixels[(2 * 112 + 4) * 4..(2 * 112 + 4) * 4 + 4],
        &[200, 50, 100, 255]
    );
    scene.tick(input(1000), Tick::Frame).unwrap();
    let b = scene.render(&mut raster).unwrap();
    assert_ne!(a.pixels, b.pixels);
    assert_eq!(
        &b.pixels[(2 * 112 + 7 * 14 + 4) * 4..(2 * 112 + 7 * 14 + 4) * 4 + 4],
        &[0, 0, 0, 0]
    );
    assert_eq!(raster.set_font(7, vec![0; 5]), Err(FontError::InvalidFont));
    assert_eq!(raster.revision(), first_revision);
    assert_eq!(
        raster
            .rasterize_checked(7, 20, "0")
            .unwrap()
            .unwrap()
            .coverage,
        zero.coverage
    );
    let mut second = FontRasterizer::new(budget());
    second.set_font(7, synthetic_ttf(true)).unwrap();
    let second_revision = second.revision();
    assert_ne!(second_revision, first_revision);
    let mut painter = ScenePainter::new(PainterBudget {
        glyph_entries: 2,
        glyph_bytes: 4480,
    });
    let before = painter
        .render(&scene, &mut raster, first_revision)
        .unwrap()
        .pixels
        .to_vec();
    assert_eq!(before, b.pixels);
    let switched = painter
        .render(&scene, &mut second, second_revision)
        .unwrap()
        .pixels
        .to_vec();
    assert_ne!(switched, before);
    let back = painter
        .render(&scene, &mut raster, first_revision)
        .unwrap()
        .pixels
        .to_vec();
    assert_eq!(back, before);
    raster.set_font(7, synthetic_ttf(true)).unwrap();
    let replaced_revision = raster.revision();
    assert_ne!(replaced_revision, first_revision);
    assert_ne!(replaced_revision, second_revision);
    assert_ne!(
        raster
            .rasterize_checked(7, 20, "0")
            .unwrap()
            .unwrap()
            .coverage,
        zero.coverage
    );
    assert!(raster.remove_font(7).unwrap());
    assert_eq!((raster.font_count(), raster.retained_font_bytes()), (0, 0));
    assert_ne!(raster.revision(), replaced_revision);
    assert_eq!(
        raster.rasterize_checked(7, 20, "0").unwrap_err(),
        FontError::MissingFont
    );
}
#[test]
fn font_admission_and_layout_limits_are_explicit() {
    let bytes = synthetic_ttf(false);
    let mut small = FontRasterizer::new(FontBudget {
        font_bytes: bytes.len() - 1,
        ..budget()
    });
    assert_eq!(small.set_font(7, bytes.clone()), Err(FontError::Budget));
    let mut raster = FontRasterizer::new(budget());
    raster.set_font(7, bytes.clone()).unwrap();
    assert_eq!(raster.set_font(8, bytes.clone()), Err(FontError::Budget));
    for (size, text, error) in [
        (0, "0", FontError::Budget),
        (41, "0", FontError::Budget),
        (20, "000000000", FontError::Budget),
        (20, "🙂", FontError::UnsupportedText),
        (20, "\n", FontError::UnsupportedText),
        (20, "A", FontError::MissingGlyph),
        (20, "Я", FontError::MissingGlyph),
        (40, "00:00:00", FontError::Budget),
    ] {
        assert_eq!(raster.rasterize_checked(7, size, text).unwrap_err(), error);
    }
    let mut scratch = FontRasterizer::new(FontBudget {
        working_bytes: 20,
        ..budget()
    });
    scratch.set_font(7, bytes).unwrap();
    assert_eq!(
        scratch.rasterize_checked(7, 20, "0").unwrap_err(),
        FontError::Budget
    );
}
