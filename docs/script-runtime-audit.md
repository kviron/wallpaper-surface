# SceneScript runtime admission audit (2026-12-26)

This is a dependency and capability decision, not a JS interpreter or a claim
of executing author SceneScript. The existing [typed runtime protocol](runtime-protocol.md)
remains cooperative trusted Rust adapter code. No JavaScript engine was installed,
fetched, compiled, or executed. No stock/user script was opened or evaluated.

## Why a normal WebView/eval is not the answer

The official [SceneScript reference](https://docs.wallpaperengine.io/en/scene/scenescript/reference.html)
describes ECMAScript in a non-browser environment: no DOM, window, fetch or
global browser timers. Global scene/layer access and exported callback events
are specialized host interfaces. The [engine interface](https://docs.wallpaperengine.io/en/scene/scenescript/reference/class/IEngine.html)
documents separate runtime, frame delta, day time, engine timers, property
change events and other capabilities. A compatible runtime must implement
these deliberately, rather than expose unrestricted web/OS APIs. The existing
SDK runtime already models deterministic civil snapshots, active-time timers,
property deltas, scoped patches, pause/seek and revocation. Full vector types,
imports, layer graph mutation/media/audio/input APIs and precise callback
semantics still require separate compatibility tests.

## Candidates and current blockers

| Candidate | Verified evidence and limitations | Decision |
| --- | --- | --- |
| rquickjs 0.15.0 / QuickJS-NG | [Versioned Rust API](https://docs.rs/rquickjs/0.15.0/rquickjs/struct.Runtime.html) provides heap, stack and interrupt callback controls; [Context](https://docs.rs/rquickjs/0.15.0/rquickjs/struct.Context.html) can select intrinsics. [Project README](https://github.com/DelSkayn/rquickjs) says binding is MIT and uses QuickJS-NG; [QuickJS-NG license](https://github.com/quickjs-ng/quickjs/blob/master/LICENSE) is MIT. `rust-alloc`/custom allocator makes normal heap limit ineffective. No dynamic-native module feature, no broad filesystem/module resolvers. Interrupt is cooperative engine polling, not an absolute OS deadline. Native C/FFI and vulnerabilities remain even when ECMAScript host APIs are restricted. | Preferred JS-engine candidate after exact release artifact/checksum/vendor engine revision/feature/build/license/security review. Do not equate embedded C context with a security sandbox. |
| Boa 0.22.0 | [Official upstream](https://github.com/boa-dev/boa) MIT/Unlicense, experimental Rust engine; [RuntimeLimits](https://docs.rs/boa_engine/0.22.0/boa_engine/vm/struct.RuntimeLimits.html) exposes loop/recursion/stack controls. This does not demonstrate a global heap and wall-time preemption guarantee. [Context](https://docs.rs/boa_engine/0.22.0/boa_engine/context/struct.Context.html) separates evaluation and queued jobs. | Alternative, especially inside a separately resource-bounded WASM/process guest. Do not claim Rust memory safety alone provides capability isolation or bounded execution. |
| Wasmtime guest boundary | [Security](https://docs.wasmtime.dev/security.html), [fuel/epoch interruption](https://docs.wasmtime.dev/examples-interrupting-wasm.html), [resource limits](https://docs.rs/wasmtime/latest/wasmtime/trait.ResourceLimiter.html), [Apache-2.0 LLVM exception license](https://github.com/bytecodealliance/wasmtime/blob/main/LICENSE). Fuel bounds deterministic guest work, epoch deadlines supplement wall time, linear-memory/table limits must be set explicitly; not all host allocations are covered by ResourceLimiter. | Preferred defense-in-depth boundary for an independently built/pinned JS guest with no WASI and no ambient imports. Must separately vet exact supported Wasmtime release, dependency closure and platform availability. |

On the selected Windows development machine, local Cargo registry source
inventory contains Wasmtime 49.0.7/50.0.4/51.0.1 and related crates, but no
rquickjs, QuickJS, Boa or vetted JS-WASM guest. Installed Rust targets are
Windows MSVC and Linux GNU only; no WASM target/toolchain is installed. No
network acquisition was attempted. Versioned docs establish API candidates,
not an exact audited build: rquickjs release/tarball checksum, bundled engine
commit and dependency security/feature proof remain unresolved. Do not force
an unavailable or yanked dependency. Upstream [QuickJS-NG release notes](https://github.com/quickjs-ng/quickjs/releases)
include memory-safety fixes, reinforcing the need for release and containment
review rather than declaring a mature embedded interpreter safe by name.

## Proposed eventual adapter contract (no implementation claim)

- Source is exact host-authorized immutable UTF-8 bytes/storage identity per
  scene and binding grant, not a URL/path or a request to read user files.
  Bound source/module count, byte length, result size, property/callback count.
  Start with single ESM module and supported exports; later allowlisted in-memory
  built-in modules only. No native dynamic modules, ambient resolver, HTTP,
  file IO, process, clipboard, system environment, device, account or browser objects.
- One runtime per scene/source session, no shared JS objects between wallpapers.
  Initialize supported module once; `init`, initial property event, timers and
  `update` via existing typed event sequence. Freeze snapshot/proxy data,
  deterministic civil clock and active running time; no arbitrary Date/system
  time/randomness/Intl semantics until explicitly modeled. Do not pump unlimited
  jobs or let an author loop bypass host callback/output quotas.
- Before each admitted callback, set finite guest heap/stack/fuel, wall deadline
  (monotonic host watchdog) and remaining frame budget. Guest/WASM import list
  allowlist must be verified; no WASI linker or preopens, no raw guest pointer
  access beyond validated memory ranges. Restrict host callbacks to immediate
  typed data; bound marshaling and output before decoding. WASM resource caps
  plus JS heap limit are complementary, not total host memory guarantees.
  Native fallback, if ever selected, must run in a separately isolated process
  with platform-enforced network/filesystem/child/CPU/memory policy, kill/reap
  deadline and no inherited credentials or handles; a thread alone cannot safely
  terminate stalled/unsafe native code. No such worker implemented here.
- Successful guest return converts only validated typed actions into the existing
  RuntimeSession; all callbacks succeed before final patch commit. On timeout,
  trap, out-of-memory, malformed/late response or source revoke, discard all
  staged writes, retire worker generation, revoke grant, recreate explicitly.
  A different script/session cannot apply stale patch/result or mutate another
  source. Faults never silently run in an unbounded fallback engine.
- Acceptance gates: actual self-authored finite clock/property script and
  exact scene pixels; deterministic timer ordering and pause; infinite loop,
  recursion, large allocation, oversized return, promise-job storm, denied
  ambient API/module and stale output tests; bounded failure and recovery.
  Verify Windows, Linux, macOS distribution and security before author scripts.

## Real fixture availability

Current SDK tracked fixtures are self-authored; compatibility/performance docs
name experimental synthetic examples only. Read-only inspection of exact
Sombra `docs/WALLPAPERS.md` found generic local Steam workshop import guidance
and no named, non-sensitive test package path or right-cleared fixture. No
Workshop directory was scanned, no protected assets fetched, and private probe
screenshots were not read. A later real fixture gate must start from a specific
host-authorized local package and documented expected scene behavior, without
automatically running author code or copying stock shaders/media.

## Development decision

Continue independent authored scene/asset coverage through existing reviewed
static decoders rather than speculate about a JS runtime we cannot build or
vet offline. The typed runtime protocol remains a valuable host boundary,
but user-visible SceneScript compatibility is explicitly still missing.
### Isolated SceneScript follow-up
A separate experimental opt-in implementation now exists in the SDK. It uses
a custom zero-import QuickJS-NG v0.19.0 Wasm, not the rejected stock WASI
reactor or older npm wrapper. See [SceneScript](scene-script.md) for precise
subset, pinned provenance, runtime limits and validation. No production host
activation or complete WE API claim.

Engine v2 uses the same reviewed isolated dependency architecture and a new
exact-hashed original zero-import guest with injected callback-only time
properties and scheduler-bound cancelable callback timers. Both the raw guest
ABI and Rust host command decoder are independently reviewed. The host should
prewarm the immutable trusted backend and prepare script sessions off the
render/UI thread. This is not a full built-in WE API, author package loader, or
platform integration claim.
A separate authored inline Text/Opacity package binding now connects the strict
manifest parser to multiple independently scoped guest Stores and one atomic
SceneSession scheduler. Full grant review is required before any authored
source evaluation. The guest binary and no-import ABI remain v2 unchanged.
The local real authorized package and installed host integration remain open
acceptance gates; see [SceneScript](scene-script.md).