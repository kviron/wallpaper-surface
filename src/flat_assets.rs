//! Original package-local flat model/material/TEX resolver.
//! Only a reviewed plain-texture shader grant can authorize reference RGBA rendering.
use super::{
    AuthoredLayout, Binding, FontGrant, ImportError, J, JsonBudget, Package, Scene, build_scene,
    done, model_path, parse, read_layout, required,
};
use crate::{
    scene::{ImageResource, ImageSampling, SpriteAssetBinding},
    texture::{
        MipBudget, SpriteBudget, SpriteSheet, TextureAsset, TextureBudget, TextureError,
        TextureMipChain,
    },
};
use std::collections::{BTreeMap, BTreeSet};
#[path = "scene_effect_bindings.rs"]
pub mod scene_effect_bindings;
#[path = "scene_effects.rs"]
pub mod scene_effects;
#[cfg(feature = "image-decode")]
#[path = "scene_encoded.rs"]
pub mod scene_encoded;
#[path = "scene_mips.rs"]
pub mod scene_mips;
#[path = "scene_particles.rs"]
pub mod scene_particles;
#[path = "scene_sprites.rs"]
pub mod scene_sprites;
#[path = "scene_transforms.rs"]
pub mod scene_transforms;
#[cfg(all(feature = "scene-script", not(target_arch = "wasm32")))]
#[path = "scripted_assets.rs"]
pub mod scripted_assets;
#[path = "user_properties.rs"]
pub mod user_properties;

#[derive(Clone, Copy, Debug)]
pub struct AssetBudget {
    /// Per-document grammar/structure grants (model and material docs).
    pub document: JsonBudget,
    /// Aggregate raw bytes of unique model/material documents.
    pub json_bytes: usize,
    pub models: usize,
    pub materials: usize,
    pub textures: usize,
    /// Aggregate owned decoded RGBA bytes, after deduplicating exact asset paths,
    /// plus temporary decoded BC blocks or R8 texels during optional LZ4 storage decoding.
    pub rgba_bytes: usize,
}
/// Trust-boundary declaration: host has reviewed the exact material's shader
/// resolution as a plain straight-alpha source-over RGBA texture/pass, with no hidden behavior.
/// Token alone does not establish this: custom/local shader precedence and
/// implicit shader defaults must be reviewed by caller. No shader is loaded.
pub struct PlainShaderGrant<'a> {
    pub material: &'a str,
    pub material_bytes: &'a [u8],
    pub shader: &'a str,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AssetStats {
    pub model_documents: usize,
    pub model_reuses: usize,
    pub material_documents: usize,
    pub material_reuses: usize,
    pub texture_decodes: usize,
    pub texture_reuses: usize,
    pub json_bytes: usize,
    pub owned_rgba_bytes: usize,
    pub stored_texture_bytes: usize,
}
#[derive(Debug, PartialEq, Eq)]
pub enum AssetError {
    SceneInput(ImportError),
    Budget,
    MissingModel,
    MissingMaterial,
    MissingTexture,
    MissingShaderGrant,
    ForeignMaterialGrant,
    DuplicateShaderGrant,
    ShaderMismatch,
    UnsupportedPath,
    UnsupportedModel,
    UnsupportedMaterial,
    Texture(TextureError),
    #[cfg(feature = "image-decode")]
    EncodedTexture(crate::texture::encoded::EncodedTextureError),
    #[cfg(feature = "image-decode")]
    MissingEncodedTextureGrant,
    #[cfg(feature = "image-decode")]
    ForeignEncodedTextureGrant,
    #[cfg(feature = "image-decode")]
    DuplicateEncodedTextureGrant,
}
impl From<ImportError> for AssetError {
    fn from(v: ImportError) -> Self {
        Self::SceneInput(v)
    }
}
impl From<TextureError> for AssetError {
    fn from(v: TextureError) -> Self {
        Self::Texture(v)
    }
}
impl std::fmt::Display for AssetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for AssetError {}

