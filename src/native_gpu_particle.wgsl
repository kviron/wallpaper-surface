// Original ordered solid sprite compute. No image, texture upload or particle shader asset.
struct ParticleParams {
    canvas_w: u32, canvas_h: u32, left: u32, top: u32,
    width: u32, height: u32, _pad0: u32, _pad1: u32,
    color: vec4<u32>,
}
@group(0) @binding(0) var<storage, read_write> canvas: array<u32>;
@group(0) @binding(1) var<uniform> p: ParticleParams;
fn unpack(v: u32) -> vec4<u32> { return vec4<u32>(v & 255u,(v >> 8u)&255u,(v >> 16u)&255u,v >> 24u); }
fn pack(v: vec4<u32>) -> u32 { return v.r | (v.g << 8u) | (v.b << 16u) | (v.a << 24u); }
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.width || id.y >= p.height || p.color.a == 0u { return; }
    let i = (p.top + id.y) * p.canvas_w + p.left + id.x;
    let s = p.color;
    // Opaque full-coverage backdrop/solid writes replace every target pixel.
    if s.a == 255u { canvas[i] = pack(s); return; }
    let d = unpack(canvas[i]);
    let total = s.a*255u+d.a*(255u-s.a);
    let rgb = (s.rgb*s.a*255u+d.rgb*d.a*(255u-s.a)+vec3<u32>(total/2u))/total;
    canvas[i] = pack(vec4<u32>(rgb,(total+127u)/255u));
}