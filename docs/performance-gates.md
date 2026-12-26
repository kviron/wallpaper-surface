# Rendering performance gates

Frame-rust behavior references (3.3-era pinned source 26da6f6):
[bounded upload staging](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/crates/render/src/context.rs#L408),
[shared target pool](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/crates/render/src/scene_renderer.rs#L1308),
[reuse of ping-pong targets](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/crates/render/src/scene_renderer.rs#L4764),
[direct compressed texture upload](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/crates/render/src/texture.rs#L290),
and [text update policy](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/crates/render/src/text.rs#L595).
These are behaviors to evaluate, not source to copy. Their README benchmarks
cover different machines/versions, commonly 1080p/30 rather than our 4K/60;
do not infer our FPS or resource saving from their numbers.

## P0: measurable CPU reference improvements (implemented)

The original Scene::render allocates a fresh RGBA frame and requests glyph
rasterization on every call. The additive ScenePainter owns a reusable frame
buffer and bounded glyph-mask LRU. The host grants entry count and retained key
plus mask capacity in bytes; entry allocation overhead and transient host
rasterization, actual frame capacity and resource budget remain host-owned.
Cache key is font ID, pixel size, text within an opaque scene owner and font
revision. Host changes revision if font mapping, hinting, DPI, renderer or
coverage changes. Color/opacity are applied when painting, not baked into the
coverage cache. Replacing the scene, revision change or explicit
release_buffers clears prior allocations. A closed scene rejects output and
releases retained buffers on the next call. The host can release on hidden,
close or when a previously large viewport is no longer needed.

The output borrow ties its lifetime to the painter; publish a successful view
before the next render. Failure returns no partial frame. Surface semantics,
image/video APIs and reference blending remain unchanged. The cache doesn't
change the display refresh policy or execute author scripts. Hidden frame
admission remains a host responsibility. This is a work reduction, not a
claim of GPU acceleration or physical FPS.

Deterministic synthetic fixture (60 frame calls in one clock second):
| Metric | Reference | Painter |
| --- | ---: | ---: |
| Glyph rasterization calls | 60 | 1 |
| Mask cache hits | 0 | 59 |
| Reused output buffer | no; new output each call | one capacity growth |
| Output | exact | every pixel matches reference |

Additional tests cover clock text changes, backwards wall clock, resize, LRU
eviction, explicit memory retirement, invalid mask rejection, scene/font epoch
changes and invisible text. Host-supplied rasterizer must be stable for the
same font revision. The test only measures deterministic work and equality;
it does not report elapsed GPU or hardware FPS.

## P1: browser video texture storage reuse (next measured gate)

Existing WebGL path uploads a new video frame with texImage2D at every admitted
frame; source size is already verified. Investigate texSubImage2D after a
successful fixed-size allocation, and reallocate only on actual ownership or
dimension changes. Do not mix stale generations; preserve error/fallback,
hidden/resize/dispose and bitmap/video ownership policies. Test real synthetic
silent local video in identical target/browser/device/mode. Compare old/new
at FullHD and 4K with same 30/60 presentation target; report actual results,
including failed codecs/unsupported hardware or skipped target rather than
assuming either mode can achieve 60. Use short runs first; longer measurements
only when the machine is available. Report:

- frame and upload count, allocation vs sub-upload count, dropped/skipped
  source frames, p50/p95/p99 submit-to-present timings;
- GPU vs CPU time where timer queries/fences are supported; queue pressure
  based on actual GPU completion, not a JavaScript latest-frame lease;
- actual memory growth, active/hidden/resize soak and error/device-lost
  behavior; no unbounded queues;
- identical pixel/readback sample, with no unnecessary per-frame readbacks and
  no PNG, no external protected video/music assets.

Only elect a changed default if equality, lifecycle, cadence and resource
measurements support it. Driver-specific DX12 descriptor heap knobs are not
WebGL optimizations. Frame-rust's own
[presentation queue measurement](https://github.com/aliumutidiz/frame-rust/commit/4b7b3ed9)
showed reduced memory can trade away cadence (one in-flight frame vs two on
their tested system). No universal queue depth or arbitrary FPS limit follows.
At 4K an RGBA8 full copy is ~33.18 MB, ~1.99 GB/s at 60 fps; each additional
copy multiplies bandwidth. Count actual copies at the host boundary rather
than assuming GPU zero-copy.

## Later measured gates

- One validated decoded image/font asset per scene/resource revision; prebuilt
  material/effect render targets, reuse transient pool or ping-pong targets.
  Upload only changed uniforms/textures, avoid per-frame texture/glyph remakes.
- Hardware-supported BC formats and mips should stay compressed until actual
  GPU sampling. Raw CPU TEX reference remains available and does not imply
  hardware compressed upload.
- Optional independent offscreen GPU backend, with shared context, texture
  producer/presenter contract, actual device completion/backpressure and no
  desktop capture/PNG. Keep CPU reference as pixel oracle and fallback.
- Source/scene idle policy: no new draw/upload if no changed state, stop when
  invisible and resume latest state without catch-up; update actual widget
  values at necessary cadence. Share compatible video decoder for identical
  source/multiple surfaces only if ownership and lifecycle remain correct.
- Minerva/Sombra later consume exact SDK version, keep existing accelerated
  paths until equivalent benchmark and lifecycle gates prove a better route.
  SDK does not implement a desktop application, authentication or UI.

## Initial browser A/B evidence (reference default retained)

The internal createBrowserRenderer directUploadStrategy option defaults to
"redefine"; only the disposable A/B harness requests "reuse". Even then it
uses texSubImage2D only for the prior successful active texture definition with
the identical video object, URL and dimensions. Errors follow the existing
failed-renderer path, not a silent fallback. The public factory never sets the
experimental option. No production default was changed.

A local Chrome hidden-profile test on 2026-12-26 generated original silent
VP8 clips, then replayed the same immutable Blob per pair. All four requested
source-size/rate cells passed functional proof: 18 logical frames per mode,
reference 18 texImage2D calls, reuse 1 texImage2D + 17 texSubImage2D calls,
exact two-pixel samples on first/last frames, zero unresolved fences. Cases
alternate test order by cell; this is one short run per cell, not a repeated
randomized benchmark. GPU timers were available without a reported disjoint
event. No explicit software GL flag was requested; actual adapter was not
independently identified. Test wall time about 12 seconds.

Measured milliseconds (14 stable samples after warm-up/readback exclusion;
p95 and p99 coincide at this small sample count). Values reference → reuse:

| Source / requested rate | CPU upload-call p95 | GPU elapsed query p95 | Logical callback-to-draw p95 |
| --- | ---: | ---: | ---: |
| 1920×1080 / 30 | 3.6 → 3.3 | 0.023 → 0.461 | 4.0 → 3.7 |
| 1920×1080 / 60 | 2.2 → 2.6 | 0.673 → 1.710 | 2.6 → 3.0 |
| 3840×2160 / 30 | 7.1 → 7.9 | 0.938 → 2.947 | 7.6 → 8.4 |
| 3840×2160 / 60 | 6.5 → 9.3 | 0.744 → 0.618 | 6.8 → 9.8 |

The GPU query spans upload plus renderer draw, not isolated copy cost or
physical presentation. Nonblocking fence polling observes completion plus
polling latency. Maximum observed in-flight fences was one for this serial
probe; not a recommendation to constrain an asynchronous renderer to one.
First/last readback is excluded from timed summaries. Callback skips 4K/60
were 1 → 2; decoded-frame drops reported by the video element were zero in
both that cell's runs. A readback of two known color patches proves those
samples agree, not matching complete decoded frames across timestamps.
JS heap readings are not process committed memory, shared VRAM or a long
soak result. No physical display FPS, hardware decode, universal driver
advantage or real Sombra speed claim follows.

On this device and small run, storage redefinition avoidance was not a useful
default performance improvement: it reduced definition calls, but often
increased measured GPU/CPU time and 4K/60 logical latency. Keep the existing
path. A later repeated, same-cell order-randomized comparison and memory
soak can revisit if another driver/source workload benefits.

Run the opt-in matrix in a private local browser profile:
set CHROMIUM_PATH to an installed Chrome/Chromium, set
SDK_UPLOAD_AB_MATRIX=full, and run
node --test examples/browser-webgl/upload-ab.test.mjs.
Without full, this only runs the synthetic 320×180/30 control.
No external video/audio or download is required. The experiment is not
a host UI feature or a replacement for existing package/video lifecycle tests.

The typed CPU [effect graph](effects.md) now measures four live passes with two reusable pixel targets and one blur accumulator growth over ten synthetic renders; exact reference pixel equality, not a hardware performance claim.

The typed [particle sampler](particles.md) derives only live admitted events, not catch-up simulation across elapsed frames. Sixty unchanged-playhead sample calls generated one particle state and hit the cache 59 times; the solid-sprite painter allocated one reusable frame buffer. This is deterministic work accounting, not an FPS benchmark.


Static WebGL S3TC gate: synthetic single-block BC1/2/3 fixtures submit 8/16 bytes vs nominal 64 RGBA bytes, with exact sampled endpoint/alpha pixels and no second source upload across resize or hide/show. This is measured bytes and pixel correctness, not a GPU-memory or speed benchmark. Driver expansion and GPU blur scratch remain possible. Explicit unsupported-extension error requires a host-selected CPU-decoded path.

Portability: the same CPU-decoded BC fixture output is passed by a synthetic host to explicit RGBA8 Blob surface after simulated missing S3TC. Zero compressed reads/uploads, 64-byte one raw upload, matching pixel/alpha and unchanged redraw. No automatic fallback or host integration; the caller explicitly chooses the path.

### Native VP8 regression witness (test-only)

Two earlier packed-browser attempts intermittently failed the cross-path color
oracle: actual direct GL output `[141,27,21,255]`, Canvas2D-derived expectation
`[137,27,17,255]`. One prior isolated pass had the same actual first direct
pixel. No production video pipeline or upload default was changed. The
regression now has a test-only texture witness: record actual accepted-source
texture binding, read its raw texel through a temporary READ framebuffer,
restore framebuffer/read-buffer and pixel-pack state, compute the independent
fit/blur/grade reference, and sample the default output framebuffer directly.
The existing output/grade tolerance remains <=2. The intentionally lossy
original fixture also has separate explicit intended-color source checks
(red/blue, alpha255, <=8 per-channel fixture decode error); this source
precondition is not the grading tolerance or a production decoder policy.

One isolated packed run passed the complete image-video lifecycle/blur/pacing
proof with 24 snapshot and 24 direct logical samples. Actual paired red
witness: Canvas2D `[180,35,23,255]`, uploaded direct GL `[185,35,28,255]`,
raw identity output/reference `[185,35,28,255]`, direct dimmed first frame
`[141,27,21,255]`; snapshot conversion delta 0, direct max delta 5. Thus the
previous oracle compared different source conversion paths in this actual
runtime. It is not evidence of a shader math regression, nor a claim that
all driver/codec color pipelines match. The corrected test still validates
shader output against the actual source plus independently verifies original
fixture color. No repeated stress or tolerance change; this diagnostic uses
synchronous readback only in the test, not the renderer or performance path.