fn material_path(s: &str) -> bool {
    s.starts_with("materials/") && s.ends_with(".json")
}
fn texture_path(s: &str) -> bool {
    (s.starts_with("textures/") || s.starts_with("materials/")) && s.ends_with(".tex")
}
/// Explicit virtual path or exact canonical suffixless WE texture stem. No
/// alternate directories, trimmed/case fallback, filesystem or stock assets.
fn canonical_texture_reference(texture: String) -> Result<String, AssetError> {
    // Render-target/alias tokens are not immutable texture names. Never resolve
    // those special namespaces as a suffixless file or explicit package path.
    if texture.split('/').any(|part| {
        let lower = part.to_ascii_lowercase();
        lower.starts_with("_rt_") || lower.starts_with("_alias_")
    }) {
        return Err(AssetError::UnsupportedPath);
    }
    if texture_path(&texture) && crate::package::safe_path(&texture) {
        return Ok(texture);
    }
    if crate::package::safe_path(&texture)
        && !texture.starts_with("materials/")
        && !texture.starts_with("textures/")
        && texture
            .rsplit('/')
            .next()
            .is_some_and(|stem| !stem.contains('.'))
    {
        return Ok(format!("materials/{texture}.tex"));
    }
    Err(AssetError::UnsupportedPath)
}
fn charge_json(
    stats: &mut AssetStats,
    budget: AssetBudget,
    bytes: &[u8],
) -> Result<(), AssetError> {
    stats.json_bytes = stats
        .json_bytes
        .checked_add(bytes.len())
        .ok_or(AssetError::Budget)?;
    if stats.json_bytes > budget.json_bytes {
        return Err(AssetError::Budget);
    }
    Ok(())
}
fn model_material(bytes: &[u8], budget: JsonBudget) -> Result<String, AssetError> {
    let mut model = parse(bytes, budget)?.object("model")?;
    let material = required(&mut model, "material")?.string("material")?;
    if !material_path(&material) {
        return Err(AssetError::UnsupportedPath);
    }
    // No implicit model geometry, authored size, puppet, or scale behavior.
    if !required(&mut model, "autosize")?.boolean("autosize")? {
        return Err(AssetError::UnsupportedModel);
    }
    done(model)?;
    Ok(material)
}
fn material_texture(bytes: &[u8], shader: &str, budget: JsonBudget) -> Result<String, AssetError> {
    material_texture_mode(bytes, shader, budget, false)
}
fn material_texture_mode(
    bytes: &[u8],
    shader: &str,
    budget: JsonBudget,
    require_translucent: bool,
) -> Result<String, AssetError> {
    let mut doc = parse(bytes, budget)?.object("material")?;
    let mut passes = required(&mut doc, "passes")?.array("passes")?;
    done(doc)?;
    if passes.len() != 1 {
        return Err(AssetError::UnsupportedMaterial);
    }
    let mut pass = passes.pop().expect("single pass").object("pass")?;
    if required(&mut pass, "shader")?.string("shader")? != shader {
        return Err(AssetError::ShaderMismatch);
    }
    let blending = required(&mut pass, "blending")?.string("blending")?;
    if !matches!(blending.as_str(), "normal" | "translucent")
        || require_translucent && blending != "translucent"
    {
        return Err(AssetError::UnsupportedMaterial);
    }
    // New translucent subset requires all three explicit no-op render modes.
    // Preserve legacy reviewed normal admission of omitted flags.
    for (field, expected) in [
        ("depthtest", "disabled"),
        ("depthwrite", "disabled"),
        ("cullmode", "nocull"),
    ] {
        match pass.remove(field) {
            Some(value) => {
                if value.string(field)? != expected {
                    return Err(AssetError::UnsupportedMaterial);
                }
            }
            None if blending == "translucent" => return Err(AssetError::UnsupportedMaterial),
            None => {}
        }
    }
    let mut textures = required(&mut pass, "textures")?.array("textures")?;
    if textures.len() != 1 {
        return Err(AssetError::UnsupportedMaterial);
    }
    let texture = textures.pop().expect("single texture").string("texture")?;
    let texture = canonical_texture_reference(texture)?;
    // Explicit overrides are incompatible with this reviewed shader policy.
    for field in ["combos", "constantshadervalues"] {
        if let Some(value) = pass.remove(field) {
            done(value.object(field)?)?;
        }
    }
    done(pass)?;
    Ok(texture)
}

