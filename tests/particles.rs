use std::time::Duration;
use wallpaper_surface_sdk::{Completion, Extent, Surface, dynamics::*, particles::*};
fn emitter() -> Emitter {
    Emitter {
        seed: 17,
        rate_per_second: 4,
        max_count: 2,
        lifetime: Duration::from_secs(1),
        prewarm: Duration::ZERO,
        origin: [1.5, 1.5],
        half_extent: [0., 0.],
        velocity_min: [0., 0.],
        velocity_max: [0., 0.],
        gravity: [0., 0.],
        size_px: 1,
        color: [200, 0, 0, 255],
        fade_in_permille: 0,
        fade_out_start_permille: 1000,
    }
}
fn sampler(e: Emitter) -> ParticleSampler {
    ParticleSampler::new(ParticleProgram::new(e).unwrap())
}
fn ids(frame: &ParticleFrame<'_>) -> Vec<u128> {
    frame.particles.iter().map(|p| p.id).collect()
}
#[test]
fn capped_emitter_rejects_spawns_and_releases_at_exact_lifetime_boundaries() {
    let mut s = sampler(emitter());
    assert!(
        s.sample(Duration::from_millis(249), 2)
            .unwrap()
            .particles
            .is_empty()
    );
    assert_eq!(ids(&s.sample(Duration::from_millis(250), 2).unwrap()), [1]);
    assert_eq!(ids(&s.sample(Duration::from_secs(1), 2).unwrap()), [1, 2]);
    assert_eq!(
        ids(&s.sample(Duration::from_nanos(1_249_999_999), 2).unwrap()),
        [1, 2]
    );
    assert_eq!(
        ids(&s.sample(Duration::from_millis(1250), 2).unwrap()),
        [2, 5]
    );
    assert_eq!(
        ids(&s.sample(Duration::from_millis(1500), 2).unwrap()),
        [5, 6]
    );
    assert_eq!(
        ids(&s.sample(Duration::from_millis(250), 2).unwrap()),
        [1],
        "rewind no accumulated state"
    );
}
#[test]
fn admission_cycle_matches_independent_naive_event_simulator() {
    const NS: u128 = 1_000_000_000;
    for rate in [1u32, 3, 7, 10] {
        for lifetime_ms in [1, 350, 1250, 2000] {
            for cap in [0u32, 1, 3, 20] {
                let mut s = sampler(Emitter {
                    rate_per_second: rate,
                    lifetime: Duration::from_millis(lifetime_ms),
                    max_count: cap,
                    ..emitter()
                });
                let life = Duration::from_millis(lifetime_ms).as_nanos() * u128::from(rate);
                for ms in (0..3000).step_by(43) {
                    let t = Duration::from_millis(ms);
                    let now = t.as_nanos() * u128::from(rate);
                    let mut live: Vec<u128> = Vec::new();
                    for event in 1..=now / NS {
                        live.retain(|id| (event - *id) * NS < life);
                        if live.len() < cap as usize {
                            live.push(event);
                        }
                    }
                    live.retain(|id| now - *id * NS < life);
                    assert_eq!(
                        ids(&s.sample(t, cap as usize).unwrap()),
                        live,
                        "rate {rate} life {lifetime_ms} cap {cap} time {ms}"
                    );
                }
            }
        }
    }
}
#[test]
fn seeded_motion_is_fps_independent_and_pause_seek_preserve_playhead() {
    let e = Emitter {
        half_extent: [10., 4.],
        velocity_min: [-2., 3.],
        velocity_max: [5., 7.],
        gravity: [0., 9.],
        lifetime: Duration::from_secs(4),
        max_count: 12,
        ..emitter()
    };
    let run = |fps: u64| {
        let mut s = sampler(e);
        for i in 0..=fps {
            s.sample(Duration::from_nanos(i * 1_000_000_000 / fps), 12)
                .unwrap();
        }
        s.sample(Duration::from_secs(1), 12)
            .unwrap()
            .particles
            .to_vec()
    };
    assert_eq!(run(30), run(60));
    assert_eq!(run(60), run(120));
    let mut dynamics = SceneDynamics::default();
    let source = dynamics.replace(vec![]).unwrap();
    let mut s = sampler(e);
    let time = |utc, ms| ClockInput {
        utc_millis: utc,
        offset_minutes: 0,
        monotonic: Duration::from_millis(ms),
    };
    dynamics
        .tick(&source, time(0, 0), Tick::Frame, |_| {})
        .unwrap();
    let a = dynamics
        .tick(&source, time(1000, 1000), Tick::Pause, |_| {})
        .unwrap();
    let before = s.sample(a.playhead, 12).unwrap().particles.to_vec();
    let b = dynamics
        .tick(&source, time(-50_000, 20_000), Tick::Resume, |_| {})
        .unwrap();
    assert_eq!(s.sample(b.playhead, 12).unwrap().particles, before);
    let seek = dynamics
        .tick(
            &source,
            time(30_000, 21_000),
            Tick::Seek(Duration::ZERO),
            |_| {},
        )
        .unwrap();
    assert!(s.sample(seek.playhead, 12).unwrap().particles.is_empty());
}
#[test]
fn prewarm_fade_analytic_gravity_and_huge_seek_are_explicit() {
    let e = Emitter {
        rate_per_second: 1,
        max_count: 1,
        lifetime: Duration::from_secs(4),
        prewarm: Duration::from_secs(2),
        velocity_min: [2., 4.],
        velocity_max: [2., 4.],
        gravity: [0., 2.],
        fade_in_permille: 500,
        fade_out_start_permille: 750,
        ..emitter()
    };
    let mut s = sampler(e);
    let p = s.sample(Duration::ZERO, 1).unwrap().particles[0];
    assert_eq!(
        (p.id, p.age_seconds, p.center, p.color[3]),
        (1, 1., [3.5, 6.5], 128)
    );
    let p = s.sample(Duration::from_millis(2500), 1).unwrap().particles[0];
    assert_eq!(p.color[3], 128);
    let mut huge = sampler(Emitter {
        rate_per_second: 1_000_000,
        max_count: 3,
        lifetime: Duration::from_secs(3600),
        ..emitter()
    });
    // Must enumerate only admitted live slots, not a trillion missed events.
    assert!(
        huge.sample(Duration::from_secs(1_000_000_000), 3)
            .unwrap()
            .particles
            .len()
            <= 3
    );
    assert!(matches!(
        s.sample(Duration::MAX, 1),
        Err(ParticleError::ElapsedOverflow)
    ));
    assert!(
        ParticleProgram::new(Emitter {
            rate_per_second: 0,
            ..emitter()
        })
        .is_ok()
    );
    let mut silent = sampler(Emitter {
        rate_per_second: 0,
        ..emitter()
    });
    assert!(
        silent
            .sample(Duration::MAX, 0)
            .unwrap()
            .particles
            .is_empty()
    );
    assert!(matches!(
        ParticleProgram::new(Emitter {
            origin: [f64::NAN, 0.],
            ..emitter()
        }),
        Err(ParticleError::InvalidConfig)
    ));
    assert!(matches!(
        ParticleProgram::new(Emitter {
            fade_in_permille: 900,
            fade_out_start_permille: 800,
            ..emitter()
        }),
        Err(ParticleError::InvalidConfig)
    ));
}
#[test]
fn particle_and_paint_budgets_counters_clip_exact_pixels_and_surface() {
    let mut s = sampler(Emitter {
        rate_per_second: 1,
        max_count: 1,
        ..emitter()
    });
    assert!(matches!(
        s.sample(Duration::from_secs(1), 0),
        Err(ParticleError::Budget)
    ));
    let extent = Extent::new(4, 3).unwrap();
    let source = [10, 20, 30, 255].repeat(12);
    let mut painter = ParticlePainter::default();
    let grant = ParticlePaintBudget {
        rgba_bytes: 48,
        pixel_blends: 1,
    };
    let frame = s.sample(Duration::from_secs(1), 1).unwrap();
    let f = painter
        .render(extent, &source, frame.particles, grant)
        .unwrap();
    let mut expected = source.clone();
    expected[20..24].copy_from_slice(&[200, 0, 0, 255]);
    assert_eq!(f.pixels, expected);
    let surface = Surface::new(extent);
    let token = surface.generation().unwrap();
    surface.publish(&token, f.pixels).unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), expected);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    for _ in 0..59 {
        let frame = s.sample(Duration::from_secs(1), 1).unwrap();
        assert_eq!(
            painter
                .render(extent, &source, frame.particles, grant)
                .unwrap()
                .pixels,
            expected
        );
    }
    assert_eq!(
        (
            s.stats().complete_samples,
            s.stats().capacity_growths,
            s.stats().generated_particles,
            s.stats().unchanged_playhead_hits
        ),
        (60, 1, 1, 59)
    );
    assert_eq!(
        (
            painter.stats().complete_frames,
            painter.stats().frame_growths,
            painter.stats().pixels_blended
        ),
        (60, 1, 60)
    );
    let frame = s.sample(Duration::from_secs(1), 1).unwrap();
    assert!(matches!(
        painter.render(
            extent,
            &source,
            frame.particles,
            ParticlePaintBudget {
                pixel_blends: 0,
                ..grant
            }
        ),
        Err(ParticleError::Budget)
    ));
    let q = Particle {
        id: 3,
        center: [1.5, 1.5],
        age_seconds: 0.,
        size_px: 1,
        color: [0, 0, 200, 128],
    };
    let mut sprites = frame.particles.to_vec();
    sprites.push(q);
    let f = painter
        .render(
            extent,
            &source,
            &sprites,
            ParticlePaintBudget {
                pixel_blends: 2,
                ..grant
            },
        )
        .unwrap();
    assert_eq!(&f.pixels[20..24], &[100, 0, 100, 255]);
    let off = Particle {
        center: [f64::MAX, f64::MAX],
        ..q
    };
    assert_eq!(
        painter
            .render(
                extent,
                &source,
                &[off],
                ParticlePaintBudget {
                    pixel_blends: 0,
                    ..grant
                }
            )
            .unwrap()
            .pixels,
        source
    );
    let invalid = Particle {
        center: [0., f64::NAN],
        ..q
    };
    assert!(matches!(
        painter.render(extent, &source, &[invalid], grant),
        Err(ParticleError::InvalidParticle)
    ));
    painter.release();
    s.release();
    assert_eq!(painter.stats().retained_frame_capacity, 0);
    assert_eq!(s.stats().retained_capacity, 0);
}

