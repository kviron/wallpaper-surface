#![cfg(all(
    feature = "scene-json",
    feature = "scene-script",
    not(target_arch = "wasm32")
))]
//! Original inline SceneScript package fixtures, no external authored content.
use serde_json::json;
use std::{collections::BTreeMap, sync::atomic::AtomicBool, time::Duration};
use wallpaper_surface_sdk::{
    Extent,
    dynamics::*,
    frame_stream::*,
    package::*,
    runtime::*,
    scene::*,
    scene_json::{script_package::*, *},
    scene_script::*,
};
const UTC: i64 = 1_798_318_798_000;
fn sample(ms: u64) -> ClockInput {
    ClockInput {
        utc_millis: UTC + ms as i64,
        offset_minutes: 180,
        monotonic: Duration::from_millis(ms),
    }
}
const CLOCK: &str = r#"
let calls=0,fired=0;let show=true;
export function init(value){if(value!=='clock')throw Error('wrong bound init');engine.setTimeout(()=>{fired++;},1000);return 'init-clock';}
export function applyUserProperties(v){if('show' in v)show=v.show;}
export function update(value){
  calls++;const d=new Date();const p=n=>String(n).padStart(2,'0');
  if(calls===1&&value!=='init-clock')throw Error('init value not staged');
  if(calls===2&&(fired!==0||engine.runtime!==0||engine.frametime!==0||value!=='23:59:58'))throw Error('hidden tick');
  if(calls===3&&fired!==1)throw Error('clock timer not routed');
  return show?[p(d.getHours()),p(d.getMinutes()),p(d.getSeconds())].join(':'):'--:--:--';
}"#;
const DATE: &str = r#"
let calls=0,fired=0;let show=true;
export function init(value){if(value!=='date')throw Error('wrong bound init');engine.setTimeout(()=>{fired++;},1000);return 'init-date';}
export function applyUserProperties(v){if('show' in v)show=v.show;}
export function update(value){
  calls++;const d=new Date();const p=n=>String(n).padStart(2,'0');
  if(calls===1&&value!=='init-date')throw Error('init value not staged');
  if(calls===2&&(fired!==0||engine.runtime!==0||engine.frametime!==0||d.getUTCDate()!==26||value!=='2026-12-26'))throw Error('hidden tick');
  if(calls===3&&fired!==1)throw Error('calendar timer not routed');
  return show?[String(d.getFullYear()),p(d.getMonth()+1),p(d.getDate())].join('-'):'----------';
}"#;
fn doc(clock: &str, date: &str) -> serde_json::Value {
    json!({"general":{"orthogonalprojection":{"width":10,"height":2}},"objects":[
    {"id":1,"text":{"value":"clock","script":clock},"font":"Fixture","pointsize":1,"horizontalalign":"left","verticalalign":"top","origin":"0 2 0","visible":true,"alpha":1,"color":"1 0 0"},
    {"id":2,"text":{"value":"date","script":date},"font":"Fixture","pointsize":1,"horizontalalign":"left","verticalalign":"top","origin":"0 1 0","visible":true,"alpha":1,"color":"0 1 0"}
    ]})
}
fn archive(doc: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&8u32.to_le_bytes());
    out.extend_from_slice(b"PKGV0001");
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&10u32.to_le_bytes());
    out.extend_from_slice(b"scene.json");
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(doc.len() as u32).to_le_bytes());
    out.extend_from_slice(doc);
    out
}
fn pack(data: &[u8]) -> Package<'_> {
    Package::open(
        data,
        IndexBudget {
            entries: 8,
            path_bytes: 128,
            index_bytes: 4096,
        },
    )
    .unwrap()
}
fn inspect<'a>(p: &Package<'a>) -> Result<ScriptPackagePlan<'a>, ScriptPackageError> {
    ScriptPackagePlan::inspect(
        p,
        JsonBudget {
            bytes: 16384,
            nodes: 256,
            depth: 16,
            string_bytes: 4096,
            layers: 4,
            grants: 4,
        },
        vec![],
        &[FontGrant {
            reference: "Fixture",
            point_size: 1,
            font_id: 7,
            size_px: 1,
        }],
        vec![],
    )
}
fn config() -> ScriptPackageConfig {
    ScriptPackageConfig {
        runtime: RuntimeBudget {
            properties: 1,
            key_bytes: 32,
            text_bytes: 32,
            host_events: 1,
            audio_bands: 16,
            timers: 2,
            callbacks_per_frame: 8,
            actions_per_frame: 8,
        },
        sandbox: SceneScriptBudget {
            wasm_memory_bytes: 8 * 1024 * 1024,
            heap_bytes: 4 * 1024 * 1024,
            stack_bytes: 256 * 1024,
            input_bytes: 4096,
            output_bytes: 4096,
            fuel: 100_000_000,
            timeout: Duration::from_secs(2),
        },
        max_scripts: 2,
        total_wasm_memory_bytes: 16 * 1024 * 1024,
    }
}
fn properties() -> BTreeMap<String, UserValue> {
    BTreeMap::from([("show".into(), UserValue::Bool(true))])
}
fn grants<'a>(p: &Package<'a>, clock: &'a str, date: &'a str) -> [ScriptGrant<'a>; 2] {
    let bytes = p.asset("scene.json").unwrap();
    [
        ScriptGrant {
            manifest_path: "scene.json",
            manifest_bytes: bytes,
            target: PatchTarget {
                layer: 1,
                property: PatchProperty::Text,
            },
            source: clock,
            seed: 1,
        },
        ScriptGrant {
            manifest_path: "scene.json",
            manifest_bytes: bytes,
            target: PatchTarget {
                layer: 2,
                property: PatchProperty::Text,
            },
            source: date,
            seed: 2,
        },
    ]
}
fn prepared(
    p: &Package<'_>,
    c: &str,
    d: &str,
    cfg: ScriptPackageConfig,
    cancel: &AtomicBool,
) -> Result<PreparedScriptScene, ScriptPackageError> {
    inspect(p)?.prepare(&grants(p, c, d), properties(), sample(0), cfg, cancel)
}
fn session(prepared: PreparedScriptScene) -> ScriptedSceneSession {
    ScriptedSceneSession::new(
        prepared,
        StreamSource { id: 1, revision: 1 },
        StreamSize {
            serial: 1,
            extent: Extent::new(10, 2).unwrap(),
        },
        StreamBudget { frame_bytes: 80 },
        PainterBudget {
            glyph_entries: 8,
            glyph_bytes: 128,
        },
    )
    .unwrap()
}
#[derive(Default)]
struct Glyphs(Vec<String>);
impl TextRasterizer for Glyphs {
    fn rasterize(
        &mut self,
        font: u64,
        size: u32,
        text: &str,
    ) -> Result<Option<TextMask>, SceneError> {
        assert_eq!((font, size), (7, 1));
        self.0.push(text.into());
        if text.is_empty() {
            return Ok(None);
        }
        Ok(Some(TextMask {
            extent: Extent::new(text.len() as u32, 1).unwrap(),
            coverage: text.as_bytes().to_vec(),
        }))
    }
}
fn expected(clock: &str, date: &str) -> Vec<u8> {
    let mut out = vec![0; 80];
    for (y, text) in [clock, date].iter().enumerate() {
        for (x, c) in text.bytes().enumerate() {
            let pos = (y * 10 + x) * 4;
            out[pos..pos + 4].copy_from_slice(&[
                if y == 0 { 255 } else { 0 },
                if y == 1 { 255 } else { 0 },
                0,
                c,
            ]);
        }
    }
    out
}
fn consume(s: &mut ScriptedSceneSession, clock: &str, date: &str, first: bool) {
    let lease = s.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), expected(clock, date));
    assert_eq!(
        s.observe(lease.acknowledge().unwrap()),
        if first {
            ReceiptObservation::FirstPresented
        } else {
            ReceiptObservation::Presented
        }
    );
}
#[test]
fn package_inspection_and_exact_review_grants_fail_before_any_script_execution() {
    let bad = "throw Error('must not execute at inspect or invalid grant');";
    let bytes = archive(doc(bad, DATE).to_string().as_bytes());
    let p = pack(&bytes);
    let plan = inspect(&p).unwrap();
    assert_eq!(plan.scripts().len(), 2);
    assert_eq!(plan.scripts()[0].source(), bad);
    assert_eq!(plan.scripts()[0].manifest_path(), "scene.json");
    assert!(std::ptr::eq(
        plan.manifest_bytes(),
        p.asset("scene.json").unwrap()
    ));
    let cancel = AtomicBool::new(false);
    let mut g = grants(&p, bad, DATE);
    g[0].manifest_path = "scripts/clock.js";
    assert!(matches!(
        plan.prepare(&g, properties(), sample(0), config(), &cancel),
        Err(ScriptPackageError::InvalidGrant)
    ));
    let copy = bytes.clone();
    let foreign = pack(&copy);
    let mut g = grants(&p, bad, DATE);
    g[0].manifest_bytes = foreign.asset("scene.json").unwrap();
    assert!(matches!(
        inspect(&p)
            .unwrap()
            .prepare(&g, properties(), sample(0), config(), &cancel),
        Err(ScriptPackageError::InvalidGrant)
    ));
    let mut g = grants(&p, bad, DATE);
    g[1].target = g[0].target;
    assert!(matches!(
        inspect(&p)
            .unwrap()
            .prepare(&g, properties(), sample(0), config(), &cancel),
        Err(ScriptPackageError::DuplicateGrant)
    ));
    let mut g = grants(&p, bad, DATE);
    g[1].source = "different source";
    assert!(matches!(
        inspect(&p)
            .unwrap()
            .prepare(&g, properties(), sample(0), config(), &cancel),
        Err(ScriptPackageError::InvalidGrant)
    ));
    assert!(matches!(
        inspect(&p)
            .unwrap()
            .prepare(&[], properties(), sample(0), config(), &cancel),
        Err(ScriptPackageError::InvalidGrant)
    ));
    let mut cfg = config();
    cfg.total_wasm_memory_bytes -= 1;
    assert!(matches!(
        prepared(&p, bad, DATE, cfg, &cancel),
        Err(ScriptPackageError::Budget)
    ));
    // The exact approved source (and only then) throws on real module evaluation.
    assert!(matches!(
        prepared(&p, bad, DATE, config(), &cancel),
        Err(ScriptPackageError::Script(_))
    ));
    let mut unsupported = doc(CLOCK, DATE);
    unsupported["objects"][0]["text"]["scriptproperties"] = json!({});
    let b = archive(unsupported.to_string().as_bytes());
    assert!(matches!(
        inspect(&pack(&b)),
        Err(ScriptPackageError::Import(ImportError::UnsupportedField(_)))
    ));
    let duplicate = doc(CLOCK, DATE)
        .to_string()
        .replace("\"id\":1", "\"id\":1,\"id\":1");
    let b = archive(duplicate.as_bytes());
    assert!(matches!(
        inspect(&pack(&b)),
        Err(ScriptPackageError::Import(ImportError::DuplicateField))
    ));
    // Literal-only importer remains strict; script path variants are not interpreted as resources.
    let mut path = doc(CLOCK, DATE);
    path["objects"][0]["text"]["script"] = json!({"path":"scripts/clock.js"});
    let b = archive(path.to_string().as_bytes());
    assert!(matches!(
        inspect(&pack(&b)),
        Err(ScriptPackageError::Import(ImportError::WrongType("script")))
    ));
    let b = archive(
        doc(
            "import 'scripts/other.js';export function update(v){return v;}",
            DATE,
        )
        .to_string()
        .as_bytes(),
    );
    let p = pack(&b);
    assert!(inspect(&p).is_ok());
    assert!(matches!(
        prepared(
            &p,
            "import 'scripts/other.js';export function update(v){return v;}",
            DATE,
            config(),
            &cancel
        ),
        Err(ScriptPackageError::Script(_))
    ));
}
#[test]
fn authored_clock_calendar_atomic_stream_midnight_timers_properties_and_replacement() {
    let b = archive(doc(CLOCK, DATE).to_string().as_bytes());
    let p = pack(&b);
    let cancel = AtomicBool::new(false);
    let mut s = session(prepared(&p, CLOCK, DATE, config(), &cancel).unwrap());
    let mut fonts = Glyphs::default();
    s.set_visible(true, sample(0)).unwrap();
    let old = s.permit().unwrap();
    let (_, t, r) = s
        .render_frame(&old, 1, sample(0), &[], &cancel, &mut fonts, 1)
        .unwrap();
    assert_eq!(t.running, Duration::ZERO);
    assert_eq!(r.guest_invocations, 6);
    assert_eq!(r.dispatch.active_timers, 2);
    assert_eq!(r.dispatch.committed_patches, 2);
    consume(&mut s, "23:59:58", "2026-12-26", true);
    s.set_visible(false, sample(0)).unwrap();
    assert!(matches!(s.acquire(), Err(StreamError::Hidden)));
    assert_eq!(fonts.0, ["23:59:58", "2026-12-26"]);
    s.set_visible(true, sample(4000)).unwrap();
    assert!(matches!(
        s.render_frame(&old, 2, sample(4000), &[], &cancel, &mut fonts, 1),
        Err(ScriptedStreamError::Stream(StreamError::StalePermit))
    ));
    let current = s.permit().unwrap();
    assert!(matches!(
        s.render_frame(&current, 1, sample(3999), &[], &cancel, &mut fonts, 1),
        Err(ScriptedStreamError::Script(SceneScriptError::InvalidClock))
    ));
    let (_, t, r) = s
        .render_frame(&current, 1, sample(4000), &[], &cancel, &mut fonts, 1)
        .unwrap();
    assert_eq!(t.running, Duration::ZERO);
    assert_eq!(r.guest_invocations, 2);
    assert_eq!(r.dispatch.timer_callbacks, 0);
    consume(&mut s, "00:00:02", "2026-12-27", true);
    let update = [HostEvent::Properties(vec![(
        "show".into(),
        UserValue::Bool(false),
    )])];
    let (_, _, r) = s
        .render_frame(&current, 2, sample(5000), &update, &cancel, &mut fonts, 1)
        .unwrap();
    assert_eq!(r.dispatch.timer_callbacks, 2);
    assert_eq!(r.guest_invocations, 6);
    assert_eq!(r.dispatch.active_timers, 0);
    consume(&mut s, "--:--:--", "----------", false);
    // Failed same-revision candidate leaves live source/permit untouched.
    let repl = "export function update(){return '1';}";
    let b2 = archive(doc(repl, repl).to_string().as_bytes());
    let p2 = pack(&b2);
    assert!(matches!(
        s.replace_scene(
            prepared(&p2, repl, repl, config(), &cancel).unwrap(),
            StreamSource { id: 1, revision: 1 }
        ),
        Err(ScriptedStreamError::Stream(StreamError::StaleSource))
    ));
    assert_eq!(s.permit().unwrap().generation(), current.generation());
    assert!(s.is_active());
    s.replace_scene(
        prepared(&p2, repl, repl, config(), &cancel).unwrap(),
        StreamSource { id: 1, revision: 2 },
    )
    .unwrap();
    assert!(matches!(
        s.render_frame(&current, 3, sample(6000), &[], &cancel, &mut fonts, 1),
        Err(ScriptedStreamError::Stream(StreamError::StalePermit))
    ));
    let new = s.permit().unwrap();
    let (_, _, r) = s
        .render_frame(&new, 1, sample(6000), &[], &cancel, &mut fonts, 1)
        .unwrap();
    assert_eq!(r.guest_invocations, 6);
    assert_eq!(r.dispatch.active_timers, 0);
    consume(&mut s, "1", "1", true);
    s.close().unwrap();
    assert!(!s.is_active());
}
#[test]
fn package_cross_binding_and_aggregate_callback_cap_fail_closed_before_presentation() {
    let good = "export function init(){return '1';}export function update(){return '2';}";
    let foreign =
        "export function update(){return {actions:[{kind:'text',layer:'1',value:'stolen'}]};}";
    let cancel = AtomicBool::new(false);
    for (second, limit) in [(foreign, 8), (good, 5)] {
        let bytes = archive(doc(good, second).to_string().as_bytes());
        let p = pack(&bytes);
        let mut cfg = config();
        cfg.runtime.callbacks_per_frame = limit;
        let mut s = session(prepared(&p, good, second, cfg, &cancel).unwrap());
        let mut fonts = Glyphs::default();
        s.set_visible(true, sample(0)).unwrap();
        let permit = s.permit().unwrap();
        assert!(
            s.render_frame(&permit, 1, sample(0), &[], &cancel, &mut fonts, 1)
                .is_err()
        );
        assert!(fonts.0.is_empty());
        assert!(!s.is_active());
        assert!(matches!(s.acquire(), Err(StreamError::Closed)));
    }
}
#[test]
fn authored_alpha_and_visibility_clock_floor_and_aggregate_timer_action_limits() {
    let first = "export function update(){return 'A';}";
    let alpha =
        "export function update(value){if(value!==1)throw Error('wrong alpha');return 0.5;}";
    let mut manifest = doc(first, alpha);
    manifest["objects"][1]["text"] = json!("D");
    manifest["objects"][1]["alpha"] = json!({"value":1,"script":alpha});
    let bytes = archive(manifest.to_string().as_bytes());
    let p = pack(&bytes);
    let plan = inspect(&p).unwrap();
    assert_eq!(plan.scripts()[1].target().property, PatchProperty::Opacity);
    let mut g = grants(&p, first, alpha);
    g[1].target.property = PatchProperty::Opacity;
    let cancel = AtomicBool::new(false);
    let mut s = session(
        plan.prepare(&g, properties(), sample(0), config(), &cancel)
            .unwrap(),
    );
    let mut fonts = Glyphs::default();
    s.set_visible(true, sample(100)).unwrap();
    assert!(matches!(
        s.set_visible(false, sample(99)),
        Err(ScriptedStreamError::Script(SceneScriptError::InvalidClock))
    ));
    assert!(s.is_active());
    let permit = s.permit().unwrap();
    let (_, _, r) = s
        .render_frame(&permit, 1, sample(100), &[], &cancel, &mut fonts, 1)
        .unwrap();
    assert_eq!(r.dispatch.committed_patches, 2);
    let lease = s.acquire().unwrap().unwrap();
    let mut pixels = expected("A", "D");
    pixels[43] = 34;
    assert_eq!(lease.pixels(), pixels);
    assert_eq!(
        s.observe(lease.acknowledge().unwrap()),
        ReceiptObservation::FirstPresented
    );
    manifest["objects"][1]["visible"] = json!(false);
    let b = archive(manifest.to_string().as_bytes());
    assert!(matches!(
        inspect(&pack(&b)),
        Err(ScriptPackageError::Import(ImportError::UnsupportedValue(
            "hidden script opacity"
        )))
    ));
    let timer = "export function init(){engine.setTimeout(()=>{},1000);}export function update(){return '1';}";
    let action = "export function init(){return '1';}";
    for (source, timers, actions) in [(timer, 1, 8), (action, 2, 1)] {
        let b = archive(doc(source, source).to_string().as_bytes());
        let p = pack(&b);
        let mut cfg = config();
        cfg.runtime.timers = timers;
        cfg.runtime.actions_per_frame = actions;
        let mut s = session(prepared(&p, source, source, cfg, &cancel).unwrap());
        let mut fonts = Glyphs::default();
        s.set_visible(true, sample(0)).unwrap();
        let permit = s.permit().unwrap();
        assert!(
            s.render_frame(&permit, 1, sample(0), &[], &cancel, &mut fonts, 1)
                .is_err()
        );
        assert!(fonts.0.is_empty());
        assert!(!s.is_active());
        assert!(matches!(s.acquire(), Err(StreamError::Closed)));
    }
    // A later malformed source is rejected before evaluating the earlier approved throwing source.
    let throws = "throw Error('must not evaluate before all sources pass preflight');";
    let nul = "export function update(){}\0";
    let b = archive(doc(throws, nul).to_string().as_bytes());
    let p = pack(&b);
    assert!(matches!(
        prepared(&p, throws, nul, config(), &cancel),
        Err(ScriptPackageError::Budget)
    ));
}

