use std::time::Duration;
use wallpaper_surface_sdk::{
    Completion, Extent, Surface,
    dynamics::{ClockInput, Tick},
    scene::*,
    texture::*,
};
const A: [u8; 8] = [255, 0, 0, 255, 0, 200, 0, 128];
const B: [u8; 8] = [0, 0, 255, 255, 255, 255, 255, 255];
fn fixture() -> Vec<u8> {
    let mut b = b"TEXV0005\0TEXI0001\0".to_vec();
    for word in [0u32, 5, 4, 2, 4, 2, 0] {
        b.extend_from_slice(&word.to_le_bytes());
    }
    b.extend_from_slice(b"TEXB0001\0");
    for word in [1u32, 1, 4, 2, 32] {
        b.extend_from_slice(&word.to_le_bytes());
    }
    b.extend_from_slice(&A);
    b.extend_from_slice(&[9; 16]);
    b.extend_from_slice(&B);
    b.extend_from_slice(b"TEXS0001\0");
    b.extend_from_slice(&2u32.to_le_bytes());
    for (x, y, time) in [(0u32, 0u32, 0.25f32), (2, 1, 0.75)] {
        for word in [0, time.to_bits(), x, y, 2, 0, 0, 1] {
            b.extend_from_slice(&word.to_le_bytes());
        }
    }
    b
}
fn budget() -> SpriteBudget {
    SpriteBudget {
        texture: TextureBudget { rgba_bytes: 32 },
        frames: 2,
        table_bytes: 64,
    }
}
#[test]
fn exact_atlas_frame_table_loop_seek_and_refusals() {
    let bytes = fixture();
    let sheet = SpriteSheet::parse(&bytes, budget()).unwrap();
    let timeline = sheet.timeline();
    assert_eq!(timeline.frame_count(), 2);
    assert_eq!(timeline.duration(), Duration::from_secs(1));
    assert_eq!(timeline.frame_extent(), Extent::new(2, 1).unwrap());
    for (ms, index, xy) in [
        (0, 0, (0, 0)),
        (249, 0, (0, 0)),
        (250, 1, (2, 1)),
        (999, 1, (2, 1)),
        (1000, 0, (0, 0)),
        (1_000_000_250, 1, (2, 1)),
    ] {
        let t = Duration::from_millis(ms);
        assert_eq!(timeline.frame_index(t), index);
        let r = timeline.rect_at(t);
        assert_eq!((r.x, r.y), xy);
    }
    assert!(matches!(
        TextureAsset::parse(&bytes, budget().texture),
        Err(TextureError::UnsupportedFlags(5))
    ));
    for n in 0..bytes.len() {
        assert!(SpriteSheet::parse(&bytes[..n], budget()).is_err());
    }
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(matches!(
        SpriteSheet::parse(&trailing, budget()),
        Err(TextureError::TrailingData)
    ));
    assert!(matches!(
        SpriteSheet::parse(
            &bytes,
            SpriteBudget {
                frames: 1,
                ..budget()
            }
        ),
        Err(TextureError::BudgetExhausted)
    ));
    assert!(matches!(
        SpriteSheet::parse(
            &bytes,
            SpriteBudget {
                table_bytes: 63,
                ..budget()
            }
        ),
        Err(TextureError::BudgetExhausted)
    ));
    let first = bytes.len() - 64;
    for (offset, val) in [
        (0, 1),
        (4, f32::NAN.to_bits()),
        (4, 0),
        (8, u32::MAX),
        (8, 4),
        (16, 0),
        (20, 1),
        (24, 1),
        (28, 3),
        (32 + 16, 1),
    ] {
        let mut modified = bytes.clone();
        modified[first + offset..first + offset + 4].copy_from_slice(&val.to_le_bytes());
        assert!(
            SpriteSheet::parse(&modified, budget()).is_err(),
            "offset {offset}"
        );
    }
}
struct NoText;
impl TextRasterizer for NoText {
    fn rasterize(&mut self, _: u64, _: u32, _: &str) -> Result<Option<TextMask>, SceneError> {
        panic!("no text")
    }
}
fn clock(ms: u64) -> ClockInput {
    ClockInput {
        utc_millis: ms as i64,
        offset_minutes: 0,
        monotonic: Duration::from_millis(ms),
    }
}
#[test]
fn shared_sprite_state_samples_atlas_without_frame_copies_and_native_lease() {
    let bytes = fixture();
    let sheet = SpriteSheet::parse(&bytes, budget()).unwrap();
    let extent = Extent::new(4, 1).unwrap();
    let m = Manifest {
        version: VERSION,
        extent,
        layers: [0, 2]
            .into_iter()
            .enumerate()
            .map(|(i, x)| Layer {
                id: i as u64,
                x,
                y: 0,
                opacity: 255,
                content: Content::Image { resource: 7 },
            })
            .collect(),
        bindings: vec![],
    };
    let b = SpriteAssetBinding {
        resource: 7,
        timeline: sheet.timeline(),
    };
    let mut scene =
        Scene::new_with_sprite_assets(m, vec![sheet.to_resource(7).unwrap()], &[], &[b]).unwrap();
    scene.tick(clock(0), Tick::Frame).unwrap();
    assert_eq!(scene.render(&mut NoText).unwrap().pixels, A.repeat(2));
    scene.tick(clock(250), Tick::Frame).unwrap();
    let frame = scene.render(&mut NoText).unwrap();
    assert_eq!(frame.pixels, B.repeat(2));
    let surface = Surface::new(extent);
    surface
        .publish(&surface.generation().unwrap(), &frame.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), B.repeat(2));
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    scene.tick(clock(250), Tick::Pause).unwrap();
    scene.tick(clock(5000), Tick::Frame).unwrap();
    assert_eq!(scene.render(&mut NoText).unwrap().pixels, B.repeat(2));
    scene.tick(clock(5001), Tick::Seek(Duration::ZERO)).unwrap();
    assert_eq!(scene.render(&mut NoText).unwrap().pixels, A.repeat(2));
    scene.close();
    assert!(matches!(scene.render(&mut NoText), Err(SceneError::Closed)));
}

