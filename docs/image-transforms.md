# Static 2D image transforms (CPU reference, optional scene-json)

The official designer [image layer](https://docs.wallpaperengine.io/en/scene/assets/image.html)
behavior uses an alignment pivot for scale and rotation; the official
[IImageLayer alignment options](https://docs.wallpaperengine.io/en/scene/scenescript/reference/class/IImageLayer.html)
and [ILayer scale/angles contract](https://docs.wallpaperengine.io/en/scene/scenescript/reference/class/ILayer.html)
describe the nine pivots, relative scale and degree rotation axes. This
original implementation uses the documented coordinate model, not another
renderer implementation or shader source.

`scene::ImagePlacement` is an optional typed addition to `Scene` without
changing the existing Manifest/Layer/ImageResource construction contract.
It describes the unrotated scaled extent, counter-clockwise quarter turn,
source sampling mode and RGB tint; layer x/y is the top-left of the rotated
rectangle. The renderer samples source pixels on demand, clips to viewport,
and does not allocate or retain a separate expanded/rotated texture for each
placement. Existing plain image and text paths remain unchanged when no
placement is supplied. Duplicate or incompatible placement ID and invalid
quarter-turn values fail before rendering. Resize keeps absolute pixel layer
coordinates; no automatic viewport rescale.

`scene_json::flat_assets::scene_transforms::import_transformed_flat_package`
lowers literal image alignment (`topleft`, `top`, `topright`, `right`,
`bottomright`, `bottom`, `bottomleft`, `left`, `center`), bottom-left authored
origin, positive X/Y scale with Z=1, and Z right angles with X/Y=0 into
that placement plus an integer top-left position. Half-pixel authored
origins are allowed when the final rectangle begins on an integer pixel.
Scaled dimensions must be exact positive integers within the existing Extent
domain, and rotated bounding positions fit coordinate limits. No guessed
fractional-position sampling, arbitrary-angle/perspective transform,
negative scale, parent transform, shader coordinates or text alignment.
Explicit normalized authored color is multiplied into RGB, preserving source
alpha before ordinary layer opacity and straight-alpha composition.

TEX sampling flag 0x01 selects nearest (pixel center); otherwise this CPU
reference uses exact rational bilinear interpolation, clamp to edge and
single final rounding per channel in display-encoded RGBA8. This does not
establish exact stock GPU shader, sRGB linear-space or sampler parity.
For combined effects, source-local baked image has the same source extent;
the transform/tint then applies to the layer, using the original texture hint.
The original strict literal/flat APIs retain their earlier acceptance rules;
this is an explicit new entry point. The rich combined user/effect/particle
entry point also opts into these same base image transforms. No dynamic
transform/animation inference or authored script execution.

Synthetic PKG tests verify nonuniform scale, nearest clipping from negative
origin, quarter rotations about fractional pivots, tint+alpha, all nine
anchors giving the same physical aligned rectangle, bilinear intermediate
pixels, and exact Surface lease. Three transformed layers share one original
8-byte decoded texture, no transformed texture allocations. Tests reject
fractional resulting geometry, unknown alignment, unsupported angle and
negative scale. These are exact independent CPU reference results with
synthetic fixtures, not a real Workshop wallpaper or FPS/GPU benchmark.