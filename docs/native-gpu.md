# Native GPU renderer (optional, headless)

Enable `native-gpu` independently of the dependency-free default, with
`wgpu` 24.0.5 pinned and native WGSL/DX12/Metal features (target-specific
Vulkan/GLES as selected by the library). The native SDK imports no window,
desktop capture, application interface, stock shaders or author code. The
host provides the adapter's own Device and Queue; no global installation or
system configuration changes. The renderer is not a Tauri/WebView GPU
sharing adapter and has no implicit OS-window capture or CPU readback path.

## Shared scene view

`Scene::render_plan()` borrows the same validated Scene used by CPU reference
paint. Its ordered visible image/text items have exact immutable image
resources, source sprite rectangles and geometry/opacity, with opaque
SceneIdentity for cache scope. CPU paint consumes that same view. Scene IDs
from another source never reuse existing native textures merely by matching
numeric resource IDs. The view borrows the scene so it cannot change while
GPU work is encoded. Resource textures cache per scene identity and exact
resource ID; atlas frame, transform, tint, opacity and viewport changes need
no image reupload. The image-only `render` entry point still returns explicit UnsupportedText;
`render_with_text` is an explicit host-rasterizer opt-in. CPU text/runtime paths remain intact.

## Actual headless renderer

The optional `native_gpu::NativeRenderer` owns source RGBA8Uint textures and
one packed straight-RGBA buffer plus RGBA8Unorm output texture per requested
frame slot. Original WGSL computes the same pixel-center nearest/linear,
frame-local clip, right-angle rotation and color/tint/alpha as CPU reference.
Integer guard checks prove coordinate products and weighted sums fit the
shader arithmetic. Exact two-limb sums and bounded quotient search preserve
single bilinear rounding; CPU reference alpha formula is carried across to
integer source-over. A compute dispatch visits only clipped image pixels per
layer; a final compute pass copies packed channels to a native output
texture. No screen readback or PNG/image encoding in the renderer. More
dynamic authored effects, textured particle GPU rendering, arbitrary compressed scene layer placement,
and shader translation are subsequent gates, not this proof.

The host supplies source/working byte, layer and visible pixel blend grants,
plus configurable nonzero frame slots (not a system-wide limit). The working
grant includes storage/output per slot and aligned parameter buffers. Device
limits, coordinate representability and dispatch limits are validated before
submission. Logical byte counts omit allocator/driver overhead and are not
measured physical VRAM. A slot waits for its own actual prior renderer
submission before reuse; renderer waits all on scene identity/extent change
as applicable, close retires resources. Binding/parameter buffers are scoped
to the same slot. This does not claim optimal GPU queue size or FPS.

`GpuFrame` exposes a borrowed texture, same-device/queue and submission
witness. A host must submit consumption on that same queue **before**
releasing the borrowed frame or requesting another; FIFO then orders that
consumption before subsequent writes. Holding an owned texture/view clone
and submitting consumer work later is not a fence and not supported by this
borrowed contract. WGPU manages submitted-resource lifetimes; renderer waits
its own submission, not an unsubmitted/deferred foreign consumer. For a
different process/device/HTML WebGL context, a future explicitly verified
platform sharing or CPU adapter is required. Native renderer operations use
validation/internal/OOM error scopes; hosts must serialize other error-scope
stack usage on the same cloned Device. Pinned wgpu-core 24.0.5 native backend
pops error scopes synchronously (ready futures); re-audit if upgraded. Device
loss recovery beyond closing/recreating owner is not claimed.

## Evidence and dependency scope

Offline cached wgpu/core/hal/types/naga supply MIT OR Apache-2.0 licenses.
Pinned root lock metadata resolved for x86_64-pc-windows-msvc (84 packages
including SDK, listed MIT/Apache/Zlib/ISC/CC0/Unicode permissive licenses) and
x86_64-unknown-linux-gnu (64 incl SDK). This is metadata/license category
admission, not full source/vulnerability/security audit or package publication;
release distributors must preserve applicable notices. The optional target
closure for aarch64-apple-darwin could not resolve offline (`block 0.1.6` not
cached), so no macOS build/runtime claim. Linux metadata resolution is not an
actual Linux build or GPU test. Default features still require no third-party
runtime dependency. No global dependencies or toolchains were installed.

