#![cfg(feature = "scene-json")]
use std::time::Duration;
use wallpaper_surface_sdk::{
    Completion, Extent, Surface, dynamics::*, package::*, scene::*, scene_json::*,
};

const DOC: &str = r#"{
  "general":{"orthogonalprojection":{"width":26,"height":4}},
  "objects":[
    {"id":1,"name":"background","image":"models/bg.json","origin":"0 4 0","alignment":"topleft","visible":true,"alpha":1,"color":"1 1 1"},
    {"id":2,"name":"clock","text":"00:00:00","font":"FixtureClock","pointsize":5,"horizontalalign":"left","verticalalign":"top","origin":"1 3 0","visible":true,"alpha":1,"color":"1 0 0"}
  ]
}"#;
const MODEL: &[u8] = b"{\"material\":\"materials/fixture.json\"}";
fn archive(doc: &[u8], model: bool) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&8u32.to_le_bytes());
    out.extend_from_slice(b"PKGV0001");
    out.extend_from_slice(&(if model { 2u32 } else { 1u32 }).to_le_bytes());
    let mut entry = |name: &[u8], offset: u32, length: u32| {
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(&length.to_le_bytes());
    };
    entry(b"scene.json", 0, doc.len() as u32);
    if model {
        entry(b"models/bg.json", doc.len() as u32, MODEL.len() as u32);
    }
    out.extend_from_slice(doc);
    if model {
        out.extend_from_slice(MODEL);
    }
    out
}
fn pack(bytes: &[u8]) -> Package<'_> {
    Package::open(
        bytes,
        IndexBudget {
            entries: 8,
            path_bytes: 128,
            index_bytes: 4096,
        },
    )
    .unwrap()
}
fn budget() -> JsonBudget {
    JsonBudget {
        bytes: 4096,
        nodes: 512,
        depth: 16,
        string_bytes: 256,
        layers: 8,
        grants: 8,
    }
}
fn image_grant<'a>(p: &Package<'a>) -> FlatImageGrant<'a> {
    FlatImageGrant {
        model: "models/bg.json",
        model_bytes: p.asset("models/bg.json").unwrap(),
        image: ImageResource {
            id: 9,
            extent: Extent::new(26, 4).unwrap(),
            pixels: [10, 20, 30, 255].repeat(26 * 4),
        },
    }
}
fn font() -> FontGrant<'static> {
    FontGrant {
        reference: "FixtureClock",
        point_size: 5,
        font_id: 7,
        size_px: 1,
    }
}
fn clock_binding() -> Binding {
    Binding::Text {
        layer: 2,
        format: TextFormat::Clock24 { seconds: true },
    }
}
struct FixtureFont;
impl TextRasterizer for FixtureFont {
    fn rasterize(&mut self, id: u64, px: u32, text: &str) -> Result<Option<TextMask>, SceneError> {
        assert_eq!((id, px), (7, 1));
        let mut coverage = Vec::new();
        for c in text.chars() {
            let glyph = match c {
                '0' => [255, 255, 255],
                '1' => [0, 255, 0],
                ':' => [0, 255, 0],
                _ => return Err(SceneError::RasterFailure),
            };
            coverage.extend_from_slice(&glyph);
        }
        Ok(Some(TextMask {
            extent: Extent::new(coverage.len() as u32, 1).unwrap(),
            coverage,
        }))
    }
}
fn pixel(f: &Frame, x: usize, y: usize) -> &[u8] {
    let i = (y * f.extent.width() as usize + x) * 4;
    &f.pixels[i..i + 4]
}
fn tick(scene: &mut Scene, ms: u64) {
    scene
        .tick(
            ClockInput {
                utc_millis: ms as i64,
                offset_minutes: 0,
                monotonic: Duration::from_millis(ms),
            },
            Tick::Frame,
        )
        .unwrap();
}
fn attempt(doc: &str, limits: JsonBudget) -> Result<Scene, ImportError> {
    let bytes = archive(doc.as_bytes(), true);
    let p = pack(&bytes);
    import_package(&p, limits, vec![image_grant(&p)], &[font()], vec![])
}
#[test]
fn synthetic_package_to_literal_manifest_to_dynamic_clock_pixels_and_native_lease() {
    let bytes = archive(DOC.as_bytes(), true);
    let p = pack(&bytes);
    let mut scene = import_package(
        &p,
        budget(),
        vec![image_grant(&p)],
        &[font()],
        vec![clock_binding()],
    )
    .unwrap();
    assert!(matches!(
        scene.render(&mut FixtureFont),
        Err(SceneError::NotInitialized)
    ));
    tick(&mut scene, 0);
    let f = scene.render(&mut FixtureFont).unwrap();
    assert_eq!(pixel(&f, 22, 1), [255, 0, 0, 255]);
    assert_eq!(
        pixel(&f, 22, 0),
        [10, 20, 30, 255],
        "bottom-left coordinate transformed to row 1"
    );
    let surface = Surface::new(f.extent);
    let token = surface.generation().unwrap();
    surface.publish(&token, &f.pixels).unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), f.pixels);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    tick(&mut scene, 1000);
    let next = scene.render(&mut FixtureFont).unwrap();
    assert_eq!(pixel(&next, 22, 1), [10, 20, 30, 255]);
    assert_eq!(pixel(&next, 23, 1), [255, 0, 0, 255]);
    surface.publish(&token, &next.pixels).unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), next.pixels);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
}
#[test]
fn unknown_fields_duplicate_keys_wrong_shapes_and_binding_wrappers_never_ignored() {
    for doc in [
        DOC.replace("\"general\":", "\"version\":1,\"general\":"),
        DOC.replace("\"general\":", "\"camera\":{},\"general\":"),
        DOC.replace("\"id\":2,", "\"id\":2,\"effects\":[],"),
    ] {
        assert!(matches!(
            attempt(&doc, budget()),
            Err(ImportError::UnsupportedField(_))
        ));
    }
    for doc in [
        DOC.replace("\"id\":2,", "\"id\":2,\"id\":2,"),
        DOC.replace("\"width\":26", "\"width\":26,\"width\":26"),
        DOC.replace("\"alpha\":1", "\"alpha\":1,\"al\\u0070ha\":1"),
    ] {
        assert!(matches!(
            attempt(&doc, budget()),
            Err(ImportError::DuplicateField)
        ));
    }
    assert!(matches!(
        attempt("[]", budget()),
        Err(ImportError::WrongType("root"))
    ));
    assert!(matches!(
        attempt("{\"general\":[],\"objects\":[]}", budget()),
        Err(ImportError::WrongType("general"))
    ));
    for text in [
        "{\"script\":\"never execute\",\"value\":\"00:00\"}",
        "{\"user\":\"clock\",\"value\":\"00:00\"}",
        "{\"animation\":{},\"value\":\"00:00\"}",
        "null",
    ] {
        let doc = DOC.replace("\"00:00:00\"", text);
        assert!(matches!(
            attempt(&doc, budget()),
            Err(ImportError::WrongType("text"))
        ));
    }
    assert!(matches!(
        attempt(&(DOC.to_owned() + " true"), budget()),
        Err(ImportError::Json)
    ));
}
#[test]
fn exact_ids_grants_and_numeric_bounds_checked() {
    assert!(matches!(
        attempt(&DOC.replace("\"id\":2", "\"id\":1"), budget()),
        Err(ImportError::Scene(SceneError::DuplicateLayer))
    ));
    assert!(matches!(
        attempt(
            &DOC.replace("\"id\":2", "\"id\":18446744073709551616"),
            budget()
        ),
        Err(ImportError::WrongType("id"))
    ));
    for (doc, field) in [
        (DOC.replace("\"1 3 0\"", "\"1 3 1\""), "origin"),
        (
            DOC.replace("\"1 3 0\"", "\"1 0.000000000000000001 0\""),
            "origin",
        ),
        (DOC.replace("\"1 3 0\"", "\"1.5 3 0\""), "origin"),
        (DOC.replace("\"alpha\":1", "\"alpha\":1.1"), "alpha"),
        (DOC.replace("\"left\"", "\"center\""), "horizontalalign"),
        (DOC.replace("\"topleft\"", "\"center\""), "alignment"),
    ] {
        assert!(matches!(attempt(&doc,budget()),Err(ImportError::UnsupportedValue(v)) if v==field));
    }
    let bytes = archive(DOC.as_bytes(), true);
    let p = pack(&bytes);
    assert!(matches!(
        import_package(&p, budget(), vec![], &[font()], vec![]),
        Err(ImportError::MissingImageGrant)
    ));
    assert!(matches!(
        import_package(&p, budget(), vec![image_grant(&p)], &[], vec![]),
        Err(ImportError::MissingFontGrant)
    ));
    assert!(matches!(
        import_package(
            &p,
            budget(),
            vec![image_grant(&p), image_grant(&p)],
            &[font()],
            vec![]
        ),
        Err(ImportError::DuplicateGrant)
    ));
    let foreign = archive(DOC.as_bytes(), true);
    let other = pack(&foreign);
    assert!(matches!(
        import_package(&p, budget(), vec![image_grant(&other)], &[font()], vec![]),
        Err(ImportError::ForeignModelGrant)
    ));
    let missing = archive(DOC.as_bytes(), false);
    let no_model = pack(&missing);
    assert!(matches!(
        import_package(
            &no_model,
            budget(),
            vec![image_grant(&p)],
            &[font()],
            vec![]
        ),
        Err(ImportError::MissingModel)
    ));
}
#[test]
fn grants_and_json_budgets_refuse_before_any_rendering() {
    for limits in [
        JsonBudget {
            bytes: 10,
            ..budget()
        },
        JsonBudget {
            nodes: 3,
            ..budget()
        },
        JsonBudget {
            depth: 1,
            ..budget()
        },
        JsonBudget {
            string_bytes: 3,
            ..budget()
        },
        JsonBudget {
            layers: 1,
            ..budget()
        },
        JsonBudget {
            grants: 1,
            ..budget()
        },
    ] {
        assert!(matches!(attempt(DOC, limits), Err(ImportError::Budget)));
    }
    let hidden = DOC.replace("\"visible\":true", "\"visible\":false");
    let bytes = archive(hidden.as_bytes(), true);
    let p = pack(&bytes);
    let binding = Binding::Numeric {
        layer: 2,
        field: NumericField::Opacity,
        domain: TimelineDomain::Playhead,
        interpolation: Interpolation::Step,
        keys: vec![Key {
            position: 0.,
            value: 1.,
        }],
    };
    assert!(matches!(
        import_package(
            &p,
            budget(),
            vec![image_grant(&p)],
            &[font()],
            vec![binding]
        ),
        Err(ImportError::UnsupportedValue("hidden layer binding"))
    ));
}

