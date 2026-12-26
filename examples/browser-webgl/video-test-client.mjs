import {videoSurfaceFactory,createVideoSurface} from '/package/index.mjs';
const MIME='video/webm;codecs=vp8',W=320,H=180,DIM=.24;
const check=(condition,message)=>{if(!condition)throw Error(message);};
const equal=(a,b,message)=>check(JSON.stringify(a)===JSON.stringify(b),message+' '+JSON.stringify({actual:a,expected:b}));
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
const wait=async(pred,message)=>{const end=performance.now()+8000;while(performance.now()<end){if(pred())return;await sleep(20)}throw Error(message);};
async function syntheticVideo(){
 check(typeof MediaRecorder==='function'&&MediaRecorder.isTypeSupported(MIME),'native VP8 recording unavailable');
 const source=document.createElement('canvas');source.width=W;source.height=H;
 // A detached canvas can produce only a WebM header on some Chromium hosts.
 // Attach and paint the original synthetic source during the real recording.
 document.body.append(source);
 const chunks=[];let recorder,stream;
 try{
  const ctx=source.getContext('2d',{alpha:false});
  // Original color patches and one moving stripe. No audio track, microphone or input media.
  const paint=i=>{
   ctx.fillStyle='rgb(180,35,20)';ctx.fillRect(0,0,W,H);
   ctx.fillStyle='rgb(30,75,210)';ctx.fillRect(W/2,0,W/2,H);
   ctx.fillStyle=i%2?'white':'black';ctx.fillRect((i*9)%(W-20),H*.8,20,H*.2);
  };
  paint(0);stream=source.captureStream(0);const [track]=stream.getVideoTracks();
  check(track&&typeof track.requestFrame==='function'&&stream.getAudioTracks().length===0,'silent native capture unavailable');
  recorder=new MediaRecorder(stream,{mimeType:MIME,videoBitsPerSecond:1_000_000});
  const stopped=new Promise((yes,no)=>{recorder.onstop=yes;recorder.onerror=e=>no(e.error||Error('recorder error'));});
  recorder.ondataavailable=e=>{if(e.data.size)chunks.push(e.data)};
  recorder.start();const start=performance.now();
  for(let i=0;i<60;i++){
   await sleep(Math.max(0,start+i*1000/20-performance.now()));
   paint(i);track.requestFrame();
  }
  await sleep(50);recorder.stop();await stopped;
  const blob=new Blob(chunks,{type:recorder.mimeType});
  check(blob.type===MIME&&blob.size>0,'nonempty native VP8 WebM recording required');
  return blob;
 }finally{try{if(recorder&&recorder.state!=='inactive')recorder.stop();}finally{stream?.getTracks().forEach(t=>t.stop());source.remove();}}
}
async function verifySyntheticVideo(blob){
 // The test input must be browser-decodable before entering the SDK, not
 // merely a nonempty Blob or declared MIME. Never use a different input.
 const video=document.createElement('video'),url=URL.createObjectURL(blob);
 try{
  video.defaultMuted=true;video.muted=true;video.volume=0;video.playsInline=true;video.preload='auto';
  video.src=url;video.load();
  await wait(()=>video.readyState>=HTMLMediaElement.HAVE_CURRENT_DATA||video.error,'independent synthetic VP8 first frame');
  check(!video.error,'independent synthetic VP8 decode failed: '+video.error?.code);
  check(video.videoWidth===W&&video.videoHeight===H&&video.currentSrc===url&&video.srcObject===null&&video.muted&&video.volume===0,'independent synthetic VP8 metadata');
  independentDecoded=[pixelAt(video,Math.floor(W/4),Math.floor(H/4)),pixelAt(video,Math.floor(3*W/4),Math.floor(H/4))];
  verifyDecodedPatch(independentDecoded[0],[180,35,20,255],'independent red');verifyDecodedPatch(independentDecoded[1],[30,75,210,255],'independent blue');
 }finally{try{video.pause();video.removeAttribute('src');video.load();}finally{URL.revokeObjectURL(url);video.remove();}}
}
const events={urls:0,revokes:0,plays:0,callbacks:0,decodes:0,uploads:0,directUploads:0,deletes:0,blurPasses:0,blurStorage:0};
const created=new Set(),revoked=new Set(),snapshots=new Map(),uploadedSnapshots=new WeakSet(),sampleByCanvas=new WeakMap();
const mediaDiagnostics=[];let recorded=null;
const colorWitness={snapshot:{samples:0,maxDelta:0},direct:{samples:0,maxDelta:0}};let independentDecoded;
let heldBitmap=null,holdBitmap=false,heldPlay=null,holdPlay=false,holdRaf=false,heldRaf=null,lastDirectUploadCallback=0,holdVideoCallback=false,heldVideoCallback=null;
const original={decode:globalThis.createImageBitmap.bind(globalThis),url:URL.createObjectURL.bind(URL),revoke:URL.revokeObjectURL.bind(URL),
 play:HTMLMediaElement.prototype.play,rvfc:HTMLVideoElement.prototype.requestVideoFrameCallback,
 upload:WebGL2RenderingContext.prototype.texImage2D,drop:WebGL2RenderingContext.prototype.deleteTexture,draw:WebGL2RenderingContext.prototype.drawArrays,storage:WebGL2RenderingContext.prototype.texStorage2D,raf:globalThis.requestAnimationFrame.bind(globalThis),
 createElement:document.createElement,createDescriptor:Object.getOwnPropertyDescriptor(document,"createElement")};
