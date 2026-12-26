use std::{collections::HashMap, time::Duration};
use wallpaper_surface_sdk::dynamics::*;

fn sample(utc_millis: i64, offset_minutes: i16, mono_ms: u64) -> ClockInput {
    ClockInput {
        utc_millis,
        offset_minutes,
        monotonic: Duration::from_millis(mono_ms),
    }
}
#[derive(Default)]
struct Host {
    text: HashMap<u64, String>,
    numbers: HashMap<(u64, NumericField), f64>,
    updates: usize,
}
impl Host {
    fn apply(&mut self, patches: &[LayerPatch]) {
        self.updates += 1;
        for p in patches {
            match p {
                LayerPatch::Text { layer, value } => {
                    self.text.insert(*layer, value.clone());
                }
                LayerPatch::Numeric {
                    layer,
                    field,
                    value,
                } => {
                    self.numbers.insert((*layer, *field), *value);
                }
            }
        }
    }
}
fn scene() -> Vec<Binding> {
    vec![
        Binding::Text {
            layer: 1,
            format: TextFormat::Clock24 { seconds: true },
        },
        Binding::Text {
            layer: 2,
            format: TextFormat::IsoDate,
        },
        Binding::Text {
            layer: 3,
            format: TextFormat::Clock12 { seconds: false },
        },
        Binding::Numeric {
            layer: 4,
            field: NumericField::Opacity,
            domain: TimelineDomain::LocalDay { wrap: true },
            interpolation: Interpolation::Linear,
            keys: vec![
                Key {
                    position: 0.25,
                    value: 0.0,
                },
                Key {
                    position: 0.75,
                    value: 1.0,
                },
            ],
        },
        Binding::Numeric {
            layer: 5,
            field: NumericField::RotationDegrees,
            domain: TimelineDomain::Playhead,
            interpolation: Interpolation::Linear,
            keys: vec![
                Key {
                    position: 0.0,
                    value: 0.0,
                },
                Key {
                    position: 10.0,
                    value: 360.0,
                },
            ],
        },
    ]
}

