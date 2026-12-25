import {imageSurfaceFactory} from '@wallpaper-surface/browser-webgl';

// Standalone embedder of the public, versioned factory. The example creates
// its own tiny procedural local Blob; it does not accept paths, URLs or uploads.
export function mountDemo(root,{observeFrame=()=>{}}={}){
 const status=document.createElement('output'),fallback=document.createElement('div'),stage=document.createElement('div');
 const tools=document.createElement('div');
 stage.style.cssText='position:relative;width:240px;height:160px;overflow:hidden;border:1px solid #424852;border-radius:12px;background:#1f242d';
 fallback.textContent='Fallback: local CSS background';fallback.style.cssText='position:absolute;inset:0;display:grid;place-items:center;background:linear-gradient(135deg,#293847,#384254);color:#e4e6ed';
 stage.append(fallback);root.replaceChildren(stage,tools,status);
 let generation=0,serial=0,desiredVisible=true,width=240,height=160,owner,port,canvas,current,closed=false;
 const setStatus=value=>{status.value=value;};
 const showFallback=()=>{fallback.hidden=false;fallback.style.display='grid';if(canvas)canvas.hidden=true;};
 const permitted=()=>!closed&&desiredVisible&&!document.hidden;
 function retire(){owner?.abort();port?.dispose();owner=undefined;port=undefined;canvas?.remove();canvas=undefined;current=undefined;showFallback();}
 function error(token){if(token!==generation||closed)return;retire();setStatus('error fallback');}
 function size(){return {serial:++serial,width,height,dpr:1};} // deliberate fixed physical-pixel example target
 function syncVisibility(){if(!port||closed)return;if(!permitted()){showFallback();port.setVisible(false);setStatus('paused');}else{port.setVisible(true);}}
 function resize(){
  if(closed)return;width=width===240?320:240;height=width===240?160:180;
  stage.style.width=width+'px';stage.style.height=height+'px';showFallback();
  if(port){current=size();port.resize(current);}
 }
 async function replace({alternate=false,invalid=false}={}){
  if(closed)return;const token=++generation;retire();setStatus('preparing local image');
  const marker=document.createElement('canvas');marker.width=4;marker.height=2;
  const ctx=marker.getContext('2d');
  if(!ctx){error(token);return;}
  ctx.fillStyle=alternate?'rgb(40,80,160)':'rgb(180,35,20)';ctx.fillRect(0,0,2,2);
  ctx.fillStyle='rgb(80,120,160)';ctx.fillRect(2,0,2,2);
  const blob=await new Promise(resolve=>marker.toBlob(resolve,'image/png'));
  if(token!==generation||closed)return;
  // The example owns the generated blob/dimensions. The deliberate invalid
  // button demonstrates fail-closed rejection by supplying the wrong size.
  if(!blob){error(token);return;}
  const selected=Object.freeze({id:'procedural-'+token,revision:token,mime:'image/png',width:invalid?5:marker.width,height:marker.height,blob});
  owner=new AbortController();canvas=document.createElement('canvas');canvas.hidden=true;
  canvas.style.cssText='position:absolute;inset:0;width:100%;height:100%;pointer-events:none';stage.append(canvas);
  const candidate=canvas,signal=owner.signal;
  try{
   const candidatePort=imageSurfaceFactory.create({canvas:candidate,source:selected,dim:.25,signal,onFrame(frame){
    if(token!==generation||signal.aborted||!permitted()||!current||frame.serial!==current.serial||frame.width!==current.width||frame.height!==current.height||candidate.width!==current.width||candidate.height!==current.height)return;
    observeFrame(candidate,frame,selected);
    fallback.hidden=true;fallback.style.display='none';candidate.hidden=false;setStatus('live');
   },onError(){error(token);}});
   if(signal.aborted||token!==generation){candidatePort.dispose();return;}
   port=candidatePort;current=size();port.resize(current);syncVisibility();
  }catch{error(token);}
 }
 function pause(){desiredVisible=false;syncVisibility();}
 function resume(){desiredVisible=true;syncVisibility();}
 function dispose(){generation++;retire();setStatus('disposed fallback');}
 function destroy(){if(closed)return;closed=true;dispose();document.removeEventListener('visibilitychange',syncVisibility);window.removeEventListener('pagehide',destroy);}
 for(const [label,action] of [['Show',resume],['Pause',pause],['Resize',resize],['Replace procedural image',()=>replace({alternate:true})],['Dispose',dispose],['Invalid dimensions (fallback demo)',()=>replace({invalid:true})]]){
  const button=document.createElement('button');button.textContent=label;button.addEventListener('click',action);tools.append(button);
 }
 document.addEventListener('visibilitychange',syncVisibility);window.addEventListener('pagehide',destroy,{once:true});
 return {replace,resize,pause,resume,dispose,destroy,stage,fallback,status};
}
