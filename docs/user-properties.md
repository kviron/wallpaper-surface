# Literal user-property scene bindings (optional scene-json)

In addition to the SDK's own typed clock/timeline bindings, the optional
`scene_json::flat_assets::user_properties::import_user_scene` supports a strict
literal authored `{ "user": key, "value": fallback }` wrapper for a layer's
text, normalized alpha or visibility. See the [official user property overview](https://docs.wallpaperengine.io/en/scene/userproperties/overview.html),
[slider](https://docs.wallpaperengine.io/en/scene/userproperties/slider.html),
[text input](https://docs.wallpaperengine.io/en/scene/userproperties/text.html)
and [public JSON structure notes](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/docs/formats/scene-json.md).
This adapter uses those structural facts and independently implements the SDK
property domain, not the original application. In particular a setting's UI
or persisted project metadata is not interpreted here.

Each authored key requires an explicit host grant matching text (UTF-8 byte
limit), normalized opacity slider (finite min/max within 0..1), or visibility
checkbox. The literal fallback is validated against that same grant and
remains until host supplies a value. A single key may control multiple layers.
A checkbox maps its own layer to zero opacity when off and the literal authored
alpha when on; dynamic alpha and visibility on the same layer cannot compete.
A statically hidden layer cannot be revealed through the alpha wrapper. A
separate clock or timeline can own a disjoint property, but conflicting
SceneDynamics bindings cannot acquire this adapter's grant. Unknown fields,
SceneScript/animation wrappers, property paths, links/commands and other
unsupported categories remain errors. Only literal values are handed to the
host glyph rasterizer, never code. The old literal import remains strict.

`UserScene` owns a Scene and a scoped exclusive PatchGrant. It gives the host
read-only scene access for rendering, with explicit tick/close and synchronous
`update` of typed values. Every submitted key/type/range and unique key, total
expanded target count and UTF-8 bytes including fanout are prevalidated;
no patch reaches the Scene if a later update fails validation. The same Scene
validates scope/ownership before application. The budget counts logical
expanded payload, not allocator overhead or the duplicate Scene string
storage. Closing revokes authority and releases Scene state. Unknown keys and
writes to closed owner fail; no global property registry or old source token.
Property events are independent of pause: a user can explicitly update while
playhead is paused. No author script, network, OS action, project UI, automatic
persistence or project.json property definition parser is implemented.

A self-authored package proves one shared base texture decoded once, a text
key controlling two text layers, slider affecting one image and checkbox
restoring the other layer's authored half alpha. Exact composed pixel arrays
are verified before/after a single batched update, after rejected mixed batch,
while paused and through native Surface lease. Separate tests deny foreign
key, incorrect kinds/range, text fanout budget, duplicates, inappropriate
scripts, both alpha and visibility bindings, statically hidden alpha and
already-owned timeline properties. No real wallpaper or author script was
executed. The combined `import_particle_scene_with_effects_and_properties` entry point
accepts these same base layer controls together with reviewed static image effects
and one topmost particle layer. All five grant classes are counted before resource
resolution; the single scoped property controller attaches only to the base scene.
A synthetic package proves exact baked pixels, one source decode, particle movement,
atomic user updates while paused, rewind, and native Surface lease. Arbitrary
mixed authored scenes remain unsupported. Host integration, project property schema and property
ranges/modes beyond this subset remain future work.