use wallpaper_surface_sdk::{Completion, Error, Extent, Surface, cover_rgba, cover_rgba_into};

fn e(w: u32, h: u32) -> Extent {
    Extent::new(w, h).unwrap()
}
fn pixels(values: &[u8]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|&v| [v, v ^ 0x55, v ^ 0xaa, v])
        .collect()
}

#[test]
fn same_extent_preserves_every_channel_and_alpha() {
    let source = pixels(&[0, 3, 5, 255]);
    assert_eq!(cover_rgba(e(2, 2), &source, e(2, 2)).unwrap(), source);
}

#[test]
fn centered_cover_crops_long_horizontal_and_vertical_axes() {
    let source = pixels(&[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(
        cover_rgba(e(4, 2), &source, e(2, 2)).unwrap(),
        pixels(&[2, 3, 6, 7])
    );
    assert_eq!(
        cover_rgba(e(2, 4), &source, e(2, 2)).unwrap(),
        pixels(&[3, 4, 5, 6])
    );
}

#[test]
fn nearest_neighbor_upscale_and_odd_crop() {
    assert_eq!(
        cover_rgba(e(2, 1), &pixels(&[40, 90]), e(4, 2)).unwrap(),
        pixels(&[40, 40, 90, 90, 40, 40, 90, 90])
    );
    // Odd crop: source x positions 0.75, 2.25 for target centers
    // of a 2:1 frame scaled to cover 3:2 source. Source y is exactly 1 (lower tie).
    assert_eq!(
        cover_rgba(e(3, 2), &pixels(&[1, 2, 3, 4, 5, 6]), e(2, 1)).unwrap(),
        pixels(&[4, 6])
    );
}

#[test]
fn rejects_both_length_errors_without_writing_target() {
    let src = pixels(&[1, 2, 3, 4]);
    let mut target = [0x5a; 15];
    assert_eq!(
        cover_rgba_into(e(2, 2), &src, e(2, 2), &mut target),
        Err(Error::FrameLength)
    );
    assert_eq!(target, [0x5a; 15]);
    let mut target = [0x5a; 16];
    assert_eq!(
        cover_rgba_into(e(2, 2), &src[..15], e(2, 2), &mut target),
        Err(Error::FrameLength)
    );
    assert_eq!(target, [0x5a; 16]);
}

#[test]
fn render_then_publish_and_resize_reuses_target_buffer() {
    let source = pixels(&[1, 2, 3, 4, 5, 6, 7, 8]);
    let surface = Surface::new(e(2, 2));
    let g = surface.generation().unwrap();
    let mut target = vec![0; g.extent().byte_len()];
    cover_rgba_into(e(4, 2), &source, g.extent(), &mut target).unwrap();
    surface.publish(&g, &target).unwrap();
    let old = surface.acquire().unwrap().unwrap();
    assert_eq!(old.pixels(), pixels(&[2, 3, 6, 7]));
    let next = surface.resize(e(4, 2)).unwrap();
    target.resize(next.extent().byte_len(), 0);
    cover_rgba_into(e(4, 2), &source, next.extent(), &mut target).unwrap();
    surface.publish(&next, &target).unwrap();
    assert_eq!(old.acknowledge().unwrap(), Completion::Stale);
    let frame = surface.acquire().unwrap().unwrap();
    assert_eq!(frame.extent(), e(4, 2));
    assert_eq!(frame.pixels(), source);
    assert_eq!(frame.acknowledge().unwrap(), Completion::Presented);
}

#[test]
fn matches_independent_pixel_center_formula_for_all_small_extents() {
    // Independent closed-form sampler, not the incremental progression.
    for sw in 1..=9 {
        for sh in 1..=9 {
            let input = pixels(&(0..sw * sh).map(|p| p as u8).collect::<Vec<_>>());
            for tw in 1..=9 {
                for th in 1..=9 {
                    let s = e(sw, sh);
                    let t = e(tw, th);
                    let actual = cover_rgba(s, &input, t).unwrap();
                    let sw = i128::from(sw);
                    let sh = i128::from(sh);
                    let tw = i128::from(tw);
                    let th = i128::from(th);
                    let (n, d) = if tw * sh >= th * sw {
                        (sw, tw)
                    } else {
                        (sh, th)
                    };
                    let at = |v: i128, dim: i128, dest: i128| {
                        ((dim * d + (2 * v + 1 - dest) * n) / (2 * d)).clamp(0, dim - 1) as usize
                    };
                    let mut expected = Vec::new();
                    for y in 0..th {
                        for x in 0..tw {
                            let off = (at(y, sh, th) * sw as usize + at(x, sw, tw)) * 4;
                            expected.extend_from_slice(&input[off..off + 4]);
                        }
                    }
                    assert_eq!(actual, expected, "source {sw}x{sh} -> target {tw}x{th}");
                }
            }
        }
    }
}

#[test]
fn fit_modes_goldens_and_anchored_crop_padding() {
    use wallpaper_surface_sdk::{Anchor, FitMode, FitOptions, fit_rgba};
    let opts = |mode, ax, ay| FitOptions {
        mode,
        anchor: Anchor::new(ax, ay).unwrap(),
        background: [0, 0x55, 0xaa, 0],
    };
    assert!(Anchor::new(1001, 500).is_none());
    assert_eq!(FitOptions::default().mode, FitMode::Cover);
    let src = pixels(&[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(
        fit_rgba(e(4, 2), &src, e(2, 2), opts(FitMode::Cover, 0, 500)).unwrap(),
        pixels(&[1, 2, 5, 6])
    );
    assert_eq!(
        fit_rgba(e(4, 2), &src, e(2, 2), opts(FitMode::Cover, 1000, 500)).unwrap(),
        pixels(&[3, 4, 7, 8])
    );
    assert_eq!(
        fit_rgba(e(4, 2), &src, e(2, 2), opts(FitMode::Native, 1000, 500)).unwrap(),
        pixels(&[3, 4, 7, 8])
    );
    assert_eq!(
        fit_rgba(
            e(2, 1),
            &pixels(&[21, 22]),
            e(2, 3),
            opts(FitMode::Contain, 500, 500)
        )
        .unwrap(),
        pixels(&[0, 0, 21, 22, 0, 0])
    );
    assert_eq!(
        fit_rgba(
            e(2, 1),
            &pixels(&[21, 22]),
            e(2, 3),
            opts(FitMode::Contain, 500, 1000)
        )
        .unwrap(),
        pixels(&[0, 0, 0, 0, 21, 22])
    );
    assert_eq!(
        fit_rgba(
            e(2, 1),
            &pixels(&[21, 22]),
            e(2, 3),
            opts(FitMode::Stretch, 0, 0)
        )
        .unwrap(),
        pixels(&[21, 22, 21, 22, 21, 22])
    );
    assert_eq!(
        fit_rgba(
            e(1, 1),
            &pixels(&[50]),
            e(3, 3),
            opts(FitMode::Native, 1000, 1000)
        )
        .unwrap(),
        pixels(&[0, 0, 0, 0, 0, 0, 0, 0, 50])
    );
}

#[test]
fn every_small_fit_and_anchor_matches_direct_rational_oracle() {
    use wallpaper_surface_sdk::{Anchor, FitMode, FitOptions, fit_rgba};
    // Independent direct coordinate formula. No clipped spans or remainder
    // state, and untouched pixels remain precisely the configured background.
    for sw in 1..=4 {
        for sh in 1..=4 {
            let input = pixels(&(1..=sw * sh).map(|p| p as u8).collect::<Vec<_>>());
            for tw in 1..=4 {
                for th in 1..=4 {
                    let source = e(sw, sh);
                    let target = e(tw, th);
                    let sw = i128::from(sw);
                    let sh = i128::from(sh);
                    let tw = i128::from(tw);
                    let th = i128::from(th);
                    for mode in [
                        FitMode::Cover,
                        FitMode::Contain,
                        FitMode::Stretch,
                        FitMode::Native,
                    ] {
                        for ax in [0, 250, 500, 750, 1000] {
                            for ay in [0, 250, 500, 750, 1000] {
                                let bg = [17, 134, 43, 9];
                                let options = FitOptions {
                                    mode,
                                    anchor: Anchor::new(ax, ay).unwrap(),
                                    background: bg,
                                };
                                let actual = fit_rgba(source, &input, target, options).unwrap();
                                let ratio = match mode {
                                    FitMode::Stretch => ((sw, tw), (sh, th)),
                                    FitMode::Native => ((1, 1), (1, 1)),
                                    FitMode::Cover => {
                                        let r = if sw * th <= sh * tw {
                                            (sw, tw)
                                        } else {
                                            (sh, th)
                                        };
                                        (r, r)
                                    }
                                    FitMode::Contain => {
                                        let r = if sw * th >= sh * tw {
                                            (sw, tw)
                                        } else {
                                            (sh, th)
                                        };
                                        (r, r)
                                    }
                                };
                                let sample =
                                    |p: i128,
                                     size: i128,
                                     window: i128,
                                     a: u16,
                                     (n, d): (i128, i128)| {
                                        let numerator = 2 * i128::from(a) * size * d
                                            + ((2 * p + 1) * 1000 - 2 * window * i128::from(a)) * n;
                                        let divisor = 2000 * d;
                                        (numerator >= 0 && numerator < size * divisor)
                                            .then(|| (numerator / divisor) as usize)
                                    };
                                let mut expected = Vec::new();
                                for y in 0..th {
                                    for x in 0..tw {
                                        expected.extend_from_slice(
                                            match (
                                                sample(x, sw, tw, ax, ratio.0),
                                                sample(y, sh, th, ay, ratio.1),
                                            ) {
                                                (Some(x), Some(y)) => {
                                                    let at = (y * sw as usize + x) * 4;
                                                    &input[at..at + 4]
                                                }
                                                _ => &bg,
                                            },
                                        );
                                    }
                                }
                                assert_eq!(
                                    actual, expected,
                                    "{mode:?} anchor {ax},{ay}: {sw}x{sh}->{tw}x{th}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn fit_into_preserves_output_on_invalid_length() {
    use wallpaper_surface_sdk::{FitOptions, fit_rgba_into};
    let input = pixels(&[1, 2]);
    let mut output = [0x88; 8];
    assert_eq!(
        fit_rgba_into(
            e(2, 1),
            &input[..7],
            e(1, 2),
            &mut output,
            FitOptions::default()
        ),
        Err(Error::FrameLength)
    );
    assert_eq!(output, [0x88; 8]);
}

#[test]
fn browser_display_goldens_are_exact_portable_rust_fit_then_grade() {
    use wallpaper_surface_sdk::{Anchor, FitMode, FitOptions, ImageGrade, fit_rgba};
    let source = [
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 155, 105, 55, 255, 20, 40, 60, 255, 70, 90,
        110, 255, 128, 128, 128, 255, 250, 200, 150, 255,
    ];
    let zero = [0, 0, 0, 0];
    let cases = [
        ("cover", FitMode::Cover, 0, 500, 2, 2, 0, 1000, 1000, zero),
        (
            "cover",
            FitMode::Cover,
            1000,
            500,
            2,
            2,
            0,
            1000,
            1000,
            zero,
        ),
        ("cover", FitMode::Cover, 500, 500, 3, 3, 0, 1000, 1000, zero),
        (
            "contain",
            FitMode::Contain,
            500,
            500,
            4,
            5,
            0,
            1000,
            1000,
            [15, 35, 55, 128],
        ),
        (
            "contain",
            FitMode::Contain,
            500,
            1000,
            4,
            5,
            0,
            1000,
            1000,
            [11, 22, 33, 0],
        ),
        (
            "stretch",
            FitMode::Stretch,
            17,
            933,
            3,
            5,
            0,
            1000,
            1000,
            zero,
        ),
        (
            "native",
            FitMode::Native,
            1000,
            1000,
            6,
            3,
            -500,
            2000,
            2000,
            [35, 75, 115, 128],
        ),
        ("native", FitMode::Native, 0, 0, 3, 1, 400, 2000, 3000, zero),
        (
            "stretch",
            FitMode::Stretch,
            500,
            500,
            4,
            2,
            0,
            1000,
            0,
            zero,
        ),
        (
            "stretch",
            FitMode::Stretch,
            500,
            500,
            4,
            2,
            0,
            0,
            65535,
            zero,
        ),
        (
            "stretch",
            FitMode::Stretch,
            500,
            500,
            4,
            2,
            1000,
            65535,
            65535,
            zero,
        ),
        (
            "stretch",
            FitMode::Stretch,
            500,
            500,
            4,
            2,
            -1000,
            65535,
            65535,
            zero,
        ),
        (
            "cover",
            FitMode::Cover,
            333,
            666,
            31,
            17,
            0,
            1000,
            1000,
            zero,
        ),
    ];
    fn bytes(values: &[u8]) -> String {
        format!(
            "[{}]",
            values
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(",")
        )
    }
    let mut records = Vec::new();
    for (name, mode, ax, ay, width, height, brightness, contrast, saturation, background) in cases {
        let mut pixels = fit_rgba(
            e(4, 2),
            &source,
            e(width, height),
            FitOptions {
                mode,
                anchor: Anchor::new(ax, ay).unwrap(),
                background,
            },
        )
        .unwrap();
        ImageGrade::new(brightness, contrast, saturation)
            .unwrap()
            .apply_rgba8(&mut pixels)
            .unwrap();
        records.push(format!(
            r#"{{"width":{width},"height":{height},"options":{{"fit":{{"mode":"{name}","anchor":{{"horizontal":{ax},"vertical":{ay}}},"background":{}}},"grade":{{"brightness":{brightness},"contrast":{contrast},"saturation":{saturation}}}}},"pixels":{}}}"#,
            bytes(&background), bytes(&pixels)
        ));
    }
    let json = format!(
        r#"{{"source":{{"width":4,"height":2,"pixels":{}}},"cases":[{}]}}"#,
        bytes(&source),
        records.join(",")
    );
    assert_eq!(json, include_str!("display-goldens.json").trim());
}

#[test]
fn browser_wide_rational_fit_diagnostic_matches_rust_nearest_samples() {
    use wallpaper_surface_sdk::{Anchor, FitMode, FitOptions, fit_rgba};
    let (sw, sh, width, height) = (4000, 1079, 4001, 1081);
    let mut source = Vec::with_capacity((sw * sh * 4) as usize);
    for y in 0..sh {
        for x in 0..sw {
            source.extend([x as u8, (x >> 8) as u8, y as u8, 255]);
        }
    }
    let actual = fit_rgba(
        e(sw, sh),
        &source,
        e(width, height),
        FitOptions {
            mode: FitMode::Cover,
            anchor: Anchor::new(667, 667).unwrap(),
            background: [0; 4],
        },
    )
    .unwrap();
    let index = |s: u32, t: u32, p: u32| {
        ((2 * (i64::from(s) * 1081 - i64::from(t) * 1079) * 667 + i64::from(2 * p + 1) * 1079000)
            / 2162000) as u32
    };
    let py = height / 2;
    let sy = index(sh, height, py);
    let row = &actual[(py * width * 4) as usize..((py + 1) * width * 4) as usize];
    for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
        let sx = index(sw, width, x as u32);
        assert_eq!(pixel, &[sx as u8, (sx >> 8) as u8, sy as u8, 255]);
    }
    // Float32 estimation can be one source texel high here. The exact
    // quotient proof must correct that before sampling, independent of GPU.
    assert_eq!(index(sw, width, 2578), 2577);
    assert_eq!(
        (831807_f32 / 1081000.0 + 2578.0 * (1079000_f32 / 1081000.0)).floor() as u32,
        2574
    );
}
