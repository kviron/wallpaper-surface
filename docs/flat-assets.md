# Package-local flat model/material/TEX resolver

The optional scene-json feature includes scene_json::flat_assets::import_flat_package,
an independently implemented narrow literal model/material/texture resolver.
It consumes original typed scene references and the raw TEX decoder, not
another application's source, shaders or stock assets. Structural facts from
[community format notes](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/docs/formats/scene-json.md):
a model JSON refers to a material JSON, a material contains ordered passes,
and a pass declares a shader, texture references and blend/override data.
Official [image layers](https://docs.wallpaperengine.io/en/scene/assets/image.html)
describes normal blending and tint; that does not prove any arbitrary shader
token is an identity image sampler.

## Deliberately supported subset

- Each literal image layer refers to an exact models/*.json virtual path in
  the same immutable package. Model document must contain material and
  autosize=true, no unsupported geometry, puppet, authored size or extras.
- Material in materials/*.json must have exactly one pass, exact shader token,
  blending="normal", exactly one literal texture path in textures/ or materials/
  ending .tex. Empty optional combos/constantshadervalues maps are permitted;
  non-empty overrides and unknown fields fail. No reference suffix guessing,
  FBO/render-target lookup, network, fallback to stock assets or multi-pass effects.
- Shader behavior is an explicit **host trust boundary**: PlainShaderGrant
  names the exact material, borrows its original package bytes and declares a
  reviewed shader as plain normal-blended RGBA with supported texture
  interpretation, no hidden logic. Both material-source identity and exact
  declared shader field are checked. Host must actually review shader
  resolution/overrides/defaults (including possible local custom replacements).
  This SDK does not yet independently verify or execute any shader. A known
  shader filename alone is not adequate authorization. The synthetic grant
  uses the SDK's own fixture token, not a purported stock shader match.
- Texture asset must match the verified [static raw RGBA or BC1/2/3 TEX subset](texture-format.md).
  The resolver decodes borrowed bytes, creates the exact owned RGBA resource
  once, and shares that resource ID across all matching scene layers/models.
  Text and explicit SDK dynamics bindings remain as in [scene-json](scene-json.md).

The old import_package and FlatImageGrant APIs remain intact for hosts that
already own independently decoded images. The factored scene layout and typed
layer builder serve both import paths; ordering, opacity and font semantics
stay the same. No host GUI, script execution, media or filesystem access.

## Bounds and deterministic resource accounting

AssetBudget grants per-document JSON bounds, aggregate raw model/material JSON
bytes, counts of unique model/material/texture documents and aggregate owned
RGBA byte lengths. The scene keeps its independently checked JSON/grant budget.
Only referenced model paths are resolved, once each. Materials and textures are
deduplicated by exact path within that package. Decode grant remaining bytes
before allocating texture data, not a guessed resolution limit. This counts
decoded pixel lengths, not actual allocator capacity, map metadata overhead,
host glyph/frame allocations or GPU memory. The package source length and
lifetime remain host policy. On unsupported scene or resource input the
constructor returns an error, never a partial scene.

Synthetic fixture: three layers referencing two unique models, same material,
same 2x1 RGBA TEX. Counters report two model documents, one repeated model,
one material document, one material reuse, one texture decode, one texture
reuse, and eight owned decoded pixel bytes rather than duplicate image copies. A separate BC1 fixture resolves eight stored texture bytes to one 64-byte decoded image shared by three layers.
A second fixture uses two distinct materials sharing the same texture under
an eight-byte aggregate grant. The six-pixel composited frame and dynamic
opacity reach an actual native Surface lease unchanged.

Tests reject unknown model/material flags, nonempty overrides, duplicate JSON,
unknown shader semantics, mismatch or foreign material grant, missing assets,
unsupported TEX and aggregate budget exhaustion. All assets are original
synthetic fixtures; no real Workshop or stock shader test is claimed.
Next: independent shader aliases and transformations, material/effect graph
and more TEX formats with deterministic pixel and resource-accounting gates.

## Explicit encoded modern TEX import

With both `scene-json` and `image-decode`, the distinct
`scene_encoded::import_encoded_flat_package` entry point accepts exact
package-local `EncodedTextureGrant { path, bytes }` for reviewed static
TEXB3/B4 PNG/JPEG/WebP payloads. Normal plain shader grants still apply;
encoded grants must match the exact immutable package asset slice and path,
not equal bytes from another source. Duplicate/missing/foreign grants and
combined grant count are rejected. Only the raw parser's recognized encoding
error 2/13/35 may trigger the separate encoded reader; no other raw error is
silently reinterpreted. Existing flat, mip, sprite, effect and particle entry
points are unchanged in their strict encoded-format refusal.

The unique texture path is decoded once; models/materials/layers reuse its
same resource and existing geometry placement path. `EncodedImportBudget`
bounds unique encoded textures and aggregate stored bytes; image byte/geometry
limits are per image, `image_stream_bytes` is diagnostic aggregate. Per-decode
work is min of image grant and the remaining `AssetBudget.rgba_bytes` after
previous retained images, including optional LZ4 temporary encoded stream and
raw-to-RGBA conversion. No decoded image/host path guessing. The caller must
review encoded input/rights and material semantics; no untrusted parser sandbox.

Two synthetic package tests prove same PNG encoded asset shared by three
layers through model/material chain, exact CPU and Surface pixels, one decode
and one texture reuse, and mixed raw+WebP assets under exact aggregate work
budget; missing/foreign/duplicate encoded grants, tight combined counts and
stored/RGBA budgets fail. Old raw-only import still rejects encoded TEX.
No real authored Workshop package or production host integration implied.
## Reviewed translucent and exact suffixless texture references

Exact host-reviewed plain straight-alpha source-over pass now separately accepts
`translucent` only with all three explicit `depthtest:disabled`, `depthwrite:disabled`,
`cullmode:nocull`. Active culling/depth, additive/other blends and nonempty
combos/uniform overrides remain refused. Legacy `normal` synthetic/exact host
review behavior stays unchanged; token alone does not establish real WE blend
semantics (official [particle rendering settings](https://docs.wallpaperengine.io/en/scene/particles/component/general.html#blending)
distinguish Normal and Translucent). No automatic shader token inference.

A safe relative suffixless texture stem maps to exactly `materials/<stem>.tex`,
corroborated by the actual local package metadata and [pinned asset format fact](https://github.com/aliumutidiz/frame-rust/blob/f2ddd42d200d60a9e3ce2eda7160db099b7824b3/crates/render/src/assets.rs#L347-L350).
Canonical exact `materials/…tex` and `textures/…tex` references also work. No
trimming, case-fold lookup, second directory, render-target (`_rt_`/`_alias_`)
namespace, extension guessing, outside path or stock asset fallback. The
canonical path keys the existing deduplicated resource; exact and stem references
can share one decode/upload. Real local main image has translucent, disabled
depth and nocull plus one package-local suffixless texture; its nonempty shader
combo and other scene settings are still refused. No authored shader file read.
Synthetic proof: two layers using one explicit and one suffixless reference
share one decode and upload (8 B), translucent texture over explicit opaque
clear RGB matches independent hand pixels. Actual RTX5080 Vulkan five-frame
witness: repeat, resize, zero-layer new backdrop, original default transparent
restore, four explicit clear dispatches, no source resource for clear and one
texture upload. Insufficient backdrop pixel grant rejected with unchanged GPU
stats. Existing solid particle GPU regression also remains exact.