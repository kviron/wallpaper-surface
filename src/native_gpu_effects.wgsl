// Original exact typed RGBA8 grade/opacity/alpha-weighted mix.
struct Params { width:u32,height:u32,kind:u32,arg:u32,contrast:u32,saturation:u32,_pad0:u32,_pad1:u32 }
@group(0) @binding(0) var source_a:texture_2d<f32>;
@group(0) @binding(1) var source_b:texture_2d<f32>;
@group(0) @binding(2) var output:texture_storage_2d<rgba8unorm,write>;
@group(0) @binding(3) var<uniform> p:Params;
fn byte(v:vec4<f32>)->vec4<u32>{return vec4<u32>(round(clamp(v,vec4<f32>(0.0),vec4<f32>(1.0))*255.0));}
// u32*u32 exact 64-bit pair via 16-bit limbs; no float grade arithmetic.
fn mul32(a:u32,b:u32)->vec2<u32>{
    let a0=a&65535u;let a1=a>>16u;let b0=b&65535u;let b1=b>>16u;
    let x=a0*b0;let y=a0*b1;let z=a1*b0;let hi=a1*b1;
    let mid=(x>>16u)+(y&65535u)+(z&65535u);
    return vec2<u32>((x&65535u)|(mid<<16u),hi+(y>>16u)+(z>>16u)+(mid>>16u));
}
fn add64(a:vec2<u32>,b:vec2<u32>)->vec2<u32>{let lo=a.x+b.x;return vec2<u32>(lo,a.y+b.y+select(0u,1u,lo<a.x));}
fn sub64(a:vec2<u32>,b:vec2<u32>)->vec2<u32>{return vec2<u32>(a.x-b.x,a.y-b.y-select(0u,1u,a.x<b.x));}
fn lt(a:vec2<u32>,b:vec2<u32>)->bool{return a.y<b.y||(a.y==b.y&&a.x<b.x);}
fn mul_small(a:vec2<u32>,b:u32)->vec2<u32>{let lo=mul32(a.x,b);return vec2<u32>(lo.x,lo.y+a.y*b);}
fn grade_channel(c:u32,luma:u32)->u32{
    let brightness=bitcast<i32>(p.arg);let keep=u32(1000-abs(brightness));
    let white=mul32(u32(max(0,brightness))*255u,2000000u);
    let base=add64(mul32(255000000u,keep),white);
    let saturated=i32(luma)*1000+(i32(c)-i32(luma))*i32(p.saturation);
    let delta=2*saturated-255000;
    let term=mul_small(mul32(u32(abs(delta)),p.contrast),keep);
    var value=base;
    if delta<0 {if lt(base,term){return 0u;}value=sub64(base,term);}else{value=add64(base,term);}
    // CPU reference half-up, clip nonnegative output to byte. 8 comparisons.
    let n=add64(value,vec2<u32>(1000000000u,0u));var low=0u;var high=256u;
    for(var i=0u;i<8u;i++){let mid=(low+high)/2u;if lt(n,mul32(2000000000u,mid)){high=mid;}else{low=mid;}}
    return min(low,255u);
}
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.width||id.y>=p.height{return;}
    let xy=vec2<i32>(i32(id.x),i32(id.y));let a=byte(textureLoad(source_a,xy,0));var out=a;
    if p.kind==0u {out.a=(a.a*p.arg+127u)/255u;}
    else if p.kind==1u {
        let b=byte(textureLoad(source_b,xy,0));let wa=(1000u-p.arg)*a.a;let wb=p.arg*b.a;let w=wa+wb;
        if w==0u{out=vec4<u32>(0u);}else{out=vec4<u32>((a.rgb*wa+b.rgb*wb+vec3<u32>(w/2u))/w,(w+500u)/1000u);}
    }else{
        let luma=(54u*a.r+183u*a.g+19u*a.b+128u)/256u;
        out=vec4<u32>(grade_channel(a.r,luma),grade_channel(a.g,luma),grade_channel(a.b,luma),a.a);
    }
    textureStore(output,xy,vec4<f32>(out)/255.0);
}