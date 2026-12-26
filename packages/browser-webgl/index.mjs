import {createBrowserRenderer,checkedDisplay,checkedTransition,compressedByteLength} from "./renderer.mjs";
const raster=new Set(["image/png","image/jpeg","image/webp"]);
const positive=n=>Number.isSafeInteger(n)&&n>0;
function checkedSource(source){
 if(!source||typeof source.id!=="string"||!source.id||!positive(source.revision)||!positive(source.width)||!positive(source.height)||!raster.has(source.mime)||!(source.blob instanceof Blob)||source.blob.type!==source.mime||source.blob.size===0)throw new TypeError("Expected checked local raster");
 const {id,revision,width,height,mime,blob}=source;
 return Object.freeze({id,revision,width,height,mime,blob});
}
function checkedSize(size){
 if(!size||!positive(size.serial)||!positive(size.width)||!positive(size.height)||!Number.isFinite(size.dpr)||size.dpr<=0)throw new RangeError("Invalid surface size");
 const {serial,width,height,dpr}=size;return {serial,width,height,dpr};
}
export const imageSurfaceFactory=Object.freeze({apiVersion:1,create:createImageSurface});
/** Provider-neutral static local-image adapter. No URL, plugin or file access. */
export function createImageSurface({canvas,source,dim,signal,onFrame,onError}){
 const selection=checkedSource(source);
 if(!Number.isFinite(dim)||dim<0||dim>1)throw new RangeError("Invalid image dim");
 if(!(canvas instanceof HTMLCanvasElement)||!(signal instanceof AbortSignal)||typeof onFrame!=="function"||typeof onError!=="function")throw new TypeError("Expected surface callbacks and owner signal");
 let disposed=false,visible=false,engine,latest,attempt=0,decoding=false,presented=false,display;
 // One latest unadmitted request, and at most one decoding/queued/admitted
 // candidate. The renderer owns the admitted pair until its final frame.
 let next={selection,transition:undefined},inFlight;
 const allowed=()=>!disposed&&visible&&!document.hidden&&latest!==undefined&&!signal.aborted;
 const settle=(request,result)=>{if(request){const resolve=request.resolve;request.resolve=undefined;resolve?.(result);}};
 const admitted=()=>{
  const state=engine?.state(),g=inFlight?.generation;
  return g!==undefined&&(state?.transition===g||state?.active===g);
 };
 function dispose(){
  if(disposed)return;disposed=true;visible=false;attempt++;
  settle(inFlight,"disposed");settle(next,"disposed");inFlight=next=undefined;
  document.removeEventListener("visibilitychange",visibilityChanged);signal.removeEventListener("abort",dispose);
  engine?.close();engine=undefined;
 }
 function fail(error){if(disposed)return;settle(inFlight,"failed");dispose();onError(error);}
 function candidateFailed(request,error){
  if(inFlight!==request)return;
  settle(request,"failed");inFlight=undefined;
  if(!presented){fail(error);return;}
  if(next)pump();
 }
 function pause(){
  engine?.setVisible(false);
  if(inFlight&&!admitted()){
   // A decode cannot be aborted; retire its ticket before releasing the
   // queued bitmap, but keep the latest selection for a visible retry.
   attempt++;engine?.discardPending();
   if(next)settle(inFlight,"superseded");else next=inFlight;
   inFlight=undefined;
  }
 }
 function visibilityChanged(){if(!allowed())pause();else pump();}
 function pump(){
  if(!allowed())return;
  try {
   if(!engine){
    engine=createBrowserRenderer(canvas,{dim,onError:fail,onCandidateError:(generation,error)=>{
     if(inFlight?.generation===generation)candidateFailed(inFlight,error);
    },onPresented:(surface,info)=>{
     if(!allowed()||surface!==canvas||surface.width!==latest.width||surface.height!==latest.height)return;
     // Mixed frames carry the outgoing generation. Only a final current-size
     // frame for this request promotes it and resolves the readiness receipt.
     if(inFlight?.generation===info.generation){
      const completed=inFlight;inFlight=undefined;presented=true;settle(completed,"presented");
     }
     if(presented)onFrame({...latest});
     if(next&&!inFlight)pump();
    }});
    if(display)engine.setDisplay(display);
    engine.resize(latest.width,latest.height);
   }
   engine.setVisible(true);
   if(next&&!decoding&&!inFlight){
    const request=next;next=undefined;inFlight=request;
    void decode(engine,++attempt,request);
   }
  }catch(error){fail(error);}
 }
 async function decode(owner,token,request){
  decoding=true;let bitmap;
  try {
   owner.validateSourceSize(request.selection.width,request.selection.height);
   if(typeof createImageBitmap!=="function")throw Error("ImageBitmap decode unavailable");
   // Browser decode is not abortable; retire the request before accepting its output.
   bitmap=await createImageBitmap(request.selection.blob,{premultiplyAlpha:"none",colorSpaceConversion:"default"});
   if(!allowed()||token!==attempt||owner!==engine||inFlight!==request)return;
   if(bitmap.width!==request.selection.width||bitmap.height!==request.selection.height)throw Error("Checked raster dimensions changed");
   const work=owner.select(async()=>{const transferred=bitmap;bitmap=undefined;return {width:request.selection.width,height:request.selection.height,bitmap:transferred};},request.transition);
   request.generation=owner.state().generation;
   const disposition=await work;
   if(disposition!=="accepted"&&token===attempt&&inFlight===request)candidateFailed(request,Error("Image candidate was not accepted"));
  }catch(error){if(allowed()&&token===attempt&&owner===engine&&inFlight===request)candidateFailed(request,error);}
  finally {
   bitmap?.close();decoding=false;
   // At most one decode globally; superseded and hidden work cannot spin.
   if(allowed()&&next&&!inFlight)pump();
  }
 }
 function setSource(source,options){
  if(disposed)return Promise.resolve("disposed");
  const selection=checkedSource(source),transition=checkedTransition(options);
  let resolve;const receipt=new Promise(done=>{resolve=done;});
  const request={selection,transition,resolve};
  settle(next,"superseded");next=request;
  if(inFlight&&!admitted()){
   attempt++;engine?.discardPending();settle(inFlight,"superseded");inFlight=undefined;
  }
  pump();return receipt;
 }
 function setDisplay(options){
  if(disposed)return;
  const next=checkedDisplay(options); // Reject invalid controls before any mutation or resource work.
  display=next;engine?.setDisplay(next);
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
   latest=next;
   if(engine)engine.resize(next.width,next.height);
   pump();
  }catch(error){fail(error);}
 }
 function setVisible(value){
  if(disposed)return;const next=Boolean(value);if(next===visible)return;visible=next;
  if(!allowed())pause();else pump();
 }
 if(signal.aborted)dispose();
 else {signal.addEventListener("abort",dispose,{once:true});document.addEventListener("visibilitychange",visibilityChanged);}
 return {resize,setDisplay,setSource,setVisible,dispose};
}
export {createVideoSurface,videoSurfaceFactory} from './video.mjs';