#[cfg(feature = "native-gpu")]
mod native_proof {
    use super::*;
    use std::{
        future::Future,
        pin::pin,
        sync::{Arc, mpsc},
        task::{Context, Poll, Wake, Waker},
        thread,
    };
    use wallpaper_surface_sdk::{
        ImageGrade,
        effects::{EffectExecutor, EffectPlan, Input, Node, Operation},
        native_gpu::{self, GpuBudget, GpuTextBudget, effects::GpuEffectBudget, wgpu},
    };
    struct ThreadWake(thread::Thread);
    impl Wake for ThreadWake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    pub(super) fn block_on<F: Future>(future: F) -> F::Output {
        let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
        let mut cx = Context::from_waker(&waker);
        let mut future = pin!(future);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(v) => return v,
                Poll::Pending => thread::park_timeout(Duration::from_millis(10)),
            }
        }
    }
    const ALPHA: &str = "export function update(){return new Date().getDate()===26?0.5:1;}";
    const MODEL: &[u8] = b"{\"material\":\"materials/original.json\"}";
    fn scene_archive(first: &str, second: &str) -> Vec<u8> {
        let mut d = doc(first, second);
        d["objects"][1]["alpha"] = json!({"value":1,"script":ALPHA});
        d["objects"].as_array_mut().unwrap().insert(0,json!({"id":9,"image":"models/original.json","origin":"0 2 0","alignment":"topleft","visible":true,"alpha":1,"color":"1 1 1"}));
        let d = d.to_string();
        let mut b = Vec::new();
        b.extend_from_slice(&8u32.to_le_bytes());
        b.extend_from_slice(b"PKGV0001");
        b.extend_from_slice(&2u32.to_le_bytes());
        for (name, offset, len) in [
            ("scene.json", 0, d.len()),
            ("models/original.json", d.len(), MODEL.len()),
        ] {
            b.extend_from_slice(&(name.len() as u32).to_le_bytes());
            b.extend_from_slice(name.as_bytes());
            b.extend_from_slice(&(offset as u32).to_le_bytes());
            b.extend_from_slice(&(len as u32).to_le_bytes());
        }
        b.extend_from_slice(d.as_bytes());
        b.extend_from_slice(MODEL);
        b
    }
    fn prepare(
        p: &Package<'_>,
        first: &str,
        second: &str,
        cancel: &AtomicBool,
    ) -> PreparedScriptScene {
        let plan = ScriptPackagePlan::inspect(
            p,
            JsonBudget {
                bytes: 16384,
                nodes: 256,
                depth: 16,
                string_bytes: 4096,
                layers: 4,
                grants: 6,
            },
            vec![FlatImageGrant {
                model: "models/original.json",
                model_bytes: p.asset("models/original.json").unwrap(),
                image: ImageResource {
                    id: 90,
                    extent: Extent::new(10, 2).unwrap(),
                    pixels: [10, 20, 30, 255].repeat(20),
                },
            }],
            &[FontGrant {
                reference: "Fixture",
                point_size: 1,
                font_id: 7,
                size_px: 1,
            }],
            vec![],
        )
        .unwrap();
        let m = p.asset("scene.json").unwrap();
        let grants = [
            (1, PatchProperty::Text, first),
            (2, PatchProperty::Text, second),
            (2, PatchProperty::Opacity, ALPHA),
        ]
        .map(|(layer, property, source)| ScriptGrant {
            manifest_path: "scene.json",
            manifest_bytes: m,
            target: PatchTarget { layer, property },
            source,
            seed: layer,
        });
        let mut cfg = config();
        cfg.max_scripts = 3;
        cfg.total_wasm_memory_bytes = 24 * 1024 * 1024;
        cfg.runtime.callbacks_per_frame = 12;
        cfg.runtime.actions_per_frame = 12;
        plan.prepare(&grants, properties(), sample(0), cfg, cancel)
            .unwrap()
    }
    fn effect() -> EffectPlan {
        EffectPlan::compile(
            &[
                Node {
                    id: 1,
                    operation: Operation::Grade {
                        input: Input::Source,
                        grade: ImageGrade::new(-12, 1000, 1000).unwrap(),
                    },
                },
                Node {
                    id: 2,
                    operation: Operation::Blur {
                        input: Input::Node(1),
                        radius: 1,
                    },
                },
            ],
            Input::Node(2),
            2,
        )
        .unwrap()
    }
    fn target_buffer(device: &wgpu::Device) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("test only authored native witness"),
            size: 512,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        })
    }
    fn copy(frame: &native_gpu::GpuFrame<'_>, buffer: &wgpu::Buffer) -> wgpu::CommandBuffer {
        let mut encoder = frame.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: frame.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(2),
                },
            },
            wgpu::Extent3d {
                width: 10,
                height: 2,
                depth_or_array_layers: 1,
            },
        );
        encoder.finish()
    }
    fn read_test_only(device: &wgpu::Device, buffer: &wgpu::Buffer) -> Vec<u8> {
        let slice = buffer.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
        let _ = device.poll(wgpu::Maintain::Wait);
        rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        let view = slice.get_mapped_range();
        let result = [&view[..40], &view[256..296]].concat();
        drop(view);
        buffer.unmap();
        result
    }
    #[test]
    #[ignore = "requires explicit physical native GPU probe"]
    fn actual_authored_native_scene_effect_midnight_direct_submission_and_revoke() {
        block_on(async {
            let cancel = AtomicBool::new(false);
            let bytes = scene_archive(CLOCK, DATE);
            let p = pack(&bytes);
            let mut cpu = session(prepare(&p, CLOCK, DATE, &cancel));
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
                "native authored package {:?} {:?} {}",
                info.backend, info.device_type, info.name
            );
            let (device, queue) = adapter
                .request_device(
                    &wgpu::DeviceDescriptor {
                        label: Some("authored native original headless"),
                        required_features: wgpu::Features::empty(),
                        required_limits: wgpu::Limits::default(),
                        memory_hints: Default::default(),
                    },
                    None,
                )
                .await
                .unwrap();
            let mut gpu = NativeScriptedSceneSession::new(
                prepare(&p, CLOCK, DATE, &cancel),
                StreamSource { id: 1, revision: 1 },
                StreamSize {
                    serial: 1,
                    extent: Extent::new(10, 2).unwrap(),
                },
                device.clone(),
                queue,
                NativeScriptedConfig {
                    stream: StreamBudget { frame_bytes: 80 },
                    renderer: GpuBudget {
                        slots: 2,
                        source_bytes: 2048,
                        work_bytes: 100000,
                        layers: 4,
                        pixel_blends: 80,
                    },
                    text: GpuTextBudget {
                        entries: 8,
                        coverage_bytes: 256,
                        key_bytes: 256,
                        frame_key_bytes: 64,
                    },
                    effect: Some(NativeScriptedEffect {
                        plan: effect(),
                        budget: GpuEffectBudget {
                            work_bytes: 100000,
                            passes: 2,
                            pixel_visits: 80,
                        },
                    }),
                },
            )
            .await
            .unwrap();
            let mut cpu_fonts = Glyphs::default();
            let mut gpu_fonts = Glyphs::default();
            let mut effect_cpu = EffectExecutor::default();
            let cpu_plan = effect();
            let extent = Extent::new(10, 2).unwrap();
            let read_buffer = target_buffer(&device);
            cpu.set_visible(true, sample(0)).unwrap();
            gpu.set_visible(true, sample(0)).unwrap();
            let old = gpu.permit().unwrap();
            let cp = cpu.permit().unwrap();
            let (_, ct, cr) = cpu
                .render_frame(&cp, 1, sample(0), &[], &cancel, &mut cpu_fonts, 1)
                .unwrap();
            let l = cpu.acquire().unwrap().unwrap();
            let expected = effect_cpu
                .run(&cpu_plan, extent, l.pixels(), 65536)
                .unwrap()
                .pixels
                .to_vec();
            cpu.observe(l.acknowledge().unwrap());
            let first = gpu
                .render_frame(
                    &old,
                    1,
                    sample(0),
                    &[],
                    &cancel,
                    &mut gpu_fonts,
                    1,
                    |frame, m| {
                        assert_eq!(m.source.revision, 1);
                        assert_eq!(m.id.sequence, 1);
                        Some(copy(frame, &read_buffer))
                    },
                )
                .await
                .unwrap();
            assert_eq!(first.timing, ct);
            assert_eq!(first.report, cr);
            assert_eq!(first.report.guest_invocations, 9);
            assert_eq!(read_test_only(&device, &read_buffer), expected);
            assert_eq!(
                gpu.observe(first.receipt.unwrap()),
                ReceiptObservation::FirstPresented
            );
            let uploads = gpu.renderer_stats();
            let effects = gpu.effect_stats().unwrap();
            assert_eq!(
                (
                    uploads.submitted_frames,
                    uploads.source_uploads,
                    uploads.glyph_uploads
                ),
                (1, 1, 2)
            );
            cpu.set_visible(false, sample(0)).unwrap();
            gpu.set_visible(false, sample(0)).unwrap();
            assert!(matches!(gpu.permit(), Err(StreamError::Hidden)));
            assert_eq!(gpu.renderer_stats(), uploads);
            assert_eq!(gpu.effect_stats(), Some(effects));
            cpu.set_visible(true, sample(4000)).unwrap();
            gpu.set_visible(true, sample(4000)).unwrap();
            assert!(matches!(
                gpu.render_frame(
                    &old,
                    2,
                    sample(4000),
                    &[],
                    &cancel,
                    &mut gpu_fonts,
                    1,
                    |_, _| panic!("stale native consumer")
                )
                .await,
                Err(NativeScriptedStreamError::Scripted(
                    ScriptedStreamError::Stream(StreamError::StalePermit)
                ))
            ));
            let cp = cpu.permit().unwrap();
            let gp = gpu.permit().unwrap();
            let (_, ct, cr) = cpu
                .render_frame(&cp, 1, sample(4000), &[], &cancel, &mut cpu_fonts, 1)
                .unwrap();
            let l = cpu.acquire().unwrap().unwrap();
            let after = effect_cpu
                .run(&cpu_plan, extent, l.pixels(), 65536)
                .unwrap()
                .pixels
                .to_vec();
            cpu.observe(l.acknowledge().unwrap());
            assert_ne!(after, expected);
            let second = gpu
                .render_frame(
                    &gp,
                    1,
                    sample(4000),
                    &[],
                    &cancel,
                    &mut gpu_fonts,
                    1,
                    |frame, m| {
                        assert_ne!(m.id.generation, old.generation());
                        Some(copy(frame, &read_buffer))
                    },
                )
                .await
                .unwrap();
            assert_eq!(second.timing, ct);
            assert_eq!(second.report, cr);
            assert_eq!(second.report.guest_invocations, 3);
            assert_eq!(second.report.dispatch.timer_callbacks, 0);
            assert_eq!(read_test_only(&device, &read_buffer), after);
            assert_eq!(gpu_fonts.0, cpu_fonts.0);
            assert_eq!(
                gpu_fonts.0,
                ["23:59:58", "2026-12-26", "00:00:02", "2026-12-27"]
            );
            let stats = gpu.renderer_stats();
            let e = gpu.effect_stats().unwrap();
            assert_eq!(
                (
                    stats.submitted_frames,
                    stats.source_uploads,
                    stats.uploaded_source_bytes,
                    stats.glyph_uploads,
                    stats.uploaded_glyph_bytes
                ),
                (2, 1, 80, 4, 36)
            );
            assert_eq!(
                (
                    e.frames,
                    e.passes,
                    e.blur_dispatches,
                    e.target_allocations,
                    e.blur_scratch_allocations
                ),
                (2, 4, 4, 2, 1)
            );
            println!(
                "2 exact visible frames, source uploads={} glyph uploads={} effect targets={} scratch={} hidden none",
                stats.source_uploads,
                stats.glyph_uploads,
                e.target_allocations,
                e.blur_scratch_allocations
            );
            // Replacement invalidates old receipt and source cache before the next GPU draw.
            let replacement = "export function update(){return '1';}";
            let bytes2 = scene_archive(replacement, replacement);
            let p2 = pack(&bytes2);
            assert!(
                gpu.replace_scene(
                    prepare(&p2, replacement, replacement, &cancel),
                    StreamSource { id: 1, revision: 1 }
                )
                .is_err()
            );
            assert_eq!(gpu.renderer_stats(), stats);
            gpu.replace_scene(
                prepare(&p2, replacement, replacement, &cancel),
                StreamSource { id: 1, revision: 2 },
            )
            .unwrap();
            assert_eq!(
                gpu.observe(second.receipt.unwrap()),
                ReceiptObservation::Stale
            );
            assert_eq!(gpu.renderer_stats().retained_source_bytes, 0);
            assert_eq!(gpu.renderer_stats().retained_glyph_entries, 0);
            let new = gpu.permit().unwrap();
            assert_ne!(new.generation(), gp.generation());
            let dropped = gpu
                .render_frame(
                    &new,
                    1,
                    sample(6000),
                    &[],
                    &cancel,
                    &mut gpu_fonts,
                    1,
                    |_, m| {
                        assert_eq!(m.source.revision, 2);
                        None
                    },
                )
                .await
                .unwrap();
            assert!(dropped.receipt.is_none());
            assert_eq!(gpu.renderer_stats().source_uploads, 2);
            assert!(gpu.is_active());
            assert!(matches!(
                gpu.render_frame(
                    &new,
                    1,
                    sample(6000),
                    &[],
                    &cancel,
                    &mut gpu_fonts,
                    1,
                    |_, _| panic!("duplicate native consumer")
                )
                .await,
                Err(NativeScriptedStreamError::Scripted(
                    ScriptedStreamError::Stream(StreamError::StaleSequence)
                ))
            ));
            // Host consumer panic is terminal, balances error scopes and revokes source.
            // Nested synchronous block_on is valid for this pinned native ready scope path.
            let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                block_on(gpu.render_frame(
                    &new,
                    2,
                    sample(7000),
                    &[],
                    &cancel,
                    &mut gpu_fonts,
                    1,
                    |_, _| panic!("expected host consumer unwind"),
                ))
            }));
            assert!(panic.is_err());
            assert!(!gpu.is_active());
            assert!(matches!(gpu.permit(), Err(StreamError::Closed)));
            assert_eq!(gpu.renderer_stats().retained_source_bytes, 0);
            assert_eq!(gpu.renderer_stats().retained_work_bytes, 0);
            assert_eq!(gpu.effect_stats().unwrap().retained_work_bytes, 0);
        });
    }
}

