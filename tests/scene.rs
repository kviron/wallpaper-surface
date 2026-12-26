use std::time::Duration;
use wallpaper_surface_sdk::dynamics::*;
use wallpaper_surface_sdk::scene::*;
use wallpaper_surface_sdk::{Completion, Error as SurfaceError, Extent, Surface};

fn extent(w: u32, h: u32) -> Extent {
    Extent::new(w, h).unwrap()
}
fn sample(utc_millis: i64, mono_ms: u64) -> ClockInput {
    ClockInput {
        utc_millis,
        offset_minutes: 0,
        monotonic: Duration::from_millis(mono_ms),
    }
}
#[derive(Default)]
struct TestGlyphs {
    seen: Vec<String>,
    invalid: bool,
}
impl TextRasterizer for TestGlyphs {
    fn rasterize(
        &mut self,
        font: u64,
        size_px: u32,
        text: &str,
    ) -> Result<Option<TextMask>, SceneError> {
        if font != 7 || size_px != 5 {
            return Err(SceneError::RasterFailure);
        }
        self.seen.push(text.to_string());
        // Original synthetic 3x5 clock digit glyph patterns, not a proprietary font.
        let pattern = |c| match c {
            '0' => Some([7, 5, 5, 5, 7]),
            '1' => Some([2, 6, 2, 2, 7]),
            '2' => Some([7, 1, 7, 4, 7]),
            '3' => Some([7, 1, 7, 1, 7]),
            '4' => Some([5, 5, 7, 1, 1]),
            '5' => Some([7, 4, 7, 1, 7]),
            '6' => Some([7, 4, 7, 5, 7]),
            '7' => Some([7, 1, 1, 1, 1]),
            '8' => Some([7, 5, 7, 5, 7]),
            '9' => Some([7, 5, 7, 1, 7]),
            ':' => Some([0, 2, 0, 2, 0]),
            _ => None,
        };
        if text.is_empty() {
            return Ok(None);
        }
        let w = text.chars().count() * 4;
        let e = extent(w as u32, 5);
        let mut bytes = vec![0; w * 5];
        for (i, c) in text.chars().enumerate() {
            let rows = pattern(c).ok_or(SceneError::RasterFailure)?;
            for (y, row) in rows.into_iter().enumerate() {
                for x in 0..3 {
                    if row & (1 << (2 - x)) != 0 {
                        bytes[y * w + i * 4 + x] = 255;
                    }
                }
            }
        }
        if self.invalid {
            bytes.pop();
        }
        Ok(Some(TextMask {
            extent: e,
            coverage: bytes,
        }))
    }
}
fn image(id: u64, w: u32, h: u32, rgba: [u8; 4]) -> ImageResource {
    ImageResource {
        id,
        extent: extent(w, h),
        pixels: rgba.repeat((w * h) as usize),
    }
}
fn clock_spec() -> Manifest {
    Manifest {
        version: VERSION,
        extent: extent(32, 5),
        layers: vec![
            Layer {
                id: 1,
                x: 0,
                y: 0,
                opacity: 255,
                content: Content::Image { resource: 9 },
            },
            Layer {
                id: 2,
                x: 0,
                y: 0,
                opacity: 255,
                content: Content::Text {
                    font: 7,
                    size_px: 5,
                    color: [200, 0, 0, 255],
                    text: "00:00:00".into(),
                },
            },
        ],
        bindings: vec![Binding::Text {
            layer: 2,
            format: TextFormat::Clock24 { seconds: true },
        }],
    }
}
fn pix(frame: &Frame, x: usize, y: usize) -> [u8; 4] {
    let i = (y * frame.extent.width() as usize + x) * 4;
    frame.pixels[i..i + 4].try_into().unwrap()
}
#[test]
fn dynamic_clock_raster_changes_real_pixels_and_publishes_native_lease() {
    let mut scene = Scene::new(clock_spec(), vec![image(9, 32, 5, [10, 20, 30, 255])]).unwrap();
    let mut glyphs = TestGlyphs::default();
    assert!(matches!(
        scene.render(&mut glyphs),
        Err(SceneError::NotInitialized)
    ));
    scene.tick(sample(0, 0), Tick::Frame).unwrap();
    let initial = scene.render(&mut glyphs).unwrap();
    assert_eq!(glyphs.seen.last().unwrap(), "00:00:00");
    let surface = Surface::new(initial.extent);
    let permit = surface.generation().unwrap();
    assert_eq!(pix(&initial, 28, 0), [200, 0, 0, 255]);
    surface.publish(&permit, &initial.pixels).unwrap();
    let first = surface.acquire().unwrap().unwrap();
    assert_eq!(first.pixels(), initial.pixels);
    assert_eq!(first.acknowledge().unwrap(), Completion::Presented);
    scene.tick(sample(1000, 1000), Tick::Frame).unwrap();
    let next = scene.render(&mut glyphs).unwrap();
    assert_eq!(glyphs.seen.last().unwrap(), "00:00:01");
    assert_eq!(pix(&next, 28, 0), [10, 20, 30, 255]);
    assert_eq!(pix(&next, 29, 0), [200, 0, 0, 255]);
    assert_ne!(initial.pixels, next.pixels);
    surface.publish(&permit, &next.pixels).unwrap();
    assert_eq!(
        surface.acquire().unwrap().unwrap().acknowledge().unwrap(),
        Completion::Presented
    );
    scene.tick(sample(1000, 1000), Tick::Pause).unwrap();
    scene.tick(sample(8000, 8000), Tick::Frame).unwrap();
    assert_eq!(scene.render(&mut glyphs).unwrap().pixels, next.pixels);
    scene.tick(sample(8000, 8000), Tick::Resume).unwrap();
    assert_eq!(scene.render(&mut glyphs).unwrap().pixels.len(), 160 * 4);
    assert_eq!(glyphs.seen.last().unwrap(), "00:00:08");
    scene.resize(extent(34, 6)).unwrap();
    let new_frame = scene.render(&mut glyphs).unwrap();
    assert_eq!(pix(&new_frame, 33, 5), [0, 0, 0, 0]);
    let resized = surface.resize(new_frame.extent).unwrap();
    assert_eq!(
        surface.publish(&permit, &next.pixels),
        Err(SurfaceError::StaleGeneration)
    );
    surface.publish(&resized, &new_frame.pixels).unwrap();
    let fresh = surface.acquire().unwrap().unwrap();
    assert_eq!(fresh.pixels(), new_frame.pixels);
    assert_eq!(fresh.acknowledge().unwrap(), Completion::Presented);
    scene.close();
    scene.close();
    assert_eq!(
        scene.tick(sample(9000, 9000), Tick::Frame),
        Err(SceneError::Closed)
    );
    assert!(matches!(scene.render(&mut glyphs), Err(SceneError::Closed)));
    assert_eq!(scene.resize(extent(1, 1)), Err(SceneError::Closed));
}
#[test]
fn rgba_composite_straight_alpha_clipping_and_order() {
    let spec = Manifest {
        version: VERSION,
        extent: extent(2, 1),
        layers: vec![
            Layer {
                id: 1,
                x: 0,
                y: 0,
                opacity: 255,
                content: Content::Image { resource: 1 },
            },
            Layer {
                id: 2,
                x: -1,
                y: 0,
                opacity: 255,
                content: Content::Image { resource: 2 },
            },
            Layer {
                id: 3,
                x: i32::MAX,
                y: i32::MIN,
                opacity: 255,
                content: Content::Image { resource: 2 },
            },
        ],
        bindings: vec![],
    };
    let scene = Scene::new(
        spec,
        vec![
            image(1, 2, 1, [100, 0, 0, 128]),
            image(2, 2, 1, [0, 0, 200, 128]),
        ],
    )
    .unwrap();
    let f = scene.render(&mut TestGlyphs::default()).unwrap();
    assert_eq!(pix(&f, 0, 0), [33, 0, 134, 192]);
    assert_eq!(pix(&f, 1, 0), [100, 0, 0, 128]);
}
#[test]
fn typed_opacity_track_affects_pixels_after_explicit_seek() {
    let mut spec = clock_spec();
    spec.bindings.push(Binding::Numeric {
        layer: 2,
        field: NumericField::Opacity,
        domain: TimelineDomain::Playhead,
        interpolation: Interpolation::Linear,
        keys: vec![
            Key {
                position: 0.0,
                value: 1.0,
            },
            Key {
                position: 2.0,
                value: 0.0,
            },
        ],
    });
    let mut scene = Scene::new(spec, vec![image(9, 32, 5, [10, 20, 30, 255])]).unwrap();
    let mut glyphs = TestGlyphs::default();
    scene.tick(sample(0, 0), Tick::Pause).unwrap();
    scene
        .tick(sample(0, 0), Tick::Seek(Duration::from_secs(1)))
        .unwrap();
    let f = scene.render(&mut glyphs).unwrap();
    assert_eq!(pix(&f, 0, 0), [105, 10, 15, 255]);
    scene
        .tick(sample(0, 0), Tick::Seek(Duration::from_secs(2)))
        .unwrap();
    let f = scene.render(&mut glyphs).unwrap();
    assert_eq!(pix(&f, 0, 0), [10, 20, 30, 255]);
}
#[test]
fn malformed_or_unsupported_scene_is_rejected_before_render() {
    let resources = || vec![image(9, 32, 5, [10, 20, 30, 255])];
    let mut spec = clock_spec();
    spec.version = 2;
    assert!(matches!(
        Scene::new(spec, resources()),
        Err(SceneError::UnsupportedVersion)
    ));
    assert!(matches!(
        Scene::new(clock_spec(), vec![]),
        Err(SceneError::MissingResource)
    ));
    let mut dup = resources();
    dupe(&mut dup);
    assert!(matches!(
        Scene::new(clock_spec(), dup),
        Err(SceneError::DuplicateResource)
    ));
    let mut bad = resources();
    bad[0].pixels.pop();
    assert!(matches!(
        Scene::new(clock_spec(), bad),
        Err(SceneError::InvalidPixelLength)
    ));
    let mut spec = clock_spec();
    spec.layers.push(spec.layers[0].clone());
    assert!(matches!(
        Scene::new(spec, resources()),
        Err(SceneError::DuplicateLayer)
    ));
    let mut spec = clock_spec();
    spec.bindings[0] = Binding::Text {
        layer: 1,
        format: TextFormat::IsoDate,
    };
    assert!(matches!(
        Scene::new(spec, resources()),
        Err(SceneError::IncompatibleBinding)
    ));
    let mut spec = clock_spec();
    spec.bindings[0] = Binding::Text {
        layer: 99,
        format: TextFormat::IsoDate,
    };
    assert!(matches!(
        Scene::new(spec, resources()),
        Err(SceneError::MissingLayer)
    ));
    let mut spec = clock_spec();
    spec.bindings.push(Binding::Numeric {
        layer: 2,
        field: NumericField::RotationDegrees,
        domain: TimelineDomain::Playhead,
        interpolation: Interpolation::Step,
        keys: vec![Key {
            position: 0.0,
            value: 1.0,
        }],
    });
    assert!(matches!(
        Scene::new(spec, resources()),
        Err(SceneError::IncompatibleBinding)
    ));
}
fn dupe(images: &mut Vec<ImageResource>) {
    images.push(images[0].clone());
}
#[test]
fn bad_glyph_mask_fails_without_exposing_partial_frame_and_can_retry() {
    let mut scene = Scene::new(clock_spec(), vec![image(9, 32, 5, [10, 20, 30, 255])]).unwrap();
    scene.tick(sample(0, 0), Tick::Frame).unwrap();
    let mut glyphs = TestGlyphs {
        seen: vec![],
        invalid: true,
    };
    assert!(matches!(
        scene.render(&mut glyphs),
        Err(SceneError::InvalidPixelLength)
    ));
    glyphs.invalid = false;
    assert_eq!(
        pix(&scene.render(&mut glyphs).unwrap(), 28, 0),
        [200, 0, 0, 255]
    );
}