function pixelAt(drawable,x,y){
 const c=document.createElement('canvas');c.width=c.height=1;
 const ctx=c.getContext('2d',{willReadFrequently:true});ctx.drawImage(drawable,x,y,1,1,0,0,1,1);
 return [...ctx.getImageData(0,0,1,1).data];
}
// Separate source-quality precondition for this intentionally lossy native VP8
// fixture. The prior [141,27,21] presentation corresponds to source values up
// to about [185,36,28] vs painted [180,35,20]. This new independent check
// bounds decoded source drift; the shader/output comparison retains <=2.
function verifyDecodedPatch(actual,nominal,label){
 check(actual[3]===255&&actual.slice(0,3).every((v,i)=>Math.abs(v-nominal[i])<=8),label+' VP8 decoded fixture color '+JSON.stringify({actual,nominal}));
}
function readPacked(gl,framebuffer,x,y,width=1,height=1){
 const prev=gl.getParameter(gl.READ_FRAMEBUFFER_BINDING),read=gl.getParameter(gl.READ_BUFFER),pack=gl.getParameter(gl.PIXEL_PACK_BUFFER_BINDING);
 const settings=[gl.PACK_ALIGNMENT,gl.PACK_ROW_LENGTH,gl.PACK_SKIP_PIXELS,gl.PACK_SKIP_ROWS].map(name=>[name,gl.getParameter(name)]);
 const out=new Uint8Array(width*height*4);
 try{
  gl.bindFramebuffer(gl.READ_FRAMEBUFFER,framebuffer);gl.bindBuffer(gl.PIXEL_PACK_BUFFER,null);
  for(const [name] of settings)gl.pixelStorei(name,name===gl.PACK_ALIGNMENT?1:0);
  gl.readBuffer(framebuffer?gl.COLOR_ATTACHMENT0:gl.BACK);
  gl.readPixels(x,y,width,height,gl.RGBA,gl.UNSIGNED_BYTE,out);
 }finally{for(const [name,value] of settings)gl.pixelStorei(name,value);gl.bindBuffer(gl.PIXEL_PACK_BUFFER,pack);gl.bindFramebuffer(gl.READ_FRAMEBUFFER,prev);gl.readBuffer(read);}
 return out;
}
function withSourceTexture(witness,callback){
 const {gl,texture}=witness;check(gl.isTexture(texture),'source texture witness must be live');
 const prev=gl.getParameter(gl.READ_FRAMEBUFFER_BINDING),read=gl.getParameter(gl.READ_BUFFER),fbo=gl.createFramebuffer();check(fbo,'source witness framebuffer');
 try{
  gl.bindFramebuffer(gl.READ_FRAMEBUFFER,fbo);gl.framebufferTexture2D(gl.READ_FRAMEBUFFER,gl.COLOR_ATTACHMENT0,gl.TEXTURE_2D,texture,0);
  check(gl.checkFramebufferStatus(gl.READ_FRAMEBUFFER)===gl.FRAMEBUFFER_COMPLETE,'source texture witness framebuffer incomplete');
  return callback((x,y,w=1,h=1)=>readPacked(gl,fbo,x,y,w,h));
 }finally{gl.bindFramebuffer(gl.READ_FRAMEBUFFER,prev);gl.readBuffer(read);gl.deleteFramebuffer(fbo);}
}
// Independent pixel-center fit mapping for the small synthetic test extents.
function sourcePoint(size,display,x,y){
 let sx=size.width/W,sy=size.height/H,ax=0.5,ay=0.5;
 if(display){ax=display.fit.anchor.horizontal/1000;ay=display.fit.anchor.vertical/1000;const mode=display.fit.mode;if(mode==='native')sx=sy=1;else if(mode==='cover')sx=sy=Math.max(sx,sy);else if(mode==='contain')sx=sy=Math.min(sx,sy);}
 else sx=sy=Math.max(sx,sy);
 const u=(x+0.5-(size.width-W*sx)*ax)/sx,v=(y+0.5-(size.height-H*sy)*ay)/sy;
 return u>=0&&u<W&&v>=0&&v<H?[Math.floor(u),Math.floor(v)]:null;
}
function sourcePixel(read,x,y,radius){
 if(!radius)return [...read(x,y)];
 const left=Math.max(0,x-radius),top=Math.max(0,y-radius),right=Math.min(W,x+radius+1),bottom=Math.min(H,y+radius+1),raw=read(left,top,right-left,bottom-top),n=raw.length/4,sums=[0,0,0,0];
 for(let i=0;i<raw.length;i+=4){for(let c=0;c<3;c++)sums[c]+=raw[i+c]*raw[i+3];sums[3]+=raw[i+3];}
 const a=Math.floor((sums[3]+Math.floor(n/2))/n);return a?[...sums.slice(0,3).map(v=>Math.floor((v+Math.floor(sums[3]/2))/sums[3])),a]:[0,0,0,0];
}
function instrument(){
 // Record factual metadata/error before the SDK handler retires its element.
 // Observe only the generated local fixture, without changing media behavior.
 document.createElement=function(...args){
  const node=Reflect.apply(original.createElement,this,args);
  if(node instanceof HTMLVideoElement)for(const event of ['loadedmetadata','error'])node.addEventListener(event,()=>{
   mediaDiagnostics.push({event,width:node.videoWidth,height:node.videoHeight,readyState:node.readyState,networkState:node.networkState,
    srcMatches:node.src===node.currentSrc,muted:node.muted,volume:node.volume,errorCode:node.error?.code??null});
  });
  return node;
 };
 URL.createObjectURL=blob=>{const url=original.url(blob);created.add(url);events.urls++;return url;};
 URL.revokeObjectURL=url=>{if(created.has(url)){revoked.add(url);events.revokes++;}return original.revoke(url);};
 HTMLMediaElement.prototype.play=function(...args){
  events.plays++;const pending=original.play.apply(this,args);
  if(!holdPlay)return pending;
  holdPlay=false;
  return pending.then(()=>new Promise(resolve=>{heldPlay={video:this,release:resolve};}));
 };
 HTMLVideoElement.prototype.requestVideoFrameCallback=function(cb){
  return original.rvfc.call(this,(now,meta)=>{events.callbacks++;if(holdVideoCallback){holdVideoCallback=false;heldVideoCallback=()=>cb(now,meta);return;}cb(now,meta);});
 };
 globalThis.createImageBitmap=async(source,...args)=>{
  const bitmap=await original.decode(source,...args);
  if(!(source instanceof HTMLVideoElement))return bitmap;
  events.decodes++;
  const pixel=pixelAt(bitmap,Math.floor(W/4),Math.floor(H/4));
  snapshots.set(bitmap,pixel);
  if(holdBitmap){holdBitmap=false;return new Promise(resolve=>{heldBitmap={bitmap,release:()=>resolve(bitmap)};});}
  return bitmap;
 };
 WebGL2RenderingContext.prototype.texImage2D=function(...args){
  const bitmap=args.at(-1),snapshot=snapshots.has(bitmap),direct=bitmap instanceof HTMLVideoElement;
  const canvas2d=snapshot?snapshots.get(bitmap):direct?pixelAt(bitmap,Math.floor(W/4),Math.floor(H/4)):undefined;
  const result=original.upload.apply(this,args);
  if(snapshot||direct){
   if(snapshot){uploadedSnapshots.add(bitmap);events.uploads++;}else{events.directUploads++;lastDirectUploadCallback=events.callbacks;}
   // Record actual texture binding after successful native submission. Do not
   // consume GL errors; the production renderer proves acceptance before onFrame.
   sampleByCanvas.set(this.canvas,{gl:this,texture:this.getParameter(this.TEXTURE_BINDING_2D),canvas2d,mode:direct?'direct':'snapshot'});
  }
  return result;
 };
 WebGL2RenderingContext.prototype.drawArrays=function(...args){if(this.getParameter(this.FRAMEBUFFER_BINDING))events.blurPasses++;return original.draw.apply(this,args);};
 WebGL2RenderingContext.prototype.texStorage2D=function(...args){events.blurStorage++;return original.storage.apply(this,args);};
 WebGL2RenderingContext.prototype.deleteTexture=function(texture){if(texture)events.deletes++;return original.drop.call(this,texture);};
 globalThis.requestAnimationFrame=callback=>original.raf(ts=>{
  if(holdRaf&&events.callbacks>lastDirectUploadCallback){holdRaf=false;heldRaf={callbackSequence:events.callbacks,release:()=>callback(ts)};return;}
  callback(ts);
 });
}
function restore(){
 if(original.createDescriptor)Object.defineProperty(document,"createElement",original.createDescriptor);else delete document.createElement;
 globalThis.createImageBitmap=original.decode;URL.createObjectURL=original.url;URL.revokeObjectURL=original.revoke;
 HTMLMediaElement.prototype.play=original.play;HTMLVideoElement.prototype.requestVideoFrameCallback=original.rvfc;
 WebGL2RenderingContext.prototype.texImage2D=original.upload;WebGL2RenderingContext.prototype.deleteTexture=original.drop;WebGL2RenderingContext.prototype.drawArrays=original.draw;WebGL2RenderingContext.prototype.texStorage2D=original.storage;globalThis.requestAnimationFrame=original.raf;
}
function make(source,mode,expectedPixel,observe,playback){
 const canvas=document.createElement('canvas');document.body.append(canvas);
 const controller=new AbortController(),frames=[],errors=[];let display;
 const port=videoSurfaceFactory.create({canvas,source,dim:DIM,mode,playback,signal:controller.signal,onFrame(size){
  const now=performance.now();
  const witness=sampleByCanvas.get(canvas);check(witness,'presented callback requires actual current uploaded video source');
  check(canvas===witness.gl.canvas&&canvas.width===size.width&&canvas.height===size.height,'exact reported frame dimensions and GL owner');
  const x=Math.floor(size.width/4),y=Math.floor(size.height/4),point=sourcePoint(size,display,x,y);
  const actual=[...readPacked(witness.gl,null,x,size.height-1-y)];
  let input,red,blue;
  withSourceTexture(witness,read=>{
   red=[...read(Math.floor(W/4),Math.floor(H/4))];blue=[...read(Math.floor(3*W/4),Math.floor(H/4))];
   verifyDecodedPatch(red,[180,35,20,255],'native GL red');verifyDecodedPatch(blue,[30,75,210,255],'native GL blue');
   input=point?sourcePixel(read,...point,display?.blurRadius??0):display.fit.background;
  });
  const expected=expectedPixel?expectedPixel(input):input.map((v,i)=>i===3?v:Math.round(v*(1-DIM)));
  check(actual.every((v,i)=>Math.abs(v-expected[i])<=2),'native GL source/grade mismatch '+JSON.stringify({actual,expected,input,canvas2d:witness.canvas2d,red,point}));
  const row=colorWitness[witness.mode],delta=Math.max(...red.map((v,i)=>Math.abs(v-witness.canvas2d[i])));row.samples++;
  if(delta>row.maxDelta){row.maxDelta=delta;row.pair={canvas2d:witness.canvas2d,glSource:red,gradeInput:input,actual,expected};}
  observe?.(canvas,size,now);frames.push({serial:size.serial,width:size.width,height:size.height,pixel:actual});
 },onError(error){errors.push(String(error));}});
 const setDisplay=port.setDisplay;port.setDisplay=options=>{setDisplay(options);display=options;};
 return {canvas,controller,frames,errors,port,dispose(){port.dispose();canvas.remove();}};
}
const size=(serial,width=240,height=240)=>({serial,width,height,dpr:1});
const ownedVideo=()=>document.querySelector('video');
const counts=()=>({...events});
const allClosed=()=>[...snapshots.keys()].every(b=>b.width===0&&b.height===0);
const noExtra=(before,after,message)=>equal(after,before,message);

