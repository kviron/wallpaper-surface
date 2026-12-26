# Experimental isolated SceneScript subset

The default build remains dependency-free and does not compile or instantiate
any JavaScript. Enable optional `scene-script` only for an explicitly
host-approved script source. This is a new headless Rust API, not a change to
Minerva/Sombra, their existing content broker, or default production enablement.
No automatic author script execution or script file lookup. A separate opt-in two-step package review/prepare API is described below.

## Guest provenance / isolation

The exact embedded guest is built from official MIT QuickJS-NG v0.19.0
amalgamation (not Frame-rust). Original Apache-2.0 wrapper source, build recipe,
static verifier, exact file hashes and original upstream notices are in
`guest/scene-script/`. Source archive SHA-256
755a7a2f1c432402e31d7b7e903be09ce30d73a3be6ed4c9f219e1c0621946c7; official Linux
WASI SDK 29 archive SHA-256
87d1d1a2879d139cdc624b968efad3d4a97b8078cdff95e63ac88ecafd1a0171.
Project-scoped compiler was used in a separate scratch workspace, no global
installation. Official stock qjs-wasi-reactor has 22 WASI imports and was
rejected without execution. Older npm QuickJS-NG 0.12.1 was rejected for new
sandbox development. The bundled original guest has SHA-256
1289c826663de069c937ec172c8060610dc59f65d8810619fb640f4499ee36da and size
1,103,638 bytes.

Verified exact Wasm: no imports and no start section; one memory 18 minimum
pages / 16384 maximum pages; one internal funcref table fixed at 512 entries;
only memory, initialization, bounded input/output and event functions exported.
QuickJS libc application modules are not compiled. Six otherwise-linked
WASI-libc fallback functions are defined **inside the guest**: FD operations
return BADF, ambient clock/random fallbacks trap. No WASI linker, host functions,
network, filesystem, process, environment, handles or engine-side ambient clock.
ES module normalizer denies even self-import before cached module lookup, and
loader denies all external modules. No asynchronous job drain, dynamic imports,
pending promises or returned promises. Script errors discard the whole Store.

Rust Wasmtime 51.0.1 is pinned (runtime, cranelift, std; no WASI dependency or
linker). The host verifies the exact bundled SHA-256 before compiling. A shared immutable compiled trusted guest is reused, separate Store
and interruption flag per session; epoch traffic from another Store must not
cancel this one. Host provides memory cap **below** module ceiling, QuickJS
heap/stack limits, input/output byte limits, fuel and timeout per
initialization/callback. Wasmtime limits one memory/table/instance and traps on
failed growth, native Wasm stack bounded. Watchdog sets only its Store's flag
then repeatedly increments epoch until the invocation acknowledges completion (avoids the relative-deadline rearming race); callback sees only its own flag and otherwise extends
deadline. Host cancellation/deadline checked before/after execution and
cancellation checked again before atomic scene patch commit. Cancellation linearizes at that final check; a cancellation after commit starts may complete that atomic frame. Store is dropped
on trap, failure, explicit close/drop or the next attempted advance after external grant revocation. No callback executes after a revoked grant is observed. No raw evaluator API after revoke.
A trusted constant module compiles once outside per-script fuel/time (not
arbitrary guest bytecode). Hard linear-memory/fuel and guest caps are distinct
from whole process memory, host allocations and scheduler/timing guarantees.

## Synchronous callback contract

`SceneScriptSession` takes the exact Scene-scoped PatchGrant, typed properties,
one optional Text or Opacity binding, host-reviewed UTF-8 ES module source,
host ClockInput, seed and resource budget. It owns existing RuntimeSession and
the isolated Store. Host passes the same raw ClockInput to scene tick and guest;
wall UTC and offset are not inferred from local civil time. Date and RNG are
deterministic from injected time, current local offset and explicit seed;
timezone historical database and cryptographic entropy are not supplied.
Monotonic guest clock is host-sampled, not the animation playhead. Timers use
RuntimeSession's independent unwrapped active running time and do not run
hidden; paused ticks dispatch no JS.

