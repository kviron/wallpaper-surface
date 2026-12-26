struct Target {width:u32,height:u32,_pad0:u32,_pad1:u32}
@group(0) @binding(0) var<storage, read> pixels:array<u32>;
@group(0) @binding(1) var output:texture_storage_2d<rgba8unorm,write>;
@group(0) @binding(2) var<uniform> dimensions:Target;
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=dimensions.width||id.y>=dimensions.height{return;}
 let v=pixels[id.y*dimensions.width+id.x];let c=vec4<u32>(v&255u,(v>>8u)&255u,(v>>16u)&255u,v>>24u);
 textureStore(output,vec2<i32>(id.xy),vec4<f32>(c)/255.0);
}