async function directProof(source){
 // Same immutable locally generated Blob as the snapshot path. Explicit
 // direct mode has no ImageBitmap dependency or silent fallback.
 const decode=globalThis.createImageBitmap;
 globalThis.createImageBitmap=undefined;
 const start=counts(),owner=make({...source,id:'direct'},'direct');lastDirectUploadCallback=events.callbacks;
 const directWork=o=>({frames:o.frames.length,uploads:events.directUploads,callbacks:events.callbacks,decodes:events.decodes});
 const releaseRaf=()=>{const held=heldRaf;heldRaf=null;held?.release();};
 const arm=async o=>{
  const before=directWork(o);holdRaf=true;
  await wait(()=>heldRaf||o.errors.length,'hold real pending direct frame before renderer RAF');
  check(!o.errors.length,'direct pending error '+o.errors[0]);
  const after=directWork(o);
  check(heldRaf.callbackSequence>lastDirectUploadCallback&&after.uploads===before.uploads,'held direct frame must follow real RVFC before GL submission');
  return after;
 };
 let positive;
 try{
  owner.port.resize(size(1));await sleep(100);noExtra(start,counts(),'direct idle has no resources');
  owner.port.setVisible(true);
  await wait(()=>owner.frames.length>=3||owner.errors.length,'first actual direct frame');
  check(!owner.errors.length,'direct upload failed '+owner.errors[0]);
  const player=ownedVideo();
  check(player&&player.muted&&player.volume===0&&player.loop,'muted direct playback');
  equal(events.decodes,start.decodes,'direct mode does not snapshot');
  const held=await arm(owner);owner.port.setVisible(false);
  const hiddenTime=player.currentTime;releaseRaf();lastDirectUploadCallback=events.callbacks;
  await sleep(350);equal(directWork(owner),held,'direct pending frame retired by hide');
  check(player.paused&&player.currentTime===hiddenTime,'direct hidden playhead unchanged');
  owner.port.setVisible(true);
  await wait(()=>events.directUploads>held.uploads&&owner.frames.length>held.frames||owner.errors.length,'direct resumed fresh upload');
  check(!owner.errors.length&&ownedVideo()===player,'direct same owner resume');
  owner.port.resize(size(2,320,180));owner.port.resize(size(1));
  await wait(()=>owner.frames.at(-1)?.serial===2||owner.errors.length,'direct exact resize');
  check(!owner.errors.length,'direct resize failed '+owner.errors[0]);
  const pending=await arm(owner);
  owner.controller.abort();releaseRaf();lastDirectUploadCallback=events.callbacks;
  await sleep(150);equal(directWork(owner),pending,'pending direct frame retired by abort');
  check(!ownedVideo()&&player.paused&&!player.isConnected&&player.getAttribute('src')===null,'direct owner disposed');
  equal([events.urls-start.urls,events.revokes-start.revokes,events.deletes-start.deletes],[1,1,1],'exact direct owner resource disposal');
  equal(events.decodes,start.decodes,'direct path remains snapshot-free');
  owner.port.resize(size(3));owner.port.setVisible(true);await sleep(100);equal(directWork(owner),pending,'direct retired owner cannot restart');
  positive={frames:owner.frames.length,first:owner.frames[0],last:owner.frames.at(-1),uploads:events.directUploads-start.directUploads,decodes:events.decodes-start.decodes,hideRetired:true,abortRetired:true};
 }finally{owner.dispose();holdRaf=false;releaseRaf();}
 const negatives=[];
 // Replace the SDK-owned media URL AFTER the real queued direct frame has
 // been admitted but BEFORE the held renderer RAF performs the GL submission.
 // Do not wait for browser metadata events: the renderer itself must reject.
 const beforeReplace=counts(),replace=make({...source,id:'replace-direct'},'direct');
 let alternate;
 try{
  lastDirectUploadCallback=events.callbacks;replace.port.resize(size(1));holdRaf=true;replace.port.setVisible(true);
  await wait(()=>heldRaf||replace.errors.length,'direct replacement pending upload');
  check(!replace.errors.length&&events.callbacks>beforeReplace.callbacks&&events.directUploads===beforeReplace.directUploads,'direct replacement held before upload');
  const player=ownedVideo();alternate=original.url(source.blob);player.src=alternate;
  releaseRaf();
  check(replace.errors.length===1&&/identity changed/i.test(replace.errors[0]),'renderer rejected mutable source identity at GL boundary');
  equal([events.directUploads,events.decodes],[beforeReplace.directUploads,beforeReplace.decodes],'replaced direct source no upload or snapshot');
  check(!ownedVideo(),'replaced direct owner released');
  negatives.push(replace.errors[0]);
 }finally{replace.dispose();holdRaf=false;releaseRaf();if(alternate)original.revoke(alternate);}
 // Real GL call capability failure is terminal. Simulate only the direct
 // submission rejection, with correct ready video, not a fake success path.
 const previousUpload=WebGL2RenderingContext.prototype.texImage2D;
 let rejected=0;
 WebGL2RenderingContext.prototype.texImage2D=function(...args){
  if(args.at(-1) instanceof HTMLVideoElement){rejected++;throw Error('fixture direct texture unavailable');}
  return previousUpload.apply(this,args);
 };
 const beforeFailure=counts(),failed=make({...source,id:'unavailable-direct'},'direct');
 try{
  failed.port.resize(size(1));failed.port.setVisible(true);
  await wait(()=>failed.errors.length>0,'explicit direct texture failure');
  equal(rejected,1,'no implicit retry of unavailable direct upload');
  equal([failed.frames.length,events.decodes,events.directUploads],[0,beforeFailure.decodes,beforeFailure.directUploads],'no snapshot fallback');
  failed.port.setVisible(false);failed.port.setVisible(true);await sleep(100);
  equal(rejected,1,'failed direct owner is terminal');check(!ownedVideo(),'failed direct owner released');
  negatives.push(failed.errors[0]);
 }finally{failed.dispose();WebGL2RenderingContext.prototype.texImage2D=previousUpload;globalThis.createImageBitmap=decode;}
 return {positive,negatives};
}

