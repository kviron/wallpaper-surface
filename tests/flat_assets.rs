#![cfg(feature = "scene-json")]
use std::time::Duration;
use wallpaper_surface_sdk::{
    Completion, Surface,
    dynamics::*,
    package::*,
    scene::*,
    scene_json::{flat_assets::*, *},
    texture::TextureError,
};

const SCENE: &str = r#"{"general":{"orthogonalprojection":{"width":6,"height":1}},"objects":[
{"id":1,"image":"models/a.json","alignment":"topleft","origin":"0 1 0","visible":true,"alpha":1},
{"id":2,"image":"models/b.json","alignment":"topleft","origin":"2 1 0","visible":true,"alpha":1},
{"id":3,"image":"models/a.json","alignment":"topleft","origin":"4 1 0","visible":true,"alpha":1}
]}"#;
const MODEL: &str = r#"{"material":"materials/flat.json","autosize":true}"#;
const MAT: &str = r#"{"passes":[{"shader":"sdk.fixture.flat","blending":"normal","textures":["materials/flat.tex"],"combos":{},"constantshadervalues":{}}]}"#;
const PIXELS: [u8; 8] = [255, 0, 0, 255, 0, 200, 0, 128];
fn tex() -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"TEXV0005\0TEXI0001\0");
    for w in [0u32, 0, 2, 1, 2, 1, 0] {
        b.extend_from_slice(&w.to_le_bytes());
    }
    b.extend_from_slice(b"TEXB0001\0");
    for w in [1u32, 1, 2, 1, 8] {
        b.extend_from_slice(&w.to_le_bytes());
    }
    b.extend_from_slice(&PIXELS);
    b
}
fn pkg(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&8u32.to_le_bytes());
    b.extend_from_slice(b"PKGV0007");
    b.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    let mut offset = 0u32;
    for (name, data) in entries {
        b.extend_from_slice(&(name.len() as u32).to_le_bytes());
        b.extend_from_slice(name.as_bytes());
        b.extend_from_slice(&offset.to_le_bytes());
        b.extend_from_slice(&(data.len() as u32).to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in entries {
        b.extend_from_slice(data);
    }
    b
}
fn pack(bytes: &[u8]) -> Package<'_> {
    Package::open(
        bytes,
        IndexBudget {
            entries: 20,
            path_bytes: 128,
            index_bytes: 4096,
        },
    )
    .unwrap()
}
fn json() -> JsonBudget {
    JsonBudget {
        bytes: 4096,
        nodes: 512,
        depth: 16,
        string_bytes: 256,
        layers: 20,
        grants: 20,
    }
}
fn assets() -> AssetBudget {
    AssetBudget {
        document: json(),
        json_bytes: 4096,
        models: 8,
        materials: 8,
        textures: 8,
        rgba_bytes: 64,
    }
}
fn grant<'a>(p: &Package<'a>) -> PlainShaderGrant<'a> {
    PlainShaderGrant {
        material: "materials/flat.json",
        material_bytes: p.asset("materials/flat.json").unwrap(),
        shader: "sdk.fixture.flat",
    }
}
fn make(scene: &str, model_a: &str, model_b: &str, mat: &str, texture: &[u8]) -> Vec<u8> {
    pkg(&[
        ("scene.json", scene.as_bytes()),
        ("models/a.json", model_a.as_bytes()),
        ("models/b.json", model_b.as_bytes()),
        ("materials/flat.json", mat.as_bytes()),
        ("materials/flat.tex", texture),
    ])
}
struct NoFonts;
impl TextRasterizer for NoFonts {
    fn rasterize(&mut self, _: u64, _: u32, _: &str) -> Result<Option<TextMask>, SceneError> {
        panic!("no text")
    }
}
#[test]
fn actual_pkg_scene_models_material_texture_dedup_and_native_pixels() {
    let bytes = make(SCENE, MODEL, MODEL, MAT, &tex());
    let p = pack(&bytes);
    let bind = Binding::Numeric {
        layer: 2,
        field: NumericField::Opacity,
        domain: TimelineDomain::Playhead,
        interpolation: Interpolation::Step,
        keys: vec![Key {
            position: 0.,
            value: 0.5,
        }],
    };
    let (mut scene, stats) =
        import_flat_package(&p, json(), assets(), &[grant(&p)], &[], vec![bind]).unwrap();
    assert_eq!(
        (
            stats.model_documents,
            stats.model_reuses,
            stats.material_documents,
            stats.material_reuses,
            stats.texture_decodes,
            stats.texture_reuses
        ),
        (2, 1, 1, 1, 1, 1)
    );
    assert_eq!(stats.json_bytes, 2 * MODEL.len() + MAT.len());
    assert_eq!(stats.owned_rgba_bytes, 8);
    scene
        .tick(
            ClockInput {
                utc_millis: 0,
                offset_minutes: 0,
                monotonic: Duration::ZERO,
            },
            Tick::Frame,
        )
        .unwrap();
    let frame = scene.render(&mut NoFonts).unwrap();
    let expected = [
        PIXELS.as_slice(),
        &[255, 0, 0, 128, 0, 200, 0, 64],
        PIXELS.as_slice(),
    ]
    .concat();
    assert_eq!(frame.pixels, expected);
    let surface = Surface::new(frame.extent);
    let token = surface.generation().unwrap();
    surface.publish(&token, &frame.pixels).unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), expected);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
}
#[test]
fn separate_materials_reuse_one_exact_texture_and_unused_models_are_not_decoded() {
    let raw = tex();
    let model_b = MODEL.replace("materials/flat.json", "materials/b.json");
    let bytes = pkg(&[
        ("scene.json", SCENE.as_bytes()),
        ("models/a.json", MODEL.as_bytes()),
        ("models/b.json", model_b.as_bytes()),
        ("models/never-used.json", b"not parsed"),
        ("materials/flat.json", MAT.as_bytes()),
        ("materials/b.json", MAT.as_bytes()),
        ("materials/flat.tex", &raw),
    ]);
    let p = pack(&bytes);
    let b = PlainShaderGrant {
        material: "materials/b.json",
        material_bytes: p.asset("materials/b.json").unwrap(),
        shader: "sdk.fixture.flat",
    };
    // Budget one texture, eight bytes; would fail if same TEX decoded again.
    let budget = AssetBudget {
        textures: 1,
        rgba_bytes: 8,
        ..assets()
    };
    let (scene, stats) =
        import_flat_package(&p, json(), budget, &[grant(&p), b], &[], vec![]).unwrap();
    assert_eq!(
        (
            stats.model_documents,
            stats.material_documents,
            stats.texture_decodes,
            stats.texture_reuses
        ),
        (2, 2, 1, 1)
    );
    assert_eq!(scene.render(&mut NoFonts).unwrap().pixels, PIXELS.repeat(3));
}
fn attempt(model: &str, mat: &str, budget: AssetBudget) -> Result<(Scene, AssetStats), AssetError> {
    let bytes = make(SCENE, model, MODEL, mat, &tex());
    let p = pack(&bytes);
    import_flat_package(&p, json(), budget, &[grant(&p)], &[], vec![])
}
#[test]
fn material_graph_unknown_settings_and_shader_grants_fail_closed() {
    assert!(matches!(
        attempt(&MODEL.replace("true", "false"), MAT, assets()),
        Err(AssetError::UnsupportedModel)
    ));
    assert!(matches!(
        attempt(
            &MODEL.replace(
                "\"autosize\":true",
                "\"autosize\":true,\"puppet\":\"models/p.mdl\""
            ),
            MAT,
            assets()
        ),
        Err(AssetError::SceneInput(ImportError::UnsupportedField(_)))
    ));
    assert!(matches!(
        attempt(MODEL, "{\"passes\":[]}", assets()),
        Err(AssetError::UnsupportedMaterial)
    ));
    assert!(matches!(
        attempt(MODEL, &MAT.replace("\"normal\"", "\"additive\""), assets()),
        Err(AssetError::UnsupportedMaterial)
    ));
    assert!(matches!(
        attempt(
            MODEL,
            &MAT.replace("sdk.fixture.flat", "genericimage2"),
            assets()
        ),
        Err(AssetError::ShaderMismatch)
    ));
    assert!(matches!(
        attempt(
            MODEL,
            &MAT.replace("\"combos\":{}", "\"combos\":{\"FOG\":1}"),
            assets()
        ),
        Err(AssetError::SceneInput(ImportError::UnsupportedField(_)))
    ));
    assert!(matches!(
        attempt(
            MODEL,
            &MAT.replace("\"shader\":", "\"shader\":\"a\",\"shader\":"),
            assets()
        ),
        Err(AssetError::SceneInput(ImportError::DuplicateField))
    ));
    assert!(matches!(
        attempt(
            MODEL,
            &MAT.replace("materials/flat.tex", "_rt_frame"),
            assets()
        ),
        Err(AssetError::UnsupportedPath)
    ));
    let bytes = make(SCENE, MODEL, MODEL, MAT, &tex());
    let p = pack(&bytes);
    assert!(matches!(
        import_flat_package(&p, json(), assets(), &[], &[], vec![]),
        Err(AssetError::MissingShaderGrant)
    ));
    assert!(matches!(
        import_flat_package(&p, json(), assets(), &[grant(&p), grant(&p)], &[], vec![]),
        Err(AssetError::DuplicateShaderGrant)
    ));
    let foreign = make(SCENE, MODEL, MODEL, MAT, &tex());
    let q = pack(&foreign);
    assert!(matches!(
        import_flat_package(&p, json(), assets(), &[grant(&q)], &[], vec![]),
        Err(AssetError::ForeignMaterialGrant)
    ));
}
#[test]
fn missing_resources_bad_texture_and_aggregate_budgets_are_typed_errors() {
    assert!(matches!(
        attempt(&MODEL.replace("flat.json", "missing.json"), MAT, assets()),
        Err(AssetError::MissingMaterial)
    ));
    assert!(matches!(
        attempt(MODEL, &MAT.replace("flat.tex", "missing.tex"), assets()),
        Err(AssetError::MissingTexture)
    ));
    let raw = tex();
    let bytes = pkg(&[
        ("scene.json", SCENE.as_bytes()),
        ("models/a.json", MODEL.as_bytes()),
        ("materials/flat.json", MAT.as_bytes()),
        ("materials/flat.tex", &raw),
    ]);
    let p = pack(&bytes);
    assert!(matches!(
        import_flat_package(&p, json(), assets(), &[grant(&p)], &[], vec![]),
        Err(AssetError::MissingModel)
    ));
    let mut raw = tex();
    raw[18..22].copy_from_slice(&99u32.to_le_bytes());
    let bytes = make(SCENE, MODEL, MODEL, MAT, &raw);
    let p = pack(&bytes);
    assert!(matches!(
        import_flat_package(&p, json(), assets(), &[grant(&p)], &[], vec![]),
        Err(AssetError::Texture(TextureError::UnsupportedFormat(99)))
    ));
    for budget in [
        AssetBudget {
            models: 1,
            ..assets()
        },
        AssetBudget {
            materials: 0,
            ..assets()
        },
        AssetBudget {
            textures: 0,
            ..assets()
        },
        AssetBudget {
            json_bytes: MODEL.len(),
            ..assets()
        },
    ] {
        assert!(matches!(
            attempt(MODEL, MAT, budget),
            Err(AssetError::Budget)
        ));
    }
    assert!(matches!(
        attempt(
            MODEL,
            MAT,
            AssetBudget {
                rgba_bytes: 7,
                ..assets()
            }
        ),
        Err(AssetError::Texture(TextureError::BudgetExhausted))
    ));
}

#[test]
fn compressed_texture_material_chain_keeps_one_rgba_decode_and_native_pixels() {
    let doc = SCENE
        .replace("\"width\":6,\"height\":1", "\"width\":12,\"height\":4")
        .replace("0 1 0", "0 4 0")
        .replace("2 1 0", "4 4 0")
        .replace("4 1 0", "8 4 0");
    let mut raw = Vec::new();
    raw.extend_from_slice(b"TEXV0005\0TEXI0001\0");
    for word in [7u32, 0, 4, 4, 4, 4, 0] {
        raw.extend_from_slice(&word.to_le_bytes());
    }
    raw.extend_from_slice(b"TEXB0001\0");
    for word in [1u32, 1, 4, 4, 8] {
        raw.extend_from_slice(&word.to_le_bytes());
    }
    raw.extend_from_slice(&0xf800u16.to_le_bytes());
    raw.extend_from_slice(&0x001fu16.to_le_bytes());
    raw.extend_from_slice(&0u32.to_le_bytes());
    let bytes = make(&doc, MODEL, MODEL, MAT, &raw);
    let p = pack(&bytes);
    let (scene, stats) = import_flat_package(
        &p,
        json(),
        AssetBudget {
            textures: 1,
            rgba_bytes: 64,
            ..assets()
        },
        &[grant(&p)],
        &[],
        vec![],
    )
    .unwrap();
    assert_eq!(
        (
            stats.texture_decodes,
            stats.texture_reuses,
            stats.stored_texture_bytes,
            stats.owned_rgba_bytes
        ),
        (1, 1, 8, 64)
    );
    let frame = scene.render(&mut NoFonts).unwrap();
    assert_eq!(frame.pixels, [255, 0, 0, 255].repeat(12 * 4));
    let surface = Surface::new(frame.extent);
    let permit = surface.generation().unwrap();
    surface.publish(&permit, &frame.pixels).unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), frame.pixels);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
}

#[cfg(feature = "texture-lz4")]
#[test]
fn lz4_material_chain_decodes_shared_asset_once_and_renders_exact_pixels() {
    let mut raw = b"TEXV0005\0TEXI0001\0".to_vec();
    for word in [0u32, 0, 2, 1, 2, 1, 0] {
        raw.extend_from_slice(&word.to_le_bytes());
    }
    raw.extend_from_slice(b"TEXB0002\0");
    for word in [1u32, 1, 2, 1, 1, 8, 9] {
        raw.extend_from_slice(&word.to_le_bytes());
    }
    raw.push(0x80);
    raw.extend_from_slice(&PIXELS);
    let bytes = make(SCENE, MODEL, MODEL, MAT, &raw);
    let p = pack(&bytes);
    let (scene, stats) = import_flat_package(
        &p,
        json(),
        AssetBudget {
            rgba_bytes: 8,
            ..assets()
        },
        &[grant(&p)],
        &[],
        vec![],
    )
    .unwrap();
    assert_eq!(
        (
            stats.texture_decodes,
            stats.texture_reuses,
            stats.stored_texture_bytes,
            stats.owned_rgba_bytes
        ),
        (1, 1, 9, 8)
    );
    let frame = scene.render(&mut NoFonts).unwrap();
    assert_eq!(frame.pixels, PIXELS.repeat(3));
    let surface = Surface::new(frame.extent);
    surface
        .publish(&surface.generation().unwrap(), &frame.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), frame.pixels);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
}

