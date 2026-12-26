#![cfg(all(feature = "scene-script", not(target_arch = "wasm32")))]
use std::{collections::BTreeMap, sync::atomic::AtomicBool, time::Duration};
use wallpaper_surface_sdk::{Extent, dynamics::*, runtime::*, scene::*, scene_script::*};
fn extent() -> Extent {
    Extent::new(1, 1).unwrap()
}
fn clock(utc: i64, mono: u64, east: i16) -> ClockInput {
    ClockInput {
        utc_millis: utc,
        offset_minutes: east,
        monotonic: Duration::from_millis(mono),
    }
}
fn runtime_budget() -> RuntimeBudget {
    RuntimeBudget {
        properties: 4,
        key_bytes: 64,
        text_bytes: 512,
        host_events: 5,
        audio_bands: 64,
        timers: 4,
        callbacks_per_frame: 10,
        actions_per_frame: 10,
    }
}
fn config() -> SceneScriptConfig {
    SceneScriptConfig {
        runtime: runtime_budget(),
        sandbox: SceneScriptBudget {
            wasm_memory_bytes: 8 * 1024 * 1024,
            heap_bytes: 4 * 1024 * 1024,
            stack_bytes: 256 * 1024,
            input_bytes: 32 * 1024,
            output_bytes: 32 * 1024,
            fuel: 100_000_000,
            timeout: Duration::from_secs(2),
        },
        binding: Some(target()),
        seed: 17,
    }
}
fn target() -> PatchTarget {
    PatchTarget {
        layer: 1,
        property: PatchProperty::Text,
    }
}
fn scene() -> Scene {
    Scene::new(
        Manifest {
            version: VERSION,
            extent: extent(),
            layers: vec![
                Layer {
                    id: 1,
                    x: 0,
                    y: 0,
                    opacity: 255,
                    content: Content::Text {
                        font: 1,
                        size_px: 1,
                        color: [255, 0, 0, 255],
                        text: "initial".into(),
                    },
                },
                Layer {
                    id: 2,
                    x: 1,
                    y: 0,
                    opacity: 255,
                    content: Content::Text {
                        font: 1,
                        size_px: 1,
                        color: [0, 0, 255, 255],
                        text: "untouched".into(),
                    },
                },
            ],
            bindings: vec![],
        },
        vec![],
    )
    .unwrap()
}
fn text(scene: &Scene) -> String {
    for item in scene.render_plan().unwrap().items() {
        if let RenderItem::Text(layer) = item
            && layer.id == 1
            && let Content::Text { text, .. } = &layer.content
        {
            return text.clone();
        }
    }
    panic!("text missing")
}
#[derive(Default)]
struct Glyphs(Vec<String>);
impl TextRasterizer for Glyphs {
    fn rasterize(
        &mut self,
        _font: u64,
        _size_px: u32,
        text: &str,
    ) -> Result<Option<TextMask>, SceneError> {
        self.0.push(text.into());
        let alpha = text.bytes().fold(0u8, |a, b| a.wrapping_add(b));
        Ok(Some(TextMask {
            extent: extent(),
            coverage: vec![alpha],
        }))
    }
}
#[test]
fn actual_scene_script_updates_clock_pixels_persistent_state_properties_and_timers() {
    let mut scene = scene();
    let grant = scene.grant_patches(&[target()], 512).unwrap();
    let witness = grant.clone();
    let cancel = AtomicBool::new(false);
    let source = r#"
 let tag='?';let calls=0;let hits=0;let skipped='0';
 export function init(value){if(value!=='initial')throw new Error('value');return {actions:[{kind:'schedule',id:'5',delay_ms:'1000',repeat_ms:'1000'}]};}
 export function applyUserProperties(props){if(tag==='?'){if(props.tint.x!==1||props.tint.y!==0||props.tint.z!==0)throw new Error('initial vec3');}else if(Object.hasOwn(props,'tint'))throw new Error('unchanged key');tag=props.label;}
 export function onTimer(timer){if(timer.id!=='5')throw new Error('timer'); hits++;skipped=timer.skipped;}
 export function update(value){calls++;return [tag,calls,hits,skipped,Date.now(),new Date().getTimezoneOffset()].join('|');}
 "#;
    let mut session = SceneScriptSession::new(
        &scene,
        grant,
        BTreeMap::from([
            ("label".into(), UserValue::Text("A".into())),
            ("tint".into(), UserValue::Vec3([1.0, 0.0, 0.0])),
        ]),
        source,
        clock(1000, 0, 120),
        config(),
        &cancel,
    )
    .unwrap();
    let (_, first) = session
        .advance(&mut scene, clock(1000, 0, 120), Tick::Frame, &[], &cancel)
        .unwrap();
    assert_eq!(first.callbacks, 3);
    assert_eq!(first.active_timers, 1);
    assert_eq!(first.committed_patches, 1);
    let expected = "A|1|0|0|1000|-120";
    assert_eq!(text(&scene), expected);
    let mut glyphs = Glyphs::default();
    let frame = scene.render(&mut glyphs).unwrap();
    let alpha = expected.bytes().fold(0u8, |a, b| a.wrapping_add(b));
    assert_eq!(frame.pixels, [255, 0, 0, alpha]);
    let (_, second) = session
        .advance(
            &mut scene,
            clock(2000, 1000, 120),
            Tick::Frame,
            &[HostEvent::Properties(vec![(
                "label".into(),
                UserValue::Text("B".into()),
            )])],
            &cancel,
        )
        .unwrap();
    assert_eq!(second.timer_callbacks, 1);
    assert_eq!(text(&scene), "B|2|1|0|2000|-120");
    let (_, paused) = session
        .advance(
            &mut scene,
            clock(2500, 1500, 120),
            Tick::Pause,
            &[],
            &cancel,
        )
        .unwrap();
    assert!(paused.paused);
    assert_eq!(paused.callbacks, 0);
    assert_eq!(text(&scene), "B|2|1|0|2000|-120");
    let (time, resume) = session
        .advance(
            &mut scene,
            clock(6000, 5000, 180),
            Tick::Resume,
            &[],
            &cancel,
        )
        .unwrap();
    assert_eq!(time.running, Duration::from_millis(1500));
    assert_eq!(resume.timer_callbacks, 0);
    assert_eq!(text(&scene), "B|3|1|0|6000|-180");
    let (_, late) = session
        .advance(
            &mut scene,
            clock(9000, 8000, 180),
            Tick::Frame,
            &[],
            &cancel,
        )
        .unwrap();
    assert_eq!(late.timer_callbacks, 1);
    assert_eq!(late.skipped_intervals, 2);
    assert_eq!(text(&scene), "B|4|2|2|9000|-180");
    witness.revoke();
    assert!(matches!(
        session.advance(
            &mut scene,
            clock(10000, 9000, 180),
            Tick::Frame,
            &[],
            &cancel
        ),
        Err(SceneScriptError::Closed)
    ));
    assert!(!session.is_active());
}
#[test]
fn actual_scene_script_failure_and_foreign_action_revoke_without_partial_patches() {
    let cancel = AtomicBool::new(false);
    for source in [
        r#"export function update(){return {actions:[{kind:'text',layer:'1',value:'changed'},{kind:'text',layer:'2',value:'forbidden'}]};}"#,
        r#"export function update(){throw new Error('bad');}"#,
        r#"export function init(){return 'staged';} export function update(){while(true){} }"#,
        r#"export function update(){return {actions:[{kind:'text',layer:'1',value:'changed',unknown:true}]};}"#,
    ] {
        let mut scene = scene();
        let grant = scene.grant_patches(&[target()], 512).unwrap();
        let witness = grant.clone();
        let mut session = SceneScriptSession::new(
            &scene,
            grant,
            BTreeMap::new(),
            source,
            clock(1000, 0, 0),
            config(),
            &cancel,
        )
        .unwrap();
        assert!(
            session
                .advance(&mut scene, clock(1000, 0, 0), Tick::Frame, &[], &cancel)
                .is_err()
        );
        assert_eq!(text(&scene), "initial");
        assert!(!session.is_active() && !witness.is_active());
        assert!(matches!(
            session.advance(&mut scene, clock(2000, 1000, 0), Tick::Frame, &[], &cancel),
            Err(SceneScriptError::Closed)
        ));
    }
}