#[test]
fn host_layers_receive_exact_clock_calendar_and_timeline_changes() {
    let mut runtime = SceneDynamics::default();
    let source = runtime.replace(scene()).unwrap();
    let mut host = Host::default();
    let time = runtime
        .tick(&source, sample(-1, 0, 0), Tick::Frame, |p| host.apply(p))
        .unwrap();
    assert_eq!(host.text[&1], "23:59:59");
    assert_eq!(host.text[&2], "1969-12-31");
    assert_eq!(host.text[&3], "11:59 PM");
    assert!((time.civil.day_fraction() - 1.0).abs() < 1e-7);
    runtime
        .tick(&source, sample(-1, 0, 0), Tick::Frame, |p| host.apply(p))
        .unwrap();
    assert_eq!(host.updates, 1, "unchanged frame must not patch");
    runtime
        .tick(&source, sample(0, 0, 1000), Tick::Frame, |p| host.apply(p))
        .unwrap();
    assert_eq!(host.text[&1], "00:00:00");
    assert_eq!(host.text[&2], "1970-01-01");
    assert_eq!(host.text[&3], "12:00 AM");
    assert_eq!(host.numbers[&(4, NumericField::Opacity)], 0.5);
    assert_eq!(host.numbers[&(5, NumericField::RotationDegrees)], 36.0);
    runtime
        .tick(&source, sample(0, 720, 1001), Tick::Frame, |p| {
            host.apply(p)
        })
        .unwrap();
    assert_eq!(host.text[&1], "12:00:00");
    assert_eq!(host.text[&3], "12:00 PM");
}
#[test]
fn civil_calendar_edges_and_host_dst_offset() {
    let c = |ms, tz| CivilTime::from_utc_millis(ms, tz).unwrap();
    assert_eq!(
        (
            c(951_782_400_000, 0).year,
            c(951_782_400_000, 0).month,
            c(951_782_400_000, 0).day
        ),
        (2000, 2, 29)
    );
    assert_eq!(
        (
            c(-62_135_596_800_000, 0).year,
            c(-62_135_596_800_000, 0).month,
            c(-62_135_596_800_000, 0).day
        ),
        (1, 1, 1)
    );
    assert_eq!(
        (
            c(253_402_300_799_999, 0).year,
            c(253_402_300_799_999, 0).month,
            c(253_402_300_799_999, 0).day
        ),
        (9999, 12, 31)
    );
    assert_eq!(
        CivilTime::from_utc_millis(253_402_300_800_000, 0),
        Err(DynamicError::InvalidClock)
    );
    assert_eq!(
        CivilTime::from_utc_millis(i64::MAX, 1),
        Err(DynamicError::InvalidClock)
    );
    // Synthetic spring-forward transition: UTC 01:00, host offset changes +60 -> +120.
    let mut runtime = SceneDynamics::default();
    let token = runtime.replace(scene()).unwrap();
    let mut host = Host::default();
    runtime
        .tick(&token, sample(3_599_999, 60, 0), Tick::Frame, |p| {
            host.apply(p)
        })
        .unwrap();
    assert_eq!(host.text[&1], "01:59:59");
    let t = runtime
        .tick(&token, sample(3_600_000, 120, 1), Tick::Frame, |p| {
            host.apply(p)
        })
        .unwrap();
    assert_eq!(host.text[&1], "03:00:00");
    assert_eq!(t.running, Duration::from_millis(1));
    // Fall-back/clock correction is not monotonic animation regression.
    let t = runtime
        .tick(&token, sample(3_600_001, 60, 2), Tick::Frame, |p| {
            host.apply(p)
        })
        .unwrap();
    assert_eq!(host.text[&1], "02:00:00");
    assert_eq!(t.running, Duration::from_millis(2));
}
#[test]
fn pause_resume_seek_and_wall_clock_jump() {
    let mut runtime = SceneDynamics::default();
    let token = runtime.replace(scene()).unwrap();
    let mut host = Host::default();
    runtime
        .tick(&token, sample(0, 0, 0), Tick::Frame, |p| host.apply(p))
        .unwrap();
    runtime
        .tick(&token, sample(1000, 0, 1000), Tick::Pause, |_| {
            panic!("paused patch")
        })
        .unwrap();
    runtime
        .tick(&token, sample(100_000, 0, 100_000), Tick::Frame, |_| {
            panic!("paused patch")
        })
        .unwrap();
    assert_eq!(host.text[&1], "00:00:00");
    let t = runtime
        .tick(&token, sample(200_000, 0, 200_000), Tick::Resume, |p| {
            host.apply(p)
        })
        .unwrap();
    assert_eq!(host.text[&1], "00:03:20");
    assert_eq!(t.playhead, Duration::from_secs(1));
    assert_eq!(t.frame_delta, Duration::ZERO);
    let t = runtime
        .tick(
            &token,
            sample(-3_600_000, 0, 201_000),
            Tick::Seek(Duration::from_secs(8)),
            |p| host.apply(p),
        )
        .unwrap();
    assert_eq!(host.text[&1], "23:00:00");
    assert_eq!(t.running, Duration::from_secs(2));
    assert_eq!(t.playhead, Duration::from_secs(8));
    assert_eq!(host.numbers[&(5, NumericField::RotationDegrees)], 288.0);
}
#[test]
fn fps_is_independent_of_playhead_and_wall_clock() {
    let evaluate = |frames: u64| {
        let mut runtime = SceneDynamics::default();
        let token = runtime.replace(scene()).unwrap();
        let mut host = Host::default();
        for index in 0..=frames {
            let ms = index * 2000 / frames;
            runtime
                .tick(&token, sample(ms as i64, 0, ms), Tick::Frame, |p| {
                    host.apply(p)
                })
                .unwrap();
        }
        (host.text, host.numbers)
    };
    assert_eq!(evaluate(30), evaluate(60));
    assert_eq!(evaluate(60), evaluate(120));
}
#[test]
fn invalid_binding_failed_replacement_and_revoked_source_never_patch() {
    let mut runtime = SceneDynamics::default();
    let token = runtime.replace(scene()).unwrap();
    let mut host = Host::default();
    let mut invalid = scene();
    invalid.push(Binding::Text {
        layer: 1,
        format: TextFormat::IsoDate,
    });
    assert!(matches!(
        runtime.replace(invalid),
        Err(DynamicError::InvalidBinding)
    ));
    runtime
        .tick(&token, sample(0, 0, 10), Tick::Frame, |p| host.apply(p))
        .unwrap();
    assert_eq!(
        runtime.tick(&token, sample(0, 0, 9), Tick::Frame, |_| panic!(
            "regressed"
        )),
        Err(DynamicError::RegressedMonotonicTime)
    );
    let new_token = runtime.replace(scene()).unwrap();
    assert_eq!(
        runtime.tick(&token, sample(0, 0, 20), Tick::Frame, |_| panic!("stale")),
        Err(DynamicError::RevokedSource)
    );
    assert_eq!(
        SceneDynamics::default().tick(&new_token, sample(0, 0, 20), Tick::Frame, |_| panic!(
            "foreign"
        )),
        Err(DynamicError::RevokedSource)
    );
    runtime.revoke(&new_token).unwrap();
    assert_eq!(
        runtime.tick(&new_token, sample(0, 0, 20), Tick::Frame, |_| panic!(
            "revoked"
        )),
        Err(DynamicError::RevokedSource)
    );
}