Property callbacks receive all declared properties once initially and then the exact changed-key delta; values are direct (Vec3 as plain x/y/z object, no vector methods). This follows the official SceneScript event contract: https://docs.wallpaperengine.io/en/scene/scenescript/reference/event/applyUserProperties.html . Supported synchronous exports: `init(value)`, `update(value)`,
`applyUserProperties(properties)`, and SDK extension
`onTimer({id, skipped})`. Normal string/finite opacity return from init/update
changes only the optional granted binding. Undefined/missing callback means no
update. Other callbacks can return a strict SDK action envelope, e.g.:

```js
export function init(value) {
  return {actions: [{kind:"schedule", id:"1", delay_ms:"1000", repeat_ms:"1000"}]};
}
export function update(value) {
  return String(new Date().getHours()).padStart(2,"0") + ":" + String(new Date().getMinutes()).padStart(2,"0");
}
export function onTimer(timer) {
  return {actions: [{kind:"text", layer:"42", value:"timer:" + timer.id}]};
}
```

The example requires explicit text layer 42 grant and optional binding; it
does not open any file or schedule an OS timer. Wire supports only text/opacity
patches and schedule/cancel timer actions. Decimal strings for IDs and timer
durations preserve exact integers. Unknown/duplicate fields, invalid shapes,
wrong value types, foreign targets, excessive actions or out-of-range values
fail closed. Existing RuntimeSession validates callback patches and final
batch against the scene grant before atomic mutation, so a failed script frame
has no partially committed script patches. A successfully admitted scene clock
tick may advance independent declarative state even if the script subsequently
fails. Unsupported Resize, Pointer, Audio, Media events reject explicitly.
No WE built-in modules, vector classes, async promises, cursor/audio
bridge, arbitrary shader or full SceneScript/Wallpaper Engine parity claim.
Timers via the typed action envelope are an SDK extension alongside the isolated engine timer API, not an
implementation of every Wallpaper Engine API.

## Engine v2 timing and callback timers

The synchronous `engine` subset follows the official documented IEngine
behavior: https://docs.wallpaperengine.io/en/scene/scenescript/reference/class/IEngine.html .
`engine.timeOfDay` is the current host-injected local civil-day fraction;
`engine.runtime` is active running time in seconds wrapped every five days;
`engine.frametime` is the active frame delta in seconds. These read-only values
are supplied from the same scene snapshot. The protected engine object is usable
only during callbacks, not at module evaluation or after callback completion.
They do not read OS clocks. Host-provided UTC and local offset still feed Date.

`engine.setTimeout(callback, delay_ms)` and `engine.setInterval(callback,
delay_ms)` use the existing bounded active-time scheduler. Omitted timeout delay
is zero; intervals require positive finite delays. Returned cancel closures are
idempotent; one-shot slots retire before callback execution; an interval can
cancel itself. A timeout created during a callback executes no sooner than the
next eligible advance. Long pauses do not replay hidden ticks. Callback returns
are ignored for engine timer closures. Explicit SDK `onTimer` and action envelope
remain available, with separate namespaces and the same aggregate timer/action
budget. The guest emits checked fixed-width records for private engine timer
IDs; arbitrary author objects cannot invoke the raw host protocol. The combined
engine timer and SDK extension action limit is enforced before the atomic
scene patch commit. No ambient imports are added by the engine object.

The host should call `prepare_scene_script_backend(cancel)` on a non-UI,
non-frame preparation worker and construct `SceneScriptSession` there as well.
The trusted module's synchronous compile is outside untrusted script execution
budgets. First preparation latency and steady-state callback/render time must
be measured separately in equivalent release profiles during actual host
adapter acceptance. Do not initialize on the rendering/UI thread.

## Dependencies and licensing