/** Static host-validated BC1/2/3 local blocks. No external files or decoder. */
export function createCompressedTextureSurface(input){
 const {kind,id,revision,width,height,format,blocks}=input.source??{};
 if(kind!=="compressed-texture"||typeof id!=="string"||!id||!positive(revision)||!(blocks instanceof Blob)||blocks.type!=="application/octet-stream"||blocks.size!==compressedByteLength(format,width,height))throw RangeError("Expected checked compressed texture");
 return createStaticByteSurface(input,{width,height,format,blob:blocks});
}
/** Explicit host CPU-decoded straight RGBA8 fallback; no format decoder or URL. */
export function createRgbaSurface(input){
 const {kind,id,revision,width,height,pixels}=input.source??{};
 if(kind!=="rgba8"||typeof id!=="string"||!id||!positive(revision)||!positive(width)||!positive(height)||!(pixels instanceof Blob)||pixels.type!=="application/octet-stream"||BigInt(pixels.size)!==BigInt(width)*BigInt(height)*4n)throw RangeError("Expected checked RGBA8 texture");
 return createStaticByteSurface(input,{width,height,blob:pixels});
}
function createStaticByteSurface({canvas,dim,signal,onFrame,onError},{width,height,format,blob}){
 if(!Number.isFinite(dim)||dim<0||dim>1)throw new RangeError("Invalid image dim");
 if(!(canvas instanceof HTMLCanvasElement)||!(signal instanceof AbortSignal)||typeof onFrame!=="function"||typeof onError!=="function")throw new TypeError("Expected surface callbacks and owner signal");
 let disposed=false,visible=false,engine,latest,display,generation,loading=false,epoch=0;
 const allowed=()=>!disposed&&visible&&!document.hidden&&latest!==undefined&&!signal.aborted;
 function dispose(){
  if(disposed)return;disposed=true;epoch++;
  signal.removeEventListener("abort",dispose);document.removeEventListener("visibilitychange",changed);engine?.close();engine=undefined;
 }
 function fail(error){if(disposed)return;dispose();onError(error);}
 function changed(){
  if(!allowed()){
   epoch++;engine?.setVisible(false);
   if(engine&&generation!==undefined&&engine.state().active!==generation){engine.discardPending();generation=undefined;}
  }else pump();
 }
 async function load(owner,token){
  loading=true;
  try{
   if(format===undefined)owner.validateSourceSize(width,height);else owner.validateCompressedSourceSize(width,height,format);
   const bytes=new Uint8Array(await blob.arrayBuffer());
   if(!allowed()||token!==epoch||owner!==engine)return;
   const accepted=owner.select(async()=>format===undefined?{width,height,pixels:bytes}:{width,height,compressed:{format,blocks:bytes}});
   generation=owner.state().generation;
   const result=await accepted;
   if(allowed()&&token===epoch&&result!=="accepted")throw Error("Static texture not accepted");
  }catch(error){if(allowed()&&token===epoch&&owner===engine)fail(error);}
  finally{loading=false;if(allowed()&&generation===undefined)pump();}
 }
 function pump(){
  if(!allowed())return;
  try{
   if(!engine){
    engine=createBrowserRenderer(canvas,{dim,onError:fail,onPresented:(surface,info)=>{
     if(allowed()&&info.generation===generation&&surface===canvas&&surface.width===latest.width&&surface.height===latest.height)onFrame({...latest});
    }});
    if(display)engine.setDisplay(display);engine.resize(latest.width,latest.height);
   }
   engine.setVisible(true);
   if(!loading&&generation===undefined)void load(engine,epoch);
  }catch(error){fail(error);}
 }
 function resize(size){
  if(disposed)return;
  try{
   const next=checkedSize(size);
   if(latest&&next.serial<latest.serial)return;
   if(latest&&next.serial===latest.serial){if(latest.width!==next.width||latest.height!==next.height||latest.dpr!==next.dpr)throw Error("Conflicting surface serial");return;}
   latest=next;engine?.resize(next.width,next.height);pump();
  }catch(error){fail(error);}
 }
 function setDisplay(options){if(disposed)return;display=checkedDisplay(options);engine?.setDisplay(display);}
 function setVisible(value){if(disposed)return;const next=Boolean(value);if(next===visible)return;visible=next;changed();}
 if(signal.aborted)dispose();else{signal.addEventListener("abort",dispose,{once:true});document.addEventListener("visibilitychange",changed);}
 return {resize,setDisplay,setVisible,dispose};
}
/** Trusted local CPU RGBA stream, latest pending only. No package/script/IPC,
 * network or external GPU texture import. The host owns the source producer. */
