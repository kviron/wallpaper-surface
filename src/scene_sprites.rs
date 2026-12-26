//! Explicit authored texture-sprite atlas import. Default shared scene playhead.
use super::{
    AssetBudget, AssetError, AssetStats, PlainShaderGrant, resolve_flat_assets_impl,
    scene_transforms::prepare_placements,
};
use crate::{
    dynamics::Binding,
    package::Package,
    scene::Scene,
    scene_json::{FontGrant, JsonBudget, build_scene_with_sprite_geometry},
};
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug)]
pub struct SpriteImportBudget {
    pub atlases: usize,
    pub frames: usize,
    pub table_bytes: usize,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpriteImportStats {
    pub atlases: usize,
    pub frames: usize,
    pub table_bytes: usize,
}
/// One atlas decoded per exact texture asset path, all layers using it share
/// frame selection from the Scene playhead. Optional literal image transforms
/// apply to the frame rectangle, not the whole atlas. Unknown/dynamic sprite
/// controls, arbitrary shader effects and particle integration are excluded.
#[allow(clippy::too_many_arguments)]
pub fn import_animated_flat_package(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    sprite_budget: SpriteImportBudget,
    shaders: &[PlainShaderGrant<'_>],
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
) -> Result<(Scene, AssetStats, SpriteImportStats), AssetError> {
    let mut resolved = resolve_flat_assets_impl(
        package,
        scene_budget,
        asset_budget,
        shaders,
        fonts,
        Some(sprite_budget),
        None,
    )?;
    let placements = prepare_placements(&mut resolved)?;
    let scene = build_scene_with_sprite_geometry(
        resolved.layout,
        resolved.objects,
        resolved.model_ids,
        resolved.resources,
        fonts,
        bindings,
        &BTreeMap::new(),
        &placements,
        &resolved.sprites,
    )?;
    Ok((scene, resolved.stats, resolved.sprite_stats))
}
