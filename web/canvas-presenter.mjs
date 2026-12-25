/** A reference WebView/browser presenter for RGBA8 from one trusted source.
 * No global listener, transport, permission, fetch, storage or animation loop.
 * Call synchronously on the canvas owning thread. IDs are decimal u64 strings.
 */
const maxU64 = 18446744073709551615n;
const counter = value => {
  if (typeof value !== "string" || value.length > 20 || !/^[1-9][0-9]*$/.test(value)) return null;
  const n = BigInt(value);
  return n <= maxU64 ? n : null;
};
function byteLength(width, height) {
  if (!Number.isInteger(width) || !Number.isInteger(height) ||
      width < 1 || height < 1 || width > 0xffffffff || height > 0xffffffff) return null;
  const n = width * height * 4;
  return Number.isSafeInteger(n) ? n : null;
}

export function createCanvasPresenter(canvas) {
  if (!canvas || typeof canvas.getContext !== "function") throw new TypeError("Expected a canvas");
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("2D canvas unavailable");
  let binding = null, lastGeneration = 0n, lastSequence = 0n, closed = false;
  return Object.freeze({
    /** Return the new generation's unforgeable local object. Native handles
     * must be checked by the bridge first; strings supplied by a frame cannot
     * authorize a change of window or generation. */
    configure(generation, width, height) {
      if (closed) throw new Error("Presenter closed");
      const g = counter(generation), bytes = byteLength(width, height);
      if (g === null || g <= lastGeneration || bytes === null) throw new RangeError("Invalid surface generation or extent");
      binding = null; // No old frames can paint after resize begins, even if it fails.
      lastGeneration = g;
      canvas.width = width; canvas.height = height;
      if (canvas.width !== width || canvas.height !== height) throw new RangeError("Canvas rejected the extent");
      binding = Object.freeze({generation,width,height,bytes});
      return binding;
    },
    /** 'presented' means copied into the 2D context, not displayed on screen.
     * Always release the caller's native lease, also for stale/invalid/error. */
    paint(permit, sequence, rgba) {
      if (closed || binding === null || permit !== binding) return "stale";
      const seq = counter(sequence);
      if (seq === null) return "invalid";
      if (seq <= lastSequence) return "stale";
      if (!(rgba instanceof Uint8ClampedArray) || rgba.byteLength !== binding.bytes) return "invalid";
      try {
        const lost = () => typeof ctx.isContextLost === "function" && ctx.isContextLost();
        if (canvas.width !== binding.width || canvas.height !== binding.height || lost()) return "unavailable";
        ctx.putImageData(new ImageData(rgba, binding.width, binding.height),0,0);
        // A lost context can make a canvas operation a silent no-op.
        if (lost()) return "unavailable";
      } catch {
        return "unavailable";
      }
      lastSequence = seq;
      return "presented";
    },
    close() {
      if (!closed) {
        closed = true; binding = null;
        // Canvas lifetime belongs to the embedder; remove any frame left behind.
        try { ctx.clearRect(0,0,canvas.width,canvas.height); } catch { /* Already terminal; embedder owns disposal. */ }
      }
    },
  });
}
