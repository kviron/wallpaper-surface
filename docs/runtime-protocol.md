# Runtime-neutral SceneScript-facing protocol

The runtime module implements typed events, active-time timers, user properties
and validated scene property writes. It does **not** evaluate JavaScript, import
SceneScript modules, execute author code, or expose an OS/browser environment.

Official behavior references:
[init](https://docs.wallpaperengine.io/en/scene/scenescript/reference/event/init.html),
[applyUserProperties](https://docs.wallpaperengine.io/en/scene/scenescript/reference/event/applyUserProperties.html),
[update](https://docs.wallpaperengine.io/en/scene/scenescript/reference/event/update.html),
[resize](https://docs.wallpaperengine.io/en/scene/scenescript/reference/event/resizeScreen.html),
[cursor events](https://docs.wallpaperengine.io/en/scene/scenescript/reference/event/cursor.html),
[engine time/audio/timers](https://docs.wallpaperengine.io/en/scene/scenescript/reference/class/IEngine.html).
The protocol is independent Rust code; it follows the documented distinction
between civil day time, frame delta, and running time, initial property callback
after init, and millisecond timeout/positive interval semantics at a future JS
adapter boundary. It is not a claim that every authored callback/order matches.

## Explicit host writes and lifecycle

A Scene can grant an exclusive list of compatible targets (text layer content,
or layer opacity) to one runtime source. An opaque PatchGrant binds to the
exact scene lifetime, forbids overlap with dynamics-owned properties or other
active grants, and limits string bytes per patch. It has no OS path, texture
loader or arbitrary object access. Clones are equivalent direct host authority,
but only one RuntimeSession can claim that authority. Revocation synchronizes
with validation/application; dropping or closing the scene invalidates grants.
Closing/dropping a session also revokes its grant. Old scene grants cannot
modify new scenes. Full patch validation precedes mutation; unsupported types,
nonfinite/out-of-range opacity and duplicate or ungranted targets are refused.

RuntimeSession receives a trusted cooperative RuntimeAdapter, an initial
declared typed user property map and a RuntimeBudget. The adapter receives only
typed Snapshot and Event values and returns a bounded Actions batch. It is
native host code, not a sandbox. The engine can later wrap an independently
isolated JavaScript worker behind this interface. The protocol is not itself
an execution or memory sandbox; the host must enforce those for untrusted code.

A visible frame dispatches Init and then InitialProperties once, host inputs
(typed property changes, resize, normalized local hit-test pointer event,
authorized normalized 16/32/64-bin stereo spectrum, media title/playing
metadata), previously due timers, and one Update. Initial/full properties are
available through the snapshot; subsequent property deltas may only update
declared keys with the same type. No audio capture or network is performed.
The host supplies authentic SceneDynamics Timing. Paused inputs are not
consumed; the host retains/coalesces them if appropriate. The script-visible
runtime wraps at five days. Active timer scheduling uses full unwrapped
running time, not civil time, wrap or seekable animation playhead.

Timers have explicit callback IDs and serials. A delay is a Rust Duration
(future JS adapter translates documented milliseconds). A positive repeated
interval coalesces overdue callbacks into one with skipped count; no catch-up
storm. Due events are sorted by due time and ID. Cancellation/replacement
invalidates previously queued serials. Timers created in a callback cannot run
until the next admitted frame. Ordering and coalescing are defined SDK
policies for this reference; native WE timer ordering/parity needs a future
compatibility test.

Callbacks have per-frame grants for count and actions; timer count, host events,
property count, per-key/string bytes and normalized spectrum bands are checked.
These are protocol bounds, not total allocator capacity or adapter execution
limits. Final patch batch takes the last assigned value for each target,
validates again under the scene grant, and commits only after every callback
has succeeded. Callback error or unwind revokes the session and no partial
scene patch batch is applied. The caller must recreate any failed backend
rather than assume arbitrary native/JS state is transactional.

## Verified behavior

Six synthetic tests pass: init/properties/input/timer/update order and actual
clock pixels through Surface; coalescence, cancellation/replacement, wrap and
pause/resume; exclusive/revoked/foreign/dynamics-conflicting grants; invalid
targets/values and budgets; failure/unwind suppresses prior staged patches;
close, drop and duplicate runtime-session claim retire authorities. Old
declarative dynamics and CPU renderer behavior remain tested.

## Future optional evaluator and cross-platform isolation

Candidate: MIT [rquickjs](https://github.com/DelSkayn/rquickjs), a Rust binding
to QuickJS-NG (native Windows MSVC/Linux/macOS support documented; C toolchain
and distribution dependency audit still required). The MIT
[QuickJS embedding documentation](https://bellard.org/quickjs/quickjs.html)
describes runtime heap, stack and execution interrupt controls. The alternative
pure Rust [Boa](https://github.com/boa-dev/boa) is MIT/Unlicense and has
[VM limits](https://github.com/boa-dev/boa/blob/main/docs/vm.md); language
coverage is still described as experimental. Neither JS runtime was present
in the checked local Cargo cache for this gate. No dependency was downloaded,
compiled or used.

Preferred safety gate: optional independently built JS guest inside
WebAssembly without WASI or arbitrary host imports where feasible.
[Wasmtime security](https://docs.wasmtime.dev/security.html),
[fuel/epoch interruption](https://docs.wasmtime.dev/examples-interrupting-wasm.html),
and [resource limiter](https://docs.wasmtime.dev/api/wasmtime/trait.ResourceLimiter.html)
document isolation and bounded guest execution (memory limiter does not bound
all host allocations). Wasmtime packages exist in the local cache, but an
audited QuickJS WASM guest is missing; rquickjs notes WASM-specific stack and
timezone limitations. Do not equate a native JS context with a security
sandbox. If native JS backend chosen instead, run in a separate restricted
worker process per authorized scene, grant only typed IPC incapable of I/O,
bound memory/CPU/stack/execution deadline and kill failed workers. No std/os,
network, module loader, arbitrary filesystem or browser DOM. Explicit owner
approval for author-script execution policy, source provenance and optional
backend dependency audit before activation. Inject civil and monotonic time
from host, deterministic test clocks; no ambient system Date assumption.
Test only self-authored safe synthetic scripts and bounded negative fixtures.
Stock/protected Workshop scripts or assets are not fetched or run. The current
SDK default remains dependency-free and preserves no author execution.

See [2026-12-26 runtime admission audit](script-runtime-audit.md) for updated exact candidate APIs, offline blockers, isolation model, and explicit future acceptance tests. No JS engine was fetched or executed.