// Deliberately hold a genuine native frame callback before forwarding it to
// the SDK. Settings redraw only the already-owned texture, independently of
// source decode/presentation. Both explicit modes use the same local clip.
async function videoDisplayProof(source,mode){
 const display=(brightness,contrast,saturation,fit='cover')=>({fit:{mode:fit,anchor:{horizontal:0,vertical:500},background:[0,0,0,0]},grade:{brightness,contrast,saturation}});
 function grade(input,g){
  const b=BigInt(g.brightness),ct=BigInt(g.contrast),st=BigInt(g.saturation),[r,gc,blue,a]=input.map(BigInt),luma=(54n*r+183n*gc+19n*blue+128n)/256n;
  return [r,gc,blue].map(v=>{const sat=luma*1000n+(v-luma)*st,con=255000000n+(2n*sat-255000n)*ct;
   const val=con*(1000n-(b<0n?-b:b))+(b>0n?b:0n)*255n*2000000n;return Math.max(0,Math.min(255,Number((val+1000000000n)/2000000000n)));}).concat(Number(a));
 }
 let selected;
 const start=counts(),owner=make({...source,id:'display-'+mode},mode,input=>selected?grade(input,selected.grade):input.map((x,i)=>i===3?x:Math.round(x*(1-DIM))));
 const release=()=>{const held=heldVideoCallback;heldVideoCallback=null;held?.();};
 try{
  owner.port.resize(size(1));owner.port.setVisible(true);
  await wait(()=>owner.frames.length>=2||owner.errors.length,'video settings initial legacy frame');check(!owner.errors.length,'video initial error '+owner.errors[0]);
  const player=ownedVideo();holdVideoCallback=true;
  await wait(()=>heldVideoCallback||owner.errors.length,'held native callback before live display change');check(!owner.errors.length,'native hold error');
  const before=counts(),frames=owner.frames.length;
  selected=display(240,650,0,'contain');owner.port.setDisplay(display(-500,1000,1000));owner.port.setDisplay(selected);
  await wait(()=>owner.frames.length>frames||owner.errors.length,'settings-only redraw of retained texture');check(!owner.errors.length,'settings redraw error '+owner.errors[0]);
  equal(owner.frames.length,frames+1,'coalesced video settings redraw');noExtra(before,counts(),'display settings do not allocate, decode, upload, play or request another native callback');
  check(ownedVideo()===player,'retained exact video owner');
  owner.port.setDisplay(selected);await sleep(80);equal(owner.frames.length,frames+1,'identical display controls do not redraw');
  let invalid=false;try{owner.port.setDisplay(display(1001,1000,1000))}catch{invalid=true;}check(invalid,'invalid video grade rejected');
  noExtra(before,counts(),'invalid display controls retain owner');
  owner.port.setVisible(false);const hidden=counts(),hiddenFrames=owner.frames.length;
  selected=display(-130,1000,1000,'stretch');owner.port.setDisplay(selected);release();await sleep(150);
  noExtra(hidden,counts(),'hidden display update has no work');equal(owner.frames.length,hiddenFrames,'hidden display has no frame');
  owner.port.setVisible(true);await wait(()=>owner.frames.length>hiddenFrames||owner.errors.length,'fresh graded video after visibility');check(!owner.errors.length,'resume display error '+owner.errors[0]);
  check(ownedVideo()===player,'settings preserved across hide/resume');
  equal([events.urls-start.urls,events.revokes-start.revokes],[1,0],'one video URL after live display updates');
  owner.controller.abort();owner.port.setDisplay({});const retired=counts();await sleep(100);noExtra(retired,counts(),'retired display owner inert');
  equal([events.urls-start.urls,events.revokes-start.revokes,events.deletes-start.deletes],[1,1,1],'exact video display owner cleanup');
  return {mode,retainedRedraw:true,hiddenInert:true,ownerUnchanged:true};
 }finally{owner.dispose();holdVideoCallback=false;release();}
}