const DARK_EFFECT: &str = "effects/sdk-dark/effect.json";
const BLUR_EFFECT: &str = "effects/sdk-blur/effect.json";
const EFFECT_DOC_A: &[u8] = br#"{"fixture":"reviewed same-size grade"}"#;
const EFFECT_DOC_B: &[u8] = br#"{"fixture":"reviewed source-local blur"}"#;
const STACK: &str = r#", "effects":[{"file":"effects/sdk-dark/effect.json","id":1,"visible":true,"passes":[]},{"file":"effects/sdk-blur/effect.json","id":2,"visible":true},{"file":"effects/sdk-dark/effect.json","id":3,"visible":false}]"#;
fn effect_pkg(doc: &str) -> Vec<u8> {
    pkg(&[
        ("scene.json", doc.as_bytes()),
        ("models/a.json", MODEL.as_bytes()),
        ("models/b.json", MODEL.as_bytes()),
        ("materials/flat.json", MAT.as_bytes()),
        ("materials/flat.tex", &tex()),
        (DARK_EFFECT, EFFECT_DOC_A),
        (BLUR_EFFECT, EFFECT_DOC_B),
    ])
}
fn effect_grants<'a>(
    p: &Package<'a>,
) -> [wallpaper_surface_sdk::scene_json::flat_assets::scene_effects::EffectGrant<'a>; 2] {
    use wallpaper_surface_sdk::{
        ImageGrade,
        scene_json::flat_assets::scene_effects::{EffectGrant, StaticEffect},
    };
    [
        EffectGrant {
            file: DARK_EFFECT,
            file_bytes: p.asset(DARK_EFFECT).unwrap(),
            operation: StaticEffect::Grade(ImageGrade::new(-500, 1000, 1000).unwrap()),
        },
        EffectGrant {
            file: BLUR_EFFECT,
            file_bytes: p.asset(BLUR_EFFECT).unwrap(),
            operation: StaticEffect::Blur(1),
        },
    ]
}
#[test]
fn authored_static_effect_order_scope_and_same_stack_reuse_reach_native_pixels() {
    use wallpaper_surface_sdk::{
        Extent, ImageGrade, blur_rgba, scene_json::flat_assets::scene_effects::*,
    };
    let doc = SCENE
        .replace(
            "\"origin\":\"0 1 0\",\"visible\":true,\"alpha\":1}",
            &format!("\"origin\":\"0 1 0\",\"visible\":true,\"alpha\":1{STACK}}}"),
        )
        .replace(
            "\"origin\":\"4 1 0\",\"visible\":true,\"alpha\":1}",
            &format!("\"origin\":\"4 1 0\",\"visible\":true,\"alpha\":1{STACK}}}"),
        );
    let bytes = effect_pkg(&doc);
    let p = pack(&bytes);
    let (scene, asset, stats) = import_static_effects(
        &p,
        json(),
        AssetBudget {
            rgba_bytes: 16,
            ..assets()
        },
        EffectBudget {
            instances: 6,
            grants: 2,
            working_bytes: 144,
        },
        &[grant(&p)],
        &effect_grants(&p),
        &[],
        vec![],
    )
    .unwrap();
    assert_eq!((asset.texture_decodes, asset.owned_rgba_bytes), (1, 8));
    assert_eq!(
        (
            stats.instances,
            stats.stacks_rendered,
            stats.stacks_reused,
            stats.live_passes,
            stats.owned_effect_bytes,
            stats.peak_working_bytes
        ),
        (6, 1, 1, 2, 8, 144)
    );
    let mut desired = PIXELS;
    ImageGrade::new(-500, 1000, 1000)
        .unwrap()
        .apply_rgba8(&mut desired)
        .unwrap();
    let desired = blur_rgba(&desired, Extent::new(2, 1).unwrap(), 1).unwrap();
    let expected = [desired.as_slice(), PIXELS.as_slice(), desired.as_slice()].concat();
    let frame = scene.render(&mut NoFonts).unwrap();
    assert_eq!(frame.pixels, expected);
    let surface = Surface::new(frame.extent);
    surface
        .publish(&surface.generation().unwrap(), &frame.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), expected);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    // Old entry point remains strict: authored effects require explicit reviewed grants.
    assert!(matches!(
        import_flat_package(&p, json(), assets(), &[grant(&p)], &[], vec![]),
        Err(AssetError::SceneInput(ImportError::UnsupportedField(_)))
    ));
}
#[test]
fn static_effect_fails_closed_on_grant_override_visibility_and_work_budget() {
    use wallpaper_surface_sdk::scene_json::flat_assets::scene_effects::*;
    let doc = SCENE.replace(
        "\"origin\":\"0 1 0\",\"visible\":true,\"alpha\":1}",
        &format!("\"origin\":\"0 1 0\",\"visible\":true,\"alpha\":1{STACK}}}"),
    );
    let bytes = effect_pkg(&doc);
    let p = pack(&bytes);
    let b = EffectBudget {
        instances: 3,
        grants: 2,
        working_bytes: 144,
    };
    let perform = |budget, ab, effects: &[EffectGrant<'_>]| {
        import_static_effects(&p, json(), ab, budget, &[grant(&p)], effects, &[], vec![])
    };
    assert!(matches!(
        perform(b, assets(), &[]),
        Err(Error::MissingGrant)
    ));
    assert!(matches!(
        perform(
            EffectBudget { instances: 2, ..b },
            assets(),
            &effect_grants(&p)
        ),
        Err(Error::Budget)
    ));
    assert!(matches!(
        perform(
            EffectBudget {
                working_bytes: 143,
                ..b
            },
            assets(),
            &effect_grants(&p)
        ),
        Err(Error::Budget)
    ));
    assert!(matches!(
        perform(
            b,
            AssetBudget {
                rgba_bytes: 15,
                ..assets()
            },
            &effect_grants(&p)
        ),
        Err(Error::Budget)
    ));
    let duplicate = effect_pkg(&doc);
    let foreign = pack(&duplicate);
    assert!(matches!(
        perform(b, assets(), &effect_grants(&foreign)),
        Err(Error::ForeignGrant)
    ));
    for (from, to) in [
        ("\"passes\":[]", "\"passes\":[{}]"),
        ("\"id\":2", "\"id\":1"),
        (
            "\"visible\":true,\"passes\"",
            "\"visible\":{\"value\":true,\"script\":\"x\"},\"passes\"",
        ),
        (DARK_EFFECT, "effects/not-here/effect.json"),
        (
            "\"id\":3,\"visible\":false",
            "\"id\":3,\"visible\":false,\"unknown\":1",
        ),
    ] {
        let edited = doc.replace(from, to);
        let bytes = effect_pkg(&edited);
        let p = pack(&bytes);
        assert!(
            import_static_effects(
                &p,
                json(),
                assets(),
                b,
                &[grant(&p)],
                &effect_grants(&p),
                &[],
                vec![]
            )
            .is_err(),
            "accepted {edited}"
        );
    }
}

const PARTICLE_LAYER: &str = r#"{"id":9,"origin":"1.5 0.5 0","visible":true,"alpha":1,"particle":"particles/sdk-test.json"}"#;
const PARTICLE_PRESET: &str = r#"{"material":"materials/sdk-particle.json","maxcount":1,"starttime":0,"flags":0,
"emitter":[{"name":"boxrandom","origin":"0 0 0","directions":"1 1 0","distancemin":"0 0 0","distancemax":"0 0 0","speedmin":0,"speedmax":0,"rate":1}],
"initializer":[{"name":"lifetimerandom","min":3,"max":3},{"name":"sizerandom","min":1,"max":1},{"name":"colorrandom","min":"0 0 255","max":"0 0 255"},{"name":"alpharandom","min":1,"max":1},{"name":"velocityrandom","min":"2 0 0","max":"2 0 0"}],
"operator":[{"name":"movement","gravity":"0 0 0","drag":0}],"renderer":[{"name":"sprite"}]}"#;
const PARTICLE_MATERIAL: &str = "materials/sdk-particle.json";
fn particle_pkg(scene: &str, preset: &str) -> Vec<u8> {
    pkg(&[
        ("scene.json", scene.as_bytes()),
        ("models/a.json", MODEL.as_bytes()),
        ("models/b.json", MODEL.as_bytes()),
        ("materials/flat.json", MAT.as_bytes()),
        ("materials/flat.tex", &tex()),
        ("particles/sdk-test.json", preset.as_bytes()),
        (PARTICLE_MATERIAL, b"sdk synthetic reviewed solid material"),
    ])
}
fn particle_doc(layer: &str) -> String {
    let mut doc = SCENE.trim_end().strip_suffix("]}").unwrap().to_owned();
    doc.push(',');
    doc.push_str(layer);
    doc.push_str("]}");
    doc
}
fn particle_budget()
-> wallpaper_surface_sdk::scene_json::flat_assets::scene_particles::ParticleBudget {
    wallpaper_surface_sdk::scene_json::flat_assets::scene_particles::ParticleBudget {
        document: json(),
        seed: 77,
        glyphs: PainterBudget {
            glyph_entries: 0,
            glyph_bytes: 0,
        },
    }
}
fn solid_grant<'a>(
    p: &Package<'a>,
) -> wallpaper_surface_sdk::scene_json::flat_assets::scene_particles::SolidMaterialGrant<'a> {
    wallpaper_surface_sdk::scene_json::flat_assets::scene_particles::SolidMaterialGrant {
        path: PARTICLE_MATERIAL,
        bytes: p.asset(PARTICLE_MATERIAL).unwrap(),
    }
}
fn clock(seconds: u64) -> ClockInput {
    ClockInput {
        utc_millis: (seconds * 1000) as i64,
        offset_minutes: 0,
        monotonic: Duration::from_secs(seconds),
    }
}
#[test]
fn authored_particle_layer_clock_seek_pause_and_native_pixels() {
    use wallpaper_surface_sdk::scene_json::flat_assets::scene_particles::*;
    let doc = particle_doc(PARTICLE_LAYER);
    let bytes = particle_pkg(&doc, PARTICLE_PRESET);
    let p = pack(&bytes);
    let (mut scene, stats) = import_particle_scene(
        &p,
        json(),
        assets(),
        particle_budget(),
        &[grant(&p)],
        &solid_grant(&p),
        &[],
        vec![],
    )
    .unwrap();
    assert_eq!(stats.texture_decodes, 1);
    let budget = FrameBudget {
        rgba_bytes: 48,
        live_particles: 1,
        pixel_blends: 1,
    };
    assert!(matches!(
        scene.render(&mut NoFonts, 1, budget),
        Err(Error::Scene(SceneError::NotInitialized))
    ));
    scene.tick(clock(0), Tick::Frame).unwrap();
    assert_eq!(
        scene.render(&mut NoFonts, 1, budget).unwrap().pixels,
        PIXELS.repeat(3)
    );
    let mut at_one = PIXELS.repeat(3);
    at_one[4..8].copy_from_slice(&[0, 0, 255, 255]);
    scene.tick(clock(1), Tick::Frame).unwrap();
    assert_eq!(
        scene.render(&mut NoFonts, 1, budget).unwrap().pixels,
        at_one
    );
    {
        let (base, sample) = scene.render_plan(1).unwrap();
        assert_eq!(
            base.extent(),
            wallpaper_surface_sdk::Extent::new(6, 1).unwrap()
        );
        assert_eq!(base.items().count(), 3);
        assert_eq!(sample.playhead, Duration::from_secs(1));
        assert_eq!(sample.particles.len(), 1);
        assert_eq!(sample.particles[0].center, [1.5, 0.5]);
    }
    scene.tick(clock(1), Tick::Pause).unwrap();
    scene.tick(clock(20), Tick::Frame).unwrap();
    assert_eq!(
        scene.render(&mut NoFonts, 1, budget).unwrap().pixels,
        at_one
    );
    let mut at_two = PIXELS.repeat(3);
    at_two[12..16].copy_from_slice(&[0, 0, 255, 255]);
    scene
        .tick(clock(21), Tick::Seek(Duration::from_secs(2)))
        .unwrap();
    let frame = scene.render(&mut NoFonts, 1, budget).unwrap();
    assert_eq!(frame.pixels, at_two);
    let surface = Surface::new(frame.extent);
    surface
        .publish(&surface.generation().unwrap(), frame.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), at_two);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    scene
        .tick(clock(22), Tick::Seek(Duration::from_secs(1)))
        .unwrap();
    assert_eq!(
        scene.render(&mut NoFonts, 1, budget).unwrap().pixels,
        at_one
    );
    for _ in 0..59 {
        assert_eq!(
            scene.render(&mut NoFonts, 1, budget).unwrap().pixels,
            at_one
        );
    }
    assert!(scene.sample_stats().unchanged_playhead_hits >= 59);
    assert_eq!(scene.paint_stats().frame_growths, 1);
    assert!(matches!(
        scene.render(
            &mut NoFonts,
            1,
            FrameBudget {
                rgba_bytes: 47,
                ..budget
            }
        ),
        Err(Error::Budget)
    ));
    assert!(matches!(
        scene.render(
            &mut NoFonts,
            1,
            FrameBudget {
                live_particles: 0,
                ..budget
            }
        ),
        Err(Error::Particle(
            wallpaper_surface_sdk::particles::ParticleError::Budget
        ))
    ));
    scene.close();
    assert_eq!(scene.paint_stats().retained_frame_capacity, 0);
    assert_eq!(scene.sample_stats().retained_capacity, 0);
    assert!(matches!(
        scene.render(&mut NoFonts, 1, budget),
        Err(Error::Scene(SceneError::Closed))
    ));
}
#[test]
fn particle_scene_rejects_unsupported_geometry_dynamics_order_and_grants() {
    use wallpaper_surface_sdk::scene_json::flat_assets::scene_particles::*;
    let doc = particle_doc(PARTICLE_LAYER);
    let bytes = particle_pkg(&doc, PARTICLE_PRESET);
    let p = pack(&bytes);
    let other = particle_pkg(&doc, PARTICLE_PRESET);
    let foreign = pack(&other);
    assert!(matches!(
        import_particle_scene(
            &p,
            json(),
            assets(),
            particle_budget(),
            &[grant(&p)],
            &solid_grant(&foreign),
            &[],
            vec![]
        ),
        Err(Error::ForeignGrant)
    ));
    for (from, to) in [
        ("\"rate\":1", "\"rate\":1.5"),
        ("\"drag\":0", "\"drag\":1"),
        ("\"distancemax\":\"0 0 0\"", "\"distancemax\":\"1 1 0\""),
        ("\"max\":3", "\"max\":4"),
        ("\"name\":\"sprite\"", "\"name\":\"rope\""),
        ("\"name\":\"movement\"", "\"name\":\"unknown\""),
        ("\"flags\":0", "\"flags\":4"),
        ("\"starttime\":0", "\"starttime\":-1"),
    ] {
        let edited = PARTICLE_PRESET.replace(from, to);
        let bytes = particle_pkg(&doc, &edited);
        let p = pack(&bytes);
        assert!(
            import_particle_scene(
                &p,
                json(),
                assets(),
                particle_budget(),
                &[grant(&p)],
                &solid_grant(&p),
                &[],
                vec![]
            )
            .is_err(),
            "accepted {edited}"
        );
    }
    let first = SCENE.replace("\"objects\":[", &format!("\"objects\":[{PARTICLE_LAYER},"));
    let bytes = particle_pkg(&first, PARTICLE_PRESET);
    let p = pack(&bytes);
    assert!(matches!(
        import_particle_scene(
            &p,
            json(),
            assets(),
            particle_budget(),
            &[grant(&p)],
            &solid_grant(&p),
            &[],
            vec![]
        ),
        Err(Error::UnsupportedLayerOrder)
    ));
    let duplicate = particle_doc(&PARTICLE_LAYER.replace("\"id\":9", "\"id\":1"));
    let bytes = particle_pkg(&duplicate, PARTICLE_PRESET);
    let p = pack(&bytes);
    assert!(matches!(
        import_particle_scene(
            &p,
            json(),
            assets(),
            particle_budget(),
            &[grant(&p)],
            &solid_grant(&p),
            &[],
            vec![]
        ),
        Err(Error::DuplicateId)
    ));
    let dynamic = particle_doc(
        &PARTICLE_LAYER.replace("\"alpha\":1", "\"alpha\":{\"value\":1,\"user\":\"x\"}"),
    );
    let bytes = particle_pkg(&dynamic, PARTICLE_PRESET);
    let p = pack(&bytes);
    assert!(
        import_particle_scene(
            &p,
            json(),
            assets(),
            particle_budget(),
            &[grant(&p)],
            &solid_grant(&p),
            &[],
            vec![]
        )
        .is_err()
    );
}

#[test]
fn one_package_combines_static_effects_and_topmost_animated_particle_without_repeat_decode() {
    use wallpaper_surface_sdk::{
        Extent, ImageGrade, blur_rgba,
        scene_json::flat_assets::{scene_effects::EffectBudget, scene_particles::*},
    };
    let doc = particle_doc(PARTICLE_LAYER)
        .replace(
            "\"origin\":\"0 1 0\",\"visible\":true,\"alpha\":1}",
            &format!("\"origin\":\"0 1 0\",\"visible\":true,\"alpha\":1{STACK}}}"),
        )
        .replace(
            "\"origin\":\"4 1 0\",\"visible\":true,\"alpha\":1}",
            &format!("\"origin\":\"4 1 0\",\"visible\":true,\"alpha\":1{STACK}}}"),
        );
    let bytes = pkg(&[
        ("scene.json", doc.as_bytes()),
        ("models/a.json", MODEL.as_bytes()),
        ("models/b.json", MODEL.as_bytes()),
        ("materials/flat.json", MAT.as_bytes()),
        ("materials/flat.tex", &tex()),
        ("particles/sdk-test.json", PARTICLE_PRESET.as_bytes()),
        (PARTICLE_MATERIAL, b"sdk synthetic reviewed solid material"),
        (DARK_EFFECT, EFFECT_DOC_A),
        (BLUR_EFFECT, EFFECT_DOC_B),
    ]);
    let p = pack(&bytes);
    let b = EffectBudget {
        instances: 6,
        grants: 2,
        working_bytes: 144,
    };
    let a = AssetBudget {
        rgba_bytes: 16,
        ..assets()
    };
    let f = FrameBudget {
        rgba_bytes: 48,
        live_particles: 1,
        pixel_blends: 1,
    };
    let (mut scene, assets, stats) = import_particle_scene_with_effects(
        &p,
        JsonBudget {
            grants: 4,
            ..json()
        },
        a,
        particle_budget(),
        &[grant(&p)],
        &solid_grant(&p),
        &[],
        vec![],
        b,
        &effect_grants(&p),
    )
    .unwrap();
    assert_eq!(
        (
            assets.texture_decodes,
            assets.owned_rgba_bytes,
            stats.stacks_rendered,
            stats.stacks_reused,
            stats.owned_effect_bytes
        ),
        (1, 8, 1, 1, 8)
    );
    let mut desired = PIXELS;
    ImageGrade::new(-500, 1000, 1000)
        .unwrap()
        .apply_rgba8(&mut desired)
        .unwrap();
    let desired = blur_rgba(&desired, Extent::new(2, 1).unwrap(), 1).unwrap();
    let baked = [desired.as_slice(), PIXELS.as_slice(), desired.as_slice()].concat();
    scene.tick(clock(0), Tick::Frame).unwrap();
    assert_eq!(scene.render(&mut NoFonts, 1, f).unwrap().pixels, baked);
    let mut expected = baked.clone();
    expected[4..8].copy_from_slice(&[0, 0, 255, 255]);
    scene.tick(clock(1), Tick::Frame).unwrap();
    assert_eq!(scene.render(&mut NoFonts, 1, f).unwrap().pixels, expected);
    scene.tick(clock(1), Tick::Seek(Duration::ZERO)).unwrap();
    assert_eq!(scene.render(&mut NoFonts, 1, f).unwrap().pixels, baked);
    scene
        .tick(clock(2), Tick::Seek(Duration::from_secs(2)))
        .unwrap();
    let mut expected = baked.clone();
    expected[12..16].copy_from_slice(&[0, 0, 255, 255]);
    let frame = scene.render(&mut NoFonts, 1, f).unwrap();
    assert_eq!(frame.pixels, expected);
    let surface = Surface::new(frame.extent);
    surface
        .publish(&surface.generation().unwrap(), frame.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), expected);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    assert!(matches!(
        import_particle_scene_with_effects(
            &p,
            JsonBudget {
                grants: 3,
                ..json()
            },
            a,
            particle_budget(),
            &[grant(&p)],
            &solid_grant(&p),
            &[],
            vec![],
            b,
            &effect_grants(&p)
        ),
        Err(Error::Budget)
    ));
    assert!(
        import_particle_scene(
            &p,
            json(),
            a,
            particle_budget(),
            &[grant(&p)],
            &solid_grant(&p),
            &[],
            vec![]
        )
        .is_err()
    );
}