Wasmtime 51.0.1 Apache-2.0 WITH LLVM-exception + cached permissive dependencies,
serde 1.0.230 with derive and existing serde_json are pinned in Cargo.lock.
Original guest wrapper/verification/build files remain Apache-2.0. QuickJS-NG
MIT, WASI-libc multi-licensed with included original notices for linked portions,
LLVM compiler-rt Apache-2.0 WITH LLVM-exceptions. Complete relevant upstream
notices are included with the binary under guest/scene-script/third-party-notices/.
No third-party source is vendored; build requires separately verified official
source/SDK archive. Source licenses and provenance remain explicit.

Official docs: https://github.com/quickjs-ng/quickjs/releases/tag/v0.19.0 ;
https://github.com/WebAssembly/wasi-sdk/releases/tag/wasi-sdk-29 ;
https://docs.rs/wasmtime/51.0.1/wasmtime/struct.Config.html .

## Prior v1 native execution evidence (Windows ROMAN)
Actual QuickJS-Wasmtime tests: six guest/resource/strict-wire tests and two
scene integration tests. Deterministic Date/timezone/random; absent ambient
globals; denied static/self and dynamic imports/pending jobs; hard memory,
fuel, epoch timeout and cancellation, including simultaneous independent
stores. Script exceptions, output caps, strict action fields, changed-key
property and Vec3 fixture, typed timer order, pause/resume and skipped interval,
exact original CPU clock-text pixels, foreign/invalid actions and staged
init before infinite update fail with no committed script patches. Source
revocation prevents subsequent dispatch. Full cumulative all-feature CPU
suite 140 passed, 13 explicit host/GPU tests ignored in ordinary run;
dependency-free default 91 passed. Native actual script tests in this gate have
CPU pixel proof, not GPU script render or installed host integration.
Initial trusted guest JIT in debug took about 29 s per test process, cached
afterward; hosts should prepare the optional backend off UI thread. This is
not release startup or rendering throughput evidence. Offline metadata also
resolves Linux and macOS dependency closures, not runtime verification.

## Engine v2 focused native execution evidence (Windows ROMAN)

Targeted current all-feature library suite: 10/10 passed (eight SceneScript,
two existing external-video unit checks), including the exact guest readonly
and callback-only engine properties, denied ambient capabilities/modules,
strict binary action records, hard memory/fuel/epoch/cancel and independent
Stores. Actual synchronous SceneScript integrations: 5/5 passed, including
private cancel closures, no stale slot cancellation, zero-delay timeout,
interval self-cancel, runtime wrap, caught overflow still revokes atomically,
and prior property/action tests. The original 40x10 headless clock/calendar
scene was hidden at Moscow 2026-12-26 23:59:58 local and revealed at 00:00:02
Dec 27 local while UTC remained Dec 26: exact CPU pixels, no hidden callbacks
or draws, revoked old stream permit, first visible current clock and date.
The separately run physical NVIDIA GeForce RTX 5080 Vulkan test independently
read back the two current visible frames, byte-for-byte identical to CPU,
with four glyph uploads and no hidden submission; 1/1 passed. Test-only GPU
readback, not native host/desktop presentation or production throughput.
Current focused tests and strict Clippy/fmt/diff validation are separate from
the prior v1 cumulative 140/91 full suites above.
## Explicit authored package binding (scene-json + scene-script)

