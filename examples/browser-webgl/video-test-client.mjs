import {videoSurfaceFactory,createVideoSurface} from '/package/index.mjs';
const MIME='video/webm;codecs=vp8',W=320,H=180,DIM=.24;
const check=(condition,message)=>{if(!condition)throw Error(message);};
const equal=(a,b,message)=>check(JSON.stringify(a)===JSON.stringify(b),message+' '+JSON.stringify({actual:a,expected:b}));
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
const wait=async(pred,message)=>{const end=performance.now()+8000;while(performance.now()<end){if(pred())return;await sleep(20)}throw Error(message);};
async function syntheticVideo(){
 check(typeof MediaRecorder==='function'&&MediaRecorder.isTypeSupported(MIME),'native VP8 recording unavailable');
 const source=document.createElement('canvas');source.width=W;source.height=H;
 const ctx=source.getContext('2d',{alpha:false}),stream=source.captureStream(0),[track]=stream.getVideoTracks();
 check(track&&typeof track.requestFrame==='function'&&stream.getAudioTracks().length===0,'silent native capture unavailable');
 const chunks=[];let recorder;
 try{
  recorder=new MediaRecorder(stream,{mimeType:MIME,videoBitsPerSecond:1_000_000});
  const stopped=new Promise((yes,no)=>{recorder.onstop=yes;recorder.onerror=e=>no(e.error||Error('recorder error'));});
  recorder.ondataavailable=e=>{if(e.data.size)chunks.push(e.data)};
  recorder.start();const start=performance.now();
  // Original color patches and one moving stripe. No audio track, microphone or input media.
  for(let i=0;i<60;i++){
   await sleep(Math.max(0,start+i*1000/20-performance.now()));
   ctx.fillStyle='rgb(180,35,20)';ctx.fillRect(0,0,W,H);
   ctx.fillStyle='rgb(30,75,210)';ctx.fillRect(W/2,0,W/2,H);
   ctx.fillStyle=i%2?'white':'black';ctx.fillRect((i*9)%(W-20),H*.8,20,H*.2);
   track.requestFrame();
  }
  await sleep(50);recorder.stop();await stopped;
  const blob=new Blob(chunks,{type:recorder.mimeType});
  check(blob.type===MIME&&blob.size>0,'nonempty native VP8 WebM recording required');
  return blob;
 }finally{if(recorder&&recorder.state!=='inactive')recorder.stop();stream.getTracks().forEach(t=>t.stop());}
}
const events={urls:0,revokes:0,plays:0,callbacks:0,decodes:0,uploads:0,deletes:0};
const created=new Set(),revoked=new Set(),snapshots=new Map(),sampleByCanvas=new WeakMap();
let heldBitmap=null,holdBitmap=false,heldPlay=null,holdPlay=false;
const original={decode:globalThis.createImageBitmap.bind(globalThis),url:URL.createObjectURL.bind(URL),revoke:URL.revokeObjectURL.bind(URL),
 play:HTMLMediaElement.prototype.play,rvfc:HTMLVideoElement.prototype.requestVideoFrameCallback,
 upload:WebGL2RenderingContext.prototype.texImage2D,drop:WebGL2RenderingContext.prototype.deleteTexture};
function pixelAt(drawable,x,y){
 const c=document.createElement('canvas');c.width=c.height=1;
 const ctx=c.getContext('2d',{willReadFrequently:true});ctx.drawImage(drawable,x,y,1,1,0,0,1,1);
 return [...ctx.getImageData(0,0,1,1).data];
}
function instrument(){
 URL.createObjectURL=blob=>{const url=original.url(blob);created.add(url);events.urls++;return url;};
 URL.revokeObjectURL=url=>{if(created.has(url)){revoked.add(url);events.revokes++;}return original.revoke(url);};
 HTMLMediaElement.prototype.play=function(...args){
  events.plays++;const pending=original.play.apply(this,args);
  if(!holdPlay)return pending;
  holdPlay=false;
  return pending.then(()=>new Promise(resolve=>{heldPlay={video:this,release:resolve};}));
 };
 HTMLVideoElement.prototype.requestVideoFrameCallback=function(cb){
  return original.rvfc.call(this,(now,meta)=>{events.callbacks++;cb(now,meta);});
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
  const bitmap=args.at(-1);
  if(snapshots.has(bitmap)){events.uploads++;sampleByCanvas.set(this.canvas,snapshots.get(bitmap));}
  return original.upload.apply(this,args);
 };
 WebGL2RenderingContext.prototype.deleteTexture=function(texture){if(texture)events.deletes++;return original.drop.call(this,texture);};
}
function restore(){
 globalThis.createImageBitmap=original.decode;URL.createObjectURL=original.url;URL.revokeObjectURL=original.revoke;
 HTMLMediaElement.prototype.play=original.play;HTMLVideoElement.prototype.requestVideoFrameCallback=original.rvfc;
 WebGL2RenderingContext.prototype.texImage2D=original.upload;WebGL2RenderingContext.prototype.deleteTexture=original.drop;
}
function make(source){
 const canvas=document.createElement('canvas');document.body.append(canvas);
 const controller=new AbortController(),frames=[],errors=[];
 const port=videoSurfaceFactory.create({canvas,source,dim:DIM,signal:controller.signal,onFrame(size){
  const input=sampleByCanvas.get(canvas);
  check(input,'presented callback requires actual current uploaded snapshot');
  const actual=pixelAt(canvas,Math.floor(size.width/4),Math.floor(size.height/4));
  const expected=input.map((x,i)=>i===3?x:Math.round(x*(1-DIM)));
  check(actual.every((x,i)=>Math.abs(x-expected[i])<=2),'native decoded color/grade mismatch '+JSON.stringify({actual,expected}));
  check(canvas.width===size.width&&canvas.height===size.height,'exact reported frame dimensions');
  frames.push({serial:size.serial,width:size.width,height:size.height,pixel:actual});
 },onError(error){errors.push(String(error));}});
 return {canvas,controller,frames,errors,port,dispose(){port.dispose();canvas.remove();}};
}
const size=(serial,width=240,height=240)=>({serial,width,height,dpr:1});
const ownedVideo=()=>document.querySelector('video');
const counts=()=>({...events});
const allClosed=()=>[...snapshots.keys()].every(b=>b.width===0&&b.height===0);
const noExtra=(before,after,message)=>equal(after,before,message);

try{
 const blob=await syntheticVideo();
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
  await wait(()=>heldPlay,'actual play promise hold');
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
 check(created.size===revoked.size&&allClosed(),'all local owner URLs and bitmap resources released');
 const result={passed:true,positive,errors,counts:counts(),silentInput:true,notes:'Original procedural silent VP8 input, actual local frame snapshots; no physical FPS or zero-copy claim'};
 restore();await fetch('/result',{method:'POST',body:JSON.stringify(result)});
}catch(error){
 restore();await fetch('/result',{method:'POST',body:JSON.stringify({passed:false,error:String(error),stack:error?.stack,events})});
}
