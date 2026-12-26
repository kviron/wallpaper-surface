import {createSourceBlur} from "./blur.mjs";

// Browser controls deliberately share the portable Rust fixed-point domains.
const integerIn=(n,min,max)=>Number.isInteger(n)&&n>=min&&n<=max;
export function checkedDisplay(options){
 const fit=options?.fit, anchor=fit?.anchor, supplied=fit?.background, grade=options?.grade;
 const mode=fit?.mode,horizontal=anchor?.horizontal,vertical=anchor?.vertical;
 const background=Array.isArray(supplied)&&supplied.length===4?[supplied[0],supplied[1],supplied[2],supplied[3]]:undefined;
 const brightness=grade?.brightness,contrast=grade?.contrast,saturation=grade?.saturation,blurRadius=options?.blurRadius===undefined?0:options.blurRadius;
 if(!['cover','contain','stretch','native'].includes(mode)||!integerIn(horizontal,0,1000)||!integerIn(vertical,0,1000)||
    !background||background.length!==4||!background.every(n=>integerIn(n,0,255))||
    !integerIn(blurRadius,0,0xffffffff)||!integerIn(brightness,-1000,1000)||!integerIn(contrast,0,65535)||!integerIn(saturation,0,65535))
  throw new RangeError('Invalid display options');
 return Object.freeze({fit:Object.freeze({mode,anchor:Object.freeze({horizontal,vertical}),background:Object.freeze(background)}),
  grade:Object.freeze({brightness,contrast,saturation}),blurRadius});
}
// S3TC level-zero admission: dimensions are whole blocks; encoded size is exact.
export function compressedByteLength(format,width,height){
 if(!Number.isSafeInteger(width)||!Number.isSafeInteger(height)||width<4||height<4||width%4||height%4)throw RangeError("Compressed texture requires whole 4x4 blocks");
 const block=format==="bc1-rgba"?8:format==="bc2-rgba"||format==="bc3-rgba"?16:0;
 if(!block)throw RangeError("Unsupported compressed texture format");
 const bytes=BigInt(width/4)*BigInt(height/4)*BigInt(block);
 if(bytes>BigInt(Number.MAX_SAFE_INTEGER))throw RangeError("Compressed texture byte length overflow");
 return Number(bytes);
}
const sameDisplay=(a,b)=>a!==undefined&&JSON.stringify(a)===JSON.stringify(b);
export function checkedTransition(value){
 const keys=value&&typeof value==="object"&&!Array.isArray(value)?Object.keys(value):[];
 if(keys.length!==2||!keys.includes("durationMs")||!keys.includes("easing")||
    !Number.isSafeInteger(value.durationMs)||value.durationMs<0||!["linear","smoothstep"].includes(value.easing))
  throw new RangeError("Invalid image transition options");
 return Object.freeze({durationMs:value.durationMs,easing:value.easing});
}
// Visible elapsed time only; q mirrors Rust Crossfade's integer millionths.
// The browser clock's own precision is the source of elapsed time.
export function createTransitionClock(options){
 const {durationMs,easing}=checkedTransition(options);
 let elapsed=0,since;
 const valid=n=>Number.isFinite(n)&&n>=0;
 return {
  resume(now){if(since===undefined&&valid(now))since=now;},
  pause(now){if(since!==undefined&&valid(now)){elapsed+=Math.max(0,now-since);since=undefined;}},
  at(now){
   const dt=elapsed+(since!==undefined&&valid(now)?Math.max(0,now-since):0);
   if(dt>=durationMs)return {weight:1000,complete:true};
   if(durationMs===0)return {weight:1000,complete:true};
   const q=BigInt(Math.floor(dt*1000))*1000000n/(BigInt(durationMs)*1000n);
   const p=easing==="linear"?(q+500n)/1000n:
    (q*q*(3000000n-2n*q)+500000000000000n)/1000000000000000n;
   return {weight:Math.min(1000,Number(p)),complete:false};
  }
 };
}
const words=n=>[Number(n&0xffffffffn),Number(n>>32n)];
const gcd=(a,b)=>{while(b!==0n){const rest=a%b;a=b;b=rest;}return a;};
// Compute exact visible target spans and the rational source coordinate at
// their first pixel center. BigInt runs only on settings/source-size changes.
function axisPlan(source,target,n,d,anchor){
 const s=BigInt(source),t=BigInt(target),first=2n*(s*d-t*n)*BigInt(anchor)+1000n*n;
 const step=2000n*n,divisor=2000n*d;
 const ceil=(a,b)=>a/b+(a%b>0n?1n:0n);
 const clamp=a=>a<0n?0n:a>t?t:a;
 const start=clamp(ceil(-first,step)),end=clamp(ceil(s*divisor-first,step));
 if(start>=end)return {span:[0,0],whole:[0,0],first:[0,0],step:[0,0],divisor:[1,0],fast:true};
 const origin=first+start*step,common=gcd(gcd(origin,step),divisor);
 const a=origin/common,b=step/common,c=divisor/common;
 return {span:[Number(start),Number(end)],whole:[Number(a/c),Number(b/c)],
  first:words(a%c),step:words(b%c),divisor:words(c),
  fast:c<=0xffffffffn&&(a%c)+(end-start-1n)*(b%c)<=0xffffffffn};
}
function fitPlan(sw,sh,tw,th,fit){
 let nx=BigInt(sw),dx=BigInt(tw),ny=BigInt(sh),dy=BigInt(th);
 if(fit.mode==='native')nx=dx=ny=dy=1n;
 else if(fit.mode!=='stretch'){
  const horizontal=dx*ny>=dy*nx;
  if(horizontal===(fit.mode==='cover')){ny=nx;dy=dx;}else{nx=ny;dx=dy;}
 }
 return [axisPlan(sw,tw,nx,dx,fit.anchor.horizontal),axisPlan(sh,th,ny,dy,fit.anchor.vertical)];
}