export function createFrameStreamSurface({canvas,signal,maxFrameBytes,onFrame,onError}){
 if(!(canvas instanceof HTMLCanvasElement)||!(signal instanceof AbortSignal)||!positive(maxFrameBytes)||typeof onFrame!=="function"||typeof onError!=="function")throw TypeError("Invalid frame stream owner");
 let disposed=false,visible=false,source,size,permit,engine,pending,display,last=0,first=false;
 const allowed=()=>!disposed&&!signal.aborted&&visible&&!document.hidden&&source!==undefined&&size!==undefined;
 const inform=(cb,arg)=>{try{cb(arg)}catch{/* Host notification never changes ownership. */}};
 function receipt(record,status,isFirst=false){
  return Object.freeze({status,first:isFirst,source:record.permit?.source,size:record.permit?.size,sequence:record.sequence});
 }
 function settle(record,status,isFirst=false){
  if(!record)return;const value=receipt(record,status,isFirst);
  record.resolve(value);inform(record.release,value);
 }
 function invalidate(status){
  const retired=pending;pending=undefined;permit=undefined;last=0;first=false;
  engine?.revokeOwnedFrame();
  if(allowed())permit=Object.freeze({source,size});
  return [retired,status];
 }
 function finish(retired){settle(...retired);}
 function dispose(){
  if(disposed)return;disposed=true;visible=false;
  const retired=invalidate("disposed");
  signal.removeEventListener("abort",dispose);document.removeEventListener("visibilitychange",visibilityChanged);
  engine?.close();engine=undefined;finish(retired);
 }
 function fail(error){
  if(disposed)return;const retired=pending;pending=undefined;dispose();
  settle(retired,"failed");inform(onError,error);
 }
 function pump(){
  if(!allowed()){engine?.setVisible(false);return;}
  if(!engine){
   engine=createBrowserRenderer(canvas,{onError:fail,onPresented:(surface,info)=>{
    const record=pending;
    if(!allowed()||!record||record.permit!==permit||record.generation!==info.generation||surface!==canvas||surface.width!==size.width||surface.height!==size.height)return;
    pending=undefined;const isFirst=!first;first=true;
    const value=receipt(record,"presented",isFirst);
    // The texture upload and draw succeeded; no subsequent GPU use of these CPU bytes.
    record.resolve(value);inform(onFrame,value);inform(record.release,value);
   }});
   if(display)engine.setDisplay(display);
  }
  engine.resize(size.width,size.height);engine.setVisible(true);
 }
 function visibilityChanged(){
  if(disposed||Boolean(permit)===allowed())return;
  const retired=invalidate("hidden");
  try{pump()}catch(error){fail(error)}
  finish(retired);
 }
 function setVisible(value){
  if(disposed)return;
  const next=Boolean(value);if(next===visible)return;
  visible=next;visibilityChanged();
 }
 function beginSource(value){
  if(disposed)return false;
  if(!value||typeof value.id!=="string"||!value.id||!positive(value.revision))throw TypeError("Invalid stream source");
  if(source?.id===value.id&&value.revision<=source.revision)return false;
  source=Object.freeze({id:value.id,revision:value.revision});
  const retired=invalidate("stale");
  try{pump()}catch(error){fail(error)}
  finish(retired);return !disposed;
 }
 function resize(value){
  if(disposed)return false;
  const next=checkedSize(value);
  if(BigInt(next.width)*BigInt(next.height)*4n>BigInt(maxFrameBytes))throw RangeError("Frame budget exceeded");
  if(size&&next.serial<size.serial)return false;
  if(size&&next.serial===size.serial){
   if(next.width!==size.width||next.height!==size.height||next.dpr!==size.dpr)throw Error("Conflicting stream size serial");
   return true;
  }
  size=Object.freeze(next);const retired=invalidate("stale");
  try{pump()}catch(error){fail(error)}
  finish(retired);return !disposed;
 }
 function offerFrame(ticket,frame){
  if(!frame||typeof frame.release!=="function")throw TypeError("Frame release callback required");
  let resolve;const promise=new Promise(done=>{resolve=done;});
  // Never preserve the frame object or pixel view in a completion record.
  const record={permit:ticket===permit?permit:undefined,sequence:frame.sequence,release:frame.release,resolve};
  const reject=status=>{settle(record,status);return promise;};
  if(disposed||signal.aborted)return reject("disposed");
  if(!allowed())return reject("hidden");
  if(!ticket||ticket!==permit||!positive(frame.sequence)||frame.sequence<=last)return reject("stale");
  const pixels=frame.pixels;
  if(!(pixels instanceof Uint8Array)||!(pixels.buffer instanceof ArrayBuffer)||pixels.byteOffset!==0||pixels.byteLength!==pixels.buffer.byteLength||BigInt(pixels.byteLength)!==BigInt(size.width)*BigInt(size.height)*4n)return reject("failed");
  const retired=pending;
  try{
   record.generation=engine.selectOwnedRgbaFrame(size.width,size.height,pixels);
  }catch(error){fail(error);return reject("failed");}
  last=frame.sequence;pending=record;
  settle(retired,"superseded");return promise;
 }
 function setDisplay(value){
  if(disposed)return;display=checkedDisplay(value);engine?.setDisplay(display);
 }
 if(signal.aborted)dispose();else{
  signal.addEventListener("abort",dispose,{once:true});document.addEventListener("visibilitychange",visibilityChanged);
 }
 return {beginSource,resize,setVisible,setDisplay,currentPermit:()=>permit,offerFrame,dispose};
}
