//! Versioned, explicitly reviewed source-local authored effect bindings.
//! No shader execution, token inference, external path or stock lookup.
use super::{
    AssetBudget, AssetError, AssetStats, PlainShaderGrant, ResolvedFlat,
    canonical_texture_reference, charge_json, material_path, resolve_flat_assets, texture_path,
};
use crate::{
    Extent,
    blur::blur_rgba_into_workspace,
    dynamics::Binding,
    effects::EffectError,
    mix_rgba,
    package::{Package, safe_path},
    scene::{ImageResource, ImageSampling, Scene},
    scene_json::{
        FontGrant, ImportError, J, JsonBudget, Map, build_scene_with_geometry, done, normalized,
        parse_counted, required, triple,
    },
    texture::{TextureAsset, TextureBudget},
};
use std::collections::{BTreeMap, BTreeSet};

/// Explicitly reviewed reference semantics, not an inference from shader token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskChannel {
    Red,
    Alpha,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewedOperation<'a> {
    /// Single current-image slot; literal normalized scalar, round to u8.
    Opacity { key: &'a str },
    /// Single current-image slot; literal integer pixel radius.
    Blur { key: &'a str },
    /// Current image and exact same-size incoming image; normalized weight.
    Mix { key: &'a str },
    /// Current, incoming image and mask in that exact order. Reviewer specifies
    /// constant tint name, optional default, channel and global weight.
    MaskedTintedMix {
        tint_key: &'a str,
        default_tint: Option<[u8; 3]>,
        channel: MaskChannel,
        weight_permille: u16,
    },
}
pub struct PassReview<'a> {
    pub material: &'a str,
    pub material_bytes: &'a [u8],
    pub shader: &'a str,
    pub operation: ReviewedOperation<'a>,
}
/// Exact package version, ordered pass identity and transitive review.
/// No arbitrary shader/source content is read by this adapter.
pub struct EffectReview<'a> {
    pub file: &'a str,
    pub file_bytes: &'a [u8],
    pub version: u64,
    pub passes: &'a [PassReview<'a>],
}
/// Exact resource authority is also scoped to a reviewed input role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureRole {
    Incoming,
    Mask,
    Both,
}
pub struct EffectTextureGrant<'a> {
    pub path: &'a str,
    pub bytes: &'a [u8],
    pub role: TextureRole,
}
#[derive(Clone, Copy, Debug)]
pub struct BoundEffectBudget {
    pub document: JsonBudget,
    pub document_bytes: usize,
    pub document_nodes: usize,
    pub grants: usize,
    pub instances: usize,
    /// All instance passes including hidden ones/cache hits.
    pub pass_bindings: usize,
    /// Per-stack peak logical work (two targets at most, plus blur scratch).
    pub working_bytes: usize,
    /// Cumulative logical output pixels of actual unique baked passes.
    pub pixel_passes: u128,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BoundEffectStats {
    pub instances: usize,
    pub pass_bindings: usize,
    pub stacks_rendered: usize,
    pub stacks_reused: usize,
    pub executed_passes: usize,
    pub pixel_passes: u128,
    pub retained_effect_bytes: usize,
    pub peak_working_bytes: usize,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Asset(AssetError),
    Input(ImportError),
    Effect(EffectError),
    Budget,
    MissingGrant,
    ForeignGrant,
    DuplicateGrant,
    DuplicateId,
    Unsupported(&'static str),
    Allocation,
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

#[derive(Clone, Copy)]
struct TextureInfo<'a> {
    bytes: &'a [u8],
    extent: Extent,
    role: TextureRole,
}
struct Reviews<'a> {
    effects: BTreeMap<&'a str, Vec<ReviewedOperation<'a>>>,
    textures: BTreeMap<&'a str, TextureInfo<'a>>,
}
struct DocumentWork {
    bytes: usize,
    nodes: usize,
}
impl DocumentWork {
    fn parse(
        &mut self,
        bytes: &[u8],
        mut budget: JsonBudget,
        assets: AssetBudget,
        stats: &mut AssetStats,
    ) -> Result<Map, Error> {
        self.bytes = self.bytes.checked_sub(bytes.len()).ok_or(Error::Budget)?;
        budget.nodes = budget.nodes.min(self.nodes);
        charge_json(stats, assets, bytes)?;
        let (value, nodes) = parse_counted(bytes, budget)?;
        self.nodes -= nodes;
        Ok(value.object("effect document")?)
    }
}
fn check_bytes<'a>(package: &Package<'a>, path: &str, bytes: &[u8]) -> Result<&'a [u8], Error> {
    let actual = package.asset(path).ok_or(Error::MissingGrant)?;
    if actual.is_empty() || !std::ptr::eq(actual, bytes) {
        return Err(Error::ForeignGrant);
    }
    Ok(actual)
}
fn empty_object(map: &mut Map, key: &'static str) -> Result<(), Error> {
    if let Some(value) = map.remove(key) {
        done(value.object(key)?)?;
    }
    Ok(())
}
fn metadata_strings(map: &mut Map, keys: &[&'static str]) -> Result<(), Error> {
    for &key in keys {
        if let Some(value) = map.remove(key) {
            value.string(key)?;
        }
    }
    Ok(())
}
fn review_material(doc: Map, review: &PassReview<'_>) -> Result<(), Error> {
    let mut doc = doc;
    let mut passes = required(&mut doc, "passes")?.array("passes")?;
    done(doc)?;
    if passes.len() != 1 {
        return Err(Error::Unsupported("material pass count"));
    }
    let mut pass = passes.pop().unwrap().object("material pass")?;
    for (field, expected) in [
        ("shader", review.shader),
        ("blending", "normal"),
        ("depthtest", "disabled"),
        ("depthwrite", "disabled"),
        ("cullmode", "nocull"),
    ] {
        if required(&mut pass, field)?.string(field)? != expected {
            return Err(Error::Unsupported(field));
        }
    }
    for key in ["combos", "constantshadervalues"] {
        empty_object(&mut pass, key)?;
    }
    if let Some(v) = pass.remove("textures")
        && !v.array("textures")?.is_empty()
    {
        return Err(Error::Unsupported("material texture defaults"));
    }
    done(pass)?;
    Ok(())
}
fn review_operation(op: ReviewedOperation<'_>) -> Result<(), Error> {
    let key = match op {
        ReviewedOperation::Opacity { key }
        | ReviewedOperation::Blur { key }
        | ReviewedOperation::Mix { key } => key,
        ReviewedOperation::MaskedTintedMix {
            tint_key,
            weight_permille,
            ..
        } => {
            if weight_permille > 1000 {
                return Err(Error::Unsupported("weight"));
            }
            tint_key
        }
    };
    if key.is_empty() {
        return Err(Error::Unsupported("constant key"));
    }
    Ok(())
}
fn validate_reviews<'a>(
    package: &Package<'a>,
    reviews: &'a [EffectReview<'a>],
    textures: &'a [EffectTextureGrant<'a>],
    assets: AssetBudget,
    budget: BoundEffectBudget,
    stats: &mut AssetStats,
) -> Result<Reviews<'a>, Error> {
    let mut texture_map = BTreeMap::new();
    for grant in textures {
        if !texture_path(grant.path)
            || !safe_path(grant.path)
            || canonical_texture_reference(grant.path.to_owned())? != grant.path
        {
            return Err(Error::Unsupported("texture grant path"));
        }
        let bytes = check_bytes(package, grant.path, grant.bytes)?;
        let texture = TextureAsset::parse(
            bytes,
            TextureBudget {
                rgba_bytes: assets.rgba_bytes,
            },
        )
        .map_err(AssetError::from)?;
        if texture_map
            .insert(
                grant.path,
                TextureInfo {
                    bytes,
                    extent: texture.extent(),
                    role: grant.role,
                },
            )
            .is_some()
        {
            return Err(Error::DuplicateGrant);
        }
    }
    let mut work = DocumentWork {
        bytes: budget.document_bytes,
        nodes: budget.document_nodes,
    };
    let mut materials = BTreeMap::<&str, (&str, ReviewedOperation<'_>)>::new();
    // Validate all exact material authorities and semantics before evaluating effects.
    for review in reviews {
        for pass in review.passes {
            if !material_path(pass.material) || !safe_path(pass.material) || pass.shader.is_empty()
            {
                return Err(Error::Unsupported("material grant"));
            }
            review_operation(pass.operation)?;
            let bytes = check_bytes(package, pass.material, pass.material_bytes)?;
            let signature = (pass.shader, pass.operation);
            if let Some(prior) = materials.get(pass.material) {
                if *prior != signature {
                    return Err(Error::DuplicateGrant);
                }
                continue;
            }
            if stats.material_documents >= assets.materials {
                return Err(Error::Budget);
            }
            let doc = work.parse(bytes, budget.document, assets, stats)?;
            review_material(doc, pass)?;
            stats.material_documents += 1;
            materials.insert(pass.material, signature);
        }
    }
    let mut effects = BTreeMap::new();
    for review in reviews {
        if !review.file.starts_with("effects/")
            || !review.file.ends_with(".json")
            || !safe_path(review.file)
            || review.passes.is_empty()
        {
            return Err(Error::Unsupported("effect grant"));
        }
        if effects.contains_key(review.file) {
            return Err(Error::DuplicateGrant);
        }
        let bytes = check_bytes(package, review.file, review.file_bytes)?;
        let mut doc = work.parse(bytes, budget.document, assets, stats)?;
        if required(&mut doc, "version")?.u64("version")? != review.version {
            return Err(Error::Unsupported("effect version"));
        }
        // Descriptive metadata only. Never load previews or author text.
        metadata_strings(
            &mut doc,
            &["name", "description", "group", "preview", "replacementkey"],
        )?;
        if let Some(dependencies) = doc.remove("dependencies") {
            let mut seen = BTreeSet::new();
            for entry in dependencies.array("dependencies")? {
                let path = entry.string("dependency")?;
                if !seen.insert(path.clone()) {
                    return Err(Error::DuplicateGrant);
                }
                if !materials.contains_key(path.as_str())
                    && !texture_map.contains_key(path.as_str())
                {
                    return Err(Error::MissingGrant);
                }
            }
        }
        let passes = required(&mut doc, "passes")?.array("passes")?;
        if passes.len() != review.passes.len() {
            return Err(Error::Unsupported("effect pass count"));
        }
        for (entry, pass) in passes.into_iter().zip(review.passes) {
            let mut item = entry.object("effect pass")?;
            if required(&mut item, "material")?.string("material")? != pass.material {
                return Err(Error::Unsupported("effect material binding"));
            }
            done(item)?;
        }
        done(doc)?;
        effects.insert(
            review.file,
            review.passes.iter().map(|p| p.operation).collect(),
        );
    }
    Ok(Reviews {
        effects,
        textures: texture_map,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Pass {
    Opacity(u8),
    Blur(u32),
    Mix {
        texture: String,
        weight: u16,
    },
    Masked {
        texture: String,
        mask: String,
        channel: u8,
        tint: [u8; 3],
        weight: u16,
    },
}
impl Pass {
    fn is_identity(&self) -> bool {
        matches!(
            self,
            Self::Opacity(255)
                | Self::Blur(0)
                | Self::Mix { weight: 0, .. }
                | Self::Masked { weight: 0, .. }
        )
    }
    fn side_paths(&self) -> [Option<&str>; 2] {
        match self {
            Self::Mix { texture, .. } => [Some(texture), None],
            Self::Masked { texture, mask, .. } => [Some(texture), Some(mask)],
            _ => [None, None],
        }
    }
}
fn number(v: J, key: &'static str) -> Result<f64, Error> {
    let number = match v {
        J::String(s) => {
            let mut parts = s.split_ascii_whitespace();
            let n = parts
                .next()
                .ok_or(Error::Unsupported(key))?
                .parse::<f64>()
                .map_err(|_| Error::Unsupported(key))?;
            if parts.next().is_some() {
                return Err(Error::Unsupported(key));
            }
            n
        }
        other => other.number(key)?,
    };
    if !number.is_finite() {
        return Err(Error::Unsupported(key));
    }
    Ok(number)
}
fn weight(v: J) -> Result<u16, Error> {
    let w = number(v, "weight")?;
    if !(0.0..=1.0).contains(&w) {
        return Err(Error::Unsupported("weight"));
    }
    Ok((w * 1000.).round() as u16)
}
fn literal_slot(
    v: J,
    extent: Extent,
    reviews: &Reviews<'_>,
    role: TextureRole,
) -> Result<String, Error> {
    let path = canonical_texture_reference(v.string("texture slot")?)?;
    let info = reviews
        .textures
        .get(path.as_str())
        .ok_or(Error::MissingGrant)?;
    if info.role != role && info.role != TextureRole::Both {
        return Err(Error::Unsupported("texture role"));
    }
    if info.extent != extent {
        return Err(Error::Unsupported("texture extent"));
    }
    Ok(path)
}
fn bind_pass(
    op: ReviewedOperation<'_>,
    value: J,
    extent: Extent,
    reviews: &Reviews<'_>,
) -> Result<Pass, Error> {
    let mut map = value.object("pass override")?;
    empty_object(&mut map, "combos")?;
    let slots = required(&mut map, "textures")?.array("textures")?;
    let expected = match op {
        ReviewedOperation::Opacity { .. } | ReviewedOperation::Blur { .. } => 1,
        ReviewedOperation::Mix { .. } => 2,
        ReviewedOperation::MaskedTintedMix { .. } => 3,
    };
    if slots.len() != expected {
        return Err(Error::Unsupported("texture slot count"));
    }
    let mut slots = slots.into_iter();
    if !matches!(slots.next(), Some(J::Null)) {
        return Err(Error::Unsupported("previous source slot"));
    }
    let mut constants = match map.remove("constantshadervalues") {
        Some(v) => v.object("constantshadervalues")?,
        None => Map::new(),
    };
    done(map)?;
    let pass = match op {
        ReviewedOperation::Opacity { key } => {
            let n = number(
                constants
                    .remove(key)
                    .ok_or(Error::Unsupported("missing constant"))?,
                "opacity",
            )?;
            Pass::Opacity(normalized(n, "opacity")?)
        }
        ReviewedOperation::Blur { key } => {
            let n = number(
                constants
                    .remove(key)
                    .ok_or(Error::Unsupported("missing constant"))?,
                "radius",
            )?;
            if n < 0. || n > f64::from(u32::MAX) || n.fract() != 0. {
                return Err(Error::Unsupported("radius"));
            }
            Pass::Blur(n as u32)
        }
        ReviewedOperation::Mix { key } => Pass::Mix {
            texture: literal_slot(
                slots.next().unwrap(),
                extent,
                reviews,
                TextureRole::Incoming,
            )?,
            weight: weight(
                constants
                    .remove(key)
                    .ok_or(Error::Unsupported("missing constant"))?,
            )?,
        },
        ReviewedOperation::MaskedTintedMix {
            tint_key,
            default_tint,
            channel,
            weight_permille,
        } => {
            let tint = match constants.remove(tint_key) {
                Some(v) => {
                    let [r, g, b] = triple(v, "tint")?;
                    [
                        normalized(r, "tint")?,
                        normalized(g, "tint")?,
                        normalized(b, "tint")?,
                    ]
                }
                None => default_tint.ok_or(Error::Unsupported("missing constant"))?,
            };
            Pass::Masked {
                texture: literal_slot(
                    slots.next().unwrap(),
                    extent,
                    reviews,
                    TextureRole::Incoming,
                )?,
                mask: literal_slot(slots.next().unwrap(), extent, reviews, TextureRole::Mask)?,
                channel: match channel {
                    MaskChannel::Red => 0,
                    MaskChannel::Alpha => 3,
                },
                tint,
                weight: weight_permille,
            }
        }
    };
    done(constants)?;
    Ok(pass)
}
fn decode_side(
    resolved: &mut ResolvedFlat,
    review: &Reviews<'_>,
    path: &str,
    budget: AssetBudget,
    reserved: usize,
) -> Result<u64, Error> {
    if let Some(&id) = resolved.texture_ids.get(path) {
        resolved.stats.texture_reuses += 1;
        return Ok(id);
    }
    if resolved.texture_ids.len() >= budget.textures {
        return Err(Error::Budget);
    }
    let remaining = budget
        .rgba_bytes
        .checked_sub(resolved.stats.owned_rgba_bytes)
        .and_then(|n| n.checked_sub(reserved))
        .ok_or(Error::Budget)?;
    let info = review.textures.get(path).ok_or(Error::MissingGrant)?;
    let tex = TextureAsset::parse(
        info.bytes,
        TextureBudget {
            rgba_bytes: remaining,
        },
    )
    .map_err(AssetError::from)?;
    let id = u64::try_from(resolved.resources.len()).map_err(|_| Error::Budget)?;
    let resource = tex.to_resource(id).map_err(AssetError::from)?;
    resolved.stats.owned_rgba_bytes = resolved
        .stats
        .owned_rgba_bytes
        .checked_add(resource.pixels.len())
        .ok_or(Error::Budget)?;
    resolved.stats.stored_texture_bytes = resolved
        .stats
        .stored_texture_bytes
        .checked_add(tex.encoded().len())
        .ok_or(Error::Budget)?;
    resolved.stats.texture_decodes += 1;
    resolved.sampling.insert(
        id,
        if tex.flags() & 1 != 0 {
            ImageSampling::Nearest
        } else {
            ImageSampling::Linear
        },
    );
    resolved.resources.push(resource);
    resolved.texture_ids.insert(path.to_owned(), id);
    Ok(id)
}
fn image(resolved: &ResolvedFlat, id: u64) -> Result<&ImageResource, Error> {
    let r = resolved
        .resources
        .get(usize::try_from(id).map_err(|_| Error::Budget)?)
        .ok_or(Error::Unsupported("resource"))?;
    if r.id != id {
        return Err(Error::Unsupported("resource identity"));
    }
    Ok(r)
}
fn make_buffer(bytes: usize) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    out.try_reserve_exact(bytes)
        .map_err(|_| Error::Allocation)?;
    out.resize(bytes, 0);
    Ok(out)
}
fn run_pass(
    pass: &Pass,
    resolved: &ResolvedFlat,
    extent: Extent,
    input: &[u8],
    output: &mut [u8],
    scratch: &mut Vec<[u128; 4]>,
) -> Result<(), Error> {
    let side = |path: &str| -> Result<&[u8], Error> {
        let id = *resolved.texture_ids.get(path).ok_or(Error::MissingGrant)?;
        let source = image(resolved, id)?;
        if source.extent != extent {
            return Err(Error::Unsupported("texture extent"));
        }
        Ok(&source.pixels)
    };
    match pass {
        Pass::Opacity(alpha) => {
            output.copy_from_slice(input);
            for p in output.as_chunks_mut::<4>().0 {
                p[3] = ((u32::from(p[3]) * u32::from(*alpha) + 127) / 255) as u8;
            }
        }
        Pass::Blur(radius) => blur_rgba_into_workspace(input, extent, *radius, output, scratch)
            .map_err(EffectError::Blur)?,
        Pass::Mix { texture, weight } => {
            mix_rgba(input, side(texture)?, output, *weight).map_err(EffectError::Mix)?
        }
        Pass::Masked {
            texture,
            mask,
            channel,
            tint,
            weight,
        } => {
            let incoming = side(texture)?;
            let mask = side(mask)?;
            for (((a, b), m), out) in input
                .as_chunks::<4>()
                .0
                .iter()
                .zip(incoming.as_chunks::<4>().0)
                .zip(mask.as_chunks::<4>().0)
                .zip(output.as_chunks_mut::<4>().0)
            {
                let mut b = *b;
                for (value, tint) in b[..3].iter_mut().zip(*tint) {
                    *value = ((u16::from(*value) * u16::from(tint) + 127) / 255) as u8;
                }
                let w = ((u32::from(*weight) * u32::from(m[*channel as usize]) + 127) / 255) as u16;
                mix_rgba(a, &b, out, w).map_err(EffectError::Mix)?;
            }
        }
    }
    Ok(())
}
fn bake(
    resolved: &ResolvedFlat,
    source: u64,
    passes: &[Pass],
    extent: Extent,
) -> Result<Vec<u8>, Error> {
    let mut a = make_buffer(extent.byte_len())?;
    let mut b = if passes.len() > 1 {
        make_buffer(extent.byte_len())?
    } else {
        Vec::new()
    };
    let mut scratch = Vec::new();
    let original = &image(resolved, source)?.pixels;
    for (i, p) in passes.iter().enumerate() {
        match i {
            0 => run_pass(p, resolved, extent, original, &mut a, &mut scratch)?,
            n if n % 2 == 1 => run_pass(p, resolved, extent, &a, &mut b, &mut scratch)?,
            _ => run_pass(p, resolved, extent, &b, &mut a, &mut scratch)?,
        }
    }
    Ok(if passes.len() % 2 == 1 { a } else { b })
}

/// Explicit versioned effect/pass texture and uniform binding subset. Every
/// material and texture is reviewed and bound to the exact package bytes.
/// The source-local output is baked once and ordinary Scene CPU/native
/// renderers consume it. Old static effects importer remains strict.
#[allow(clippy::too_many_arguments)]
pub fn import_bound_effects(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    budget: BoundEffectBudget,
    shaders: &[PlainShaderGrant<'_>],
    effects: &[EffectReview<'_>],
    textures: &[EffectTextureGrant<'_>],
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
) -> Result<(Scene, AssetStats, BoundEffectStats), Error> {
    let mut grant_count = effects
        .len()
        .checked_add(textures.len())
        .ok_or(Error::Budget)?;
    for effect in effects {
        grant_count = grant_count
            .checked_add(effect.passes.len())
            .ok_or(Error::Budget)?;
        if grant_count > budget.grants {
            return Err(Error::Budget);
        }
    }
    if grant_count > budget.grants
        || grant_count
            .checked_add(shaders.len())
            .and_then(|n| n.checked_add(fonts.len()))
            .is_none_or(|n| n > scene_budget.grants)
    {
        return Err(Error::Budget);
    }
    let mut resolved = resolve_flat_assets(package, scene_budget, asset_budget, shaders, fonts)?;
    let reviews = validate_reviews(
        package,
        effects,
        textures,
        asset_budget,
        budget,
        &mut resolved.stats,
    )?;
    let placements = super::scene_transforms::prepare_placements(&mut resolved)?;
    let mut stats = BoundEffectStats::default();
    let mut overrides = BTreeMap::new();
    let mut cache = BTreeMap::<(u64, Vec<Pass>), u64>::new();
    let mut ids = BTreeSet::new();
    // Borrow objects separately while resolving/retaining additional assets.
    let mut objects = std::mem::take(&mut resolved.objects);
    for object in &mut objects {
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
        let instances = stack.array("effects")?;
        if instances.is_empty() {
            continue;
        }
        let Some(J::String(model)) = fields.get("image") else {
            return Err(Error::Unsupported("effect layer"));
        };
        let source = *resolved
            .model_ids
            .get(model)
            .ok_or(Error::Unsupported("effect layer"))?;
        let extent = image(&resolved, source)?.extent;
        stats.instances = stats
            .instances
            .checked_add(instances.len())
            .ok_or(Error::Budget)?;
        if stats.instances > budget.instances {
            return Err(Error::Budget);
        }
        let mut effect_ids = BTreeSet::new();
        let mut active = Vec::new();
        for entry in instances {
            let mut item = entry.object("effect instance")?;
            let file = required(&mut item, "file")?.string("file")?;
            let reviewed = reviews
                .effects
                .get(file.as_str())
                .ok_or(Error::MissingGrant)?;
            if let Some(i) = item.remove("id")
                && !effect_ids.insert(i.u64("id")?)
            {
                return Err(Error::DuplicateId);
            }
            metadata_strings(&mut item, &["name"])?;
            let visible = required(&mut item, "visible")?.boolean("visible")?;
            let overrides = required(&mut item, "passes")?.array("passes")?;
            if overrides.len() != reviewed.len() {
                return Err(Error::Unsupported("instance pass count"));
            }
            done(item)?;
            stats.pass_bindings = stats
                .pass_bindings
                .checked_add(overrides.len())
                .ok_or(Error::Budget)?;
            if stats.pass_bindings > budget.pass_bindings {
                return Err(Error::Budget);
            }
            for (op, value) in reviewed.iter().zip(overrides) {
                let pass = bind_pass(*op, value, extent, &reviews)?;
                // Validate hidden/identity override schema, grant and dimensions,
                // but don't decode or execute textures solely for hidden work.
                if visible && !pass.is_identity() {
                    active.push(pass);
                }
            }
        }
        if active.is_empty() {
            continue;
        }
        let key = (source, active);
        if let Some(&id_cached) = cache.get(&key) {
            stats.stacks_reused += 1;
            overrides.insert(id, id_cached);
            continue;
        }
        let count = key.1.len();
        let bytes = extent.byte_len();
        let scratch = if key.1.iter().any(|p| matches!(p, Pass::Blur(_))) {
            (extent.width() as usize)
                .checked_mul(std::mem::size_of::<[u128; 4]>())
                .ok_or(Error::Budget)?
        } else {
            0
        };
        let work = bytes
            .checked_mul(count.min(2))
            .and_then(|n| n.checked_add(scratch))
            .ok_or(Error::Budget)?;
        let pixel_passes = (bytes / 4) as u128 * count as u128;
        let cumulative = stats
            .pixel_passes
            .checked_add(pixel_passes)
            .ok_or(Error::Budget)?;
        let reserved = stats
            .retained_effect_bytes
            .checked_add(bytes)
            .ok_or(Error::Budget)?;
        if work > budget.working_bytes
            || cumulative > budget.pixel_passes
            || resolved
                .stats
                .owned_rgba_bytes
                .checked_add(reserved)
                .is_none_or(|n| n > asset_budget.rgba_bytes)
        {
            return Err(Error::Budget);
        }
        for pass in &key.1 {
            for path in pass.side_paths().into_iter().flatten() {
                decode_side(&mut resolved, &reviews, path, asset_budget, reserved)?;
            }
        }
        let pixels = bake(&resolved, source, &key.1, extent)?;
        let resource_id = u64::try_from(resolved.resources.len()).map_err(|_| Error::Budget)?;
        resolved.resources.push(ImageResource {
            id: resource_id,
            extent,
            pixels,
        });
        stats.retained_effect_bytes = reserved;
        stats.peak_working_bytes = stats.peak_working_bytes.max(work);
        stats.pixel_passes = cumulative;
        stats.executed_passes = stats
            .executed_passes
            .checked_add(count)
            .ok_or(Error::Budget)?;
        stats.stacks_rendered += 1;
        cache.insert(key, resource_id);
        overrides.insert(id, resource_id);
    }
    let scene = build_scene_with_geometry(
        resolved.layout,
        objects,
        resolved.model_ids,
        resolved.resources,
        fonts,
        bindings,
        &overrides,
        &placements,
    )?;
    Ok((scene, resolved.stats, stats))
}
