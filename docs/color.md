# Image grading (reference API)

The engine, not the matte chat shell, owns the content's image presentation.
An embedder supplies controls to `ImageGrade::new(brightness, contrast, saturation)`
then calls `apply_rgba8(&mut pixels)` on its generated RGBA8 frame, at most
once before publishing. The browser Canvas presenter copies the already-graded
pixels: it does not apply additional CSS opacity, filters or a second dimmer.

All inputs use integer thousandths. Brightness is a display-referred mix toward
black (-1000) or white (+1000); 0 leaves brightness unchanged. Contrast and
saturation are nonnegative gains with 1000 = identity and 0 = neutralised.
More than 1000 intensifies the respective effect. The reference uses straight-alpha,
8-bit display-encoded RGB; it is an artistic adjustment, **not** physical exposure,
HDR tone mapping or an ICC color-management system.

Order: integer luma `floor((54 R + 183 G + 19 B + 128) / 256)`, interpolate
RGB away from/toward that luma by saturation, contrast about 127.5, mix toward
black/white by brightness. Quantize once at the output (half-up, clipped to
0..255). Alpha is never transformed, including for fully transparent pixels.
Defaults are byte-for-byte identity. Length/brightness errors do not partially
apply grading.

The host owns the matte backdrop, glass pigment/tint, frosted chrome and blur
of its controls. An embedding's temporary CSS dimmer for unprocessed static
images must be disabled when using a graded engine surface. The two paths are
alternatives, not stacked passes.
