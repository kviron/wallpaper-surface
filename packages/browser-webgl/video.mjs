import {createBrowserRenderer,checkedDisplay} from "./renderer.mjs";

const MIME="video/webm;codecs=vp8";
const positive=n=>Number.isSafeInteger(n)&&n>0;
function checkedVideo(source){
 if(!source||source.kind!=="video"||typeof source.id!=="string"||!source.id||!positive(source.revision)||
    !positive(source.width)||!positive(source.height)||source.mime!==MIME||!(source.blob instanceof Blob)||
    source.blob.type!==source.mime||source.blob.size===0)throw new TypeError("Expected a checked local VP8 WebM video");
 const {kind,id,revision,width,height,mime,blob}=source;
 return Object.freeze({kind,id,revision,width,height,mime,blob});
}
function checkedSize(size){
 if(!size||!positive(size.serial)||!positive(size.width)||!positive(size.height)||!Number.isFinite(size.dpr)||size.dpr<=0)throw new RangeError("Invalid surface size");
 const {serial,width,height,dpr}=size;return {serial,width,height,dpr};
}

function checkedPlayback(value){
 const keys=value&&typeof value==="object"&&!Array.isArray(value)?Object.keys(value):[];
 if(value?.mode==="source"&&keys.length===1&&keys[0]==="mode")return Object.freeze({mode:"source"});
 if(value?.mode==="atMost"&&keys.length===2&&keys.includes("mode")&&keys.includes("fps")&&positive(value.fps)&&value.fps<=4294967295)
  return Object.freeze({mode:"atMost",fps:value.fps});
 throw new TypeError("Invalid video presentation rate");
}

// Internal pure policy; time means monotonic browser milliseconds. Only a
// successful fresh submission moves the witness, never a skipped candidate,
// retained redraw, hidden interval or change of rate.
export function createPresentationPacer(initial={mode:"source"}){
 let rate=checkedPlayback(initial),last;
 const valid=now=>Number.isFinite(now)&&now>=0&&(last===undefined||now>=last);
 return {
  setRate(value){const next=checkedPlayback(value);if(rate.mode===next.mode&&rate.fps===next.fps)return false;rate=next;return true;},
  eligible(now){return valid(now)&&(last===undefined||rate.mode==="source"||(now-last)*rate.fps>=1000);},
  presented(now){if(!valid(now))throw new RangeError("Invalid monotonic video presentation time");last=now;}
 };
}

export const videoSurfaceFactory=Object.freeze({apiVersion:1,create:createVideoSurface});

/** A checked local video, muted, looping, native frame-paced snapshot/direct texture adapter.
 * The host owns admission of the immutable Blob. Neither MIME nor an EBML
 * prefix attests a complete container, codec, or track inventory.
 * No object URL, video element, metadata fetch or GL until visible and sized. */
