# Optional host-granted outline text

`font-raster` supplies a real additive `font::FontRasterizer` implementing
existing `scene::TextRasterizer`. No OS font scanning, path/name resolution,
network, bundled font, author script or GUI. Host explicitly grants trusted,
rights-cleared exact font bytes with `set_font(id, Vec<u8>)`; a malformed or
over-budget replacement leaves previous bytes and revision intact. This is
not a malicious font sandbox. `remove_font` revokes the exact ID.

This simple layout uses first face of a provided supported TrueType/CFF outline
font; `size_px` maps to ascent-minus-descent nominal pixel height, simple
left-to-right horizontal advance, basic printable ASCII and Cyrillic letters.
The mask includes the nominal line box and ink overhang; missing glyphs,
unsupported scripts/line breaks, invalid metrics and over-budget runs error.
There is no kerning, complex shaping, bidi, multi-line wrapping, font fallback,
variable axes or color/bitmap glyph handling; do not claim exact WE typography.
Spaces/empty ink yield no mask. Outline coverage is antialiased; overlap uses
simple source-over mask composition. The font processor does not execute font
hint programs or author scripts.

Host grants font count/bytes, glyph count, size, width/height and logical mask +
peak raster grid work bytes. Exact retained bytes are boxed; glyph grid includes
four additional f32 values required by the pinned rasterizer. Layout metadata
is bounded by glyph count; parser/outline internal work and allocator overhead
are not a hostile-input resource sandbox. No implicit hard cap beyond f32
integer-coordinate representability and caller grants. Font revision tokens
are unique for each successful registration/removal across live built-in
rasterizer instances in-process; pass `revision()` to `ScenePainter` or
`NativeRenderer` for exact stale-cache prevention. Custom host rasterizers still
own their own revision contract.

The cached `ttf-parser = 0.25.1` (MIT OR Apache-2.0) and
`ab_glyph_rasterizer = 0.1.10` (Apache-2.0) are optional and independently
licensed. The higher-level ab_glyph wrapper was not admitted because its only
cached `owned_ttf_parser` version was yanked; no yanked dependency was forced or
fetched. The bridge/layout is our own. Default build remains dependency-free.
The tiny test fixture constructs original generic seven-segment digit/colon
outlines as a minimal TrueType file based on the public [OpenType spec](https://learn.microsoft.com/en-us/typography/opentype/spec/otff),
[glyf](https://learn.microsoft.com/en-us/typography/opentype/spec/glyf), and
[cmap](https://learn.microsoft.com/en-us/typography/opentype/spec/cmap) structures.
It is not a distributed/installed font or borrowed font asset.

Evidence: two CPU tests verify actual parsed outline glyphs including exact
coverage 255/153/0, 112x20 changing clock mask, font grants, failure replacement,
same painter/scene switching independent rasterizers with the same ID and back.
A real RTX5080 Vulkan test compared five 112x40 clock frames byte-for-byte to
CPU, two text layers sharing masks; fixed time, replaced font, then switched to
another rasterizer instance. Four rasterizations/uploads, six hits, 8960 R8
bytes total, three evictions, one retained 2240-byte mask; no image upload.
This proves real parser/rasterizer integration using an original synthetic font,
not installed-font quality, complete international typography, author script
support, actual Sombra/Minerva widgets, FPS or production host integration.