const USER_DOC: &str = r#"{"general":{"orthogonalprojection":{"width":6,"height":1}},"objects":[
{"id":1,"image":"models/a.json","alignment":"topleft","origin":"0 1 0","visible":true,"alpha":1},
{"id":2,"image":"models/b.json","alignment":"topleft","origin":"2 1 0","visible":{"user":"show","value":false},"alpha":0.5},
{"id":3,"image":"models/a.json","alignment":"topleft","origin":"4 1 0","visible":true,"alpha":{"user":"opacity","value":1}},
{"id":4,"text":{"user":"caption","value":"A"},"font":"Tiny","pointsize":1,"horizontalalign":"left","verticalalign":"top","origin":"0 1 0","visible":true,"alpha":1,"color":"0 0 1"},
{"id":5,"text":{"user":"caption","value":"A"},"font":"Tiny","pointsize":1,"horizontalalign":"left","verticalalign":"top","origin":"2 1 0","visible":true,"alpha":1,"color":"0 0 1"}
]}"#;
fn user_grants()
-> [wallpaper_surface_sdk::scene_json::flat_assets::user_properties::PropertyGrant<'static>; 3] {
    use wallpaper_surface_sdk::scene_json::flat_assets::user_properties::*;
    [
        PropertyGrant {
            key: "show",
            kind: Kind::Visibility,
        },
        PropertyGrant {
            key: "opacity",
            kind: Kind::Opacity { min: 0., max: 1. },
        },
        PropertyGrant {
            key: "caption",
            kind: Kind::Text { max_utf8_bytes: 4 },
        },
    ]
}
fn user_budget() -> wallpaper_surface_sdk::scene_json::flat_assets::user_properties::PropertyBudget
{
    wallpaper_surface_sdk::scene_json::flat_assets::user_properties::PropertyBudget {
        targets: 4,
        updates: 3,
        patch_text_bytes: 2,
    }
}
fn user_font() -> FontGrant<'static> {
    FontGrant {
        reference: "Tiny",
        point_size: 1,
        font_id: 88,
        size_px: 1,
    }
}
struct UserFont;
impl TextRasterizer for UserFont {
    fn rasterize(
        &mut self,
        font: u64,
        size: u32,
        text: &str,
    ) -> Result<Option<TextMask>, SceneError> {
        assert_eq!((font, size), (88, 1));
        let coverage = match text {
            "A" => vec![255, 0],
            "B" => vec![0, 255],
            _ => return Err(SceneError::RasterFailure),
        };
        Ok(Some(TextMask {
            extent: wallpaper_surface_sdk::Extent::new(2, 1).unwrap(),
            coverage,
        }))
    }
}
#[test]
fn actual_user_bound_text_fanout_opacity_visibility_atomic_pixels_and_native_lease() {
    use wallpaper_surface_sdk::scene_json::flat_assets::user_properties::*;
    let bytes = make(USER_DOC, MODEL, MODEL, MAT, &tex());
    let p = pack(&bytes);
    let (mut owner, stats) = import_user_scene(
        &p,
        json(),
        assets(),
        user_budget(),
        &[grant(&p)],
        &[user_font()],
        vec![],
        &user_grants(),
    )
    .unwrap();
    assert_eq!(stats.texture_decodes, 1);
    owner.tick(clock(0), Tick::Frame).unwrap();
    let old = [
        0, 0, 255, 255, 0, 200, 0, 128, 0, 0, 255, 255, 0, 0, 0, 0, 255, 0, 0, 255, 0, 200, 0, 128,
    ];
    assert_eq!(owner.scene().render(&mut UserFont).unwrap().pixels, old);
    assert_eq!(
        owner
            .update(&[
                Update {
                    key: "show",
                    value: Value::Visibility(true)
                },
                Update {
                    key: "caption",
                    value: Value::Text("B")
                },
                Update {
                    key: "opacity",
                    value: Value::Opacity(0.5)
                }
            ])
            .unwrap(),
        4
    );
    let expected = [
        255, 0, 0, 255, 0, 0, 255, 255, 255, 0, 0, 128, 0, 0, 255, 255, 255, 0, 0, 128, 0, 200, 0,
        64,
    ];
    let frame = owner.scene().render(&mut UserFont).unwrap();
    assert_eq!(frame.pixels, expected);
    let surface = Surface::new(frame.extent);
    surface
        .publish(&surface.generation().unwrap(), &frame.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), expected);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    for (updates, error) in [
        (
            vec![
                Update {
                    key: "show",
                    value: Value::Visibility(false),
                },
                Update {
                    key: "caption",
                    value: Value::Text("é"),
                },
            ],
            Error::Budget,
        ),
        (
            vec![Update {
                key: "caption",
                value: Value::Text("AAAAA"),
            }],
            Error::InvalidValue,
        ),
        (
            vec![Update {
                key: "show",
                value: Value::Opacity(0.),
            }],
            Error::WrongKind,
        ),
        (
            vec![Update {
                key: "opacity",
                value: Value::Opacity(f64::NAN),
            }],
            Error::InvalidValue,
        ),
        (
            vec![
                Update {
                    key: "show",
                    value: Value::Visibility(false),
                },
                Update {
                    key: "show",
                    value: Value::Visibility(true),
                },
            ],
            Error::DuplicateUpdate,
        ),
        (
            vec![Update {
                key: "unknown",
                value: Value::Visibility(false),
            }],
            Error::UnknownProperty,
        ),
    ] {
        assert_eq!(owner.update(&updates).unwrap_err(), error);
        assert_eq!(
            owner.scene().render(&mut UserFont).unwrap().pixels,
            expected
        );
    }
    owner.tick(clock(1), Tick::Pause).unwrap();
    owner
        .update(&[Update {
            key: "show",
            value: Value::Visibility(false),
        }])
        .unwrap();
    let hidden = owner.scene().render(&mut UserFont).unwrap();
    assert_eq!(&hidden.pixels[8..12], [0, 0, 0, 0]);
    assert_eq!(&hidden.pixels[12..16], [0, 0, 255, 255]);
    owner.close();
    assert_eq!(
        owner.update(&[]).unwrap_err(),
        Error::Scene(SceneError::Closed)
    );
}
#[test]
fn authored_user_import_preserves_old_strict_import_rejects_mixed_authority() {
    use wallpaper_surface_sdk::scene_json::flat_assets::user_properties::*;
    let bytes = make(USER_DOC, MODEL, MODEL, MAT, &tex());
    let p = pack(&bytes);
    assert!(matches!(
        import_flat_package(&p, json(), assets(), &[grant(&p)], &[user_font()], vec![]),
        Err(AssetError::SceneInput(ImportError::WrongType(_)))
    ));
    assert!(matches!(
        import_user_scene(
            &p,
            json(),
            assets(),
            user_budget(),
            &[grant(&p)],
            &[user_font()],
            vec![],
            &[]
        ),
        Err(Error::MissingGrant)
    ));
    assert!(matches!(
        import_user_scene(
            &p,
            JsonBudget {
                grants: 4,
                ..json()
            },
            assets(),
            user_budget(),
            &[grant(&p)],
            &[user_font()],
            vec![],
            &user_grants()
        ),
        Err(Error::Budget)
    ));
    let conflicting = Binding::Numeric {
        layer: 3,
        field: NumericField::Opacity,
        domain: TimelineDomain::Playhead,
        interpolation: Interpolation::Step,
        keys: vec![Key {
            position: 0.,
            value: 1.,
        }],
    };
    assert!(matches!(
        import_user_scene(
            &p,
            json(),
            assets(),
            user_budget(),
            &[grant(&p)],
            &[user_font()],
            vec![conflicting],
            &user_grants()
        ),
        Err(Error::Scene(SceneError::PatchDenied))
    ));
    for edited in [
        USER_DOC.replace(
            "\"user\":\"caption\"",
            "\"user\":\"caption\",\"script\":\"never\"",
        ),
        USER_DOC.replace(
            "\"user\":\"show\",\"value\":false",
            "\"user\":\"opacity\",\"value\":false",
        ),
        USER_DOC.replace(
            "\"alpha\":0.5",
            "\"alpha\":{\"user\":\"opacity\",\"value\":0.5}",
        ),
        USER_DOC.replace(
            "\"user\":\"opacity\",\"value\":1",
            "\"user\":\"opacity\",\"value\":2",
        ),
        USER_DOC.replace(
            "\"user\":\"caption\",\"value\":\"A\"",
            "\"user\":\"caption\",\"value\":\"AAAAA\"",
        ),
        USER_DOC.replace(
            "\"visible\":true,\"alpha\":{\"user\":\"opacity\"",
            "\"visible\":false,\"alpha\":{\"user\":\"opacity\"",
        ),
    ] {
        let bytes = make(&edited, MODEL, MODEL, MAT, &tex());
        let p = pack(&bytes);
        assert!(
            import_user_scene(
                &p,
                json(),
                assets(),
                user_budget(),
                &[grant(&p)],
                &[user_font()],
                vec![],
                &user_grants()
            )
            .is_err(),
            "accepted {edited}"
        );
    }
}

#[test]
fn unified_scene_combines_literal_user_controls_effect_stack_and_particle_clock() {
    use wallpaper_surface_sdk::{
        Extent, ImageGrade, blur_rgba,
        scene_json::flat_assets::{
            scene_effects::EffectBudget,
            scene_particles::*,
            user_properties::{Update, Value},
        },
    };
    let layer = PARTICLE_LAYER.replace("1.5 0.5 0", "4.5 0.5 0");
    let mut doc = USER_DOC.trim_end().strip_suffix("]}").unwrap().to_owned();
    doc.push(',');
    doc.push_str(&layer);
    doc.push_str("]}");
    let doc = doc.replace(
        "\"origin\":\"0 1 0\",\"visible\":true,\"alpha\":1}",
        &format!("\"origin\":\"0 1 0\",\"visible\":true,\"alpha\":1{STACK}}}"),
    );
    let bytes = pkg(&[
        ("scene.json", doc.as_bytes()),
        ("models/a.json", MODEL.as_bytes()),
        ("models/b.json", MODEL.as_bytes()),
        ("materials/flat.json", MAT.as_bytes()),
        ("materials/flat.tex", &tex()),
        ("particles/sdk-test.json", PARTICLE_PRESET.as_bytes()),
        (PARTICLE_MATERIAL, b"sdk synthetic reviewed solid material"),
        (DARK_EFFECT, EFFECT_DOC_A),
        (BLUR_EFFECT, EFFECT_DOC_B),
    ]);
    let p = pack(&bytes);
    let b = EffectBudget {
        instances: 3,
        grants: 2,
        working_bytes: 144,
    };
    let a = AssetBudget {
        rgba_bytes: 16,
        ..assets()
    };
    let f = FrameBudget {
        rgba_bytes: 48,
        live_particles: 1,
        pixel_blends: 1,
    };
    let (mut scene, asset, stats) = import_particle_scene_with_effects_and_properties(
        &p,
        JsonBudget {
            grants: 8,
            ..json()
        },
        a,
        particle_budget(),
        &[grant(&p)],
        &solid_grant(&p),
        &[user_font()],
        vec![],
        b,
        &effect_grants(&p),
        user_budget(),
        &user_grants(),
    )
    .unwrap();
    assert_eq!(
        (
            asset.texture_decodes,
            stats.stacks_rendered,
            stats.owned_effect_bytes
        ),
        (1, 1, 8)
    );
    let mut desired = PIXELS;
    ImageGrade::new(-500, 1000, 1000)
        .unwrap()
        .apply_rgba8(&mut desired)
        .unwrap();
    let baked = blur_rgba(&desired, Extent::new(2, 1).unwrap(), 1).unwrap();
    let base = [
        &[0, 0, 255, 255],
        &baked[4..8],
        &[0, 0, 255, 255, 0, 0, 0, 0],
        PIXELS.as_slice(),
    ]
    .concat();
    scene.tick(clock(0), Tick::Frame).unwrap();
    assert_eq!(scene.render(&mut UserFont, 1, f).unwrap().pixels, base);
    scene.tick(clock(1), Tick::Frame).unwrap();
    let mut expected = base.clone();
    expected[16..20].copy_from_slice(&[0, 0, 255, 255]);
    assert_eq!(scene.render(&mut UserFont, 1, f).unwrap().pixels, expected);
    scene.tick(clock(1), Tick::Pause).unwrap();
    assert_eq!(
        scene
            .update_properties(&[
                Update {
                    key: "show",
                    value: Value::Visibility(true)
                },
                Update {
                    key: "caption",
                    value: Value::Text("B")
                },
                Update {
                    key: "opacity",
                    value: Value::Opacity(0.5)
                }
            ])
            .unwrap(),
        4
    );
    let expected = [
        &baked[..4],
        &[
            0, 0, 255, 255, 255, 0, 0, 128, 0, 0, 255, 255, 0, 0, 255, 255, 0, 200, 0, 64,
        ],
    ]
    .concat();
    let frame = scene.render(&mut UserFont, 1, f).unwrap();
    assert_eq!(frame.pixels, expected);
    let surface = Surface::new(frame.extent);
    surface
        .publish(&surface.generation().unwrap(), frame.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), expected);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    scene.tick(clock(20), Tick::Seek(Duration::ZERO)).unwrap();
    let mut rewind = expected.clone();
    rewind[16..20].copy_from_slice(&[255, 0, 0, 128]);
    assert_eq!(scene.render(&mut UserFont, 1, f).unwrap().pixels, rewind);
    assert!(matches!(
        import_particle_scene_with_effects_and_properties(
            &p,
            JsonBudget {
                grants: 7,
                ..json()
            },
            a,
            particle_budget(),
            &[grant(&p)],
            &solid_grant(&p),
            &[user_font()],
            vec![],
            b,
            &effect_grants(&p),
            user_budget(),
            &user_grants()
        ),
        Err(Error::Budget)
    ));
    scene.close();
    assert_eq!(
        scene.update_properties(&[]).unwrap_err(),
        Error::Scene(SceneError::Closed)
    );
}

const TRANSFORM_DOC: &str = r#"{"general":{"orthogonalprojection":{"width":8,"height":4}},"objects":[
{"id":1,"image":"models/a.json","alignment":"center","origin":"2 3 0","scale":"2 2 1","angles":"0 0 0","visible":true,"alpha":1},
{"id":2,"image":"models/b.json","alignment":"center","origin":"5.5 2 0","angles":"0 0 90","color":"0.5 1 1","visible":true,"alpha":1},
{"id":3,"image":"models/a.json","alignment":"topleft","origin":"-1 1 0","scale":"2 1 1","visible":true,"alpha":1}
]}"#;
#[test]
fn actual_static_image_transforms_rotation_pivots_tint_nearest_clipping_and_native_pixels() {
    use wallpaper_surface_sdk::scene_json::flat_assets::scene_transforms::*;
    let mut raw = tex();
    raw[22..26].copy_from_slice(&1u32.to_le_bytes());
    let bytes = make(TRANSFORM_DOC, MODEL, MODEL, MAT, &raw);
    let p = pack(&bytes);
    let (scene, stats) = import_transformed_flat_package(
        &p,
        json(),
        AssetBudget {
            rgba_bytes: 8,
            ..assets()
        },
        &[grant(&p)],
        &[],
        vec![],
    )
    .unwrap();
    assert_eq!((stats.texture_decodes, stats.owned_rgba_bytes), (1, 8));
    let mut expected = vec![0; 8 * 4 * 4];
    let r = [255, 0, 0, 255];
    let g = [0, 200, 0, 128];
    let mut put = |x: usize, y: usize, color: [u8; 4]| {
        let i = (y * 8 + x) * 4;
        expected[i..i + 4].copy_from_slice(&color);
    };
    for y in 0..2 {
        for x in 0..4 {
            put(x, y, if x < 2 { r } else { g });
        }
    }
    put(5, 1, g);
    put(5, 2, [128, 0, 0, 255]);
    put(0, 3, r);
    put(1, 3, g);
    put(2, 3, g);
    let frame = scene.render(&mut NoFonts).unwrap();
    assert_eq!(frame.pixels, expected);
    let surface = Surface::new(frame.extent);
    surface
        .publish(&surface.generation().unwrap(), &frame.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), expected);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    assert!(import_flat_package(&p, json(), assets(), &[grant(&p)], &[], vec![]).is_err());
}
#[test]
fn linear_texture_flag_and_all_pivots_right_angle_variants_independent_reference() {
    use wallpaper_surface_sdk::scene_json::flat_assets::scene_transforms::*;
    let one = |alignment: &str, x: f64, y: f64, angle: i32, scale: &str| {
        format!(
            r#"{{"general":{{"orthogonalprojection":{{"width":4,"height":4}}}},"objects":[{{"id":1,"image":"models/a.json","alignment":"{alignment}","origin":"{x} {y} 0","angles":"0 0 {angle}","scale":"{scale}","visible":true,"alpha":1}}]}}"#
        )
    };
    let doc = one("topleft", 0., 4., 0, "2 1 1");
    let bytes = make(&doc, MODEL, MODEL, MAT, &tex());
    let p = pack(&bytes);
    let (scene, _) =
        import_transformed_flat_package(&p, json(), assets(), &[grant(&p)], &[], vec![]).unwrap();
    let frame = scene.render(&mut NoFonts).unwrap();
    assert_eq!(
        &frame.pixels[..16],
        [
            255, 0, 0, 255, 191, 50, 0, 223, 64, 150, 0, 160, 0, 200, 0, 128
        ]
    );
    // Same physical rectangle at x=1,y=1 under each of nine pivot names.
    let pivots = [
        ("topleft", 1., 3.),
        ("top", 2., 3.),
        ("topright", 3., 3.),
        ("right", 3., 2.5),
        ("bottomright", 3., 2.),
        ("bottom", 2., 2.),
        ("bottomleft", 1., 2.),
        ("left", 1., 2.5),
        ("center", 2., 2.5),
    ];
    let mut baseline = None;
    for (a, x, y) in pivots {
        let doc = one(a, x, y, 0, "1 1 1");
        let bytes = make(&doc, MODEL, MODEL, MAT, &tex());
        let p = pack(&bytes);
        let (scene, _) =
            import_transformed_flat_package(&p, json(), assets(), &[grant(&p)], &[], vec![])
                .unwrap();
        let pixels = scene.render(&mut NoFonts).unwrap().pixels;
        if let Some(expected) = &baseline {
            assert_eq!(&pixels, expected, "{a}");
        } else {
            baseline = Some(pixels);
        }
    }
    for (angle, positions) in [
        (0, [(1, 1), (2, 1)]),
        (90, [(1, 2), (1, 1)]),
        (180, [(2, 1), (1, 1)]),
        (-90, [(1, 1), (1, 2)]),
    ] {
        let (x, y) = if angle == 90 || angle == -90 {
            (1.5, 2.)
        } else {
            (2., 2.5)
        };
        let doc = one("center", x, y, angle, "1 1 1");
        let bytes = make(&doc, MODEL, MODEL, MAT, &tex());
        let p = pack(&bytes);
        let (scene, _) =
            import_transformed_flat_package(&p, json(), assets(), &[grant(&p)], &[], vec![])
                .unwrap();
        let frame = scene.render(&mut NoFonts).unwrap();
        let mut expected = vec![0; 64];
        for ((x, y), color) in positions.into_iter().zip(PIXELS.as_chunks::<4>().0.iter()) {
            let i = (y * 4 + x) * 4;
            expected[i..i + 4].copy_from_slice(color);
        }
        assert_eq!(frame.pixels, expected, "angle {angle}");
    }
    for doc in [
        one("center", 1., 2., 0, "1 1 1"),
        one("unknown", 0., 4., 0, "1 1 1"),
        one("topleft", 0., 4., 45, "1 1 1"),
        one("topleft", 0., 4., 0, "-1 1 1"),
        one("topleft", 0., 4., 0, "1.2 1 1"),
    ] {
        let bytes = make(&doc, MODEL, MODEL, MAT, &tex());
        let p = pack(&bytes);
        assert!(
            import_transformed_flat_package(&p, json(), assets(), &[grant(&p)], &[], vec![])
                .is_err(),
            "accepted {doc}"
        );
    }
}

