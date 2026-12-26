// Original explicit UNORM native texture mip blit, exact integer source-over
// after quantizing GPU-defined hardware-decoded texels to RGBA8.
struct Params {
    canvas_w: u32, canvas_h: u32, left: u32, top: u32,
    width: u32, height: u32, local_x: u32, local_y: u32,
    mip: u32, opacity: u32, _pad0: u32, _pad1: u32,
}
@group(0) @binding(0) var<storage, read_write> canvas: array<u32>;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var<uniform> p: Params;
fn unpack(v: u32) -> vec4<u32> { return vec4<u32>(v & 255u,(v >> 8u)&255u,(v >> 16u)&255u,v >> 24u); }
fn pack(v: vec4<u32>) -> u32 { return v.r | (v.g << 8u) | (v.b << 16u) | (v.a << 24u); }
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.width || id.y >= p.height { return; }
    let decoded=textureLoad(source,vec2<i32>(i32(p.local_x+id.x),i32(p.local_y+id.y)),i32(p.mip));
    var s=vec4<u32>(round(clamp(decoded,vec4<f32>(0.0),vec4<f32>(1.0))*255.0));
    s.a=(s.a*p.opacity+127u)/255u;
    if s.a==0u {return;}
    let i=(p.top+id.y)*p.canvas_w+p.left+id.x;
    let d=unpack(canvas[i]);let total=s.a*255u+d.a*(255u-s.a);
    let rgb=(s.rgb*s.a*255u+d.rgb*d.a*(255u-s.a)+vec3<u32>(total/2u))/total;
    canvas[i]=pack(vec4<u32>(rgb,(total+127u)/255u));
}