// Real held-frame blur applies to the already accepted texture in both video
// modes. Compare a nonuniform edge against the exact previously presented
// ungraded frame; no changes to native media/decode/upload admission.
async function videoBlurProof(source,mode){
 const display=radius=>({fit:{mode:'stretch',anchor:{horizontal:500,vertical:500},background:[0,0,0,0]},grade:{brightness:0,contrast:1000,saturation:1000},blurRadius:radius});
 let edge,selected=0;const start=counts();
 const owner=make({...source,id:'blur-'+mode},mode,input=>input,(canvas)=>{const gl=canvas.getContext('webgl2'),p=new Uint8Array(3*3*4);gl.readPixels(W/2-1,H/2-1,3,3,gl.RGBA,gl.UNSIGNED_BYTE,p);edge=p;});
 const release=()=>{const held=heldVideoCallback;heldVideoCallback=null;held?.();};
 try{
  owner.port.setDisplay(display(0));owner.port.resize(size(1,W,H));owner.port.setVisible(true);await wait(()=>owner.frames.length>=2||owner.errors.length,'initial unblurred video frame');check(!owner.errors.length,owner.errors[0]);
  holdVideoCallback=true;await wait(()=>heldVideoCallback||owner.errors.length,'held native callback before blur');check(!owner.errors.length,owner.errors[0]);
  const player=ownedVideo(),raw=edge.slice(),before=counts(),frames=owner.frames.length;
  const sums=[0,0,0,0];for(let i=0;i<raw.length;i+=4){for(let c=0;c<3;c++)sums[c]+=raw[i+c]*raw[i+3];sums[3]+=raw[i+3];}
  const alpha=Math.floor((sums[3]+4)/9),expected=alpha?[...sums.slice(0,3).map(v=>Math.floor((v+Math.floor(sums[3]/2))/sums[3])),alpha]:[0,0,0,0];
  check(expected.some((v,i)=>v!==raw[16+i]),'nonuniform source edge must change');
  selected=1;owner.port.setDisplay(display(selected));await wait(()=>owner.frames.length>frames||owner.errors.length,'blurred retained frame');check(!owner.errors.length,owner.errors[0]);
  equal([...edge.subarray(16,20)],expected,'actual retained edge exact clipped blur');equal(owner.frames.length,frames+1,'one settings-only blur redraw');
  equal(counts(),{...before,blurPasses:before.blurPasses+2,blurStorage:before.blurStorage+2},'blur does not replay native media or upload source');check(ownedVideo()===player,'same video owner');
  owner.port.setVisible(false);const hidden=counts(),hiddenFrames=owner.frames.length;selected=2;owner.port.setDisplay(display(selected));release();await sleep(150);noExtra(hidden,counts(),'hidden radius update records only');equal(owner.frames.length,hiddenFrames,'hidden radius update no presentation');
  owner.port.setVisible(true);await wait(()=>owner.frames.length>hiddenFrames||owner.errors.length,'fresh blurred video after visibility');check(!owner.errors.length,owner.errors[0]);check(ownedVideo()===player,'same video after resume');check(events.blurPasses>hidden.blurPasses,'new source recomputes blur');equal(events.blurStorage,start.blurStorage+2,'reuses same direct blur scratch');
  owner.controller.abort();const retired=counts();await sleep(100);noExtra(retired,counts(),'aborted blur owner inert');equal([events.urls-start.urls,events.revokes-start.revokes,events.deletes-start.deletes],[1,1,3],'exact video blur resources released');
  return {mode,retainedEdge:true,hiddenInert:true,ownerUnchanged:true,sourceUploadReused:true};
 }finally{owner.dispose();holdVideoCallback=false;release();}
}

