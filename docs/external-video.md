
# Optional host process video adapter

`external-video` is default-off, native-only, standard-library code. It invokes
an explicitly host-granted existing FFmpeg and ffprobe at absolute canonical
paths. Names and file existence are checked; **host is responsible for the
actual executable identity and integrity** (path replacement/TOCTOU is not
prevented). No automatic discovery, download, install, link, bundling or
redistribution. The installed binary may have its own GPL/LGPL obligations;
this independent process protocol does not vendor/link FFmpeg into the SDK.

## Supported proof

- Matroska/WebM VP8 and pipe-decodable MP4 H.264. The verified MP4 fixture is
  fragmented, not a claim that all MP4s, MOVs or non-seekable files work.
- Explicit granted complete local encoded bytes on stdin; forced container
  demuxer and expected first video codec. Probe exact source extent and codec
  before decoding. No manifest autodetection.
- Resample to a host-selected positive integer FPS (fixed-rate **decoded clip**,
  not original VFR timestamps); fixed exact RGBA8 output extent, explicit
  no auto-rotation; no assumed color metadata adaptation beyond codec
  conversion. Input size changes, if accepted by decoder, normalize to the
  granted fixed output. No audio, subtitle, data or metadata output. Probe
  may still inspect container streams internally.
- Retained bounded packed immutable CPU frames. Once holds the final frame;
  Loop uses selected FPS and elapsed monotonic time. Borrow frames from the
  clip, and explicitly publish via current FrameStream permit with exact size.
  This is for host-bounded short clips, not an unbounded streaming decoder,
  zero-copy or realtime player.
- Invalid magic, unapproved codec, wrong initial dimensions, malformed input
  when reported by decoder, empty/misaligned output, timeout, cancellation,
  output/diagnostic/encoded/frame caps reject the whole clip. One extra frame
  sentinel detects clipping instead of silently succeeding with a prefix.

## Process and authorization limits

Fixed argv only; no shell, arbitrary arguments, input/output path, URL,
network or script. Explicit `pipe:0` and `pipe:1`, pipe-only input protocol
whitelist, forced demuxer and codec, MOV external data references and absolute
paths disabled. Environment cleared (Windows SystemRoot only), no inherited
FFREPORT; explicit single decoder/filter/output thread. Worker hidden on
Windows. No raw diagnostics returned to avoid including source metadata.
Bounded stdout/diagnostic bytes, concurrent stdin write/read, shared
probe+decode deadline and caller cancellation, child kill/reap before worker
join on early return. Trusted executable is assumed not to spawn unrelated
processes or leave inherited pipes open. Process creation, OS kill/reap and
decoder internals are not hard realtime operations. FFmpeg `max_alloc` is a
limit on individual decoder allocations, not overall process memory. Host must
not treat this as OS sandbox, hostile media validation or process-tree
containment. For untrusted author content, add an OS-enforced worker with
filesystem, network, CPU, RSS and time isolation before admission.

## Test evidence

Original synthetic in-memory silent color clips only (no media fetched). On
Windows, host installed Gyan FFmpeg 8.1.1 full static build; executable hashes
observed at test time:
- ffmpeg: 09948d4cdd0650da6ff5a87577469f2a218dc2615ae379f8f734d24c49de0f73
- ffprobe: a6618e99bb58869ded3c6f37b53aa1a8d701c3591dbb7b5b317d47369c112be2

Both Authenticode NotSigned, no cryptographic provenance claim. Not distributed.
Host must set WALLPAPER_SDK_FFMPEG and WALLPAPER_SDK_FFPROBE to exact absolute
approved paths for the ignored integration test. The tests generate original
4x2, 3-frame silent color clips with installed encoders, no files/shell/network.
The SDK then probes/decodes at 2 fps, exact per-frame pixels, time boundary,
latest-wins, invalid format/size/data/output/diagnostic/time/cancel policy,
fresh decode after interruption. No codec quality/FPS/high resolution claim.

Public behavior references: [protocol options](https://ffmpeg.org/ffmpeg-protocols.html),
[demuxer options including MOV drefs](https://ffmpeg.org/ffmpeg-formats.html),
[FFmpeg CLI](https://ffmpeg.org/ffmpeg.html). No third-party source copied.

Actual physical Vulkan RTX 5080 integration also passed with all six decoded
frames (VP8/H.264), exact CPU source bytes and explicit native renderer
readback, six uploads. This is a tiny reference transfer test, not realtime
decode/render throughput.
