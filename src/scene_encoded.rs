//! Opt-in exact-package host-granted encoded static TEX flat imports.
use super::{
    AssetBudget, AssetError, AssetStats, PlainShaderGrant, resolve_flat_assets_with_decoder,
    scene_transforms::prepare_placements, texture_path,
};
use crate::{
    dynamics::Binding,
    media_image::ImageDecodeBudget,
    package::Package,
    scene::Scene,
    scene_json::{FontGrant, JsonBudget, build_scene_with_geometry},
    texture::{
        TextureError,
        encoded::{EncodedTextureAsset, EncodedTextureBudget},
    },
};
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug)]
pub struct EncodedImportBudget {
    pub textures: usize,
    /// Total stored encoded-image payload bytes across decoded unique assets.
    pub stored_bytes: usize,
    pub image: ImageDecodeBudget,
}
/// Exact immutable package asset, independently reviewed/rights-cleared by
/// the host for static image decoding. Not a generic remote/local file grant.
pub struct EncodedTextureGrant<'a> {
    pub path: &'a str,
    pub bytes: &'a [u8],
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct EncodedImportStats {
    pub textures: usize,
    pub stored_bytes: usize,
    pub image_stream_bytes: usize,
}
/// Existing literal flat material/model path with explicit modern encoded
/// TEX admission. Old raw and sprite import entry points continue to reject
/// encoded payloads; only this operation can use these grants.
#[allow(clippy::too_many_arguments)]
pub fn import_encoded_flat_package(
    package: &Package<'_>,
    scene_budget: JsonBudget,
    asset_budget: AssetBudget,
    encoded_budget: EncodedImportBudget,
    encoded_grants: &[EncodedTextureGrant<'_>],
    shaders: &[PlainShaderGrant<'_>],
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
) -> Result<(Scene, AssetStats, EncodedImportStats), AssetError> {
    if encoded_grants.len() > encoded_budget.textures
        || encoded_grants
            .len()
            .checked_add(shaders.len())
            .and_then(|n| n.checked_add(fonts.len()))
            .is_none_or(|n| n > scene_budget.grants)
    {
        return Err(AssetError::Budget);
    }
    let mut grants = BTreeMap::new();
    for grant in encoded_grants {
        if !texture_path(grant.path) {
            return Err(AssetError::UnsupportedPath);
        }
        let actual = package
            .asset(grant.path)
            .ok_or(AssetError::MissingTexture)?;
        if actual.is_empty() || !std::ptr::eq(actual, grant.bytes) {
            return Err(AssetError::ForeignEncodedTextureGrant);
        }
        if grants.insert(grant.path, grant.bytes).is_some() {
            return Err(AssetError::DuplicateEncodedTextureGrant);
        }
    }
    let mut encoded_stats = EncodedImportStats::default();
    let mut resolved = resolve_flat_assets_with_decoder(
        package,
        scene_budget,
        asset_budget,
        shaders,
        fonts,
        None,
        None,
        |path, bytes, id, remaining, error| {
            if !matches!(error, TextureError::UnsupportedEncoding(2 | 13 | 35)) {
                return Err(error.into());
            }
            let granted = grants
                .get(path)
                .ok_or(AssetError::MissingEncodedTextureGrant)?;
            if !std::ptr::eq(*granted, bytes) {
                return Err(AssetError::ForeignEncodedTextureGrant);
            }
            if encoded_stats.textures >= encoded_budget.textures {
                return Err(AssetError::Budget);
            }
            let stored_remaining = encoded_budget
                .stored_bytes
                .checked_sub(encoded_stats.stored_bytes)
                .ok_or(AssetError::Budget)?;
            let image = ImageDecodeBudget {
                work_bytes: encoded_budget.image.work_bytes.min(remaining),
                ..encoded_budget.image
            };
            let asset = EncodedTextureAsset::parse(
                bytes,
                EncodedTextureBudget {
                    stored_bytes: stored_remaining,
                    image,
                },
            )
            .map_err(AssetError::EncodedTexture)?;
            let resource = asset.to_resource(id).map_err(AssetError::EncodedTexture)?;
            encoded_stats.textures += 1;
            encoded_stats.stored_bytes = encoded_stats
                .stored_bytes
                .checked_add(asset.stored_payload().len())
                .ok_or(AssetError::Budget)?;
            encoded_stats.image_stream_bytes = encoded_stats
                .image_stream_bytes
                .checked_add(asset.image_byte_len())
                .ok_or(AssetError::Budget)?;
            Ok((asset.flags(), asset.stored_payload().len(), resource))
        },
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
    Ok((scene, resolved.stats, encoded_stats))
}