/** Original browser-owned WebGL2 renderer, one texture upload per accepted source.
 * Internal engine. The public factory handles checked raster decode/lifecycle.
 * Event hooks communicate resource lifecycle only, not diagnostics or timings. */
export function createBrowserRenderer(canvas,{onPresented=()=>{},onError=()=>{},onResource=()=>{},onCandidateError=()=>{},dim=0,directUploadStrategy="redefine"}={}){
 // Internal A/B probe option. Public factories remain on the verified reference path.
 if(directUploadStrategy!=="redefine"&&directUploadStrategy!=="reuse")throw new RangeError("Invalid direct upload strategy");
 if(!Number.isFinite(dim)||dim<0||dim>1)throw new RangeError("Invalid image dim");
 const gl=canvas.getContext("webgl2",{alpha:true,premultipliedAlpha:false,antialias:false,preserveDrawingBuffer:false});
 if(!gl)throw Error("WebGL2 unavailable");
 let vs,fs,program,tex,vao;
 const compile=(type,source)=>{
  const shader=gl.createShader(type);
  if(!shader)throw Error("Shader allocation failed");
  gl.shaderSource(shader,source);gl.compileShader(shader);
  if(!gl.getShaderParameter(shader,gl.COMPILE_STATUS)){const error=gl.getShaderInfoLog(shader);gl.deleteShader(shader);throw Error(error);}
  return shader;
 };
 try {
  vs=compile(gl.VERTEX_SHADER,`#version 300 es
 out vec2 uv;
 void main(){
 vec2 p=vec2(float((gl_VertexID << 1) & 2),float(gl_VertexID & 2));
 uv=vec2(p.x,1.0-p.y);gl_Position=vec4(p*2.0-1.0,0.0,1.0);
 }`);
  fs=compile(gl.FRAGMENT_SHADER,`#version 300 es
 precision highp float;
 precision highp int;
 uniform sampler2D frame;
 uniform vec2 crop;
 uniform float gain;
 uniform bool displayEnabled;
 uniform int targetHeight;
 uniform ivec4 spans;
 uniform bvec2 fastAxis;
 uniform uvec4 wholeParts,firstParts,stepParts,divisorParts;
 uniform vec4 fillColor;
 uniform vec3 grade;
 uniform sampler2D frameNext;
 uniform vec2 cropNext;
 uniform float gainNext;
 uniform ivec4 spansNext;
 uniform bvec2 fastAxisNext;
 uniform uvec4 wholePartsNext,firstPartsNext,stepPartsNext,divisorPartsNext;
 uniform uint mixWeight;
 in vec2 uv;out vec4 color;
 // Exact unsigned 32x32 -> 64 using 16-bit limbs (no extension dependency).
 uvec2 mul32(uint a,uint b){
   uint al=a&65535u, ah=a>>16u, bl=b&65535u, bh=b>>16u;
   uint l=al*bl, t=ah*bl+(l>>16u), h=t>>16u;
   t=al*bh+(t&65535u);
   return uvec2((t<<16u)|(l&65535u),ah*bh+h+(t>>16u));
 }
 // A 64-bit denominator/remainder times a target coordinate fits 96 bits.
 uvec3 mul64(uvec2 a,uint b){
   uvec2 lo=mul32(a.x,b),hi=mul32(a.y,b);
   uint m=lo.y+hi.x;
   return uvec3(lo.x,m,hi.y+uint(m<lo.y));
 }
 uvec3 add64(uvec3 a,uvec2 b){
   uint l=a.x+b.x, carry=uint(l<a.x), m=a.y+b.y;
   uint upper=a.z+uint(m<a.y), n=m+carry;
   return uvec3(l,n,upper+uint(n<m));
 }
 bool less96(uvec3 a,uvec3 b){return a.z<b.z||(a.z==b.z&&(a.y<b.y||(a.y==b.y&&a.x<b.x)));}
 float approx64(uvec2 a){return float(a.y)*4294967296.0+float(a.x);}
 int sourceIndex(int p,int begin,uvec2 whole,uvec2 first,uvec2 step,uvec2 divisor,bool fast){
   uint i=uint(p-begin);
   if(fast)return int(whole.x+i*whole.y+(first.x+i*step.x)/divisor.x);
   uvec3 numerator=add64(mul64(step,i),first);
   // Common path estimates the fractional quotient, then proves it with
   // exact wide products. Any precision loss takes a bounded binary search.
   uint q=uint(clamp(floor(approx64(first)/approx64(divisor)+float(i)*(approx64(step)/approx64(divisor))),0.0,float(i+1u)));
   if(less96(numerator,mul64(divisor,q))||!less96(numerator,mul64(divisor,q+1u))){
     uint low=0u,high=i+2u;
     for(int bit=0;bit<32;bit++){
       if(high-low<=1u)break;
       uint mid=low+(high-low)/2u;
       if(less96(numerator,mul64(divisor,mid)))high=mid;else low=mid;
     }
     q=low;
   }
   return int(whole.x+i*whole.y+q);
 }
 vec4 layer(sampler2D image,vec2 layerCrop,float layerGain,ivec4 span,bvec2 fast,uvec4 whole,uvec4 first,uvec4 step,uvec4 divisor){
   if(!displayEnabled){vec4 c=texture(image,(uv-0.5)*layerCrop+0.5);return vec4(c.rgb*layerGain,c.a);}
   ivec2 p=ivec2(int(gl_FragCoord.x),targetHeight-1-int(gl_FragCoord.y));
   vec4 c=fillColor;
   if(p.x>=span.x&&p.x<span.y&&p.y>=span.z&&p.y<span.w){
     int x=sourceIndex(p.x,span.x,whole.xy,first.xy,step.xy,divisor.xy,fast.x);
     int y=sourceIndex(p.y,span.z,whole.zw,first.zw,step.zw,divisor.zw,fast.y);
     c=texelFetch(image,ivec2(x,y),0);
   }
   if(all(equal(grade,vec3(0.0,1.0,1.0))))return c;
   vec3 rgb=floor(c.rgb*255.0+0.5);
   float luma=floor((dot(rgb,vec3(54.0,183.0,19.0))+128.0)/256.0);
   vec3 saturated=vec3(luma)+(rgb-luma)*grade.z;
   vec3 contrasted=vec3(127.5)+(saturated-127.5)*grade.y;
   vec3 bright=contrasted*(1.0-abs(grade.x))+255.0*max(grade.x,0.0);
   return vec4(floor(clamp(bright,0.0,255.0)+0.5)/255.0,c.a);
 }
 void main(){
   vec4 a=layer(frame,crop,gain,spans,fastAxis,wholeParts,firstParts,stepParts,divisorParts);
   if(mixWeight==0u){color=a;return;}
   vec4 b=layer(frameNext,cropNext,gainNext,spansNext,fastAxisNext,wholePartsNext,firstPartsNext,stepPartsNext,divisorPartsNext);
   if(mixWeight==1000u){color=b;return;}
   uvec4 ai=uvec4(floor(a*255.0+0.5)),bi=uvec4(floor(b*255.0+0.5));
   uint wa=(1000u-mixWeight)*ai.a,wb=mixWeight*bi.a,w=wa+wb;
   uvec3 rgb=w==0u?uvec3(0u):(wa*ai.rgb+wb*bi.rgb+uvec3(w/2u))/w;
   color=vec4(uvec4(rgb,(w+500u)/1000u))/255.0;
 }
 `);
  program=gl.createProgram();if(!program)throw Error("Program allocation failed");
  gl.attachShader(program,vs);gl.attachShader(program,fs);gl.linkProgram(program);
  if(!gl.getProgramParameter(program,gl.LINK_STATUS))throw Error(gl.getProgramInfoLog(program));
  tex=gl.createTexture();vao=gl.createVertexArray();if(!tex||!vao)throw Error("Renderer allocation failed");
 } catch(error){
  if(vao)gl.deleteVertexArray(vao);if(tex)gl.deleteTexture(tex);if(program)gl.deleteProgram(program);throw error;
 } finally {if(vs)gl.deleteShader(vs);if(fs)gl.deleteShader(fs);}
 const crop=gl.getUniformLocation(program,"crop"), gain=gl.getUniformLocation(program,"gain");
 const uniforms=Object.fromEntries(['displayEnabled','targetHeight','spans','fastAxis','wholeParts','firstParts','stepParts','divisorParts','fillColor','grade','mixWeight'].map(name=>[name,gl.getUniformLocation(program,name)]));
 const nextUniforms=Object.fromEntries(['crop','gain','spans','fastAxis','wholeParts','firstParts','stepParts','divisorParts'].map(name=>[name,gl.getUniformLocation(program,name+'Next')]));
 gl.useProgram(program);gl.bindVertexArray(vao);gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,tex);
 gl.uniform1i(gl.getUniformLocation(program,"frame"),0);gl.uniform1i(gl.getUniformLocation(program,"frameNext"),1);
 gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.NEAREST);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.NEAREST);
 gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_S,gl.CLAMP_TO_EDGE);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_T,gl.CLAMP_TO_EDGE);
 const max=gl.getParameter(gl.MAX_TEXTURE_SIZE), viewport=gl.getParameter(gl.MAX_VIEWPORT_DIMS);
 let closed=false,visible=false,generation=0,active=null,pending=null,raf=null,w=canvas.width,h=canvas.height,dirty=true,display,plan,key,appliedDisplay,appliedGeometry;
 let blur,blurResult,fade;
 const resource=event=>onResource(event);
 const enabled=()=>!closed&&visible&&!document.hidden;
 const closeBitmap=source=>source?.bitmap?.close();
 const clearPending=()=>{const old=pending;pending=null;closeBitmap(old);};
 const cancel=()=>{if(raf!==null){cancelAnimationFrame(raf);raf=null;}};
 const schedule=()=>{if(enabled()&&raf===null&&(pending||fade||(active&&(active.animate||dirty))))raf=requestAnimationFrame(draw);};
 function fault(error){if(closed)return;close();onError(error);}
 // Direct video is an internal SDK-owned descriptor, never a public source.
 // The URL and owner predicates bind a mutable TexImageSource to the exact
 // checked local video and current presentation generation.
 function directIdentity(src){
  const d=src.directVideo,v=d?.video;
  if(!d||!(v instanceof HTMLVideoElement)||typeof d.url!=="string"||!d.url.startsWith("blob:")||
     typeof d.ownerCurrent!=="function"||typeof d.frameCurrent!=="function"||!d.ownerCurrent()||
     v.src!==d.url||v.currentSrc!==d.url||v.srcObject!==null||v.videoWidth!==src.width||v.videoHeight!==src.height||!v.muted||v.volume!==0)
    throw Error("Direct video source identity changed");
 }
 function releaseFade(candidate){
  candidate?.blur?.dispose();if(candidate?.texture&&!gl.isContextLost())gl.deleteTexture(candidate.texture);
 }
 function candidateFailure(candidate,error){
  if(gl.isContextLost())throw error;
  if(fade===candidate)fade=undefined;
  releaseFade(candidate);
  // Candidate allocation/upload/blur can leave a WebGL error flag. This
  // isolated transaction owns those flags; restore the outgoing texture
  // without misclassifying the failed candidate as an outgoing draw fault.
  while(!gl.isContextLost()&&gl.getError()!==gl.NO_ERROR){}
  if(gl.isContextLost())throw error;
  dirty=true;onCandidateError(candidate.generation,error);
 }
 function admitFade(src){
  let candidate={width:src.width,height:src.height,generation:src.generation,animate:false,clock:createTransitionClock(src.transition)};
  try{
   candidate.texture=gl.createTexture();if(!candidate.texture)throw Error("Transition texture allocation failed");
   gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,candidate.texture);
   gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.NEAREST);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.NEAREST);
   gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_S,gl.CLAMP_TO_EDGE);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_T,gl.CLAMP_TO_EDGE);
   if(src.bitmap)gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8,gl.RGBA,gl.UNSIGNED_BYTE,src.bitmap);
   else gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8,src.width,src.height,0,gl.RGBA,gl.UNSIGNED_BYTE,src.pixels);
   if(gl.getError()!==gl.NO_ERROR)throw Error("Transition texture upload failed");
   resource({type:"uploaded",generation:src.generation,bytes:src.width*src.height*4});
   if(!enabled()||src.generation!==generation){releaseFade(candidate);return;}
   fade=candidate;dirty=true;
  }catch(error){candidateFailure(candidate,error);}
 }
 function fadeInput(candidate,radius){
  if(radius===0){candidate.blur?.dispose();candidate.blur=undefined;candidate.blurResult=undefined;return candidate.texture;}
  if(!candidate.blurResult||candidate.blurResult.radius!==radius){
   candidate.blur??=createSourceBlur(gl,vao);
   candidate.blurResult={radius,texture:candidate.blur.apply(candidate.texture,candidate.width,candidate.height,radius)};
  }
  return candidate.blurResult.texture;
 }
 function promoteFade(candidate){
  blur?.dispose();if(!gl.isContextLost())gl.deleteTexture(tex);
  tex=candidate.texture;blur=candidate.blur;
  blurResult=candidate.blurResult&&{...candidate.blurResult,generation:candidate.generation};
  active={width:candidate.width,height:candidate.height,generation:candidate.generation,animate:false};
  fade=undefined;plan=undefined;key=undefined;appliedDisplay=undefined;appliedGeometry=undefined;dirty=true;
 }
 function directReady(src){
  directIdentity(src);
  const d=src.directVideo,v=d.video;
  if(!d.frameCurrent()||v.readyState<HTMLMediaElement.HAVE_CURRENT_DATA||v.paused||v.ended)
    throw Error("Current direct video frame unavailable");
 }
 function draw(ts){
  raf=null;if(!enabled())return;
  try {
   if(pending){
    const src=pending;pending=null;
    try {
     if(src.generation===generation){
      if(src.directVideo)directReady(src);
      resource({type:"upload-start",generation:src.generation});
      // A lifecycle callback or visibility invalidation may retire work
      // before the GL call. Never bind or submit a stale source.
      if(!enabled()||src.generation!==generation)return;
      if(src.directVideo){if(!src.directVideo.frameCurrent())return;directReady(src);}
      if(src.transition&&active){admitFade(src);}
      else {
      gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,tex);
      let uploadKind="define";
      if(src.directVideo){
       // Reuse storage only when the exact texture owner's previous successful
       // definition is still active, with identical video object, URL and size.
       // This internal experiment fails closed on GL error; the public factory
       // retains the reference definition path until measurements support change.
       if(directUploadStrategy==="reuse"&&active?.directVideo?.video===src.directVideo.video&&
           active.directVideo.url===src.directVideo.url&&active.width===src.width&&active.height===src.height){
        gl.texSubImage2D(gl.TEXTURE_2D,0,0,0,gl.RGBA,gl.UNSIGNED_BYTE,src.directVideo.video);
        uploadKind="subimage";
       }else gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8,gl.RGBA,gl.UNSIGNED_BYTE,src.directVideo.video);
      }
      else if(src.compressed){
       gl.compressedTexImage2D(gl.TEXTURE_2D,0,src.compressed.internalFormat,src.width,src.height,0,src.compressed.blocks);
       uploadKind="compressed";
      }
      else if(src.bitmap)gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8,gl.RGBA,gl.UNSIGNED_BYTE,src.bitmap);
      else gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8,src.width,src.height,0,gl.RGBA,gl.UNSIGNED_BYTE,src.pixels);
      if(gl.getError()!==gl.NO_ERROR)throw Error("WebGL texture upload failed");
      dirty=true;active={width:src.width,height:src.height,generation:src.generation,animate:src.animate,directVideo:src.directVideo};
      resource({type:"uploaded",generation:src.generation,bytes:src.compressed?.blocks.byteLength??src.width*src.height*4,uploadKind});
      // A synchronous upload notification can hide or retire this fresh
      // generation. The original texture has already changed, so a retired
      // upload cannot be treated as the previously presentable active frame.
      if(active?.generation===src.generation&&src.generation!==generation){active=null;blurResult=undefined;dirty=false;}
      }
     }
    }finally{closeBitmap(src);}
   }
   if(!enabled())return;
   if(active&&(active.animate||dirty||fade)){
    if(active.directVideo)directIdentity(active);
    let radius=display?.blurRadius??0;
    let incomingTexture,weight=0;
    if(fade){
     const candidate=fade;
     try{
      incomingTexture=fadeInput(candidate,radius);
      const now=performance.now();candidate.clock.resume(now);
      const progress=candidate.clock.at(now);weight=progress.weight;
      if(progress.complete){promoteFade(candidate);incomingTexture=undefined;weight=0;}
     }catch(error){candidateFailure(candidate,error);incomingTexture=undefined;weight=0;}
    }
    // Candidate failure callback can synchronously hide or retire the owner.
    if(!enabled()||!active)return;
    radius=display?.blurRadius??0;
    let inputTexture=tex;
    if(radius!==0){
     if(!blurResult||blurResult.generation!==active.generation||blurResult.radius!==radius){
      blur??=createSourceBlur(gl,vao);
      const texture=blur.apply(tex,active.width,active.height,radius);
      blurResult={generation:active.generation,radius,texture};
     }
     inputTexture=blurResult.texture;
    }else if(blur){blur.dispose();blur=undefined;blurResult=undefined;}
    if(canvas.width!==w)canvas.width=w;if(canvas.height!==h)canvas.height=h;
    gl.bindFramebuffer(gl.FRAMEBUFFER,null);gl.useProgram(program);gl.bindVertexArray(vao);gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,inputTexture);
    gl.viewport(0,0,w,h);
    const ratio=(w/h)/(active.width/active.height);
    gl.uniform1i(uniforms.displayEnabled,display?1:0);
    if(display){
     if(appliedDisplay!==display||!appliedGeometry||appliedGeometry[0]!==active.width||appliedGeometry[1]!==active.height||appliedGeometry[2]!==w||appliedGeometry[3]!==h){
      const nextKey=JSON.stringify([active.width,active.height,w,h,display.fit]);
      if(nextKey!==key){plan=fitPlan(active.width,active.height,w,h,display.fit);key=nextKey;}
      const [x,y]=plan;
      gl.uniform1i(uniforms.targetHeight,h);
      gl.uniform4iv(uniforms.spans,[...x.span,...y.span]);
      gl.uniform2i(uniforms.fastAxis,x.fast?1:0,y.fast?1:0);
      for(const [name,field] of [['wholeParts','whole'],['firstParts','first'],['stepParts','step'],['divisorParts','divisor']])gl.uniform4uiv(uniforms[name],[...x[field],...y[field]]);
      gl.uniform4fv(uniforms.fillColor,display.fit.background.map(n=>n/255));
      gl.uniform3f(uniforms.grade,display.grade.brightness/1000,display.grade.contrast/1000,display.grade.saturation/1000);
      appliedDisplay=display;appliedGeometry=[active.width,active.height,w,h];
     }
    }else{
     gl.uniform2f(crop,Math.min(1,ratio),Math.min(1,1/ratio));
     gl.uniform1f(gain,(1-dim)*(active.animate?0.9+0.1*Math.sin(ts/500):1));
    }
    gl.activeTexture(gl.TEXTURE1);gl.bindTexture(gl.TEXTURE_2D,incomingTexture??inputTexture);gl.activeTexture(gl.TEXTURE0);
    gl.uniform1ui(uniforms.mixWeight,weight);
    if(fade){
     if(display){
      const nextKey=JSON.stringify([fade.width,fade.height,w,h,display.fit]);
      if(nextKey!==fade.key){fade.plan=fitPlan(fade.width,fade.height,w,h,display.fit);fade.key=nextKey;
       const [x,y]=fade.plan;
       gl.uniform4iv(nextUniforms.spans,[...x.span,...y.span]);
       gl.uniform2i(nextUniforms.fastAxis,x.fast?1:0,y.fast?1:0);
       for(const [name,field] of [['wholeParts','whole'],['firstParts','first'],['stepParts','step'],['divisorParts','divisor']])gl.uniform4uiv(nextUniforms[name],[...x[field],...y[field]]);
      }
     }else{
      const ratio=(w/h)/(fade.width/fade.height);
      gl.uniform2f(nextUniforms.crop,Math.min(1,ratio),Math.min(1,1/ratio));
      gl.uniform1f(nextUniforms.gain,1-dim);
     }
    }
    // Prevent framebuffer dithering from perturbing exact integer mixed
    // RGBA8 bytes. The legacy single-source path retains its GL state.
    const dither=!!fade&&gl.isEnabled(gl.DITHER);
    if(dither)gl.disable(gl.DITHER);
    try{gl.drawArrays(gl.TRIANGLES,0,3);}
    finally{if(dither&&!gl.isContextLost())gl.enable(gl.DITHER);}
    if(gl.isContextLost()||gl.getError()!==gl.NO_ERROR)throw Error("WebGL presentation failed");
    dirty=false;
    onPresented(canvas,{generation:active.generation,timestamp:ts,...(fade?{incomingPermille:weight,incomingGeneration:fade.generation}:{})});
   }
   schedule();
  }catch(error){fault(error);}
 }
 function checkSize(x,y,limitX,limitY){
  if(!Number.isSafeInteger(x)||!Number.isSafeInteger(y)||x<1||y<1||x>limitX||y>limitY)throw RangeError("Invalid browser surface dimensions");
 }
 function validateSourceSize(x,y){checkSize(x,y,max,max);}
 let s3tc;
 function validateCompressedSourceSize(x,y,format){
  validateSourceSize(x,y);compressedByteLength(format,x,y);
  s3tc??=gl.getExtension("WEBGL_compressed_texture_s3tc");
  if(!s3tc)throw Error("S3TC unavailable; use host CPU-decoded RGBA source");
  return format==="bc1-rgba"?s3tc.COMPRESSED_RGBA_S3TC_DXT1_EXT:format==="bc2-rgba"?s3tc.COMPRESSED_RGBA_S3TC_DXT3_EXT:s3tc.COMPRESSED_RGBA_S3TC_DXT5_EXT;
 }
 async function select(load,transition){
  if(closed)return "closed";
  if(fade)return "busy";
  if(transition!==undefined)transition=checkedTransition(transition);
  const g=++generation;clearPending();
  let source;
  try{source=await load();}catch(e){if(closed)return "closed";if(g!==generation){resource({type:"stale"});return "stale";}throw e;}
  if(closed){closeBitmap(source);return "closed";}
  if(g!==generation){closeBitmap(source);resource({type:"stale"});return "stale";}
  try {
   const {width,height,pixels,bitmap,directVideo,compressed,animate=false}=source;validateSourceSize(width,height);
   if(directVideo!==undefined){
    if(transition!==undefined||bitmap!==undefined||pixels!==undefined||compressed!==undefined||animate)throw Error("Invalid direct video source");
    directReady(source);
   }
   else if(compressed!==undefined){
    if(transition!==undefined||bitmap!==undefined||pixels!==undefined||animate||!(compressed?.blocks instanceof Uint8Array)||compressed.blocks.byteLength!==compressedByteLength(compressed.format,width,height))throw RangeError("Invalid compressed source");
    const internalFormat=validateCompressedSourceSize(width,height,compressed.format);
    pending={width,height,compressed:{internalFormat,blocks:new Uint8Array(compressed.blocks)},animate:false,generation:g};
    schedule();return "accepted";
   }
   else if(bitmap){if(!(bitmap instanceof ImageBitmap)||bitmap.width!==width||bitmap.height!==height||pixels!==undefined)throw RangeError("Invalid decoded image");}
   else if(!(pixels instanceof Uint8Array)||pixels.byteLength!==width*height*4)throw RangeError("Invalid RGBA8 source");
   // Transfer decoded bitmap ownership or copy caller-held mutable byte storage.
   pending={width,height,bitmap,directVideo,pixels:bitmap||directVideo?undefined:new Uint8Array(pixels),animate:Boolean(animate),generation:g,transition};
  }catch(error){closeBitmap(source);throw error;}
  schedule();return "accepted";
 }
 // Synchronous trusted, owned RGBA frame admission. No pending load promises.
 // The caller must retain exclusive ownership until frame receipt or discard.
 function selectOwnedRgbaFrame(width,height,pixels){
  if(!enabled()||fade)throw Error("Frame renderer unavailable");
  validateSourceSize(width,height);
  if(!(pixels instanceof Uint8Array)||!(pixels.buffer instanceof ArrayBuffer)||pixels.byteOffset!==0||pixels.byteLength!==pixels.buffer.byteLength||BigInt(pixels.byteLength)!==BigInt(width)*BigInt(height)*4n)throw RangeError("Invalid owned RGBA bytes");
  const g=++generation;clearPending();pending={width,height,pixels,animate:false,generation:g};
  schedule();return g;
 }
 function setDisplay(options){if(closed)return;const next=checkedDisplay(options);if(sameDisplay(display,next))return;display=next;dirty=true;schedule();}
 function resize(width,height){if(closed)return;checkSize(width,height,viewport[0],viewport[1]);w=width;h=height;dirty=true;schedule();}
 function visibility(){
  if(!enabled()){fade?.clock.pause(performance.now());cancel();}
  else{fade?.clock.resume(performance.now());dirty=true;schedule();}
 }
 function setVisible(value){if(closed)return;visible=Boolean(value);visibility();}
 function discardPending(){if(closed)return;generation++;clearPending();}
 // Stream-only invalidation: never redraw a retired source/size generation.
 // Existing image/video/transition retain-old readiness rules are unchanged.
 function revokeOwnedFrame(){
  if(closed)return;discardPending();cancel();active=null;dirty=false;blurResult=undefined;
  blur?.dispose();blur=undefined;
  if(!gl.isContextLost()){gl.bindFramebuffer(gl.FRAMEBUFFER,null);gl.clearColor(0,0,0,0);gl.clear(gl.COLOR_BUFFER_BIT);}
 }
 function contextLost(){fault(Error("WebGL context lost"));}
 function close(){
  if(closed)return;closed=true;cancel();clearPending();active=null;
  document.removeEventListener("visibilitychange",visibility);canvas.removeEventListener("webglcontextlost",contextLost);
  blur?.dispose();blur=undefined;blurResult=undefined;releaseFade(fade);fade=undefined;
  if(!gl.isContextLost()){gl.deleteTexture(tex);gl.deleteVertexArray(vao);gl.deleteProgram(program);gl.clearColor(0,0,0,0);gl.clear(gl.COLOR_BUFFER_BIT);}
 }
 canvas.addEventListener("webglcontextlost",contextLost);document.addEventListener("visibilitychange",visibility);
 return {select,selectOwnedRgbaFrame,resize,setDisplay,setVisible,discardPending,revokeOwnedFrame,validateSourceSize,validateCompressedSourceSize,close,state:()=>({closed,generation,active:active?.generation??null,transition:fade?.generation??null,rafPending:raf!==null})};
}