On Roman's Windows machine, a low-parallelism offline build and explicit
ignored hardware test (`cargo test --locked --offline --features native-gpu
--test native_gpu -- --ignored --nocapture`) used actual NVIDIA GeForce RTX
5080 discrete adapter, Vulkan, vendor 0x10de. First shader validation exposed
a reserved WGSL identifier, which was corrected; the next actual test passed.
Four original synthetic complete frames (shared image and sprite textures,
nearest/bilinear sampling, clipping, quarter turns, tint, alpha, frame changes
and resize) matched every CPU reference byte. Test-only GPU readback copied
output pixels once per proof frame, not part of rendering API. Two source
uploads, 32 submitted source bytes, 16 clipped layer dispatches, 98 visited
pixels, two slot configuration with 3 prior-submission waits, four slot
allocations across resize, 32 retained source bytes and 3120 logical working
bytes. New source with same numeric ID reuploads and shows correct pixels;
visible text fails explicitly before mutating live cache, close retires state.
These are actual hardware results on one adapter with small synthetic
fixtures, not throughput, VRAM, cross-device zero-copy, universal driver or
Sombra/Minerva integration evidence.

## Native glyph masks and dynamic text

`render_with_text(plan, rasterizer, font_revision, GpuTextBudget)` takes the
same host `TextRasterizer` interface as the CPU reference. It renders coverage
into a cached R8Uint GPU texture, keeping RGBA image source residency and
text-mask residency separate. Exact font identifier, size, text, scene
identity and host font revision scope the cache. Stale/unused glyphs are
retired, and entry, UTF-8 key, per-frame UTF-8 and coverage-byte grants are
preflighted; there is no hidden font loader or author code. Hosts must advance
`font_revision` if font shaping/rasterizer output or font configuration changes.
This caches masks, not complete rendered scenes. Text coverage uses the CPU
reference's single integer rounding for alpha before normal source-over.

On RTX5080 Vulkan, a second explicit ignored GPU test rendered four complete
clock frames with two sharing text layers (00:00:00, 00:00:01, wall-clock
jump back, font revision update), comparing every GPU byte to CPU. One image
upload/4 bytes, 3 rasterizations, 5 cache hits, 3 mask uploads/72 total R8
bytes, 2 evictions, 1 retained glyph/24 coverage bytes/8 UTF-8 key bytes.
Zero-entry grant rejected without changing live statistics. Both the original
image test and new text test passed, 2/2 on the same adapter. This is measured
synthetic cache/work and pixel equivalence, not a platform font, SceneScript,
FPS or real host clock/widget integration claim.

## Native solid particles

`render_with_particles` and `render_with_text_and_particles` admit a borrowed
`GpuParticleOverlay` in explicit topmost order. The same validated rectangle
clipping is used by CPU `ParticlePainter` and native commands; a dedicated
solid compute pipeline needs no sprite texture and uses the same exact
straight-alpha blend. `GpuParticleOverlay.live_particles` bounds all supplied
particles, including clipped/transparent; `GpuBudget.layers` and
`pixel_blends` include the overlay. Invalid geometry or budget fails before
GPU cache mutation. Each admitted visible sprite is currently its own ordered
compute pass (no batching claim); tiny per-sprite parameters share normal
frame-slot buffers and completion fences. No per-particle pixel upload or
extra RGBA frame is needed. `ParticleScene::render_plan(live_particles)`
exposes the authored literal scene's borrowed base plus deterministic sampled
playhead without CPU painting, with the same scope as its existing CPU API.

A third native GPU proof on RTX5080 Vulkan matched every CPU pixel across six
synthetic playheads including repeated/rewound time, clipped overlap and
alpha fades: 10 solid dispatches/66 pixel visits, exactly CPU counts; one
64-byte base image upload (no particle textures), two frame slots, six
parameter allocations as the initial per-slot buffers grew with more visible
sprites. One sampler unchanged-playhead cache hit, invalid/nonfinite and
zero live grant failures preserved GPU stats. The authored PKGV fixture
also verifies borrowed base/sample state at its clock step (CPU test), not
an end-to-end live Sombra integration. All three native hardware tests
passed. Future work should reduce parameter growth/dispatch overhead with
bounded pooling/batching measured against this exact reference.

### Parameter-buffer reserve A/B

The default constructor continues incremental parameter allocation.
`NativeRenderer::new_with_parameter_reserve(device, queue, budget, jobs)`
optionally reserves host-selected visible draw capacity (+1 output pass)
per frame slot, charged to the existing layer/work grants and device limits.
Only actual per-frame parameter bytes are written; jobs may grow beyond the
reservation under the same normal grants. The reserve is not a new cap.
The same six particle frames on RTX5080 were rendered again with a reserve
of five draws; each byte and source/particle work count matched the default.
Parameter allocations fell from 6 to 2, final logical retained work rose
from 2816 to 3328 bytes (+512). Both policies are kept; this is allocation
work accounting, not an FPS, CPU time or physical VRAM benchmark. Invalid
reserve greater than layer grant and reserve exceeding work grant reject.

