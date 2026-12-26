# Host integration: live local RGBA frame stream

An additive headless boundary. The original static image, compressed texture,
muted video, transition and native-GPU APIs are unchanged. FrameStream
coordinates the existing bounded CPU Surface, not a new decoder or app.

## Ownership and lifecycle

Rust: construct `FrameStream` with host assigned nonzero source ID/revision,
size serial and exact RGBA8 byte budget. Start hidden; show and capture
`FramePermit` before asynchronous work. Source replacement, resize and
suspension invalidate permits, discard pending bytes and reset the first
presentation marker. A same-source revision must strictly increase; another ID
is an explicit selection. Same size serial is idempotent only for exact size.
Producer sequence must strictly increase within a permit and is separate from
the Surface frame ID. Each offer copies from a reusable painter or transfers
owned bytes. One latest pending frame and one live lease, even across a
generation change. Drop the lease on a failed/stale/cancelled transfer;
acknowledge only after actual consumer submission. Observe the authentic
receipt once. First presentation is per generation, not merely queued bytes.

`SceneSession` owns a fresh, not previously ticked Scene and a reusable
ScenePainter, and provides render/seek/visibility/size/replacement/close.
Injected wall and monotonic clocks continue to use separate meanings. No
hidden render or stale permit can tick scene dynamics. A valid clock tick may advance time even if a subsequent raster/offer fails; the producer sequence is not consumed by a failed offer. Hidden duration is
excluded; a new scene starts its own timeline. Session does not execute
SceneScript, open packages by path or load network resources.

Browser: `createFrameStreamSurface` is an explicit trusted host API. Capture
`currentPermit()` and submit exact tightly packed straight-alpha RGBA8 bytes
in a dedicated Uint8Array/ArrayBuffer (no shared backing store or oversized
subview). The host transfers exclusive CPU ownership until the release callback.
Only one pending candidate, with synchronous replacement (no queued asynchronous
decode promises). A superseded or invalidated candidate is released immediately.
The promise and single release callback report presented/superseded/stale/
hidden/disposed/failed; only successful current-generation WebGL upload and draw
emits onFrame, with first true on the first frame of the generation. Old active
texture is cleared on source, size, suspension or abort rather than redrawn
as new content. Callback exceptions do not mutate ownership. On abort close
and release the retained frame and renderer resources.

A host must bind the Rust owner/permit and the browser permit with exact
source/size/sequence metadata, transferring only one acquired lease at once.
On a matching presented callback, consume that lease via acknowledge and
observe; otherwise drop it. An explicit trusted transport may copy bytes
between processes. This design does not supply IPC, file access, broker grants,
GPU sharing, encoded media or an automatic cross-process release protocol.
Do not pass a native WGPU texture as an RGBA buffer. Native GPU submission and
presentation remain same-device, separately scoped; no WebView/DXGI interop,
zero-copy or physical scanout claim.

## Existing host boundary (read-only audit)

Minerva snapshot 0e8af489c8e8597d6d9b5e7446b2ecd5b4102d24:
`src/features/background/WallpaperSurface.tsx` uses existing checked static
image/video factory, owner AbortSignal, size serial, visibility and transitions;
the dependency remains pinned to e1cd8799. Integration will require an explicit
scene producer and new frame factory adapter, not changing existing factory
versions. Sombra snapshot 7dc4dd4b4fc20605d67c4a54158e4833f2a45d98:
`src/entities/wallpaper/model/scene-frame.ts` and `scene-runtime.js` use scoped
MessagePort loose-entry grants and opaque-origin script restrictions
(`scripts:false`, local assets disabled). The new API grants neither access nor
execution authority; do not broaden that broker to integrate it.

## Evidence and limits

Synthetic CPU fixture: clock text "00:00:01"→"00:00:02"→"00:00:06" produces
exact alpha 25→50→150, pause excludes hidden duration; source replacement,
seek and resize yield exact current pixels, old lease receipt is stale.
Bounded Rust stream tests cover 100 queued offers while one lease is held,
foreign/stale permits and no new acquisition until release. Pre-ticked scenes
are rejected rather than inheriting an ambiguous pause/time interval.

Real local Chromium WebGL fixture uses only synthetic bytes: 100 synchronous
offers release 99 immediately, one upload of newest, then two further exact
frames (total three uploads), 110 offers and 110 release callbacks, stale pixel
clear, old generation no redraw, resize/hide/abort and no late upload. The
readback is test-only. This is a bounded work/unit proof, not a throughput or
physical FPS measurement. Current SDK and host apps remain separate; no claim
that arbitrary Wallpaper Engine scene/script compatibility is complete.
