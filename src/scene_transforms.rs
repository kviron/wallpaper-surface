//! Literal 2D image placement subset: exact-pixel origin, nine pivots,
//! positive scale, Z right-angle rotations and tint. No arbitrary geometry.
use super::{
    AssetBudget, AssetError, AssetStats, PlainShaderGrant, ResolvedFlat, resolve_flat_assets,
};
use crate::{
    Extent,
    dynamics::Binding,
    package::Package,
    scene::{ImagePlacement, Scene},
    scene_json::{
        FontGrant, ImportError, J, JsonBudget, build_scene_with_geometry, integer, normalized,
        required, triple,
    },
};
use std::collections::BTreeMap;

fn scaled_size(source: u32, scale: f64) -> Result<u32, ImportError> {
    let n = f64::from(source) * scale;
    if !n.is_finite() || n < 1. || n > f64::from(u32::MAX) || n.fract() != 0. {
        return Err(ImportError::UnsupportedValue("scale"));
    }
    Ok(n as u32)
}
fn pivot(alignment: &str) -> Result<[f64; 2], ImportError> {
    Ok(match alignment {
        "topleft" => [0., 0.],
        "top" => [0.5, 0.],
        "topright" => [1., 0.],
        "right" => [1., 0.5],
        "bottomright" => [1., 1.],
        "bottom" => [0.5, 1.],
        "bottomleft" => [0., 1.],
        "left" => [0., 0.5],
        "center" => [0.5, 0.5],
        _ => return Err(ImportError::UnsupportedValue("alignment")),
    })
}

/// Lower each explicit image transform to top-left positioning and a typed
/// sampling placement. Original resource identity and decoded texture flags
/// remain authoritative. Baked effects preserve the same source dimensions.
pub(super) fn prepare_placements(
    resolved: &mut ResolvedFlat,
) -> Result<Vec<ImagePlacement>, ImportError> {
    let mut placements = Vec::new();
    for value in &mut resolved.objects {
        let J::Object(fields) = value else {
            return Err(ImportError::WrongType("objects item"));
        };
        let Some(J::String(model)) = fields.get("image") else {
            continue;
        };
        // Text layer geometry remains on the pre-existing strict literal path.
        if fields.contains_key("text") {
            return Err(ImportError::UnsupportedValue("layer kind"));
        }
        let id = match fields.get("id") {
            Some(J::Unsigned(id)) => *id,
            _ => return Err(ImportError::WrongType("id")),
        };
        let source = *resolved
            .model_ids
            .get(model)
            .ok_or(ImportError::MissingImageGrant)?;
        let image = resolved
            .resources
            .get(usize::try_from(source).map_err(|_| ImportError::Budget)?)
            .ok_or(ImportError::MissingImageGrant)?;
        let source_extent = resolved
            .sprites
            .iter()
            .find(|binding| binding.resource == source)
            .map_or(image.extent, |binding| binding.timeline.frame_extent());
        let sampling = *resolved
            .sampling
            .get(&source)
            .ok_or(ImportError::MissingImageGrant)?;
        let origin = triple(required(fields, "origin")?, "origin")?;
        if origin[2] != 0. {
            return Err(ImportError::UnsupportedValue("origin"));
        }
        let scale = match fields.remove("scale") {
            None => [1.; 3],
            Some(v) => triple(v, "scale")?,
        };
        if scale[2] != 1. || scale[0] <= 0. || scale[1] <= 0. {
            return Err(ImportError::UnsupportedValue("scale"));
        }
        let w = scaled_size(source_extent.width(), scale[0])?;
        let h = scaled_size(source_extent.height(), scale[1])?;
        let scaled = Extent::new(w, h).map_err(|_| ImportError::UnsupportedValue("scale"))?;
        let angles = match fields.remove("angles") {
            None => [0.; 3],
            Some(v) => triple(v, "angles")?,
        };
        if angles[0] != 0.
            || angles[1] != 0.
            || angles[2].abs() > 9_007_199_254_740_992.
            || angles[2].fract() != 0.
        {
            return Err(ImportError::UnsupportedValue("angles"));
        }
        let q = match angles[2].rem_euclid(360.) {
            0. => 0,
            90. => 1,
            180. => 2,
            270. => 3,
            _ => return Err(ImportError::UnsupportedValue("angles")),
        };
        let [u, v] = pivot(&required(fields, "alignment")?.string("alignment")?)?;
        let (w, h) = (f64::from(w), f64::from(h));
        let (px, py) = (w * u, h * v);
        // Positive world Z rotation is counter-clockwise. In top-down pixel
        // coordinates (dx,dy) -> (dy,-dx) for a positive 90-degree rotation.
        let (left, top) = match q {
            0 => (-px, -py),
            1 => (-py, px - w),
            2 => (px - w, py - h),
            3 => (py - h, -px),
            _ => unreachable!(),
        };
        let x = integer(origin[0] + left, "origin")?;
        let y = integer(
            f64::from(resolved.layout.extent.height()) - origin[1] + top,
            "origin",
        )?;
        let world_y = i32::try_from(i64::from(resolved.layout.extent.height()) - i64::from(y))
            .map_err(|_| ImportError::UnsupportedValue("origin"))?;
        let tint = match fields.remove("color") {
            None => [255; 3],
            Some(value) => {
                let [r, g, b] = triple(value, "color")?;
                [
                    normalized(r, "color")?,
                    normalized(g, "color")?,
                    normalized(b, "color")?,
                ]
            }
        };
        if scaled != source_extent || q != 0 || tint != [255; 3] {
            placements.push(ImagePlacement {
                layer: id,
                scaled_extent: scaled,
                quarter_turns: q,
                sampling,
                tint,
            });
        }
        fields.insert("origin".into(), J::String(format!("{x} {world_y} 0")));
        fields.insert("alignment".into(), J::String("topleft".into()));
    }
    Ok(placements)
}
/// Explicit opt-in literal image transform import. The older flat importer
/// remains strict, including its initial identity/top-left-only behavior.
pub fn import_transformed_flat_package(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    shaders: &[PlainShaderGrant<'_>],
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
) -> Result<(Scene, AssetStats), AssetError> {
    let mut resolved = resolve_flat_assets(package, scene_budget, asset_budget, shaders, fonts)?;
    let placements = prepare_placements(&mut resolved)?;
    let scene = build_scene_with_geometry(
        resolved.layout,
        resolved.objects,
        resolved.model_ids,
        resolved.resources,
        fonts,
        bindings,
        &BTreeMap::new(),
        &placements,
    )?;
    Ok((scene, resolved.stats))
}
