// Original horizontal alpha-weighted rolling box sums: O(width*height).
struct Params { width:u32,height:u32,kind:u32,radius:u32,_p0:u32,_p1:u32,_p2:u32,_p3:u32 }
@group(0) @binding(0) var source:texture_2d<f32>;
@group(0) @binding(1) var<storage,read_write> scratch:array<vec4<u32>>;
@group(0) @binding(2) var<uniform> p:Params;
fn weighted(x:u32,y:u32)->vec4<u32>{let v=vec4<u32>(round(clamp(textureLoad(source,vec2<i32>(i32(x),i32(y)),0),vec4<f32>(0.0),vec4<f32>(1.0))*255.0));return vec4<u32>(v.rgb*v.a,v.a);}
@compute @workgroup_size(8)
fn main(@builtin(global_invocation_id) id:vec3<u32>){
    let y=id.x;if y>=p.height{return;}
    let r=min(p.radius,p.width-1u);var sum=vec4<u32>(0u);
    for(var x=0u;x<=r;x++){sum+=weighted(x,y);}
    for(var x=0u;x<p.width;x++){
        scratch[y*p.width+x]=sum;
        if x>=r {sum-=weighted(x-r,y);}
        let entering=x+r+1u;if entering<p.width{sum+=weighted(entering,y);}
    }
}