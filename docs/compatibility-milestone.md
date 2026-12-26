# Headless SDK compatibility milestone

Status: independently implemented local candidate; no complete Wallpaper Engine
compatibility, release, npm/crates.io publication, or production host integration
is implied. Preserve the existing public image/video API and default dependency-free
Rust build. Reference behavior and limits are in [scene-compatibility.md](scene-compatibility.md).

## Working now

- Typed civil clock/date and monotonic playhead, daily/ordinary numeric timelines,
  explicit bindings, text/opacity/visibility property patches, timer/event protocol,
  pause/resume/seek, exact scoped source lifetime. This is data-only, not an arbitrary
  SceneScript interpreter.
- Strict PKGV index, literal scene JSON, flat material/model/TEX resolution,
  exact host grants, raw RGBA/R8/BC1/2/3 and optional LZ4 storage, canonical raw
  nonvideo mip metadata, TEXS0001/2/3 exact integral atlas sprite animation, CPU transformed images,
  text, host-reviewed static effect stacks, deterministic solid point particles.
  Unknown scripts/materials/objects/format variants fail explicitly rather than
  being silently claimed compatible.
- Optional host-granted real outline font rasterizer for simple one-line LTR ASCII/Cyrillic; original synthetic TTF clock and unique process-local font cache revisions verified. Optional static PNG/JPEG/WebP decoder for authorized image bytes to existing RGBA8 scene resources; animation/orientation variants explicitly unsupported.
- CPU offscreen reference and per-scene glyph/asset reuse. Browser GPU image/video
  bridge and supported S3TC direct BC upload; explicit host-driven CPU RGBA8 fallback.
  The existing video upload default stays unchanged: a modest isolated 4K60 A/B
  found the proposed storage-reuse path worse in CPU p95 (6.5 to 9.3 ms on that
  trial), so we did not make it the default or claim a general FPS improvement.
- Optional `native-gpu` headless wgpu 24.0.5 renderer. Same-device texture/queue
  API, exact selected transformed image/sprite, dynamic R8 glyph-mask text,
  topmost solid particles, direct BC1/2/3 raw mip resources and explicit topmost
  native BC layers, shared typed GPU effect graph (grade, opacity, mix, clipped
  rolling blur). Actual small RGBA comparison fixtures run on Windows RTX5080
  Vulkan, not desktop capture or a UI wrapper. No production CPU readback.

## Earlier native-core verification (before optional font/image features)

Windows local offline Rust `cargo test --locked --offline --all-features`:
113 ordinary tests passed, 6 hardware tests explicitly ignored until requested.
`cargo test --locked --offline --no-default-features`: 87 passed.
`cargo test --locked --offline --all-features --test native_gpu -- --ignored
--nocapture --test-threads=1`: all 6 actual RTX5080 Vulkan tests pass (2.94 s
for this tiny suite, not a rendering throughput metric). Strict all-target
all-feature Clippy, rustfmt, whitespace check and package contents pass.
The old intermittent VP8 cross-conversion comparison was repaired in test-only
instrumentation by observing the actual uploaded texture and retaining the
independent decoded-source and grade checks. No grade tolerance was weakened and
no production video change. See [performance-gates.md](performance-gates.md)
and [native-gpu.md](native-gpu.md) for precise counters and boundaries.

Native image, glyph, solid particle, BC overlay, typed effect and blur
fixtures all match CPU bytes for their selected inputs; BC endpoint/alpha
proof does not promise universal hardware interpolation precision. Actual
GPU resource counts are not physical VRAM. One optional capacity A/B reduced
parameter allocations 6 to 2 with 512 extra logical retained bytes; default
incremental behavior stays. The alpha-weighted rolling blur includes a 258x258
integer carry fixture and explicit 16-byte/pixel scratch admission. No real
4K native timing or Linux/macOS runtime compatibility claim. Windows and Linux
native dependency metadata resolved offline; macOS closure not cached.

## Font + static media integration milestone

