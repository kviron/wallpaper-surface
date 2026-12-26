//! Literal authored user bindings for text, opacity and visibility. No JS or project UI.
use super::{
    AssetBudget, AssetError, AssetStats, PlainShaderGrant, ResolvedFlat, resolve_flat_assets,
};
use crate::{
    dynamics::{Binding, ClockInput, LayerPatch, NumericField, Tick, Timing},
    package::Package,
    scene::{PatchGrant, PatchProperty, PatchTarget, Scene, SceneError},
    scene_json::{FontGrant, ImportError, J, JsonBudget, build_scene, done, normalized, required},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Text { max_utf8_bytes: usize },
    Opacity { min: f64, max: f64 },
    Visibility,
}
/// Host supplies the approved property key/type/range. No arbitrary author
/// command, link, path, persisted preferences or inferred project.json schema.
pub struct PropertyGrant<'a> {
    pub key: &'a str,
    pub kind: Kind,
}
#[derive(Clone, Copy, Debug)]
pub struct PropertyBudget {
    pub targets: usize,
    pub updates: usize,
    /// Total UTF-8 bytes copied into one expanded update batch, including fanout.
    pub patch_text_bytes: usize,
}
#[derive(Clone, Copy, Debug)]
pub enum Value<'a> {
    Text(&'a str),
    Opacity(f64),
    Visibility(bool),
}
#[derive(Clone, Copy, Debug)]
pub struct Update<'a> {
    pub key: &'a str,
    pub value: Value<'a>,
}
#[derive(Clone, Copy, Debug)]
enum Target {
    Text(u64),
    Opacity(u64),
    Visibility { layer: u64, alpha: f64 },
}
impl Target {
    fn patch_target(self) -> PatchTarget {
        match self {
            Self::Text(layer) => PatchTarget {
                layer,
                property: PatchProperty::Text,
            },
            Self::Opacity(layer) | Self::Visibility { layer, .. } => PatchTarget {
                layer,
                property: PatchProperty::Opacity,
            },
        }
    }
}
struct Property {
    kind: Kind,
    targets: Vec<Target>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Asset(AssetError),
    Input(ImportError),
    Scene(SceneError),
    Budget,
    MissingGrant,
    DuplicateGrant,
    DuplicateUpdate,
    UnknownProperty,
    WrongKind,
    InvalidValue,
    ConflictingBinding,
    AllocationFailed,
}
impl From<AssetError> for Error {
    fn from(v: AssetError) -> Self {
        Self::Asset(v)
    }
}
impl From<ImportError> for Error {
    fn from(v: ImportError) -> Self {
        Self::Input(v)
    }
}
impl From<SceneError> for Error {
    fn from(v: SceneError) -> Self {
        Self::Scene(v)
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Error {}

/// One imported immutable source and exclusive grant for declared targets;
/// the host can render the borrowed Scene, not mutate or replace its bindings.
pub struct UserScene {
    scene: Scene,
    controller: PropertyController,
    closed: bool,
}
impl UserScene {
    pub fn scene(&self) -> &Scene {
        &self.scene
    }
    pub fn tick(&mut self, clock: ClockInput, tick: Tick) -> Result<Timing, SceneError> {
        self.scene.tick(clock, tick)
    }
    /// Validate every update and total fanout before applying a single atomic
    /// Scene patch batch. Defaults remain when no explicit host update arrives.
    pub fn update(&mut self, updates: &[Update<'_>]) -> Result<usize, Error> {
        if self.closed {
            return Err(SceneError::Closed.into());
        }
        self.controller.update(&mut self.scene, updates)
    }
    pub fn close(&mut self) {
        if !self.closed {
            self.controller.close();
            self.scene.close();
            self.closed = true;
        }
    }
}

pub(super) struct PropertyController {
    grant: Option<PatchGrant>,
    properties: BTreeMap<String, Property>,
    budget: PropertyBudget,
}
impl PropertyController {
    pub(super) fn update(&self, scene: &mut Scene, updates: &[Update<'_>]) -> Result<usize, Error> {
        if updates.len() > self.budget.updates {
            return Err(Error::Budget);
        }
        let mut keys = BTreeSet::new();
        let mut count = 0usize;
        let mut text_bytes = 0usize;
        for update in updates {
            if !keys.insert(update.key) {
                return Err(Error::DuplicateUpdate);
            }
            let property = self
                .properties
                .get(update.key)
                .ok_or(Error::UnknownProperty)?;
            validate_value(property.kind, update.value)?;
            count = count
                .checked_add(property.targets.len())
                .ok_or(Error::Budget)?;
            if let Value::Text(value) = update.value {
                text_bytes = text_bytes
                    .checked_add(
                        value
                            .len()
                            .checked_mul(property.targets.len())
                            .ok_or(Error::Budget)?,
                    )
                    .ok_or(Error::Budget)?;
            }
        }
        if count > self.budget.targets || text_bytes > self.budget.patch_text_bytes {
            return Err(Error::Budget);
        }
        if count == 0 {
            return Ok(0);
        }
        let mut patches = Vec::new();
        patches
            .try_reserve_exact(count)
            .map_err(|_| Error::AllocationFailed)?;
        for update in updates {
            let property = &self.properties[update.key];
            for target in &property.targets {
                let patch = match (*target, update.value) {
                    (Target::Text(layer), Value::Text(value)) => {
                        let mut text = String::new();
                        text.try_reserve_exact(value.len())
                            .map_err(|_| Error::AllocationFailed)?;
                        text.push_str(value);
                        LayerPatch::Text { layer, value: text }
                    }
                    (Target::Opacity(layer), Value::Opacity(value)) => LayerPatch::Numeric {
                        layer,
                        field: NumericField::Opacity,
                        value,
                    },
                    (Target::Visibility { layer, alpha }, Value::Visibility(visible)) => {
                        LayerPatch::Numeric {
                            layer,
                            field: NumericField::Opacity,
                            value: if visible { alpha } else { 0. },
                        }
                    }
                    _ => return Err(Error::WrongKind),
                };
                patches.push(patch);
            }
        }
        scene.apply_patches(
            self.grant.as_ref().ok_or(Error::ConflictingBinding)?,
            &patches,
        )?;
        Ok(count)
    }
    pub(super) fn close(&mut self) {
        if let Some(grant) = self.grant.take() {
            grant.revoke();
        }
        self.properties.clear();
    }
}
fn validate_value(kind: Kind, value: Value<'_>) -> Result<(), Error> {
    match (kind, value) {
        (Kind::Text { max_utf8_bytes }, Value::Text(value)) if value.len() <= max_utf8_bytes => {
            Ok(())
        }
        (Kind::Opacity { min, max }, Value::Opacity(value))
            if value.is_finite() && (min..=max).contains(&value) =>
        {
            Ok(())
        }
        (Kind::Visibility, Value::Visibility(_)) => Ok(()),
        (Kind::Text { .. }, Value::Text(_)) | (Kind::Opacity { .. }, Value::Opacity(_)) => {
            Err(Error::InvalidValue)
        }
        _ => Err(Error::WrongKind),
    }
}
fn unpack(value: J) -> Result<(Option<String>, J), Error> {
    match value {
        J::Object(mut object) => {
            let key = required(&mut object, "user")?.string("user")?;
            let fallback = required(&mut object, "value")?;
            done(object)?;
            if key.is_empty() {
                return Err(Error::InvalidValue);
            }
            Ok((Some(key), fallback))
        }
        literal => Ok((None, literal)),
    }
}
fn register(
    properties: &mut BTreeMap<String, Property>,
    targets: &mut Vec<PatchTarget>,
    budget: PropertyBudget,
    key: String,
    target: Target,
    fallback: Value<'_>,
) -> Result<(), Error> {
    let property = properties.get_mut(&key).ok_or(Error::MissingGrant)?;
    validate_value(property.kind, fallback)?;
    if targets.len() >= budget.targets {
        return Err(Error::Budget);
    }
    property.targets.push(target);
    targets.push(target.patch_target());
    Ok(())
}

/// Optional strict authored `{user,value}` binding adapter. Controls only text,
/// normalized opacity or checkbox visibility with literal authored alpha.
/// Opacity and visibility cannot compete for the same target. Other wrappers,
/// scripts, animations, effect stacks and particle objects remain unsupported.
#[allow(clippy::too_many_arguments)]
pub fn import_user_scene(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    property_budget: PropertyBudget,
    shaders: &[PlainShaderGrant<'_>],
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
    grants: &[PropertyGrant<'_>],
) -> Result<(UserScene, AssetStats), Error> {
    if shaders
        .len()
        .checked_add(fonts.len())
        .and_then(|n| n.checked_add(grants.len()))
        .is_none_or(|n| n > scene_budget.grants)
    {
        return Err(Error::Budget);
    }
    let mut resolved = resolve_flat_assets(package, scene_budget, asset_budget, shaders, fonts)?;
    let prepared = prepare_user_properties(&mut resolved, scene_budget, property_budget, grants)?;
    let mut scene = build_scene(
        resolved.layout,
        resolved.objects,
        resolved.model_ids,
        resolved.resources,
        fonts,
        bindings,
    )?;
    let controller = prepared.attach(&mut scene)?;
    Ok((
        UserScene {
            scene,
            controller,
            closed: false,
        },
        resolved.stats,
    ))
}

pub(super) struct PreparedProperties {
    properties: BTreeMap<String, Property>,
    targets: Vec<PatchTarget>,
    max_text: usize,
    budget: PropertyBudget,
}
impl PreparedProperties {
    pub(super) fn attach(mut self, scene: &mut Scene) -> Result<PropertyController, Error> {
        let grant = if self.targets.is_empty() {
            None
        } else {
            Some(scene.grant_patches(&self.targets, self.max_text)?)
        };
        self.properties
            .retain(|_, property| !property.targets.is_empty());
        Ok(PropertyController {
            grant,
            properties: self.properties,
            budget: self.budget,
        })
    }
}
pub(super) fn prepare_user_properties(
    resolved: &mut ResolvedFlat,
    scene_budget: JsonBudget,
    property_budget: PropertyBudget,
    grants: &[PropertyGrant<'_>],
) -> Result<PreparedProperties, Error> {
    let mut properties = BTreeMap::new();
    let mut max_text = 0;
    for g in grants {
        if g.key.is_empty() || g.key.len() > scene_budget.string_bytes {
            return Err(Error::InvalidValue);
        }
        match g.kind {
            Kind::Text { max_utf8_bytes } => max_text = max_text.max(max_utf8_bytes),
            Kind::Opacity { min, max }
                if !min.is_finite() || !max.is_finite() || min < 0. || max > 1. || min > max =>
            {
                return Err(Error::InvalidValue);
            }
            _ => {}
        }
        if properties
            .insert(
                g.key.to_owned(),
                Property {
                    kind: g.kind,
                    targets: Vec::new(),
                },
            )
            .is_some()
        {
            return Err(Error::DuplicateGrant);
        }
    }
    let mut targets = Vec::new();
    let mut initial_text = 0usize;
    for object in &mut resolved.objects {
        let J::Object(fields) = object else {
            return Err(ImportError::WrongType("objects item").into());
        };
        let layer = match fields.get("id") {
            Some(J::Unsigned(id)) => *id,
            _ => return Err(ImportError::WrongType("id").into()),
        };
        let (visible_key, visible_value) = unpack(required(fields, "visible")?)?;
        let visible = visible_value.boolean("visible")?;
        let (alpha_key, alpha_value) = unpack(required(fields, "alpha")?)?;
        let alpha = alpha_value.number("alpha")?;
        normalized(alpha, "alpha")?;
        if visible_key.is_some() && alpha_key.is_some() || alpha_key.is_some() && !visible {
            return Err(Error::ConflictingBinding);
        }
        if let Some(key) = visible_key {
            register(
                &mut properties,
                &mut targets,
                property_budget,
                key,
                Target::Visibility { layer, alpha },
                Value::Visibility(visible),
            )?;
        }
        if let Some(key) = alpha_key {
            register(
                &mut properties,
                &mut targets,
                property_budget,
                key,
                Target::Opacity(layer),
                Value::Opacity(alpha),
            )?;
        }
        fields.insert("visible".into(), J::Bool(visible));
        fields.insert("alpha".into(), J::Float(alpha));
        if let Some(value) = fields.remove("text") {
            let (key, value) = unpack(value)?;
            let text = value.string("text")?;
            if let Some(key) = key {
                initial_text = initial_text.checked_add(text.len()).ok_or(Error::Budget)?;
                if initial_text > property_budget.patch_text_bytes {
                    return Err(Error::Budget);
                }
                register(
                    &mut properties,
                    &mut targets,
                    property_budget,
                    key,
                    Target::Text(layer),
                    Value::Text(&text),
                )?;
            }
            fields.insert("text".into(), J::String(text));
        }
    }
    Ok(PreparedProperties {
        properties,
        targets,
        max_text,
        budget: property_budget,
    })
}
