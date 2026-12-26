//! Explicitly reviewed static authored effect references for literal image layers.
//! No inference from shader names, no shader code, no external asset lookup.
use super::{
    AssetBudget, AssetError, AssetStats, PlainShaderGrant, ResolvedFlat, resolve_flat_assets,
};
use crate::{
    ImageGrade,
    dynamics::Binding,
    effects::{EffectError, EffectExecutor, EffectPlan, Input, Node, Operation},
    package::Package,
    scene::{ImageResource, Scene},
    scene_json::{FontGrant, ImportError, J, JsonBudget, build_scene_with_images, done, required},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug)]
pub enum StaticEffect {
    Grade(ImageGrade),
    Blur(u32),
    Opacity(u8),
}
/// Host must review the exact effect document AND every transitive material,
/// shader, texture, override and resolution dependency to establish that the
/// same-size, source-local operation is equivalent. Path/token alone is never
/// proof. This adapter does not read or execute any of those dependencies.
pub struct EffectGrant<'a> {
    pub file: &'a str,
    pub file_bytes: &'a [u8],
    pub operation: StaticEffect,
}
#[derive(Clone, Copy, Debug)]
pub struct EffectBudget {
    pub instances: usize,
    pub grants: usize,
    /// Per-stack live target and scratch grant, separate from retained asset output.
    pub working_bytes: usize,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportStats {
    pub instances: usize,
    pub stacks_rendered: usize,
    pub stacks_reused: usize,
    pub live_passes: usize,
    pub owned_effect_bytes: usize,
    pub peak_working_bytes: usize,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Asset(AssetError),
    SceneInput(ImportError),
    Effect(EffectError),
    MissingEffect,
    MissingGrant,
    DuplicateGrant,
    ForeignGrant,
    UnsupportedPath,
    UnsupportedLayer,
    DuplicateId,
    Budget,
    AllocationFailed,
}
impl From<AssetError> for Error {
    fn from(v: AssetError) -> Self {
        Self::Asset(v)
    }
}
impl From<ImportError> for Error {
    fn from(v: ImportError) -> Self {
        Self::SceneInput(v)
    }
}
impl From<EffectError> for Error {
    fn from(v: EffectError) -> Self {
        Self::Effect(v)
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Error {}

fn path_ok(s: &str) -> bool {
    s.starts_with("effects/") && s.ends_with(".json")
}

/// Resolve exact package-local image resources, consume an authored `effects`
/// array in source order, and bake host-reviewed reference operations into new
/// immutable resources before ordinary alpha/layer composition. Dynamic or
/// override-bearing effect descriptors are refused. No effect file execution.
#[allow(clippy::too_many_arguments)] // Separate grants and limits are intentional trust boundaries.
pub fn import_static_effects(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    effect_budget: EffectBudget,
    shaders: &[PlainShaderGrant<'_>],
    effects: &[EffectGrant<'_>],
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
) -> Result<(Scene, AssetStats, ImportStats), Error> {
    let grant_count = shaders
        .len()
        .checked_add(fonts.len())
        .and_then(|n| n.checked_add(effects.len()))
        .ok_or(Error::Budget)?;
    if grant_count > scene_budget.grants || effects.len() > effect_budget.grants {
        return Err(Error::Budget);
    }
    let grants = validate_effect_grants(package, effects)?;
    let mut resolved = resolve_flat_assets(package, scene_budget, asset_budget, shaders, fonts)?;
    let (overrides, stats) =
        bake_static_effects(package, &mut resolved, asset_budget, effect_budget, &grants)?;
    let scene = build_scene_with_images(
        resolved.layout,
        resolved.objects,
        resolved.model_ids,
        resolved.resources,
        fonts,
        bindings,
        &overrides,
    )?;
    Ok((scene, resolved.stats, stats))
}

pub(super) fn validate_effect_grants<'a>(
    package: &Package<'_>,
    effects: &'a [EffectGrant<'a>],
) -> Result<BTreeMap<&'a str, StaticEffect>, Error> {
    let mut grants = BTreeMap::new();
    for g in effects {
        if !path_ok(g.file) {
            return Err(Error::UnsupportedPath);
        }
        let actual = package.asset(g.file).ok_or(Error::MissingEffect)?;
        if actual.is_empty() || !std::ptr::eq(actual, g.file_bytes) {
            return Err(Error::ForeignGrant);
        }
        if grants.insert(g.file, g.operation).is_some() {
            return Err(Error::DuplicateGrant);
        }
    }
    Ok(grants)
}

pub(super) fn bake_static_effects(
    package: &Package<'_>,
    resolved: &mut ResolvedFlat,
    asset_budget: AssetBudget,
    effect_budget: EffectBudget,
    grants: &BTreeMap<&str, StaticEffect>,
) -> Result<(BTreeMap<u64, u64>, ImportStats), Error> {
    let mut stats = ImportStats::default();
    let mut overrides = BTreeMap::new();
    let mut cache = BTreeMap::<(u64, Vec<String>), u64>::new();
    let mut ids = BTreeSet::new();
    for object in &mut resolved.objects {
        let J::Object(fields) = object else {
            return Err(ImportError::WrongType("objects item").into());
        };
        let id = match fields.get("id") {
            Some(J::Unsigned(id)) => *id,
            _ => return Err(ImportError::WrongType("id").into()),
        };
        if !ids.insert(id) {
            return Err(Error::DuplicateId);
        }
        let Some(stack) = fields.remove("effects") else {
            continue;
        };
        let J::Array(instances) = stack else {
            return Err(ImportError::WrongType("effects").into());
        };
        if instances.is_empty() {
            continue;
        }
        let Some(J::String(model)) = fields.get("image") else {
            return Err(Error::UnsupportedLayer);
        };
        if fields.contains_key("text") {
            return Err(Error::UnsupportedLayer);
        }
        let source = *resolved
            .model_ids
            .get(model)
            .ok_or(Error::UnsupportedLayer)?;
        stats.instances = stats
            .instances
            .checked_add(instances.len())
            .ok_or(Error::Budget)?;
        if stats.instances > effect_budget.instances {
            return Err(Error::Budget);
        }
        let mut effect_ids = BTreeSet::new();
        let mut active = Vec::new();
        let mut nodes = Vec::new();
        let mut input = Input::Source;
        for entry in instances {
            let mut item = entry.object("effect")?;
            let file = required(&mut item, "file")?.string("file")?;
            if !path_ok(&file) {
                return Err(Error::UnsupportedPath);
            }
            if package.asset(&file).is_none() {
                return Err(Error::MissingEffect);
            }
            let op = *grants.get(file.as_str()).ok_or(Error::MissingGrant)?;
            if let Some(id) = item.remove("id")
                && !effect_ids.insert(id.u64("id")?)
            {
                return Err(Error::DuplicateId);
            }
            if let Some(name) = item.remove("name") {
                name.string("name")?;
            }
            let visible = required(&mut item, "visible")?.boolean("visible")?;
            if let Some(passes) = item.remove("passes")
                && !passes.array("passes")?.is_empty()
            {
                return Err(ImportError::UnsupportedValue("effect pass overrides").into());
            }
            done(item)?;
            if !visible {
                continue;
            }
            let node_id = u64::try_from(nodes.len()).map_err(|_| Error::Budget)?;
            let operation = match op {
                StaticEffect::Grade(grade) => Operation::Grade { input, grade },
                StaticEffect::Blur(radius) => Operation::Blur { input, radius },
                StaticEffect::Opacity(opacity) => Operation::Opacity { input, opacity },
            };
            nodes.push(Node {
                id: node_id,
                operation,
            });
            input = Input::Node(node_id);
            active.push(file);
        }
        if nodes.is_empty() {
            continue;
        }
        let key = (source, active);
        if let Some(&cached) = cache.get(&key) {
            stats.stacks_reused += 1;
            overrides.insert(id, cached);
            continue;
        }
        let plan = EffectPlan::compile(&nodes, input, effect_budget.instances)?;
        let live = plan.stats().live_passes;
        if live == 0 {
            cache.insert(key, source);
            continue;
        }
        let source_image = resolved
            .resources
            .get(usize::try_from(source).map_err(|_| Error::Budget)?)
            .ok_or(Error::UnsupportedLayer)?;
        let extent = source_image.extent;
        let output_total = resolved
            .stats
            .owned_rgba_bytes
            .checked_add(stats.owned_effect_bytes)
            .and_then(|n| n.checked_add(extent.byte_len()))
            .ok_or(Error::Budget)?;
        if output_total > asset_budget.rgba_bytes {
            return Err(Error::Budget);
        }
        let work = plan.working_bytes(extent)?;
        // Both limits independently cover concurrently live allocations.
        if work > effect_budget.working_bytes {
            return Err(Error::Budget);
        }
        let mut executor = EffectExecutor::default();
        let output = executor.run(
            &plan,
            extent,
            &source_image.pixels,
            effect_budget.working_bytes,
        )?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(extent.byte_len())
            .map_err(|_| Error::AllocationFailed)?;
        pixels.extend_from_slice(output.pixels);
        let resource_id = u64::try_from(resolved.resources.len()).map_err(|_| Error::Budget)?;
        resolved.resources.push(ImageResource {
            id: resource_id,
            extent,
            pixels,
        });
        stats.owned_effect_bytes = stats
            .owned_effect_bytes
            .checked_add(extent.byte_len())
            .ok_or(Error::Budget)?;
        stats.peak_working_bytes = stats.peak_working_bytes.max(work);
        stats.live_passes = stats.live_passes.checked_add(live).ok_or(Error::Budget)?;
        stats.stacks_rendered += 1;
        cache.insert(key, resource_id);
        overrides.insert(id, resource_id);
    }
    Ok((overrides, stats))
}