Optional `font-raster` directly uses cached permissive ttf-parser and
ab_glyph_rasterizer; a higher-level wrapper with a yanked transitive dependency
was not admitted. No installed/font asset used: original generic TrueType
fixture generated from test code. CPU and RTX5080 tests verify changing clock
outlines and replacement across independent font instances, with globally
unique process-local cache revisions. Five full native frames exactly match
CPU, four R8 uploads=8960 bytes, six cache hits, no image source upload.

Optional `image-decode` uses cached image 0.25.10 with only PNG/JPEG/WebP
enabled. Exact host-granted synthetic RGBA PNG/WebP and grayscale JPEG decode,
straight alpha preserved, explicit format/animation/orientation/depth/budget
refusals. Neither codec nor font API is a hostile-input sandbox; the host
supplies reviewed authorized bytes. No external licensed font, image or media
was fetched. See [font-raster.md](font-raster.md) and [media-image.md](media-image.md).

Actual integrated native pipeline now runs three complete 112x24 frames from
PNG/WebP/JPEG decode + actual synthetic outline clock + shared native grade
and rolling blur effect graph on RTX5080 Vulkan; each byte equals CPU, repeat
clock frame is identical. 3 image uploads = 96 bytes total, 2 R8 uploads =
4480 bytes and 1 glyph cache hit. Effects reuse 2 targets, 1 parameter buffer
and 1 43,008-byte blur scratch across all frames. Source/output are same-device
GPU textures; only test observation reads back. No performance/host claim.

Final cumulative candidate verification after both optional modules: **117
ordinary all-feature Rust tests passed**, **87 default-free tests passed**,
and all **8 explicitly requested RTX5080 Vulkan hardware tests passed** (3.96 s
for this small hardware suite; not throughput). Strict all-target/all-feature
Clippy, rustfmt, whitespace and package content checks passed. Default Cargo
tree remains the SDK root only. Each feature and combined pipeline independently
reviewed; font-instance cache collision identified and corrected before acceptance.

## Authored encoded texture and runtime admission checkpoint

SceneScript candidate/isolation audit is recorded in [script-runtime-audit.md](script-runtime-audit.md).
No JS engine or guest cached; no download/toolchain change or script execution.
Exact local authorized real package not identified in SDK/Sombra reference docs.

Modern static encoded TEXB3/B4 now connects the optional static image decoder
and actual literal package/model/material resolution with separately granted
exact package-local PNG/JPEG/WebP payloads. Optional LZ4 storage distinguishes
stored bytes from decompressed encoded image bytes and remaining RGBA work.
Three direct and two authored package tests pass (one shared texture decoded
once and composited through actual Surface; mixed raw/encoded assets exact).
Old raw decoder/importer remains strict. Independent review GO. Cumulative at
this checkpoint: 122 all-feature ordinary tests, 87 default-free, strict
Clippy/rustfmt; image-decode alone without LZ4 also passes three tests. Native
hardware suite prior eight tests unchanged; no new native source code in this gate.

Modern TEXS2/3 adds floating wire-field admission only when exact integral,
zero-shear, single-atlas, same-size rects; TEXS3 logical canvas equals frame
and its eight bytes are charged to table grant. Authored package + Surface
seek pixels verified for both variants; actual RTX5080 fixture eight complete
frames match CPU, two texture uploads (32 bytes) across two scene identities,
no per-frame atlas reupload. No additional dependencies or copied code.

## Remaining priority (not just renderer micro-optimization)

1. A permissive sandboxed SceneScript runtime acquired/reviewed independently,
   with deterministic user/time/media/input API and enforceable memory/deadline/
   host capability isolation; no arbitrary script execution by default. Boa/QuickJS
   were not cached on the reviewed device, so no unvetted engine was installed.
   Full text shaping/kerning/bidi/fallback and WE font metrics still require a
   separate typography gate.
2. Broader material/shader, complex authored object/particle/animation, encoded
   TEX integration and native video format compatibility. Static host image
   decode does not imply a native decoder for continuous video or GIF. No stock
   shaders or assets copied. Live2D
   needs a separately reviewed runtime and asset-license strategy. Web/video
   remote sessions need explicit authorized host source adapter, not downloads.
