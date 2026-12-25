# Host transport contract (draft v0.1)

This is the Rust logical contract, not yet a binary ABI or JSON-RPC endpoint. A future stable bridge can be implemented with native messages and opaque lease IDs; do not expose its in-process pointers.

Frame metadata: generation and sequence (monotonic u64 counters scoped to a surface), width/height (positive u32), format RGBA8 straight alpha, top-left row-major, tightly packed with row stride width × 4. Native producers normalize pitch, channel order, alpha and orientation before publish. Bytes are exact extent length and checked for overflow. Use decimal strings for u64 values in JS metadata rather than lossy numbers. Never accept producer-supplied surface IDs as authority; bind handles to the verified host/window/session.

| Host operation | Result |
|---|---|
| Open(width,height) | new surface + opaque generation permit |
| Resize(surface,width,height) | increment generation, drop queued frame; old active lease remains until release |
| Publish(surface,generation,bytes) | new ID, replaces pending; mismatch/invalid length fails without consuming sequence |
| Acquire(surface) | latest lease or empty; Busy while another lease is in flight |
| Presented(lease) | acknowledge completed presentation; Stale if resized/closed |
| Drop(lease) | cancelled release, no replay |
| Close(surface) | terminal, drop queued bytes; subsequent calls invalid |

All notifications signalling data availability may coalesce. The producer owns its caller-provided memory; this kernel owns no more than one pending allocation and one leased allocation. Host adapters must separately budget GPU buffers, browser ImageData/canvas/presentation storage and any shared-memory copies. The kernel doesn't provide frame timing, decoder feedback, demand scheduling, or negotiate a pixel-format extension.

The trustworthy presentation actor serializes resize/close/generation changes and paint. The Rust `is_current` call is advisory, not an atomic paint fence: never paint after admitting a newer generation. Recheck the exact generation in the presentation actor and release stale frame buffers; present and acknowledge with the bound token only. An ack records the host report, not proof pixels reached the monitor. Avoid granting renderer plugin code direct access to a native window, raw capture, cross-surface memory or generic filesystem APIs.

The dependency-free `web/canvas-presenter.mjs` adapter copies a validated frame to `new ImageData(Uint8ClampedArray, width, height)` then `CanvasRenderingContext2D.putImageData`; release lease after copy/presentation completes. For a plain web host, a local synthetic or browser-supported renderer may supply frames. **A webpage alone cannot access WGC or render arbitrary Wallpaper Engine packages.** Production native helpers will require a narrow authenticated local transport and separate isolation/policy; the QA bridge does **not** implement that transport. Input (pointer events normalized to extent and generation), pause/visibility, frame timestamps and worker lifecycle are future adapter contracts, not implicitly granted by this prototype.

## Canvas presenter lifecycle

The embedder owns one presenter per surface, the exclusive canvas, and the trusted transport. The presenter performs no fetch, global event binding, filesystem access, animation, or tool permission management.

- `configure(generation,width,height)` takes a validated monotonic nonzero u64 string and exact extent, returning a local identity permit. A valid configuration attempt consumes its generation even if the Canvas resize fails; do not retry an old generation. Request a fresh generation from the native owner.
- `paint(permit,sequence,rgba)` validates permit object identity, a nonzero monotonic u64 decimal sequence, exact byte length and current context. It returns presented, stale, invalid or unavailable. A context loss/failure must not advance sequence or result in an acknowledged presentation.
- Release the exact native lease after every result, acknowledging only the exact successful copied frame. A stale/invalid/unavailable frame is dropped. The presenter does not own native lease handles and cannot authenticate arbitrary metadata. Host serializes configure/paint/close and generation switches.
- `close()` is terminal and idempotent. Best-effort clearing cannot revive the presenter; the host owns canvas disposal. Never share a mutable Canvas with other renderers.

## CPU center-cover reference

The optional reference sampling functions cover_rgba_into and cover_rgba fill an exact target-sized RGBA8 frame, preserving aspect ratio with a centered crop. A deterministic pixel-center nearest-neighbor filter copies all four channels. At ties it chooses the higher pixel index. This is a geometry reference and testable fallback, **not** a reproduction of browser interpolation, color management, hardware decoding, or production rendering throughput. The sampler advances integer quotient/remainder coordinates instead of dividing at every output pixel. Matching extents copy bytes directly. Host-owned output buffers can be reused across frames; validate source and target extent before every operation. The caller publishes the rendered frame through the ordinary generation-fenced surface.

## Other fit modes and anchors

`fit_rgba_into` and `fit_rgba` accept `FitOptions`, with default centered Cover. Cover preserves aspect ratio by cropping; Contain preserves aspect ratio and fills unoccupied target centers; Stretch (explicit nonuniform fit) scales each axis independently and ignores anchor; Native uses 1:1 source pixels, with crop/pad if needed. `Anchor::new(horizontal,vertical)` validates integral thousandths 0..1000 (0 near edge, 500 center, 1000 far edge). `background` is a straight-alpha RGBA8 fill, not a compositing layer. Source pixels replace fill. The source/target ratio and anchor are evaluated with deterministic fixed-point pixel-center geometry, including fractional offsets and odd dimensions. The visible spans use exact quotient/remainder progression and reuse target memory.

Color grading belongs to the engine reference and operates on the fitted RGBA8 result before publishing. See [color grading](color.md). The Canvas reference copies these graded pixels without applying a second dimmer. Browser Canvas may internally premultiply transparent RGB values, so exact pixel readback is verified for opaque frames; the native RGBA8 operations preserve all alpha bytes.
