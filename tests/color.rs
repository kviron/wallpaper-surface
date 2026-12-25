use wallpaper_surface_sdk::{GradeError, ImageGrade};

#[test]
fn identity_preserves_every_byte() {
    let source = (0..=255).rev().collect::<Vec<u8>>();
    let mut image = source.clone();
    ImageGrade::default().apply_rgba8(&mut image).unwrap();
    assert_eq!(image, source);
}
#[test]
fn brightness_exposes_a_single_black_or_white_mix_not_two_overlays() {
    let source = [40, 100, 200, 17, 0, 255, 127, 0];
    for (brightness, expect) in [
        (-1000, [0, 0, 0, 17, 0, 0, 0, 0]),
        (-500, [20, 50, 100, 17, 0, 128, 64, 0]),
        (500, [148, 178, 228, 17, 128, 255, 191, 0]),
        (1000, [255, 255, 255, 17, 255, 255, 255, 0]),
    ] {
        let mut pixels = source;
        ImageGrade::new(brightness, 1000, 1000)
            .unwrap()
            .apply_rgba8(&mut pixels)
            .unwrap();
        assert_eq!(pixels, expect);
    }
}
#[test]
fn saturation_then_contrast_then_brightness_clips_only_once() {
    let mut rgb = [255, 0, 0, 3, 0, 255, 0, 4, 0, 0, 255, 5];
    ImageGrade::new(0, 1000, 0)
        .unwrap()
        .apply_rgba8(&mut rgb)
        .unwrap();
    assert_eq!(rgb, [54, 54, 54, 3, 182, 182, 182, 4, 19, 19, 19, 5]);
    let mut p = [255, 128, 0, 255];
    ImageGrade::new(0, 0, 65535)
        .unwrap()
        .apply_rgba8(&mut p)
        .unwrap();
    assert_eq!(p, [128, 128, 128, 255]);
    let mut p = [155, 105, 55, 77]; // integer luma: 112
    ImageGrade::new(-500, 2000, 2000)
        .unwrap()
        .apply_rgba8(&mut p)
        .unwrap();
    assert_eq!(p, [134, 34, 0, 77]);
    ImageGrade::new(1000, u16::MAX, u16::MAX)
        .unwrap()
        .apply_rgba8(&mut p)
        .unwrap();
    assert_eq!(p, [255, 255, 255, 77]);
}
#[test]
fn rejects_invalid_controls_and_partial_pixels_without_modifying_input() {
    assert_eq!(
        ImageGrade::new(1001, 1000, 1000),
        Err(GradeError::BrightnessOutOfRange)
    );
    assert_eq!(
        ImageGrade::new(-1001, 1000, 1000),
        Err(GradeError::BrightnessOutOfRange)
    );
    let mut p = [22, 44, 66, 100, 1];
    let prior = p;
    assert_eq!(
        ImageGrade::new(400, 2000, 3000)
            .unwrap()
            .apply_rgba8(&mut p),
        Err(GradeError::IncompleteRgbaPixel)
    );
    assert_eq!(prior, p);
}