// Native rVFC candidates are sampled before any costly snapshot/upload. We
// distinguish accepted fresh texture frames from explicit retained redraws.
async function videoPacingProof(source,mode){
 const cap=fps=>({mode:"atMost",fps}),uploadCount=()=>mode==="snapshot"?events.uploads:events.directUploads;
 const start=counts(),accepted=[];let lastUpload=uploadCount();
 const owner=make({...source,id:'pacing-'+mode},mode,undefined,(_canvas,_size,now)=>{
  if(uploadCount()!==lastUpload){equal(uploadCount(),lastUpload+1,'one fresh upload per frame');lastUpload=uploadCount();accepted.push(now);}
 },cap(2));
 const release=()=>{const held=heldVideoCallback;heldVideoCallback=null;held?.();};
 // 1 ms allowance only for observing the callback after the internal timestamp.
 const gap=(a,b)=>{check(b-a>=499,'accepted fresh presentation ceiling '+(b-a));};
 try{
  owner.port.resize(size(1));
  owner.port.setPlayback(cap(2));await sleep(100);noExtra(start,counts(),'idle pacing creates no resource');
  let invalid=false;try{owner.port.setPlayback(cap(0));}catch{invalid=true;}check(invalid,'invalid zero rate is rejected');
  owner.port.setVisible(true);await wait(()=>accepted.length>=3||owner.errors.length,'capped native frame sequence');check(!owner.errors.length,owner.errors[0]);
  const player=ownedVideo();check(player&&player.playbackRate===1&&!player.paused,'rate does not change native playhead pace');
  // Freeze one real callback so all preceding work is known settled.
  holdVideoCallback=true;await wait(()=>heldVideoCallback||owner.errors.length,'held native callback at capped rate');check(!owner.errors.length,owner.errors[0]);
  const capped=accepted.slice();for(let i=1;i<capped.length;i++)gap(capped[i-1],capped[i]);
  check(events.callbacks-start.callbacks-1>capped.length,'native candidates exceed accepted capped frames');
  equal(uploadCount()-(mode==="snapshot"?start.uploads:start.directUploads),capped.length,'no dropped-candidate upload');
  equal(events.decodes-start.decodes,mode==="snapshot"?capped.length:0,'no dropped-candidate snapshot');
  const before=counts(),frames=owner.frames.length;
  // Source mode reuses the exact player/texture and the held native offer.
  owner.port.setPlayback({mode:"source"});noExtra(before,counts(),'rate change alone has no work');
  release();await wait(()=>accepted.length>=capped.length+3||owner.errors.length,'source mode fresh frames');check(!owner.errors.length,owner.errors[0]);
  // Tighten after the old source mode has actually admitted a candidate,
  // not merely while its native callback is waiting for admission.
  if(mode==="snapshot"){holdBitmap=true;await wait(()=>heldBitmap||owner.errors.length,'admitted decoded bitmap before tightening');}
  else {holdRaf=true;await wait(()=>heldRaf||owner.errors.length,'admitted direct renderer RAF before tightening');}
  check(!owner.errors.length,owner.errors[0]);
  const witness=accepted.at(-1),previousCount=accepted.length,priorUploads=uploadCount(),priorFrames=owner.frames.length;
  check(performance.now()-witness<1000,'test precondition: pending candidate precedes tightened interval');
  const pendingBitmap=heldBitmap?.bitmap;
  if(mode==="direct")check(heldRaf.callbackSequence>lastDirectUploadCallback,'direct candidate held before texture submission');
  holdVideoCallback=true;const priorPlay=events.plays;
  owner.port.setPlayback(cap(1));
  if(mode==="snapshot"){heldBitmap.release();heldBitmap=null;await wait(()=>pendingBitmap.width===0&&pendingBitmap.height===0,'retired tightened bitmap closed');check(!uploadedSnapshots.has(pendingBitmap),'retired bitmap never uploaded');}
  else {const held=heldRaf;heldRaf=null;held.release();}
  await wait(()=>heldVideoCallback||owner.errors.length,'next native callback after retired candidate');check(!owner.errors.length,owner.errors[0]);
  equal(uploadCount(),priorUploads,'tightened admitted candidate never uploads');
  equal(owner.frames.length,priorFrames,'tightened admitted candidate never presents');
  const retained=counts();
  owner.port.setDisplay({fit:{mode:"cover",anchor:{horizontal:500,vertical:500},background:[0,0,0,0]},grade:{brightness:-240,contrast:1000,saturation:1000}});
  await wait(()=>owner.frames.length>priorFrames||owner.errors.length,'retained texture redraw after pending retirement');
  check(!owner.errors.length,owner.errors[0]);equal(owner.frames.length,priorFrames+1,'retained texture remains presentable');noExtra(retained,counts(),'retained redraw does not reupload or restart video');
  equal(accepted.length,previousCount,'retained redraw does not create pacing witness');equal(events.plays,priorPlay,'tightening preserves playback');
  release();await wait(()=>accepted.length>previousCount||owner.errors.length,'tightened rate fresh frame');check(!owner.errors.length,owner.errors[0]);check(accepted.at(-1)-witness>=999,'fresh acceptance remains below tightened ceiling');
  holdVideoCallback=true;await wait(()=>heldVideoCallback||owner.errors.length,'held native callback before hidden');check(!owner.errors.length,owner.errors[0]);
  const last=accepted.at(-1),hiddenFrames=accepted.length;
  owner.port.setVisible(false);const hidden=counts();
  owner.port.setPlayback(cap(3));owner.port.setPlayback(cap(2));release();await sleep(150);
  noExtra(hidden,counts(),'hidden rate changes and late callbacks inert');equal(accepted.length,hiddenFrames,'hidden no fresh presentation');
  owner.port.setVisible(true);await wait(()=>accepted.length>=hiddenFrames+2||owner.errors.length,'fresh capped resume');check(!owner.errors.length,owner.errors[0]);
  gap(last,accepted[hiddenFrames]);gap(accepted[hiddenFrames],accepted[hiddenFrames+1]);
  check(ownedVideo()===player&&owner.frames.length>=frames,'same live player across rate and visibility changes');
  equal([events.urls-start.urls,events.revokes-start.revokes],[1,0],'one owner URL throughout pacing');
  owner.controller.abort();owner.port.setPlayback(cap(0));const retired=counts();await sleep(100);noExtra(retired,counts(),'retired rate setter inert');
  equal([events.urls-start.urls,events.revokes-start.revokes,events.deletes-start.deletes],[1,1,1],'pacing owner release');
  return {mode,cappedFrames:capped.length,candidateDropped:true,rateCeiling:true,pendingRetired:true,retainedRedraw:true,hiddenInert:true,ownerUnchanged:true};
 }finally{owner.dispose();holdVideoCallback=false;holdBitmap=false;holdRaf=false;release();heldBitmap?.release();heldBitmap=null;heldRaf?.release();heldRaf=null;}
}

