//! Optional simple host-granted outline font rasterization. No font discovery,
//! filesystem, author script, network, OS font fallback, or complex shaping.
use crate::{
    Extent,
    scene::{SceneError, TextMask, TextRasterizer},
};
use ab_glyph_rasterizer::{Point, Rasterizer, point};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicU64, Ordering},
};
use ttf_parser::{Face, GlyphId, OutlineBuilder};
#[derive(Clone, Copy, Debug)]
pub struct FontBudget {
    pub fonts: usize,
    pub font_bytes: usize,
    pub glyphs_per_run: usize,
    pub size_px: u32,
    pub width: u32,
    pub height: u32,
    /// Retained output mask bytes plus the largest single glyph raster grid.
    /// Layout metadata, parser internals and allocator overhead are separate.
    pub working_bytes: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontError {
    Budget,
    InvalidFont,
    MissingFont,
    MissingGlyph,
    UnsupportedText,
    InvalidMetrics,
    Allocation,
    RevisionExhausted,
}
impl std::fmt::Display for FontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for FontError {}
/// Host supplies trusted, rights-cleared font bytes. Grant only fonts reviewed
/// by the host; this is not a sandbox for arbitrary malicious font files.
/// `revision()` scopes the compositor glyph cache after replacement and
/// across font rasterizer instances in this process.
pub struct FontRasterizer {
    fonts: HashMap<u64, Box<[u8]>>,
    budget: FontBudget,
    bytes: usize,
    revision: u64,
}
#[derive(Clone, Copy)]
struct Placed {
    id: GlyphId,
    pen: f32,
    bounds: [i64; 4],
}
impl FontRasterizer {
    pub fn new(budget: FontBudget) -> Self {
        Self {
            fonts: HashMap::new(),
            budget,
            bytes: 0,
            revision: 0,
        }
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn retained_font_bytes(&self) -> usize {
        self.bytes
    }
    pub fn font_count(&self) -> usize {
        self.fonts.len()
    }
    /// Insert or explicitly replace an ID. Invalid replacement preserves the
    /// previous source and revision. No path or system font name is resolved.
    pub fn set_font(&mut self, id: u64, bytes: Vec<u8>) -> Result<(), FontError> {
        let count = self
            .fonts
            .len()
            .checked_add(usize::from(!self.fonts.contains_key(&id)))
            .ok_or(FontError::Budget)?;
        let n = bytes.len();
        let retained = self
            .bytes
            .checked_sub(self.fonts.get(&id).map_or(0, |v| v.len()))
            .and_then(|b| b.checked_add(n))
            .ok_or(FontError::Budget)?;
        if count > self.budget.fonts || retained > self.budget.font_bytes {
            return Err(FontError::Budget);
        }
        let face = Face::parse(&bytes, 0).map_err(|_| FontError::InvalidFont)?;
        if face.ascender() <= face.descender()
            || face.number_of_glyphs() == 0
            || face.tables().cmap.is_none()
            || face.tables().hmtx.is_none()
            || (face.tables().glyf.is_none() && face.tables().cff.is_none())
        {
            return Err(FontError::InvalidFont);
        }
        if !self.fonts.contains_key(&id) {
            self.fonts
                .try_reserve(1)
                .map_err(|_| FontError::Allocation)?;
        }
        let revision = next_revision()?;
        self.fonts.insert(id, bytes.into_boxed_slice());
        self.bytes = retained;
        self.revision = revision;
        Ok(())
    }
    pub fn remove_font(&mut self, id: u64) -> Result<bool, FontError> {
        if !self.fonts.contains_key(&id) {
            return Ok(false);
        }
        let revision = next_revision()?;
        let old = self.fonts.remove(&id).expect("owned font");
        self.bytes -= old.len();
        self.revision = revision;
        Ok(true)
    }
    /// One horizontal left-to-right line, basic ASCII and Cyrillic letters.
    /// Size is the typographic ascent-minus-descent height in pixels. Nominal
    /// line box plus ink overhang, no clipping, kerning/shaping or fallback.
    /// Empty/all-blank runs return None; missing glyphs are explicit errors.
    pub fn rasterize_checked(
        &self,
        id: u64,
        size_px: u32,
        text: &str,
    ) -> Result<Option<TextMask>, FontError> {
        let bytes = self.fonts.get(&id).ok_or(FontError::MissingFont)?;
        let face = Face::parse(bytes, 0).map_err(|_| FontError::InvalidFont)?;
        if size_px == 0 || size_px > self.budget.size_px || size_px > EXACT_COORD {
            return Err(FontError::Budget);
        }
        let mut count = 0usize;
        for c in text.chars() {
            if !matches!(c,' '..='~'|'\u{0400}'..='\u{045f}') {
                return Err(FontError::UnsupportedText);
            }
            count = count.checked_add(1).ok_or(FontError::Budget)?;
            if count > self.budget.glyphs_per_run {
                return Err(FontError::Budget);
            }
        }
        if count == 0 {
            return Ok(None);
        }
        let ascent = f32::from(face.ascender());
        let descent = f32::from(face.descender());
        let scale = size_px as f32 / (ascent - descent);
        let baseline = ascent * scale;
        if !valid(baseline) || !scale.is_finite() || scale <= 0.0 || ascent < 0.0 || descent > 0.0 {
            return Err(FontError::InvalidMetrics);
        }
        let mut min = [0i64, 0];
        let mut max = [0i64, i64::from(size_px)];
        let mut pen = 0.0f32;
        let mut peak = 0usize;
        let mut glyphs = Vec::<Placed>::new();
        glyphs
            .try_reserve_exact(count)
            .map_err(|_| FontError::Allocation)?;
        for c in text.chars() {
            let glyph_id = face
                .glyph_index(c)
                .filter(|id| id.0 != 0)
                .ok_or(FontError::MissingGlyph)?;
            if let Some(b) = face.glyph_bounding_box(glyph_id) {
                let l = coordinate((pen + f32::from(b.x_min) * scale).floor())?;
                let t = coordinate((baseline - f32::from(b.y_max) * scale).floor())?;
                let r = coordinate((pen + f32::from(b.x_max) * scale).ceil())?;
                let b = coordinate((baseline - f32::from(b.y_min) * scale).ceil())?;
                if r < l || b < t {
                    return Err(FontError::InvalidMetrics);
                }
                if r > l && b > t {
                    min[0] = min[0].min(l);
                    min[1] = min[1].min(t);
                    max[0] = max[0].max(r);
                    max[1] = max[1].max(b);
                    let grid = usize::try_from(r - l)
                        .ok()
                        .and_then(|w| w.checked_mul(usize::try_from(b - t).ok()?))
                        .and_then(|n| n.checked_add(4))
                        .and_then(|n| n.checked_mul(std::mem::size_of::<f32>()))
                        .ok_or(FontError::Budget)?;
                    peak = peak.max(grid);
                    if peak > self.budget.working_bytes {
                        return Err(FontError::Budget);
                    }
                    glyphs.push(Placed {
                        id: glyph_id,
                        pen,
                        bounds: [l, t, r, b],
                    });
                } else if c != ' ' {
                    return Err(FontError::MissingGlyph);
                }
            } else if c != ' ' {
                return Err(FontError::MissingGlyph);
            }
            let advance = f32::from(
                face.glyph_hor_advance(glyph_id)
                    .ok_or(FontError::InvalidMetrics)?,
            ) * scale;
            pen += advance;
            if !valid(pen) {
                return Err(FontError::InvalidMetrics);
            }
            max[0] = max[0].max(coordinate(pen.ceil())?);
            validate_box(min, max, self.budget)?;
        }
        if glyphs.is_empty() {
            return Ok(None);
        }
        let (width, height) = validate_box(min, max, self.budget)?;
        let extent = Extent::new(width, height).map_err(|_| FontError::Budget)?;
        let len = extent.byte_len() / 4;
        if len
            .checked_add(peak)
            .is_none_or(|n| n > self.budget.working_bytes)
        {
            return Err(FontError::Budget);
        }
        let mut coverage = Vec::new();
        coverage
            .try_reserve_exact(len)
            .map_err(|_| FontError::Allocation)?;
        coverage.resize(len, 0u8);
        for glyph in glyphs {
            let [l, t, r, b] = glyph.bounds;
            let w = (r - l) as usize;
            let h = (b - t) as usize;
            let x = (l - min[0]) as usize;
            let y = (t - min[1]) as usize;
            let mut raster = Rasterizer::new(w, h);
            let mut builder = GlyphBuilder {
                raster: &mut raster,
                scale,
                origin: [glyph.pen - l as f32, baseline - t as f32],
                start: None,
                last: None,
                bad: false,
            };
            if face.outline_glyph(glyph.id, &mut builder).is_none()
                || builder.bad
                || builder.last.is_some()
            {
                return Err(FontError::InvalidMetrics);
            }
            let mut bad = false;
            raster.for_each_pixel(|index, v| {
                let yy = y + index / w;
                let xx = x + index % w;
                if yy >= height as usize || xx >= width as usize || !v.is_finite() {
                    bad = true;
                    return;
                }
                let i = yy * width as usize + xx;
                let a = (v.clamp(0.0, 1.0) * 255.0).round() as u32;
                let old = u32::from(coverage[i]);
                coverage[i] = (old + (a * (255 - old) + 127) / 255) as u8;
            });
            if bad {
                return Err(FontError::InvalidMetrics);
            }
        }
        Ok(Some(TextMask { extent, coverage }))
    }
}
// A different FontRasterizer must never reuse a successful cache revision
// even if it registers the same font ID with different bytes. Local only;
// not a wall clock or a serialized scene identity.
static FONT_REVISION: AtomicU64 = AtomicU64::new(0);
fn next_revision() -> Result<u64, FontError> {
    let mut current = FONT_REVISION.load(Ordering::Relaxed);
    loop {
        let next = current.checked_add(1).ok_or(FontError::RevisionExhausted)?;
        match FONT_REVISION.compare_exchange_weak(
            current,
            next,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => return Ok(next),
            Err(actual) => current = actual,
        }
    }
}
// All f32 integer pixel coordinates are exactly representable here; this is
// arithmetic representability, not an arbitrary scene size cap.
const EXACT_COORD: u32 = 1 << 24;
fn valid(v: f32) -> bool {
    v.is_finite() && v.abs() <= EXACT_COORD as f32
}
fn coordinate(v: f32) -> Result<i64, FontError> {
    if !valid(v) || v.fract() != 0.0 {
        return Err(FontError::InvalidMetrics);
    }
    Ok(v as i64)
}
fn validate_box(min: [i64; 2], max: [i64; 2], budget: FontBudget) -> Result<(u32, u32), FontError> {
    let w = u32::try_from(max[0] - min[0]).map_err(|_| FontError::Budget)?;
    let h = u32::try_from(max[1] - min[1]).map_err(|_| FontError::Budget)?;
    if w > budget.width || h > budget.height || w > EXACT_COORD || h > EXACT_COORD {
        return Err(FontError::Budget);
    }
    Ok((w, h))
}
struct GlyphBuilder<'a> {
    raster: &'a mut Rasterizer,
    scale: f32,
    origin: [f32; 2],
    start: Option<Point>,
    last: Option<Point>,
    bad: bool,
}
impl GlyphBuilder<'_> {
    fn transform(&mut self, x: f32, y: f32) -> Point {
        let p = point(
            self.origin[0] + x * self.scale,
            self.origin[1] - y * self.scale,
        );
        if !valid(p.x) || !valid(p.y) {
            self.bad = true;
        }
        p
    }
}
impl OutlineBuilder for GlyphBuilder<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.last.is_some() {
            self.bad = true;
        }
        let p = self.transform(x, y);
        self.start = Some(p);
        self.last = Some(p);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.transform(x, y);
        if let Some(last) = self.last {
            if !self.bad {
                self.raster.draw_line(last, p);
            }
        } else {
            self.bad = true;
        }
        self.last = Some(p);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let c = self.transform(x1, y1);
        let p = self.transform(x, y);
        if let Some(last) = self.last {
            if !self.bad {
                self.raster.draw_quad(last, c, p);
            }
        } else {
            self.bad = true;
        }
        self.last = Some(p);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let c1 = self.transform(x1, y1);
        let c2 = self.transform(x2, y2);
        let p = self.transform(x, y);
        if let Some(last) = self.last {
            if !self.bad {
                self.raster.draw_cubic(last, c1, c2, p);
            }
        } else {
            self.bad = true;
        }
        self.last = Some(p);
    }
    fn close(&mut self) {
        if let (Some(last), Some(start)) = (self.last.take(), self.start.take()) {
            if !self.bad {
                self.raster.draw_line(last, start);
            }
        } else {
            self.bad = true;
        }
    }
}
impl TextRasterizer for FontRasterizer {
    fn rasterize(
        &mut self,
        font: u64,
        size_px: u32,
        text: &str,
    ) -> Result<Option<TextMask>, SceneError> {
        self.rasterize_checked(font, size_px, text).map_err(|e| {
            if e == FontError::Allocation {
                SceneError::AllocationFailed
            } else {
                SceneError::RasterFailure
            }
        })
    }
}