## Native BC1/2/3 resources with raw mips

`native_gpu::compressed::NativeBcTexture::upload_display_encoded_unorm`
accepts the independently validated `TextureMipChain` directly, with an
explicit total block-byte and mip-count grant. The Device (not just adapter)
must enable `TEXTURE_COMPRESSION_BC`; unsupported device, storage or format
fails before upload. This gate accepts only raw storage, base extent a whole
4x4-block multiple, BC1 RGBA one-bit transparency / BC2 / BC3. Physical mip
copy extents round to complete blocks per pinned wgpu-core 24 transfer
validation; logical mip dimensions remain unchanged (e.g. 2x2 and 1x1).
Uploads are direct borrowed blocks, no CPU RGBA expansion; the immutable
owned texture and submission witness permit subsequent same-device queue
consumption without calling upload again. Host chooses logical sampler and
owns texture lifetime, device/queue and error-scope serialization. UNORM is
explicit display-encoded sampling, not sRGB conversion; TEX hint bits do
not silently change color interpretation. Unsupported cases have no hidden
fallback. CPU texture decode remains an explicit separate route.

Actual Vulkan RTX5080 `textureLoad` observation tested all 21 logical pixels
of independently authored 4x4, 2x2, 1x1 mip fixtures for BC1/2/3, using both
color endpoints, BC1 one-bit alpha, BC2 4-bit alpha, BC3 explicit alpha
endpoints. Every observed byte matched CPU reference for these selected
colors/alpha. Submitted payload 24/48/48 bytes instead of 84 RGBA bytes each.
Missing device feature, insufficient byte grant and mip count reject. This
is not blanket hardware/CPU interpolation equivalence (BC decoder precision
can differ), and the renderer's default integer RGBA source path remains unchanged.
No performance or physical memory claim. All four explicit native hardware
tests passed on this adapter; no other GPU tested.

### Explicit compressed scene layers

`NativeRenderer::render_with_bc_layers` adds ordered topmost `GpuBcLayer`s to
an existing image `SceneRenderPlan`. Each borrows an already uploaded
`NativeBcTexture`, explicitly chooses mip level, pixel x/y and opacity;
1:1 logical mip size and clipping only. Same-device/queue identity is checked
before GPU mutation. Unique host-owned texture bytes (full chain, including
clipped layers) join the renderer-owned source budget for that call. Borrowed
texture counters describe the most recent accepted frame, not renderer cache;
external owners retain the immutable BC textures and must not destroy them
while in use. Queue submission uses normal WGPU submitted-resource lifetimes.
`GpuFrame.source` still identifies the base scene; hosts track explicit overlay
changes independently. Image-only `render` is unchanged. No decoded proxy
`ImageResource`, source reupload or arbitrary stock shader is necessary.

The dedicated native BC shader quantizes GPU hardware-decoded UNORM samples
then uses the normal integer opacity/source-over. It does not assert universal
interpolated BC equality or silently replace CPU resources. Six full frames
(base image plus three clipped/overlapping BC mip layers, two positions per
format) matched all CPU reference bytes for the selected endpoint/alpha
fixtures on RTX5080 Vulkan; 18 BC dispatches/114 clipped visits, one 96-byte
base image upload across all frames, two slot/parameter allocations, reused
native compressed objects, per-frame unique borrowed bytes 24/48/48.
Invalid mip and aggregate borrowed-resource budget reject with unchanged GPU
stats. CPU reference expansions exist only in the comparison test. Arbitrary
layer ordering, transformed/sprite BC layers, automatic authored-material
selection, combined text/BC overlay API and host fallback integration remain
subsequent gates.

## Native shared effect graph

`native_gpu::effects::NativeEffectExecutor` consumes a borrowed same-device,
same-queue `GpuFrame` and existing CPU-validated `EffectPlan`. The native
implementation uses its exact live pass/target indices (no duplicate graph
compiler), preserves reachability/identity aliases, and renders to reusable
RGBA8Unorm textures. No CPU readback or separately uploaded source. Three
proved operations: integer opacity, alpha-weighted mix, and exact integer
grade. WGSL grade uses signed-magnitude 64-bit pairs made of u32 limbs,
matching CPU luma/brightness/contrast/saturation rounding including maximal
16-bit gains and clip. Bounds follow 8-bit channels, 16-bit gains, brightness
[-1000,1000]; pair products and comparison denominators fit well below u64.
Live blur was initially refused until the exact separable kernel below was
validated; radius-zero and unreachable blur remain identity/dead passes.

