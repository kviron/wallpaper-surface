//! Explicit review and preparation for inline script-bound scene properties.
//! No file lookup beyond the verified package's scene.json; no execution during inspection.
use super::{
    FlatImageGrant, FontGrant, ImportError, J, JsonBudget, build_import, done, read_layout,
    required,
};
use crate::{
    dynamics::{Binding, ClockInput},
    package::Package,
    runtime::{RuntimeBudget, UserValue},
    scene::{PatchProperty, PatchTarget, Scene},
    scene_script::{
        SceneScriptBudget, SceneScriptError,
        group::{ScriptGroup, ScriptMember},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::atomic::AtomicBool,
};

#[derive(Debug, PartialEq, Eq)]
pub enum ScriptPackageError {
    Import(ImportError),
    MissingScript,
    InvalidGrant,
    DuplicateGrant,
    Budget,
    Script(SceneScriptError),
}
impl From<ImportError> for ScriptPackageError {
    fn from(e: ImportError) -> Self {
        Self::Import(e)
    }
}
impl From<SceneScriptError> for ScriptPackageError {
    fn from(e: SceneScriptError) -> Self {
        Self::Script(e)
    }
}
impl std::fmt::Display for ScriptPackageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ScriptPackageError {}

/// The validated review inventory, ordered by authored layer and property.
/// Source is decoded inline JSON text, never an external filename.
pub struct ScriptReference {
    target: PatchTarget,
    source: String,
}
impl ScriptReference {
    pub fn target(&self) -> PatchTarget {
        self.target
    }
    pub fn source(&self) -> &str {
        &self.source
    }
    pub const fn manifest_path(&self) -> &'static str {
        "scene.json"
    }
}
/// Exact host review. The manifest slice must be borrowed from this very
/// package and source must equal the decoded bytes inspected for this target.
pub struct ScriptGrant<'a> {
    pub manifest_path: &'a str,
    pub manifest_bytes: &'a [u8],
    pub target: PatchTarget,
    pub source: &'a str,
    pub seed: u64,
}
/// Aggregate host grant, in addition to the per-Store sandbox and per-frame
/// callback/action/timer limits. Sum of admitted wasm caps must fit here.
pub struct ScriptPackageConfig {
    pub runtime: RuntimeBudget,
    pub sandbox: SceneScriptBudget,
    pub max_scripts: usize,
    pub total_wasm_memory_bytes: usize,
}
/// Non-executing review result. No public raw Scene or VM access.
pub struct ScriptPackagePlan<'a> {
    scene: Scene,
    manifest: &'a [u8],
    scripts: Vec<ScriptReference>,
}
/// Shared strict extraction, without source execution or a second JSON parse.
pub(super) fn split_script_bindings(
    objects: Vec<J>,
    grant_limit: usize,
    resource_grants: usize,
) -> Result<(Vec<J>, Vec<ScriptReference>), ScriptPackageError> {
    let mut scripts = Vec::new();
    let mut literals = Vec::new();
    let mut targets = BTreeSet::new();
    for object in objects {
        let mut object = object.object("objects item")?;
        let id = match object.get("id") {
            Some(J::Unsigned(n)) => *n,
            _ => return Err(ImportError::WrongType("id").into()),
        };
        // Every other dynamic property is still rejected by the existing literal parser.
        for (field, property) in [
            ("text", PatchProperty::Text),
            ("alpha", PatchProperty::Opacity),
        ] {
            if matches!(object.get(field), Some(J::Object(_))) {
                if property == PatchProperty::Opacity
                    && !matches!(object.get("visible"), Some(J::Bool(true)))
                {
                    return Err(ImportError::UnsupportedValue("hidden script opacity").into());
                }
                let mut bound = required(&mut object, field)?.object(field)?;
                let value = required(&mut bound, "value")?;
                let source = required(&mut bound, "script")?.string("script")?;
                done(bound)?;
                if source.trim().is_empty() {
                    return Err(ScriptPackageError::MissingScript);
                }
                let target = PatchTarget {
                    layer: id,
                    property,
                };
                if !targets.insert(target) {
                    return Err(ScriptPackageError::DuplicateGrant);
                }
                if resource_grants
                    .checked_add(scripts.len())
                    .and_then(|n| n.checked_add(1))
                    .is_none_or(|n| n > grant_limit)
                {
                    return Err(ScriptPackageError::Budget);
                }
                scripts.push(ScriptReference { target, source });
                // The initial literal must independently pass the existing strict scene validation.
                object.insert(field.into(), value);
            }
        }
        literals.push(J::Object(object));
    }
    if scripts.is_empty() {
        return Err(ScriptPackageError::MissingScript);
    }
    Ok((literals, scripts))
}