#[test]
fn authored_general_settings_typed_inspection_disabled_profile_and_unknowns() {
    use wallpaper_surface_sdk::scene_json::settings::{SettingIssue, inspect_scene_settings_json};
    let mut d = serde_json::from_str::<serde_json::Value>(DOC).unwrap();
    d["general"]["clearenabled"] = serde_json::json!(true);
    d["general"]["clearcolor"] = serde_json::json!("0.2 0.4 0.6");
    d["general"]["bloom"] = serde_json::json!(false);
    d["general"]["bloomstrength"] = serde_json::json!(2);
    d["general"]["bloomthreshold"] = serde_json::json!(0.65);
    d["general"]["cameraparallax"] = serde_json::json!(false);
    d["general"]["cameraparallaxamount"] = serde_json::json!(0.5);
    d["general"]["camerashake"] = serde_json::json!(false);
    d["general"]["camerashakespeed"] = serde_json::json!(3);
    d["general"]["camerapreview"] = serde_json::json!(true);
    let bytes = d.to_string();
    let parsed = inspect_scene_settings_json(bytes.as_bytes(), budget()).unwrap();
    assert_eq!(parsed.flat_backdrop().unwrap(), Some([51, 102, 153]));
    assert_eq!(parsed.control_values().len(), 4);
    assert!(parsed.issues().is_empty());
    let full = archive(bytes.as_bytes(), true);
    let p = pack(&full);
    let mut scene = import_package(&p, budget(), vec![image_grant(&p)], &[font()], vec![]).unwrap();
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
    assert_eq!(
        scene.render_plan().unwrap().clear_color(),
        Some([51, 102, 153])
    );
    assert!(scene.set_clear_color(None).is_err());
    let mut invalid = d.clone();
    invalid["camera"] = serde_json::json!({"eye":"3 4 1","center":"3 4 0","up":"0 1 0"});
    invalid["general"]["camerafade"] = serde_json::json!(true);
    invalid["general"]["future"] = serde_json::json!(0);
    let json = invalid.to_string();
    let inspector = inspect_scene_settings_json(json.as_bytes(), budget()).unwrap();
    assert!(inspector.camera().is_some());
    assert!(
        inspector
            .issues()
            .contains(&SettingIssue::Unsupported("camera"))
    );
    assert!(
        inspector
            .issues()
            .contains(&SettingIssue::Unsupported("camerafade"))
    );
    assert!(
        inspector
            .issues()
            .contains(&SettingIssue::UnknownField("general.future".into()))
    );
    assert!(inspector.flat_backdrop().is_err());
    assert!(attempt(&json, budget()).is_err());
    for (field, val) in [
        ("bloom", serde_json::json!(true)),
        ("cameraparallax", serde_json::json!(true)),
        ("camerashake", serde_json::json!(true)),
        ("bloomstrength", serde_json::json!(11)),
        ("clearcolor", serde_json::json!("1.1 0 0")),
        (
            "clearenabled",
            serde_json::json!({"value":true,"script":"never"}),
        ),
    ] {
        let mut d = d.clone();
        d["general"][field] = val;
        assert!(attempt(&d.to_string(), budget()).is_err());
    }
    let mut noflag = d.clone();
    noflag["general"].as_object_mut().unwrap().remove("bloom");
    assert!(attempt(&noflag.to_string(), budget()).is_err());
    let mut no_color = d.clone();
    no_color["general"]
        .as_object_mut()
        .unwrap()
        .remove("clearcolor");
    assert!(attempt(&no_color.to_string(), budget()).is_err());
}
