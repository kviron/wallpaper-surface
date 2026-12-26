# Raw static TEX subset

The `texture` module reads a conservative documented uncompressed RGBA
subset of Wallpaper Engine TEX assets. Original code is based on binary
layout facts in [public community notes](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/docs/formats/tex.md).
There is no implementation copied from Frame or proprietary asset in this
SDK. Only self-authored synthetic samples were tested.

## Supported layout and refusal cases

Section tags consist of 8 ASCII bytes followed by a NUL. The exact accepted
sequence is TEXV0001–0005, TEXI0001 with seven little-endian u32 values
(format, flags, texture width/height, visible image width/height, reserved
word), then TEXB0001 or TEXB0002. The binary container has an image count,
per-image mip count, per-mip width/height, and byte length/payload.
TEXB0002 adds compression flag and declared decoded size before the byte length.

This gate accepts format ID 0, tightly packed RGBA8888 bytes, one image and
one mip, identical visible/allocated extents matching the mip and nonzero
representable dimensions. Only sampling/clamp/sRGB hint bits (0x01, 0x02, 0x20)
are accepted and exposed; no sampler, color-space conversion or GPU texture
is created. The reserved word must be zero. B2 must be uncompressed with
decoded-size zero or exact raw length. Exact byte count and full exhaustion
of the stream are required. No guessed padding/crop orientation or additional
section interpretation.

For the legacy raw-only Texture API, DXT/BC are also rejected. RG/R8, multiple mips, smaller visible extents, compression, sprite
sheets, placeholders, video, 3D textures, encoded image payloads, nonzero
reserved metadata, unknown bits/revisions and trailing data fail explicitly.
The legacy raw Texture API remains B1/B2; expanded TextureAsset now supports a reviewed raw nonvideo B3/B4 subset below.
Neither this gate nor the package reader establishes universal format
compatibility or verifies real Workshop assets.

## API

Texture::parse takes the caller's authorized immutable TEX asset slice and a
TextureBudget with explicit RGBA byte grant. It checks every tag, length,
extent and byte range without allocating any texture payload. Its pixels()
returns the original borrowed data and flags() exposes the sampling hints.
to_resource optionally allocates exactly the validated RGBA byte length to
handoff an owned ImageResource to the existing typed scene CPU reference.
There is no decoding in-place or upload to another GPU/device. Host owns
source lifecycle, actual color interpretation, aggregate lifetime and multiple owned-image-copy budgets. The parse grant is for a single decoded asset, not a global memory limit.

## Synthetic acceptance

cargo test --locked --offline --test texture checks supported headers,
pointer equality for the borrowed pixel payload, all truncated prefixes,
invalid magic/version/flags, unknown metadata, overflow, counts, dimensions,
byte budget, B2 compression flag/size and trailing sections. A self-authored
PKGV archive containing textures/fixture.tex is indexed, decoded, converted
to a typed scene image and rendered; native Surface pixels are exactly
[255,0,0,255,0,200,0,128]. No readback from a desktop window/PNG roundtrip.
No real asset was fetched. Future model/material resolver must verify the
chain before granting a raw decoded image to scene-json; this decoder alone
does not make Sombra/Minerva scene playback compatible.

## Added block-compressed CPU reference path (BC1/BC2/BC3)

The original Texture::parse API still accepts only raw RGBA8888 and returns
borrowed pixels. The additive TextureAsset::parse accepts TEX format IDs
7=BC1 (RGBA one-bit-alpha mode), 6=BC2 and 4=BC3 according to the same community
format notes, with the same conservative single-image/single-mip raw storage
container rules. The two concepts differ: the texture is hardware block
compressed, but its storage payload is not additionally LZ4 compressed.

