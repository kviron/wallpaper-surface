struct Params {
    canvas_w: u32, canvas_h: u32, left: u32, top: u32,
    width: u32, height: u32, local_x: u32, local_y: u32,
    src_x: u32, src_y: u32, src_w: u32, src_h: u32,
    scaled_w: u32, scaled_h: u32, turn: u32, sampling: u32,
    tint_r: u32, tint_g: u32, tint_b: u32, opacity: u32,
    kind: u32, color_alpha: u32, _pad0: u32, _pad1: u32,
}
@group(0) @binding(0) var<storage, read_write> canvas: array<u32>;
@group(0) @binding(1) var source: texture_2d<u32>;
@group(0) @binding(2) var<uniform> p: Params;
fn unpack(v: u32) -> vec4<u32> { return vec4<u32>(v & 255u,(v >> 8u)&255u,(v >> 16u)&255u,v >> 24u); }
fn pack(v: vec4<u32>) -> u32 { return v.r | (v.g << 8u) | (v.b << 16u) | (v.a << 24u); }
fn at(x: u32,y: u32) -> vec4<u32> {return textureLoad(source,vec2<i32>(i32(p.src_x+x),i32(p.src_y+y)),0);}
// u32×u8 -> exact 64-bit pair via 16-bit limbs. Host proves weights fit u32.
fn mul8(w:u32,v:u32) -> vec2<u32> {
 let a=(w&65535u)*v; let b=(w>>16u)*v;
 let lo=a+(b<<16u);return vec2<u32>(lo,(b>>16u)+select(0u,1u,lo<a));
}
fn add64(a:vec2<u32>,b:vec2<u32>)->vec2<u32>{let lo=a.x+b.x;return vec2<u32>(lo,a.y+b.y+select(0u,1u,lo<a.x));}
fn less64(a:vec2<u32>,b:vec2<u32>)->bool{return a.y<b.y||(a.y==b.y&&a.x<b.x);}
fn rounded(v:vec2<u32>,den:u32)->u32 {
 let n=add64(v,vec2<u32>(den/2u,0u));var low=0u;var high=256u;
 for(var i=0u;i<8u;i++){let middle=(low+high)/2u;if less64(n,mul8(den,middle)){high=middle;}else{low=middle;}}
 return min(low,255u);
}
// axis = clamped low/high, numerator remainder, denominator. Nonnegative
// arithmetic covers left-edge half texel separately; no signed overflow.
fn axis(i:u32,s:u32,d:u32)->vec4<u32>{
 let den=2u*d;let raw=(2u*i+1u)*s;
 if raw<d{return vec4<u32>(0u,0u,raw+d,den);}
 let v=raw-d;let low=v/den;return vec4<u32>(min(low,s-1u),min(low+1u,s-1u),v%den,den);
}
fn linear(x:u32,y:u32)->vec4<u32>{
 let ax=axis(x,p.src_w,p.scaled_w);let ay=axis(y,p.src_h,p.scaled_h);
 let w=vec4<u32>((ax.w-ax.z)*(ay.w-ay.z),ax.z*(ay.w-ay.z),(ax.w-ax.z)*ay.z,ax.z*ay.z);
 let a=at(ax.x,ay.x);let b=at(ax.y,ay.x);let c=at(ax.x,ay.y);let d=at(ax.y,ay.y);let den=ax.w*ay.w;
 var out:vec4<u32>;
 for(var ch=0u;ch<4u;ch++){
  let sum=add64(add64(mul8(w.x,a[ch]),mul8(w.y,b[ch])),add64(mul8(w.z,c[ch]),mul8(w.w,d[ch])));
  out[ch]=rounded(sum,den);
 }
 return out;
}
fn sample_color(x:u32,y:u32)->vec4<u32>{
 if p.src_w==p.scaled_w&&p.src_h==p.scaled_h{return at(x,y);}
 if p.sampling==1u{return linear(x,y);}
 return at((2u*x+1u)*p.src_w/(2u*p.scaled_w),(2u*y+1u)*p.src_h/(2u*p.scaled_h));
}
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.width||id.y>=p.height{return;}
 let px=id.x+p.local_x;let py=id.y+p.local_y;
 var coord=vec2<u32>(px,py);
 if p.turn==1u{coord=vec2<u32>(p.scaled_w-1u-py,px);}else if p.turn==2u{coord=vec2<u32>(p.scaled_w-1u-px,p.scaled_h-1u-py);}else if p.turn==3u{coord=vec2<u32>(py,p.scaled_h-1u-px);}
 var s=sample_color(coord.x,coord.y);
 if p.kind==1u {
  // Single-channel glyph coverage, exact original text alpha product.
  s=vec4<u32>(p.tint_r,p.tint_g,p.tint_b,(s.r*p.color_alpha*p.opacity+32512u)/65025u);
 }else{
  s=vec4<u32>((s.rgb*vec3<u32>(p.tint_r,p.tint_g,p.tint_b)+vec3<u32>(127u))/255u,(s.a*p.opacity*255u+32512u)/65025u);
 }
 if s.a==0u{return;}
 let i=(p.top+id.y)*p.canvas_w+p.left+id.x;let d=unpack(canvas[i]);
 let total=s.a*255u+d.a*(255u-s.a);
 let rgb=(s.rgb*s.a*255u+d.rgb*d.a*(255u-s.a)+vec3<u32>(total/2u))/total;
 canvas[i]=pack(vec4<u32>(rgb,(total+127u)/255u));
}