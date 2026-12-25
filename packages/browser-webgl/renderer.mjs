/** Original browser-owned WebGL2 renderer, one texture upload per accepted source.
 * Internal engine. The public factory handles checked raster decode/lifecycle.
 * Event hooks communicate resource lifecycle only, not diagnostics or timings. */
export function createBrowserRenderer(canvas,{onPresented=()=>{},onError=()=>{},onResource=()=>{},dim=0}={}){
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
 uniform sampler2D frame;
 uniform vec2 crop;
 uniform float gain;
 in vec2 uv;out vec4 color;
 void main(){vec4 c=texture(frame,(uv-0.5)*crop+0.5);color=vec4(c.rgb*gain,c.a);}
 `);
  program=gl.createProgram();if(!program)throw Error("Program allocation failed");
  gl.attachShader(program,vs);gl.attachShader(program,fs);gl.linkProgram(program);
  if(!gl.getProgramParameter(program,gl.LINK_STATUS))throw Error(gl.getProgramInfoLog(program));
  tex=gl.createTexture();vao=gl.createVertexArray();if(!tex||!vao)throw Error("Renderer allocation failed");
 } catch(error){
  if(vao)gl.deleteVertexArray(vao);if(tex)gl.deleteTexture(tex);if(program)gl.deleteProgram(program);throw error;
 } finally {if(vs)gl.deleteShader(vs);if(fs)gl.deleteShader(fs);}
 const crop=gl.getUniformLocation(program,"crop"), gain=gl.getUniformLocation(program,"gain");
 gl.useProgram(program);gl.bindVertexArray(vao);gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,tex);
 gl.uniform1i(gl.getUniformLocation(program,"frame"),0);
 gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.NEAREST);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.NEAREST);
 gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_S,gl.CLAMP_TO_EDGE);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_T,gl.CLAMP_TO_EDGE);
 const max=gl.getParameter(gl.MAX_TEXTURE_SIZE), viewport=gl.getParameter(gl.MAX_VIEWPORT_DIMS);
 let closed=false,visible=false,generation=0,active=null,pending=null,raf=null,w=canvas.width,h=canvas.height,dirty=true;
 const resource=event=>onResource(event);
 const enabled=()=>!closed&&visible&&!document.hidden;
 const closeBitmap=source=>source?.bitmap?.close();
 const clearPending=()=>{const old=pending;pending=null;closeBitmap(old);};
 const cancel=()=>{if(raf!==null){cancelAnimationFrame(raf);raf=null;}};
 const schedule=()=>{if(enabled()&&raf===null&&(pending||(active&&(active.animate||dirty))))raf=requestAnimationFrame(draw);};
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
      if(src.directVideo){
       // A lifecycle callback or visibility invalidation may retire work
       // before the GL call. Never submit that stale mutable frame.
       if(!enabled()||src.generation!==generation||!src.directVideo.frameCurrent())return;
       directReady(src);
       gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8,gl.RGBA,gl.UNSIGNED_BYTE,src.directVideo.video);
      }
      else if(src.bitmap)gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8,gl.RGBA,gl.UNSIGNED_BYTE,src.bitmap);
      else gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8,src.width,src.height,0,gl.RGBA,gl.UNSIGNED_BYTE,src.pixels);
      if(gl.getError()!==gl.NO_ERROR)throw Error("WebGL texture upload failed");
      dirty=true;active={width:src.width,height:src.height,generation:src.generation,animate:src.animate,directVideo:src.directVideo};
      resource({type:"uploaded",generation:src.generation,bytes:src.width*src.height*4});
     }
    }finally{closeBitmap(src);}
   }
   if(active&&(active.animate||dirty)){
    if(active.directVideo)directIdentity(active);
    if(canvas.width!==w)canvas.width=w;if(canvas.height!==h)canvas.height=h;
    gl.viewport(0,0,w,h);
    const ratio=(w/h)/(active.width/active.height);
    gl.uniform2f(crop,Math.min(1,ratio),Math.min(1,1/ratio));
    gl.uniform1f(gain,(1-dim)*(active.animate?0.9+0.1*Math.sin(ts/500):1));
    gl.drawArrays(gl.TRIANGLES,0,3);
    if(gl.isContextLost()||gl.getError()!==gl.NO_ERROR)throw Error("WebGL presentation failed");
    dirty=false;
    onPresented(canvas,{generation:active.generation,timestamp:ts});
   }
   schedule();
  }catch(error){fault(error);}
 }
 function checkSize(x,y,limitX,limitY){
  if(!Number.isSafeInteger(x)||!Number.isSafeInteger(y)||x<1||y<1||x>limitX||y>limitY)throw RangeError("Invalid browser surface dimensions");
 }
 function validateSourceSize(x,y){checkSize(x,y,max,max);}
 async function select(load){
  if(closed)return "closed";
  const g=++generation;clearPending();
  let source;
  try{source=await load();}catch(e){if(closed)return "closed";if(g!==generation){resource({type:"stale"});return "stale";}throw e;}
  if(closed){closeBitmap(source);return "closed";}
  if(g!==generation){closeBitmap(source);resource({type:"stale"});return "stale";}
  try {
   const {width,height,pixels,bitmap,directVideo,animate=false}=source;validateSourceSize(width,height);
   if(directVideo!==undefined){
    if(bitmap!==undefined||pixels!==undefined||animate)throw Error("Invalid direct video source");
    directReady(source);
   }
   else if(bitmap){if(!(bitmap instanceof ImageBitmap)||bitmap.width!==width||bitmap.height!==height||pixels!==undefined)throw RangeError("Invalid decoded image");}
   else if(!(pixels instanceof Uint8Array)||pixels.byteLength!==width*height*4)throw RangeError("Invalid RGBA8 source");
   // Transfer decoded bitmap ownership or copy caller-held mutable byte storage.
   pending={width,height,bitmap,directVideo,pixels:bitmap||directVideo?undefined:new Uint8Array(pixels),animate:Boolean(animate),generation:g};
  }catch(error){closeBitmap(source);throw error;}
  schedule();return "accepted";
 }
 function resize(width,height){if(closed)return;checkSize(width,height,viewport[0],viewport[1]);w=width;h=height;dirty=true;schedule();}
 function setVisible(value){if(closed)return;visible=Boolean(value);if(!enabled())cancel();else{dirty=true;schedule();}}
 function visibility(){if(!enabled())cancel();else{dirty=true;schedule();}}
 function discardPending(){if(closed)return;generation++;clearPending();}
 function contextLost(){fault(Error("WebGL context lost"));}
 function close(){
  if(closed)return;closed=true;cancel();clearPending();active=null;
  document.removeEventListener("visibilitychange",visibility);canvas.removeEventListener("webglcontextlost",contextLost);
  if(!gl.isContextLost()){gl.deleteTexture(tex);gl.deleteVertexArray(vao);gl.deleteProgram(program);gl.clearColor(0,0,0,0);gl.clear(gl.COLOR_BUFFER_BIT);}
 }
 canvas.addEventListener("webglcontextlost",contextLost);document.addEventListener("visibilitychange",visibility);
 return {select,resize,setVisible,discardPending,validateSourceSize,close,state:()=>({closed,generation,active:active?.generation??null,rafPending:raf!==null})};
}
