# Typed CPU effect graph reference

The effects module is an original, headless reference stage for RGBA pixels.
Wallpaper Engine [effects](https://docs.wallpaperengine.io/en/scene/effects/introduction.html)
apply in order and may compose prior layers; the [public structural notes](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/docs/formats/scene-json.md)
describe material/effect passes, named render targets and bindings. Those
behaviors motivate a reusable target plan. No stock shader, author shader
language, effect file or custom code is interpreted by this module.

## API and work grants

An EffectPlan has unique ordered node IDs. Every input references the original
source or a previous node; missing, self/forward or cyclic references fail.
All nodes are checked even if later eliminated. The explicit output can be
source or a node. Typed operations: existing deterministic display grade,
alpha-aware clipped box blur, 8-bit opacity multiplier preserving hidden RGB,
and existing premultiplied-alpha crossfade with permille weight. These are
SDK semantics, not an assertion that all similarly named stock effects
produce exactly these pixels.

Compile elides exact identity grade/zero blur/full opacity/mix endpoints,
prunes unused passes, counts live dependencies and reuses a target after its
last reader. The output slot is allocated before releasing sampled inputs.
For multiple branches the pool reaches the actual peak simultaneous target
count; never read and write a target in the same pass. Caller grants node count
and logical working bytes: peak target RGBA lengths + one vertical blur
accumulator workspace (64 bytes per x) if any live blur pass. Host owns source,
metadata and global memory limits. Allocation capacity diagnostics are not
a global allocator or VRAM limit.

EffectExecutor reuses these buffers and blur scratch while extent stays fixed.
Resize, shorter plan or release_buffers retires unnecessary memory.
The legacy blur_rgba_into API continues to use the original reference math
through the same reusable-workspace kernel. Successfully returned EffectFrame
borrows source or executor output and fences further mutable use. On error
there is no partial returned frame; already published host frame stays valid.
This stage can process a Scene/ScenePainter RGBA result and publish to the
existing Surface, all offscreen.

## Deterministic proof and work reduction

The original synthetic six-node chain contains one identity alias and one
unused pass: four live passes, two peak RGBA targets. Ten renders produce
forty live pass executions, two target buffer growths and one blur scratch
growth; every output matches the existing independent grade, blur, opacity and
mix reference operations exactly, and reaches a native Surface lease.
Branch and identical-input tests establish peak live storage correctness;
64 deterministic generated small graphs agree with independently retained
naive intermediates. Identity output borrows the exact source with zero work
targets. Invalid references, weights, work grants, resize and release are
covered. No actual GPU benchmark or FPS claim.

Next: authored effect descriptors and scoped property updates, optional real
GPU pass/target backend, then reviewed shader translation. Unknown authored
effects must remain an explicit refusal until implemented.

## Authored static image-effect references (optional scene-json)

`scene_json::flat_assets::scene_effects::import_static_effects` consumes the
literal image layer's `effects` array in authored order. Its documented
structure comes from the same public scene format notes: exact package-local
`file`, optional numeric `id` and name, literal `visible`, and optional empty
`passes` array. Overrides, dynamic visibility, unsupported layer kinds and
unknown fields are rejected, not silently discarded. Hidden entries still
need a valid explicit grant. The older `import_flat_package` entry point
remains strict and does not accept authored effects.

An `EffectGrant` requires the exact named effect document's borrowed bytes
from the selected immutable package, with a specific typed same-size,
source-local grade, clipped blur or opacity operation. The host must review
that effect and **all** transitive material, texture, shader and resolution
dependencies for semantic equivalence before granting it. Pointer identity
binds the declared effect document, not its behavior or transitive proof.
We do not infer stock shader identity from filenames, interpret stock or
author shader code, read any installation asset, or implicitly replace unknown
operations. The original effect file itself is not executed or interpreted.
The host grant is trusted, the author descriptor is not.

The importer compiles enabled operations into an ordered chain and bakes the
result into a same-size owned image, only for the corresponding image layer.
Original shared textures remain unmodified. Later opacity/clock changes and
layer ordering behave normally. Equal source resource and exact enabled
ordered path sequence reuse one baked result; identity operations remain
aliases. Source plus baked outputs count against retained AssetBudget RGBA
bytes, with separate EffectBudget work-target and blur scratch grant for the
concurrently live executor; instances/grants also checked. This is a static
source-level reference, not dynamic uniform animation, full scene/context
effects, geometry expansion, custom shaders or a native GPU pass renderer.

A self-authored PKG with three layers sharing a single 2x1 TEX, reference
grade then blur on two of the layers, and a disabled third effect in each
stack demonstrates exact pixels against independent existing grade/blur APIs.
Two uses bake once (one stack reuse, two live passes), retain eight source
bytes plus eight baked bytes, and require 144 logical working bytes. Untreated
layer stays exact; native Surface lease receives the full composite. Missing,
foreign and invalid grants/paths, overrides, duplicate IDs, dynamic values,
unknown hidden metadata and insufficient work/retained budget fail closed.
Optional native backend now consumes the same compiled EffectPlan and borrowed same-device GpuFrame with pooled target textures, exact integer grade, opacity, alpha-weighted mix and separable clipped rolling blur with a reusable 16-byte/pixel scratch. Readback-free production output and exact hardware tests for synthetic frames, including a weighted sum exceeding u32. See [native GPU contract and proof](native-gpu.md). Static authored source-baking API remains unchanged.

## Explicit versioned effect pass bindings (optional scene-json)

The additive `scene_json::flat_assets::scene_effect_bindings::import_bound_effects`
implements a small independently reviewed source-local resource/pass graph.
The official [shader variables documentation](https://docs.wallpaperengine.io/en/scene/shader/variables.html)
describes layer input, additional sampler textures and user uniforms; official
[blend](https://docs.wallpaperengine.io/en/scene/effects/effect/blend.html)
and [tint](https://docs.wallpaperengine.io/en/scene/effects/effect/tint.html)
describe auxiliary textures and masks. The pinned release
[structural format notes](https://github.com/aliumutidiz/frame-rust/blob/f2ddd42d200d60a9e3ce2eda7160db099b7824b3/docs/formats/scene-json.md#L212-L224)
confirm ordered per-instance pass slots and constant overrides. This is a
typed SDK reference, not a reconstruction of named stock/custom shader
programs or general WE effect parity.

`EffectReview` grants exact selected-package effect document bytes, literal
version, exact number/order of material passes, and `PassReview` for their
exact material bytes and explicitly reviewed shader semantic token. Only one
normal replacement pass per material, depth test/write disabled, no cull;
no nonempty material default textures, combo or constant override. Known
description strings are metadata only; declared dependencies must be exact
paths in the reviewed material or texture grant set (no shader/code/unknown
asset loading). No arbitrary shader lookup/translation/evaluation. Texture
grants independently bind exact static TEX named path/bytes and reviewed
Incoming, Mask or Both role, scoped to the same immutable package. The
existing static TEX parser verifies structural data. Side/mask extent must
exactly equal the image's source extent; no implicit transform/stretch,
sampling or unknown default. Legacy static effect and flat imports remain
strict and do not accept this new override-bearing subset.

Every instance supplies the exact reviewed pass count and explicit slot
array. Null slot0 denotes the previous same-size source **only** by this
reviewed semantic contract. No wildcard null for other slots, external/
stock fallback, render target alias, arbitrary shader constants or combo
overrides. Hidden effect entries are still validated for exact material,
version, slots, roles, texture header/extent and constants before skipping
their evaluation and side-texture decode (malformed compressed payload
cannot be diagnosed from metadata alone). Visible effects on an invisible
base layer may still bake once and are fully charged.

Supported explicit operation reviews:
- Opacity: one input slot, one reviewed normalized scalar constant, literal
  JSON number or finite numeric string, rounded to the u8 alpha multiplier.
- Blur: one input slot, one reviewed scalar integer radius in pixels, existing
  clipped alpha-aware reference kernel.
- Mix: current and incoming texture slots, reviewed scalar weight normalized
  to permille, existing straight-alpha display-encoded premultiplied mixing.
- MaskedTintedMix: current, incoming, mask in exact order. Reviewer supplies
  global permille weight, red or alpha mask channel, exact tint variable key,
  and an explicit optional default when the variable is omitted. Literal
  normalized vec3 tint uses existing strict JSON triple parser and rounded
  u8 channels. RGB of incoming pixel is multiplied once by tint; its alpha
  is unchanged. Per-pixel effective mix weight = round(weight * mask/255).
  Exact zero mask/weight preserves the source pixel, including RGB of zero
  alpha. Existing `mix_rgba` defines premultiplied interpolation/rounding.

The immutable per-scene cache key is source resource plus ordered effective
typed operations (canonical side/mask paths, role-admitted texture identity,
quantized constant values, channel, weight and tint). Equal effective
operations alias even when literal spelling/default is different; different
bindings cannot reuse an old result. Deduplication includes the base
source's exact texture-path map and active side textures; only active
nonidentity passes decode their referenced aux textures. All hidden/visible
descriptors and roles are validated even when no work is performed.
`AssetStats.owned_rgba_bytes` reports decoded raw base/side assets only;
`BoundEffectStats.retained_effect_bytes` reports baked outputs separately;
both are charged simultaneously to the same aggregate AssetBudget. Asset
material count/JSON/texture budget and the separate effect documentary
bytes/nodes, structural instance/pass counts, per-stack work bytes and
cumulative unique output-pixel-pass grant are enforced. The linear executor
uses at most two same-size ping-pong buffers plus shared blur scratch, never
reads/writes the same target, and transfers the final buffer into scene
ownership without another full-frame copy. No partially baked scene
returned on failure. Pixel-pass accounting is a logical output-pixel
operation count, not a CPU/GPU speed benchmark.

An original synthetic package uses two reviewed effect materials/passes
with three exact slots, transparent source/mask and rounded literal tint and
opacity; one hidden instance references a fourth unused raw texture but
requires its reviewed header/role. Three base layers produce a hand-computed
exact 6x1 straight RGBA frame; first and second use same resolved graph (one
default tint and one explicit equivalent), third has different tint. Raw
source/aux decodes 3 (24 B), unique baked outputs 2 (16 B), cache reuses 1,
actual executed passes 4, 8 output-pixel visits, 16 logical peak work bytes.
CPU Surface receipt and exact hidden source RGB of baked pixels are checked.
Version/count/path/role/foreign/slot/unknown/malformed hidden constants and
all grants fail closed. Another fixture directly compares Mix then Blur
against the existing independent reference operations (one stack bake,
two reuses, 144 work bytes).

Physical headless Vulkan NVIDIA RTX 5080 test: three complete CPU/native
exact 6x1 frames, two immutable baked-resource uploads totaling 16 B,
no repeated per-frame bake or CPU full-frame upload. The original source-local
bake is CPU preparation; this is not a native dynamic shader/effect
pipeline or FPS claim. Actual Cyberpunk still cannot render: its custom
linked shader source was not read, author semantics and missing external
texture are unverified, and this typed mask/tint operation does not
substitute for the unknown shader.

