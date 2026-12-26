//! Combined exact package-local material and authored inline script admission.
//! Existing source-local static effect and image-transform semantics only.
use super::{
    AssetBudget, AssetError, AssetStats, PlainShaderGrant, resolve_flat_assets,
    scene_effects::{self, EffectBudget, EffectGrant, ImportStats},
    scene_transforms::prepare_placements,
};
use crate::{
    dynamics::Binding,
    package::Package,
    scene_json::{
        FontGrant, ImportError, JsonBudget, build_scene_with_geometry,
        script_package::{ScriptPackageError, ScriptPackagePlan, split_script_bindings},
    },
};

#[derive(Debug, PartialEq, Eq)]
pub enum ScriptedAssetError {
    Asset(AssetError),
    Effect(scene_effects::Error),
    Script(ScriptPackageError),
    Budget,
}
impl From<AssetError> for ScriptedAssetError {
    fn from(e: AssetError) -> Self {
        Self::Asset(e)
    }
}
impl From<ImportError> for ScriptedAssetError {
    fn from(e: ImportError) -> Self {
        Self::Asset(e.into())
    }
}
impl From<scene_effects::Error> for ScriptedAssetError {
    fn from(e: scene_effects::Error) -> Self {
        Self::Effect(e)
    }
}
impl From<ScriptPackageError> for ScriptedAssetError {
    fn from(e: ScriptPackageError) -> Self {
        Self::Script(e)
    }
}
impl std::fmt::Display for ScriptedAssetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ScriptedAssetError {}

/// One exact manifest parse, real model→material→TEX resolution, reviewed
/// source-local static effect stacks (baked once/deduplicated), and explicit
/// existing literal 2D transforms. Script inventory and plan are non-executing;
/// later prepare still requires all exact manifest/path/target/source grants.
/// No manually flattened image grant, arbitrary shaders, meshes, sprite/mip or
/// encoded texture extensions, dynamic effect parameters, or external lookup.
#[allow(clippy::too_many_arguments)]
pub fn inspect_scripted_material_package<'a>(
    package: &Package<'a>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    effect_budget: EffectBudget,
    shaders: &[PlainShaderGrant<'_>],
    effects: &[EffectGrant<'_>],
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
) -> Result<(ScriptPackagePlan<'a>, AssetStats, ImportStats), ScriptedAssetError> {
    let resource_grants = shaders
        .len()
        .checked_add(effects.len())
        .and_then(|n| n.checked_add(fonts.len()))
        .ok_or(ScriptedAssetError::Budget)?;
    if resource_grants > scene_budget.grants || effects.len() > effect_budget.grants {
        return Err(ScriptedAssetError::Budget);
    }
    let manifest = package
        .asset("scene.json")
        .ok_or(ImportError::MissingScene)?;
    let effect_grants = scene_effects::validate_effect_grants(package, effects)?;
    let mut resolved = resolve_flat_assets(package, scene_budget, asset_budget, shaders, fonts)?;
    // Extract the exact inline source from the already parsed manifest. Check
    // combined grant count before any static effect baking or script preparation.
    let (objects, scripts) = split_script_bindings(
        std::mem::take(&mut resolved.objects),
        scene_budget.grants,
        resource_grants,
    )?;
    resolved.objects = objects;
    let (overrides, effect_stats) = scene_effects::bake_static_effects(
        package,
        &mut resolved,
        asset_budget,
        effect_budget,
        &effect_grants,
    )?;
    let placements = prepare_placements(&mut resolved)?;
    let scene = build_scene_with_geometry(
        resolved.layout,
        resolved.objects,
        resolved.model_ids,
        resolved.resources,
        fonts,
        bindings,
        &overrides,
        &placements,
    )?;
    Ok((
        ScriptPackagePlan::from_validated_scene(scene, manifest, scripts),
        resolved.stats,
        effect_stats,
    ))
}
