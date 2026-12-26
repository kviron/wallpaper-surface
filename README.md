# Wallpaper Surface SDK — prototype

Headless Rust wallpaper surface and rendering SDK for embedding in applications. It provides bounded frame ownership and lifecycle, a CPU reference, optional independently implemented 2D authored-scene and native GPU subsets, readiness-aware crossfades, presentation-rate policy, and browser presenters. **It is not a complete Wallpaper Engine renderer**, a native desktop capture service, an already-integrated host library or a browser WASM SDK. Stock shaders, arbitrary authored geometry, and unsupported source families are not implicitly loaded. The latest implementation scope and host gates are in [adoption and compatibility review](docs/adoption-and-gap-review.md).

The default crate uses only the Rust standard library, forbids no images by arbitrary resolution limits (checked platform byte lengths; actual allocations can fail), has no network, credentials, capture, disk access or proprietary assets. The optional scene-json feature uses permissively licensed JSON parsing dependencies. A host supplies already-rendered, tightly packed RGBA8 bytes. The sample renders a synthetic source into a target frame, resizes the surface, and checks exact pixels before acknowledging each lease.

The optional [browser-owned WebGL2 package](packages/browser-webgl/README.md) consumes a checked local PNG/JPEG/WebP Blob and reuses a GPU texture across resizes. A [standalone browser demo](examples/browser-webgl/README.md) generates its own PNG, presents it, and exercises hiding, resizing and fallback. These are repository-level extras, not part of the Rust archive. No native capture, account or media download is involved. The additive local video adapter accepts an immutable host-checked VP8 WebM Blob, always muted, and uses the same fit/grade texture pipeline with native video-frame pacing and an optional browser-owned new-frame presentation ceiling. Default snapshot mode and an explicitly selected direct video texture mode share that lifecycle. Runtime codec and callback support are required; see the browser package contract. It is not a proprietary scene/video parser, a zero-copy or universal playback claim.

## Optional data-only scene dynamics

The Rust dynamics API accepts host-sampled civil and monotonic time, declarative
clock/date and numeric timeline bindings, and emits synchronous typed layer
patches scoped to an active scene. The opt-in [typed scene reference](docs/typed-scene.md) renders data-only image/text layers into RGBA pixels with a host glyph rasterizer. An optional [PKGV index reader](docs/package-format.md) exposes borrowed opaque assets for an explicit uncompressed container subset. A [TEX decoder](docs/texture-format.md) reads a narrow static raw RGBA and BC1/BC2/BC3 subset. The [optional scene-json adapter](docs/scene-json.md) accepts a strict documented literal scene subset with host-granted decoded assets, or a [flat material resolver](docs/flat-assets.md) with reviewed plain shader grants. An optional [typed CPU effect graph](docs/effects.md) compiles and reuses live RGBA targets; the [typed particle reference](docs/particles.md) samples bounded live sprites from animation time. The [runtime-neutral event/timer protocol](docs/runtime-protocol.md) supports scoped property writes without executing author JavaScript; the separately optional isolated [SceneScript runtime](docs/scene-script.md) admits explicitly reviewed limited script capabilities. The authored particle adapters include ordered solid/textured sprites and explicitly bounded analytic variable profiles. These are **not** a complete scene importer, renderer or universal author-script evaluator. See [scene compatibility roadmap](docs/scene-compatibility.md).

## Browser package dependency

The repository-root ESM package is `@wallpaper-surface/sdk`, distinct from the standalone nested `@wallpaper-surface/browser-webgl` package. Both export the same canonical WebGL source, not a copied implementation. Once a reviewed public commit exists, an embedder using Bun can pin the Git dependency to that full commit SHA (rather than a moving branch or a Git subdirectory dependency):

```json
{
  "dependencies": {
    "@wallpaper-surface/sdk": "github:kviron/wallpaper-surface#<full-reviewed-commit-sha>"
  }
}
```

```js
import {imageSurfaceFactory} from "@wallpaper-surface/sdk/browser-webgl";
```

The placeholder is not an installable commit. Neither package is published to npm, and no host integration follows from this metadata alone.

## Try it locally

Rust 1.100.1 is the tested toolchain on x86-64 Windows and native x86-64 Linux; a minimum supported Rust version is not yet asserted.

```sh
cargo test --locked --offline --all-targets
cargo run --locked --offline --example synthetic
```

For the optional browser interoperability test, build the local synthetic probe and point `CHROMIUM_PATH` at an installed Chromium/Chrome. No web package manager, external image, Workshop content or service is required.

```sh
cargo build --release --example stdio_probe --locked --offline
node --test tests/browser-bridge.test.mjs
```