mod material_proof {
    use super::*;
    use wallpaper_surface_sdk::scene_json::flat_assets::{
        AssetBudget, AssetError, AssetStats, PlainShaderGrant, import_flat_package,
        scene_effects::{self, EffectBudget, EffectGrant, ImportStats, StaticEffect},
        scripted_assets::{ScriptedAssetError, inspect_scripted_material_package},
    };
    const MATERIAL: &str = "materials/transparent.json";
    const TEXTURE: &str = "materials/transparent.tex";
    const EFFECT: &str = "effects/original-opacity/effect.json";
    const MODEL: &[u8] = br#"{"material":"materials/transparent.json","autosize":true}"#;
    const MAT:&[u8]=br#"{"passes":[{"shader":"sdk.fixture.transparent","blending":"normal","textures":["materials/transparent.tex"],"combos":{},"constantshadervalues":{}}]}"#;
    const EFFECT_DOC: &[u8] = br#"{"fixture":"original reviewed source-local opacity"}"#;
    const ALPHA: &str = "export function update(){return new Date().getDate()===26?0.5:1;}";
    fn tex() -> Vec<u8> {
        let mut out = b"TEXV0005\0TEXI0001\0".to_vec();
        for w in [0u32, 1, 2, 1, 2, 1, 0] {
            out.extend_from_slice(&w.to_le_bytes());
        }
        out.extend_from_slice(b"TEXB0001\0");
        for w in [1u32, 1, 2, 1, 8] {
            out.extend_from_slice(&w.to_le_bytes());
        }
        out.extend_from_slice(&[200, 0, 0, 255, 0, 200, 0, 128]);
        out
    }
    fn manifest() -> serde_json::Value {
        let mut d = doc(CLOCK, DATE);
        d["general"]["orthogonalprojection"]["height"] = json!(6);
        d["objects"][0]["origin"] = json!("0 2 0");
        d["objects"][1]["origin"] = json!("0 1 0");
        let stack = json!([{"file":EFFECT,"id":1,"visible":true,"passes":[]}]);
        let a = json!({"id":9,"image":"models/transparent.json","alignment":"topleft","origin":"0 2 0","scale":"2 2 1","angles":"0 0 90","color":"0.5 1 1","visible":true,"alpha":1,"effects":stack.clone()});
        let b = json!({"id":10,"image":"models/transparent.json","alignment":"topleft","origin":"4 6 0","visible":true,"alpha":{"value":1,"script":ALPHA},"effects":stack});
        let objects = d["objects"].as_array_mut().unwrap();
        objects.insert(0, a);
        objects.insert(1, b);
        d
    }
    fn archive(doc: &serde_json::Value, material: &[u8], texture: &[u8]) -> Vec<u8> {
        let d = doc.to_string();
        let entries = [
            ("scene.json", d.as_bytes()),
            ("models/transparent.json", MODEL),
            (MATERIAL, material),
            (TEXTURE, texture),
            (EFFECT, EFFECT_DOC),
        ];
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
    fn scene_budget() -> JsonBudget {
        JsonBudget {
            bytes: 16384,
            nodes: 512,
            depth: 16,
            string_bytes: 4096,
            layers: 4,
            grants: 6,
        }
    }
    fn assets() -> AssetBudget {
        AssetBudget {
            document: scene_budget(),
            json_bytes: 4096,
            models: 1,
            materials: 1,
            textures: 1,
            rgba_bytes: 16,
        }
    }
    fn effects() -> EffectBudget {
        EffectBudget {
            instances: 2,
            grants: 1,
            working_bytes: 64,
        }
    }
    fn shader<'a>(p: &Package<'a>) -> PlainShaderGrant<'a> {
        PlainShaderGrant {
            material: MATERIAL,
            material_bytes: p.asset(MATERIAL).unwrap(),
            shader: "sdk.fixture.transparent",
        }
    }
    fn effect<'a>(p: &Package<'a>) -> EffectGrant<'a> {
        EffectGrant {
            file: EFFECT,
            file_bytes: p.asset(EFFECT).unwrap(),
            operation: StaticEffect::Opacity(128),
        }
    }
    fn fonts() -> [FontGrant<'static>; 1] {
        [FontGrant {
            reference: "Fixture",
            point_size: 1,
            font_id: 7,
            size_px: 1,
        }]
    }
    fn inspect<'a>(
        p: &Package<'a>,
    ) -> Result<(ScriptPackagePlan<'a>, AssetStats, ImportStats), ScriptedAssetError> {
        inspect_scripted_material_package(
            p,
            scene_budget(),
            assets(),
            effects(),
            &[shader(p)],
            &[effect(p)],
            &fonts(),
            vec![],
        )
    }
    fn prepared(p: &Package<'_>, cancel: &AtomicBool) -> PreparedScriptScene {
        let (plan, asset, eff) = inspect(p).unwrap();
        assert_eq!(
            (
                asset.model_documents,
                asset.model_reuses,
                asset.material_documents,
                asset.texture_decodes,
                asset.owned_rgba_bytes
            ),
            (1, 1, 1, 1, 8)
        );
        assert_eq!(
            (
                eff.instances,
                eff.stacks_rendered,
                eff.stacks_reused,
                eff.live_passes,
                eff.owned_effect_bytes
            ),
            (2, 1, 1, 1, 8)
        );
        assert_eq!(plan.scripts().len(), 3);
        assert!(std::ptr::eq(
            plan.manifest_bytes(),
            p.asset("scene.json").unwrap()
        ));
        let g = [
            (10, PatchProperty::Opacity, ALPHA),
            (1, PatchProperty::Text, CLOCK),
            (2, PatchProperty::Text, DATE),
        ]
        .map(|(layer, property, source)| ScriptGrant {
            manifest_path: "scene.json",
            manifest_bytes: p.asset("scene.json").unwrap(),
            target: PatchTarget { layer, property },
            source,
            seed: layer,
        });
        let mut cfg = config();
        cfg.max_scripts = 3;
        cfg.total_wasm_memory_bytes = 24 * 1024 * 1024;
        cfg.runtime.callbacks_per_frame = 12;
        cfg.runtime.actions_per_frame = 12;
        plan.prepare(&g, properties(), sample(0), cfg, cancel)
            .unwrap()
    }
    fn size() -> StreamSize {
        StreamSize {
            serial: 1,
            extent: Extent::new(10, 6).unwrap(),
        }
    }
    fn source() -> StreamSource {
        StreamSource { id: 1, revision: 1 }
    }
    fn cpu(p: PreparedScriptScene) -> ScriptedSceneSession {
        ScriptedSceneSession::new(
            p,
            source(),
            size(),
            StreamBudget { frame_bytes: 240 },
            PainterBudget {
                glyph_entries: 8,
                glyph_bytes: 128,
            },
        )
        .unwrap()
    }
    // Hand-computed nearest rotation/tint + baked alpha, plus literal glyph
    // coverage. This is separate from the SDK CPU and GPU render algorithms.
    fn oracle(after: bool) -> Vec<u8> {
        let mut out = vec![0; 240];
        for y in 0..4 {
            for x in 0..2 {
                let pos = (y * 10 + x) * 4;
                out[pos..pos + 4].copy_from_slice(if y < 2 {
                    &[0, 200, 0, 64]
                } else {
                    &[100, 0, 0, 128]
                });
            }
        }
        out[16..20].copy_from_slice(&[200, 0, 0, if after { 128 } else { 64 }]);
        out[20..24].copy_from_slice(&[0, 200, 0, if after { 64 } else { 32 }]);
        for (y, text) in [
            (4, if after { "00:00:02" } else { "23:59:58" }),
            (5, if after { "2026-12-27" } else { "2026-12-26" }),
        ] {
            for (x, c) in text.bytes().enumerate() {
                let pos = (y * 10 + x) * 4;
                out[pos..pos + 4].copy_from_slice(&[
                    if y == 4 { 255 } else { 0 },
                    if y == 5 { 255 } else { 0 },
                    0,
                    c,
                ]);
            }
        }
        out
    }
    #[test]
    fn actual_material_chain_transformed_shared_static_bake_and_authored_pixel_clock() {
        let bytes = archive(&manifest(), MAT, &tex());
        let p = pack(&bytes);
        let cancel = AtomicBool::new(false);
        let mut s = cpu(prepared(&p, &cancel));
        let mut glyphs = Glyphs::default();
        s.set_visible(true, sample(0)).unwrap();
        let old = s.permit().unwrap();
        let (_, _, r) = s
            .render_frame(&old, 1, sample(0), &[], &cancel, &mut glyphs, 1)
            .unwrap();
        assert_eq!(r.guest_invocations, 9);
        let l = s.acquire().unwrap().unwrap();
        assert_eq!(l.pixels(), oracle(false));
        assert_eq!(
            s.observe(l.acknowledge().unwrap()),
            ReceiptObservation::FirstPresented
        );
        s.set_visible(false, sample(0)).unwrap();
        assert!(matches!(s.acquire(), Err(StreamError::Hidden)));
        s.set_visible(true, sample(4000)).unwrap();
        assert!(matches!(
            s.render_frame(&old, 2, sample(4000), &[], &cancel, &mut glyphs, 1),
            Err(ScriptedStreamError::Stream(StreamError::StalePermit))
        ));
        let g = s.permit().unwrap();
        let (_, _, r) = s
            .render_frame(&g, 1, sample(4000), &[], &cancel, &mut glyphs, 1)
            .unwrap();
        assert_eq!(r.guest_invocations, 3);
        let l = s.acquire().unwrap().unwrap();
        assert_eq!(l.pixels(), oracle(true));
        assert_eq!(
            s.observe(l.acknowledge().unwrap()),
            ReceiptObservation::FirstPresented
        );
        assert_eq!(
            glyphs.0,
            ["23:59:58", "2026-12-26", "00:00:02", "2026-12-27"]
        );
    }
    #[test]
    fn exact_combined_grants_and_format_budget_fail_closed() {
        let bytes = archive(&manifest(), MAT, &tex());
        let p = pack(&bytes);
        let foreign_data = bytes.clone();
        let foreign = pack(&foreign_data);
        let inspect_with =
            |sb, ab, eb, shaders: &[PlainShaderGrant<'_>], eff: &[EffectGrant<'_>]| {
                inspect_scripted_material_package(&p, sb, ab, eb, shaders, eff, &fonts(), vec![])
            };
        assert!(matches!(
            inspect_with(
                scene_budget(),
                assets(),
                effects(),
                &[shader(&foreign)],
                &[effect(&p)]
            ),
            Err(ScriptedAssetError::Asset(AssetError::ForeignMaterialGrant))
        ));
        assert!(matches!(
            inspect_with(
                scene_budget(),
                assets(),
                effects(),
                &[shader(&p)],
                &[effect(&foreign)]
            ),
            Err(ScriptedAssetError::Effect(
                scene_effects::Error::ForeignGrant
            ))
        ));
        assert!(matches!(
            inspect_with(scene_budget(), assets(), effects(), &[], &[effect(&p)]),
            Err(ScriptedAssetError::Asset(AssetError::MissingShaderGrant))
        ));
        assert!(matches!(
            inspect_with(scene_budget(), assets(), effects(), &[shader(&p)], &[]),
            Err(ScriptedAssetError::Effect(
                scene_effects::Error::MissingGrant
            ))
        ));
        assert!(matches!(
            inspect_with(
                JsonBudget {
                    grants: 5,
                    ..scene_budget()
                },
                assets(),
                effects(),
                &[shader(&p)],
                &[effect(&p)]
            ),
            Err(ScriptedAssetError::Script(ScriptPackageError::Budget))
        ));
        assert!(matches!(
            inspect_with(
                scene_budget(),
                AssetBudget {
                    rgba_bytes: 15,
                    ..assets()
                },
                effects(),
                &[shader(&p)],
                &[effect(&p)]
            ),
            Err(ScriptedAssetError::Effect(scene_effects::Error::Budget))
        ));
        assert!(matches!(
            inspect_with(
                scene_budget(),
                assets(),
                EffectBudget {
                    working_bytes: 7,
                    ..effects()
                },
                &[shader(&p)],
                &[effect(&p)]
            ),
            Err(ScriptedAssetError::Effect(scene_effects::Error::Budget))
        ));
        // Both existing plain importer and dynamic/unsupported authored fields remain strict.
        assert!(
            import_flat_package(
                &p,
                scene_budget(),
                assets(),
                &[shader(&p)],
                &fonts(),
                vec![]
            )
            .is_err()
        );
        let mut d = manifest();
        d["objects"][0]["angles"] = json!("0 0 17");
        let b = archive(&d, MAT, &tex());
        assert!(matches!(
            inspect(&pack(&b)),
            Err(ScriptedAssetError::Asset(AssetError::SceneInput(
                ImportError::UnsupportedValue("angles")
            )))
        ));
        let mut d = manifest();
        d["objects"][1]["alpha"]["script"] = json!({"path":"scripts/other.js"});
        let b = archive(&d, MAT, &tex());
        assert!(matches!(
            inspect(&pack(&b)),
            Err(ScriptedAssetError::Script(ScriptPackageError::Import(
                ImportError::WrongType("script")
            )))
        ));
        let bad_mat = String::from_utf8(MAT.to_vec())
            .unwrap()
            .replace("sdk.fixture.transparent", "arbitrary.shader");
        let b = archive(&manifest(), bad_mat.as_bytes(), &tex());
        assert!(matches!(
            inspect(&pack(&b)),
            Err(ScriptedAssetError::Asset(AssetError::ShaderMismatch))
        ));
        let mut d = manifest();
        d["objects"][0]["effects"][0]["passes"] = json!([{}]);
        let b = archive(&d, MAT, &tex());
        assert!(matches!(
            inspect(&pack(&b)),
            Err(ScriptedAssetError::Effect(
                scene_effects::Error::SceneInput(ImportError::UnsupportedValue(
                    "effect pass overrides"
                ))
            ))
        ));
    }
    #[cfg(feature = "native-gpu")]
    #[test]
    #[ignore = "requires explicit physical native GPU probe"]
    fn actual_material_chain_native_gpu_exact_no_redecode_or_reupload() {
        use std::sync::mpsc;
        use wallpaper_surface_sdk::native_gpu::{self, GpuBudget, GpuTextBudget, wgpu};
        super::native_proof::block_on(async {
            let bytes = archive(&manifest(), MAT, &tex());
            let p = pack(&bytes);
            let cancel = AtomicBool::new(false);
            let mut cpu = cpu(prepared(&p, &cancel));
            let mut fonts = Glyphs::default();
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
                "native material package {:?} {:?} {}",
                info.backend, info.device_type, info.name
            );
            let (device, queue) = adapter
                .request_device(
                    &wgpu::DeviceDescriptor {
                        label: Some("original material script proof"),
                        required_features: wgpu::Features::empty(),
                        required_limits: wgpu::Limits::default(),
                        memory_hints: Default::default(),
                    },
                    None,
                )
                .await
                .unwrap();
            let mut gpu = NativeScriptedSceneSession::new(
                prepared(&p, &cancel),
                source(),
                size(),
                device.clone(),
                queue,
                NativeScriptedConfig {
                    stream: StreamBudget { frame_bytes: 240 },
                    renderer: GpuBudget {
                        slots: 2,
                        source_bytes: 256,
                        work_bytes: 100000,
                        layers: 4,
                        pixel_blends: 128,
                    },
                    text: GpuTextBudget {
                        entries: 8,
                        coverage_bytes: 128,
                        key_bytes: 256,
                        frame_key_bytes: 64,
                    },
                    effect: None,
                },
            )
            .await
            .unwrap();
            let mut gpu_fonts = Glyphs::default();
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("test only material witness"),
                size: 1536,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let copy = |frame: &native_gpu::GpuFrame<'_>| {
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
                            rows_per_image: Some(6),
                        },
                    },
                    wgpu::Extent3d {
                        width: 10,
                        height: 6,
                        depth_or_array_layers: 1,
                    },
                );
                enc.finish()
            };
            for (index, ms) in [0, 4000].into_iter().enumerate() {
                if index == 1 {
                    let stats = gpu.renderer_stats();
                    cpu.set_visible(false, sample(0)).unwrap();
                    gpu.set_visible(false, sample(0)).unwrap();
                    assert!(matches!(gpu.permit(), Err(StreamError::Hidden)));
                    assert_eq!(gpu.renderer_stats(), stats);
                }
                cpu.set_visible(true, sample(ms)).unwrap();
                gpu.set_visible(true, sample(ms)).unwrap();
                let cp = cpu.permit().unwrap();
                let gp = gpu.permit().unwrap();
                let (_, ct, cr) = cpu
                    .render_frame(&cp, 1, sample(ms), &[], &cancel, &mut fonts, 1)
                    .unwrap();
                let l = cpu.acquire().unwrap().unwrap();
                assert_eq!(l.pixels(), oracle(index == 1));
                let reference = l.pixels().to_vec();
                cpu.observe(l.acknowledge().unwrap());
                let outcome = gpu
                    .render_frame(
                        &gp,
                        1,
                        sample(ms),
                        &[],
                        &cancel,
                        &mut gpu_fonts,
                        1,
                        |frame, _| Some(copy(frame)),
                    )
                    .await
                    .unwrap();
                assert_eq!((outcome.timing, outcome.report), (ct, cr));
                assert_eq!(
                    gpu.observe(outcome.receipt.unwrap()),
                    ReceiptObservation::FirstPresented
                );
                let slice = buffer.slice(..);
                let (tx, rx) = mpsc::channel();
                slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
                let _ = device.poll(wgpu::Maintain::Wait);
                rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
                let view = slice.get_mapped_range();
                let actual: Vec<_> = (0..6)
                    .flat_map(|y| view[y * 256..y * 256 + 40].iter().copied())
                    .collect();
                assert_eq!(actual, reference);
                drop(view);
                buffer.unmap();
            }
            assert_eq!(gpu_fonts.0, fonts.0);
            let stats = gpu.renderer_stats();
            assert_eq!(
                (
                    stats.submitted_frames,
                    stats.source_uploads,
                    stats.uploaded_source_bytes,
                    stats.glyph_uploads,
                    stats.uploaded_glyph_bytes
                ),
                (2, 1, 8, 4, 36)
            );
            assert!(gpu.effect_stats().is_none());
            println!(
                "native material exact 2 frames, one shared baked resource upload 8B, 4 glyph uploads 36B, no hidden draws"
            );
            gpu.close().unwrap();
            assert_eq!(gpu.renderer_stats().retained_source_bytes, 0);
        });
    }
}
