# Scene and media compatibility: headless SDK

This is a roadmap toward independent support for Wallpaper Engine projects.
Frame-rust 3.3.0 is a behavior reference, not an imported library or codebase.
The SDK stays Apache-2.0 and provides APIs only; host applications own UI, account
flows, catalogue, user permissions, and selection. No upstream GPL implementation,
stock shaders, assets or media are included here.

## Behavioral inventory

References: [frame-rust v3.3.0 release tag at f2ddd42](https://github.com/aliumutidiz/frame-rust/tree/f2ddd42d200d60a9e3ce2eda7160db099b7824b3) and [post-release documentation revision 26da6f6](https://github.com/aliumutidiz/frame-rust/tree/26da6f605968506027e401d8dc31ab7df33132cf), and [Wallpaper Engine Designer documentation](https://docs.wallpaperengine.io/en/scene/scenescript/reference.html). Public source was inspected only for structural format/behavior facts.
The reference has real implementations and source tests, not a guarantee every scene
matches the original. Its Linux backend is experimental and macOS is a community port.

| Behavior | SDK state / independent next module |
| --- | --- |
| Images, fit, grading, blur, transition, rate policy | Existing Rust and browser surfaces. Keep their contracts intact. |
| Real clock/date, independent animation time, dynamic text and numeric properties | Rust bindings plus typed offscreen CPU text/opacity rendering and synthetic pixel tests plus optional [real host-granted simple outline font rasterizer](font-raster.md), verified native GPU/CPU clock pixels. Not yet wired to Sombra or Minerva. |
| Time-of-day timeline, ordinary playback timeline, property interpolation | Daily cyclic/clamped and playhead clamped step/linear implemented. Authored timelines, event tracks, easing curves, multi-track composition and loop modes still missing. |
| Project manifests/properties and archive formats (.pkg/.tex/.mdl) | Typed in-memory v1 scene and [bounded PKGV index reader](package-format.md) for an explicit uncompressed subset available. Optional strict [literal scene.json adapter](scene-json.md) with host grants available; Strict [flat model/material/TEX resolver](flat-assets.md) with scoped shader grant and deduplicated decoded textures available; project/complex material/MDL/full TEX still missing. [Raw static TEX and BC1/BC2/BC3 CPU reference](texture-format.md) subset available, including raw nonvideo TEXB0003/0004, R8, optional [modern encoded PNG/JPEG/WebP TEX asset grants](flat-assets.md#explicit-encoded-modern-tex-import), optional bounded LZ4 storage and canonical mip-chain admission (CPU base level only). Static whole-block BC1/2/3 WebGL upload is implemented for supported S3TC devices; optional [native GPU image, opt-in glyph-text and bounded solid/textured particle backend](native-gpu.md) with actual Windows RTX5080 image, clock and ordered mixed solid/textured particle pixel proofs, explicit native BC1/2/3 raw mip resource upload verified; explicit topmost native BC mip layers verified, arbitrary ordered/transform/material integration still missing; explicit host-driven CPU RGBA8 fallback verified on same synthetic BC inputs in Chrome (not automatic or production-host integration). No executable imports or arbitrary host paths. |
| 2D/3D scene objects, materials, transforms, shader time/daytime, multipass effects, particles, puppet rigs, camera, shadows | Reference CPU offscreen image/text compositor with typed text/opacity property sink, host glyph masks, [static image transforms](image-transforms.md), [typed effect graph](effects.md) with reusable live targets and host-reviewed literal static image-effect stacks; optional native GPU grade/opacity/mix/separable blur reuses the same validated plan, and [typed particle reference](particles.md) and a narrow topmost authored point-emitter layer available; broader authored scene/material renderer and full text shaping/platform font adapters still missing. Separate platform-specific presentation adapters. Use original shaders and synthetic assets. |
| SceneScript, dynamic text/layer effects, resize/input, timers, audio spectrum, media and user-property events | [Runtime-neutral typed event/timer/property protocol](runtime-protocol.md) plus declarative bindings and [literal authored user properties](user-properties.md) for text, opacity and visibility available; actual JavaScript interpreter and authored script compatibility still missing. Independent optional sandboxed evaluator with script capability policy, memory/deadline controls, isolated host, typed output; no arbitrary scene script execution by default. Unsupported bindings must be surfaced. |
| Locale/calendar formatting and timezone | Explicit offset at each UTC instant and Gregorian numeric date, 12/24h formats in this slice; host owns timezone rules, locale and formatting extensions. Not full ECMAScript Date/Intl. |
| Live2D (Cubism 3–5, physics, masks, motions) | Missing, optional renderer; independently licensed parser/runtime dependencies and asset rights need review. |
| Local video/pictures, GIF/other video codecs | Current browser local VP8 WebM path only, muted; optional native/CPU [static host image decoder](media-image.md) accepts PNG/JPEG/WebP 8-bit single images into the existing scene resource (animated variants refused); original single-atlas TEXS0001/2/3 exact integral sprite animation with shared playhead and frame-local CPU sampling also supported. General GIF and other video codecs require authorized source/decoder review. |
| Web wallpapers and their property/audio/media bridge | Missing in SDK; standalone constrained embedder API, no host credentials, network or unrestricted author scripts by default. |
| Workshop, Steam stock dependencies and local assets | Host-owned authorization and local source grants only; portable package readers do not require a catalog or login. No bundled stock shaders/assets. |
| YouTube and remote streams | Reference exposes streaming/download via external yt-dlp. SDK must not reproduce download/bypass behavior; future optional authorized official embed or host-supplied legal session via an explicit source adapter, subject to provider terms and rights. No implementation or network calls in this gate. |
| Desktop windows, .exe wallpapers, playlists, tray, multi-monitor and UI | Desktop-host/platform or consumer concerns, not core SDK. Application wallpaper execution is out of scope unless a safe separately authorized host adapter exists. |

## This slice: dynamics API and host contract

`SceneDynamics` resides in `src/dynamics.rs`; construction is optional and does
not change the existing image/video/Surface APIs. Each scene supplies typed bindings
and receives an opaque source token. Use separate SceneDynamics instances for independently active scenes (such as both sides of a crossfade). The host calls `tick` with a UTC instant in
milliseconds, the *offset in minutes at that instant*, and monotonic time since its
own epoch. UTC may move forward/backward independently of monotonic time. Gregorian
calendar conversion accepts years 0001–9999. Day position is in [0,1), independent
of the animation's running time or playhead. This matches the distinction in the
[official engine time contract](https://docs.wallpaperengine.io/en/scene/scenescript/reference/class/IEngine.html)
and [time-of-day timeline modes](https://docs.wallpaperengine.io/en/scene/timeline/modes.html).

The host supplies data-only clock/date or numeric property descriptors, including
an interpolation mode and ordered timeline keys. Initial values and only subsequent
changes are emitted to a **synchronous** typed patch sink. The host owns the layer
map and must apply the patch to the active scene before returning; no deferred
queue, external commands, arbitrary property paths, eval, filesystem or network.
A new source token invalidates the old source; invalid descriptors do not replace
it. Sink has no fallible I/O. If it unwinds, SDK timing and previous values are not committed; the host must retry the exact failed input idempotently before advancing or reinitialize a partially applied renderer. If its renderer cannot preserve the binding state,
the host must replace/reinitialize the source.

Pause stops frame updates and the playhead. Resume samples current civil time
immediately without adding suspended time to animation. Explicit seeks change
the animation playhead, not civil time or cumulative active running time.
The host must signal suspend/resume as pause/resume instead of feeding a long
sleep as active time. Named timezones and DST are resolved by the host, with no
assumption of a fixed device offset. No system clock or timezone database is
consulted by the SDK. This slice does not expose the original engine-specific
runtime-wrap/timer behavior: those belong to the future script compatibility
adapter.

## Acceptance gates

1. Data-only synthetic mini-scene host receives real text/numeric layer patches,
   including midnight, offset changes, pause/resume, seek and source revocation.
   Existing image/video/presentation semantics remain unchanged.
2. The typed in-memory subset and reference offscreen compositor now consume these patches (see [typed scene contract](typed-scene.md)); independent authored format parser and actual platform font/scene renderer must consume
   these patches within the renderer, with no desktop capture. Test synthetic
   glyphs/objects, exact clock and calendar text, day/night effects, lost renderer,
   source replacement and pause. Verify measured frame cost.
3. Original script evaluator can yield only validated properties/events. Exercise
   safe synthetic scripts under resource controls, including timer ordering,
   user property changes, pointer input, deterministic clock/Date and locale API
   behavior. Do not run downloaded authors' scripts automatically.
4. Sombra uses WebWallGL with scripts disabled for a reason: its sandbox and
   nonce-only CSP exclude author eval, and the editor property setter does not
   expose text value updates. Do not weaken it or simply turn scripts on.
   Bind SDK output to an explicit new property port or the independent renderer;
   preserve source leases/isolation, first-frame swap, and the existing app UI.
5. Integrate the same headless engine API in Minerva (currently only the public
   image/video SDK). Only then report scene clocks/widgets fixed in actual hosts.
6. Extend optional source/format modules and test local authorized fixtures,
   desktop-independent GPU backends and resource budgets for Windows/Linux/macOS.

No claim of full scene parity or working production widget support follows from
the first runtime gate alone.

See [performance gates](performance-gates.md) for verified CPU work reduction and staged GPU/WebGL measurement.
