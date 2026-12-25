// Internal exact clipped alpha-weighted source-space blur. No source decode,
// CPU readback, DOM source, or public renderer control lives in this module.
const vertex=`#version 300 es
void main(){vec2 p=vec2(float((gl_VertexID<<1)&2),float(gl_VertexID&2));gl_Position=vec4(p*2.0-1.0,0,1);}`;
const head=`#version 300 es
precision highp int;precision highp float;precision highp usampler2D;
`;
const init=head+`uniform highp sampler2D source;layout(location=0)out uvec4 lo;layout(location=1)out uvec4 hi;
void main(){uvec4 p=uvec4(floor(texelFetch(source,ivec2(gl_FragCoord.xy),0)*255.0+0.5));lo=uvec4(p.rgb*p.a,p.a);hi=uvec4(0);}`;
const scan=head+`uniform usampler2D lowIn,highIn;uniform ivec2 offset;layout(location=0)out uvec4 lo;layout(location=1)out uvec4 hi;
void main(){ivec2 p=ivec2(gl_FragCoord.xy),q=p-offset;uvec4 a=texelFetch(lowIn,p,0),b=texelFetch(highIn,p,0);
 if(any(lessThan(q,ivec2(0)))){lo=a;hi=b;return;}
 uvec4 c=texelFetch(lowIn,q,0);lo=a+c;hi=b+texelFetch(highIn,q,0)+uvec4(lessThan(lo,a));}`;
const wideMath=`uvec2 mul32(uint a,uint b){uint al=a&65535u,ah=a>>16u,bl=b&65535u,bh=b>>16u;uint l=al*bl,t=ah*bl+(l>>16u),h=t>>16u;t=al*bh+(t&65535u);return uvec2((t<<16u)|(l&65535u),ah*bh+h+(t>>16u));}
uvec2 mulSmall(uvec2 a,uint b){uvec2 l=mul32(a.x,b);return uvec2(l.x,l.y+a.y*b);}
bool less64(uvec2 a,uvec2 b){return a.y<b.y||(a.y==b.y&&a.x<b.x);}
uvec2 sub64(uvec2 a,uvec2 b){return uvec2(a.x-b.x,a.y-b.y-uint(a.x<b.x));}
uvec2 addOne(uvec2 a){uint l=a.x+1u;return uvec2(l,a.y+uint(l==0u));}
uint rounded(uvec2 numerator,uvec2 denominator){
 // Known ratio <=255. Eight comparisons obtain exact floor; the remainder
 // comparison avoids adding half the denominator to a potentially full sum.
 uint lo=0u,hi=256u;
 for(int bit=0;bit<8;bit++){uint m=lo+(hi-lo)/2u;if(less64(numerator,mulSmall(denominator,m)))hi=m;else lo=m;}
 uvec2 rest=sub64(numerator,mulSmall(denominator,lo));uvec2 halfUp=uvec2((denominator.x>>1u)|(denominator.y<<31u),denominator.y>>1u);if((denominator.x&1u)!=0u)halfUp=addOne(halfUp);
 return lo+uint(!less64(rest,halfUp));
}
`;
const resolve=head+`uniform usampler2D lowIn,highIn;uniform ivec2 extent,radius;layout(location=0)out vec4 color;
struct Wide4{uvec4 lo;uvec4 hi;};
Wide4 samplePrefix(ivec2 p){if(any(lessThan(p,ivec2(0))))return Wide4(uvec4(0),uvec4(0));return Wide4(texelFetch(lowIn,p,0),texelFetch(highIn,p,0));}
Wide4 sub4(Wide4 a,Wide4 b){return Wide4(a.lo-b.lo,a.hi-b.hi-uvec4(lessThan(a.lo,b.lo)));}
// All inclusive rectangle differences are nonnegative, so unsigned limbs suffice.
Wide4 range(ivec2 left,ivec2 right){Wide4 r=sub4(samplePrefix(right),samplePrefix(ivec2(right.x,left.y-1)));
 Wide4 l=sub4(samplePrefix(ivec2(left.x-1,right.y)),samplePrefix(left-1));return sub4(r,l);}
${wideMath}void main(){ivec2 p=ivec2(gl_FragCoord.xy);ivec2 l=p-min(radius,p),r=p+min(radius,extent-1-p);Wide4 sums=range(l,r);
 uvec2 count=mul32(uint(r.x-l.x+1),uint(r.y-l.y+1));uvec2 a=uvec2(sums.lo.a,sums.hi.a);uint alpha=rounded(a,count);
 if(alpha==0u){color=vec4(0);return;}
 color=vec4(uvec4(rounded(uvec2(sums.lo.r,sums.hi.r),a),rounded(uvec2(sums.lo.g,sums.hi.g),a),rounded(uvec2(sums.lo.b,sums.hi.b),a),alpha))/255.0;
}`;
const directHorizontal=head+`uniform highp sampler2D source;uniform ivec2 extent,radius;layout(location=0)out uvec4 sum;
void main(){ivec2 p=ivec2(gl_FragCoord.xy);int l=p.x-min(p.x,radius.x),r=p.x+min(extent.x-1-p.x,radius.x);sum=uvec4(0);for(int x=l;x<=r;x++){uvec4 c=uvec4(floor(texelFetch(source,ivec2(x,p.y),0)*255.0+0.5));sum+=uvec4(c.rgb*c.a,c.a);}}`;
const directVertical=head+`uniform usampler2D horizontal;uniform ivec2 extent,radius;layout(location=0)out vec4 color;
${wideMath}
void main(){ivec2 p=ivec2(gl_FragCoord.xy);ivec2 l=p-min(radius,p),r=p+min(radius,extent-1-p);uvec4 lo=uvec4(0),hi=uvec4(0);
 for(int y=l.y;y<=r.y;y++){uvec4 add=texelFetch(horizontal,ivec2(p.x,y),0),next=lo+add;hi+=uvec4(lessThan(next,lo));lo=next;}
 uvec2 count=mul32(uint(r.x-l.x+1),uint(r.y-l.y+1)),a=uvec2(lo.a,hi.a);uint alpha=rounded(a,count);if(alpha==0u){color=vec4(0);return;}
 color=vec4(uvec4(rounded(uvec2(lo.r,hi.r),a),rounded(uvec2(lo.g,hi.g),a),rounded(uvec2(lo.b,hi.b),a),alpha))/255.0;}`;
