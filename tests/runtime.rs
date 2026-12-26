use std::{collections::BTreeMap, time::Duration};
use wallpaper_surface_sdk::{Completion, Extent, Surface, dynamics::*, runtime::*, scene::*};

fn extent() -> Extent {
    Extent::new(4, 2).unwrap()
}
fn scene(bindings: Vec<Binding>) -> Scene {
    Scene::new(
        Manifest {
            version: VERSION,
            extent: extent(),
            layers: vec![Layer {
                id: 1,
                x: 0,
                y: 0,
                opacity: 255,
                content: Content::Text {
                    font: 4,
                    size_px: 1,
                    color: [255, 0, 0, 255],
                    text: "0".into(),
                },
            }],
            bindings,
        },
        vec![],
    )
    .unwrap()
}
fn text_target() -> PatchTarget {
    PatchTarget {
        layer: 1,
        property: PatchProperty::Text,
    }
}
fn opacity_target() -> PatchTarget {
    PatchTarget {
        layer: 1,
        property: PatchProperty::Opacity,
    }
}
fn text(value: &str) -> LayerPatch {
    LayerPatch::Text {
        layer: 1,
        value: value.into(),
    }
}
fn budget() -> RuntimeBudget {
    RuntimeBudget {
        properties: 4,
        key_bytes: 64,
        text_bytes: 64,
        host_events: 8,
        audio_bands: 64,
        timers: 4,
        callbacks_per_frame: 16,
        actions_per_frame: 16,
    }
}
fn sample(utc: i64, ms: u64) -> ClockInput {
    ClockInput {
        utc_millis: utc,
        offset_minutes: 0,
        monotonic: Duration::from_millis(ms),
    }
}
struct Glyph;
impl TextRasterizer for Glyph {
    fn rasterize(
        &mut self,
        font: u64,
        px: u32,
        text: &str,
    ) -> Result<Option<TextMask>, SceneError> {
        assert_eq!((font, px), (4, 1));
        let coverage = match text {
            "0" => vec![255, 255, 255],
            "1" => vec![0, 255, 0],
            "2" => vec![255, 0, 255],
            _ => return Err(SceneError::RasterFailure),
        };
        Ok(Some(TextMask {
            extent: Extent::new(3, 1).unwrap(),
            coverage,
        }))
    }
}
#[derive(Default)]
struct ClockAdapter {
    events: Vec<String>,
    timers: Vec<(u64, u128)>,
    snapshots: Vec<(f64, f64)>,
}
impl RuntimeAdapter for ClockAdapter {
    fn handle(&mut self, s: Snapshot<'_>, event: Event<'_>) -> Result<Actions, RuntimeError> {
        let mut a = Actions::default();
        match event {
            Event::Init => {
                self.events.push("init".into());
                a.timers.push(TimerCommand::Schedule {
                    id: 1,
                    delay: Duration::ZERO,
                    repeat: Some(Duration::from_secs(1)),
                });
            }
            Event::InitialProperties => {
                self.events.push("properties".into());
                assert_eq!(s.properties["clock"], UserValue::Bool(true));
            }
            Event::Input(input) => {
                self.events.push(
                    match input {
                        HostEvent::Properties(_) => "changed",
                        HostEvent::Resize { .. } => "resize",
                        HostEvent::Pointer { .. } => "cursor",
                        HostEvent::Audio { .. } => "audio",
                        HostEvent::Media { .. } => "media",
                    }
                    .into(),
                );
            }
            Event::Timer { id, skipped } => {
                self.events.push("timer".into());
                self.timers.push((id, skipped));
            }
            Event::Update => {
                self.events.push("update".into());
                self.snapshots.push((s.runtime(), s.time_of_day()));
                if s.properties["clock"] == UserValue::Bool(true) {
                    a.patches.push(text(&s.timing.civil.second.to_string()));
                }
            }
        }
        Ok(a)
    }
}
#[test]
fn initialized_timer_update_clock_and_host_events_reach_actual_pixels() {
    let mut scene = scene(vec![]);
    let grant = scene.grant_patches(&[text_target()], 64).unwrap();
    let mut runtime = RuntimeSession::new(
        grant,
        budget(),
        BTreeMap::from([("clock".into(), UserValue::Bool(true))]),
    )
    .unwrap();
    let mut adapter = ClockAdapter::default();
    let timing = scene.tick(sample(0, 0), Tick::Frame).unwrap();
    let report = runtime
        .advance(&mut scene, timing, &[], &mut adapter)
        .unwrap();
    assert_eq!(adapter.events, ["init", "properties", "update"]);
    assert_eq!(
        report.timer_callbacks, 0,
        "new zero-delay callback next frame"
    );
    assert_eq!(
        scene.render(&mut Glyph).unwrap().pixels[..4],
        [255, 0, 0, 255]
    );
    let timing = scene.tick(sample(1000, 1000), Tick::Frame).unwrap();
    let events = [
        HostEvent::Resize {
            width: 4,
            height: 2,
        },
        HostEvent::Pointer {
            kind: PointerKind::Click,
            u: 0.25,
            v: 0.5,
        },
        HostEvent::Audio {
            left: vec![0.1; 16],
            right: vec![0.2; 16],
        },
        HostEvent::Media {
            title: "synthetic track metadata".into(),
            playing: true,
        },
    ];
    let report = runtime
        .advance(&mut scene, timing, &events, &mut adapter)
        .unwrap();
    assert_eq!(
        &adapter.events[3..],
        ["resize", "cursor", "audio", "media", "timer", "update"]
    );
    assert_eq!(adapter.timers, [(1, 1)]);
    assert_eq!(report.skipped_intervals, 1);
    let frame = scene.render(&mut Glyph).unwrap();
    assert_eq!(&frame.pixels[..8], &[0, 0, 0, 0, 255, 0, 0, 255]);
    let surface = Surface::new(frame.extent);
    let generation = surface.generation().unwrap();
    surface.publish(&generation, &frame.pixels).unwrap();
    assert_eq!(
        surface.acquire().unwrap().unwrap().acknowledge().unwrap(),
        Completion::Presented
    );
    let timing = scene.tick(sample(2000, 2000), Tick::Pause).unwrap();
    assert!(
        runtime
            .advance(&mut scene, timing, &[], &mut adapter)
            .unwrap()
            .paused
    );
    let timing = scene.tick(sample(2000, 100_000), Tick::Resume).unwrap();
    let event = HostEvent::Properties(vec![("clock".into(), UserValue::Bool(false))]);
    runtime
        .advance(&mut scene, timing, &[event], &mut adapter)
        .unwrap();
    assert_eq!(
        adapter.timers,
        [(1, 1), (1, 0)],
        "active timer did not catch up through pause"
    );
    assert_eq!(
        scene.render(&mut Glyph).unwrap().pixels,
        frame.pixels,
        "disabled clock preserved last value"
    );
    assert_eq!(adapter.snapshots.last().unwrap().0, 2.0);
}
struct TimerAdapter {
    timers: Vec<(u64, u128)>,
    updates: usize,
}
impl RuntimeAdapter for TimerAdapter {
    fn handle(&mut self, _: Snapshot<'_>, event: Event<'_>) -> Result<Actions, RuntimeError> {
        let mut a = Actions::default();
        match event {
            Event::Init => {
                a.timers.extend([
                    TimerCommand::Schedule {
                        id: 1,
                        delay: Duration::from_secs(1),
                        repeat: Some(Duration::from_secs(1)),
                    },
                    TimerCommand::Schedule {
                        id: 2,
                        delay: Duration::from_secs(1),
                        repeat: None,
                    },
                ]);
            }
            Event::Timer { id, skipped } => {
                self.timers.push((id, skipped));
                if id == 1 {
                    a.timers.extend([
                        TimerCommand::Cancel { id: 2 },
                        TimerCommand::Schedule {
                            id: 2,
                            delay: Duration::ZERO,
                            repeat: None,
                        },
                    ]);
                    a.timers.push(TimerCommand::Cancel { id: 1 });
                }
            }
            Event::Update => self.updates += 1,
            _ => {}
        }
        Ok(a)
    }
}
#[test]
fn due_order_cancel_replacement_new_callbacks_next_frame_and_wrapped_runtime() {
    let mut scene = scene(vec![]);
    let grant = scene.grant_patches(&[text_target()], 64).unwrap();
    let mut runtime = RuntimeSession::new(grant, budget(), BTreeMap::new()).unwrap();
    let mut adapter = TimerAdapter {
        timers: vec![],
        updates: 0,
    };
    let t = scene.tick(sample(0, 0), Tick::Frame).unwrap();
    runtime.advance(&mut scene, t, &[], &mut adapter).unwrap();
    let t = scene.tick(sample(0, 5000), Tick::Frame).unwrap();
    let r = runtime.advance(&mut scene, t, &[], &mut adapter).unwrap();
    assert_eq!(adapter.timers, [(1, 4)]);
    assert_eq!(r.active_timers, 1);
    // Timer 2's old callback was cancelled/replaced even though in due snapshot.
    let t = scene.tick(sample(0, 5000), Tick::Frame).unwrap();
    runtime.advance(&mut scene, t, &[], &mut adapter).unwrap();
    assert_eq!(adapter.timers, [(1, 4), (2, 0)]);
    let t = scene.tick(sample(0, 432_001_000), Tick::Frame).unwrap();
    assert_eq!(
        Snapshot {
            timing: t,
            properties: &BTreeMap::new()
        }
        .runtime(),
        1.0
    );
    runtime.advance(&mut scene, t, &[], &mut adapter).unwrap();
    assert_eq!(adapter.updates, 4);
}
#[test]
fn exclusive_patch_grants_revoke_foreign_invalid_and_dynamic_conflicts() {
    let mut first = scene(vec![]);
    let grant = first.grant_patches(&[text_target()], 1).unwrap();
    assert!(matches!(
        first.grant_patches(&[text_target()], 64),
        Err(SceneError::PatchDenied)
    ));
    assert_eq!(
        first.apply_patches(&grant, &[text("12")]),
        Err(SceneError::InvalidPatch)
    );
    assert_eq!(
        first.apply_patches(
            &grant,
            &[LayerPatch::Numeric {
                layer: 1,
                field: NumericField::Opacity,
                value: 1.
            }]
        ),
        Err(SceneError::PatchDenied)
    );
    assert_eq!(
        first.apply_patches(&grant, &[text("1"), text("2")]),
        Err(SceneError::PatchDenied)
    );
    assert_eq!(
        first.render(&mut Glyph).unwrap().pixels[..4],
        [255, 0, 0, 255]
    );
    let mut second = scene(vec![]);
    assert_eq!(
        second.apply_patches(&grant, &[text("1")]),
        Err(SceneError::PatchDenied)
    );
    grant.revoke();
    assert_eq!(
        first.apply_patches(&grant, &[text("1")]),
        Err(SceneError::PatchDenied)
    );
    let replacement = first
        .grant_patches(&[text_target(), opacity_target()], 64)
        .unwrap();
    first.apply_patches(&replacement, &[text("1")]).unwrap();
    assert_eq!(first.render(&mut Glyph).unwrap().pixels[..4], [0, 0, 0, 0]);
    let mut dynamic = scene(vec![Binding::Text {
        layer: 1,
        format: TextFormat::IsoDate,
    }]);
    assert!(matches!(
        dynamic.grant_patches(&[text_target()], 64),
        Err(SceneError::PatchDenied)
    ));
    let alpha = dynamic.grant_patches(&[opacity_target()], 64).unwrap();
    assert_eq!(
        dynamic.apply_patches(
            &alpha,
            &[LayerPatch::Numeric {
                layer: 1,
                field: NumericField::Opacity,
                value: f64::NAN
            }]
        ),
        Err(SceneError::InvalidPatch)
    );
    first.close();
    assert_eq!(
        first.apply_patches(&replacement, &[text("2")]),
        Err(SceneError::Closed)
    );
}
struct Failing {
    panic: bool,
}
impl RuntimeAdapter for Failing {
    fn handle(&mut self, _: Snapshot<'_>, event: Event<'_>) -> Result<Actions, RuntimeError> {
        match event {
            Event::Init => Ok(Actions {
                patches: vec![text("1")],
                timers: vec![],
            }),
            Event::Update if self.panic => panic!("trusted fixture backend panicked"),
            Event::Update => Err(RuntimeError::Adapter),
            _ => Ok(Actions::default()),
        }
    }
}
#[test]
fn adapter_failure_or_unwind_revokes_grant_and_never_exposes_partial_batch() {
    for panic in [false, true] {
        let mut scene = scene(vec![]);
        let grant = scene.grant_patches(&[text_target()], 64).unwrap();
        let copy = grant.clone();
        let mut runtime = RuntimeSession::new(grant, budget(), BTreeMap::new()).unwrap();
        let timing = scene.tick(sample(0, 0), Tick::Frame).unwrap();
        let mut adapter = Failing { panic };
        assert_eq!(
            runtime.advance(&mut scene, timing, &[], &mut adapter),
            Err(if panic {
                RuntimeError::AdapterPanicked
            } else {
                RuntimeError::Adapter
            })
        );
        assert_eq!(
            scene.render(&mut Glyph).unwrap().pixels[..4],
            [255, 0, 0, 255],
            "init patch not committed"
        );
        assert!(!copy.is_active());
        assert_eq!(
            runtime.advance(&mut scene, timing, &[], &mut adapter),
            Err(RuntimeError::Closed)
        );
        assert_eq!(
            scene.apply_patches(&copy, &[text("2")]),
            Err(SceneError::PatchDenied)
        );
        assert!(scene.grant_patches(&[text_target()], 64).is_ok());
    }
}
#[test]
fn action_input_timer_and_property_grants_fail_explicitly() {
    let mut scene = scene(vec![]);
    let grant = scene.grant_patches(&[text_target()], 64).unwrap();
    let mut adapter = TimerAdapter {
        timers: vec![],
        updates: 0,
    };
    let limits = RuntimeBudget {
        timers: 1,
        ..budget()
    };
    let mut session = RuntimeSession::new(grant, limits, BTreeMap::new()).unwrap();
    let t = scene.tick(sample(0, 0), Tick::Frame).unwrap();
    assert_eq!(
        session.advance(&mut scene, t, &[], &mut adapter),
        Err(RuntimeError::Budget)
    );
    let grant = scene.grant_patches(&[text_target()], 64).unwrap();
    let mut session = RuntimeSession::new(grant, budget(), BTreeMap::new()).unwrap();
    let events = [HostEvent::Audio {
        left: vec![f32::NAN; 16],
        right: vec![0.; 16],
    }];
    assert_eq!(
        session.advance(&mut scene, t, &events, &mut adapter),
        Err(RuntimeError::InvalidInput)
    );
    let grant = scene.grant_patches(&[text_target()], 64).unwrap();
    let mut session = RuntimeSession::new(
        grant,
        budget(),
        BTreeMap::from([("clock".into(), UserValue::Bool(true))]),
    )
    .unwrap();
    let events = [HostEvent::Properties(vec![(
        "clock".into(),
        UserValue::Text("bad".into()),
    )])];
    assert_eq!(
        session.advance(&mut scene, t, &events, &mut adapter),
        Err(RuntimeError::InvalidProperty)
    );
}

#[test]
fn closing_or_dropping_scene_retires_grants_and_single_session_claim() {
    let mut scene = scene(vec![]);
    let grant = scene.grant_patches(&[text_target()], 64).unwrap();
    let clone = grant.clone();
    let mut session = RuntimeSession::new(grant, budget(), BTreeMap::new()).unwrap();
    assert!(matches!(
        RuntimeSession::new(clone.clone(), budget(), BTreeMap::new()),
        Err(RuntimeError::Scene(SceneError::PatchDenied))
    ));
    scene.close();
    assert!(!clone.is_active());
    assert!(matches!(
        RuntimeSession::new(clone, budget(), BTreeMap::new()),
        Err(RuntimeError::Closed)
    ));
    session.close();
    let grant_after_drop = {
        let mut scene = super_scene();
        scene.grant_patches(&[text_target()], 64).unwrap()
    };
    assert!(!grant_after_drop.is_active());
    assert!(matches!(
        RuntimeSession::new(grant_after_drop, budget(), BTreeMap::new()),
        Err(RuntimeError::Closed)
    ));
}
fn super_scene() -> Scene {
    scene(vec![])
}