#[test]
fn painter_reuses_mask_and_frame_with_exact_reference_pixels() {
    let mut scene = Scene::new(clock_spec(), vec![image(9, 32, 5, [10, 20, 30, 255])]).unwrap();
    let mut baseline = TestGlyphs::default();
    let mut cached = TestGlyphs::default();
    let mut painter = ScenePainter::new(PainterBudget {
        glyph_entries: 4,
        glyph_bytes: 4096,
    });
    let mut first_pointer = None;
    for ms in (0..600).step_by(10) {
        scene.tick(sample(ms, ms as u64), Tick::Frame).unwrap();
        let reference = scene.render(&mut baseline).unwrap();
        let view = painter.render(&scene, &mut cached, 1).unwrap();
        assert_eq!(view.pixels, reference.pixels);
        let pointer = view.pixels.as_ptr();
        assert_eq!(*first_pointer.get_or_insert(pointer), pointer);
    }
    assert_eq!(baseline.seen.len(), 60);
    assert_eq!(cached.seen.len(), 1);
    let s = painter.stats();
    assert_eq!(
        (
            s.frames,
            s.glyph_rasterizations,
            s.glyph_cache_hits,
            s.frame_buffer_growths
        ),
        (60, 1, 59, 1)
    );
    assert_eq!(s.retained_glyph_entries, 1);
    assert!(s.retained_glyph_bytes <= 4096);
    scene.tick(sample(1000, 1000), Tick::Frame).unwrap();
    let reference = scene.render(&mut baseline).unwrap();
    assert_eq!(
        painter.render(&scene, &mut cached, 1).unwrap().pixels,
        reference.pixels
    );
    assert_eq!(cached.seen.last().unwrap(), "00:00:01");
    assert_eq!(painter.stats().glyph_rasterizations, 2);
    // Wall-clock jump back: same trusted glyph key can be reused.
    scene.tick(sample(0, 1001), Tick::Frame).unwrap();
    assert_eq!(
        painter.render(&scene, &mut cached, 1).unwrap().pixels,
        scene.render(&mut baseline).unwrap().pixels
    );
    assert_eq!(painter.stats().glyph_rasterizations, 2);
    // Font revision invalidates old coverage even for identical text.
    assert_eq!(
        painter.render(&scene, &mut cached, 2).unwrap().pixels,
        scene.render(&mut baseline).unwrap().pixels
    );
    assert_eq!(painter.stats().glyph_rasterizations, 3);
    assert_eq!(painter.stats().retained_glyph_entries, 1);
    let mut replacement = Scene::new(clock_spec(), vec![image(9, 32, 5, [1, 2, 3, 255])]).unwrap();
    replacement.tick(sample(0, 0), Tick::Frame).unwrap();
    assert_eq!(
        painter.render(&replacement, &mut cached, 2).unwrap().pixels,
        replacement.render(&mut baseline).unwrap().pixels
    );
    assert_eq!(painter.stats().glyph_rasterizations, 4);
    replacement.close();
    assert!(matches!(
        painter.render(&replacement, &mut cached, 2),
        Err(SceneError::Closed)
    ));
    assert_eq!(painter.stats().retained_glyph_entries, 0);
    assert_eq!(painter.stats().retained_frame_capacity, 0);
}
#[test]
fn painter_budget_lru_resize_release_and_bad_masks_are_safe() {
    let mut scene = Scene::new(clock_spec(), vec![image(9, 32, 5, [10, 20, 30, 255])]).unwrap();
    let mut glyphs = TestGlyphs::default();
    let mut painter = ScenePainter::new(PainterBudget {
        glyph_entries: 1,
        glyph_bytes: 4096,
    });
    for (time, mono) in [(0, 0), (1000, 1000), (0, 1001)] {
        scene.tick(sample(time, mono), Tick::Frame).unwrap();
        painter.render(&scene, &mut glyphs, 3).unwrap();
        assert_eq!(painter.stats().retained_glyph_entries, 1);
    }
    assert_eq!(glyphs.seen.len(), 3, "oldest glyph evicted");
    let small = painter.stats().retained_frame_capacity;
    scene.resize(extent(64, 10)).unwrap();
    let view = painter.render(&scene, &mut glyphs, 3).unwrap();
    assert_eq!(view.pixels.len(), 64 * 10 * 4);
    assert!(painter.stats().retained_frame_capacity > small);
    assert_eq!(painter.stats().frame_buffer_growths, 2);
    assert_eq!(
        painter.stats().glyph_rasterizations,
        3,
        "same font not rerasterized on resize"
    );
    painter.release_buffers();
    assert_eq!(
        (
            painter.stats().retained_glyph_entries,
            painter.stats().retained_glyph_bytes,
            painter.stats().retained_frame_capacity
        ),
        (0, 0, 0)
    );
    // Too-small byte grant or disabled cache still produces correct pixels.
    let mut tiny = ScenePainter::new(PainterBudget {
        glyph_entries: 16,
        glyph_bytes: 1,
    });
    for _ in 0..2 {
        assert_eq!(
            tiny.render(&scene, &mut glyphs, 1).unwrap().pixels,
            scene.render(&mut TestGlyphs::default()).unwrap().pixels
        );
    }
    assert_eq!(tiny.stats().retained_glyph_entries, 0);
    assert_eq!(tiny.stats().glyph_rasterizations, 2);
    let mut broken = TestGlyphs {
        seen: vec![],
        invalid: true,
    };
    assert!(matches!(
        painter.render(&scene, &mut broken, 4),
        Err(SceneError::InvalidPixelLength)
    ));
    assert_eq!(painter.stats().retained_glyph_entries, 0);
    let delivered = painter.stats().frames;
    broken.invalid = false;
    painter.render(&scene, &mut broken, 4).unwrap();
    assert_eq!(broken.seen.len(), 2, "malformed coverage was not cached");
    assert_eq!(painter.stats().frames, delivered + 1);
}
#[test]
fn completely_clipped_top_left_text_skips_raster_and_updates() {
    let mut spec = clock_spec();
    spec.layers[1].x = 32;
    let mut scene = Scene::new(spec, vec![image(9, 32, 5, [10, 20, 30, 255])]).unwrap();
    scene.tick(sample(0, 0), Tick::Frame).unwrap();
    let mut glyphs = TestGlyphs::default();
    let mut painter = ScenePainter::new(PainterBudget {
        glyph_entries: 4,
        glyph_bytes: 1024,
    });
    let view = painter.render(&scene, &mut glyphs, 1).unwrap();
    assert_eq!(view.pixels, [10, 20, 30, 255].repeat(32 * 5));
    assert!(glyphs.seen.is_empty());
    assert_eq!(painter.stats().glyph_rasterizations, 0);
    scene.resize(extent(36, 5)).unwrap();
    let view = painter.render(&scene, &mut glyphs, 1).unwrap();
    assert_eq!(&view.pixels[32 * 4..33 * 4], &[200, 0, 0, 255]);
    assert_eq!(painter.stats().glyph_rasterizations, 1);
}
