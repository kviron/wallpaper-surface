# Remaining authored compatibility and host adoption gate

Status: independently implemented local SDK candidate; exact synthetic CPU and
native GPU acceptance is not a claim of full Wallpaper Engine compatibility or
working production Minerva/Sombra integration. No host files changed.

## Why the combined material + script route matters

The new `scene_json::flat_assets::scripted_assets::inspect_scripted_material_package`
connects the actual existing package-local model/material/raw TEX resolver,
reviewed source-local static effect stacks and existing exact 2D transforms to
the explicitly granted inline Text/visible Opacity script plan. One manifest
parse; aggregate shader/font/effect/script grants; exact package byte identity
for each material, effect and the script manifest; no pre-flattened image
provided by the caller. Static effect results are baked once and deduplicated
by original resource and ordered active effect stack. Source sampling, pivot,
scale, right-angle rotation and tint remain authoritative; script layer
opacity is applied independently, not substituted for source alpha.
Raw texture and baked output bytes have one retained asset grant plus separate
static effect work grant. No author shader execution or unknown name inference.
The inspected plan still cannot execute without each explicit reviewed script
grant, and the same CPU/reference or direct native SceneSession owns runtime.

Original two-pixel transparent TEX, two image layers sharing the same exact
model/material and reviewed opacity stack, nearest 2× scale/right-angle/tint,
plus three isolated clock/calendar and image-opacity scripts: two 10×6 exact
CPU frames across Moscow hidden midnight matched an independent hand-computed
RGBA oracle. One raw TEX decode (8 B), one model reuse, one static stack bake
(8 B output) and one stack reuse. The image's dynamic alpha changes 64→128
and 32→64 independently of baked alpha. Actual RTX5080 Vulkan direct native
route matched every byte of both frames, one shared baked resource upload 8 B,
four glyph uploads 36 B, no hidden GPU work, no per-frame static effect bake,
no native whole-frame effect executor required. The test only reads back its
own returned command buffer; production adapter remains native texture-only.
Actual focused authored CPU 6/6 (including four earlier tests), physical material
1/1, existing flat-assets 22/22, scene-json 4/4 and frame-stream 3/3 passed;
strict Clippy/fmt/diff/default and scene-json-only compile pass. This is a
small synthetic fixture, not 4K throughput evidence.

## What still differs from a full authored scene engine

