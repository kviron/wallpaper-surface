import {createBrowserRenderer} from '/package/renderer.mjs';
const MIME='video/webm;codecs=vp8';
const sleep=ms=>new Promise(resolve=>setTimeout(resolve,ms));
const check=(condition,message)=>{if(!condition)throw Error(message);};
const summary=values=>{
 if(!values.length)return null;
 const sorted=[...values].sort((a,b)=>a-b);
 const at=q=>Math.round(sorted[Math.ceil(sorted.length*q)-1]*1000)/1000;
 return {samples:values.length,p50:at(.5),p95:at(.95),p99:at(.99)};
};
const heap=()=>typeof performance.memory?.usedJSHeapSize==='number'?performance.memory.usedJSHeapSize:null;

// Only procedural colour patches: no media files, microphone, system audio or network.
// Both cases replay the same immutable silent local Blob.
async function clip(width,height,fps){
 check(MediaRecorder.isTypeSupported(MIME),'native VP8 recording unavailable');
 const source=document.createElement('canvas');source.width=width;source.height=height;document.body.append(source);
 const ctx=source.getContext('2d',{alpha:false});
 const draw=i=>{
  ctx.fillStyle='rgb(180,35,20)';ctx.fillRect(0,0,width,height);
  ctx.fillStyle='rgb(30,75,210)';ctx.fillRect(width/2,0,width/2,height);
  ctx.fillStyle=i%2?'white':'black';ctx.fillRect((i*19)%(width-30),height*.8,30,height*.2);
 };
 let stream,recorder;
 try{
  draw(0);stream=source.captureStream(0);
  const [track]=stream.getVideoTracks();check(track&&typeof track.requestFrame==='function'&&!stream.getAudioTracks().length,'silent capture unavailable');
  recorder=new MediaRecorder(stream,{mimeType:MIME,videoBitsPerSecond:Math.max(1_000_000,width*height*fps/6)});
  const chunks=[];recorder.ondataavailable=e=>{if(e.data.size)chunks.push(e.data)};
  const stopped=new Promise((yes,no)=>{recorder.onstop=yes;recorder.onerror=e=>no(e.error||Error('recording error'));});
  recorder.start();const start=performance.now();
  // Short, deliberate fixture; no long-running stress on the host.
  for(let i=0;i<60;i++){await sleep(Math.max(0,start+i*1000/fps-performance.now()));draw(i);track.requestFrame();}
  await sleep(50);recorder.stop();await stopped;
  const blob=new Blob(chunks,{type:recorder.mimeType});check(blob.size>0&&blob.type===MIME,'empty/foreign recording');
  return blob;
 }finally{if(recorder&&recorder.state!=='inactive')recorder.stop();stream?.getTracks().forEach(t=>t.stop());source.remove();}
}
async function waitReady(video){
 if(video.readyState>=HTMLMediaElement.HAVE_METADATA)return;
 await new Promise((resolve,reject)=>{
  const timer=setTimeout(()=>reject(Error('metadata timeout')),5000);
  video.addEventListener('loadedmetadata',()=>{clearTimeout(timer);resolve();},{once:true});
  video.addEventListener('error',()=>{clearTimeout(timer);reject(Error('synthetic playback error'));},{once:true});
 });
}
async function run(blob,width,height,strategy){
 const url=URL.createObjectURL(blob),video=document.createElement('video'),canvas=document.createElement('canvas');
 Object.assign(video,{muted:true,defaultMuted:true,volume:0,loop:true,playsInline:true,preload:'auto'});
 canvas.width=width;canvas.height=height;document.body.append(canvas,video);
 let alive=true,renderer,gl,frameCallback=null,held=null,finish,fail;
 const result=new Promise((yes,no)=>{finish=yes;fail=no});
 const work=[],fences=[],gpuQueries=[],pixels=[],types={define:0,subimage:0};
 let maximumOutstanding=0,skips=0,previousPresented,previousNow,callbackCount=0,query=null,queryExt=null,disjoint=false;
 const beforeHeap=heap();let qualityBefore;
 const stop=error=>{if(alive)fail(error instanceof Error?error:Error(String(error)));};
 function cleanupWork(){
  if(query){gl?.endQuery(queryExt.TIME_ELAPSED_EXT);gl?.deleteQuery(query);query=null;}
  for(const item of fences)if(item.sync)gl?.deleteSync(item.sync);
  for(const item of gpuQueries)gl?.deleteQuery(item.query);
 }
 function poll(){
  if(!gl||gl.isContextLost())return;
  for(const item of fences){
   if(!item.sync)continue;
   const status=gl.clientWaitSync(item.sync,0,0);
   if(status===gl.ALREADY_SIGNALED||status===gl.CONDITION_SATISFIED){
    item.complete=performance.now()-item.start;gl.deleteSync(item.sync);item.sync=null;
   }else if(status===gl.WAIT_FAILED)throw Error('GPU fence wait failed');
  }
  if(queryExt){
   if(gl.getParameter(queryExt.GPU_DISJOINT_EXT))disjoint=true;
   for(const g of gpuQueries){
    if(g.done)continue;
    if(gl.getQueryParameter(g.query,gl.QUERY_RESULT_AVAILABLE)){
     g.ms=gl.getQueryParameter(g.query,gl.QUERY_RESULT)/1e6;g.done=true;
    }
   }
  }
 }
 function subscribe(){
  if(!alive||held||frameCallback!==null)return;
  frameCallback=video.requestVideoFrameCallback((now,metadata)=>{
   frameCallback=null;if(!alive)return;
   try{
    poll();callbackCount++;
    if(previousPresented!==undefined)skips+=Math.max(0,metadata.presentedFrames-previousPresented-1);
    previousPresented=metadata.presentedFrames;
    const record={callbackAt:performance.now(),mediaTime:metadata.mediaTime,interval:previousNow===undefined?null:now-previousNow};
    previousNow=now;
    held=record;
    const directVideo={video,url,ownerCurrent:()=>alive,frameCurrent:()=>alive&&held===record};
    renderer.select(async()=>({width,height,directVideo})).then(status=>{
     if(status!=='accepted'&&alive)stop(Error('source not accepted '+status));
    },stop);
   }catch(error){stop(error);}
  });
 }
 let watchdog;
 try{
  check(typeof video.requestVideoFrameCallback==='function','video frame callback unavailable');
  video.src=url;await waitReady(video);
  check(video.videoWidth===width&&video.videoHeight===height,'recorded dimensions changed');
  renderer=createBrowserRenderer(canvas,{
   dim:0,directUploadStrategy:strategy,onError:e=>stop(Error(String(e)+" "+JSON.stringify({strategy,held:!!held,ready:video.readyState,paused:video.paused,ended:video.ended,time:video.currentTime,duration:video.duration,frames:work.length}))),
   onResource(event){
    if(!held)return;
    if(event.type==='upload-start'){
     held.uploadAt=performance.now();
     if(queryExt){query=gl.createQuery();if(query)gl.beginQuery(queryExt.TIME_ELAPSED_EXT,query);}
    }
    else if(event.type==='uploaded'){
     held.uploadMs=performance.now()-held.uploadAt;
     held.kind=event.uploadKind;types[event.uploadKind]++;
    }
   },
   onPresented(){
    try{
     if(!held)return;
     // This is the SDK's logical completion callback, not physical presentation.
     const record=held;record.logicalMs=performance.now()-record.callbackAt;
     if(query){gl.endQuery(queryExt.TIME_ELAPSED_EXT);gpuQueries.push({query,record,done:false});query=null;}
     const fence=gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE,0);
     if(!fence)throw Error('GPU fence unavailable');
     fences.push({sync:fence,start:performance.now(),record});gl.flush();
     maximumOutstanding=Math.max(maximumOutstanding,fences.filter(x=>x.sync).length);
     // Only first/last samples are read back; timing summaries exclude them.
     if(work.length===0||work.length===17){
      const samples=[Math.floor(width/4),Math.floor(width*3/4)].map(x=>{
       const p=new Uint8Array(4);gl.readPixels(x,Math.floor(height/2),1,1,gl.RGBA,gl.UNSIGNED_BYTE,p);return [...p];
      });
      pixels.push(samples);
     }
     work.push(record);held=null;
     if(work.length===18){finish();return;}
     subscribe();
    }catch(error){stop(error);}
   },
  });
  gl=canvas.getContext('webgl2');
  queryExt=gl.getExtension('EXT_disjoint_timer_query_webgl2');
  renderer.validateSourceSize(width,height);renderer.resize(width,height);renderer.setVisible(true);
  await video.play();qualityBefore=video.getVideoPlaybackQuality?.();
  watchdog=setTimeout(()=>stop(Error('short A/B presentation sample timeout')),10000);
  subscribe();await result;
  renderer.setVisible(false);
  const until=performance.now()+1000;
  while(performance.now()<until){poll();if(fences.every(f=>!f.sync)&&gpuQueries.every(q=>q.done))break;await sleep(4);}
  const qualityAfter=video.getVideoPlaybackQuality?.();
  const stable=work.slice(3,-1),gpu=gpuQueries.filter(g=>g.done&&stable.includes(g.record));
  return {strategy,frames:work.length,callbacks:callbackCount,skips,textureDefinitions:types.define,subUploads:types.subimage,
    elapsedLogicalMs:Math.round(work.at(-1).callbackAt-work[0].callbackAt),
    callbackIntervalMs:summary(stable.map(r=>r.interval).filter(Number.isFinite)),
    cpuUploadCallMs:summary(stable.map(r=>r.uploadMs).filter(Number.isFinite)),
    logicalCallbackToPresentedMs:summary(stable.map(r=>r.logicalMs)),
    gpuElapsedMs:disjoint?null:summary(gpu.map(g=>g.ms)),
    fenceObservedCompleteMs:summary(fences.filter(f=>f.complete!==undefined&&stable.includes(f.record)).map(f=>f.complete)),
    unresolvedFences:fences.filter(f=>f.sync).length,maximumOutstanding,
    gpuTimerAvailable:!!queryExt,gpuDisjoint:disjoint,heapBefore:beforeHeap,heapAfter:heap(),decodedFrames:qualityAfter&&qualityBefore?qualityAfter.totalVideoFrames-qualityBefore.totalVideoFrames:null,droppedVideoFrames:qualityAfter&&qualityBefore?qualityAfter.droppedVideoFrames-qualityBefore.droppedVideoFrames:null,pixels
  };
 }finally{
  alive=false;clearTimeout(watchdog);
  if(frameCallback!==null)video.cancelVideoFrameCallback(frameCallback);
  cleanupWork();renderer?.close();video.pause();video.removeAttribute('src');video.load();video.remove();canvas.remove();URL.revokeObjectURL(url);
 }
}
try{
 const matrix=new URL(location.href).searchParams.get('matrix')==='full'
   ?[[1920,1080,30],[1920,1080,60],[3840,2160,30],[3840,2160,60]]:[[320,180,30]];
 const records=[];
 for(let i=0;i<matrix.length;i++){
  const [width,height,fps]=matrix[i];
  try{
   const blob=await clip(width,height,fps);
   const kinds=i%2?['reuse','redefine']:['redefine','reuse'];
   const cases=[];
   for(const mode of kinds){cases.push(await run(blob,width,height,mode));}
   const [baseline,reuse]=['redefine','reuse'].map(mode=>cases.find(c=>c.strategy===mode));
   check(baseline.textureDefinitions===18&&baseline.subUploads===0,'baseline call counts');
   check(reuse.textureDefinitions===1&&reuse.subUploads===17,'storage reuse call counts');
   check(JSON.stringify(baseline.pixels)===JSON.stringify(reuse.pixels),'different sampled pixels');
   check(baseline.pixels[0][0][0]>baseline.pixels[0][0][2]&&baseline.pixels[0][1][2]>baseline.pixels[0][1][0],'synthetic colour samples unavailable');
   records.push({width,height,fps,passed:true,blobBytes:blob.size,baseline,reuse});
  }catch(error){records.push({width,height,fps,passed:false,error:String(error)});}
 }
 await fetch('/result',{method:'POST',body:JSON.stringify({records})});
}catch(error){await fetch('/result',{method:'POST',body:JSON.stringify({error:String(error)})});}