Block sizes, color endpoint modes and alpha formulas follow the
[Khronos Data Format Specification, chapter 18](https://registry.khronos.org/DataFormat/specs/1.4/dataformat.1.4.inline.html#S3TC)
and [Direct3D BC documentation](https://learn.microsoft.com/en-us/windows/win32/direct3d11/texture-block-compression-in-direct3d-11).
We implemented the mathematical normalized endpoint interpolation independently
and quantize to nearest RGBA8 for a deterministic CPU reference. GPU decoding
precision and color-space behavior can differ; no bit-for-bit hardware decoder
equivalence is claimed. BC1 interpretation here includes transparency;
opaque-only BC1 variation is not detected from a separate format code.

The stored byte length must exactly equal ceil(width/4) × ceil(height/4) ×
block bytes (8 for BC1, 16 for BC2/3). Partial edge blocks are decoded only
within the image extent. TextureAsset::encoded returns the exact borrowed
stored texel/block bytes, suitable for a later platform-capable compressed
texture upload path, with no present GPU adapter or upload claim. The caller
must grant the full expanded RGBA length; selecting CPU to_resource allocates
only after validation. The separate raw Texture API never returns BC bytes as
RGBA pixels. B2 declared uncompressed-storage size, if nonzero, must match
the encoded BC payload size, not the expanded RGBA length.

Synthetic tests prove BC1 palette orders including one-bit transparency, BC2
explicit 4-bit alpha, BC3 two interpolation modes, nonaligned edge clipping,
truncation and distinct encoded/decoded byte counts. The flat material path
deduplicates CPU decoding by exact texture asset even with multiple layers:
4x4 BC1 texture stored in 8 bytes, expanded once into a 64-byte RGBA resource
and drawn into three layers through a native Surface lease. The resource
accounting is logical bytes, not GPU memory or actual allocator overhead.

Encoded PNG/JPEG/video, extra mips, padded visible
extents, RG/R8 and BC4/5/6/7 remain explicit unsupported cases. A future GPU
adapter should preserve supported BC blocks instead of expanding textures
where hardware and color interpretation permit; test CPU reference against
GPU samples independently before enabling.

## Optional raw LZ4 storage (TEXB0002)

Enable `texture-lz4` independently or together with `scene-json`. The default
build has no dependencies. The TEXB0002 per-mip compression flag 1 means a
raw LZ4 block, with declared decompressed bytes followed by stored payload
length and bytes, as documented in the linked community format notes. The
[LZ4 block format](https://github.com/lz4/lz4/blob/dev/doc/lz4_Block_format.md)
is not a framed stream, dictionary or length-prefixed buffer. Only existing
single-image/single-mip raw RGBA and BC1/2/3 format rules are extended; all
other unsupported variants still fail closed. The raw nonvideo B3/B4 extension below uses the same storage rules.

`TextureAsset::parse` validates dimensions, expected texel/block size and
exact declared decoded length, stored range and complete container before
allocating. `encoded()` always means borrowed **stored** payload. `storage()`
distinguishes Raw and Lz4; `texel_bytes()` returns borrowed raw bytes or owned
expanded storage bytes; a GPU adapter must use the latter for BC upload.
Decoded output length must exactly equal the validated length; invalid LZ4
sequence or size returns InvalidCompressedData. Legacy `Texture` remains
borrowed raw RGBA only even with the feature enabled.

LZ4 RGBA becomes the final owned pixel Vec without a second RGBA copy. For
LZ4-wrapped BC, TextureBudget's rgba_bytes grant must also cover the temporary
decoded BC bytes while expanding to RGBA (including whole edge blocks).
Flat-asset import passes remaining grant after retained image resources and
still decodes each exact asset path once. The grant is logical live byte
accounting, not a global memory limiter or allocator overhead estimate.
It does not cover keeping additional caller-owned `texel_bytes()` results.

The cached offline dependency `lz4_flex = 0.14.0` is MIT, Pascal Seitz 2020;
only std, safe-encode, safe-decode, checked-decode enabled, with no frame
feature or transitive dependencies. Original license remains with the crate.
It is not vendored, and no library was fetched. Hand-authored raw LZ4 literal
and overlapping-match fixtures test valid output, malformed offsets/lengths,
truncation, BC scratch grants and a PKG/model/material/TEX→Scene→Surface
fixture with three layers sharing a single decoded resource. The 64-byte
repeated RGBA fixture is represented by 11 stored bytes. No real asset,
throughput, automatic GPU or host integration claim is made.
## Optional API: TEXS0001/0002/0003 sprite animation (no added dependency)

`SpriteSheet::parse` explicitly admits sprite flag 0x04 and a single static
atlas/mip in the existing TEXB0001/0002 RGBA/BC subset (optional LZ4 storage as
above). All prior texture shape, decoded atlas grant and exact range checks
stay in force. The legacy `Texture` and normal static `TextureAsset` continue
to reject sprite flags. This path accepts the exact `TEXS0001`, `TEXS0002` or `TEXS0003` table after the
stored atlas payload, with no trailing data. The community [TEX notes](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/docs/formats/tex.md)
document binary layout; the [public frame descriptor comments](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/crates/pkg/src/tex.rs)
identify top-left frame origin, width/height vectors and time in seconds. Only
format facts were used, not copied implementation.

The frame count is positive and fits explicit count and raw-table-byte grants;
Each record is 32 bytes (single atlas image ID 0, finite positive f32 seconds,
x/y and width/height vector fields): signed i32 in TEXS0001; f32 in TEXS0002/3.
Modern fields must be finite exact nonnegative integral pixel coordinates,
not rounded/fractional UVs. TEXS0003 adds 8 bytes of logical canvas dimensions,
required to match the same-size frame. Frame count/record bytes plus these
eight bytes are included in the existing explicit table grant. The accepted subset
requires positive, equal frame dimensions across frames, nonnegative top-left
positions, zero shear/rotation, and rectangles exactly bounded by the atlas.
Duration is converted into the SDK nanosecond domain, rejecting zero/overflow.
Other revisions, variable frame extents, multi-atlas, padded and rotated
sprites are explicit unsupported. Raw table grants bound the number of parsed
records; they are not allocation overhead or global process memory limits.

`SpriteTimeline` holds immutable shared frame metadata, selects a frame by
modulo loop duration and binary search over cumulative endpoints, and treats
exact boundaries as next frame. One typed Scene sprite binding per resource
shares that frame across all image layers using the same atlas. A single
playhead from Scene.tick() drives it: pause, seek and resume inherit calendar/
monotonic separation without frame-rate-dependent accumulation. This mirrors
the default shared behavior in the official [ITextureAnimation contract](https://docs.wallpaperengine.io/en/scene/scenescript/reference/class/ITextureAnimation.html);
typed per-layer detach, rate change, setFrame/stop/join controls are also available via Scene below; authored JS adapter still not implemented.

`scene_json::flat_assets::scene_sprites::import_animated_flat_package` is the
opt-in authored image adapter. It deduplicates by exact texture asset path,
charges retained atlas RGBA bytes and aggregate atlas/frame/table grants, and
samples only the frame rectangle (including frame-local clamp-to-edge for
interpolation). Optional static image transforms use frame dimensions, not
whole atlas dimensions. No frame-sized image allocation, no per-layer
texture duplication, and no decode on ordinary frame selection. This adapter
is independent of the static-effect/particle/user-property combined importer;
animated effects, arbitrary mixed scenes, multiple mip/atlas pages and GPU
atlas shader playback remain future work.

Synthetic 4x2 RGBA atlas with 2x1 frames (0.25s/0.75s) at different rows and
columns verifies exact top-left coordinates, loop boundaries, large seek,
pause and rewind, malformed tables and all truncated prefixes. Three actual
scene/model/material/TEX import layers share one 32-byte decoded atlas; one
layer is scaled relative to the frame. Native Surface receives exact pixels
before/after frame switch; no downloaded sprite media or author code.
### Explicit typed sprite controls

`Scene::control_sprite(layer, action)` provides host-owned Play/Pause/Stop/SetFrame/SetRate/Join on a sprite image layer; `sprite_info` reports frame, duration, count, logical playing, shared and signed rational rate. Pause, stop, set frame and rate other than one detach just that layer. Join restores shared scene playhead; a detached rate of one does not automatically rejoin. Stop returns frame0; setFrame preserves current play/pause and rate. Default shared rate1 and Play are no-ops. Rate is an exact i32 numerator/u32 nonzero denominator in nanosecond phase arithmetic, with positive/negative/zero support, no FPS accumulation. Whole-scene pause/seek remains separate; detached playing phase follows signed scene-playhead changes, paused phase remains fixed. Fractional sub-nanosecond phase is rounded down when reanchoring a control; this is the explicitly defined SDK reference. One atlas and shared timeline retained, per-layer state only when detached. Invalid frame and closure reject without partial mutation. Synthetic two-layer tests verify distinct and rejoined pixels, reverse and zero rate, huge seek/maximum rate arithmetic, no texture/frame copies. No SceneScript API dispatch yet.

## Modern raw nonvideo TEXB0003/TEXB0004 and R8

Expanded `TextureAsset` (not the legacy borrowed-pixel `Texture`) accepts
B3/B4 when container header specifies single image, then signed
`free_image_format = -1` (raw texels or GPU blocks), then for B4 `is_video_mp4 = 0`,
followed by the existing mip count and record. The field order and raw
storage layout are described in the linked public format notes; the public
pinned header descriptor order was checked independently. Encoded image
formats and embedded/unknown video flags fail explicitly before selecting a
decoder. No compressed video/PNG/JPEG/WebP decoder, stock media or protected
content is fetched or executed. B3/B4 storage flag 0 or optional LZ4 flag 1
follows the same exact length validation. Old Texture still rejects B3/B4.

Format code 9 is the documented R8 grayscale reference: one stored byte per
pixel, expanded to `[r,r,r,255]`. LZ4 storage for R8 requires both temporary
R8 bytes and final RGBA within the texture budget; raw storage borrows input.
RG88 code 8 is not expanded because its channel/alpha variants are not
established by an unambiguous supported flag contract. This is a CPU display
reference, not arbitrary shader use of single-channel data.

Self-authored B3/B4 raw RGBA, BC1 and R8 fixtures, compressed R8/BC when the
feature is enabled, every truncated prefix, encoded/video rejection and an
actual B4 R8 PKG→flat material→native Surface test prove exact output. The
shared 2x1 gray texture is stored in two bytes and decoded once to eight RGBA
bytes for three layers.

## Explicit canonical mip-chain admission

`TextureMipChain::parse` reads one static image's ordered mip levels in the
supported B1–B4 raw header variants. The public TEX structure gives each mip
its own dimensions and payload. The [OpenGL mipmap specification](https://registry.khronos.org/OpenGL/specs/gl/glspec30.pdf#page=226)
defines canonical dimensions as successive halves rounded down, clamped to
one. This is the exact supported subset, including odd dimensions and partial
chains. Nonzero count cannot exceed the mathematical maximum through 1x1
or the supplied host level grant. Every record's dimensions, encoded length,
compression metadata, payload range and final EOF are checked. BC storage
uses whole 4x4 blocks even at 1x1. All source payloads remain borrowed; LZ4
stream contents are checked only upon explicitly decoding that level, not
at metadata admission. No hidden decompression of discarded lower levels.

Each validated `TextureAsset` level is available for host selection and
storage decode. `MipBudget` is a per-selected-level decoded/scratch grant;
reported `stored_bytes` and `decoded_rgba_bytes` sum the full chain without
allocating it. If a host retains many decoded levels it must grant aggregate
memory separately. The prior single-level `TextureAsset` and `Texture` API
reject multi-mip input, and SpriteSheet's current atlas path remains single
mip. No automatic GPU mip uploads or filtering are implied.

`scene_json::flat_assets::scene_mips::import_mipped_flat_package` validates
all mip records with explicit aggregate chain/level counts and deduplicates
by exact texture asset. CPU reference intentionally decodes level zero only,
retaining no lower-level pixels and reporting total stored-chain bytes. The
host can use the typed chain for a future GPU mip upload/LOD adapter. A
synthetic B4 2x1 + 1x1 chain (12 stored bytes) imports into three image layers
with one eight-byte base decode; the lower mip is deliberately a different
color and does not silently replace the base. Malformed/truncated lower
records fail even though unused. Tests also cover a 5x3→2x1→1x1 RGBA chain,
partial chain, BC edge blocks and per-level/grant failures, exact native
Surface output. No automatic LOD or trilinear quality claim.
Optional native BC resource upload validates a raw canonical mip chain and device BC capability, submits exact compressed blocks with no RGBA expansion, and exposes the same-device UNORM texture. See [native GPU proof](native-gpu.md); explicit topmost native BC mip layers can consume that texture without an expanded proxy, while ordinary native scene integer RGBA rendering and explicit CPU fallback are unchanged. No general GPU interpolation or LZ4 direct upload claim.

## Optional modern encoded static image payloads

`texture::encoded::EncodedTextureAsset` (feature `image-decode`) is an additive
reader for TEXB0003/TEXB0004 encoded images. Public [format layout notes](https://github.com/aliumutidiz/frame-rust/blob/v3.3.0/docs/formats/tex.md#4-section-3-texb-image--mipmap-container)
identify the FreeImage encoding field: 2 JPEG, 13 PNG, 35 WebP, -1 raw GPU
pixels; B4 with video flag zero uses the B3 mip layout. The [FreeImage public
format identifiers](https://github.com/imazen/freeimage/blob/master/Source/FreeImage.h)
and official [Wallpaper Engine texture discussion](https://docs.wallpaperengine.io/en/scene/performance/texture.html)
provide context. Only format facts were used; no code/assets/shaders copied.

This path requires format_id=0 (RGBA header), known version and allowed static
hint flags, one image and one mip, exact equal visible/allocated extent, zero
reserved metadata, nonvideo B4, exact dimensions per mip, encoding 2/13/35,
nonempty payload and complete outer TEX exhaustion. Unknown encoding, video,
sprite/multi-image/mip, padded/unsupported formats remain explicit refusals.
Raw storage admits zero or exact declared stream length; with `texture-lz4`,
raw LZ4 storage requires exact nonzero decoded **image stream** length (not
RGBA pixel length), decompresses into bounded temporary encoded bytes, and
validates exact output size. The temporary encoded stream is subtracted from
image work budget before existing static decode conversion. Stored payload and
encoded stream byte grants are separate, and actual image decoder dimensions
must exactly match header before SDK decoded pixel allocation. Animation,
nontrivial EXIF orientation, unsupported depth and signature mismatch remain
explicit refusals via [static image decoder](media-image.md). Trusted reviewed
host bytes only; codec internals are best-effort, not a hostile-input sandbox.
No external image path or fallback. Existing raw TextureAsset, TextureMipChain,
SpriteSheet and native BC APIs continue to reject encoded formats.

Synthetic direct tests prove JPEG/PNG/WebP B3/B4 exact pixel decoding, raw API
refusal, LZ4 stored vs image stream byte grants, actual declared dimensions,
format mismatch, nonvideo and unknown format checks, malformed compression,
truncation/trailing bytes and tight work grants. No real Workshop package used.
The optional [encoded package resolver](flat-assets.md#explicit-encoded-modern-tex-import)
connects this path to actual literal model/material/scene import with host grants.
Modern TEXS2/3 single-atlas proof: direct tests reject fractional/NaN/Inf/negative/out-of-range coordinates, nonzero shear and multi-image ID, mismatched canvas and tight table grant. Authored PKGV fixture shares one atlas across three layers and exact CPU/Surface pixels at seek. Actual RTX5080 native test renders 8 full frames (four each V2/V3), every byte equal to CPU, 2 scene-scope atlas uploads/32 bytes total, 16 clipped draws/32 pixel visits; no frame copies or repeated uploads. No arbitrary shear, multi-atlas, variable-size composition or real authored scene compatibility claim.