| Area | Verified boundary and next substantive gate |
| --- | --- |
| Material/effect programs | The SDK only allows exact reviewed plain texture and static source-local typed effect equivalence, plus separately supplied typed whole-frame GPU effects. The [official shader overview](https://docs.wallpaperengine.io/en/scene/shader/overview.html) describes custom GLSL-like vertex/fragment programs, includes, uniforms, combos and translation to HLSL where required. Pinned Frame v3.3.0 [translator declaration](https://github.com/aliumutidiz/frame-rust/blob/f2ddd42d200d60a9e3ce2eda7160db099b7824b3/crates/render/src/we_shader.rs#L1-L5) and [dependency pin](https://github.com/aliumutidiz/frame-rust/blob/f2ddd42d200d60a9e3ce2eda7160db099b7824b3/crates/render/Cargo.toml#L18-L19) demonstrate a GLSL→Naga31→WGSL route, not one universal stock effect. The SDK would need bounded own dialect preprocessing/include resolution and validation, exact package shader grants, resource/uniform graph, and independently authored shader fixtures. The existing pinned wgpu24 stack is different. No GPL implementation was copied/incorporated; public source was inspected for structural format/behavior facts only. No stock or user custom shader source was copied or executed. |
| Mesh/puppet/3D | SDK scene plan has typed image rectangles/text, selected transforms/sprites and solid particles; it is not an indexed/skinned mesh renderer or depth/light/shadow pipeline. [Official model shaders](https://docs.wallpaperengine.io/en/scene/models/shader.html) specify depth, color-write, shadows and UV/material controls; [custom geometry](https://docs.wallpaperengine.io/en/scene/scenescript/tutorial/models.html) and [IModelData](https://docs.wallpaperengine.io/en/scene/scenescript/reference/class/IModelData.html) specify actual vertex attributes and geometry mutation. Pinned Frame [puppet declaration](https://github.com/aliumutidiz/frame-rust/blob/f2ddd42d200d60a9e3ce2eda7160db099b7824b3/crates/render/src/puppet.rs#L1-L7) names its MDL skeletal animation and transform path. The current SDK does not parse verified MDL mesh/bone/morph data or render indexed geometry. Next mesh milestone should admit independently specified bounded typed indexed 2D geometry (original synthetic fixtures and a verified format subset), then validated MDL layout only when facts are sufficient, not guess proprietary layouts or copy implementation. Full 3D requires camera, material, depth and lighting contracts. |
| Live2D | No model3/MOC3 motion/mesh/mask/physics pipeline today. Official [Cubism Core](https://docs.live2d.com/en/cubism-sdk-manual/cubism-core/) is proprietary and not published on GitHub; its [SDK configuration](https://docs.live2d.com/en/cubism-sdk-manual/sdkconstruction/) identifies MOC3/vertex runtime. Frame uses a separate `mocari = 0.4.3`, default features disabled ([pinned Cargo manifest](https://github.com/aliumutidiz/frame-rust/blob/f2ddd42d200d60a9e3ce2eda7160db099b7824b3/crates/render/Cargo.toml#L18-L19), [renderer dependency](https://github.com/aliumutidiz/frame-rust/blob/f2ddd42d200d60a9e3ce2eda7160db099b7824b3/crates/render/src/live2d.rs#L22)). [Mocari's own repository](https://github.com/Eatgrapes/Mocari) and [0.4.3 manifest](https://docs.rs/crate/mocari/0.4.3/source/Cargo.toml.orig) declare MIT and a backend-neutral experimental compatible runtime, while noting model/vendor rights remain the caller's responsibility. The reviewed metadata is not a provenance, security, performance or full coverage proof; mocari was not cached locally, downloaded, built or added. Before considering a vetted independently licensed optional dependency, verify exact release/source/checksum, no restricted code or asset provenance, file/texture input authority (no path-based loader on untrusted archives), bounded parsing/animation and API compatibility with our wgpu24 path. Official proprietary binaries or sample models must not be copied/bundled without an appropriate separate license. |
| Other combined scene paths | Independent adapters already handle encoded PNG/JPEG/WebP TEX, compressed mips, atlas motion, host-authorized particles/user properties, etc. The new combined material/script path deliberately only resolves its validated raw TEX subset with static effects and transforms. Sprite/mip/encoded/particle compositions with scripts, dynamic effect parameters, full vector/scene-layer APIs, pointer/audio/media events and complex blend/mesh remain unsupported here. No implicit user author script load. |

## Concrete adoption plan (read-only host boundary check)

- Minerva checkout HEAD `0e8af489c8e8597d6d9b5e7446b2ecd5b4102d24` was
  inspected only for the existing integration contract. `package.json` still
  pins `@wallpaper-surface/sdk` to the existing public
  `e1cd8799406da7c50b1cf17c317a82ef5989aeb3`. `src/workbenchBoot.ts` gates
  the build-time factory on ready+enabled `system:wallpaper-surface`;
  `src/features/background/WallpaperSurface.tsx` currently defines checked
  static-image/video source/factory ports, AbortSignal, exact-size onFrame,
  visibility, transitions and fallback. Merely updating the JS dependency
  cannot activate the new Rust native script scene backend. Keep these ports,
  existing theme layout and plugin default-off semantics. Add a separate checked
  scene source/factory/backend capability only after SDK publish/pin approval.
- Sombra checkout HEAD `7dc4dd4b4fc20605d67c4a54158e4833f2a45d98` docs
  `docs/WORKSHOP-SCENE.md` and `docs/WORKSHOP-WEB.md` describe the existing
  WebWallGL 3.3.0 opaque frame and restricted asset broker, SceneScript off,
  separate isolated WebView2/WGC/PNG path and first-usable-frame transition.
  Do not simply enable author eval or weaken isolation. The existing broker's
  validated source identity should issue exact package/document/resource grants
  for the native Rust inspector and safe script preparation, or report fixed
  unsupported-feature diagnostics while retaining the prior background.
- For a first production integration proof, use an **original synthetic**
  package with clock, calendar, transparent transformed image and opacity.
  Load the pinned SDK into the host's Rust side via optional dependency and
  prepare immutable runtime/renderer off its UI/frame thread. Every host
  source, exact extent/size serial, visibility, abort and revision binds to
  SceneSession permits; only current successful first frame replaces the old
  background; old lease/receipt cannot resurrect a source. The CPU reference
  FrameStream + browser createFrameStreamSurface may provide a measured,
  explicitly bounded compatibility fallback, not an assumed fast 4K path.
- The direct native adapter currently submits same-device native WGPU command
  buffers only; Tauri WebView canvas is **not that device** and there is no
  verified WGPU→WebView texture import. A native composition/shared texture
  port or a bounded typed scene/property transport with its own compatible
  renderer needs deliberate host architecture and platform-specific acceptance
  (Windows, Linux, macOS). Do not silently add WGC/PNG/CPU readback to call it
  zero-copy. Preserve app UI glass/matte overlay and existing image/video path.
- Then choose one exact user-authorized already-local wallpaper/package and
  document its expected visual/clock/animation behavior. Do a read-only strict
  capability inventory first; do not scan arbitrary Steam content, load assets
  externally or auto-execute author scripts. Explicit reviewer grants for
  supported source bytes/targets and materials/effects, no network/ambient
  authority. Diagnose unsupported content precisely. Compare before/after
  source replacement, hidden midnight, current frame readiness, resource
  release, cold preparation vs warmed frame cost and same-resolution FullHD/4K
  p95/p99, cadence, source uploads and memory growth only on an authorized
  actual host workload. Physical display, GPU interop, real frame rates and
  cross-platform runtime cannot be claimed from synthetic headless tests.

No existing application changes, dependency pin updates, publication or execution of a real user-selected wallpaper has been done in this gate; a later metadata-only selection is documented below.

## Real authorized representative scene metadata checkpoint

A previously discussed locally installed scene was located through Sombra's
existing wallpaper catalog directory link and exact project manifest. No broad
filesystem scan, external retrieval, asset copying, texture/audio/video decode,
shader source read, or third-party author execution. The actual SDK index probe
now admits its exact PKGV0008 archive: 18 entries, 1,038 bytes consumed from
3,941,834 bytes. Only the exact 5,790-byte manifest and other package-local JSON
metadata/header facts were inventoried. Projection 3840×2160, one image and seven
particle layers, zero inline scripts; therefore this particular background's
missing behavior is not a SceneScript issue. Typed root settings probe shows
translated camera plus fade/lighting/fov/near/far unsupported, explicit clear RGB
and disabled bloom/parallax/shake. The opaque clear and supported disabled subset
now has synthetic exact CPU/GPU proof, but the complete real scene still refuses.

Actual material metadata: genericimage2 translucent pass with disabled depth
read/write and nocull, nonempty version combo; exact suffixless texture stem
resolves in the package. Genericparticle materials are additive/translucent
and reference textures not present locally in this package; no stock retrieval.
Four effect instances use one package-local effect document with pass binding
and constant overrides; package has a custom fragment and vertex shader (not
read). Five TEX headers are TEXV0005/TEXI0001 format0 flags2/TEXB0003, not decoded.
Seven particle layers reference two local particle systems, a child document,
color/ID instance overrides, sphererandom emitters, random lifetime/size/color/
rotation/turbulent velocity initializers, movement/alpha fade/size/color changes
and control-point attraction operators, sprite and rope renderers. Major next
real-scene coverage is richer independently implemented particle simulation,
textured sprites/trails/children and blend/effect parameter contracts, only with
verified explicit asset grants; not another script clock or generic noise
approximation. Unknown material combo, shader programs, nonintegral/3D origins,
layer flags and remaining root camera metadata prevent faithful rendering.
The real scene was never instantiated or drawn. Its precise file path is not a
repository fixture; a host must explicitly select an authorized file and review
its supported capability inventory before execution. See [package probe](package-format.md)
and [typed settings](scene-json.md) for reproduction without real asset copies.
### Ordered solid particle milestone
The additive bounded group importer and sampler cover the common *topmost
independent object* topology with one supported fixed point emitter per
literal preset, shared playhead, stable order, explicit per-group work/state
and typed material grants. This does not admit multiple emitter components
in one preset with shared capacity, child systems, random sphere distributions,
nonidentity particle transforms, textured sprites, ropes, turbulence or
instance overrides. The selected real scene remains metadata-only. Next
highest-impact particle work is host-granted texture sprite material/sampling
together with documented nondegenerate emitter geometry and the applicable
operator semantics, then the combined host adapter. Never resolve absent
stock resources implicitly.


### Explicit textured particle resources and XY geometry
The extended ordered group accepts an exact host-reviewed translucent one-pass
material and a same-package static TEX byte grant, with source pixel-center
sampling, tint/alpha, clipping, and one shared immutable base/sprite cache in
CPU and direct native GPU rendering. The original fixed-rate box and new 2D
annulus subset are independently deterministic and validated; no stock
resources, arbitrary authored shaders, rope/trail, layered 3D or turbulence.
Actual physical RTX 5080 Vulkan fixture: five exact mixed sprite frames
(two uploads/16 bytes, 12 particle dispatches/17 pixel visits) plus two
exact geometry/seek frames on a new owner. This is implementation readiness
for the supported subset, not a real installed wallpaper compatibility result.


### Actual variable particle profile evidence

The exact selected local package's three particle definitions were inspected
again without reading non-JSON material/shader/media payload. All three have
a non-binding configured particle capacity even for worst-case lifetime:
ceil(rate * max_lifetime) is respectively 3, 11 and 9 against capacities
8, 32 and 32. The original variable profile now handles that mathematical
case; random initial size/color/alpha, ordinary velocity and normalized
size/color curves have exact synthetic CPU/native proof. This does not
mean any of the three authentic definitions now loads: component IDs,
nonidentity directions/transforms and omitted/default fields, active flags,
child system/control point graph, different blending and missing texture
authority, arbitrary angle initialization, turbulent velocity, rope
renderer/control attraction and authored material/effect programs remain
concrete barriers. No user asset payload or shader source read and no real
scene initialized.

## Prioritized compatibility and integration handoff

The recommendation is to stop counting isolated tokens as parity. Advance
through a few end-to-end gates ranked by the actual scene evidence and by
common wallpaper behavior. The user-selected Cyberpunk scene remains an
inventory and strict refusal witness, not a shipping visual demo.

| Priority | What is needed and what is already proven | Acceptance boundary |
| --- | --- | --- |
| 0. SDK-to-host contract | Headless CPU SceneSession, bounded FrameStream, same-device native scripted scene path, original safe inline clock/calendar scripts, current optional texture/particle/media adapters are implemented and have synthetic exact witnesses. They are separate entry points, not a universal combined loader. Build a host-facing capability/diagnostic route that selects an exact supported subset, validates all grants, and returns typed unsupported reasons. | Existing default-off Minerva plugin and Sombra prior first usable frame retained. Prepare off UI/frame thread, grant exact package bytes/paths and declared budgets, only current generation may publish; preserve visibility/abort/size/revision, first receipt and stale release. Original synthetic clock, animated media and particle fixtures first; no public host changes or dependency update until authorized. |
| 1. Common authored image material/effect graph | Actual image uses genericimage2/version combo and four effect instances with pass bindings/constant overrides, not a literal one-pass texture. Static typed effects and reviewed translucent raw/mip/encoded TEX currently form the supported 2D reference. | Independently specified bounded material descriptor graph: per-instance texture/resource and typed uniform bindings, explicit reviewed stock-equivalent operation mapping, port known effects through original typed operations first; fail unsupported active passes/combos. Any custom shader path is a **separate** explicitly authorized compile/validation boundary (include/path restrictions, no ambient filesystem, bounded resources/pass graph, validated shader stage/IR and original adversarial plus exact pixel fixtures). Never copy/reconstruct protected stock shader sources or auto-enumerate installed stock assets. |
| 2. 2D camera and coordinate semantics | Real scene orthographic projection and translated camera; existing CPU/native image geometry covers top-left/anchor, scaling, right-angle rotation and typed clear. Camera, lighting/fade/fov/near/far are explicit metadata issues. | Document and prove orthographic 2D pan/projection/coordinate transforms, dimension and layer-origin mapping separately with original fixtures. Default/inactive editor preview metadata may be allowed only after official semantics established. Never ignore an active camera or approximate 3D perspective as a 2D flat scene. |
| 3. Particle graph | Ordered topmost independent solid and static textured sprites now use one deterministic sampler buffer/shared texture cache, finite XY box/annulus, variable non-binding life and ordinary motion, initial randomized size/RGB/alpha and lifetime size/color. Real three preset capacity bounds are feasible but actual rendering still blocked. | Next shared primitives: independently authored arbitrary 2D sprite angle/mesh geometry, explicit additive/source-over material policy and exact host grant for referenced external-but-authorized texture; preserve pixel/work budgets. Then rope/trail connectivity, child/control-point transitions, instance overrides and documented turbulence/force state. A binding random-lifetime capacity needs explicit bounded historic admission/checkpoint replay/seek policy. No silent defaults/stock path fallback. |
| 4. Indexed 2D model / Live2D | No indexed/deformed geometry, mask/draw-order/offscreen compositor, MDL skinned mesh parser or actual Live2D model runtime. The [Mocari audit](live2d-runtime-audit.md) confirms a viable optional experimental model/runtime API, not a vetted dependency import. | First original indexed mesh/UV/texture/mask CPU oracle and same-device native test, then vetted device-independent model adapter; no proprietary Cubism software, user model or upstream sample assets until individually authorized. Separate feature and actual package dependency/license/isolation review. |
| 5. True 3D and broader render pipeline | Real camera metadata currently rejected; other WE scenes may require perspective/depth/cull, real lights, model bones, deformation, shadows, geometry shaders. This is not equivalent to supported flat composition. | Separate render graph with depth/lighting/mesh contracts and independently verified camera/coordinate semantics. Do not promise full WE/stock shader parity from an RGBA rectangle pipeline. |
| 6. Other source families | Static image, animated GIF/APNG/WebP, typed raw/encoded/mipped TEX, explicit bounded host-granted silent local video and browser frame transport already have opt-in fixtures. No actual general web/Live2D/YouTube/app wallpaper adapter or full real-time native video host. | Authorized host media/embed adapter behind source-specific capability and isolation; YouTube only an official authorized embedding/session path, no downloads or bypasses, don't fetch or reproduce protected music, no arbitrary app capture by default. Windows/Linux/macOS separately qualify backend and lifecycle. |

**Release/adoption acceptance, in order (no current publication):**

1. Freeze exact independently reviewed SDK source, lockfile, LICENSE/NOTICE,
   optional feature graph and package contents. Run current default and
   selected union acceptance once, targeted local actual GPU proofs, packed
   browser consumer checks, and independent cross-cut review. Do not imply
   Windows local GPU tests qualify Linux/macOS or real GUI presentation.
2. On approval only, publish exact Git commit in the existing SDK repository;
   pin exact version/hash in the downstream host rather than unreviewed
   floating branch. Keep optional feature flags default off and explicitly
   acknowledge code size/dependency/build implications. SDK itself remains
   headless, no host UI implementation.
3. For the host Rust adapter, generate a fresh immutable source owner,
   explicit allowed resource bytes, document/material/effect/script review
   grants and limits. Inspect first, distinguish unsupported from malformed
   and denied, decline automatic execution. Script JIT/compile and heavy
   asset preparation on dedicated worker, not render/UI thread. Expose one
   accepted current-source frame path; do not merge unsupported independent
   scene adapters by assuming all their semantics compose.
4. Prove native same-device consumer or explicit bounded RGBA FrameStream
   path. Browser/WebView presentation is not automatically GPU sharing;
   do not insert an unmeasured CPU copy and call it native zero-copy.
   Record real source/frame owner, fresh size revision, presentation receipt,
   hide/reveal, replace/abort/failure and resource reclamation. Target app
   settings/glass/overlay are kept by host, not SDK.
5. Controlled original FullHD/4K fixtures: fixed cadence, p95/p99 duration,
   source/mesh/glyph upload counts, skipped frames, GPU submissions,
   outstanding buffer/texture/decoder leases, memory after bounded run and
   hidden no-work case. Separate cold preparation vs warmed updates.
   Prior WebGL texSubImage2D A/B was slower for its tiny trial; don't change
   a production path based only on counters or other project's benchmarks.
6. Only after capability admission and visual acceptance of original
   fixtures, explicitly authorized local real scene: exact immutable
   package/resources, no stock download or implicit custom program
   execution. Verify expected appearance/behavior on real backend, fail
   visibly and keep prior frame if unsupported. The selected Cyberpunk
   package still lacks required inputs/features; choose another explicitly
   authorized supported wallpaper as initial live integration proof rather
   than treating this refusal as a rendering regression. No full coverage
   claim until a representative independently reviewed corpus actually
   runs, not merely parses.


### Exact custom-effect source decision (metadata only)

The selected project's JSON contains no license declaration or license-related
key; verified PKGV0008 contains no license-named entry. The referenced custom
effect material has one package-local vertex (2,712 B) and fragment (2,868 B)
entry, explicitly linked by its shader reference. The material describes
normal blending, disabled depth test/write and no cull. It declares no
texture bindings, combo map or constants at that stage. The four instances
of the same effect each supply three texture slots; three additionally have
one instance-specific constant override. The main image pass has one texture
and a nonlocal version combo; particle materials declare one nonlocal
texture each with translucent/additive behavior. These are structural
descriptor facts, not shader instruction or GLSL/HLSL dialect conclusions.

Because rights/provenance of these custom shader sources and the required
includes were not established, no shader bytes were read, compiled,
copied, classified for code/macros or executed. No stock or missing texture
was fetched. The next design should prioritize explicit per-instance
pass/resource/uniform graphs, a trusted authorized material mapping and a
bounded validated author-shader pipeline only after a separate review;
the exact source pair does not itself need depth test/write activation.


### Explicit per-instance typed effect graph gate

The actual selected package's four effect instances have version 1 and
one material/pass; the effect descriptor declares three dependencies.
Each instance has slots [null, missing/external stem, local texture];
three contain one finite literal three-component string constant. The new
[reviewed binding adapter](effects.md#explicit-versioned-effect-pass-bindings-optional-scene-json)
adds exact version/material/order, explicit role-scoped texture slots,
typed scalar/vec3 constants and same-extent source-local masked tinted mix,
opacity, blur and mix. It preserves source-path cache and deduplicates
equal effective typed bindings, not raw effect path alone. The unknown
custom pair, nonlocal texture and real author uniform meaning are still
unavailable/unverified and are neither guessed nor executed. Actual
permission/provenance, typed semantic mapping or a separately reviewed
shader parser/sandbox, and missing asset authority are the remaining
material barriers (see ranked handoff above). No real scene drawn.

