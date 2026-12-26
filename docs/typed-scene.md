# Typed offscreen scene subset (Rust v1)

The opt-in `scene` module is a small CPU reference renderer and typed in-memory
manifest. It is independent code; it recognizes **no proprietary Wallpaper Engine
JSON or package formats yet**. A future bounded parser must map actual Wallpaper
Engine documents to this (or an extended) typed representation and reject or
report unsupported features. No author-supplied code is executed.

## Contract

* `Manifest` contains a version, viewport extent, ordered layers (back-to-front)
  and declarative dynamics bindings. Layer and resource IDs are local numeric
  identities; duplicates and missing references fail before any frame can render.
* Image resources are **host-owned already-decoded RGBA8** supplied as immutable
  owned bytes. No paths, URLs, decoding, filesystem, shader or WebView dependency.
* Text layers contain a font identifier interpreted by the host, nonzero pixel
  size, straight RGBA color and string. A `TextRasterizer` receives only these
  text data and supplies a coverage mask (one byte per pixel in row-major order).
  The text run is positioned at its top left. The host chooses font lookup,
  shaping, glyph rasterization, fallback and caching. The SDK never loads a
  system font itself. None represents an empty run. Wrong mask length refuses
  the whole output. The synthetic test font is an original 3x5 digit mask.
* Layers support integer-pixel offsets and 8-bit opacity. Out-of-view pixels
  are clipped. Straight-alpha source-over blends in display-encoded space with
  round-to-nearest integer arithmetic, consistent with the original SDK reference
  conventions. No scaling or advanced blend modes, text effects, custom shaders,
  rotation, brightness, animation resources, glyph metrics or parent hierarchy
  yet. Incompatible dynamic binding targets fail rather than appear accepted.
* Call `tick` with the existing civil/monotonic input and action; text and opacity
  patches become actual layer state. Dynamic scenes cannot render before an
  initial presentation or an explicit paused seek. Paused frames produce no
  updates; the host stops requesting render to save resources, except when it
  needs a paused preview. Each active scene has its own dynamics instance.
* `render` returns one complete RGBA frame or a typed error; the consumer does
  not receive partially rendered frames. A host may retain the previous frame
  on failure and retry with a corrected font rasterizer. `resize` changes output
  extent, not source textures or positions; advanced fit/dpi is a future adapter.
* Publish successfully rendered bytes via the existing `Surface` with its
  matching generation. A host must handle source replacement and surface resize
  using the existing generation/lease rules; `Scene` is not a transport or
  independent thread. `close` is terminal and idempotent. It rejects further
  updates, resizes or rendering. There is no GUI or desktop capture.

Host-only typed data and a cooperative rasterizer are the trust boundary.
Allocation and decoded byte lengths are checked; an untrusted format parser and
runtime need their own resource budgets before accepting downloaded projects.
No GPU speed claim or native/browser font renderer integration is implied.

## Verified synthetic host

`cargo test --locked --offline --test scene` exercises actual composited pixels
and the existing Surface: a clock changes from 00:00:00 to 00:00:01, one glyph
pixel changes to reveal the underlying RGBA image, and another remains lit.
The same source survives pause/resume and a resized output invalidates the old
surface generation. Additional fixtures check opacity tracks, alpha math, clipped
layers, invalid resources/ids/bindings, wrong glyph mask length, retry and close.

Next step: parser/project/texture resources, actual platform font adapter and
headless GPU renderer consuming the same scene/dynamics contracts. The
[Sombra and Minerva integration plan](scene-compatibility.md) remains separate.

The optional ScenePainter uses a bounded glyph cache and reusable output buffer. See [performance gates and measured synthetic work counts](performance-gates.md).
