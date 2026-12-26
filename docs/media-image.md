# Optional static host image decoding

Enable `image-decode` to decode explicitly host-granted static PNG, JPEG or WebP
bytes directly into the SDK's existing `ImageResource` (straight RGBA8). No
file/path/network, download, playback, catalog, script or implicit fallback;
caller chooses exact format and resource ID. No media copied into this SDK.

`media_image::decode_display_encoded` verifies matching signature, input byte
grant, nonzero bounded dimensions, representable extent and expected decoded
8-bit channel count. L8/LA8/RGB8 expand to RGBA8 with correct grayscale/alpha;
RGBA8 directly becomes owned resource without second output copy. The host
supplies working-byte grant including simultaneously retained decoded source
and final RGBA during conversion; exact sizes checked before SDK allocations.
The decoder allocation request is best-effort per upstream `image::Limits`;
PNG limits are supplied during metadata construction, JPEG/WebP constructors
may inspect metadata/copy encoded bytes before dimension admission. The
encoded-byte grant applies before any constructor. This is not a hostile
codec memory sandbox. Only authorized, host-reviewed inputs; codec quality and
runtime vulnerability review remain separate deployment tasks.

APNG/animated WebP are explicitly rejected rather than quietly selecting a
frame. Nontrivial EXIF orientation and unsupported decoded color depth fail;
source channels remain display-encoded without ICC/profile conversion, no
implicit rotation. This is a static decoder, not a strict whole-container/
trailing-byte verifier, full JPEG multipicture parser, media timeline or
universal image-file behavior. No image bytes are fetched or loaded from disk.

Dependency: exact `image = 0.25.10` (MIT OR Apache-2.0) with default features
disabled, only PNG/JPEG/WebP enabled, cached offline with `png 0.18.1`,
`zune-jpeg 0.5.15`, `image-webp 0.2.4` and permissive pinned transitive closure
(MIT/Apache/Zlib/BSD/0BSD/Unlicense alternatives; applicable original upstream
licenses/notices remain with sources). Optional feature requires image's MSRV
1.88, no external native codec installations. No implementation vendored.
Default SDK remains dependency-free.

Tests build all fixtures from original tiny RGBA and grayscale pixel arrays
with cached encoders. Exact PNG/WebP RGBA and grayscale JPEG 77; PNG grayscale
alpha expands exactly; typed scene and native Surface present the result.
Negative fixtures built from synthetic image headers cover APNG, animated
WebP, oriented EXIF JPEG, 16-bit PNG, truncation, signature and encoded,
dimension, decoded+conversion and decoder allocation grants. Real GPU combined
pipeline evidence is documented separately in [compatibility milestone](compatibility-milestone.md).