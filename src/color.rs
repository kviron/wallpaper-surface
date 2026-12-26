/// Display-referred grading of tightly packed, straight-alpha RGBA8.
/// The three controls use integral thousandths; no OS, shader, or float rounding.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ImageGrade {
    brightness: i16,
    contrast: u16,
    saturation: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GradeError {
    BrightnessOutOfRange,
    IncompleteRgbaPixel,
}
impl std::fmt::Display for GradeError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{self:?}")
    }
}
impl std::error::Error for GradeError {}

impl Default for ImageGrade {
    fn default() -> Self {
        Self::IDENTITY
    }
}
impl ImageGrade {
    pub const IDENTITY: Self = Self {
        brightness: 0,
        contrast: 1000,
        saturation: 1000,
    };

    /// Brightness: [-1000,1000], endpoints black/white; 0 preserves brightness.
    /// Contrast and saturation: 1000 = unchanged, 0 = flat/desaturated.
    /// Gains may exceed 1000; output is clipped to the RGBA8 gamut at the end.
    pub fn new(brightness: i16, contrast: u16, saturation: u16) -> Result<Self, GradeError> {
        if !(-1000..=1000).contains(&brightness) {
            return Err(GradeError::BrightnessOutOfRange);
        }
        Ok(Self {
            brightness,
            contrast,
            saturation,
        })
    }

    #[cfg(all(feature = "native-gpu", not(target_arch = "wasm32")))]
    pub(crate) fn parameters(self) -> (i16, u16, u16) {
        (self.brightness, self.contrast, self.saturation)
    }
    /// Apply to complete pixels in place. Length errors are detected before
    /// any write. Every alpha byte survives exactly, including zero and 255.
    pub fn apply_rgba8(self, rgba: &mut [u8]) -> Result<(), GradeError> {
        if !rgba.len().is_multiple_of(4) {
            return Err(GradeError::IncompleteRgbaPixel);
        }
        if self == Self::IDENTITY {
            return Ok(());
        }
        let brightness = i64::from(self.brightness);
        let keep = 1000 - brightness.abs();
        let white = brightness.max(0) * 255 * 2_000_000;
        let contrast = i64::from(self.contrast);
        let saturation = i64::from(self.saturation);
        // All intermediate values fit i64 for u8 samples and u16 gains. Only
        // the final output is clipped. Round nonnegative samples half-up.
        for pixel in rgba.as_chunks_mut::<4>().0 {
            let [r, g, b, _] = *pixel;
            let luma = (54 * i64::from(r) + 183 * i64::from(g) + 19 * i64::from(b) + 128) / 256;
            for channel in &mut pixel[..3] {
                let saturated = luma * 1000 + (i64::from(*channel) - luma) * saturation;
                let contrasted = 255_000_000 + (2 * saturated - 255_000) * contrast;
                let value = contrasted * keep + white;
                *channel = ((value + 1_000_000_000) / 2_000_000_000).clamp(0, 255) as u8;
            }
        }
        Ok(())
    }
}