const U64=(1n<<64n)-1n,U32=0xffffffffn;
// Exact clipped aggregate fetch counts. Nominal bytes are a selection model,
// not measured driver allocation, cache traffic or platform performance.
function operationModel(width,height,radius){
 const w=BigInt(width),h=BigInt(height),n=w*h,rx=BigInt(Math.min(radius,width-1)),ry=BigInt(Math.min(radius,height-1));
 const taps=(d,r)=>d*(2n*r+1n)-r*(r+1n),maxHorizontal=w<2n*rx+1n?w:2n*rx+1n;
 const directRead=4n*h*taps(w,rx)+16n*w*taps(h,ry),directWrite=20n*n;
 let prefixRead=4n*n,prefixWrite=32n*n;
 for(const [d,other] of [[w,h],[h,w]])for(let step=1n;step<d;step*=2n){prefixRead+=16n*(2n*n+2n*(d-step)*other);prefixWrite+=32n*n;}
 const a=w-rx-1n,b=h-ry-1n;prefixRead+=32n*(n+h*a+w*b+a*b);prefixWrite+=4n*n;
 return {directBytes:directRead+directWrite,prefixBytes:prefixRead+prefixWrite,directSafe:maxHorizontal*65025n<=U32,selected:radius===0?'copy':maxHorizontal*65025n<=U32&&directRead+directWrite<=prefixRead+prefixWrite?'direct':'prefix'};
}