try{
 const blob=await syntheticVideo();recorded={bytes:blob.size,mime:blob.type};await verifySyntheticVideo(blob);
 check(videoSurfaceFactory.apiVersion===1&&videoSurfaceFactory.create===createVideoSurface,'actual package export');
 check(typeof original.rvfc==='function'&&typeof HTMLVideoElement.prototype.cancelVideoFrameCallback==='function','native frame callback unavailable');
 instrument();
 const source=Object.freeze({kind:'video',id:'local-synthetic',revision:1,mime:MIME,width:W,height:H,blob});
 const a=make(source);
 let positive;
 try{
  const idle=counts();
  a.port.setVisible(true);await sleep(100);
  noExtra(idle,counts(),'no sized owner, no work');check(!ownedVideo(),'no idle media element');
  a.port.setVisible(false);a.port.resize(size(1));await sleep(100);
  noExtra(idle,counts(),'hidden owner must remain inert');
  // Delay only completion of a real browser play() Promise, then hide/resume
  // before releasing it. The stale completion must not pause newer visibility.
  holdPlay=true;a.port.setVisible(true);
  await wait(()=>heldPlay||a.errors.length,'actual play promise hold');
  check(!a.errors.length&&heldPlay,'video startup before play: '+a.errors[0]);
  const v=heldPlay.video;
  check(v.muted&&v.defaultMuted&&v.volume===0&&v.loop&&v.playbackRate===1&&!v.controls,'muted loop policy');
  a.port.setVisible(false);const stoppedTime=v.currentTime;
  check(v.paused,'hide pauses before pending play ACK');
  await sleep(150);check(v.currentTime===stoppedTime&&events.uploads===0,'pending play hidden work');
  a.port.setVisible(true);heldPlay.release();heldPlay=null;
  await wait(()=>a.frames.length>=3||a.errors.length,'fresh frames after stale play');
  check(!a.errors.length&&!v.paused,'stale play completion stopped visible owner');
  const first=a.frames.length;
  a.port.resize(size(2,320,180));a.port.resize(size(1));
  await wait(()=>a.frames.at(-1)?.serial===2&&a.frames.length>first||a.errors.length,'resized current frame');
  check(!a.errors.length,'resize failed '+a.errors[0]);equal([a.canvas.width,a.canvas.height],[320,180],'exact resized geometry');
  holdBitmap=true;await wait(()=>heldBitmap||a.errors.length,'actual snapshot before hide');check(!a.errors.length,'snapshot failure');
  const retired=heldBitmap.bitmap;
  a.port.setVisible(false);const hidden={time:v.currentTime,uploads:events.uploads,callbacks:events.callbacks,frames:a.frames.length};
  heldBitmap.release();heldBitmap=null;
  await wait(()=>retired.width===0&&retired.height===0,'retired snapshot closure');
  await sleep(350);
  equal({time:v.currentTime,uploads:events.uploads,callbacks:events.callbacks,frames:a.frames.length},hidden,'hidden playhead/callback/upload/frame idle');
  check(v.paused,'hidden local player paused');
  a.port.setVisible(true);
  await wait(()=>a.frames.length>hidden.frames&&events.uploads>hidden.uploads||a.errors.length,'fresh upload after resume');
  check(!a.errors.length&&ownedVideo()===v,'resume keeps exact original media owner');
  equal([events.urls,events.revokes],[1,0],'resume keeps exact owned URL');
  // Abort during a real decoded snapshot; subsequent owner cannot use it.
  holdBitmap=true;await wait(()=>heldBitmap||a.errors.length,'actual snapshot before abort');check(!a.errors.length,'abort snapshot failure');
  const late=heldBitmap.bitmap,stop={frames:a.frames.length,uploads:events.uploads,callbacks:events.callbacks};
  a.controller.abort();heldBitmap.release();heldBitmap=null;
  await wait(()=>late.width===0&&late.height===0,'late aborted bitmap closure');
  await sleep(150);
  check(!ownedVideo()&&v.paused&&!v.isConnected&&v.getAttribute('src')===null,'video owner released');
  equal({frames:a.frames.length,uploads:events.uploads,callbacks:events.callbacks},stop,'abort has no late frames');
  equal([events.revokes,events.deletes],[1,1],'exact URL and texture release');
  a.port.setVisible(true);a.port.resize(size(3));await sleep(100);
  equal({frames:a.frames.length,uploads:events.uploads,callbacks:events.callbacks},stop,'aborted owner cannot restart');
  check(allClosed(),'all video snapshots closed');
  positive={frames:a.frames.length,first:a.frames[0],last:a.frames.at(-1),counts:counts(),hidden};
 }finally{a.dispose();heldPlay?.release();heldBitmap?.release();}
 const errors=[];
 function checkError(message,source,setup){
  const b=make(source);
  return (async()=>{
   try{
    setup?.();b.port.resize(size(1));b.port.setVisible(true);
    await wait(()=>b.errors.length>0,message);
    equal(b.frames.length,0,'invalid source never presented');
    equal(b.errors.length,1,'error is terminal');b.port.setVisible(false);b.port.setVisible(true);await sleep(100);
    equal(b.errors.length,1,'failed owner cannot replay');check(!ownedVideo(),'failed media owner released');errors.push(b.errors[0]);
   }finally{b.dispose();}
  })();
 }
 const badHeader=new Blob([new Uint8Array([0,1,2,3,4])],{type:MIME});
 const before=counts();await checkError('invalid prefix rejected',{...source,id:'bad-prefix',blob:badHeader});
 noExtra(before,counts(),'bad prefix creates no resource');
 const beforeMismatch=events.uploads;
 await checkError('actual native dimensions rejected',{...source,id:'bad-size',width:W+1});
 equal(events.uploads,beforeMismatch,'wrong metadata never uploads');
 const originalCallback=HTMLVideoElement.prototype.requestVideoFrameCallback;
 try{
  HTMLVideoElement.prototype.requestVideoFrameCallback=undefined;
  const beforeUnsupported=counts();
  await checkError('unsupported frame callback rejected',{...source,id:'unsupported'});
  noExtra(beforeUnsupported,counts(),'unsupported runtime creates no source');
 }finally{HTMLVideoElement.prototype.requestVideoFrameCallback=originalCallback;}
 let rejected=false;const c=document.createElement('canvas');
 try{createVideoSurface({canvas:c,source:{...source,mime:'video/mp4'},dim:DIM,signal:new AbortController().signal,onFrame(){},onError(){}});}catch{rejected=true;}
 check(rejected,'unexpected MIME rejected before media resource');
 const direct=await directProof(source);
 const display=[await videoDisplayProof(source,'snapshot'),await videoDisplayProof(source,'direct')];
 const blur=[await videoBlurProof(source,'snapshot'),await videoBlurProof(source,'direct')];
 const pacing=[await videoPacingProof(source,'snapshot'),await videoPacingProof(source,'direct')];
 check(created.size===revoked.size&&allClosed(),'all local owner URLs and bitmap resources released');
 const result={passed:true,positive,direct,display,blur,pacing,errors,counts:counts(),silentInput:true,independentDecoded,colorWitness,notes:'Same original procedural silent VP8 input, default snapshots and explicit direct video texture; no physical FPS or zero-copy claim'};
 restore();await fetch('/result',{method:'POST',body:JSON.stringify(result)});
}catch(error){
 restore();await fetch('/result',{method:'POST',body:JSON.stringify({passed:false,error:String(error),stack:error?.stack,events,recorded,mediaDiagnostics,colorWitness,independentDecoded})});
}