#[test]
fn timeline_step_clamp_wrap_and_invalid_numbers() {
    let numeric = |domain, interpolation, keys| Binding::Numeric {
        layer: 1,
        field: NumericField::Opacity,
        domain,
        interpolation,
        keys,
    };
    let keys = vec![
        Key {
            position: 0.25,
            value: 0.2,
        },
        Key {
            position: 0.75,
            value: 0.8,
        },
    ];
    for (domain, interpolation, expected) in [
        (
            TimelineDomain::LocalDay { wrap: true },
            Interpolation::Step,
            0.8,
        ),
        (
            TimelineDomain::LocalDay { wrap: false },
            Interpolation::Step,
            0.2,
        ),
        (
            TimelineDomain::LocalDay { wrap: true },
            Interpolation::Linear,
            0.5,
        ),
        (
            TimelineDomain::LocalDay { wrap: false },
            Interpolation::Linear,
            0.2,
        ),
    ] {
        let mut runtime = SceneDynamics::default();
        let token = runtime
            .replace(vec![numeric(domain, interpolation, keys.clone())])
            .unwrap();
        let mut host = Host::default();
        runtime
            .tick(&token, sample(0, 0, 0), Tick::Frame, |p| host.apply(p))
            .unwrap();
        assert!((host.numbers[&(1, NumericField::Opacity)] - expected).abs() < 1e-12);
    }
    let mut runtime = SceneDynamics::default();
    for invalid in [
        vec![],
        vec![Key {
            position: f64::NAN,
            value: 0.0,
        }],
        vec![Key {
            position: 0.0,
            value: f64::INFINITY,
        }],
        vec![Key {
            position: 1.0,
            value: 0.0,
        }],
        vec![Key {
            position: 0.0,
            value: 2.0,
        }],
        vec![keys[0], keys[0]],
    ] {
        assert!(matches!(
            runtime.replace(vec![numeric(
                TimelineDomain::LocalDay { wrap: true },
                Interpolation::Step,
                invalid
            )]),
            Err(DynamicError::InvalidBinding)
        ));
    }
}

#[test]
fn sink_unwind_does_not_commit_clock_or_previous_values() {
    let mut runtime = SceneDynamics::default();
    let token = runtime.replace(scene()).unwrap();
    let mut first = Vec::new();
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = runtime.tick(&token, sample(0, 0, 10), Tick::Frame, |p| {
            first.extend_from_slice(p);
            panic!("synthetic renderer failure")
        });
    }));
    assert!(panic.is_err());
    let mut retry = Vec::new();
    let t = runtime
        .tick(&token, sample(0, 0, 10), Tick::Frame, |p| {
            retry.extend_from_slice(p)
        })
        .unwrap();
    assert_eq!(retry, first);
    assert_eq!(t.running, Duration::ZERO);
    assert_eq!(t.frame_delta, Duration::ZERO);
}

#[test]
fn paused_seek_is_explicit_and_elapsed_overflow_preserves_source() {
    let mut runtime = SceneDynamics::default();
    let token = runtime.replace(scene()).unwrap();
    let mut host = Host::default();
    runtime
        .tick(&token, sample(0, 0, 0), Tick::Pause, |_| {
            panic!("paused patch")
        })
        .unwrap();
    let t = runtime
        .tick(
            &token,
            sample(5000, 0, 5000),
            Tick::Seek(Duration::MAX),
            |p| host.apply(p),
        )
        .unwrap();
    assert_eq!(t.running, Duration::ZERO);
    assert!(t.paused);
    assert_eq!(host.text[&1], "00:00:05");
    assert_eq!(host.numbers[&(5, NumericField::RotationDegrees)], 360.0);
    runtime
        .tick(&token, sample(6000, 0, 6000), Tick::Resume, |p| {
            host.apply(p)
        })
        .unwrap();
    assert_eq!(
        runtime.tick(&token, sample(7000, 0, 7000), Tick::Frame, |_| panic!(
            "overflow patch"
        )),
        Err(DynamicError::ElapsedOverflow)
    );
    let t = runtime
        .tick(
            &token,
            sample(6000, 0, 6000),
            Tick::Seek(Duration::ZERO),
            |p| host.apply(p),
        )
        .unwrap();
    assert_eq!(t.running, Duration::ZERO);
    assert_eq!(host.numbers[&(5, NumericField::RotationDegrees)], 0.0);
}

#[test]
fn finite_numeric_values_remain_finite_at_extreme_endpoints() {
    for (a, b) in [
        (f64::MAX, f64::MAX),
        (f64::MAX, -f64::MAX),
        (-f64::MAX, -f64::MAX),
    ] {
        let mut runtime = SceneDynamics::default();
        let token = runtime
            .replace(vec![Binding::Numeric {
                layer: 0,
                field: NumericField::RotationDegrees,
                domain: TimelineDomain::Playhead,
                interpolation: Interpolation::Linear,
                keys: vec![
                    Key {
                        position: 0.0,
                        value: a,
                    },
                    Key {
                        position: 1.0,
                        value: b,
                    },
                ],
            }])
            .unwrap();
        let mut host = Host::default();
        runtime
            .tick(&token, sample(0, 0, 0), Tick::Frame, |p| host.apply(p))
            .unwrap();
        for ms in 1..1000 {
            runtime
                .tick(&token, sample(ms, 0, ms as u64), Tick::Frame, |p| {
                    host.apply(p)
                })
                .unwrap();
            assert!(host.numbers[&(0, NumericField::RotationDegrees)].is_finite());
        }
    }
}
