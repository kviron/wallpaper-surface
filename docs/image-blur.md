# Reference image blur

`blur_rgba(source, extent, radius)` returns a new tightly packed straight-alpha
RGBA8 image. `blur_rgba_into(source, extent, radius, destination)` writes into an
existing exact-size output buffer. Radius is an unsigned pixel count in the
original image's coordinate space. This is separate from effects such as
matte window chrome or CSS backdrop blur; it does not operate on a screen
capture, renderer surface, UI, or desktop. The caller decides when to compose
or scale the result.

The kernel is the square of side `2*radius+1` centered on each pixel.
Samples beyond the image are omitted and the remaining weight is normalized
(there is no wrapping, mirroring, or repeated edge pixel). The RGB sum is
weighted by input alpha and divided by total alpha; output alpha is the average
over all included samples. Computation is deterministic integer arithmetic on
display-referred byte values, not linear-light color management. Rounding is
nearest, ties upward; zero output alpha has zero RGB. Radius zero is always a
byte-for-byte identity, including hidden RGB in fully transparent source pixels.

Two rolling passes compute the exact separable square sums without intermediate
rounding. Each row enters the vertical sum once and leaves at most once. Work is
O(width*height) irrespective of radius, with O(width) temporary workspace
(64 bytes per column) beyond the source/output. Horizontal accumulators are u64;
vertical accumulators are u128, sufficient for all positive u32 dimensions.
Large radii naturally cover the whole image. Extent construction checks size;
functions check both supplied byte lengths before writing and reserve fallible
workspace with no additional product limit. The allocating variant also checks
allocation of the output. This is a CPU reference, not a claim of GPU acceleration,
Gaussian filtering, or a particular real-time frame rate.

The browser WebGL2 adapter additionally implements these exact source-byte
semantics with its existing RGBA8 upload and an adaptive integer direct or
prefix-sum pipeline. Its optional complete display control `blurRadius` is
source-physical u32 texels, not a CSS pixel or output-size kernel. See
[the browser adapter](../packages/browser-webgl/README.md#source-space-blur)
for resource and lifecycle details. The portable Rust routine remains the
reference and is not changed by the browser path.