#[test]
fn group_sampler_preserves_emitter_random_motion_and_aggregate_limits() {
    let a = Emitter {
        half_extent: [2., 4.],
        velocity_min: [-2., 0.],
        velocity_max: [1., 3.],
        ..emitter()
    };
    let b = Emitter {
        seed: 39,
        rate_per_second: 2,
        max_count: 1,
        prewarm: Duration::from_millis(500),
        color: [0, 0, 200, 128],
        ..a
    };
    let programs = vec![
        ParticleProgram::new(a).unwrap(),
        ParticleProgram::new(b).unwrap(),
    ];
    let budget = ParticleGroupBudget {
        emitters: 2,
        configured_live_particles: 3,
    };
    assert!(matches!(
        ParticleSampler::new_group(
            programs.clone(),
            ParticleGroupBudget {
                emitters: 1,
                ..budget
            }
        ),
        Err(ParticleError::Budget)
    ));
    assert!(matches!(
        ParticleSampler::new_group(
            programs.clone(),
            ParticleGroupBudget {
                configured_live_particles: 2,
                ..budget
            }
        ),
        Err(ParticleError::Budget)
    ));
    let mut group = ParticleSampler::new_group(programs.clone(), budget).unwrap();
    let mut single = [sampler(a), sampler(b)];
    let mut one = ParticleSampler::new_group(vec![programs[0]], budget).unwrap();
    for ms in [0, 250, 500, 500, 1500, 250, 2000, 0, 250] {
        let t = Duration::from_millis(ms);
        let mut expected = Vec::new();
        for (i, s) in single.iter_mut().enumerate() {
            for p in s.sample(t, 3).unwrap().particles {
                expected.push(Particle {
                    id: p.id * 2 + i as u128,
                    ..*p
                });
            }
        }
        assert_eq!(group.sample(t, 3).unwrap().particles, expected);
        assert_eq!(
            one.sample(t, 3).unwrap().particles,
            single[0].sample(t, 3).unwrap().particles
        );
    }
    let t = Duration::from_millis(500);
    let expected = group.sample(t, 3).unwrap().particles.to_vec();
    assert_eq!(expected.len(), 3);
    assert_eq!(group.sample(t, 3).unwrap().particles, expected);
    assert!(matches!(group.sample(t, 2), Err(ParticleError::Budget)));
    assert_eq!(group.stats().retained_capacity, 0);
    assert_eq!(group.sample(t, 3).unwrap().particles, expected);
    group.release();
    assert_eq!(group.stats().retained_capacity, 0);
    let mut broken = ParticleSampler::new_group(
        vec![
            programs[0],
            ParticleProgram::new(Emitter {
                gravity: [f64::MAX, 0.],
                rate_per_second: 1,
                lifetime: Duration::from_secs(8),
                ..b
            })
            .unwrap(),
        ],
        budget,
    )
    .unwrap();
    assert!(matches!(
        broken.sample(Duration::from_secs(5), 3),
        Err(ParticleError::NonFiniteMotion)
    ));
    assert_eq!(broken.stats().complete_samples, 0);
    assert_eq!(broken.sample(Duration::ZERO, 3).unwrap().particles.len(), 0);
}