Wallpaper Engine documents a script bound to an individual property, with
`init(value)` and `update(value)` returning its new value; see the official
[init](https://docs.wallpaperengine.io/en/scene/scenescript/reference/event/init.html)
 and [update](https://docs.wallpaperengine.io/en/scene/scenescript/reference/event/update.html)
contracts. The observed on-disk inline property object (`value` + `script`
source string) is corroborated by the format declaration in the pinned public
[Frame v3.3.0 source](https://github.com/aliumutidiz/frame-rust/blob/f2ddd42d200d60a9e3ce2eda7160db099b7824b3/crates/scene/src/scene.rs#L57-L191).
The SDK implementation is original and only reads the structure; it does not
use Frame's implementation, scripts, or assets. The older literal-only
importer continues to reject all object-wrapped author properties.

`scene_json::script_package::ScriptPackagePlan::inspect` parses only the
verified package's `scene.json`, extracts ordered Text and statically-visible
Opacity bindings, and validates every literal/resource against the existing
strict scene importer. No VM is created, no source is evaluated, no script
file is followed. The review inventory exposes its exact decoded source and
`PatchTarget`; review `manifest_bytes()` identifies the same package slice.
`prepare` requires each binding's explicit `ScriptGrant` (the exact path
`scene.json`, same manifest byte slice identity, exact target, exact decoded
source and host seed). All grants, script counts, source size/NUL and summed
linear-memory caps are preflighted before construction, with no extras or
missing/duplicate grants. External filename/object references, user bindings,
script property overrides, animation/property object variants, and unsupported
scene constructs are not silently interpreted. An inline string is source,
never a filename resolved on disk; module imports remain denied by the guest.

`PreparedScriptScene` owns one group and its scene. Each member has a distinct
persistent zero-import guest Store and only its exact bound property authority,
including explicit extension actions; there is no cross-Store global `shared`
or access to another layer. Host-declared user properties are common input.
One shared RuntimeSession ticks the scene once, dispatches all init callbacks,
initial/delta user property callbacks, scheduled timers, and updates in order,
then atomically validates/commits typed script patches. Each member's staged
init return is its update input, and prior committed value feeds the next
frame. Opacity follows the SDK's existing RGBA8 quantization semantics.
Private timer IDs can overlap in different Stores; the host routes them by
member/local ID to its own monotonic scheduler IDs, retires one-shot routes
before callback, and honors scoped cancellation. Aggregate timer count, actual
attempted guest callback count (even absent export), and every local action
(including no-op cancellation) obey the one runtime budget. Each invocation
retains its own fuel/time/input/output budget; total frame work is bounded by
that budget times the host's granted max callback count. Sum of Store wasm
linear-memory limits obeys the explicit aggregate memory grant, not a whole
process memory guarantee. A script failure or cancellation revokes the whole
group before partial script patch publication, even if an independent scene
clock tick changed its own declarative state.

`frame_stream::ScriptedSceneSession` uses the ordinary SceneSession's painter,
FrameStream, source revision/size/visibility generation, latest lease and
presentation receipt. It cannot be constructed without the independently
prepared scene. A render first checks the permit, then invokes exactly one
scripted tick and renders/publishes only success. Hide pauses with no guest
invocation or draw. Reveal schedules one Resume for the first eligible frame;
its injected sample must not regress relative to the latest admitted clock.
Failed source replacement preserves the current source; accepted replacement
revokes old Stores and grants and invalidates old permits/leases. The wrapper
reports scheduler-event counts and distinct aggregate guest invocation/local
action counts. Script/painter/publication failure closes the source rather than
replay committed guest state. Preparation remains off the UI/render thread.

This path supports the explicit inline authored Text/Opacity subset. It does
not implement arbitrary WE vector classes, script-properties editor, scene/layer
APIs, shader effects, modules, file/network/audio/OS capabilities, automatically
loaded author scripts, native GPU import or installed Sombra/Minerva host route.
Windows ROMAN focused actual QuickJS/Wasmtime execution: four authored package
integration tests passed. Original two independent clock/calendar modules with
identical private timer IDs produce exact CPU RGBA before/after Moscow hidden
midnight, with no hidden callbacks/draw, current clock/date on the newly
permitted first frame, timer routing and user property changes, rejected and
accepted source replacement. Opacity script generates the exact half-alpha
pixel. Foreign explicit target, aggregate callback/timer/action/memory limits,
malformed/NUL source preflight, wrong path/manifest/source/target, duplicate
fields/grants, ungranted module imports and unsupported variants fail closed.
A separate actual dual-Store unit test checks both original scene property
strings unchanged following a foreign action after both staged init returns;
the grant and Stores are revoked. These are authored *synthetic* local scene
packages and CPU reference stream proof. The prior physical v2 script clock
GPU witness is separate; no claim of native GPU authored-package host route.
## Native authored package output (scene-json + scene-script + native-gpu)

`frame_stream::NativeScriptedSceneSession` owns the identical prepared scene,
script group, visibility clock/permit/generation checks and per-frame atomic
advance as ScriptedSceneSession. Only its output backend differs: it consumes
one borrowed SceneRenderPlan in NativeRenderer, optionally followed by an
explicit host-approved typed whole-frame EffectPlan on the same device/queue.
No CPU painter, pixel bridge/readback, CPU Surface publication or placeholder
lease; the unused CPU Surface object supplies only generation metadata. All
preparation, including guest/module and GPU pipeline creation, belongs off the
render/UI thread.

The native render API invokes a synchronous trusted host consumer callback with
the borrowed GPU frame and exact NativeFrameMetadata. Returning a command
buffer makes the wrapper submit it on the producing queue; a one-use
FrameReceipt is issued only after scoped validation of that submission.
Returning None explicitly drops that frame but consumes the producer sequence,
so committed scripts cannot replay. There is no native pending CPU queue or
acquire API; a borrowed view cannot escape the callback via the API. A trusted
host could clone WGPU handles, so it must not retain/use them later or submit
independently. The returned command is the host's witness; the wrapper cannot
prove it actually samples the texture or reaches display scanout. Receipt
means same-queue submitted, not physical presentation. A late receipt from
hidden/replaced/closed source is stale. Native frame ID uses producer sequence
within the exact stream generation.

Non-admitted stale/foreign permits/sequences/clock samples never tick scripts.
After admission, a terminal guard revokes all Stores, closes stream and GPU
resources on an error, cancellation, unwind, or dropped render future. Check
cancellation before host consumer and before same-queue submit; after submit
it cannot retract GPU work. Latest consumer submission is fenced on successful
source replacement or close; prior same-queue commands are ordered. Accepted
replacement retires source image and glyph caches immediately; generic frame/
effect work pools remain reusable until close, but no stale output is exposed.
No hidden GPU submissions. Device scope use is serialized by the host. Pinned
native wgpu 24.0.5 pops error scopes synchronously; all three are popped before
await, and consumer unwind balances them. Re-audit on a backend version change.

Actual Windows ROMAN RTX 5080 Vulkan test: three explicitly granted original
inline authored scripts (clock, calendar, opacity), host-granted original
package image and typed whole-frame Grade+Blur. Both visible output frames
across Moscow hidden midnight matched the separately prepared, independent CPU
reference byte-for-byte, with exactly one static image upload (80 B), four
glyph uploads (36 B), two effect targets and one blur scratch allocation.
No hidden draw or callback; old permit rejected. Wrapper submitted actual
consumer copy commands; only the test maps those buffers. Failed replacement
preserved current generation/cache; accepted replacement rejected old receipt,
retired image/glyph cache and reuploaded new source; explicit drop produced no
receipt and no sequence replay. A deliberately caught host consumer unwind
revoked source, released renderer/effect resources and closed the stream.
Physical test 1/1 and existing authored CPU regressions 4/4 passed; strict
all-target/all-feature Clippy passed. Tiny synthetic result, not production GPU
presentation, throughput, external host interop or universal WE compatibility.
For authored package image layers that need the existing actual model/material/
TEX resolver rather than manually reviewed flattened RGBA, use
`flat_assets::scripted_assets::inspect_scripted_material_package`. The same
strict script plan and CPU/direct native session then consume package-local
reviewed static effects and existing validated literal transforms. See
[material integration, remaining formats and host adoption](adoption-and-gap-review.md).