export function createVideoSurface({canvas,source,dim,signal,onFrame,onError,mode="snapshot",playback}){
 const selection=checkedVideo(source),pacer=createPresentationPacer(playback);
 if(mode!=="snapshot"&&mode!=="direct")throw new TypeError("Expected snapshot or direct video mode");
 if(!Number.isFinite(dim)||dim<0||dim>1)throw new RangeError("Invalid video dim");
 if(!(canvas instanceof HTMLCanvasElement)||!(signal instanceof AbortSignal)||typeof onFrame!=="function"||typeof onError!=="function")throw new TypeError("Expected surface callbacks and owner signal");
 let disposed=false,visible=false,latest,epoch=0,headerPending=false,headerChecked=false;
 let media=null,engine=null,engineVisible=false,frameCallback=null,playing=null,decoding=false,queued=null,freshEpoch=-1,display;
 const allowed=()=>!disposed&&visible&&!document.hidden&&latest!==undefined&&!signal.aborted;
 const current=(owner,ticket)=>allowed()&&media===owner&&epoch===ticket;
 function cancelFrame(){
  const old=frameCallback;frameCallback=null;
  if(old)old.owner.video.cancelVideoFrameCallback(old.id);
 }
 function releaseMedia(){
  const owner=media;media=null;
  if(!owner)return;
  for(const [name,fn] of owner.listeners)owner.video.removeEventListener(name,fn);
  owner.video.pause();owner.video.removeAttribute("src");owner.video.load();owner.video.remove();
  URL.revokeObjectURL(owner.url);
 }
 function dispose(){
  if(disposed)return;disposed=true;visible=false;epoch++;
  document.removeEventListener("visibilitychange",visibilityChanged);signal.removeEventListener("abort",dispose);
  cancelFrame();queued=null;freshEpoch=-1;
  releaseMedia();engine?.close();engine=null;engineVisible=false;
 }
 function fail(error){if(disposed)return;dispose();onError(error);}
 function verifyIdentity(owner){
  const v=owner.video;
  if(media!==owner||v.src!==owner.url||v.currentSrc!==owner.url||v.srcObject!==null||
     v.videoWidth!==selection.width||v.videoHeight!==selection.height||!v.muted||v.volume!==0)
    throw Error("Checked video identity or metadata changed");
 }
 function pause(){
  epoch++;freshEpoch=-1;cancelFrame();queued=null;
  media?.video.pause();
  if(engine){engine.setVisible(false);engineVisible=false;engine.discardPending();}
  // A metadata load is not an admitted playback owner. Retire that source
  // immediately rather than allowing a hidden startup to finish.
  if(media&&!media.ready)releaseMedia();
 }
 function visibilityChanged(){if(!allowed())pause();else pump();}
 async function checkHeader(ticket){
  headerPending=true;
  try{
   const bytes=new Uint8Array(await selection.blob.slice(0,4).arrayBuffer());
   if(!allowed()||ticket!==epoch)return;
   if(bytes.length!==4||bytes[0]!==0x1a||bytes[1]!==0x45||bytes[2]!==0xdf||bytes[3]!==0xa3)throw Error("Expected local WebM container prefix");
   headerChecked=true;
  }catch(error){if(allowed()&&ticket===epoch)fail(error);}
  finally{headerPending=false;if(allowed()&&!disposed)pump();}
 }
 function openMedia(){
  const v=document.createElement("video");
  if(typeof v.requestVideoFrameCallback!=="function"||typeof v.cancelVideoFrameCallback!=="function"||(mode==="snapshot"&&typeof createImageBitmap!=="function"))
    throw Error(mode==="snapshot"?"Native video frame snapshot support unavailable":"Native direct video frame support unavailable");
  if(!v.canPlayType(selection.mime))throw Error("Local VP8 WebM playback unavailable");
  // Only an internally-created Blob URL is used. It is never exposed by the port.
  v.preload="metadata";v.defaultMuted=true;v.muted=true;v.volume=0;v.playsInline=true;v.loop=true;v.autoplay=false;v.controls=false;v.playbackRate=1;
  v.setAttribute("aria-hidden","true");v.tabIndex=-1;
  Object.assign(v.style,{position:"fixed",left:"-10000px",top:"0",width:"1px",height:"1px",opacity:"0",pointerEvents:"none"});
  const owner={video:v,url:URL.createObjectURL(selection.blob),ready:false,listeners:[]};
  media=owner;
  function listen(name,fn){owner.listeners.push([name,fn]);v.addEventListener(name,fn);}
  listen("loadedmetadata",()=>{
   if(media!==owner||disposed||!allowed())return;
   try{verifyIdentity(owner);owner.ready=true;pump();}catch(error){fail(error);}
  });
  listen("error",()=>{if(media===owner&&!disposed)fail(Error("Local video playback failed"));});
  listen("resize",()=>{if(media===owner&&owner.ready&&!disposed){try{verifyIdentity(owner);}catch(error){fail(error);}}});
  listen("volumechange",()=>{if(media===owner&&!disposed&&(!v.muted||v.volume!==0))fail(Error("Silent video policy changed"));});
  listen("ended",()=>{if(media===owner&&!disposed&&allowed())fail(Error("Looping local video ended"));});
  v.src=owner.url;document.body.append(v);
 }
 function openEngine(){
  engine=createBrowserRenderer(canvas,{dim,onError:fail,onPresented:(surface,info)=>{
   if(!allowed()||!media?.ready||surface!==canvas)return;
   try{
    verifyIdentity(media);
    const item=queued;
    if(item&&item.generation===info.generation&&item.epoch===epoch){
     queued=null;freshEpoch=epoch;pacer.presented(performance.now());
    }
    // A renderer redraw of a retained pre-hide texture must not authorize
    // presentation until a new current-epoch snapshot actually uploads.
    if(freshEpoch===epoch&&surface.width===latest.width&&surface.height===latest.height)onFrame({...latest});
    pump();
   }catch(error){fail(error);}
  }});
  if(display)engine.setDisplay(display);
  engine.validateSourceSize(selection.width,selection.height);
  engine.resize(latest.width,latest.height);
 }
 function beginPlay(owner){
  if(playing)return;
  verifyIdentity(owner);
  const ticket=epoch,operation={owner,ticket};playing=operation;
  let result;
  try{result=owner.video.play();}
  catch(error){playing=null;throw error;}
  Promise.resolve(result).then(()=>{
   if(media===owner&&!disposed&&!allowed())owner.video.pause();
   // If hide/resume raced this play, do not pause a newer desired-visible
   // epoch. The shared pump starts the exact current play or callback.
  },error=>{if(current(owner,ticket))fail(error);}).finally(()=>{
   if(playing===operation)playing=null;
   if(media===owner&&!disposed&&allowed())pump();
  });
 }
 function schedule(owner){
  const ticket=epoch,entry={owner,id:null};
  entry.id=owner.video.requestVideoFrameCallback(()=>{
   if(frameCallback!==entry)return;
   frameCallback=null;
   if(!current(owner,ticket))return;
   // Skipping a native frame leaves no work queued, no synthetic frame
   // and no time debt. The next callback supplies the latest native frame.
   if(!pacer.eligible(performance.now())){pump();return;}
   void submitFrame(owner,ticket);
  });
  frameCallback=entry;
 }
 function pump(){
  if(!allowed())return;
  try{
   if(!headerChecked){if(!headerPending)void checkHeader(epoch);return;}
   if(!media){openMedia();return;}
   if(!media.ready)return;
   const owner=media;verifyIdentity(owner);
   if(!engine)openEngine();
   if(!engineVisible){engineVisible=true;engine.setVisible(true);}
   if(playing)return;
   if(owner.video.paused){beginPlay(owner);return;}
   if(owner.video.ended)throw Error("Local video playback ended");
   if(!frameCallback&&!decoding&&!queued)schedule(owner);
  }catch(error){fail(error);}
 }
 async function submitFrame(mediaOwner,ticket){
  if(decoding)return;
  decoding=true;let bitmap;
  const renderer=engine;
  try{
   verifyIdentity(mediaOwner);
   if(mediaOwner.video.readyState<HTMLMediaElement.HAVE_CURRENT_DATA)return;
   let work;
   if(mode==="direct"){
    // Internal descriptor only; the public caller never supplies the video,
    // a URL or the lifetime predicates. The renderer rechecks identity and
    // readiness immediately before its actual mutable TexImageSource upload.
    const directVideo={video:mediaOwner.video,url:mediaOwner.url,
      ownerCurrent:()=>!disposed&&media===mediaOwner&&renderer===engine&&!signal.aborted,
      frameCurrent:()=>current(mediaOwner,ticket)&&renderer===engine};
    work=renderer.select(async()=>({width:selection.width,height:selection.height,directVideo}));
   }else{
    bitmap=await createImageBitmap(mediaOwner.video,{premultiplyAlpha:"none",colorSpaceConversion:"default"});
    if(!current(mediaOwner,ticket)||renderer!==engine)return;
    verifyIdentity(mediaOwner);
    if(bitmap.width!==selection.width||bitmap.height!==selection.height)throw Error("Checked video snapshot dimensions changed");
    work=renderer.select(async()=>{const moved=bitmap;bitmap=null;return {width:selection.width,height:selection.height,bitmap:moved};});
   }
   const generation=renderer.state().generation;
   const item={generation,epoch:ticket};queued=item;
   const outcome=await work;
   if(outcome!=="accepted"&&queued===item)queued=null;
  }catch(error){if(current(mediaOwner,ticket)&&renderer===engine)fail(error);}
  finally{bitmap?.close();decoding=false;if(allowed())pump();}
 }
 function setDisplay(options){
  if(disposed)return;
  const next=checkedDisplay(options); // Reject invalid controls before any mutation or resource work.
  display=next;engine?.setDisplay(next);
 }
 function setPlayback(rate){
  if(disposed||!pacer.setRate(rate))return;
  // A tighter cap can retire a frame admitted under the old rate. Preserve
  // an already-presented texture and its current-epoch geometry authority.
  // Never restart playback, replace the source, or re-decode to catch up.
  if((decoding||queued)&&!pacer.eligible(performance.now())){
   const wasFresh=freshEpoch===epoch;
   epoch++;if(wasFresh)freshEpoch=epoch;
   cancelFrame();queued=null;engine?.discardPending();
  }
  pump();
 }
 function resize(size){
  if(disposed)return;
  try{
   const next=checkedSize(size);
   if(latest&&next.serial<latest.serial)return;
   if(latest&&next.serial===latest.serial){
    if(latest.width!==next.width||latest.height!==next.height||latest.dpr!==next.dpr)throw Error("Conflicting surface serial");
    return;
   }
   latest=next;if(engine)engine.resize(next.width,next.height);pump();
  }catch(error){fail(error);}
 }
 function setVisible(value){
  if(disposed)return;const next=Boolean(value);if(next===visible)return;visible=next;
  if(!allowed())pause();else pump();
 }
 if(signal.aborted)dispose();
 else {signal.addEventListener("abort",dispose,{once:true});document.addEventListener("visibilitychange",visibilityChanged);}
 return {resize,setDisplay,setPlayback,setVisible,dispose};
}
