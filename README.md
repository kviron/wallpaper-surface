# Wallpaper Surface SDK — prototype

Portable Rust transport for embedding wallpaper renderers in applications. **This is not yet a Wallpaper Engine renderer**, a native capture service, an already-integrated host library or a browser WASM SDK. It is the shared frame ownership and lifecycle kernel that those components can use, plus a CPU reference for fit/placement, display colour grading and alpha-aware blur, plus readiness-aware crossfades, presentation-rate policy, and a dependency-free browser 2D Canvas presenter. Separate renderer experiments are not dependencies of the SDK.

The crate uses only the Rust standard library, forbids no images by arbitrary resolution limits (checked platform byte lengths; actual allocations can fail), has no network, credentials, capture, disk access, third-party code or proprietary assets. A host supplies already-rendered, tightly packed RGBA8 bytes. The sample renders a synthetic source into a target frame, resizes the surface, and checks exact pixels before acknowledging each lease.

The optional [browser-owned WebGL2 package](packages/browser-webgl/README.md) consumes a checked local PNG/JPEG/WebP Blob and reuses a GPU texture across resizes. A [standalone browser demo](examples/browser-webgl/README.md) generates its own PNG, presents it, and exercises hiding, resizing and fallback. These are repository-level extras, not part of the Rust archive. No native capture, account or media download is involved. The additive local video adapter accepts an immutable host-checked VP8 WebM Blob, always muted, and uses the same fit/grade texture pipeline with native video-frame pacing and an optional browser-owned new-frame presentation ceiling. Default snapshot mode and an explicitly selected direct video texture mode share that lifecycle. Runtime codec and callback support are required; see the browser package contract. It is not a proprietary scene/video parser, a zero-copy or universal playback claim.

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
