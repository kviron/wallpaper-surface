use wallpaper_surface_sdk::{
    Completion, Extent, ImageGrade, Surface, blur_rgba, effects::*, mix_rgba,
};
fn extent() -> Extent {
    Extent::new(3, 2).unwrap()
}
fn source() -> Vec<u8> {
    vec![
        180, 35, 20, 255, 30, 70, 200, 128, 100, 255, 0, 0, 90, 100, 50, 255, 220, 10, 80, 64, 5,
        20, 40, 255,
    ]
}
fn opacity(bytes: &mut [u8], gain: u8) {
    for p in bytes.as_chunks_mut::<4>().0 {
        p[3] = ((u32::from(p[3]) * u32::from(gain) + 127) / 255) as u8;
    }
}
#[test]
fn effect_chain_exact_pixels_elides_noops_and_recycles_targets_before_surface() {
    let grade = ImageGrade::new(-200, 1200, 700).unwrap();
    let nodes = [
        Node {
            id: 10,
            operation: Operation::Grade {
                input: Input::Source,
                grade,
            },
        },
        Node {
            id: 11,
            operation: Operation::Blur {
                input: Input::Node(10),
                radius: 1,
            },
        },
        Node {
            id: 12,
            operation: Operation::Opacity {
                input: Input::Node(11),
                opacity: 128,
            },
        },
        Node {
            id: 13,
            operation: Operation::Grade {
                input: Input::Node(12),
                grade: ImageGrade::IDENTITY,
            },
        },
        Node {
            id: 14,
            operation: Operation::Blur {
                input: Input::Source,
                radius: 3,
            },
        },
        Node {
            id: 15,
            operation: Operation::Mix {
                from: Input::Source,
                to: Input::Node(13),
                incoming_permille: 250,
            },
        },
    ];
    let plan = EffectPlan::compile(&nodes, Input::Node(15), 6).unwrap();
    assert_eq!(
        plan.stats(),
        PlanStats {
            nodes: 6,
            identity_aliases: 1,
            unreachable_passes: 1,
            live_passes: 4,
            peak_targets: 2
        }
    );
    let source = source();
    let mut expected = source.clone();
    grade.apply_rgba8(&mut expected).unwrap();
    expected = blur_rgba(&expected, extent(), 1).unwrap();
    opacity(&mut expected, 128);
    let mut mixed = vec![0; source.len()];
    mix_rgba(&source, &expected, &mut mixed, 250).unwrap();
    let mut executor = EffectExecutor::default();
    let grant = plan.working_bytes(extent()).unwrap();
    assert_eq!(grant, 2 * source.len() + 3 * 64);
    let mut pointer = None;
    let surface = Surface::new(extent());
    let token = surface.generation().unwrap();
    for _ in 0..10 {
        let frame = executor.run(&plan, extent(), &source, grant).unwrap();
        assert_eq!(frame.pixels, mixed);
        assert_eq!(
            *pointer.get_or_insert(frame.pixels.as_ptr()),
            frame.pixels.as_ptr()
        );
        surface.publish(&token, frame.pixels).unwrap();
        let lease = surface.acquire().unwrap().unwrap();
        assert_eq!(lease.pixels(), mixed);
        assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    }
    assert_eq!(source, super_source());
    let stats = executor.stats();
    assert_eq!(
        (
            stats.complete_frames,
            stats.executed_passes,
            stats.target_growths,
            stats.blur_scratch_growths
        ),
        (10, 40, 2, 1)
    );
}
fn super_source() -> Vec<u8> {
    source()
}
#[test]
fn branch_target_live_ranges_and_shared_input_remain_exact() {
    let grade = ImageGrade::new(100, 1000, 1000).unwrap();
    let nodes = [
        Node {
            id: 1,
            operation: Operation::Grade {
                input: Input::Source,
                grade,
            },
        },
        Node {
            id: 2,
            operation: Operation::Blur {
                input: Input::Source,
                radius: 1,
            },
        },
        Node {
            id: 3,
            operation: Operation::Mix {
                from: Input::Node(1),
                to: Input::Node(2),
                incoming_permille: 500,
            },
        },
        Node {
            id: 4,
            operation: Operation::Mix {
                from: Input::Node(3),
                to: Input::Node(3),
                incoming_permille: 500,
            },
        },
    ];
    let plan = EffectPlan::compile(&nodes, Input::Node(4), 4).unwrap();
    assert_eq!(
        (plan.stats().live_passes, plan.stats().peak_targets),
        (4, 3)
    );
    let source = source();
    let mut graded = source.clone();
    grade.apply_rgba8(&mut graded).unwrap();
    let blurred = blur_rgba(&source, extent(), 1).unwrap();
    let mut mixed = vec![0; source.len()];
    mix_rgba(&graded, &blurred, &mut mixed, 500).unwrap();
    let mut final_bytes = vec![0; source.len()];
    mix_rgba(&mixed, &mixed, &mut final_bytes, 500).unwrap();
    let frame = EffectExecutor::default();
    let mut executor = frame;
    assert_eq!(
        executor
            .run(
                &plan,
                extent(),
                &source,
                plan.working_bytes(extent()).unwrap()
            )
            .unwrap()
            .pixels,
        final_bytes
    );
}
#[test]
fn identity_aliases_return_exact_borrowed_source_and_validate_ignored_inputs() {
    let nodes = [
        Node {
            id: 1,
            operation: Operation::Blur {
                input: Input::Source,
                radius: 0,
            },
        },
        Node {
            id: 2,
            operation: Operation::Opacity {
                input: Input::Node(1),
                opacity: 255,
            },
        },
        Node {
            id: 3,
            operation: Operation::Opacity {
                input: Input::Source,
                opacity: 80,
            },
        },
        Node {
            id: 4,
            operation: Operation::Mix {
                from: Input::Node(2),
                to: Input::Node(3),
                incoming_permille: 0,
            },
        },
    ];
    let plan = EffectPlan::compile(&nodes, Input::Node(4), 4).unwrap();
    assert_eq!(
        (
            plan.stats().identity_aliases,
            plan.stats().unreachable_passes,
            plan.stats().peak_targets
        ),
        (3, 1, 0)
    );
    let source = source();
    let mut executor = EffectExecutor::default();
    let frame = executor.run(&plan, extent(), &source, 0).unwrap();
    assert_eq!(frame.pixels, source);
    assert_eq!(frame.pixels.as_ptr(), source.as_ptr());
    assert_eq!(executor.stats().target_growths, 0);
    let invalid = [Node {
        id: 4,
        operation: Operation::Mix {
            from: Input::Source,
            to: Input::Node(5),
            incoming_permille: 0,
        },
    }];
    assert!(matches!(
        EffectPlan::compile(&invalid, Input::Source, 1),
        Err(EffectError::MissingOrForwardInput)
    ));
    let invalid = [Node {
        id: 4,
        operation: Operation::Mix {
            from: Input::Source,
            to: Input::Source,
            incoming_permille: 1001,
        },
    }];
    assert!(matches!(
        EffectPlan::compile(&invalid, Input::Source, 1),
        Err(EffectError::InvalidMixWeight)
    ));
    assert!(matches!(
        EffectPlan::compile(&[nodes[0], nodes[0]], Input::Source, 2),
        Err(EffectError::DuplicateId)
    ));
    assert!(matches!(
        EffectPlan::compile(&nodes, Input::Node(15), 4),
        Err(EffectError::MissingOrForwardInput)
    ));
    assert!(matches!(
        EffectPlan::compile(&nodes, Input::Source, 3),
        Err(EffectError::Budget)
    ));
}
#[test]
fn working_grants_resize_release_and_no_partial_outputs() {
    let plan = EffectPlan::compile(
        &[Node {
            id: 1,
            operation: Operation::Blur {
                input: Input::Source,
                radius: 1,
            },
        }],
        Input::Node(1),
        1,
    )
    .unwrap();
    let bytes = source();
    let grant = plan.working_bytes(extent()).unwrap();
    let mut executor = EffectExecutor::default();
    assert!(matches!(
        executor.run(&plan, extent(), &bytes, grant - 1),
        Err(EffectError::Budget)
    ));
    assert_eq!(executor.stats(), EffectStats::default());
    assert!(matches!(
        executor.run(&plan, extent(), &bytes[..bytes.len() - 1], grant),
        Err(EffectError::FrameLength)
    ));
    let correct = blur_rgba(&bytes, extent(), 1).unwrap();
    assert_eq!(
        executor.run(&plan, extent(), &bytes, grant).unwrap().pixels,
        correct
    );
    let larger = Extent::new(4, 3).unwrap();
    let source = [1, 2, 3, 200].repeat(12);
    let larger_grant = plan.working_bytes(larger).unwrap();
    assert_eq!(
        executor
            .run(&plan, larger, &source, larger_grant)
            .unwrap()
            .pixels,
        source
    );
    assert_eq!(executor.stats().target_growths, 2);
    assert_eq!(executor.stats().blur_scratch_growths, 2);
    executor.release_buffers();
    assert_eq!(
        (
            executor.stats().retained_target_capacity,
            executor.stats().retained_blur_capacity_bytes
        ),
        (0, 0)
    );
}
#[test]
fn many_ordered_small_dags_match_naive_independent_intermediates() {
    let mut state = 12345u64;
    let mut pick = |n: usize| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        (state >> 32) as usize % n
    };
    let mut executor = EffectExecutor::default();
    for _ in 0..64 {
        let source = source();
        let mut nodes = Vec::new();
        let mut naive: Vec<Vec<u8>> = Vec::new();
        for j in 0..8 {
            let index = pick(j + 1);
            let a = if index == j {
                Input::Source
            } else {
                Input::Node(index as u64)
            };
            let get = |input| match input {
                Input::Source => source.as_slice(),
                Input::Node(i) => naive[i as usize].as_slice(),
            };
            let v = match pick(4) {
                0 => Operation::Grade {
                    input: a,
                    grade: ImageGrade::new(if pick(2) == 0 { 0 } else { -100 }, 1000, 1000)
                        .unwrap(),
                },
                1 => Operation::Blur {
                    input: a,
                    radius: pick(3) as u32,
                },
                2 => Operation::Opacity {
                    input: a,
                    opacity: [255, 128, 0][pick(3)],
                },
                _ => {
                    let i = pick(j + 1);
                    let b = if i == j {
                        Input::Source
                    } else {
                        Input::Node(i as u64)
                    };
                    Operation::Mix {
                        from: a,
                        to: b,
                        incoming_permille: [0, 500, 1000][pick(3)],
                    }
                }
            };
            let output = match v {
                Operation::Grade { input, grade } => {
                    let mut p = get(input).to_vec();
                    grade.apply_rgba8(&mut p).unwrap();
                    p
                }
                Operation::Blur { input, radius } => {
                    blur_rgba(get(input), extent(), radius).unwrap()
                }
                Operation::Opacity {
                    input,
                    opacity: gain,
                } => {
                    let mut p = get(input).to_vec();
                    opacity(&mut p, gain);
                    p
                }
                Operation::Mix {
                    from,
                    to,
                    incoming_permille,
                } => {
                    let mut p = vec![0; source.len()];
                    mix_rgba(get(from), get(to), &mut p, incoming_permille).unwrap();
                    p
                }
            };
            nodes.push(Node {
                id: j as u64,
                operation: v,
            });
            naive.push(output);
        }
        let output = pick(8);
        let plan = EffectPlan::compile(&nodes, Input::Node(output as u64), 8).unwrap();
        assert_eq!(
            executor
                .run(
                    &plan,
                    extent(),
                    &source,
                    plan.working_bytes(extent()).unwrap()
                )
                .unwrap()
                .pixels,
            naive[output]
        );
    }
}