#[test]
fn authored_tex_sprite_atlas_uses_one_decode_shared_playhead_and_frame_sized_transforms() {
    use wallpaper_surface_sdk::scene_json::flat_assets::scene_sprites::*;
    let mut raw = b"TEXV0005\0TEXI0001\0".to_vec();
    for word in [0u32, 5, 4, 2, 4, 2, 0] {
        raw.extend_from_slice(&word.to_le_bytes());
    }
    raw.extend_from_slice(b"TEXB0001\0");
    for word in [1u32, 1, 4, 2, 32] {
        raw.extend_from_slice(&word.to_le_bytes());
    }
    let second = [0, 0, 255, 255, 255, 255, 255, 255];
    raw.extend_from_slice(&PIXELS);
    raw.extend_from_slice(&[9; 16]);
    raw.extend_from_slice(&second);
    raw.extend_from_slice(b"TEXS0001\0");
    raw.extend_from_slice(&2u32.to_le_bytes());
    for (x, y, t) in [(0u32, 0u32, 0.25f32), (2, 1, 0.75)] {
        for word in [0, t.to_bits(), x, y, 2, 0, 0, 1] {
            raw.extend_from_slice(&word.to_le_bytes());
        }
    }
    let doc = SCENE
        .replace("\"width\":6,\"height\":1", "\"width\":8,\"height\":1")
        .replace(
            "\"origin\":\"4 1 0\"",
            "\"origin\":\"4 1 0\",\"scale\":\"2 1 1\"",
        );
    let bytes = make(&doc, MODEL, MODEL, MAT, &raw);
    let p = pack(&bytes);
    let b = SpriteImportBudget {
        atlases: 1,
        frames: 2,
        table_bytes: 64,
    };
    let (mut scene, asset, sprite) = import_animated_flat_package(
        &p,
        json(),
        AssetBudget {
            rgba_bytes: 32,
            ..assets()
        },
        b,
        &[grant(&p)],
        &[],
        vec![],
    )
    .unwrap();
    assert_eq!(
        (
            asset.texture_decodes,
            asset.owned_rgba_bytes,
            sprite.atlases,
            sprite.frames,
            sprite.table_bytes
        ),
        (1, 32, 1, 2, 64)
    );
    let expanded = |frame: &[u8; 8]| {
        [
            frame.as_slice(),
            frame.as_slice(),
            &frame[..4],
            &frame[..4],
            &frame[4..],
            &frame[4..],
        ]
        .concat()
    };
    scene.tick(clock(0), Tick::Frame).unwrap();
    assert_eq!(
        scene.render(&mut NoFonts).unwrap().pixels,
        expanded(&PIXELS)
    );
    scene
        .tick(clock(1), Tick::Seek(Duration::from_millis(250)))
        .unwrap();
    let frame = scene.render(&mut NoFonts).unwrap();
    assert_eq!(frame.pixels, expanded(&second));
    let surface = Surface::new(frame.extent);
    surface
        .publish(&surface.generation().unwrap(), &frame.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), expanded(&second));
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    scene
        .tick(clock(2), Tick::Seek(Duration::from_secs(1)))
        .unwrap();
    assert_eq!(
        scene.render(&mut NoFonts).unwrap().pixels,
        expanded(&PIXELS)
    );
    assert!(matches!(
        import_flat_package(&p, json(), assets(), &[grant(&p)], &[], vec![]),
        Err(AssetError::Texture(TextureError::UnsupportedFlags(5)))
    ));
    assert!(matches!(
        import_animated_flat_package(
            &p,
            json(),
            assets(),
            SpriteImportBudget { atlases: 0, ..b },
            &[grant(&p)],
            &[],
            vec![]
        ),
        Err(AssetError::Budget)
    ));
}

#[test]
fn actual_texb4_nonvideo_r8_flat_scene_dedup_native_pixels() {
    let mut raw = b"TEXV0005\0TEXI0001\0".to_vec();
    for word in [9u32, 0, 2, 1, 2, 1, 0] {
        raw.extend_from_slice(&word.to_le_bytes());
    }
    raw.extend_from_slice(b"TEXB0004\0");
    for word in [1u32, u32::MAX, 0, 1, 2, 1, 0, 2, 2] {
        raw.extend_from_slice(&word.to_le_bytes());
    }
    raw.extend_from_slice(&[50, 200]);
    let bytes = make(SCENE, MODEL, MODEL, MAT, &raw);
    let p = pack(&bytes);
    let (scene, stats) = import_flat_package(
        &p,
        json(),
        AssetBudget {
            rgba_bytes: 8,
            ..assets()
        },
        &[grant(&p)],
        &[],
        vec![],
    )
    .unwrap();
    assert_eq!(
        (
            stats.texture_decodes,
            stats.stored_texture_bytes,
            stats.owned_rgba_bytes
        ),
        (1, 2, 8)
    );
    let frame = scene.render(&mut NoFonts).unwrap();
    let expected = [50, 50, 50, 255, 200, 200, 200, 255].repeat(3);
    assert_eq!(frame.pixels, expected);
    let surface = Surface::new(frame.extent);
    surface
        .publish(&surface.generation().unwrap(), &frame.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), expected);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
}

#[test]
fn authored_mipped_texture_validates_lower_level_but_cpu_base_decodes_once() {
    use wallpaper_surface_sdk::scene_json::flat_assets::scene_mips::*;
    let mut raw = b"TEXV0005\0TEXI0001\0".to_vec();
    for word in [0u32, 0, 2, 1, 2, 1, 0] {
        raw.extend_from_slice(&word.to_le_bytes());
    }
    raw.extend_from_slice(b"TEXB0004\0");
    for word in [1u32, u32::MAX, 0, 2, 2, 1, 0, 8, 8] {
        raw.extend_from_slice(&word.to_le_bytes());
    }
    raw.extend_from_slice(&PIXELS);
    for word in [1u32, 1, 0, 4, 4] {
        raw.extend_from_slice(&word.to_le_bytes());
    }
    raw.extend_from_slice(&[0, 0, 255, 255]);
    let bytes = make(SCENE, MODEL, MODEL, MAT, &raw);
    let p = pack(&bytes);
    let b = MipImportBudget {
        chains: 1,
        levels: 2,
    };
    let a = AssetBudget {
        rgba_bytes: 8,
        ..assets()
    };
    let (scene, asset, mip) =
        import_mipped_flat_package(&p, json(), a, b, &[grant(&p)], &[], vec![]).unwrap();
    assert_eq!(
        (
            asset.texture_decodes,
            asset.owned_rgba_bytes,
            asset.stored_texture_bytes,
            mip.chains,
            mip.levels,
            mip.stored_all_levels
        ),
        (1, 8, 12, 1, 2, 12)
    );
    let frame = scene.render(&mut NoFonts).unwrap();
    assert_eq!(frame.pixels, PIXELS.repeat(3));
    let surface = Surface::new(frame.extent);
    surface
        .publish(&surface.generation().unwrap(), &frame.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), frame.pixels);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    assert!(matches!(
        import_flat_package(&p, json(), a, &[grant(&p)], &[], vec![]),
        Err(AssetError::Texture(TextureError::UnsupportedMipCount(2)))
    ));
    assert!(matches!(
        import_mipped_flat_package(
            &p,
            json(),
            a,
            MipImportBudget { levels: 1, ..b },
            &[grant(&p)],
            &[],
            vec![]
        ),
        Err(AssetError::Texture(TextureError::BudgetExhausted))
    ));
    let mut invalid = raw.clone();
    invalid.pop();
    let bytes = make(SCENE, MODEL, MODEL, MAT, &invalid);
    let p = pack(&bytes);
    assert!(matches!(
        import_mipped_flat_package(&p, json(), a, b, &[grant(&p)], &[], vec![]),
        Err(AssetError::Texture(TextureError::Truncated))
    ));
}
#[cfg(feature = "image-decode")]
#[allow(dead_code)]
mod media_fixture;
#[cfg(feature = "image-decode")]
#[test]
fn authored_encoded_flat_tex_exact_grants_dedup_and_surface() {
    use media_fixture::*;
    use wallpaper_surface_sdk::{
        media_image::ImageDecodeBudget, scene_json::flat_assets::scene_encoded::*,
        texture::encoded::EncodedTextureError,
    };
    let png = png_rgba();
    let encoded = encoded_tex(4, 13, 2, 2, 0, 0, &png);
    let bytes = make(SCENE, MODEL, MODEL, MAT, &encoded);
    let package = pack(&bytes);
    let b = EncodedImportBudget {
        textures: 1,
        stored_bytes: png.len(),
        image: ImageDecodeBudget {
            encoded_bytes: png.len(),
            width: 2,
            height: 2,
            work_bytes: 16,
            decoder_alloc_bytes: 1_048_576,
        },
    };
    let asset_b = AssetBudget {
        rgba_bytes: 16,
        ..assets()
    };
    let encoded_grant = || EncodedTextureGrant {
        path: "materials/flat.tex",
        bytes: package.asset("materials/flat.tex").unwrap(),
    };
    assert!(matches!(
        import_flat_package(&package, json(), asset_b, &[grant(&package)], &[], vec![]),
        Err(AssetError::Texture(TextureError::UnsupportedEncoding(13)))
    ));
    let (scene, stats, encoded_stats) = import_encoded_flat_package(
        &package,
        json(),
        asset_b,
        b,
        &[encoded_grant()],
        &[grant(&package)],
        &[],
        vec![],
    )
    .unwrap();
    assert_eq!(
        (
            stats.texture_decodes,
            stats.texture_reuses,
            stats.owned_rgba_bytes,
            stats.stored_texture_bytes
        ),
        (1, 1, 16, png.len())
    );
    assert_eq!(
        encoded_stats,
        EncodedImportStats {
            textures: 1,
            stored_bytes: png.len(),
            image_stream_bytes: png.len()
        }
    );
    let frame = scene.render(&mut NoFonts).unwrap();
    assert_eq!(frame.pixels, RGBA[..8].repeat(3));
    let surface = Surface::new(frame.extent);
    surface
        .publish(&surface.generation().unwrap(), &frame.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), RGBA[..8].repeat(3));
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    assert!(matches!(
        import_encoded_flat_package(
            &package,
            json(),
            asset_b,
            b,
            &[],
            &[grant(&package)],
            &[],
            vec![]
        ),
        Err(AssetError::MissingEncodedTextureGrant)
    ));
    let foreign_bytes = bytes.clone();
    let foreign = pack(&foreign_bytes);
    let foreign_grant = EncodedTextureGrant {
        path: "materials/flat.tex",
        bytes: foreign.asset("materials/flat.tex").unwrap(),
    };
    assert!(matches!(
        import_encoded_flat_package(
            &package,
            json(),
            asset_b,
            b,
            &[foreign_grant],
            &[grant(&package)],
            &[],
            vec![]
        ),
        Err(AssetError::ForeignEncodedTextureGrant)
    ));
    assert!(matches!(
        import_encoded_flat_package(
            &package,
            json(),
            asset_b,
            EncodedImportBudget { textures: 2, ..b },
            &[encoded_grant(), encoded_grant()],
            &[grant(&package)],
            &[],
            vec![]
        ),
        Err(AssetError::DuplicateEncodedTextureGrant)
    ));
    assert!(matches!(
        import_encoded_flat_package(
            &package,
            JsonBudget {
                grants: 1,
                ..json()
            },
            asset_b,
            b,
            &[encoded_grant()],
            &[grant(&package)],
            &[],
            vec![]
        ),
        Err(AssetError::Budget)
    ));
    assert!(matches!(
        import_encoded_flat_package(
            &package,
            json(),
            AssetBudget {
                rgba_bytes: 15,
                ..asset_b
            },
            b,
            &[encoded_grant()],
            &[grant(&package)],
            &[],
            vec![]
        ),
        Err(AssetError::EncodedTexture(EncodedTextureError::Budget))
    ));
    assert!(matches!(
        import_encoded_flat_package(
            &package,
            json(),
            asset_b,
            EncodedImportBudget {
                stored_bytes: png.len() - 1,
                ..b
            },
            &[encoded_grant()],
            &[grant(&package)],
            &[],
            vec![]
        ),
        Err(AssetError::EncodedTexture(EncodedTextureError::Budget))
    ));
}
#[cfg(feature = "image-decode")]
#[test]
fn mixed_raw_and_encoded_flat_materials_share_aggregate_work_without_fallback() {
    use media_fixture::*;
    use wallpaper_surface_sdk::{
        media_image::ImageDecodeBudget, scene_json::flat_assets::scene_encoded::*,
        texture::encoded::EncodedTextureError,
    };
    let webp = webp_rgba();
    let encoded = encoded_tex(3, 35, 2, 2, 0, 0, &webp);
    let model_b = MODEL.replace("flat.json", "second.json");
    let mat_b = MAT.replace("flat.tex", "second.tex");
    let raw = tex();
    let bytes = pkg(&[
        ("scene.json", SCENE.as_bytes()),
        ("models/a.json", MODEL.as_bytes()),
        ("models/b.json", model_b.as_bytes()),
        ("materials/flat.json", MAT.as_bytes()),
        ("materials/second.json", mat_b.as_bytes()),
        ("materials/flat.tex", &encoded),
        ("materials/second.tex", &raw),
    ]);
    let p = pack(&bytes);
    let grants = [
        grant(&p),
        PlainShaderGrant {
            material: "materials/second.json",
            material_bytes: p.asset("materials/second.json").unwrap(),
            shader: "sdk.fixture.flat",
        },
    ];
    let en = [EncodedTextureGrant {
        path: "materials/flat.tex",
        bytes: p.asset("materials/flat.tex").unwrap(),
    }];
    let b = EncodedImportBudget {
        textures: 1,
        stored_bytes: webp.len(),
        image: ImageDecodeBudget {
            encoded_bytes: webp.len(),
            width: 2,
            height: 2,
            work_bytes: 64,
            decoder_alloc_bytes: 1_048_576,
        },
    };
    let (scene, stats, enc) = import_encoded_flat_package(
        &p,
        json(),
        AssetBudget {
            rgba_bytes: 24,
            ..assets()
        },
        b,
        &en,
        &grants,
        &[],
        vec![],
    )
    .unwrap();
    assert_eq!(
        (
            stats.texture_decodes,
            stats.owned_rgba_bytes,
            stats.stored_texture_bytes,
            enc.textures
        ),
        (2, 24, webp.len() + 8, 1)
    );
    let expected = [RGBA[..8].to_vec(), PIXELS.to_vec(), RGBA[..8].to_vec()].concat();
    assert_eq!(scene.render(&mut NoFonts).unwrap().pixels, expected);
    assert!(matches!(
        import_encoded_flat_package(
            &p,
            json(),
            AssetBudget {
                rgba_bytes: 23,
                ..assets()
            },
            b,
            &en,
            &grants,
            &[],
            vec![]
        ),
        Err(AssetError::Texture(TextureError::BudgetExhausted))
            | Err(AssetError::EncodedTexture(EncodedTextureError::Budget))
    ));
}
mod sprite_fixture;
#[test]
fn authored_modern_tex_sprite_tables_share_exact_atlas_and_budget() {
    use wallpaper_surface_sdk::scene_json::flat_assets::scene_sprites::*;
    let mut raw = b"TEXV0005\0TEXI0001\0".to_vec();
    for w in [0u32, 5, 4, 2, 4, 2, 0] {
        raw.extend_from_slice(&w.to_le_bytes());
    }
    raw.extend_from_slice(b"TEXB0001\0");
    for w in [1u32, 1, 4, 2, 32] {
        raw.extend_from_slice(&w.to_le_bytes());
    }
    let second = [0, 0, 255, 255, 255, 255, 255, 255];
    raw.extend_from_slice(&PIXELS);
    raw.extend_from_slice(&[9; 16]);
    raw.extend_from_slice(&second);
    raw.extend_from_slice(b"TEXS0001\0");
    raw.extend_from_slice(&2u32.to_le_bytes());
    for (x, y, t) in [(0u32, 0u32, 0.25f32), (2, 1, 0.75)] {
        for w in [0, t.to_bits(), x, y, 2, 0, 0, 1] {
            raw.extend_from_slice(&w.to_le_bytes());
        }
    }
    for v in [2, 3] {
        let modern = sprite_fixture::modernize_v1(&raw, v, 2, 1);
        let bytes = make(SCENE, MODEL, MODEL, MAT, &modern);
        let p = pack(&bytes);
        let b = SpriteImportBudget {
            atlases: 1,
            frames: 2,
            table_bytes: if v == 2 { 64 } else { 72 },
        };
        let (mut scene, asset, sprite) = import_animated_flat_package(
            &p,
            json(),
            AssetBudget {
                rgba_bytes: 32,
                ..assets()
            },
            b,
            &[grant(&p)],
            &[],
            vec![],
        )
        .unwrap();
        assert_eq!(
            (
                asset.texture_decodes,
                asset.owned_rgba_bytes,
                sprite.frames,
                sprite.table_bytes
            ),
            (1, 32, 2, b.table_bytes)
        );
        scene.tick(clock(0), Tick::Frame).unwrap();
        assert_eq!(scene.render(&mut NoFonts).unwrap().pixels, PIXELS.repeat(3));
        scene
            .tick(clock(1), Tick::Seek(Duration::from_millis(250)))
            .unwrap();
        let frame = scene.render(&mut NoFonts).unwrap();
        assert_eq!(frame.pixels, second.repeat(3));
        let surface = Surface::new(frame.extent);
        surface
            .publish(&surface.generation().unwrap(), &frame.pixels)
            .unwrap();
        let lease = surface.acquire().unwrap().unwrap();
        assert_eq!(lease.pixels(), second.repeat(3));
        assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
        assert!(matches!(
            import_animated_flat_package(
                &p,
                json(),
                assets(),
                SpriteImportBudget {
                    table_bytes: b.table_bytes - 1,
                    ..b
                },
                &[grant(&p)],
                &[],
                vec![]
            ),
            Err(AssetError::Texture(TextureError::BudgetExhausted))
        ));
    }
}