/// Resolve the model/material/TEX chains of referenced literal image layers
/// once per unique exact path, then construct the existing typed scene.
/// No fallback to other archives, installation directories, network or custom
/// shaders. Shader grants are explicit and bound to this package's material bytes.
pub fn import_flat_package(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    shaders: &[PlainShaderGrant<'_>],
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
) -> Result<(Scene, AssetStats), AssetError> {
    let resolved = resolve_flat_assets(package, scene_budget, asset_budget, shaders, fonts)?;
    let scene = build_scene(
        resolved.layout,
        resolved.objects,
        resolved.model_ids,
        resolved.resources,
        fonts,
        bindings,
    )?;
    Ok((scene, resolved.stats))
}

struct ResolvedFlat {
    layout: AuthoredLayout,
    objects: Vec<J>,
    model_ids: BTreeMap<String, u64>,
    texture_ids: BTreeMap<String, u64>,
    resources: Vec<ImageResource>,
    sampling: BTreeMap<u64, ImageSampling>,
    sprites: Vec<SpriteAssetBinding>,
    sprite_stats: scene_sprites::SpriteImportStats,
    mip_stats: scene_mips::MipImportStats,
    stats: AssetStats,
}
fn resolve_flat_assets(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    shaders: &[PlainShaderGrant<'_>],
    fonts: &[FontGrant<'_>],
) -> Result<ResolvedFlat, AssetError> {
    resolve_flat_assets_impl(
        package,
        scene_budget,
        asset_budget,
        shaders,
        fonts,
        None,
        None,
    )
}
fn resolve_flat_assets_impl(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    shaders: &[PlainShaderGrant<'_>],
    fonts: &[FontGrant<'_>],
    sprite_budget: Option<scene_sprites::SpriteImportBudget>,
    mip_budget: Option<scene_mips::MipImportBudget>,
) -> Result<ResolvedFlat, AssetError> {
    resolve_flat_assets_with_decoder(
        package,
        scene_budget,
        asset_budget,
        shaders,
        fonts,
        sprite_budget,
        mip_budget,
        |_, _, _, _, error| Err(error.into()),
    )
}
#[allow(clippy::too_many_arguments)]
fn resolve_flat_assets_with_decoder(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    shaders: &[PlainShaderGrant<'_>],
    fonts: &[FontGrant<'_>],
    sprite_budget: Option<scene_sprites::SpriteImportBudget>,
    mip_budget: Option<scene_mips::MipImportBudget>,
    mut additional_decode: impl FnMut(
        &str,
        &[u8],
        u64,
        usize,
        TextureError,
    ) -> Result<(u32, usize, ImageResource), AssetError>,
) -> Result<ResolvedFlat, AssetError> {
    if shaders.len() > asset_budget.materials
        || shaders
            .len()
            .checked_add(fonts.len())
            .ok_or(AssetError::Budget)?
            > scene_budget.grants
    {
        return Err(AssetError::Budget);
    }
    let (layout, objects) = read_layout(package, scene_budget)?;
    let mut stats = AssetStats::default();
    let mut models = BTreeSet::new();
    for object in &objects {
        let J::Object(fields) = object else {
            return Err(ImportError::WrongType("objects item").into());
        };
        if let Some(value) = fields.get("image") {
            let J::String(path) = value else {
                return Err(ImportError::WrongType("image").into());
            };
            if fields.contains_key("text") {
                return Err(ImportError::UnsupportedValue("layer kind").into());
            }
            if !model_path(path) {
                return Err(AssetError::UnsupportedPath);
            }
            if models.contains(path) {
                stats.model_reuses += 1;
            } else {
                if models.len() >= asset_budget.models {
                    return Err(AssetError::Budget);
                }
                models.insert(path.clone());
            }
        }
    }
    let mut shader_map = BTreeMap::new();
    for grant in shaders {
        if !material_path(grant.material) || grant.shader.is_empty() {
            return Err(AssetError::UnsupportedPath);
        }
        if shader_map.insert(grant.material, grant.shader).is_some() {
            return Err(AssetError::DuplicateShaderGrant);
        }
        let actual = package
            .asset(grant.material)
            .ok_or(AssetError::MissingMaterial)?;
        if actual.is_empty() || !std::ptr::eq(actual, grant.material_bytes) {
            return Err(AssetError::ForeignMaterialGrant);
        }
    }
    let mut materials = BTreeMap::<String, String>::new();
    let mut texture_ids = BTreeMap::<String, u64>::new();
    let mut model_ids = BTreeMap::new();
    let mut resources: Vec<ImageResource> = Vec::new();
    let mut sampling = BTreeMap::new();
    let mut sprites = Vec::new();
    let mut sprite_stats = scene_sprites::SpriteImportStats::default();
    let mut mip_stats = scene_mips::MipImportStats::default();
    for model in models {
        let bytes = package.asset(&model).ok_or(AssetError::MissingModel)?;
        charge_json(&mut stats, asset_budget, bytes)?;
        let material = model_material(bytes, asset_budget.document)?;
        stats.model_documents += 1;
        let texture = if let Some(texture) = materials.get(&material) {
            stats.material_reuses += 1;
            texture.clone()
        } else {
            if materials.len() >= asset_budget.materials {
                return Err(AssetError::Budget);
            }
            let bytes = package
                .asset(&material)
                .ok_or(AssetError::MissingMaterial)?;
            let shader = shader_map
                .get(material.as_str())
                .ok_or(AssetError::MissingShaderGrant)?;
            charge_json(&mut stats, asset_budget, bytes)?;
            let texture = material_texture(bytes, shader, asset_budget.document)?;
            stats.material_documents += 1;
            materials.insert(material, texture.clone());
            texture
        };
        let resource_id = if let Some(id) = texture_ids.get(&texture) {
            stats.texture_reuses += 1;
            *id
        } else {
            if resources.len() >= asset_budget.textures {
                return Err(AssetError::Budget);
            }
            let bytes = package.asset(&texture).ok_or(AssetError::MissingTexture)?;
            let remaining = asset_budget
                .rgba_bytes
                .checked_sub(stats.owned_rgba_bytes)
                .ok_or(AssetError::Budget)?;
            let id = u64::try_from(resources.len()).map_err(|_| AssetError::Budget)?;
            let texture_budget = TextureBudget {
                rgba_bytes: remaining,
            };
            let (flags, stored, resource) = match TextureAsset::parse(bytes, texture_budget) {
                Ok(decoded) => (
                    decoded.flags(),
                    decoded.encoded().len(),
                    decoded.to_resource(id)?,
                ),
                Err(TextureError::UnsupportedFlags(flags))
                    if flags & 4 != 0 && sprite_budget.is_some() =>
                {
                    let budget = sprite_budget.expect("checked optional sprite admission");
                    if sprites.len() >= budget.atlases {
                        return Err(AssetError::Budget);
                    }
                    let frames = budget
                        .frames
                        .checked_sub(sprite_stats.frames)
                        .ok_or(AssetError::Budget)?;
                    let table_bytes = budget
                        .table_bytes
                        .checked_sub(sprite_stats.table_bytes)
                        .ok_or(AssetError::Budget)?;
                    let decoded = SpriteSheet::parse(
                        bytes,
                        SpriteBudget {
                            texture: texture_budget,
                            frames,
                            table_bytes,
                        },
                    )?;
                    let timeline = decoded.timeline();
                    sprite_stats.frames = sprite_stats
                        .frames
                        .checked_add(timeline.frame_count())
                        .ok_or(AssetError::Budget)?;
                    sprite_stats.table_bytes = sprite_stats
                        .table_bytes
                        .checked_add(decoded.table_bytes())
                        .ok_or(AssetError::Budget)?;
                    sprite_stats.atlases += 1;
                    sprites.push(SpriteAssetBinding {
                        resource: id,
                        timeline,
                    });
                    (
                        decoded.atlas().flags(),
                        decoded.atlas().encoded().len(),
                        decoded.to_resource(id)?,
                    )
                }
                Err(TextureError::UnsupportedMipCount(count))
                    if count > 1 && mip_budget.is_some() =>
                {
                    let budget = mip_budget.expect("checked optional mip admission");
                    if mip_stats.chains >= budget.chains {
                        return Err(AssetError::Budget);
                    }
                    let levels = budget
                        .levels
                        .checked_sub(mip_stats.levels)
                        .ok_or(AssetError::Budget)?;
                    let chain = TextureMipChain::parse(
                        bytes,
                        MipBudget {
                            texture: texture_budget,
                            levels,
                        },
                    )?;
                    mip_stats.chains += 1;
                    mip_stats.levels = mip_stats
                        .levels
                        .checked_add(chain.levels().len())
                        .ok_or(AssetError::Budget)?;
                    mip_stats.stored_all_levels = mip_stats
                        .stored_all_levels
                        .checked_add(chain.stored_bytes())
                        .ok_or(AssetError::Budget)?;
                    let base = &chain.levels()[0];
                    // CPU reference intentionally samples level zero. Lower
                    // levels are validated but never expanded or accumulated.
                    (base.flags(), chain.stored_bytes(), base.to_resource(id)?)
                }
                Err(error) => additional_decode(&texture, bytes, id, remaining, error)?,
            };
            stats.stored_texture_bytes = stats
                .stored_texture_bytes
                .checked_add(stored)
                .ok_or(AssetError::Budget)?;
            stats.owned_rgba_bytes = stats
                .owned_rgba_bytes
                .checked_add(resource.pixels.len())
                .ok_or(AssetError::Budget)?;
            stats.texture_decodes += 1;
            sampling.insert(
                id,
                if flags & 1 != 0 {
                    ImageSampling::Nearest
                } else {
                    ImageSampling::Linear
                },
            );
            resources.push(resource);
            texture_ids.insert(texture, id);
            id
        };
        model_ids.insert(model, resource_id);
    }
    Ok(ResolvedFlat {
        layout,
        objects,
        model_ids,
        texture_ids,
        resources,
        sampling,
        sprites,
        sprite_stats,
        mip_stats,
        stats,
    })
}
