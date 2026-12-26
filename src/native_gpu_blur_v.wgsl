// Original vertical rolling sums, exact 64-bit pairs and half-up divisions.
struct Params { width:u32,height:u32,kind:u32,radius:u32,_p0:u32,_p1:u32,_p2:u32,_p3:u32 }
@group(0) @binding(0) var<storage,read> scratch:array<vec4<u32>>;
@group(0) @binding(1) var output:texture_storage_2d<rgba8unorm,write>;
@group(0) @binding(2) var<uniform> p:Params;
fn add64(a:vec2<u32>,b:vec2<u32>)->vec2<u32>{let lo=a.x+b.x;return vec2<u32>(lo,a.y+b.y+select(0u,1u,lo<a.x));}
fn sub64(a:vec2<u32>,b:vec2<u32>)->vec2<u32>{return vec2<u32>(a.x-b.x,a.y-b.y-select(0u,1u,a.x<b.x));}
fn lt(a:vec2<u32>,b:vec2<u32>)->bool{return a.y<b.y||(a.y==b.y&&a.x<b.x);}
fn half64(a:vec2<u32>)->vec2<u32>{return vec2<u32>((a.x>>1u)|(a.y<<31u),a.y>>1u);}
fn mul_small(a:vec2<u32>,v:u32)->vec2<u32>{let x=(a.x&65535u)*v;let y=(a.x>>16u)*v;let lo=x+(y<<16u);return vec2<u32>(lo,a.y*v+(y>>16u)+select(0u,1u,lo<x));}
fn rounded(a:vec2<u32>,d:vec2<u32>)->u32{
    let n=add64(a,half64(d));var low=0u;var high=256u;
    for(var i=0u;i<8u;i++){let mid=(low+high)/2u;if lt(n,mul_small(d,mid)){high=mid;}else{low=mid;}}
    return min(low,255u);
}
fn window(center:u32,len:u32,r:u32)->u32{return min(center+r,len-1u)-(center-min(center,r))+1u;}
fn load_scratch(x:u32,y:u32)->vec4<u32>{return scratch[y*p.width+x];}
@compute @workgroup_size(8)
fn main(@builtin(global_invocation_id) id:vec3<u32>){
    let x=id.x;if x>=p.width{return;}
    let rx=min(p.radius,p.width-1u);let ry=min(p.radius,p.height-1u);let wx=window(x,p.width,rx);
    var sum:array<vec2<u32>,4>;
    for(var y=0u;y<=ry;y++){let v=load_scratch(x,y);for(var c=0u;c<4u;c++){sum[c]=add64(sum[c],vec2<u32>(v[c],0u));}}
    for(var y=0u;y<p.height;y++){
        let count=wx*window(y,p.height,ry);let a=rounded(sum[3],vec2<u32>(count,0u));var out=vec4<u32>(0u);
        if a!=0u{out=vec4<u32>(rounded(sum[0],sum[3]),rounded(sum[1],sum[3]),rounded(sum[2],sum[3]),a);}
        textureStore(output,vec2<i32>(i32(x),i32(y)),vec4<f32>(out)/255.0);
        if y>=ry{let v=load_scratch(x,y-ry);for(var c=0u;c<4u;c++){sum[c]=sub64(sum[c],vec2<u32>(v[c],0u));}}
        let entering=y+ry+1u;if entering<p.height{let v=load_scratch(x,entering);for(var c=0u;c<4u;c++){sum[c]=add64(sum[c],vec2<u32>(v[c],0u));}}
    }
}