impl<'a> ScriptPackagePlan<'a> {
    pub(super) fn from_validated_scene(
        scene: Scene,
        manifest: &'a [u8],
        scripts: Vec<ScriptReference>,
    ) -> Self {
        Self {
            scene,
            manifest,
            scripts,
        }
    }

    pub fn inspect(
        package: &Package<'a>,
        budget: JsonBudget,
        images: Vec<FlatImageGrant<'_>>,
        fonts: &[FontGrant<'_>],
        bindings: Vec<Binding>,
    ) -> Result<Self, ScriptPackageError> {
        let manifest = package
            .asset("scene.json")
            .ok_or(ImportError::MissingScene)?;
        let (layout, objects) = read_layout(package, budget)?;
        let resource_grants = images
            .len()
            .checked_add(fonts.len())
            .ok_or(ScriptPackageError::Budget)?;
        let (literals, scripts) = split_script_bindings(objects, budget.grants, resource_grants)?;
        let scene = build_import(package, layout, literals, images, fonts, bindings)?;
        Ok(Self {
            scene,
            manifest,
            scripts,
        })
    }
    pub fn manifest_bytes(&self) -> &'a [u8] {
        self.manifest
    }
    pub fn scripts(&self) -> &[ScriptReference] {
        &self.scripts
    }
    /// Explicit approval of every discovered binding. Validates all grants
    /// and aggregate bounds before constructing any Store / evaluating source.
    /// Must be called off the rendering/UI thread.
    pub fn prepare(
        mut self,
        grants: &[ScriptGrant<'_>],
        properties: BTreeMap<String, UserValue>,
        initial: ClockInput,
        config: ScriptPackageConfig,
        cancel: &AtomicBool,
    ) -> Result<PreparedScriptScene, ScriptPackageError> {
        if self.scripts.len() > config.max_scripts
            || self
                .scripts
                .len()
                .checked_mul(config.sandbox.wasm_memory_bytes)
                .is_none_or(|n| n > config.total_wasm_memory_bytes)
        {
            return Err(ScriptPackageError::Budget);
        }
        if grants.len() != self.scripts.len() {
            return Err(ScriptPackageError::InvalidGrant);
        }
        let mut by_target = BTreeMap::new();
        for grant in grants {
            if grant.manifest_path != "scene.json"
                || !std::ptr::eq(grant.manifest_bytes, self.manifest)
            {
                return Err(ScriptPackageError::InvalidGrant);
            }
            if by_target.insert(grant.target, grant).is_some() {
                return Err(ScriptPackageError::DuplicateGrant);
            }
        }
        let mut sources = Vec::new();
        let mut targets = Vec::new();
        for script in &self.scripts {
            let grant = by_target
                .get(&script.target)
                .ok_or(ScriptPackageError::InvalidGrant)?;
            if grant.source != script.source {
                return Err(ScriptPackageError::InvalidGrant);
            }
            if script.source.len() > config.sandbox.input_bytes as usize
                || script.source.as_bytes().contains(&0)
            {
                return Err(ScriptPackageError::Budget);
            }
            sources.push(ScriptMember {
                target: script.target,
                source: &script.source,
                seed: grant.seed,
            });
            targets.push(script.target);
        }
        let grant = self
            .scene
            .grant_patches(&targets, config.runtime.text_bytes)
            .map_err(SceneScriptError::Scene)?;
        let scripts = ScriptGroup::new(
            &self.scene,
            grant,
            properties,
            &sources,
            initial,
            config.runtime,
            config.sandbox,
            cancel,
        )?;
        Ok(PreparedScriptScene {
            scene: self.scene,
            scripts,
        })
    }
}
/// Cannot be manufactured from arbitrary scene/source. Owns the grant and all
/// instantiated Stores until moved into a headless ScriptedSceneSession.
pub struct PreparedScriptScene {
    pub(crate) scene: Scene,
    pub(crate) scripts: ScriptGroup,
}
impl PreparedScriptScene {
    pub fn is_active(&self) -> bool {
        self.scripts.is_active()
    }
    pub fn revoke(&mut self) {
        self.scripts.close();
    }
}