// Lazily allocate only the chosen algorithm's textures: direct 16 bytes/pixel
// scratch, prefix 64 bytes/pixel, plus the 4-byte normalized RGBA8 output.
export function createSourceBlur(gl,vao){
 let owner,closed=false,lastPlan;
 const max=gl.getParameter(gl.MAX_TEXTURE_SIZE),view=gl.getParameter(gl.MAX_VIEWPORT_DIMS),mrt=gl.getParameter(gl.MAX_DRAW_BUFFERS)>=2&&gl.getParameter(gl.MAX_COLOR_ATTACHMENTS)>=2;
 function check(msg){const e=gl.getError();if(e!==gl.NO_ERROR||gl.isContextLost())throw Error(msg+': '+e);}
 function detach(){
  if(gl.isContextLost())return;
  gl.bindFramebuffer(gl.FRAMEBUFFER,null);gl.useProgram(null);
  for(const unit of [0,1]){gl.activeTexture(gl.TEXTURE0+unit);gl.bindTexture(gl.TEXTURE_2D,null);}
  gl.activeTexture(gl.TEXTURE0);
 }
 function release(value){
  if(!value||gl.isContextLost())return;
  detach();for(const t of value.textures)gl.deleteTexture(t);for(const p of value.programs)gl.deleteProgram(p);if(value.fb)gl.deleteFramebuffer(value.fb);
 }
 function clear(){const old=owner;owner=undefined;release(old);}
 function build(width,height,algorithm){
  const value={width,height,algorithm,textures:[],programs:[],fb:null,output:null,execute:null};
  function texture(internal){const t=gl.createTexture();if(!t)throw Error('Blur texture allocation failed');value.textures.push(t);gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,t);
   gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.NEAREST);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.NEAREST);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_S,gl.CLAMP_TO_EDGE);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_T,gl.CLAMP_TO_EDGE);
   gl.texStorage2D(gl.TEXTURE_2D,1,internal,width,height);check('Blur texture storage failed');return t;}
  function program(fragment){const p=gl.createProgram();if(!p)throw Error('Blur program allocation failed');value.programs.push(p);
   const shaders=[];try{for(const [kind,text] of [[gl.VERTEX_SHADER,vertex],[gl.FRAGMENT_SHADER,fragment]]){const shader=gl.createShader(kind);if(!shader)throw Error('Blur shader allocation failed');shaders.push(shader);gl.shaderSource(shader,text);gl.compileShader(shader);if(!gl.getShaderParameter(shader,gl.COMPILE_STATUS))throw Error(gl.getShaderInfoLog(shader));gl.attachShader(p,shader);}gl.linkProgram(p);if(!gl.getProgramParameter(p,gl.LINK_STATUS))throw Error(gl.getProgramInfoLog(p));return p;}
   finally{for(const shader of shaders)gl.deleteShader(shader);}
  }
  function draw(p,output,inputs,ints={}){gl.bindFramebuffer(gl.FRAMEBUFFER,value.fb);gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0,gl.TEXTURE_2D,output[0],0);gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT1,gl.TEXTURE_2D,output[1]??null,0);gl.drawBuffers(output.map((_,i)=>gl.COLOR_ATTACHMENT0+i));
   if(gl.checkFramebufferStatus(gl.FRAMEBUFFER)!==gl.FRAMEBUFFER_COMPLETE)throw Error('Blur framebuffer incomplete');gl.useProgram(p);
   for(const [i,[name,t]] of inputs.entries()){gl.activeTexture(gl.TEXTURE0+i);gl.bindTexture(gl.TEXTURE_2D,t);gl.uniform1i(gl.getUniformLocation(p,name),i);}
   for(const [name,v] of Object.entries(ints))gl.uniform2i(gl.getUniformLocation(p,name),v[0],v[1]);
   gl.drawArrays(gl.TRIANGLES,0,3);check('Blur render pass failed');
  }
  try{
   value.fb=gl.createFramebuffer();if(!value.fb)throw Error('Blur framebuffer allocation failed');
   const output=texture(gl.RGBA8);value.output=output;
   if(algorithm==='direct'){
    const horizontal=texture(gl.RGBA32UI),h=program(directHorizontal),v=program(directVertical);
    value.execute=(source,plan)=>{draw(h,[horizontal],[['source',source]],plan);draw(v,[output],[['horizontal',horizontal]],plan);};
   }else{
    const pair=()=>[texture(gl.RGBA32UI),texture(gl.RGBA32UI)],a=pair(),b=pair(),initProgram=program(init),scanProgram=program(scan),resolveProgram=program(resolve);
    value.execute=(source,plan)=>{let current=a,next=b;draw(initProgram,current,[['source',source]]);
     for(const axis of [0,1])for(let step=1;step<[width,height][axis];step*=2){draw(scanProgram,next,[['lowIn',current[0]],['highIn',current[1]]],{offset:axis===0?[step,0]:[0,step]});[current,next]=[next,current];}
     draw(resolveProgram,[output],[['lowIn',current[0]],['highIn',current[1]]],plan);
    };
   }
   return value;
  }catch(error){release(value);throw error;}
 }
 function apply(source,width,height,radius){
  if(closed)throw Error('Blur owner closed');
  if(!integerRadius(radius)||radius===0)throw RangeError('Invalid active blur radius');
  if(!lastPlan||lastPlan.width!==width||lastPlan.height!==height||lastPlan.radius!==radius){
   if(![width,height].every(x=>Number.isSafeInteger(x)&&x>0&&x<=max)||width>view[0]||height>view[1])throw RangeError('Blur source exceeds WebGL limits');
   const area=BigInt(width)*BigInt(height);if(area*65025n>U64)throw RangeError('Blur weighted sum representation exceeded');
   const {selected:algorithm}=operationModel(width,height,radius);
   if(algorithm==='prefix'&&!mrt)throw Error('Blur integer MRT unavailable');
   lastPlan={width,height,radius,algorithm,uniforms:{extent:[width,height],radius:[Math.min(radius,width-1),Math.min(radius,height-1)]}};
  }
  const {algorithm,uniforms}=lastPlan;
  if(!owner||owner.width!==width||owner.height!==height||owner.algorithm!==algorithm){clear();owner=build(width,height,algorithm);}
  const dither=gl.isEnabled(gl.DITHER);
  try{
   gl.bindVertexArray(vao);gl.viewport(0,0,width,height);gl.disable(gl.DITHER);
   owner.execute(source,uniforms);
   return owner.output;
  }finally{detach();if(!gl.isContextLost()&&dither)gl.enable(gl.DITHER);}
 }
 function dispose(){if(closed)return;closed=true;lastPlan=undefined;clear();}
 return {apply,clear,dispose};
}
const integerRadius=n=>Number.isInteger(n)&&n>=0&&n<=0xffffffff;
