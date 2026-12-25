import {createBrowserRenderer,checkedDisplay} from "./renderer.mjs";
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
 let disposed=false,visible=false,engine,latest,attempt=0,decoding=false,queued=false,presented=false,display;
 const allowed=()=>!disposed&&visible&&!document.hidden&&latest!==undefined&&!signal.aborted;
 function dispose(){
  if(disposed)return;disposed=true;visible=false;attempt++;
  document.removeEventListener("visibilitychange",visibilityChanged);signal.removeEventListener("abort",dispose);
  engine?.close();engine=undefined;
 }
 function fail(error){if(disposed)return;dispose();onError(error);}
 function pause(){attempt++;engine?.setVisible(false);if(!presented){queued=false;engine?.discardPending();}}
 function visibilityChanged(){if(!allowed())pause();else pump();}
 function pump(){
  if(!allowed())return;
  try {
   if(!engine){
    engine=createBrowserRenderer(canvas,{dim,onError:fail,onPresented:(surface)=>{
     if(!allowed()||surface!==canvas||surface.width!==latest.width||surface.height!==latest.height)return;
     queued=false;presented=true;onFrame({...latest});
    }});
    if(display)engine.setDisplay(display);
    engine.validateSourceSize(selection.width,selection.height);
    engine.resize(latest.width,latest.height);
   }
   engine.setVisible(true);
   if(!presented&&!decoding&&!queued)void decode(engine,++attempt);
  }catch(error){fail(error);}
 }
 async function decode(owner,token){
  decoding=true;let bitmap;
  try {
   if(typeof createImageBitmap!=="function")throw Error("ImageBitmap decode unavailable");
   // Browser decode is not abortable; retire the request before accepting its output.
   bitmap=await createImageBitmap(selection.blob,{premultiplyAlpha:"none",colorSpaceConversion:"default"});
   if(!allowed()||token!==attempt||owner!==engine)return;
   if(bitmap.width!==selection.width||bitmap.height!==selection.height)throw Error("Checked raster dimensions changed");
   queued=true;
   const disposition=await owner.select(async()=>{const transferred=bitmap;bitmap=undefined;return {width:selection.width,height:selection.height,bitmap:transferred};});
   if(disposition!=="accepted"&&token===attempt)queued=false;
  }catch(error){if(allowed()&&token===attempt&&owner===engine)fail(error);}
  finally {
   bitmap?.close();decoding=false;
   // Restart only if a retired pending decode finished while a newer visible
   // owner generation is waiting. A current accepted upload waits for its RAF.
   if(allowed()&&token!==attempt&&!presented)pump();
  }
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
 return {resize,setDisplay,setVisible,dispose};
}
export {createVideoSurface,videoSurfaceFactory} from './video.mjs';