const BACKDROP_DOC: &str = r#"{"general":{"orthogonalprojection":{"width":5,"height":1},"clearenabled":true,"clearcolor":"0.2 0.4 0.6","bloom":false,"cameraparallax":false,"camerashake":false,"camerapreview":true},"objects":[{"id":1,"image":"models/a.json","alignment":"topleft","origin":"0 1 0","visible":true,"alpha":1},{"id":2,"image":"models/b.json","alignment":"topleft","origin":"3 1 0","visible":true,"alpha":1}]}"#;
const MODEL_PEER: &str = r#"{"material":"materials/peer.json","autosize":true}"#;
const STEM_MAT: &str = r#"{"passes":[{"shader":"sdk.fixture.flat","blending":"translucent","textures":["flat"],"depthtest":"disabled","depthwrite":"disabled","cullmode":"nocull","combos":{},"constantshadervalues":{}}]}"#;
fn reviewed_stem_package(stem: &str) -> Vec<u8> {
    pkg(&[
        ("scene.json", BACKDROP_DOC.as_bytes()),
        ("models/a.json", MODEL.as_bytes()),
        ("models/b.json", MODEL_PEER.as_bytes()),
        ("materials/flat.json", stem.as_bytes()),
        ("materials/peer.json", MAT.as_bytes()),
        ("materials/flat.tex", &tex()),
    ])
}
fn reviewed_stem_grants<'a>(p: &Package<'a>) -> [PlainShaderGrant<'a>; 2] {
    [
        grant(p),
        PlainShaderGrant {
            material: "materials/peer.json",
            material_bytes: p.asset("materials/peer.json").unwrap(),
            shader: "sdk.fixture.flat",
        },
    ]
}
const BACKDROP_ORACLE: [u8; 20] = [
    255, 0, 0, 255, 25, 151, 76, 255, 51, 102, 153, 255, 255, 0, 0, 255, 25, 151, 76, 255,
];
#[test]
fn reviewed_translucent_depth_disabled_stem_and_explicit_clear_color() {
    let bytes = reviewed_stem_package(STEM_MAT);
    let p = pack(&bytes);
    let (mut scene, stats) =
        import_flat_package(&p, json(), assets(), &reviewed_stem_grants(&p), &[], vec![]).unwrap();
    assert_eq!(
        (
            stats.texture_decodes,
            stats.texture_reuses,
            stats.owned_rgba_bytes
        ),
        (1, 1, 8)
    );
    let clock = ClockInput {
        utc_millis: 0,
        offset_minutes: 0,
        monotonic: Duration::ZERO,
    };
    scene.tick(clock, Tick::Frame).unwrap();
    assert_eq!(scene.render(&mut NoFonts).unwrap().pixels, BACKDROP_ORACLE);
    assert_eq!(
        scene.render_plan().unwrap().clear_color(),
        Some([51, 102, 153])
    );
    let mut painter = ScenePainter::new(PainterBudget {
        glyph_entries: 0,
        glyph_bytes: 0,
    });
    for _ in 0..2 {
        assert_eq!(
            painter.render(&scene, &mut NoFonts, 0).unwrap().pixels,
            BACKDROP_ORACLE
        );
    }
    scene
        .resize(wallpaper_surface_sdk::Extent::new(6, 1).unwrap())
        .unwrap();
    assert_eq!(
        painter.render(&scene, &mut NoFonts, 0).unwrap().pixels,
        [BACKDROP_ORACLE.as_slice(), &[51, 102, 153, 255]].concat()
    );
    for (old, new) in [
        ("\"depthtest\":\"disabled\"", "\"depthtest\":\"enabled\""),
        ("\"depthwrite\":\"disabled\"", "\"depthwrite\":\"enabled\""),
        ("\"cullmode\":\"nocull\"", "\"cullmode\":\"normal\""),
        ("\"translucent\"", "\"additive\""),
        ("\"combos\":{}", "\"combos\":{\"version\":2}"),
    ] {
        let b = reviewed_stem_package(&STEM_MAT.replace(old, new));
        let p = pack(&b);
        assert!(
            import_flat_package(&p, json(), assets(), &reviewed_stem_grants(&p), &[], vec![])
                .is_err()
        );
    }
    for bad in [
        "../flat",
        "flat.png",
        "materials/flat",
        "textures/flat",
        "FLAT",
        "missing",
        "_rt_frame",
        "_alias_frame",
    ] {
        let b = reviewed_stem_package(&STEM_MAT.replace("[\"flat\"]", &format!("[\"{bad}\"]")));
        let p = pack(&b);
        assert!(
            import_flat_package(&p, json(), assets(), &reviewed_stem_grants(&p), &[], vec![])
                .is_err()
        );
    }
}
#[cfg(feature = "native-gpu")]
#[test]
#[ignore = "requires explicit physical native GPU probe"]
fn real_native_reviewed_stem_and_opaque_clear_exact_reuse() {
    use std::{
        future::Future,
        pin::pin,
        sync::{Arc, mpsc},
        task::{Context, Poll, Wake, Waker},
        thread,
    };
    use wallpaper_surface_sdk::{
        Extent,
        native_gpu::{GpuBudget, NativeRenderer, wgpu},
    };
    struct WakeThread(thread::Thread);
    impl Wake for WakeThread {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    fn block_on<F: Future>(future: F) -> F::Output {
        let waker = Waker::from(Arc::new(WakeThread(thread::current())));
        let mut cx = Context::from_waker(&waker);
        let mut f = pin!(future);
        loop {
            match f.as_mut().poll(&mut cx) {
                Poll::Ready(v) => return v,
                Poll::Pending => thread::park_timeout(Duration::from_millis(10)),
            }
        }
    }
    block_on(async {
        let b = reviewed_stem_package(STEM_MAT);
        let p = pack(&b);
        let (mut scene, _) =
            import_flat_package(&p, json(), assets(), &reviewed_stem_grants(&p), &[], vec![])
                .unwrap();
        let clock = ClockInput {
            utc_millis: 0,
            offset_minutes: 0,
            monotonic: Duration::ZERO,
        };
        scene.tick(clock, Tick::Frame).unwrap();
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .unwrap();
        let info = adapter.get_info();
        assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
        println!(
            "native reviewed clear/material {:?} {:?} {}",
            info.backend, info.device_type, info.name
        );
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("original backdrop material proof"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .unwrap();
        let mut gpu = NativeRenderer::new(
            device.clone(),
            queue.clone(),
            GpuBudget {
                slots: 1,
                source_bytes: 64,
                work_bytes: 8192,
                layers: 2,
                pixel_blends: 32,
            },
        )
        .await
        .unwrap();
        let read = |frame: wallpaper_surface_sdk::native_gpu::GpuFrame<'_>| {
            let w = frame.extent.width();
            let buffer = frame.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("test only backdrop witness"),
                size: 256,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut enc = frame.device.create_command_encoder(&Default::default());
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: frame.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256),
                        rows_per_image: Some(1),
                    },
                },
                wgpu::Extent3d {
                    width: w,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            let submitted = frame.queue.submit([enc.finish()]);
            let slice = buffer.slice(..);
            let (tx, rx) = mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
            let _ = frame
                .device
                .poll(wgpu::Maintain::WaitForSubmissionIndex(submitted));
            rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
            let view = slice.get_mapped_range();
            let bytes = view[..w as usize * 4].to_vec();
            drop(view);
            buffer.unmap();
            bytes
        };
        for _ in 0..2 {
            let cpu = scene.render(&mut NoFonts).unwrap();
            let actual = read(gpu.render(&scene.render_plan().unwrap()).await.unwrap());
            assert_eq!(actual, cpu.pixels);
            assert_eq!(actual, BACKDROP_ORACLE);
        }
        scene.resize(Extent::new(6, 1).unwrap()).unwrap();
        assert_eq!(
            read(gpu.render(&scene.render_plan().unwrap()).await.unwrap()),
            [BACKDROP_ORACLE.as_slice(), &[51, 102, 153, 255]].concat()
        );
        let stats = gpu.stats();
        assert_eq!(
            (
                stats.source_uploads,
                stats.uploaded_source_bytes,
                stats.backdrop_dispatches,
                stats.backdrop_pixel_visits,
                stats.layer_dispatches
            ),
            (1, 8, 3, 16, 6)
        );
        // Zero-layer new owner must overwrite the whole frame; then default transparent
        // must clear old opaque pixels. No source texture allocation or upload for clear.
        let mut empty = Scene::new(
            Manifest {
                version: VERSION,
                extent: Extent::new(6, 1).unwrap(),
                layers: vec![],
                bindings: vec![],
            },
            vec![],
        )
        .unwrap();
        empty.set_clear_color(Some([3, 5, 7])).unwrap();
        empty.tick(clock, Tick::Frame).unwrap();
        assert_eq!(
            read(gpu.render(&empty.render_plan().unwrap()).await.unwrap()),
            [3, 5, 7, 255].repeat(6)
        );
        assert_eq!(gpu.stats().source_uploads, 1);
        let mut transparent = Scene::new(
            Manifest {
                version: VERSION,
                extent: Extent::new(6, 1).unwrap(),
                layers: vec![],
                bindings: vec![],
            },
            vec![],
        )
        .unwrap();
        transparent.tick(clock, Tick::Frame).unwrap();
        assert_eq!(
            read(
                gpu.render(&transparent.render_plan().unwrap())
                    .await
                    .unwrap()
            ),
            vec![0; 24]
        );
        assert_eq!(gpu.stats().backdrop_dispatches, 4);
        println!(
            "exact 5 native backdrop/material frames, 1 texture upload 8B, 4 clear dispatches, default transparent restored"
        );
        let mut small = NativeRenderer::new(
            device.clone(),
            queue.clone(),
            GpuBudget {
                slots: 1,
                source_bytes: 64,
                work_bytes: 8192,
                layers: 2,
                pixel_blends: 5,
            },
        )
        .await
        .unwrap();
        let before = small.stats();
        assert!(small.render(&empty.render_plan().unwrap()).await.is_err());
        assert_eq!(small.stats(), before);

        small.close();
        gpu.close();
        // Direct authored particle group on the same real device; no CPU
        // frame upload. Diagnostic readback is only the test oracle.
        let bytes = group_pkg(&group_doc());
        let p = pack(&bytes);
        let (mut scene, _, _) = import_group(&p, group_limits(), &group_grants(&p)).unwrap();
        let mut group_gpu = NativeRenderer::new(
            device.clone(),
            queue.clone(),
            GpuBudget {
                slots: 1,
                source_bytes: 64,
                work_bytes: 8192,
                layers: 8,
                pixel_blends: 32,
            },
        )
        .await
        .unwrap();
        use wallpaper_surface_sdk::native_gpu::GpuParticleOverlay;
        let mut drawn = 0;
        for (now, action, playhead) in [
            (0, Tick::Frame, 0),
            (1, Tick::Frame, 1),
            (20, Tick::Frame, 1),
            (21, Tick::Frame, 2),
            (22, Tick::Seek(Duration::from_secs(1)), 1),
        ] {
            if now == 20 {
                scene.set_visible(false, crate::clock(1)).unwrap();
                let unchanged = group_gpu.stats();
                assert!(matches!(scene.render_plan(2), Err(group::Error::Hidden)));
                assert_eq!(group_gpu.stats(), unchanged);
                scene.set_visible(true, crate::clock(20)).unwrap();
            }
            scene.tick(crate::clock(now), action).unwrap();
            let expected = scene
                .render(&mut NoFonts, 1, GROUP_FRAME_BUDGET)
                .unwrap()
                .pixels
                .to_vec();
            assert_eq!(expected, group_oracle(playhead));
            let (base, particles) = scene.render_plan(2).unwrap();
            let frame = group_gpu
                .render_with_particles(
                    &base,
                    GpuParticleOverlay {
                        particles: particles.particles,
                        live_particles: 2,
                    },
                )
                .await
                .unwrap();
            assert_eq!(read(frame), expected, "authored ordered group {playhead}");
            drawn += particles.particles.len();
        }
        let stats = group_gpu.stats();
        assert_eq!(
            (
                stats.submitted_frames,
                stats.source_uploads,
                stats.uploaded_source_bytes,
                stats.particle_dispatches,
                stats.particle_pixel_visits
            ),
            (5, 1, 8, drawn as u64, drawn as u128)
        );
        let (base, particles) = scene.render_plan(2).unwrap();
        assert!(matches!(
            group_gpu
                .render_with_particles(
                    &base,
                    GpuParticleOverlay {
                        particles: particles.particles,
                        live_particles: 1
                    }
                )
                .await,
            Err(wallpaper_surface_sdk::native_gpu::GpuError::Budget)
        ));
        assert_eq!(group_gpu.stats(), stats);
        scene.close();
        group_gpu.close();
        assert_eq!(group_gpu.stats().retained_source_bytes, 0);
        println!(
            "5 exact authored group CPU/GPU frames; 3 ordered emitters (one hidden), {drawn} visible sprite dispatches, 1 static upload 8B, no hidden draw, budget refusal and close"
        );
        // The same adapter now renders mixed textured/solid authored sprites
        // without uploading CPU-composited frames. One sprite shares the base
        // image resource; the other is a distinct nearest/transparent TEX.
        let presets = textured_presets();
        let bytes = textured_pkg(&presets, SPRITE_MAT);
        let p = pack(&bytes);
        let (mut textured, _, _) = import_textured(&p, assets(), &textured_grants(&p)).unwrap();
        let (mut unrelated, _, _) = import_textured(&p, assets(), &textured_grants(&p)).unwrap();
        unrelated.tick(crate::clock(0), Tick::Frame).unwrap();
        let mut sprite_gpu = NativeRenderer::new(
            device.clone(),
            queue.clone(),
            GpuBudget {
                slots: 1,
                source_bytes: 64,
                work_bytes: 8192,
                layers: 8,
                pixel_blends: 32,
            },
        )
        .await
        .unwrap();
        for (now, action, playhead) in [
            (0, Tick::Frame, 0),
            (1, Tick::Frame, 1),
            (20, Tick::Frame, 1),
            (21, Tick::Frame, 2),
            (22, Tick::Seek(Duration::from_secs(1)), 1),
        ] {
            if now == 20 {
                textured.set_visible(false, crate::clock(1)).unwrap();
                let before = sprite_gpu.stats();
                assert!(matches!(
                    textured.render_sprite_plan(3),
                    Err(group::Error::Hidden)
                ));
                assert_eq!(sprite_gpu.stats(), before);
                textured.set_visible(true, crate::clock(20)).unwrap();
            }
            textured.tick(crate::clock(now), action).unwrap();
            let oracle = textured
                .render(&mut NoFonts, 0, TEXTURED_FRAME_BUDGET)
                .unwrap()
                .pixels
                .to_vec();
            assert_eq!(oracle, textured_oracle(playhead));
            let (base, frame) = textured.render_sprite_plan(3).unwrap();
            let before = sprite_gpu.stats();
            let (foreign_base, _) = unrelated.render_sprite_plan(3).unwrap();
            assert!(matches!(
                sprite_gpu
                    .render_with_particle_sprites(&foreign_base, &frame, 3)
                    .await,
                Err(wallpaper_surface_sdk::native_gpu::GpuError::ForeignTexture)
            ));
            assert_eq!(sprite_gpu.stats(), before);
            let actual = read(
                sprite_gpu
                    .render_with_particle_sprites(&base, &frame, 3)
                    .await
                    .unwrap(),
            );
            assert_eq!(actual, oracle, "textured fixture playhead {playhead}");
        }
        let stats = sprite_gpu.stats();
        assert_eq!(
            (
                stats.submitted_frames,
                stats.source_uploads,
                stats.uploaded_source_bytes,
                stats.retained_source_bytes,
                stats.particle_dispatches,
                stats.particle_pixel_visits
            ),
            (5, 2, 16, 16, 12, 17)
        );
        println!(
            "5 exact mixed authored sprite frames; 2 texture uploads16B (base/shared + distinct), 12 dispatches/17 pixel visits, hidden and foreign-owner refusal"
        );
        let (base, frame) = textured.render_sprite_plan(3).unwrap();
        assert!(matches!(
            sprite_gpu
                .render_with_particle_sprites(&base, &frame, 2)
                .await,
            Err(wallpaper_surface_sdk::native_gpu::GpuError::Budget)
        ));
        assert_eq!(sprite_gpu.stats(), stats);
        let mut tight = NativeRenderer::new(
            device.clone(),
            queue.clone(),
            GpuBudget {
                slots: 1,
                source_bytes: 8,
                work_bytes: 8192,
                layers: 8,
                pixel_blends: 32,
            },
        )
        .await
        .unwrap();
        let empty_stats = tight.stats();
        assert!(matches!(
            tight.render_with_particle_sprites(&base, &frame, 3).await,
            Err(wallpaper_surface_sdk::native_gpu::GpuError::Budget)
        ));
        assert_eq!(tight.stats(), empty_stats);
        tight.close();
        textured.close();
        unrelated.close();

        let mut spread = textured_presets();
        spread[1] = spread[1]
            .replace("\"distancemax\":\"0 0 0\"", "\"distancemax\":\"2 1 0\"")
            .replace("2 0 0", "0 0 0");
        spread[2] = spread[2].replace("boxrandom", "sphererandom").replace(
            "\"distancemin\":\"0 0 0\",\"distancemax\":\"0 0 0\"",
            "\"distancemin\":1,\"distancemax\":2,\"sign\":\"0 0 0\",\"cone\":0",
        );
        let spread_bytes = textured_pkg(&spread, SPRITE_MAT);
        let spread_package = pack(&spread_bytes);
        let (mut geometry, _, _) =
            import_textured(&spread_package, assets(), &textured_grants(&spread_package)).unwrap();
        geometry.tick(crate::clock(0), Tick::Frame).unwrap();
        let mut oracle_first = None;
        for (sec, seek) in [(1, false), (2, true)] {
            geometry
                .tick(
                    crate::clock(sec),
                    if seek {
                        Tick::Seek(Duration::from_secs(1))
                    } else {
                        Tick::Frame
                    },
                )
                .unwrap();
            let oracle = geometry
                .render(&mut NoFonts, 0, TEXTURED_FRAME_BUDGET)
                .unwrap()
                .pixels
                .to_vec();
            if let Some(first) = &oracle_first {
                assert_eq!(&oracle, first);
            } else {
                oracle_first = Some(oracle.clone());
            }
            let (base, frame) = geometry.render_sprite_plan(3).unwrap();
            assert_eq!(
                read(
                    sprite_gpu
                        .render_with_particle_sprites(&base, &frame, 3)
                        .await
                        .unwrap()
                ),
                oracle
            );
        }
        let next_stats = sprite_gpu.stats();
        assert_eq!(next_stats.submitted_frames, 7);
        assert!(next_stats.source_uploads > stats.source_uploads);
        assert!(next_stats.retained_source_bytes <= 16);
        println!(
            "2 exact deterministic XY random box/annulus sprite frames on new owner, repeat seek; old cache retired"
        );
        geometry.close();
        // A visible, huge square that cannot be represented as an Extent
        // must not dispatch nor mutate the previously accepted owner's cache.
        let mut enormous = textured_presets();
        enormous[1] = enormous[1].replace(
            "\"min\":2,\"max\":2},{\"name\":\"colorrandom\"",
            "\"min\":4294967295,\"max\":4294967295},{\"name\":\"colorrandom\"",
        );
        let huge_bytes = textured_pkg(&enormous, SPRITE_MAT);
        let huge_p = pack(&huge_bytes);
        let (mut huge, _, _) =
            import_textured(&huge_p, assets(), &textured_grants(&huge_p)).unwrap();
        huge.tick(crate::clock(0), Tick::Frame).unwrap();
        huge.tick(crate::clock(1), Tick::Frame).unwrap();
        let (base, frame) = huge.render_sprite_plan(3).unwrap();
        assert!(matches!(
            sprite_gpu
                .render_with_particle_sprites(&base, &frame, 3)
                .await,
            Err(wallpaper_surface_sdk::native_gpu::GpuError::Particle(
                wallpaper_surface_sdk::particles::ParticleError::InvalidParticle
            ))
        ));
        assert_eq!(sprite_gpu.stats(), next_stats);
        huge.close();

        // Independent random-lifetime/size/color curves use exactly the same
        // sampled state for both backends and one shared immutable cache.
        let profile_bytes = textured_pkg(&profiled_presets(), SPRITE_MAT);
        let profile_p = pack(&profile_bytes);
        let (mut profile, _, _) =
            import_profiled(&profile_p, &textured_grants(&profile_p)).unwrap();
        let mut rewind_oracle = None;
        let mut samples = Vec::new();
        let mut frames = 0u64;
        for (now, action) in [
            (0, Tick::Frame),
            (200, Tick::Frame),
            (400, Tick::Frame),
            (600, Tick::Frame),
            (800, Tick::Frame),
            (1000, Tick::Frame),
            (1200, Tick::Frame),
            (1300, Tick::Seek(Duration::from_millis(600))),
            (5000, Tick::Frame),
        ] {
            if now == 5000 {
                profile.set_visible(false, ms_clock(1300)).unwrap();
                let unchanged = sprite_gpu.stats();
                assert!(matches!(
                    profile.render_sprite_plan(5),
                    Err(group::Error::Hidden)
                ));
                assert_eq!(sprite_gpu.stats(), unchanged);
                profile.set_visible(true, ms_clock(5000)).unwrap();
            }
            profile.tick(ms_clock(now), action).unwrap();
            let oracle = profile
                .render(&mut NoFonts, 0, PROFILE_FRAME_BUDGET)
                .unwrap()
                .pixels
                .to_vec();
            if now == 600 {
                rewind_oracle = Some(oracle.clone());
            }
            if now >= 1300 {
                assert_eq!(Some(&oracle), rewind_oracle.as_ref());
            }
            let work = profile.completed_candidate_events();
            let (base, frame) = profile.render_sprite_plan(5).unwrap();
            let gpu_pixels = read(
                sprite_gpu
                    .render_with_particle_sprites(&base, &frame, 5)
                    .await
                    .unwrap(),
            );
            assert_eq!(gpu_pixels, oracle, "profiled exact t={now}");
            assert_eq!(
                profile.completed_candidate_events(),
                work,
                "native view must hit same sampled state"
            );
            frames += 1;
            samples.push(oracle);
        }
        let profile_stats = sprite_gpu.stats();
        let cpu = profile.paint_stats();
        assert_eq!(
            profile_stats.submitted_frames - next_stats.submitted_frames,
            frames
        );
        assert_eq!(
            (
                profile_stats.source_uploads - next_stats.source_uploads,
                profile_stats.uploaded_source_bytes - next_stats.uploaded_source_bytes
            ),
            (2, 16)
        );
        assert_eq!(
            (
                u128::from(profile_stats.particle_dispatches - next_stats.particle_dispatches),
                profile_stats.particle_pixel_visits - next_stats.particle_pixel_visits
            ),
            (cpu.sprites_drawn, cpu.pixels_blended)
        );
        assert!(samples.windows(2).any(|p| p[0] != p[1]));
        assert!(profile.render_sprite_plan(2).is_err());
        assert_eq!(sprite_gpu.stats(), profile_stats);
        assert!(profile.completed_candidate_events() > profile.sample_stats().generated_particles);
        println!(
            "{frames} exact profiled authored CPU/GPU frames; candidates={} survivors={}, {} sprite dispatches/{} visits, 2 shared immutable uploads16B; same sampled state, hidden/rewind and cap rejection",
            profile.completed_candidate_events(),
            profile.sample_stats().generated_particles,
            cpu.sprites_drawn,
            cpu.pixels_blended
        );
        profile.close();
        sprite_gpu.close();
        assert_eq!(sprite_gpu.stats().retained_source_bytes, 0);

        // Versioned material/effect bindings bake only the independently
        // reviewed static passes. Native consumes the baked immutable image
        // resources and never uploads per-frame CPU-composited scenes.
        let effect_bytes = bound_pkg(&bound_doc(), BOUND_DEFINITION, BOUND_MATERIAL);
        let effect_package = pack(&effect_bytes);
        let (mut effect_scene, asset_stats, effect_stats) = import_bound(
            &effect_package,
            bound_assets(),
            bound_budget(),
            1,
            &bound_textures(&effect_package),
        )
        .unwrap();
        assert_eq!(
            (
                asset_stats.texture_decodes,
                effect_stats.stacks_rendered,
                effect_stats.stacks_reused
            ),
            (3, 2, 1)
        );
        effect_scene.tick(crate::clock(0), Tick::Frame).unwrap();
        let mut effect_gpu = NativeRenderer::new(
            device,
            queue,
            GpuBudget {
                slots: 1,
                source_bytes: 16,
                work_bytes: 8192,
                layers: 3,
                pixel_blends: 6,
            },
        )
        .await
        .unwrap();
        for sec in 0..=2 {
            effect_scene.tick(crate::clock(sec), Tick::Frame).unwrap();
            let image = effect_scene.render(&mut NoFonts).unwrap();
            assert_eq!(image.pixels, BOUND_ORACLE);
            assert_eq!(
                read(
                    effect_gpu
                        .render(&effect_scene.render_plan().unwrap())
                        .await
                        .unwrap()
                ),
                BOUND_ORACLE
            );
        }
        let stats = effect_gpu.stats();
        assert_eq!(
            (
                stats.submitted_frames,
                stats.source_uploads,
                stats.uploaded_source_bytes,
                stats.retained_source_bytes
            ),
            (3, 2, 16, 16)
        );
        println!(
            "3 exact bound-effect CPU/GPU frames; 3 raw decodes, 4 typed pass executions, 2 bakes/1 stack reuse, 2 baked immutable uploads16B"
        );
        effect_scene.close();
        effect_gpu.close();
        assert_eq!(effect_gpu.stats().retained_source_bytes, 0);
    });
}