Caller grants live pass count, pixel visits and logical bytes for peak target
pool plus aligned uniforms. Only one effect submission is in flight per
executor, and reuse waits actual prior completion; external consumer commands
are submitted on the same queue before releasing borrowed texture. Resize
retires old target pool; identity output aliases borrowed source without new
passes or retained target bytes. Foreign source, limits and grants are
preflighted, and scoped GPU errors close executor. Host remains responsible
for device/queue/error scopes and external resource usage.

On RTX5080 Vulkan, four complete 16x16 / 17x16 synthetic frames with varied
RGB/alpha and extreme signed grade parameters, opacity and branch mix matched
CPU reference byte for byte. Four live passes each, 16 passes/4160 visits,
peak 3 reusable targets, 6 target allocations total across one resize,
one parameter allocation, 3 completion waits, final logical work 4288 B.
One base image upload across source frames. Identity zero-budget result reused
source texture; tight work and visit grants leave previous stats unchanged.
Readback only in tests. No authored shader/effect compiler,
throughput or host presentation claim.

### Native exact rolling alpha-weighted blur

Live `Operation::Blur` uses two original separable compute kernels:
parallel row invocations compute clipped rolling alpha-weighted horizontal
sums, then parallel column invocations accumulate vertical rolling sums
and round to the same CPU byte formula. Each axis is linear in pixel count,
not radius squared; radius is clamped independently to logical axis size,
including u32::MAX. Horizontal weighted sums fit checked u32; vertical
integer pairs retain exact sums and half-up division, with hidden RGB
zeroed when rounded output alpha is zero. Pixel index/count and horizontal
sum representability, storage binding size, dispatch and logical work grants
are validated before mutation. The reusable scratch is 16 bytes/pixel
(weighted RGB and alpha u32); one buffer is shared across live blur nodes and
frames at the same extent, released when no blur or on resize/close. This
is not an optimized GPU bandwidth/occupancy benchmark. A 3840x2160 frame
would need 132,710,400 scratch bytes plus graph targets/uniforms, only when
admitted by the host and hardware grant; no 4K run claimed.

Actual RTX5080 Vulkan test compared four complete 7x5 -> 1x1 branch
blur/blur/mix frames at radii 1/3/u32::MAX/2 against CPU (all bytes exact),
including transparent regions and clipped borders. Twelve graph passes,
16 blur kernel dispatches and 530 output pixel visits, two reusable targets
(4 allocations across resize), two scratch allocations, one parameter
allocation, three prior-submission waits. Scratch at 1x1 was 16 B; final
logical work 792 B. A separate 258x258 synthetic whole-radius frame actually
exercised weighted sums over u32::MAX (66,564 pixels, scratch 1,065,024 B),
all CPU/GPU bytes exact. Insufficient work grant preserved previous stats.
`passes` counts compiled graph operations; `pixel_visits` charges both
blur kernel output traversals (not a hardware memory-load counter).

## Next measured gates

1. General ordered scene resource integration for transformed BC layers and
   host CPU fallback with explicit interpolation/color semantics.
2. Controlled FullHD/4K timing, upload/submission counts, queue waits, memory
   growth and hidden scheduling when an actual host workload is available.
   Compare one/two slots under identical input before claiming performance improvement.
3. Host integration via same-device native texture port or independently
   verified platform adapter; actual Windows/Linux/macOS deployment tests
   and authorized representative scenes after release/dependency review.
## Isolated authored script scene native adapter

The native authored package wrapper owns renderer/effect caches and reuses the
single script-group timing/atomic scene lifecycle. Output is synchronously
borrowed for a host command buffer, submitted by the wrapper on the exact queue;
no CPU bridge or independent script loop. See [SceneScript](scene-script.md)
for exact hidden-midnight physical RTX5080 verification and host receipt rules.
No WGPU-to-WebView/desktop sharing or OS presentation claim.
### Explicit opaque scene backdrop

A validated static clear RGB reaches the same SceneRenderPlan. The first
full-extent solid compute dispatch replaces all packed pixels, so no preceding
zero-clear is needed for an opaque backdrop; transparent scenes keep the
old zero-clear. No CPU full-frame upload or extra source image. Backdrop
pixel visits and parameter/work allocation are charged, with separate
`backdrop_dispatches` and `backdrop_pixel_visits` counters; authored layer
count is unchanged. Actual tiny RTX5080 Vulkan material/backdrop test matched
five CPU/hand-exact frames, including repeat/resize/source replacement then
transparent default restore, one 8 B active texture upload, four clear
dispatches. Test-only readback. Prior solid-particle and authored-native
physical regressions also passed after this common initialization change.