#[test]
fn actual_engine_timers_zero_delay_cancel_closure_slot_reuse_and_callback_only() {
    let mut scene = scene();
    let grant = scene.grant_patches(&[target()], 512).unwrap();
    let cancel = AtomicBool::new(false);
    let source = r#"
    let one=0,next=0,repeats=0;let onceCancel,repeatingCancel;
    export function init(value){
      if(engine.setInterval(()=>{throw Error('invalid interval');},0)!==null)throw Error('invalid interval accepted');
      const stopped=engine.setTimeout(()=>{throw Error('cancel failed');});
      stopped();stopped();
      onceCancel=engine.setTimeout(()=>{
        one++;
        onceCancel();
        engine.setTimeout(()=>{next++;});
        onceCancel();
        return {actions:[{kind:'text',layer:'99',value:'ignored timer return'}]};
      });
      repeatingCancel=engine.setInterval(()=>{repeats++;repeatingCancel();repeatingCancel();},1000);
    }
    export function onTimer(){throw Error('engine ID leaked to extension');}
    export function update(value){return [one,next,repeats,engine.runtime,engine.frametime].join('|');}
    "#;
    let mut cfg = config();
    cfg.runtime.timers = 2;
    let mut s = SceneScriptSession::new(
        &scene,
        grant,
        BTreeMap::new(),
        source,
        clock(1000, 0, 0),
        cfg,
        &cancel,
    )
    .unwrap();
    let (_, r) = s
        .advance(&mut scene, clock(1000, 0, 0), Tick::Frame, &[], &cancel)
        .unwrap();
    assert_eq!(r.active_timers, 2);
    assert_eq!(r.timer_callbacks, 0);
    assert_eq!(text(&scene), "0|0|0|0|0");
    let (_, r) = s
        .advance(&mut scene, clock(1000, 0, 0), Tick::Frame, &[], &cancel)
        .unwrap();
    assert_eq!(r.timer_callbacks, 1);
    assert_eq!(r.active_timers, 2);
    assert_eq!(text(&scene), "1|0|0|0|0");
    let (_, r) = s
        .advance(&mut scene, clock(1000, 0, 0), Tick::Frame, &[], &cancel)
        .unwrap();
    assert_eq!(r.timer_callbacks, 1);
    assert_eq!(r.active_timers, 1);
    assert_eq!(text(&scene), "1|1|0|0|0");
    let (_, r) = s
        .advance(&mut scene, clock(2000, 1000, 0), Tick::Frame, &[], &cancel)
        .unwrap();
    assert_eq!(r.timer_callbacks, 1);
    assert_eq!(r.active_timers, 0);
    assert_eq!(text(&scene), "1|1|1|1|1");
    let (_, r) = s
        .advance(&mut scene, clock(3000, 2000, 0), Tick::Frame, &[], &cancel)
        .unwrap();
    assert_eq!(r.timer_callbacks, 0);
    assert_eq!(text(&scene), "1|1|1|2|1");
    // Active runtime wraps after five days; frame delta remains the actual interval.
    s.advance(
        &mut scene,
        clock(432002000, 432001000, 0),
        Tick::Frame,
        &[],
        &cancel,
    )
    .unwrap();
    assert_eq!(text(&scene), "1|1|1|1|431999");
}
#[test]
fn actual_engine_timer_budget_caught_exception_still_revokes_and_no_partial_patch() {
    let cancel = AtomicBool::new(false);
    for (limit, actions, source) in [
        (
            0,
            10,
            "export function init(){try{engine.setTimeout(()=>{},0)}catch(e){} return 'not committed';}",
        ),
        (
            2,
            1,
            "export function init(){try{const c=engine.setTimeout(()=>{},0);c()}catch(e){} return 'not committed';}",
        ),
        (
            2,
            10,
            "export function init(){return {actions:[{kind:'schedule',id:'9223372036854775808',delay_ms:'0'}]};}",
        ),
    ] {
        let mut scene = scene();
        let grant = scene.grant_patches(&[target()], 512).unwrap();
        let witness = grant.clone();
        let mut cfg = config();
        cfg.runtime.timers = limit;
        cfg.runtime.actions_per_frame = actions;
        let mut s = SceneScriptSession::new(
            &scene,
            grant,
            BTreeMap::new(),
            source,
            clock(1000, 0, 0),
            cfg,
            &cancel,
        )
        .unwrap();
        assert!(
            s.advance(&mut scene, clock(1000, 0, 0), Tick::Frame, &[], &cancel)
                .is_err()
        );
        assert!(!witness.is_active() && !s.is_active());
        assert_eq!(text(&scene), "initial");
    }
}

mod scene_script_fixture;
#[test]
fn actual_clock_calendar_moscow_midnight_hidden_first_visible_frame() {
    let mut fixture = scene_script_fixture::MidnightFixture::new();
    let before = fixture.first();
    fixture.hide();
    let after = fixture.reveal();
    assert_ne!(before, after);
    // First digit changed from 2 to 0: at x=0,y=1 only the latter is inked.
    assert_eq!(&before[40 * 4..40 * 4 + 4], &[0, 0, 0, 0]);
    assert_eq!(&after[40 * 4..40 * 4 + 4], &[200, 30, 10, 255]);
}
