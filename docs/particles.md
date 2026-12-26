# Typed CPU particle reference

The particles module implements an original deterministic subset of an emitter,
initializers, movement, lifetime and solid-sprite renderer. Public behavior
references are [particle overview](https://docs.wallpaperengine.io/en/scene/particles/introduction.html),
[emitters](https://docs.wallpaperengine.io/en/scene/particles/component/emitter.html),
[initializers](https://docs.wallpaperengine.io/en/scene/particles/component/initializer.html),
and [operators](https://docs.wallpaperengine.io/en/scene/particles/component/operator.html).
The [community format notes](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/docs/formats/particles.md)
describe the corresponding preset structure. This module is typed Rust API,
not an authored particles/*.json parser or an exact recreation of their
simulation integrator. No stock code, textures or scripts were used.

## Behavior

ParticleProgram validates one fixed integer emissions/sec rate, fixed nonzero
lifetime, max simultaneous count, prewarm time, finite two-dimensional box
origin/spread, seeded velocity range, constant gravity, square pixel size,
RGBA color and normalized lifetime fade-in/out boundaries. Zero rate/count
means no particles. Positions and age follow the host animation playhead,
not wall-clock Date or number of rendered frames. Analytic constant-acceleration
movement is independent of frame stepping. This is the explicitly defined
reference behavior, not a promise that Wallpaper Engine's numerical movement,
random number generator or particle sort ordering are identical.

Emissions occur at n/rate (first n=1). At capacity, new emissions are rejected,
not used to prematurely evict earlier live particles. A fixed-lifetime slot is
free at age >= lifetime. Exact scaled nanosecond arithmetic divides emission
indices into cycles of ceil(lifetime * rate) events, each accepting its first
min(maxcount, cycle length) events. A sampled live interval intersects at most
two such cycles; only admitted live indices are enumerated. A large seek
does not iterate past emitted/dropped particles. Seeded independent attribute
noise is derived from each emission ID. Pause leaves the playhead unchanged;
sample cache returns the same particles without regenerating when the playhead
and live grant still match. Seek deterministically computes the new frame.

## API and resource boundaries

ParticleSampler owns a reused output Vec. The host supplies a live-count grant
per sample; count is computed and checked before allocation. No output borrow
is returned on invalid configuration, time overflow, nonfinite motion, budget
or allocation failure. Smaller grants revoke retention beyond that permitted
capacity even on a rejected sample; release() clears it. These are counts,
not allocator metadata, aggregate process memory or GPU resource limits.

The returned borrowed ParticleFrame is valid until the next mutation.

ParticlePainter overlays solid square sprites in stable emission order on
an existing exact RGBA8 scene/effect frame, clipping to viewport. Uses the same
source-over math as scene layers, with an explicit RGBA byte grant and total
visible pixel-blend work grant (including overlaps) validated before drawing.
Reusable frame storage is released on extent change or explicit release().
No GPU instancing, texture/rope/trail sprites, Euler/physics parity, child
emitters, variable lifetimes/rates, audio control, parent transforms, collision,
force operators, authors' scripts or proprietary particle JSON import in the
typed sampler itself.

## Synthetic evidence

The independent naive admission simulator tests 64 combinations of rate,
cap and lifetime across 70 sampled times; admitted IDs match exactly. Other
fixtures test exact death boundary, seed and 30/60/120-step independence,
pause/rewind, prewarm/fade, finite validation and very large seek. A solid
sprite reaches exact native Surface pixels; overlapping alpha and completely
clipped particles are also verified. Sixty repeated calls at one playhead:
one generated particle state, 59 unchanged-playhead cache hits, one painter
frame buffer growth, exact pixels; no physical FPS or GPU performance claim.

Next: expand typed emitter/operators and texture sprite rendering, authored
particle parsing with unsupported fields explicitly refused, and optional
GPU instancing after measured equality/performance gates.

## Authored single topmost point-emitter layer (optional scene-json)

`scene_json::flat_assets::scene_particles::import_particle_scene` accepts a
literal topmost particle object referencing a package-local `particles/*.json`
preset in the same immutable package. The public format notes above give
preset fields and tokens. The pinned [public descriptor schema](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/crates/scene/src/particle.rs)
confirms the `name` discriminator for component entries; only field names
were inspected, not copied implementation. The official editor docs describe
fixed min=max initial values, box emitters, movement and sprite rendering.
The supported explicit subset is intentionally much narrower than the format.

One particle object must appear last. Static literal visibility/alpha, world
2D origin, optional identity transforms, and unique object ID; no authored
instance overrides, grouping, dynamic properties or effect stacks in this
entry point. A preset contains explicit capacity, prewarm time, material and
one `boxrandom` emitter in the XY plane: zero-distance point, zero radial speed,
integer rate. Initializers: exactly one each of fixed lifetime, integer size,
8-bit tint, normalized alpha and fixed two-dimensional velocity. Optional
movement only with zero gravity and drag, or no movement for zero velocity;
optional nonoverlapping normalized lifetime alpha fade stages representable
in whole permille. One literal `sprite` renderer without overrides. Unknown
fields, other component kinds, unsupported defaults, children, multiple or
interleaved particle layers, nonidentity transforms and dynamic values are
explicit errors in this legacy entry point. This is the SDK's analytic fixed-rate
reference, not a claim about exact Wallpaper Engine simulated emission timing or RNG.

`SolidMaterialGrant` is host-reviewed semantic equivalence for a solid white
square source-over sprite with no other behavior, bound to that exact
material's package bytes. The host must review all dependencies; identity is
not a material parser or shader proof. It must not be inferred from shader
names. Nothing is executed or fetched. The existing strict flat import is
unchanged. `import_particle_scene_with_effects` combines this same topmost subset with the explicitly reviewed static image effects described in [effects](effects.md), resolving the shared base textures once. Effect stacks remain restricted to base image layers; no arbitrary mixed layer or dynamic effect behavior is claimed.

`ParticleScene` owns base Scene, reusable base and particle painters, sampler
and authoritative animation playhead from Scene.tick(). Both RGBA frame
buffers must fit the explicit combined grant; live particle count and visible
pixel blends have separate grants. Pause/seek do not alter civil time, and
material resources retain the flat-import deduplication semantics. Close
releases scene, sampler, frame and glyph storage; rendering after close fails.
Host must include retained resource/glyph/particle allocations in its overall
memory policy. Work counters are logical not GPU throughput or allocator size.

An original 6x1 synthetic PKG contains three shared literal image layers and
one authored blue point-emitter sprite. From playhead 0 to 1 to 2 seconds,
exact pixels change from untouched background to blue at x=1 then x=3;
paused wall-clock jumps retain the same frame and rewind returns to x=1.
A native Surface lease receives exact composed pixels. Repeated same playhead
sampling hits the cache, painter grows once; frame/live grants, foreign
material, invalid component parameters, wrong order and duplicate layer ID
are tested. No downloaded particle files, scripts, textures or stock material.
A combined synthetic package verifies one source texture decode, one baked grade/blur stack reused on two base layers, and exact blue particle movement above the baked background, rewind and native lease. Combined shader/font/material/effect grant limit is enforced before resource resolution.

Optional native GPU backend accepts the same deterministic topmost solid sample and shared clipping. See [native GPU proofs and limits](native-gpu.md). Authored literal ParticleScene exposes a borrowed base/sample render plan without CPU paint; textured particles, arbitrary shaders/scripts and full GPU simulation are not implied.

## Ordered authored particle group

The additive `import_particle_scene_group` path accepts a contiguous suffix
of independently configured topmost solid-sprite particle objects in manifest
order. It retains the strict single-emitter-per-preset rule described above;
legacy single-object importers still reject multiple objects. Optional
`ParticleGroupBase` supplies the existing reviewed literal image-effect and
user-property adapters for the base; particle instance properties remain
literal. Reviewed material grants are exact package-byte borrows and unique
by path; layers may share them. No stock texture or shader lookup is implied.

`ParticleGroupImportBudget` bounds layer/independent emitter count, summed
maximum possible admitted live state (cap per program is min(maxcount,
ceil(rate * lifetime))), and total JSON bytes/nodes parsed across all preset
references, charging repeated references rather than hiding repeated work.
The shared per-frame live count is preflighted across every emitter before
reserve or per-particle generation. A single reusable output Vec preserves
authored layer order and local emission-ID order. Public group IDs are
local_id * fixed_group_size + zero_based_ordinal (checked); RNG always uses
the original local ID and seed. Identity is stable for that exact group
ordering and not a persistent cross-scene key. Identical preset and seed
may produce identical noise; there is no silent per-layer reseeding. This
is an independently defined deterministic reference, not Wallpaper Engine's
exact capacity/RNG policy. The old one-emitter constructor retains its local
IDs and uses the same preflight and append operation. The group sampler
performs two bounded passes over emitter windows, no history catch-up or
per-emitter output buffers. Any failed generation clears its incomplete sample;
a reduced live grant drops oversized retained capacity even if the sample
cannot fit. The frame live budget excludes program metadata; the immutable
program count is separately capped by the group emitter grant.

`ParticleScene.set_visible` pauses one shared playhead on hide and rejects
hidden ticks, CPU paint and native plan access. Reveal resumes only if it
was running before hide, without hidden elapsed-time catch-up; host still
owns compositor leases. Explicit pause/seek remains possible while visible.
Close revokes access and releases sample and frame storage. The existing
native GPU overlay consumes the exact same ordered sample, with independent
aggregate live, pixel work, layer and GPU byte budgets; no CPU readback
is needed for rendering (tests alone read back to verify exact output).

An original synthetic package includes two overlapping independently
colored/moving solid sprites plus a hidden third layer reusing the first
preset. The fixed hand oracle verifies exact source-over ordering at two
playheads, hide/reveal, explicit pause, rewind, current budget reductions,
foreign/duplicate/missing grants, duplicate IDs and invalid order. One base
texture is decoded once; the GPU witness uses one static 8-byte upload. No
new data or renderer dependencies are introduced. The actual user-selected
scene with seven particle objects still has unsupported sphere emitters,
variable operators/renderers, child/instance overrides, stock materials and
nonidentity transforms; metadata inspection is not scene rendering.


## Static textured particles and nondegenerate XY emitters

The additive `import_textured_particle_scene_group` path requires
`TexturedMaterialGrant` for each texture-backed particle material. The grant
binds the exact reviewed material bytes, explicit shader semantic review, and
the exact same-package TEX path and byte slice. The single pass must be
explicitly translucent, depth test/write disabled, no cull, no nonempty combo
or constant override, with one canonical texture reference. The host must
independently review the declared shader behavior and its dependencies as
screen-aligned square texture multiplied by particle RGBA, source-over.
Neither material token nor filename authorizes stock lookup or execution.
The original solid review path remains available in the same ordered group.
Both material and TEX are charged against the combined grant count.

The original static TEX decoder validates actual bytes. Resources use the
same immutable scene map, exact canonical texture path deduplication and
sampling flag policy as base images; shared base/sprite image IDs use one
CPU decode and one native upload. Additional particle textures count toward
the existing material/texture/JSON/RGBA budgets. A material used in different
base and particle review roles may be parsed and charged again; repeat
particle-layer references reuse the particle material resolution. No stock
or external asset fetching. Animated sheets, unsupported material passes,
lighting, cutout, refraction, additive modes and custom shaders are rejected.

The new opaque `ParticleSpriteFrame` borrows the exact same SceneIdentity
and immutable per-emitter texture mapping, as well as the current sample.
Its public item iterator exposes read-only particle/texture values. The
legacy solid `render_plan` refuses textured scenes; the additive
`render_sprite_plan` returns the base plus sprite frame, which
`NativeRenderer.render_with_particle_sprites` (or its explicit text variant)
validates belongs to that base. CPU and native use source pixel-center
sampling of the full unrotated square, including clipping offsets, with
nearest or linear filtering and exact integer texture RGB tint and alpha
multiplication once. Native reuses the already existing integer image
compute pipeline and the owner-scoped immutable texture cache, not a CPU
frame upload or a new shader. All overlapping sprite work is charged to
the aggregate frame caps, including texture alpha-zero visited pixels.
Oversized geometry not representable by the CPU Extent or GPU sampling
arithmetic is refused; source ownership, hidden state and stale resources
remain checked as before.

The [official emitter documentation](https://docs.wallpaperengine.io/en/scene/particles/component/emitter.html)
describes the box dimensions and sphere radius, and the pinned
[public descriptor fixture](https://github.com/aliumutidiz/frame-rust/blob/f2ddd42d200d60a9e3ce2eda7160db099b7824b3/crates/scene/src/particle.rs#L1254-L1269)
confirms scalar sphere radius field names. For the extended API only, zero
box minimum, finite nonnegative XY box maximum and zero Z are admitted.
Sphere requires explicit zero sign/cone, scalar finite min/max radius,
directions 1 1 0, and zero radial speed. The SDK's original uniform-area
2D annulus uses an analytic seeded radius/angle; the fixed-lifetime emitter
and motion remain analytic, independent of frame stepping. This is not a
claim that Wallpaper Engine's numerical RNG or sphere distribution is the
same. The official editor's [albedo texture material](https://docs.wallpaperengine.io/en/scene/particles/component/general.html#albedo-texture)
and [sprite renderer](https://docs.wallpaperengine.io/en/scene/particles/component/renderer.html)
describe relevant behavior, not a shader implementation.

A self-authored PKG with rectangular textures includes one solid layer
followed by a linear-filtered sprite whose texture is shared with the base
and a nearest-filtered partially transparent distinct sprite. Five exact
6x1 CPU/GPU hand-oracle frames include clipped negative coordinates, opacity,
tint, transparent edge, mixed order, pause/hide/reveal, rewind and owner/grant
refusal. Physical test on NVIDIA RTX 5080 via Vulkan: two texture uploads
total 16 bytes, 12 particle dispatches, 17 particle pixel visits, no hidden
draw. Two further CPU/native exact frames after an owner change use
nondegenerate box and annulus with deterministic seek, and previous texture
residency is retired. No FPS or physical memory claim. The actual user scene
remains metadata-only because its stock particle materials, child/rope,
nonidentity transforms, instance overrides, variable operators and custom
effect passes have not been independently implemented or granted.


## Analytic variable profile with non-binding maximum count

The additive `import_profiled_particle_scene_group` and typed
`ParticleProgram.with_variation` admit independent initial random lifetime,
size, RGB primary/secondary, alpha and ordinary XY velocity endpoints,
constant XY gravity (zero drag), and explicit normalized lifetime size and
color curves, while preserving all earlier fixed point/geometry entries.
The [official initializer](https://docs.wallpaperengine.io/en/scene/particles/component/initializer.html)
and [operator](https://docs.wallpaperengine.io/en/scene/particles/component/operator.html)
documentation confirms these behaviors. Only literal known parameters,
optional unique numeric component IDs and exponent=1 are admitted;
all coordinate, curve, lifetime/size ranges, motion and source/texture
grants remain finite and bounded. Unsupported defaults/active fields
are errors, not guessed. Arbitrary rotation, child/rope, turbulence,
force/drag, animated texture, 3D and cap-binding variable life remain
separate future work.

The original fixed-rate emitter's maximum possible simultaneously live
candidate count is ceil(rate * max_lifetime_ns / 1e9). For differing
minimum/maximum lifetime, reject configurations whose capacity is less
than that bound, because the admission or rejection of an earlier event
would otherwise change later history. When capacity is non-binding, the
existing maximum-lifetime window includes all potentially live events,
including prewarm. At most that bounded window is considered; no history
replay or simulation catch-up. The SDK's original 53-bit seeded lane 4
selects a lifetime by exact scaled integer nanoseconds in [min,max) (equal
endpoints are fixed); exact age >= sampled lifetime retires the event.
A quotient/remainder calculation avoids u128 overflow even with large
duration values. Lifetime fractions for alpha fade and curves are relative
to the actual sampled life, not the maximum. Equal lifetime endpoints
retain the historical fixed-capacity admission cycle.

Separate original RNG lanes select continuous size between endpoints,
rounded to integer pixels after applying its relative lifetime scale;
a zero rounded size remains a live state but invisible (alpha zero
and one-pixel sentinel). One RGB interpolation weight goes from the
primary to the secondary endpoint, including reversed channel order;
a separate alpha weight retains independent brightness/opacity variation.
Color curve multiplies the initial RGB by its normalized tint; alpha fade
multiplies interpolated alpha, whose authored endpoints include the layer
alpha. Size/color curves are constant outside the explicit start/end time
interval, linearly interpolated inside it, and equal times define a step.
No WE-exact RNG/distribution/continuous raster parity is claimed.

The configured group bound and per-sample `live_particles` grant are
conservative maximum-lifetime candidate allowances for variable profiles,
not just surviving live count: preflight all candidate windows before
allocating or scanning, retain at most that candidate capacity, and
refuse a tighter budget even if the last computed survivors would fit.
`completed_candidate_events` separately accounts conservative candidate
work in successful uncached samples; generated_particles counts actual
survivors. Same-playhead cached results add no candidate work. CPU and
native consume the exact same sampled state, not independent animation.

Synthetic exact expiry oracle: first event at 200ms, seeded lifetime
200567906ns, present one nanosecond before expiration and absent exactly
at 400567906ns; separate one-nanosecond lifetime/prewarm case, fixed-lifetime
equivalence, reversed RGB, curves/range validation, huge seek and FPS
independence. A separate original mixed textured scene uses variable
lifetime/size/color/alpha/velocity and size/color curves. Nine visible
CPU/GPU exact RGBA frames on the physical Vulkan RTX 5080 include
pause/hidden/reveal and rewind; 22 candidates generated 20 survivors,
14 sprite dispatches and 20 pixel visits, two immutable texture uploads
total 16 bytes, no hidden draws or candidate regeneration for native
plan access. Current candidate budget refusal and cleanup verified.
This is logic/work-counter evidence, not a physical FPS claim.