const RED_PRESET_PATH: &str = "particles/sdk-red.json";
const RED_MATERIAL: &str = "materials/sdk-red.json";
fn red_preset() -> String {
    PARTICLE_PRESET
        .replace(PARTICLE_MATERIAL, RED_MATERIAL)
        .replace("0 0 255", "255 0 0")
        .replace("2 0 0", "0 0 0")
}
fn red_layer() -> String {
    PARTICLE_LAYER
        .replace("\"id\":9", "\"id\":10")
        .replace("\"alpha\":1", "\"alpha\":0.5")
        .replace("particles/sdk-test.json", RED_PRESET_PATH)
}
fn group_doc() -> String {
    particle_doc(&format!(
        "{PARTICLE_LAYER},{},{}",
        red_layer(),
        PARTICLE_LAYER
            .replace("\"id\":9", "\"id\":11")
            .replace("\"visible\":true", "\"visible\":false")
    ))
}
fn group_pkg(doc: &str) -> Vec<u8> {
    pkg(&[
        ("scene.json", doc.as_bytes()),
        ("models/a.json", MODEL.as_bytes()),
        ("models/b.json", MODEL.as_bytes()),
        ("materials/flat.json", MAT.as_bytes()),
        ("materials/flat.tex", &tex()),
        ("particles/sdk-test.json", PARTICLE_PRESET.as_bytes()),
        (
            PARTICLE_MATERIAL,
            b"reviewed explicit SDK solid white square",
        ),
        (RED_PRESET_PATH, red_preset().as_bytes()),
        (
            RED_MATERIAL,
            b"second reviewed explicit SDK solid white square",
        ),
    ])
}
use wallpaper_surface_sdk::{
    particles::ParticleGroupBudget, scene_json::flat_assets::scene_particles as group,
};
fn group_limits() -> group::ParticleGroupImportBudget {
    group::ParticleGroupImportBudget {
        sampler: ParticleGroupBudget {
            emitters: 3,
            configured_live_particles: 2,
        },
        preset_bytes: PARTICLE_PRESET.len() * 2 + red_preset().len(),
        preset_nodes: 512,
    }
}
fn group_grants<'a>(p: &Package<'a>) -> [group::SolidMaterialGrant<'a>; 2] {
    [
        solid_grant(p),
        group::SolidMaterialGrant {
            path: RED_MATERIAL,
            bytes: p.asset(RED_MATERIAL).unwrap(),
        },
    ]
}
fn import_group(
    p: &Package<'_>,
    limits: group::ParticleGroupImportBudget,
    grants: &[group::SolidMaterialGrant<'_>],
) -> Result<(group::ParticleScene, AssetStats, scene_effects::ImportStats), group::Error> {
    group::import_particle_scene_group(
        p,
        json(),
        assets(),
        particle_budget(),
        limits,
        &[grant(p)],
        grants,
        &[],
        vec![],
        group::ParticleGroupBase::default(),
    )
}
const GROUP_FRAME_BUDGET: group::FrameBudget = group::FrameBudget {
    rgba_bytes: 48,
    live_particles: 2,
    pixel_blends: 2,
};
fn group_oracle(playhead: u64) -> Vec<u8> {
    let mut p = PIXELS.repeat(3);
    match playhead {
        0 => {}
        1 => p[4..8].copy_from_slice(&[128, 0, 127, 255]),
        2 => {
            p[4..8].copy_from_slice(&[170, 66, 0, 192]);
            p[12..16].copy_from_slice(&[0, 0, 255, 255]);
        }
        _ => panic!("unexpected hand-oracle playhead"),
    }
    p
}
#[test]
fn authored_group_order_visibility_seek_and_exact_aggregate_budgets() {
    let bytes = group_pkg(&group_doc());
    let p = pack(&bytes);
    let grants = group_grants(&p);
    let limits = group_limits();
    let (mut scene, stats, _) = import_group(&p, limits, &grants).unwrap();
    assert_eq!(stats.texture_decodes, 1);
    let b = GROUP_FRAME_BUDGET;
    scene.tick(clock(0), Tick::Frame).unwrap();
    assert_eq!(
        scene.render(&mut NoFonts, 1, b).unwrap().pixels,
        group_oracle(0)
    );
    scene.tick(clock(1), Tick::Frame).unwrap();
    assert_eq!(
        scene.render(&mut NoFonts, 1, b).unwrap().pixels,
        group_oracle(1)
    );
    {
        let (_, f) = scene.render_plan(2).unwrap();
        assert_eq!(f.particles.iter().map(|p| p.id).collect::<Vec<_>>(), [3, 4]);
    }
    assert!(matches!(
        scene.render_plan(1),
        Err(group::Error::Particle(
            wallpaper_surface_sdk::particles::ParticleError::Budget
        ))
    ));
    assert_eq!(scene.sample_stats().retained_capacity, 0);
    assert!(
        scene
            .render(
                &mut NoFonts,
                1,
                group::FrameBudget {
                    pixel_blends: 1,
                    ..b
                }
            )
            .is_err()
    );
    let before = scene.paint_stats().complete_frames;
    scene.set_visible(false, clock(1)).unwrap();
    assert!(matches!(
        scene.render(&mut NoFonts, 1, b),
        Err(group::Error::Hidden)
    ));
    assert!(matches!(scene.render_plan(2), Err(group::Error::Hidden)));
    assert!(matches!(
        scene.tick(clock(15), Tick::Frame),
        Err(group::Error::Hidden)
    ));
    assert_eq!(scene.paint_stats().complete_frames, before);
    scene.set_visible(true, clock(20)).unwrap();
    assert_eq!(
        scene.render(&mut NoFonts, 1, b).unwrap().pixels,
        group_oracle(1)
    );
    scene.tick(clock(21), Tick::Frame).unwrap();
    assert_eq!(
        scene.render(&mut NoFonts, 1, b).unwrap().pixels,
        group_oracle(2)
    );
    scene
        .tick(clock(22), Tick::Seek(Duration::from_secs(1)))
        .unwrap();
    let frame = scene.render(&mut NoFonts, 1, b).unwrap();
    let surface = Surface::new(frame.extent);
    surface
        .publish(&surface.generation().unwrap(), frame.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), group_oracle(1));
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    scene.tick(clock(22), Tick::Pause).unwrap();
    scene.set_visible(false, clock(22)).unwrap();
    scene.set_visible(true, clock(100)).unwrap();
    assert!(scene.tick(clock(101), Tick::Frame).unwrap().paused);
    assert_eq!(
        scene.render(&mut NoFonts, 1, b).unwrap().pixels,
        group_oracle(1)
    );
    scene.close();
    assert_eq!(scene.sample_stats().retained_capacity, 0);
    assert_eq!(scene.paint_stats().retained_frame_capacity, 0);
    assert!(matches!(
        scene.set_visible(true, clock(102)),
        Err(group::Error::Scene(SceneError::Closed))
    ));
    assert!(matches!(
        scene.render_plan(2),
        Err(group::Error::Scene(SceneError::Closed))
    ));

    for low in [
        group::ParticleGroupImportBudget {
            sampler: ParticleGroupBudget {
                emitters: 2,
                ..limits.sampler
            },
            ..limits
        },
        group::ParticleGroupImportBudget {
            sampler: ParticleGroupBudget {
                configured_live_particles: 1,
                ..limits.sampler
            },
            ..limits
        },
        group::ParticleGroupImportBudget {
            preset_bytes: limits.preset_bytes - 1,
            ..limits
        },
        group::ParticleGroupImportBudget {
            preset_nodes: 1,
            ..limits
        },
    ] {
        assert!(import_group(&p, low, &grants).is_err());
    }
    assert!(matches!(
        import_group(&p, limits, &grants[..1]),
        Err(group::Error::MissingMaterial)
    ));
    assert!(matches!(
        import_group(&p, limits, &[solid_grant(&p), solid_grant(&p)]),
        Err(group::Error::Input(ImportError::DuplicateGrant))
    ));
    let other = group_pkg(&group_doc());
    let foreign = pack(&other);
    assert!(matches!(
        import_group(&p, limits, &group_grants(&foreign)),
        Err(group::Error::ForeignGrant)
    ));
    assert!(matches!(
        group::import_particle_scene(
            &p,
            json(),
            assets(),
            particle_budget(),
            &[grant(&p)],
            &solid_grant(&p),
            &[],
            vec![]
        ),
        Err(group::Error::UnsupportedLayerOrder)
    ));
    for edited in [
        group_doc().replace("\"id\":10", "\"id\":9"),
        group_doc().replace("\"id\":10", "\"id\":1"),
        group_doc().replace("\"id\":11", "\"id\":10,\"unknown\":1"),
        group_doc().replace("\"objects\":[", &format!("\"objects\":[{PARTICLE_LAYER},")),
        group_doc().replace(
            "\"particle\":\"particles/sdk-test.json\"",
            "\"particle\":\"particles/missing.json\"",
        ),
    ] {
        let bytes = group_pkg(&edited);
        let p = pack(&bytes);
        assert!(
            import_group(&p, limits, &group_grants(&p)).is_err(),
            "{edited}"
        );
    }
}

