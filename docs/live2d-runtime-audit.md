# Candidate Live2D-compatible runtime audit (read-only)

Decision: Mocari 0.4.3 is a credible candidate for a future optional pure-Rust
model runtime, **not admitted or built** in this SDK. The current headless
renderer does not yet support Live2D models, and this candidate would still
require an explicit bounded input/mesh adapter and indexed renderer. No
proprietary Cubism software, sample models, textures or audio were retrieved.

## Exact version, origin and licensing

- [Official crates.io version record](https://crates.io/api/v1/crates/mocari/0.4.3):
  version 0.4.3, published 2026-12-11 16:32:16 UTC, unyanked, declared MIT,
  crate size 153,230 bytes, SHA-256
  `9efa6757e0c91e908a31c2a41b2e5ea13bd9b290a1a8aaa5dd2a4fdec5129619`.
  This checksum is the registry declaration, not a local verification of a
  downloaded archive; neither the archive nor a dependency was acquired.
- The [published .cargo_vcs_info.json](https://docs.rs/crate/mocari/0.4.3/source/.cargo_vcs_info.json)
  names `5037e7182c66f3717deedc81f0202c759110218c`; GitHub's
  [exact release commit](https://github.com/Eatgrapes/Mocari/commit/5037e7182c66f3717deedc81f0202c759110218c)
  bumps the manifest to version 0.4.3. No release tag was returned in the
  repository tag inventory; use the precise commit and registry checksum.
- The [pinned MIT license](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/LICENSE)
  is Copyright (c) 2026 Eatgrapes. MIT code can be included alongside the
  Apache-2.0 SDK with required notices subject to source/asset rights.
  [Pinned Cargo.toml](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/Cargo.toml)
  excludes assets/ and .github/ from the package. The upstream
  [statement](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/README.md)
  describes an independent experimental implementation and disclaims any
  Live2D affiliation or included proprietary Cubism software. This is a
  maintainer assertion, not an independent clean-room/provenance guarantee.
  Tests reference existing model fixtures and some Core comparison goldens;
  e.g. [runtime tests](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/tests/runtime.rs#L49-L93)
  use referenced model bytes. We did not retrieve those assets or run the
  tests. MIT code licensing does not grant model, artist, trademark, audio
  or vendor rights. Official [Cubism Core](https://docs.live2d.com/en/cubism-sdk-manual/cubism-core/)
  is a different proprietary product; do not download/bundle/copy it as a
  substitute. Any commercial licensing decision needs the applicable
  authoritative license review.

## Exact dependency metadata and compatibility

[Published dependency metadata](https://crates.io/api/v1/crates/mocari/0.4.3/dependencies)
and the pinned manifest agree: default=[]; ordinary dependencies image ^0.25.9
(default off, PNG), png ^0.18.1 (default on, zlib-rs), serde ^1.0.228 derive,
serde_json ^1.0.150, thiserror ^2. Optional wgpu ^30.0.0 enables noop; dev-only
ab_glyph, pollster and winit. Do not enable its wgpu feature: this SDK uses
wgpu 24.0.5 and device/queue resources cannot be shared across library
versions by assuming Rust type/API compatibility.

The pinned source [Cargo.lock](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/Cargo.lock)
normal-root closure traversal (all listed transitive optional choices, not
a fresh Cargo resolution) has 32 registry packages, with image 0.25.10,
png 0.18.1, serde 1.0.228, serde_json 1.0.150, thiserror 2.0.18, flate2 1.1.9
and zlib-rs 0.6.5 among the pinned upstream versions. The existing SDK
`cargo metadata --locked --offline --all-features --filter-platform
x86_64-pc-windows-msvc --format-version 1` readback has compatible versions:

| Candidate direct root | SDK currently resolved | License declared |
| --- | --- | --- |
| image ^0.25.9 PNG | 0.25.10 | MIT OR Apache-2.0 |
| png ^0.18.1 zlib-rs | 0.18.1 | MIT OR Apache-2.0 |
| serde ^1.0.228 derive | 1.0.230 | MIT OR Apache-2.0 |
| serde_json ^1.0.150 | 1.0.157 | MIT OR Apache-2.0 |
| thiserror ^2 | 2.0.24 | MIT OR Apache-2.0 |
| flate2 (transitive) | 1.1.11 | MIT OR Apache-2.0 |
| zlib-rs (transitive) | 0.6.9 | Zlib |

The union of these existing SDK roots reaches 39 local cached package
manifests (includes SDK's additional enabled GIF/WebP/JPEG paths); declared
permissive MIT/Apache/BSD/Zlib/0BSD/Unlicense alternatives and Unicode notice
where applicable. This is a compatibility indication, **not** a newly
resolved Mocari dependency lock or final notice list. Mocari itself is not
present in the SDK lock/cache; no registry source archive acquired.
The png zlib-rs feature activates flate2/zlib-rs, previously not active in
the SDK's png configuration; Cargo feature unification can change existing
decode code paths while this optional feature is enabled. Requalify all
static/animated PNG tests, bounds and performance with the feature both off
and on; no change to default dependency-free core.

## Implemented code surface, not README-only claims

- [Model3 parser](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/src/json/model3.rs#L16-L92)
  parses version-3 model descriptors and MOC/texture/physics/pose/motion/
  expression/group/hit-area references. Motion sound is metadata; no audio
  adapter is granted. [MOC3 header](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/src/moc3/header.rs#L14-L73)
  checks header/minimum length, magic, supported enum versions 3.0, 3.3, 4.0,
  4.2, 5.0, 5.3 and endianness; this is recognized header coverage, not
  independent visual parity across every version. Separate code parses
  art mesh/keyform/bindings/deformers/parts, blend shapes, glue, offscreen and
  draw-order groups.
- [Caller-owned byte source](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/src/assets.rs#L24-L61)
  is a real `AssetSource: Sync` trait with `load_model_runtime_from_source`
  and not just filesystem loading. The default helper uses disk and is
  inappropriate to expose to author input.
- [Runtime construction](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/src/runtime.rs#L174-L263)
  creates mutable independent state, evaluates initial geometry and uses
  immutable Arc model data. [Runtime APIs](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/src/runtime.rs#L581-L938)
  expose pose, physics reset/apply, mesh update and current meshes/offscreen
  graph. [Physics implementation](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/src/core/physics.rs#L500-L568)
  actively advances model physics from delta rather than a placeholder.
  Motion and expression players, parameter bounds, animations, hit testing
  and fade state have implementation and upstream test sources.
- [Drawable meshes](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/src/moc3/drawable.rs#L170-L262)
  expose vertices/UVs, u16 indices, opacity, texture index, multiply/screen
  colors, ordering, blend and mask indices; [backend-neutral clipping](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/src/render/common/clipping.rs#L432-L519)
  actually groups masks and layouts. This supplies useful typed data, but
  our existing rectangle/sprite renderer is not a suitable complete mesh
  compositor without new validated indexed geometry/mask passes. The
  separate wgpu renderer is not our desired dependency.

## Security and acquisition gate (not yet implemented)

The loader combines model-relative paths from untrusted JSON with path.join,
and [loads decoded PNGs](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/src/assets.rs#L305-L424)
through image::load_from_memory_with_format with parallel host workers;
there is no SDK-specific total decoded pixels/bytes cap in that entry point.
The MOC3 [read_section implementation](https://github.com/Eatgrapes/Mocari/blob/5037e7182c66f3717deedc81f0202c759110218c/src/moc3/parse.rs#L174-L207)
does exact checked byte-span arithmetic before individual vector allocation,
but this is not aggregate model complexity, memory, CPU or malicious-input
proof. The crate forbids unsafe code at its top-level; safe Rust does not
preclude resource exhaustion. Physics has a finite remaining-time guard
(5 seconds) but an authored FPS controls fixed-step loop granularity, so
positive finite FPS alone is not a sufficient work guarantee.

Before acquisition, agree an original safe fixture strategy and boundaries:
1. Only a host-granted immutable virtual directory of exact paths + byte
   digests, no FileSystemAssets, ambient FS/network/Steam/OS source. Reject
   absolute/parent/drive/symlink/mixed separator and missing references before
   any allocation, validate all referenced sidecars, bound individual and
   cumulative JSON fields/depth/count/bytes; no audio, author executable or
   inherited filesystem permission.
2. Preflight MOC header counts, checked section/index/triangle/vertex/keyform/
   deformer relation bounds, aggregate scratch/output size and maximum graph
   work, bounded PNG dimensions and sum of decoded bytes *before* decode,
   prove parser errors no partial activation. If trusted code cannot give
   hard memory/time/work bounds, use an isolated worker with actual OS or
   Wasm limits; do not parse arbitrary models in the frame/UI thread.
3. Independently authored tiny geometry/model fixture, not upstream sample
   models or copied vendor bytes. Verify runtime initialization, parameter
   range, known motion/physics steps and reset/seek/hide/cancel. Clamp physics
   FPS and stepping by negotiated resource budget, finite geometry, stable
   order, UV/mask indices and revision. No claimed compatibility merely
   because a header accepts.
4. Implement original bounded renderer path for indexed deformed 2D
   triangles: CPU oracle for simple geometry plus optional native wgpu24
   same-device draw, mask targets/pooling, multiply/screen/alpha/clipping
   semantics, retire old scene resources and never read back on fast path.
   The integration should remain optional and default off; separate host
   presentation and physical platform verification. Test cold preparation
   off render thread and warmed vertex updates with real counters before
   making performance claims.
5. Only then obtain exact registry archive via authorized normal dependency
   path and verify declared checksum, published source identity, actual
   Cargo lock/feature closure and licenses/notices, and run offline/local
   synthetic tests and independent review. No existing host dependency
   update, no user model/assets or release operation in this audit.

