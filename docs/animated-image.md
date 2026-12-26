# Host-granted animated images

Optional `animated-image` (default off) extends the existing local image
decoder family without changing static `image-decode` or the zero-dependency
default. Supports host-granted animated GIF, APNG and WebP via the independent
cached image 0.25.10 decoder. No download, file access, audio/video, arbitrary
script or scheduling. It is not a full container verifier, and no unsupported
Wallpaper Engine animation is inferred from filenames.

The host provides explicit format, encoded byte, dimensions, retained frame
count and RGBA byte budget, max cycle duration, decoder allocation request,
zero-delay policy and WebP background color. All accepted frames are complete
composited 8-bit RGBA of exact dimensions; unsupported colors/orientations,
static images, invalid frames or duration, over-budget data and decoder
failures reject the whole decoded sequence. The decoded output is immutable.
Retained bytes are bounded by the aggregate grant; the decoder may yield one
additional temporary frame to detect over-limit input, and codec internal
scratch and metadata are best-effort, not a hard memory cap or sandbox.
Only host-reviewed authorized inputs should enter this in-process decoder.
Do not use as an untrusted author-script or network-facing decode service.

Durations are rational milliseconds rounded up per frame to nanoseconds.
Zero duration is either rejected or explicitly replaced by a nonzero host
specified delay. No automatic minimum delay or FPS is invented. Sampling is
pure over a monotonic elapsed Duration; the host handles pause, resume, seek
and scheduling. Once holds the final frame; Loop samples the half-open cycle.
Encoded loop metadata is deliberately not interpreted (GIF repeat conventions
differ); host chooses explicitly. Unchanged index can be reused without
decoding, allocation or another upload; sample borrows the decoded pixels.

Display composition uses the pinned codecs. GIF restore-previous is verified;
the pinned GIF decoder maps background disposal to transparent clear rather
than palette background (not all GIF implementations agree). APNG
restore-previous and source replacement are verified. WebP decoder requires an
explicit application background for disposal, not automatically the encoded
hint: SDK applies the exact host RGBA color, rejects translucent background
for an RGB-only decoder rather than dropping alpha. WebP transparent background
disposal and translucent no-blend replacement are verified. No claim of
comprehensive alpha-over/blend, palette, malformed-input or metadata parity.

`offer_at` hands the borrowed sample to the existing CPU FrameStream after
an exact extent check; old owner/source/size/visibility permits remain denied.
No implicit resizing, transport, native texture sharing, app integration or
frame-rate claim. Native rendering can use an explicit CPU-to-resource
transfer; it is not direct native video decode or an automatic GPU animation
cache. Existing host and native GPU APIs remain independently scoped.

Public format references (format behavior, no implementation copied):
- W3C PNG 3rd ed., APNG fcTL/fdAT: https://www.w3.org/TR/2025/REC-png-3-20250624/
- Google WebP RIFF container, ANIM/ANMF: https://developers.google.com/speed/webp/docs/riff_container
- W3C GIF89a: https://www.w3.org/Graphics/GIF/spec-gif89a.txt
- image 0.25.10 animation API: https://docs.rs/image/0.25.10/image/trait.AnimationDecoder.html

All checked-in test fixtures are original generated color pixels and
independently authored tiny container metadata (not downloaded images).
Offline feature adds gif 0.14.2, weezl 0.1.12 (MIT OR Apache-2.0) and
color_quant 1.1.0 (MIT), whose cached package manifests and license files were
checked; no vendored implementation. Distributors must preserve applicable
notices/licenses. See root NOTICE.
