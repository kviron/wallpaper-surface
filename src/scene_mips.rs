//! Explicit authored texture mip-chain admission for CPU level-zero rendering.
use super::{
    AssetBudget, AssetError, AssetStats, PlainShaderGrant, resolve_flat_assets_impl,
    scene_transforms::prepare_placements,
};
use crate::{
    dynamics::Binding,
    package::Package,
    scene::Scene,
    scene_json::{FontGrant, JsonBudget, build_scene_with_geometry},
};
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug)]
pub struct MipImportBudget {
    pub chains: usize,
    pub levels: usize,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MipImportStats {
    pub chains: usize,
    pub levels: usize,
    pub stored_all_levels: usize,
}
/// Validates each complete/partial mip chain but CPU reference decodes only
/// base level. All other levels remain available via TextureMipChain for a
/// future GPU backend; no trilinear or automatic LOD sampling is implied.
pub fn import_mipped_flat_package(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    mip_budget: MipImportBudget,
    shaders: &[PlainShaderGrant<'_>],
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
) -> Result<(Scene, AssetStats, MipImportStats), AssetError> {
    let mut resolved = resolve_flat_assets_impl(
        package,
        scene_budget,
        asset_budget,
        shaders,
        fonts,
        None,
        Some(mip_budget),
    )?;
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
    Ok((scene, resolved.stats, resolved.mip_stats))
}