3. A narrow authorized real local-scene fixture set. This checkout currently
   has only self-authored synthetic fixtures; no Workshop asset has been fetched.
   Compare actual behavior and identify unsupported features per scene. Test
   platform and real fonts, not screenshots of a toy app.
4. Stabilize and review a coherent SDK version and exact API/feature pin. Only
   then update the existing Minerva library dependency and verify a focused
   real application flow. Keep Sombra/Minerva UI and sandbox unchanged unless
   separately scoped; native same-device output is not WebView cross-device
   interop. Resolve that adapter explicitly before claiming actual widgets fixed.
5. Measure real authorized FullHD/4K workload and platform lifecycle before
   claiming speed/portability; continue performance work based on actual
   bottlenecks rather than unbounded incremental kernel micro-gates.
### Headless live host stream
Additive Rust FrameStream/SceneSession and browser createFrameStreamSurface:
latest pending plus one owned Rust lease, explicit source revision/size serial/
visibility generation, exact first-presentation receipt and release; synthetic
CPU clock pixels and local WebGL latest-wins proof. See [host integration](frame-stream.md).
No IPC/broker/host-app changes, native GPU import or arbitrary SceneScript.

### Local animated GIF/APNG/WebP
Optional bounded host-granted frames, deterministic durations, restore-previous/
background disposal and explicit repeat/background policies. No automatic
encoded loop inference, untrusted decoder sandbox, native video or remote
content. See [animated images](animated-image.md).

### Optional external process video
Host-granted existing FFmpeg/ffprobe, fixed pipe-only decode of bounded local
silent VP8 Matroska/WebM and pipe-decodable H.264 MP4 clips; deterministic
fixed-rate CPU RGBA samples and FrameStream permit. No linked/bundled FFmpeg,
remote media, live streaming, OS sandbox or host integration.
See [external video](external-video.md).

### Isolated synchronous SceneScript subset
Experimental opt-in native Wasmtime + original zero-import QuickJS-NG guest,
host-injected time/seed, strict granted property/timer actions and per-Store
memory/fuel/epoch/cancel. See [SceneScript](scene-script.md). No ambient host
imports, Sombra/Minerva activation, automatic author script loading, or full
Wallpaper Engine API parity.

Engine v2 additionally provides callback-only `engine.timeOfDay`, `runtime`,
`frametime`, `setTimeout`/`setInterval` with cancel closures, merged budgeted
engine/SDK timer namespaces and no ambient imports. Actual synthetic Moscow
clock plus calendar survives a hidden midnight boundary with no hidden calls
or draw, initial current-visible frame and exact scoped text pixels. Trusted
backend prewarming and scene script construction belong on a non-render,
non-UI worker; see [SceneScript](scene-script.md). Host activation is still
separate.
### Explicit authored inline package binding

Combine scene-json + scene-script: strict in-memory package manifest inspection,
exact host review grants, independently isolated bound Text/Opacity Stores,
shared atomic scheduler with aggregate budgets, and ScriptedSceneSession's
existing bounded frame transport. No automatic execution, arbitrary author
modules, stock scripts/assets, full WE scene graph, native GPU wrapper, or host
activation. See [SceneScript package binding](scene-script.md).
### Native authored package scene output

The native wrapper consumes the same explicit script package/session lifecycle
and one shared SceneRenderPlan, then optional typed same-device effects and
actual trusted consumer command submission. No CPU pixel bridge/readback in
production, no duplicate script tick/raster. Actual original tiny package with
clock/calendar/opacity plus image and grade/blur: two exact visible CPU/GPU
frames on RTX5080 Vulkan across hidden midnight, one image/4 glyph uploads,
zero hidden draws, generation/revoke and panic safety. This is native SDK
capability, not desktop host activation, platform interop or a 4K FPS benchmark.
### Combined authored material and script route

One exact package-local model/material/raw TEX chain, explicit static effect
and shader grants, baked-stack dedup, existing source sampling + transforms,
inline exact-granted clock/calendar/opacity scripts, shared CPU/direct native
lifecycle. Original transparent 2×1 texture/2 transformed layers yields two
10×6 hand-oracle and RTX5080 byte-exact frames, one raw decode + one shared
static effect bake + one native baked resource upload (8 B), four glyph uploads
(36 B), no hidden draw. No manually flattened source grant in this new path.
See [remaining formats and concrete host adoption](adoption-and-gap-review.md).
### Real package index and typed settings/material subset