The browser demo (`examples/canvas.html`) imports the same module from a host-provided local static page. The QA bridge starts a disposable loopback HTTP server and a separate temporary Chrome profile. It is not a production IPC service.

A `Surface` is an owned, thread-safe resource. Get its `Generation` producer permit; publish an exact-length frame; acquire only the latest pending frame as a `Lease`. A slow consumer holds one in-flight frame and the producer keeps replacing a single pending frame. Resize replaces the generation and discards the old pending frame. A stale producer is rejected, and an old lease is stale on acknowledgement but must still be released. Close is terminal and idempotent. Drop releases; no abandoned consumer queue.

See [host transport contract](docs/transport.md), [platform capabilities](docs/platform.md), [image color grading](docs/color.md), [image blur](docs/image-blur.md), [source transitions and pacing](docs/playback.md), [capabilities and backend choices](docs/capabilities-and-backends.md), and [publication review](docs/prepublication.md).

Licensed under [Apache-2.0](LICENSE); see [NOTICE](NOTICE) for attribution. Source repository: [kviron/wallpaper-surface](https://github.com/kviron/wallpaper-surface). This is an experimental source prototype; Cargo `publish = false` and npm `private: true` intentionally disable registry publication. No production host integration or full Wallpaper Engine compatibility is implied.


Optional browser static BC1/2/3 level-zero compressed texture upload is described in [the WebGL package API](packages/browser-webgl/README.md#static-block-compressed-textures-optional). It consumes host-provided exact blocks only; CPU decode fallback is a host decision, with an explicit static RGBA8 Blob surface; no automatic conversion.

Optional Rust feature `texture-lz4` supports exact bounded TEXB0002 raw LZ4 storage for the existing static RGBA/BC subset; see [TEX format](docs/texture-format.md#optional-raw-lz4-storage-texb0002). The default remains dependency-free.

Optional Rust feature `native-gpu` provides headless native wgpu image, opt-in host glyph-mask text and topmost solid particle rendering on the same host device/queue. [Native GPU contract and hardware proof](docs/native-gpu.md), including pooled typed GPU grade/opacity/mix/blur and raw native BC mip resources with explicit topmost scene layers (not automatically substituted into existing images). Default Rust build remains dependency-free, and the image-only entry point still rejects unsupported visible text explicitly; CPU text path remains available.

Optional [host-granted outline text rasterizer](docs/font-raster.md) (font-raster) consumes trusted font bytes for simple one-line text without system-font discovery. Existing custom TextRasterizer implementations remain supported.

Optional [static host image decoder](docs/media-image.md) (image-decode) accepts explicit PNG/JPEG/WebP bytes as straight RGBA8 Scene resources; animation/orientation variants are refused. No filesystem/network or implicit asset fallback.

When scene-json and image-decode are both enabled, [explicit encoded TEX imports](docs/flat-assets.md#explicit-encoded-modern-tex-import) extend literal flat package/material loading to reviewed modern static embedded PNG/JPEG/WebP assets; legacy raw APIs remain strict.

The additive [live frame stream API](docs/frame-stream.md) joins the headless
CPU scene lifecycle to bounded host-owned frames, with explicit presentation
receipts and source/size/visibility invalidation. It does not import external
GPU textures, execute scene scripts or change host application integration.

Optional [animated-image](docs/animated-image.md) decodes host-granted local
GIF/APNG/WebP into bounded immutable composited frames, with explicit elapsed
sampling, repeat/duration policies and CPU FrameStream integration.

Optional [external-video](docs/external-video.md) admits explicitly granted
existing host FFmpeg tools and bounded local bytes into a fixed-rate silent
RGBA clip. It is not a linked/bundled decoder or an untrusted-input sandbox.

Experimental [scene-script](docs/scene-script.md) feature is default-off. A
trusted host explicitly grants source, scoped property/timer authority and
resource budgets to a zero-import guest with injected local time and bounded callback timers; no WASI, filesystem, network or
automatic scene script execution.

With both `scene-json` and `scene-script`, an explicit inspect/review/prepare
API admits the supported inline authored Text/Opacity bindings from `scene.json`
into a bounded multi-Store headless SceneSession. No automatic author execution.
With `native-gpu` as well, the same authorized authored scene can render to
native same-device textures and typed effects, consumed by an explicit host
command callback; no CPU pixel transfer or readback.
The combined authored material/script inspector uses package-local model,
material, raw TEX, reviewed static effect stacks and exact transforms rather
than an externally flattened image. See [adoption and gaps](docs/adoption-and-gap-review.md).