#[test]
fn shared_sprite_layer_detaches_on_typed_controls_and_rejoins_without_reloading() {
    let bytes = fixture();
    let sheet = SpriteSheet::parse(&bytes, budget()).unwrap();
    let extent = Extent::new(4, 1).unwrap();
    let manifest = Manifest {
        version: VERSION,
        extent,
        layers: [0, 2]
            .into_iter()
            .enumerate()
            .map(|(i, x)| Layer {
                id: i as u64,
                x,
                y: 0,
                opacity: 255,
                content: Content::Image { resource: 7 },
            })
            .collect(),
        bindings: vec![],
    };
    let binding = SpriteAssetBinding {
        resource: 7,
        timeline: sheet.timeline(),
    };
    let mut scene = Scene::new_with_sprite_assets(
        manifest,
        vec![sheet.to_resource(7).unwrap()],
        &[],
        &[binding],
    )
    .unwrap();
    scene.tick(clock(0), Tick::Frame).unwrap();
    scene
        .control_sprite(0, SpriteControl::SetRate(SpriteRate::new(2, 2).unwrap()))
        .unwrap();
    assert!(scene.sprite_info(0).unwrap().shared);
    scene.tick(clock(250), Tick::Frame).unwrap();
    assert_eq!(scene.render(&mut NoText).unwrap().pixels, B.repeat(2));
    scene.control_sprite(0, SpriteControl::Pause).unwrap();
    assert!(!scene.sprite_info(0).unwrap().shared);
    assert!(!scene.sprite_info(0).unwrap().playing);
    scene.tick(clock(1000), Tick::Frame).unwrap();
    assert_eq!(scene.render(&mut NoText).unwrap().pixels, [B, A].concat());
    scene.control_sprite(0, SpriteControl::SetFrame(0)).unwrap();
    assert_eq!(scene.render(&mut NoText).unwrap().pixels, A.repeat(2));
    scene.tick(clock(1250), Tick::Frame).unwrap();
    assert_eq!(scene.render(&mut NoText).unwrap().pixels, [A, B].concat());
    scene.control_sprite(0, SpriteControl::Play).unwrap();
    scene.tick(clock(1500), Tick::Frame).unwrap();
    assert_eq!(scene.render(&mut NoText).unwrap().pixels, B.repeat(2));
    scene
        .control_sprite(0, SpriteControl::SetRate(SpriteRate::new(-1, 1).unwrap()))
        .unwrap();
    scene.tick(clock(1600), Tick::Frame).unwrap();
    assert_eq!(scene.render(&mut NoText).unwrap().pixels, [A, B].concat());
    scene
        .control_sprite(0, SpriteControl::SetRate(SpriteRate::new(-2, 1).unwrap()))
        .unwrap();
    scene.tick(clock(1700), Tick::Frame).unwrap();
    assert_eq!(scene.render(&mut NoText).unwrap().pixels, B.repeat(2));
    scene.control_sprite(0, SpriteControl::Stop).unwrap();
    assert_eq!(scene.render(&mut NoText).unwrap().pixels, [A, B].concat());
    assert_eq!(scene.sprite_info(0).unwrap().frame, 0);
    assert!(!scene.sprite_info(0).unwrap().playing);
    let stop = scene.sprite_info(0).unwrap();
    assert_eq!(
        scene.control_sprite(0, SpriteControl::SetFrame(2)),
        Err(SceneError::InvalidPatch)
    );
    assert_eq!(scene.sprite_info(0).unwrap(), stop);
    scene.control_sprite(0, SpriteControl::Join).unwrap();
    assert!(scene.sprite_info(0).unwrap().shared);
    assert_eq!(scene.render(&mut NoText).unwrap().pixels, B.repeat(2));
    scene
        .control_sprite(0, SpriteControl::SetRate(SpriteRate::new(0, 3).unwrap()))
        .unwrap();
    scene.tick(clock(2000), Tick::Frame).unwrap();
    assert_eq!(scene.render(&mut NoText).unwrap().pixels, [B, A].concat());
    assert!(scene.sprite_info(0).unwrap().playing);
    scene
        .control_sprite(
            0,
            SpriteControl::SetRate(SpriteRate::new(i32::MIN, 1).unwrap()),
        )
        .unwrap();
    scene.tick(clock(2001), Tick::Seek(Duration::MAX)).unwrap();
    assert!(scene.sprite_info(0).unwrap().frame < 2);
    assert_eq!(SpriteRate::new(1, 0), Err(SceneError::InvalidPatch));
    assert_eq!(
        scene.control_sprite(99, SpriteControl::Join),
        Err(SceneError::MissingLayer)
    );
    scene.close();
    assert_eq!(
        scene.control_sprite(0, SpriteControl::Join),
        Err(SceneError::Closed)
    );
}
mod sprite_fixture;
#[test]
fn modern_sprite_integral_float_frames_and_exact_logical_canvas() {
    let legacy = fixture();
    for v in [2, 3] {
        let bytes = sprite_fixture::modernize_v1(&legacy, v, 2, 1);
        let table_bytes = if v == 2 { 64 } else { 72 };
        let b = SpriteBudget {
            table_bytes,
            ..budget()
        };
        let sheet = SpriteSheet::parse(&bytes, b).unwrap();
        assert_eq!(
            sheet.table_version(),
            if v == 2 {
                SpriteTableVersion::V2
            } else {
                SpriteTableVersion::V3
            }
        );
        assert_eq!(sheet.table_bytes(), table_bytes);
        let timeline = sheet.timeline();
        assert_eq!(timeline.frame_extent(), Extent::new(2, 1).unwrap());
        assert_eq!(timeline.duration(), Duration::from_secs(1));
        assert_eq!(
            (
                timeline.rect_at(Duration::from_millis(250)).x,
                timeline.rect_at(Duration::from_millis(250)).y
            ),
            (2, 1)
        );
        assert_eq!(timeline.frame_index(Duration::from_secs(1)), 0);
        assert!(matches!(
            SpriteSheet::parse(
                &bytes,
                SpriteBudget {
                    table_bytes: table_bytes - 1,
                    ..b
                }
            ),
            Err(TextureError::BudgetExhausted)
        ));
        let first = bytes.len() - 64;
        for (off, value) in [
            (8, f32::NAN),
            (8, f32::INFINITY),
            (8, -0.5),
            (8, 0.5),
            (8, 4294967296.0),
            (16, 0.5),
            (20, 0.125),
            (24, f32::NAN),
            (28, 0.0),
        ] {
            let mut broken = bytes.clone();
            broken[first + off..first + off + 4].copy_from_slice(&value.to_bits().to_le_bytes());
            assert!(
                SpriteSheet::parse(&broken, b).is_err(),
                "modern sprite {v} offset {off}"
            );
        }
        let mut multi = bytes.clone();
        multi[first..first + 4].copy_from_slice(&1u32.to_le_bytes());
        assert!(matches!(
            SpriteSheet::parse(&multi, b),
            Err(TextureError::InvalidSpriteFrame)
        ));
        if v == 3 {
            for width in [0u32, 1, 3] {
                let bad = sprite_fixture::modernize_v1(&legacy, v, width, 1);
                assert!(matches!(
                    SpriteSheet::parse(&bad, b),
                    Err(TextureError::InvalidSpriteFrame)
                ));
            }
        }
        assert!(matches!(
            TextureAsset::parse(&bytes, b.texture),
            Err(TextureError::UnsupportedFlags(5))
        ));
    }
}