const SPRITE_EXTRA_MATERIAL: &str = "materials/sdk-sprite-extra.json";
const SPRITE_EXTRA_TEXTURE: &str = "materials/sdk-sprite-extra.tex";
const SPRITE_EXTRA_PRESET: &str = "particles/sdk-sprite-extra.json";
const SPRITE_MAT: &str = r#"{"passes":[{"shader":"sdk.fixture.sprite","blending":"translucent","depthtest":"disabled","depthwrite":"disabled","cullmode":"nocull","textures":["flat"],"combos":{},"constantshadervalues":{}}]}"#;
fn textured_doc() -> String {
    particle_doc(&format!(
        "{},{},{}",
        PARTICLE_LAYER.replace("1.5 0.5 0", "0.5 0.5 0"),
        red_layer().replace("1.5 0.5 0", "0.5 0.5 0"),
        red_layer()
            .replace("\"id\":10", "\"id\":11")
            .replace("1.5 0.5 0", "4.5 0.5 0")
            .replace(RED_PRESET_PATH, SPRITE_EXTRA_PRESET)
    ))
}
fn textured_presets() -> [String; 3] {
    [
        PARTICLE_PRESET.replace("2 0 0", "0 0 0"),
        PARTICLE_PRESET
            .replace(PARTICLE_MATERIAL, RED_MATERIAL)
            .replace("0 0 255", "255 128 255")
            .replace(
                "\"min\":1,\"max\":1},{\"name\":\"colorrandom\"",
                "\"min\":2,\"max\":2},{\"name\":\"colorrandom\"",
            ),
        PARTICLE_PRESET
            .replace(PARTICLE_MATERIAL, SPRITE_EXTRA_MATERIAL)
            .replace("0 0 255", "255 255 255")
            .replace("2 0 0", "0 0 0")
            .replace(
                "\"min\":1,\"max\":1},{\"name\":\"colorrandom\"",
                "\"min\":2,\"max\":2},{\"name\":\"colorrandom\"",
            ),
    ]
}
fn textured_pkg(presets: &[String; 3], shared_material: &str) -> Vec<u8> {
    let mut extra = tex();
    extra[22..26].copy_from_slice(&1u32.to_le_bytes()); // exact nearest flag
    let n = extra.len();
    extra[n - 8..].copy_from_slice(&[200, 99, 70, 0, 40, 120, 240, 128]);
    pkg(&[
        ("scene.json", textured_doc().as_bytes()),
        ("models/a.json", MODEL.as_bytes()),
        ("models/b.json", MODEL.as_bytes()),
        ("materials/flat.json", MAT.as_bytes()),
        ("materials/flat.tex", &tex()),
        ("particles/sdk-test.json", presets[0].as_bytes()),
        (PARTICLE_MATERIAL, b"reviewed SDK white solid square"),
        (RED_PRESET_PATH, presets[1].as_bytes()),
        (RED_MATERIAL, shared_material.as_bytes()),
        (SPRITE_EXTRA_PRESET, presets[2].as_bytes()),
        (
            SPRITE_EXTRA_MATERIAL,
            SPRITE_MAT
                .replace("\"flat\"", "\"sdk-sprite-extra\"")
                .as_bytes(),
        ),
        (SPRITE_EXTRA_TEXTURE, &extra),
    ])
}
fn textured_grants<'a>(p: &Package<'a>) -> [group::TexturedMaterialGrant<'a>; 2] {
    [
        (RED_MATERIAL, "materials/flat.tex"),
        (SPRITE_EXTRA_MATERIAL, SPRITE_EXTRA_TEXTURE),
    ]
    .map(|(material, texture)| group::TexturedMaterialGrant {
        material: PlainShaderGrant {
            material,
            material_bytes: p.asset(material).unwrap(),
            shader: "sdk.fixture.sprite",
        },
        texture,
        texture_bytes: p.asset(texture).unwrap(),
    })
}
fn textured_limits() -> group::ParticleGroupImportBudget {
    group::ParticleGroupImportBudget {
        sampler: ParticleGroupBudget {
            emitters: 3,
            configured_live_particles: 3,
        },
        preset_bytes: 4096,
        preset_nodes: 512,
    }
}
fn import_textured(
    p: &Package<'_>,
    asset: AssetBudget,
    grants: &[group::TexturedMaterialGrant<'_>],
) -> Result<(group::ParticleScene, AssetStats, scene_effects::ImportStats), group::Error> {
    group::import_textured_particle_scene_group(
        p,
        json(),
        asset,
        particle_budget(),
        textured_limits(),
        &[grant(p)],
        &[solid_grant(p)],
        grants,
        &[],
        vec![],
        group::ParticleGroupBase::default(),
    )
}
const TEXTURED_FRAME_BUDGET: group::FrameBudget = group::FrameBudget {
    rgba_bytes: 48,
    live_particles: 3,
    pixel_blends: 6,
};
fn textured_oracle(t: u64) -> Vec<u8> {
    let mut frame = PIXELS.repeat(3);
    if t > 0 {
        frame[..4].copy_from_slice(&[0, 0, 255, 255]);
        frame[16..20].copy_from_slice(&[201, 30, 60, 255]);
        if t == 1 {
            frame[..4].copy_from_slice(&[0, 25, 191, 255]);
        } else if t == 2 {
            frame[4..8].copy_from_slice(&[170, 66, 0, 192]);
            frame[8..12].copy_from_slice(&[191, 25, 0, 255]);
        } else {
            panic!("unhandled witness");
        }
    }
    frame
}
#[test]
fn authored_textured_sprite_order_clip_alpha_and_shared_texture_grants() {
    let presets = textured_presets();
    let bytes = textured_pkg(&presets, SPRITE_MAT);
    let p = pack(&bytes);
    let grants = textured_grants(&p);
    let (mut scene, stats, _) = import_textured(&p, assets(), &grants).unwrap();
    assert_eq!(
        (
            stats.texture_decodes,
            stats.owned_rgba_bytes,
            stats.texture_reuses
        ),
        (2, 16, 2)
    );
    for sec in 0..=2 {
        scene.tick(clock(sec), Tick::Frame).unwrap();
        assert_eq!(
            scene
                .render(&mut NoFonts, 0, TEXTURED_FRAME_BUDGET)
                .unwrap()
                .pixels,
            textured_oracle(sec)
        );
        assert!(matches!(
            scene.render_plan(3),
            Err(group::Error::TexturedPlanRequired)
        ));
        let (_, f) = scene.render_sprite_plan(3).unwrap();
        if sec > 0 {
            assert_eq!(
                f.items()
                    .map(|(_, s)| s.map(|s| (s.image.id, s.sampling)))
                    .collect::<Vec<_>>(),
                [
                    None,
                    Some((0, ImageSampling::Linear)),
                    Some((1, ImageSampling::Nearest))
                ]
            );
        }
    }
    assert!(matches!(
        scene.render_sprite_plan(2),
        Err(group::Error::Particle(
            wallpaper_surface_sdk::particles::ParticleError::Budget
        ))
    ));
    scene.set_visible(false, clock(2)).unwrap();
    assert!(matches!(
        scene.render_sprite_plan(3),
        Err(group::Error::Hidden)
    ));
    scene.set_visible(true, clock(100)).unwrap();
    assert_eq!(
        scene
            .render(&mut NoFonts, 0, TEXTURED_FRAME_BUDGET)
            .unwrap()
            .pixels,
        textured_oracle(2)
    );
    scene.close();
    assert!(matches!(
        scene.render_sprite_plan(3),
        Err(group::Error::Scene(SceneError::Closed))
    ));

    assert!(
        import_textured(
            &p,
            AssetBudget {
                rgba_bytes: 15,
                ..assets()
            },
            &grants
        )
        .is_err()
    );
    assert!(
        import_textured(
            &p,
            AssetBudget {
                textures: 1,
                ..assets()
            },
            &grants
        )
        .is_err()
    );
    assert!(
        import_textured(
            &p,
            AssetBudget {
                materials: 2,
                ..assets()
            },
            &grants
        )
        .is_err()
    );
    assert!(import_textured(&p, assets(), &grants[..1]).is_err());
    let other = textured_pkg(&presets, SPRITE_MAT);
    let foreign = pack(&other);
    assert!(matches!(
        import_textured(&p, assets(), &textured_grants(&foreign)),
        Err(group::Error::ForeignGrant)
    ));
    let mut wrong = textured_grants(&p);
    wrong[0].texture = SPRITE_EXTRA_TEXTURE;
    wrong[0].texture_bytes = p.asset(SPRITE_EXTRA_TEXTURE).unwrap();
    assert!(matches!(
        import_textured(&p, assets(), &wrong),
        Err(group::Error::ForeignGrant)
    ));
    let mut enormous = presets.clone();
    enormous[1] = enormous[1].replace(
        "\"min\":2,\"max\":2},{\"name\":\"colorrandom\"",
        "\"min\":4294967295,\"max\":4294967295},{\"name\":\"colorrandom\"",
    );
    let big = textured_pkg(&enormous, SPRITE_MAT);
    let bigp = pack(&big);
    let (mut bigscene, _, _) = import_textured(&bigp, assets(), &textured_grants(&bigp)).unwrap();
    bigscene.tick(clock(0), Tick::Frame).unwrap();
    bigscene.tick(clock(1), Tick::Frame).unwrap();
    assert!(matches!(
        bigscene.render(&mut NoFonts, 0, TEXTURED_FRAME_BUDGET),
        Err(group::Error::Particle(
            wallpaper_surface_sdk::particles::ParticleError::InvalidParticle
        ))
    ));

    for changed in [
        SPRITE_MAT.replace("translucent", "additive"),
        SPRITE_MAT.replace("translucent", "normal"),
        SPRITE_MAT.replace("\"depthtest\":\"disabled\"", "\"depthtest\":\"enabled\""),
        SPRITE_MAT.replace("\"combos\":{}", "\"combos\":{\"cutout\":1}"),
        SPRITE_MAT.replace("\"flat\"", "\"stock/unknown\""),
    ] {
        let bytes = textured_pkg(&presets, &changed);
        let p = pack(&bytes);
        assert!(
            import_textured(&p, assets(), &textured_grants(&p)).is_err(),
            "{changed}"
        );
    }
}
#[test]
fn authored_extended_box_and_disk_geometry_are_deterministic_and_bounded() {
    let mut presets = textured_presets();
    presets[1] = presets[1]
        .replace("\"distancemax\":\"0 0 0\"", "\"distancemax\":\"2 1 0\"")
        .replace("2 0 0", "0 0 0");
    presets[2] = presets[2].replace("boxrandom", "sphererandom").replace(
        "\"distancemin\":\"0 0 0\",\"distancemax\":\"0 0 0\"",
        "\"distancemin\":1,\"distancemax\":2,\"sign\":\"0 0 0\",\"cone\":0",
    );
    let bytes = textured_pkg(&presets, SPRITE_MAT);
    let p = pack(&bytes);
    let (mut scene, _, _) = import_textured(&p, assets(), &textured_grants(&p)).unwrap();
    scene.tick(clock(0), Tick::Frame).unwrap();
    scene.tick(clock(1), Tick::Frame).unwrap();
    let sample = scene
        .render_sprite_plan(3)
        .unwrap()
        .1
        .items()
        .map(|(p, _)| *p)
        .collect::<Vec<_>>();
    let box_p = sample[1];
    assert!((box_p.center[0] - 0.5).abs() <= 2. && (box_p.center[1] - 0.5).abs() <= 1.);
    let disk_p = sample[2];
    let radius = (disk_p.center[0] - 4.5).hypot(disk_p.center[1] - 0.5);
    assert!((1. - 1e-12..=2. + 1e-12).contains(&radius));
    scene.tick(clock(2), Tick::Seek(Duration::ZERO)).unwrap();
    scene
        .tick(clock(3), Tick::Seek(Duration::from_secs(1)))
        .unwrap();
    assert_eq!(
        scene
            .render_sprite_plan(3)
            .unwrap()
            .1
            .items()
            .map(|(p, _)| *p)
            .collect::<Vec<_>>(),
        sample
    );
    for changed in [
        presets[2].replace("\"cone\":0", "\"cone\":0.5"),
        presets[2].replace("\"distancemax\":2", "\"distancemax\":0.5"),
        presets[2].replace("\"sign\":\"0 0 0\"", "\"sign\":\"1 0 0\""),
    ] {
        let mut bad = presets.clone();
        bad[2] = changed;
        let bytes = textured_pkg(&bad, SPRITE_MAT);
        let p = pack(&bytes);
        assert!(import_textured(&p, assets(), &textured_grants(&p)).is_err());
    }
}

fn profiled_presets() -> [String; 3] {
    let mut p = textured_presets();
    p[1]=p[1].replace("\"maxcount\":1","\"maxcount\":3").replace("\"rate\":1","\"rate\":5")
        .replace("\"name\":\"lifetimerandom\",\"min\":3,\"max\":3","\"name\":\"lifetimerandom\",\"id\":1,\"min\":0.2,\"max\":0.5,\"exponent\":1")
        .replace("\"name\":\"sizerandom\",\"min\":2,\"max\":2","\"name\":\"sizerandom\",\"id\":2,\"min\":1,\"max\":3")
        .replace("\"min\":\"255 128 255\",\"max\":\"255 128 255\"","\"min\":\"220 100 255\",\"max\":\"64 220 32\"")
        .replace("\"name\":\"alpharandom\",\"min\":1,\"max\":1","\"name\":\"alpharandom\",\"min\":0.4,\"max\":0.8")
        .replace("\"min\":\"2 0 0\",\"max\":\"2 0 0\"","\"min\":\"-1 -1 0\",\"max\":\"1 1 0\"")
        .replace("\"gravity\":\"0 0 0\",\"drag\":0}]", "\"gravity\":\"0 0.5 0\",\"drag\":0},{\"name\":\"sizechange\",\"id\":3,\"starttime\":0.1,\"endtime\":0.9,\"startvalue\":0.5,\"endvalue\":2},{\"name\":\"colorchange\",\"id\":4,\"starttime\":0,\"endtime\":1,\"startvalue\":\"1 0.5 1\",\"endvalue\":\"0.5 1 0.5\"},{\"name\":\"alphafade\",\"fadeintime\":0.1,\"fadeouttime\":0.8}]");
    p
}
const PROFILE_FRAME_BUDGET: group::FrameBudget = group::FrameBudget {
    rgba_bytes: 48,
    live_particles: 5,
    pixel_blends: 30,
};
fn import_profiled(
    p: &Package<'_>,
    grants: &[group::TexturedMaterialGrant<'_>],
) -> Result<(group::ParticleScene, AssetStats, scene_effects::ImportStats), group::Error> {
    group::import_profiled_particle_scene_group(
        p,
        json(),
        assets(),
        particle_budget(),
        group::ParticleGroupImportBudget {
            sampler: ParticleGroupBudget {
                emitters: 3,
                configured_live_particles: 5,
            },
            preset_bytes: 4096,
            preset_nodes: 512,
        },
        &[grant(p)],
        &[solid_grant(p)],
        grants,
        &[],
        vec![],
        group::ParticleGroupBase::default(),
    )
}
fn ms_clock(ms: u64) -> ClockInput {
    ClockInput {
        utc_millis: ms as i64,
        offset_minutes: 0,
        monotonic: Duration::from_millis(ms),
    }
}
#[test]
fn authored_variable_profile_curves_and_candidate_grant_exact_seek() {
    let presets = profiled_presets();
    let bytes = textured_pkg(&presets, SPRITE_MAT);
    let p = pack(&bytes);
    assert!(import_textured(&p, assets(), &textured_grants(&p)).is_err());
    let (mut scene, stats, _) = import_profiled(&p, &textured_grants(&p)).unwrap();
    assert_eq!(stats.texture_decodes, 2);
    let mut samples = Vec::new();
    let mut frames = Vec::new();
    for ms in [0, 200, 400, 600, 800, 1000, 1200] {
        scene.tick(ms_clock(ms), Tick::Frame).unwrap();
        let data = scene
            .render(&mut NoFonts, 0, PROFILE_FRAME_BUDGET)
            .unwrap()
            .pixels
            .to_vec();
        let (_, f) = scene.render_sprite_plan(5).unwrap();
        let values = f.items().map(|(p, _)| *p).collect::<Vec<_>>();
        let variable = values.iter().filter(|p| p.id % 3 == 1).collect::<Vec<_>>();
        assert!(variable.len() <= 3);
        for p in variable {
            assert!(p.age_seconds >= 0. && p.age_seconds < 0.5);
            assert!(p.size_px >= 1 && p.size_px <= 6);
            assert!(p.color[3] <= 102);
        }
        samples.push(values);
        frames.push(data);
    }
    assert!(frames.windows(2).any(|p| p[0] != p[1]));
    assert!(
        samples
            .iter()
            .any(|v| v.iter().any(|p| p.id % 3 == 1 && p.age_seconds > 0.))
    );
    assert!(scene.completed_candidate_events() > scene.sample_stats().generated_particles);
    scene
        .tick(ms_clock(1300), Tick::Seek(Duration::from_millis(600)))
        .unwrap();
    assert_eq!(
        scene
            .render(&mut NoFonts, 0, PROFILE_FRAME_BUDGET)
            .unwrap()
            .pixels,
        frames[3]
    );
    assert_eq!(
        scene
            .render_sprite_plan(5)
            .unwrap()
            .1
            .items()
            .map(|(p, _)| *p)
            .collect::<Vec<_>>(),
        samples[3]
    );
    assert!(scene.render_sprite_plan(2).is_err()); // 3 worst-case candidates
    scene.set_visible(false, ms_clock(1300)).unwrap();
    assert!(matches!(
        scene.render_sprite_plan(5),
        Err(group::Error::Hidden)
    ));
    scene.set_visible(true, ms_clock(5000)).unwrap();
    assert_eq!(
        scene
            .render(&mut NoFonts, 0, PROFILE_FRAME_BUDGET)
            .unwrap()
            .pixels,
        frames[3]
    );
    scene.close();

    for edited in [
        presets[1].replace("\"maxcount\":3", "\"maxcount\":2"),
        presets[1].replace("\"exponent\":1", "\"exponent\":2"),
        presets[1].replace("\"id\":4", "\"id\":3"),
        presets[1].replace("\"name\":\"colorchange\"", "\"name\":\"rotationrandom\""),
        presets[1].replace("\"endtime\":0.9", "\"endtime\":0.05"),
        presets[1].replace("\"endvalue\":2", "\"endvalue\":-1"),
        presets[1].replace("\"endvalue\":\"0.5 1 0.5\"", "\"endvalue\":\"0.5 2 0.5\""),
        presets[1].replace("\"max\":\"1 1 0\"", "\"max\":\"-2 1 0\""),
    ] {
        let mut bad = presets.clone();
        bad[1] = edited;
        let bytes = textured_pkg(&bad, SPRITE_MAT);
        let p = pack(&bytes);
        assert!(
            import_profiled(&p, &textured_grants(&p)).is_err(),
            "unexpected admission"
        );
    }
}

use wallpaper_surface_sdk::scene_json::flat_assets::scene_effect_bindings as bound;
const BOUND_EFFECT: &str = "effects/sdk-bound/effect.json";
const BOUND_MASKED_MAT: &str = "materials/sdk-bound.json";
const BOUND_SECOND_MAT: &str = "materials/sdk-opacity.json";
const BOUND_INCOMING: &str = "materials/sdk-mix.tex";
const BOUND_MASK: &str = "materials/sdk-mask.tex";
const BOUND_UNUSED: &str = "materials/sdk-unused.tex";
const BOUND_DEFINITION: &str = r#"{"version":1,"name":"original SDK effect","dependencies":["materials/sdk-bound.json","materials/sdk-opacity.json","materials/sdk-mix.tex","materials/sdk-mask.tex"],"passes":[{"material":"materials/sdk-bound.json"},{"material":"materials/sdk-opacity.json"}]}"#;
const BOUND_MATERIAL: &str = r#"{"passes":[{"shader":"sdk.fixture.masked","blending":"normal","depthtest":"disabled","depthwrite":"disabled","cullmode":"nocull"}]}"#;
fn tex_pixels(pixels: [u8; 8]) -> Vec<u8> {
    let mut b = tex();
    let n = b.len();
    b[n - 8..].copy_from_slice(&pixels);
    b
}
fn bound_doc() -> serde_json::Value {
    use serde_json::json;
    let mut scene: serde_json::Value = serde_json::from_str(SCENE).unwrap();
    let instance =
        |id: u64, visible: bool, texture: &str, tint: Option<&str>, alpha: serde_json::Value| {
            let mut pass = json!({"textures":[null,texture,"sdk-mask"]});
            if let Some(tint) = tint {
                pass["constantshadervalues"] = json!({"tint":tint});
            }
            json!({"file":BOUND_EFFECT,"id":id,"visible":visible,"passes":[pass,
            {"textures":[null],"constantshadervalues":{"opacity":alpha}}]})
        };
    let a = instance(1, true, "sdk-mix", None, json!("0.5"));
    let hidden = instance(2, false, "sdk-unused", Some("0 1 1"), json!(0.7));
    scene["objects"][0]["effects"] = json!([a, hidden]);
    scene["objects"][1]["effects"] = json!([instance(
        1,
        true,
        "materials/sdk-mix.tex",
        Some("1 1 1"),
        json!(0.5)
    )]);
    scene["objects"][2]["effects"] =
        json!([instance(1, true, "sdk-mix", Some("0.5 1 0"), json!(0.5))]);
    scene
}
fn bound_pkg(doc: &serde_json::Value, definition: &str, mat: &str) -> Vec<u8> {
    let doc = doc.to_string();
    let opacity = BOUND_MATERIAL.replace("sdk.fixture.masked", "sdk.fixture.opacity");
    pkg(&[
        ("scene.json", doc.as_bytes()),
        ("models/a.json", MODEL.as_bytes()),
        ("models/b.json", MODEL.as_bytes()),
        ("materials/flat.json", MAT.as_bytes()),
        (
            "materials/flat.tex",
            &tex_pixels([255, 0, 0, 0, 0, 200, 0, 128]),
        ),
        (BOUND_EFFECT, definition.as_bytes()),
        (BOUND_MASKED_MAT, mat.as_bytes()),
        (BOUND_SECOND_MAT, opacity.as_bytes()),
        (
            BOUND_INCOMING,
            &tex_pixels([0, 0, 255, 128, 255, 50, 100, 255]),
        ),
        (BOUND_MASK, &tex_pixels([190, 0, 0, 0, 9, 0, 0, 128])),
        (
            BOUND_UNUSED,
            &tex_pixels([30, 31, 32, 255, 33, 34, 35, 255]),
        ),
    ])
}
fn bound_passes<'a>(p: &Package<'a>) -> [bound::PassReview<'a>; 2] {
    [
        bound::PassReview {
            material: BOUND_MASKED_MAT,
            material_bytes: p.asset(BOUND_MASKED_MAT).unwrap(),
            shader: "sdk.fixture.masked",
            operation: bound::ReviewedOperation::MaskedTintedMix {
                tint_key: "tint",
                default_tint: Some([255; 3]),
                channel: bound::MaskChannel::Alpha,
                weight_permille: 1000,
            },
        },
        bound::PassReview {
            material: BOUND_SECOND_MAT,
            material_bytes: p.asset(BOUND_SECOND_MAT).unwrap(),
            shader: "sdk.fixture.opacity",
            operation: bound::ReviewedOperation::Opacity { key: "opacity" },
        },
    ]
}
fn bound_textures<'a>(p: &Package<'a>) -> [bound::EffectTextureGrant<'a>; 3] {
    [
        (BOUND_INCOMING, bound::TextureRole::Incoming),
        (BOUND_MASK, bound::TextureRole::Mask),
        (BOUND_UNUSED, bound::TextureRole::Incoming),
    ]
    .map(|(path, role)| bound::EffectTextureGrant {
        path,
        bytes: p.asset(path).unwrap(),
        role,
    })
}
fn bound_budget() -> bound::BoundEffectBudget {
    bound::BoundEffectBudget {
        document: json_budget_for_bound(),
        document_bytes: 2048,
        document_nodes: 256,
        grants: 6,
        instances: 4,
        pass_bindings: 8,
        working_bytes: 16,
        pixel_passes: 8,
    }
}
fn json_budget_for_bound() -> JsonBudget {
    json()
}
fn bound_assets() -> AssetBudget {
    AssetBudget {
        rgba_bytes: 40,
        textures: 3,
        materials: 3,
        ..assets()
    }
}
fn import_bound<'a>(
    p: &Package<'a>,
    a: AssetBudget,
    b: bound::BoundEffectBudget,
    version: u64,
    textures: &[bound::EffectTextureGrant<'_>],
) -> Result<(Scene, AssetStats, bound::BoundEffectStats), bound::Error> {
    let passes = bound_passes(p);
    let review = [bound::EffectReview {
        file: BOUND_EFFECT,
        file_bytes: p.asset(BOUND_EFFECT).unwrap(),
        version,
        passes: &passes,
    }];
    bound::import_bound_effects(p, json(), a, b, &[grant(p)], &review, textures, &[], vec![])
}
const BOUND_ORACLE: [u8; 24] = [
    0, 0, 0, 0, 170, 100, 67, 96, 0, 0, 0, 0, 170, 100, 67, 96, 0, 0, 0, 0, 85, 100, 0, 96,
];
#[test]
fn bound_effect_version_slots_uniforms_hidden_and_exact_cache_pixels() {
    let doc = bound_doc();
    let bytes = bound_pkg(&doc, BOUND_DEFINITION, BOUND_MATERIAL);
    let p = pack(&bytes);
    let textures = bound_textures(&p);
    let (scene, assets, stats) =
        import_bound(&p, bound_assets(), bound_budget(), 1, &textures).unwrap();
    assert_eq!(
        (
            assets.texture_decodes,
            assets.owned_rgba_bytes,
            assets.material_documents
        ),
        (3, 24, 3)
    );
    assert_eq!(
        (
            stats.instances,
            stats.pass_bindings,
            stats.stacks_rendered,
            stats.stacks_reused,
            stats.executed_passes,
            stats.pixel_passes,
            stats.retained_effect_bytes,
            stats.peak_working_bytes
        ),
        (4, 8, 2, 1, 4, 8, 16, 16)
    );
    let frame = scene.render(&mut NoFonts).unwrap();
    assert_eq!(frame.pixels, BOUND_ORACLE);
    let surface = Surface::new(frame.extent);
    surface
        .publish(&surface.generation().unwrap(), &frame.pixels)
        .unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), BOUND_ORACLE);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    let plan = scene.render_plan().unwrap();
    let images = plan
        .items()
        .map(|item| match item {
            RenderItem::Image(image) => image.image,
            _ => panic!("only image"),
        })
        .collect::<Vec<_>>();
    assert_eq!(images[0].id, images[1].id);
    assert_ne!(images[0].id, images[2].id);
    assert_eq!(images[0].pixels, [255, 0, 0, 0, 170, 100, 67, 96]); // mask0 exact hidden RGB + opacity
    assert_eq!(images[2].pixels, [255, 0, 0, 0, 85, 100, 0, 96]);
    assert!(matches!(
        import_bound(&p, bound_assets(), bound_budget(), 2, &textures),
        Err(bound::Error::Unsupported("effect version"))
    ));
    for a in [
        AssetBudget {
            rgba_bytes: 39,
            ..bound_assets()
        },
        AssetBudget {
            textures: 2,
            ..bound_assets()
        },
        AssetBudget {
            materials: 2,
            ..bound_assets()
        },
    ] {
        assert!(import_bound(&p, a, bound_budget(), 1, &textures).is_err());
    }
    let b = bound_budget();
    for b in [
        bound::BoundEffectBudget {
            working_bytes: 15,
            ..b
        },
        bound::BoundEffectBudget {
            pixel_passes: 7,
            ..b
        },
        bound::BoundEffectBudget {
            pass_bindings: 7,
            ..b
        },
        bound::BoundEffectBudget { grants: 5, ..b },
        bound::BoundEffectBudget {
            document_bytes: 1,
            ..b
        },
        bound::BoundEffectBudget {
            document_nodes: 1,
            ..b
        },
    ] {
        assert!(import_bound(&p, bound_assets(), b, 1, &textures).is_err());
    }
    assert!(import_bound(&p, bound_assets(), bound_budget(), 1, &textures[..2]).is_err()); // hidden resource needs grant
    let other = bound_pkg(&doc, BOUND_DEFINITION, BOUND_MATERIAL);
    let foreign = pack(&other);
    assert!(matches!(
        import_bound(
            &p,
            bound_assets(),
            bound_budget(),
            1,
            &bound_textures(&foreign)
        ),
        Err(bound::Error::ForeignGrant)
    ));
    let old = [scene_effects::EffectGrant {
        file: BOUND_EFFECT,
        file_bytes: p.asset(BOUND_EFFECT).unwrap(),
        operation: scene_effects::StaticEffect::Opacity(128),
    }];
    assert!(
        scene_effects::import_static_effects(
            &p,
            json(),
            bound_assets(),
            scene_effects::EffectBudget {
                instances: 4,
                grants: 1,
                working_bytes: 64
            },
            &[grant(&p)],
            &old,
            &[],
            vec![]
        )
        .is_err()
    );

    use serde_json::json as j;
    for (pointer, value) in [
        (
            "/objects/0/effects/1/passes/0/textures",
            j!([null, "sdk-mask", "sdk-mix"]),
        ), // wrong role even hidden
        (
            "/objects/0/effects/1/passes/0/textures",
            j!([null, "sdk-unused"]),
        ),
        (
            "/objects/0/effects/1/passes/0/textures",
            j!([null, "_rt_unsafe", "sdk-mask"]),
        ),
        (
            "/objects/0/effects/0/passes/0/textures",
            j!(["sdk-mix", "sdk-mix", "sdk-mask"]),
        ),
        (
            "/objects/1/effects/0/passes/0/constantshadervalues",
            j!({"tint":"1 1 1 1"}),
        ),
        (
            "/objects/1/effects/0/passes/0/constantshadervalues",
            j!({"tint":"1 2 0"}),
        ),
        (
            "/objects/1/effects/0/passes/0/constantshadervalues",
            j!({"tint":"1 1 1","extra":0}),
        ),
        (
            "/objects/0/effects/1/passes/1/constantshadervalues",
            j!({"opacity":"NaN"}),
        ),
        ("/objects/0/effects/1/id", j!(1)),
        (
            "/objects/0/effects/1/visible",
            j!({"value":false,"script":"x"}),
        ),
    ] {
        let mut bad = doc.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        let bytes = bound_pkg(&bad, BOUND_DEFINITION, BOUND_MATERIAL);
        let p = pack(&bytes);
        assert!(
            import_bound(&p, bound_assets(), bound_budget(), 1, &bound_textures(&p)).is_err(),
            "{pointer}"
        );
    }
    for definition in [
        BOUND_DEFINITION.replace("\"version\":1", "\"version\":2"),
        BOUND_DEFINITION.replace(
            "\"materials/sdk-opacity.json\"}",
            "\"materials/sdk-bound.json\"}",
        ),
        BOUND_DEFINITION.replace("\"materials/sdk-mask.tex\"", "\"shaders/unknown.frag\""),
    ] {
        let bytes = bound_pkg(&doc, &definition, BOUND_MATERIAL);
        let p = pack(&bytes);
        assert!(import_bound(&p, bound_assets(), bound_budget(), 1, &bound_textures(&p)).is_err());
    }
    for mat in [
        BOUND_MATERIAL.replace("\"normal\"", "\"additive\""),
        BOUND_MATERIAL.replace("\"disabled\"", "\"enabled\""),
        BOUND_MATERIAL.replace("\"shader\":", "\"combos\":{\"active\":1},\"shader\":"),
    ] {
        let bytes = bound_pkg(&doc, BOUND_DEFINITION, &mat);
        let p = pack(&bytes);
        assert!(import_bound(&p, bound_assets(), bound_budget(), 1, &bound_textures(&p)).is_err());
    }
}
#[test]
fn bound_effect_mix_and_blur_match_existing_reference_operations() {
    let mut doc = bound_doc();
    for object in doc["objects"].as_array_mut().unwrap() {
        object["effects"] = serde_json::json!([{"file":BOUND_EFFECT,"visible":true,"passes":[
            {"textures":[null,"sdk-mix"],"constantshadervalues":{"weight":0.5}},
            {"textures":[null],"constantshadervalues":{"radius":"1"}}
        ]}]);
    }
    let bytes = bound_pkg(&doc, BOUND_DEFINITION, BOUND_MATERIAL);
    let p = pack(&bytes);
    let mut passes = bound_passes(&p);
    passes[0].operation = bound::ReviewedOperation::Mix { key: "weight" };
    passes[1].operation = bound::ReviewedOperation::Blur { key: "radius" };
    let review = [bound::EffectReview {
        file: BOUND_EFFECT,
        file_bytes: p.asset(BOUND_EFFECT).unwrap(),
        version: 1,
        passes: &passes,
    }];
    let (scene, _, stats) = bound::import_bound_effects(
        &p,
        json(),
        bound_assets(),
        bound::BoundEffectBudget {
            working_bytes: 144,
            ..bound_budget()
        },
        &[grant(&p)],
        &review,
        &bound_textures(&p),
        &[],
        vec![],
    )
    .unwrap();
    let mut mixture = [0; 8];
    wallpaper_surface_sdk::mix_rgba(
        &[255, 0, 0, 0, 0, 200, 0, 128],
        &[0, 0, 255, 128, 255, 50, 100, 255],
        &mut mixture,
        500,
    )
    .unwrap();
    let filtered = wallpaper_surface_sdk::blur_rgba(
        &mixture,
        wallpaper_surface_sdk::Extent::new(2, 1).unwrap(),
        1,
    )
    .unwrap();
    assert_eq!(
        scene.render(&mut NoFonts).unwrap().pixels,
        filtered.repeat(3)
    );
    assert_eq!(
        (
            stats.stacks_rendered,
            stats.stacks_reused,
            stats.peak_working_bytes
        ),
        (1, 2, 144)
    );
}
