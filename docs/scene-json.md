# Optional scene.json input adapter

Enable Rust feature `scene-json` for a strict literal subset of
Wallpaper Engine-style `scene.json` in a verified in-memory
[package](package-format.md). The default build remains dependency-free.
This independent adapter uses public behavioral and structural facts, not
another application's implementation, shaders or media. It does not import project.json or execute SceneScript. The separate [flat asset resolver](flat-assets.md) handles a narrow package-local model/material/raw TEX chain.

## Evidence and supported subset

[Community format notes](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/docs/formats/scene-json.md)
describe projection, ordered objects, literal properties and model/font refs.
See official [layer order](https://docs.wallpaperengine.io/en/scene/assets/overview.html),
[2D coordinates](https://docs.wallpaperengine.io/en/scene/scenescript/reference/class/IInput.html),
[image alignment and opacity](https://docs.wallpaperengine.io/en/scene/assets/image.html)
and [text alignment](https://docs.wallpaperengine.io/en/scene/scenescript/reference/class/ITextLayer.html).
These are not a complete official JSON format specification; tests use original
synthetic data, not Workshop packages.

* Root: general.orthogonalprojection with integer positive width/height and
  optional explicit clear-enabled normalized RGB and known disabled scene controls; objects array. No unknown fields are silently
  dropped. Transparency is a reference-subset background, not a claim about
  the original engine's implicit clear semantics.
* Object: unique unsigned numeric id, optional name, explicit literal visible,
  alpha in [0,1], origin with integer-pixel x/y and zero z. Convert bottom-left
  coordinates to top-left output; only identity optional scale/angles. Later
  layers draw over earlier ones. Numeric literals use representable Rust f64
  semantics, not arbitrary-precision decimal arithmetic.
* Image: image=model JSON path, "topleft" alignment and optional white tint.
  FlatImageGrant identifies the exact original model byte slice from the same
  immutable archive and a host-decoded RGBA image. **Host must independently
  validate that model's flat image semantics**, including materials and asset
  rights. The pointer check is source identity, not verification of model
  behavior or decoded image. No material/TEX decoding in this gate.
* Text: literal text, horizontalalign="left", verticalalign="top", normalized
  RGB, font reference and integer pointsize. Host grants font ID and physical
  pixel size for that exact pair. No guessed points-to-pixels conversion or
  font lookup, font paths are virtual references only.
* Unknown fields, unsupported values, script/user/animation objects, camera,
  effects, particles, parent and unimplemented alignment are explicit errors.
  SDK-owned declarative bindings may be supplied separately by the trusted
  host; they never execute or silently translate author SceneScript. A numeric
  binding cannot reveal an authored statically hidden layer.

## Input and trust boundary

JsonBudget grants raw input bytes, JSON nodes including keys, depth (root=0),
per-string UTF-8 bytes, layer count and combined font/model grants. serde_json
owns the grammar and recursion guard. The visitor detects duplicates before
map insertion, including escaped equal names; arrays/objects stay distinct and
unsigned IDs are not converted through floating point. String and layer caps
are parsed structure checks: serde may allocate an escaped string before the
visitor sees it, bounded by the raw input byte grant. No author file, network,
stock assets, arbitrary execution or media access.

Grants and bindings are typed trusted host inputs. Duplicate model/resource IDs
and font mappings fail. Grants referencing the same filename in a different
archive fail. The host must authorize the immutable package, apply separate
decoded image resource budgets, verify model semantics and supply approved
font identifiers. This adapter does not provide those decoders or authorization.

## Optional dependency licenses

Offline lock pins serde_core 1.0.230 and serde_json 1.0.157, both MIT OR
Apache-2.0. The active feature tree also includes itoa 1.0.19 (MIT OR
Apache-2.0), memchr 2.8.4 (Unlicense OR MIT), zmij 1.0.23 (MIT).
Cargo.lock records inactive dependency resolution too. Original license files
remain with their independently distributed packages. No code is vendored; a
distribution must include applicable notices. The SDK remains Apache-2.0 and
registry publication disabled.

## Synthetic verification and next step

cargo test --locked --offline --features scene-json --test scene_json
uses a self-authored PKGV archive, fixture model bytes, host-granted RGBA and
original 3x1 glyph masks. At x22,y1 the clock changes a red pixel to underlying
image color while its neighboring glyph pixel remains red. The native Surface
lease gets those exact pixels. Inputs reject malformed JSON, escaped duplicate
keys, wrong types, unsupported shapes, bounds, mismatched source and grants.

No real Workshop scene, font or Sombra/Minerva port is claimed. The separate [flat asset resolver](flat-assets.md) connects a strict literal material/model/TEX chain. Broader shader/material behavior remains a future gate.

The separate [static effect import adapter](effects.md#authored-static-image-effect-references-optional-scene-json) accepts an explicitly granted subset of literal image-layer effect references, not shader execution or dynamic pass overrides. Existing strict entry points are unchanged.

A separate [authored particle layer adapter](particles.md#authored-single-topmost-point-emitter-layer-optional-scene-json) accepts one explicit topmost point-emitter preset through a reviewed solid material grant. The companion combined import accepts reviewed static base image-effect stacks with the same topmost particle subset; it is not a general mixed effect/particle scene renderer.

See [literal user properties](user-properties.md) for a separate explicitly granted {user,value} adapter for text, opacity and visibility.

[Static image transforms](image-transforms.md) add an opt-in exact geometry subset and the combined authored effect/particle/user-property entry point uses it on base image layers.

[Animated flat image import](texture-format.md#optional-api-texs0001-sprite-animation-no-added-dependency) supports single-atlas TEXS0001/0002/0003 exact integral timing and rectangles and frame-sized transforms, with shared playhead across layers using the same texture. Other import paths remain strict.

## Typed root settings and immutable flat backdrop

`settings::inspect_scene_settings_json` uses the same bounded strict JSON parser
(including duplicate-key refusal), describing orthogonal extent, exact object
count, optional eye/center/up camera basis, clear RGB, known bloom/parallax/shake
controls, editor-only preview, fade, lighting and clipping metadata. It returns
explicit unsupported/unknown issues; inspection does not resolve any asset or
evaluate script. The flat rendering path continues to reject all authored
camera transforms, lighting/clipping/fade settings and active unsupported
features rather than guessing that they are irrelevant. Known disabled bloom,
parallax and shake may carry validated dormant slider values; missing switches,
out-of-range/unknown/wrapped values refuse. Official scene setting semantics:
[IScene](https://docs.wallpaperengine.io/en/scene/scenescript/reference/class/IScene.html).

An explicitly enabled normalized clear RGB is rendered as immutable opaque
RGBA8 backdrop (half-up byte conversion), including uncovered/transparent areas.
Enabled without exact color or color without explicit enabled flag rejects;
legacy disabled/absent clear keeps the SDK transparent default (does not emulate
WE framebuffer persistence). Common builders propagate the same backdrop through
all existing flat, transformed, effect, sprite, encoded/mip, particle, user and
scripted material routes. Native GPU uses an opaque full-extent solid write as
first pass in the same packed frame, not a source texture upload or CPU→GPU
full-frame copy; transparent default keeps existing clear path. Pixel and
parameter/work grants include backdrop; counters separate clear dispatch/visits
from layer dispatches.

`examples/scene-settings.rs` optionally reads just the exact selected archive's
verified bounded scene.json span, never a texture/shader/audio/video payload or
script execution. Actual V0008 local scene: 3840×2160, 8 objects, clear true RGB
[0.7,0.7,0.7], bloom/parallax/shake false, preview true, fade true. Typed issues:
camera, camerafade, ambientcolor, skylightcolor, fov, nearz, farz. These remain
explicit rendering blockers; no real user scene render has run.

```text
cargo run --locked --offline --features scene-json --example scene-settings -- <selected-package> 1024 8192 65536 65536 8192 64 16384 1024
```

Example host grants: index entries/path bytes/index bytes, JSON bytes/nodes/
depth/string bytes/layers. No universal file size or object limit is imposed by
these example values.