A previously selected local scene (Cyberpunk Soldiers) technically exposed a
real compatibility blocker: exact PKGV0008. The actual metadata-only SDK probe
now reads its 18-entry 1,038-byte index; separate typed settings inspector
reads only its 5,790-byte manifest and explicitly reports remaining unsupported
camera/lighting/clipping/fade settings. The scene itself is not rendered.
Independent normalized opaque clear, safe disabled root controls, reviewed
translucent + disabled depth/nocull and one exact suffixless texture mapping
have synthetic hand/CPU/native GPU proof: 5 exact RTX5080 visible frames and
one 8 B texture upload, no clear texture, original transparent default restore.
See [actual remaining authored gap](adoption-and-gap-review.md).
## Cumulative local integration-readiness checkpoint

Final current local source regression on ROMAN Windows: **96 default/no-feature
Rust tests passed, zero failed/ignored**, and **163 all-feature Rust tests
passed, zero failed, 17 explicitly ignored host/GPU-only tests** (not silently
skipped ordinary code). Source builds used the existing target, two jobs and
two test threads; default dependency tree remains the root package only.
Actual script unit/integration/author-package tests ran in the all-feature
suite. Strict all-target/all-feature Clippy, rustfmt and whitespace checks
passed. Previously run explicit physical RTX5080 headless tests remain
separate from these counts; current profiled authored gate's physical test
proved 26 exact CPU/native frames across backdrop, solid groups, textured
groups, random XY geometry and variable life/appearance. These counts do not
establish physical display throughput.

Actual packed browser checks on installed Chrome 159.0.8154.113 and Node
26.2.0: three passed, zero failed/skipped. Both standalone and root package
archive member/integrity readbacks and ESM consumers passed; npm packed
offline with scripts disabled, no posting/publication/install, no external
assets. Standalone archive SHA-512 integrity:
sha512-MhA4eI3HMUHpe6pWM6YKgkoBif5CD3VIPyId0zxROwLlLYBXQFbXAHrjnWn/mD/5glTFx9U0jCwNQtI6dvUitQ==.
Root archive SHA-512 integrity:
sha512-HV54U2G5pGPkSqbXXH4jjXXxq0W3Q20pwEyVXVW94VIK2jm5/EJ6Muubv0JSkEV7yHH0coDm+kDwMVLWchaT9w==.
These are archive integrity values of the specific packed source and local
tool invocation. Browser actual local procedural silent VP8 input, independent
decoded-source witness, snapshot 26 samples and direct texture 24 samples,
maximum color delta zero for each, strict display/blur/pacing/retirement
proofs; no relaxation of the prior grade threshold. Software GL was not
explicitly requested, but this is not physical Chrome GPU/FPS verification.

The release candidate is local source only, on the original released-base
main checkout with empty index; no package publication, host changes, live
scene execution, external media, or stock/custom shader source access.
See [integration/adoption and real compatibility gaps](adoption-and-gap-review.md)
and [Live2D read-only audit](live2d-runtime-audit.md) for the next exact
approved scope. Git commit and host pin/activation are separate actions.


### Subsequent bounded effect binding gate

After the cumulative 96/163/3 packed-browser checkpoint, the additive
reviewed per-instance texture-slot and constant effect adapter was qualified
separately. Final focused all-feature flat-assets: 29 passed, one explicit
hardware test; physical RTX5080 Vulkan test included three exact new bound
effect frames and all prior 26 frames. Original transparent package
fixture: three raw source/side decodes, two distinct bakes and one cache
reuse, four actual typed passes, two immutable native 8-byte resources
uploaded once. Strict default/scene-json/all-feature Clippy and format
checks, independent design/code review GO. The preceding full union applies
to the unchanged earlier code checkpoint; this later module has focused
regression and compile/review proofs, not a rerun of the full 163 suite.
Browser package source is unchanged. See [effect binding docs](effects.md).