#[test]
fn deterministic_annulus_is_fps_independent_and_rejects_bad_radii() {
    let e = Emitter {
        half_extent: [0.; 2],
        rate_per_second: 4,
        max_count: 8,
        lifetime: Duration::from_secs(2),
        ..emitter()
    };
    let p = ParticleProgram::new_disk(e, 2., 5.).unwrap();
    let mut a = ParticleSampler::new(p);
    let mut b = ParticleSampler::new(p);
    for i in 0..=60 {
        a.sample(Duration::from_nanos(i * 1_000_000_000 / 60), 8)
            .unwrap();
    }
    let expected = a
        .sample(Duration::from_secs(1), 8)
        .unwrap()
        .particles
        .to_vec();
    assert_eq!(
        b.sample(Duration::from_secs(1), 8).unwrap().particles,
        expected
    );
    for p in &expected {
        let r = (p.center[0] - e.origin[0]).hypot(p.center[1] - e.origin[1]);
        assert!((2. - 1e-12..=5. + 1e-12).contains(&r));
    }
    for (lo, hi) in [(-1., 1.), (3., 2.), (0., f64::INFINITY)] {
        assert!(ParticleProgram::new_disk(e, lo, hi).is_err());
    }
}

#[test]
fn variable_lifetime_exact_expiry_candidate_bound_and_seeded_visual_curves() {
    // Published SDK behavior oracle for the original SDK hash, calculated
    // independently with integer lanes: ID1 lifetime 200567906 ns, ID2
    // lifetime 445091893 ns; first emission at 200ms with rate 5.
    let e = Emitter {
        seed: 17,
        rate_per_second: 5,
        max_count: 3,
        lifetime: Duration::from_millis(500),
        size_px: 7,
        color: [200, 20, 100, 64],
        ..emitter()
    };
    let v = ParticleVariation {
        lifetime_min: Duration::from_millis(200),
        size_min: 3,
        color_end: [20, 200, 40, 200],
        size_curve: Some(LifetimeCurve {
            start_permille: 0,
            end_permille: 1000,
            before: 0.5,
            after: 1.5,
        }),
        color_curve: Some(LifetimeCurve {
            start_permille: 0,
            end_permille: 1000,
            before: [1., 0.5, 1.],
            after: [0.5, 1., 0.5],
        }),
    };
    let p = ParticleProgram::new(e).unwrap().with_variation(v).unwrap();
    assert!(matches!(
        ParticleProgram::new(Emitter { max_count: 2, ..e })
            .unwrap()
            .with_variation(v),
        Err(ParticleError::InvalidConfig)
    ));
    let mut s = ParticleSampler::new(p);
    let at_spawn = s.sample(Duration::from_millis(200), 3).unwrap().particles[0];
    assert_eq!(
        (
            at_spawn.id,
            at_spawn.age_seconds,
            at_spawn.size_px,
            at_spawn.color
        ),
        (1, 0., 2, [144, 38, 81, 73])
    );
    let exact_death = Duration::from_nanos(400_567_906);
    assert_eq!(
        ids(&s.sample(exact_death - Duration::from_nanos(1), 3).unwrap()),
        [1, 2]
    );
    assert_eq!(ids(&s.sample(exact_death, 3).unwrap()), [2]);
    assert_eq!(s.completed_candidate_events(), 5);
    assert_eq!(s.stats().generated_particles, 4);
    // Even though only one survives, conservative max-life candidate count
    // is two. A narrower work grant may not reuse that cached result.
    assert!(matches!(
        s.sample(exact_death, 1),
        Err(ParticleError::Budget)
    ));
    assert_eq!(s.stats().retained_capacity, 0);
    assert_eq!(ids(&s.sample(exact_death, 3).unwrap()), [2]);
    let expected = s
        .sample(Duration::from_millis(600), 3)
        .unwrap()
        .particles
        .to_vec();
    assert_eq!(expected.iter().map(|p| p.id).collect::<Vec<_>>(), [2, 3]);
    let mut other = ParticleSampler::new(p);
    for i in 0..=60 {
        other
            .sample(Duration::from_nanos(i * 10_000_000), 3)
            .unwrap();
    }
    assert_eq!(
        other
            .sample(Duration::from_millis(600), 3)
            .unwrap()
            .particles,
        expected
    );
    assert_eq!(
        s.sample(Duration::from_millis(200), 3).unwrap().particles,
        [at_spawn]
    );
    let old_count = s.completed_candidate_events();
    assert!(
        s.sample(Duration::from_secs(1_000_000_000), 3)
            .unwrap()
            .particles
            .len()
            <= 3
    );
    assert!(s.completed_candidate_events() - old_count <= 3);
    let fixed = Emitter { max_count: 2, ..e };
    let mut a = ParticleSampler::new(ParticleProgram::new(fixed).unwrap());
    let mut b = ParticleSampler::new(
        ParticleProgram::new(fixed)
            .unwrap()
            .with_variation(ParticleVariation {
                lifetime_min: fixed.lifetime,
                size_min: fixed.size_px,
                color_end: fixed.color,
                size_curve: None,
                color_curve: None,
            })
            .unwrap(),
    );
    for ms in [0, 200, 500, 700, 1100] {
        let t = Duration::from_millis(ms);
        assert_eq!(
            a.sample(t, 2).unwrap().particles,
            b.sample(t, 2).unwrap().particles
        );
    }
    let invisible = ParticleProgram::new(e)
        .unwrap()
        .with_variation(ParticleVariation {
            size_curve: Some(LifetimeCurve {
                start_permille: 0,
                end_permille: 0,
                before: 1.,
                after: 0.,
            }),
            ..v
        })
        .unwrap();
    let mut hidden = ParticleSampler::new(invisible);
    let particle = hidden
        .sample(Duration::from_millis(200), 3)
        .unwrap()
        .particles[0];
    assert_eq!((particle.size_px, particle.color[3]), (1, 0));
    for malformed in [
        ParticleVariation {
            lifetime_min: Duration::ZERO,
            ..v
        },
        ParticleVariation {
            lifetime_min: Duration::from_secs(1),
            ..v
        },
        ParticleVariation { size_min: 8, ..v },
        ParticleVariation {
            size_curve: Some(LifetimeCurve {
                start_permille: 900,
                end_permille: 100,
                before: 1.,
                after: 1.,
            }),
            ..v
        },
        ParticleVariation {
            size_curve: Some(LifetimeCurve {
                start_permille: 0,
                end_permille: 1000,
                before: 1.,
                after: f64::MAX,
            }),
            ..v
        },
        ParticleVariation {
            color_curve: Some(LifetimeCurve {
                start_permille: 0,
                end_permille: 1000,
                before: [1.; 3],
                after: [1., f64::NAN, 1.],
            }),
            ..v
        },
    ] {
        assert!(
            ParticleProgram::new(e)
                .unwrap()
                .with_variation(malformed)
                .is_err()
        );
    }
}
#[test]
fn variable_lifetime_one_nanosecond_and_prewarm_bound() {
    let e = Emitter {
        rate_per_second: 1_000_000_000,
        max_count: 2,
        lifetime: Duration::from_nanos(2),
        prewarm: Duration::from_nanos(2),
        ..emitter()
    };
    let p = ParticleProgram::new(e)
        .unwrap()
        .with_variation(ParticleVariation {
            lifetime_min: Duration::from_nanos(1),
            size_min: e.size_px,
            color_end: e.color,
            size_curve: None,
            color_curve: None,
        })
        .unwrap();
    // With max exclusive interpolation between 1ns and 2ns, each lifetime
    // is exactly 1ns. Prewarm candidate window=2, only newest ID survives.
    let mut s = ParticleSampler::new(p);
    assert_eq!(ids(&s.sample(Duration::ZERO, 2).unwrap()), [2]);
    assert_eq!(ids(&s.sample(Duration::from_nanos(1), 2).unwrap()), [3]);
    assert!(matches!(
        s.sample(Duration::from_nanos(1), 1),
        Err(ParticleError::Budget)
    ));
    assert_eq!(ids(&s.sample(Duration::ZERO, 2).unwrap()), [2]);
}
