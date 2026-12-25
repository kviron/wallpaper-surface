use wallpaper_surface_sdk::{Error, Extent, blur_rgba, blur_rgba_into};

#[test]
fn radius_zero_is_exact_and_errors_do_not_modify_destination() {
    let extent = Extent::new(2, 1).unwrap();
    let source = [255, 7, 91, 0, 10, 20, 30, 128];
    let mut destination = [111; 8];
    blur_rgba_into(&source, extent, 0, &mut destination).unwrap();
    assert_eq!(destination, source);
    assert_eq!(blur_rgba(&source, extent, 0).unwrap(), source);
    for radius in [0, 1, u32::MAX] {
        assert_eq!(
            blur_rgba_into(&source[..7], extent, radius, &mut destination),
            Err(Error::FrameLength)
        );
        assert_eq!(destination, source);
        let mut short = [111; 7];
        assert_eq!(
            blur_rgba_into(&source, extent, radius, &mut short),
            Err(Error::FrameLength)
        );
        assert_eq!(short, [111; 7]);
        assert_eq!(
            blur_rgba(&source[..7], extent, radius),
            Err(Error::FrameLength)
        );
    }
    assert!(matches!(Extent::new(0, 5), Err(Error::InvalidExtent)));
    assert!(matches!(Extent::new(5, 0), Err(Error::InvalidExtent)));
    assert!(matches!(
        Extent::new(u32::MAX, u32::MAX),
        Err(Error::InvalidExtent)
    ));
}

#[test]
fn clipped_edges_are_renormalized_without_edge_duplication() {
    let e = Extent::new(3, 1).unwrap();
    let pixels = [0, 0, 0, 255, 60, 120, 180, 255, 240, 240, 240, 255];
    let expected = [30, 60, 90, 255, 100, 120, 140, 255, 150, 180, 210, 255];
    assert_eq!(blur_rgba(&pixels, e, 1).unwrap(), expected);
    assert_eq!(
        blur_rgba(&pixels, Extent::new(1, 3).unwrap(), 1).unwrap(),
        expected
    );
}

#[test]
fn alpha_weighting_and_rounding_prevent_transparent_color_bleed() {
    let e = Extent::new(3, 1).unwrap();
    let pixels = [255, 0, 0, 255, 0, 255, 0, 0, 0, 0, 255, 128];
    assert_eq!(
        blur_rgba(&pixels, e, 1).unwrap(),
        [255, 0, 0, 128, 170, 0, 85, 128, 0, 0, 255, 64]
    );
    let sparse = [0, 200, 0, 1, 255, 0, 0, 0, 0, 0, 255, 0];
    assert_eq!(blur_rgba(&sparse, e, u32::MAX).unwrap(), [0; 12]);
}

#[test]
fn uniform_source_and_maximum_radius() {
    let e = Extent::new(4, 3).unwrap();
    let pixels = [61, 93, 159, 97].repeat(12);
    for radius in [1, 2, 3, 100, u32::MAX] {
        assert_eq!(blur_rgba(&pixels, e, radius).unwrap(), pixels);
    }
    let e = Extent::new(2, 2).unwrap();
    let pixels = [
        0, 0, 0, 255, 10, 20, 30, 255, 50, 60, 70, 255, 100, 80, 60, 255,
    ];
    assert_eq!(
        blur_rgba(&pixels, e, u32::MAX).unwrap(),
        [40, 40, 40, 255].repeat(4)
    );
}

#[test]
fn separable_rolling_sums_agree_with_naive_square_kernel() {
    for h in 1usize..=7 {
        for w in 1usize..=9 {
            let e = Extent::new(w as u32, h as u32).unwrap();
            let source: Vec<u8> = (0..w * h * 4)
                .map(|n| (((n * n + 37 * n + 17) ^ (n * 13)) % 256) as u8)
                .collect();
            for radius in 1usize..=10 {
                let actual = blur_rgba(&source, e, radius as u32).unwrap();
                let mut expected = Vec::new();
                for y in 0..h {
                    for x in 0..w {
                        let mut sum = [0u64; 4];
                        let mut count = 0u64;
                        for sy in y.saturating_sub(radius)..=(y + radius).min(h - 1) {
                            for sx in x.saturating_sub(radius)..=(x + radius).min(w - 1) {
                                let i = (sy * w + sx) * 4;
                                let a = source[i + 3] as u64;
                                for c in 0..3 {
                                    sum[c] += source[i + c] as u64 * a;
                                }
                                sum[3] += a;
                                count += 1;
                            }
                        }
                        let alpha = (sum[3] + count / 2) / count;
                        if alpha == 0 {
                            expected.extend_from_slice(&[0; 4]);
                        } else {
                            for &s in &sum[..3] {
                                expected.push(((s + sum[3] / 2) / sum[3]) as u8);
                            }
                            expected.push(alpha as u8);
                        }
                    }
                }
                assert_eq!(actual, expected, "{w}x{h} r={radius}");
            }
        }
    }
}

#[test]
fn packed_browser_blur_goldens_match_portable_rust_blur_fit_grade() {
    use wallpaper_surface_sdk::{Anchor, FitMode, FitOptions, ImageGrade, fit_rgba};
    let source = [
        255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 255, 128, 255, 255, 255, 1, 0, 0, 0, 255, 0, 255, 0, 255,
        255, 0, 255, 128, 0, 0, 0, 0, 255, 255, 0, 255, 0, 255, 255, 128, 0, 0, 0, 0, 255, 255,
        255, 255, 0, 0, 255, 1, 255, 0, 0, 128, 0, 0, 0, 0,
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
    let extent = Extent::new(5, 3).unwrap();
    let cases: Vec<_> = [0, 1, 2, u32::MAX]
        .into_iter()
        .map(|radius| {
            let pixels = blur_rgba(&source, extent, radius).unwrap();
            format!(r#"{{"radius":{radius},"pixels":{}}}"#, bytes(&pixels))
        })
        .collect();
    let blurred = blur_rgba(&source, extent, 1).unwrap();
    let mut fitted = fit_rgba(
        extent,
        &blurred,
        Extent::new(7, 5).unwrap(),
        FitOptions {
            mode: FitMode::Native,
            anchor: Anchor::new(500, 500).unwrap(),
            background: [15, 35, 55, 128],
        },
    )
    .unwrap();
    ImageGrade::new(-240, 1000, 1000)
        .unwrap()
        .apply_rgba8(&mut fitted)
        .unwrap();
    let (w, h) = (259u32, 257u32);
    let mut large = [255, 254, 253, 255].repeat((w * h) as usize);
    large[..4].copy_from_slice(&[0, 5, 8, 255]);
    let center = ((w * h / 2) * 4) as usize;
    large[center..center + 4].copy_from_slice(&[127, 23, 17, 0]);
    let weighted: u64 = large
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| u64::from(p[0]) * u64::from(p[3]))
        .sum();
    assert!(weighted > u64::from(u32::MAX));
    let result = blur_rgba(&large, Extent::new(w, h).unwrap(), u32::MAX).unwrap();
    let pixel = &result[..4];
    assert!(result.as_chunks::<4>().0.iter().all(|p| p == pixel));
    let json = format!(
        r#"{{"source":{{"width":5,"height":3,"pixels":{}}},"cases":[{}],"fitGrade":{{"width":7,"height":5,"pixels":{}}},"large":{{"width":{w},"height":{h},"pixel":{}}}}}"#,
        bytes(&source),
        cases.join(","),
        bytes(&fitted),
        bytes(pixel)
    );
    assert_eq!(json, include_str!("blur-goldens.json").trim());
}
