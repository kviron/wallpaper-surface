import {createFrameStreamSurface} from '/package/index.mjs';
const assert=(v,msg)=>{if(!v)throw Error(msg)};
const next=()=>new Promise(r=>requestAnimationFrame(r));
const equal=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
async function main(){
 const canvas=document.createElement('canvas'),abort=new AbortController();
 let gl,uploads=0,draws=0,releases=0,frames=[],errors=[],seen=new Set();
 const get=canvas.getContext.bind(canvas);
 canvas.getContext=(...args)=>{const context=get(...args);if(!gl){gl=context;const draw=gl.drawArrays.bind(gl);gl.drawArrays=(...args)=>{draws++;return draw(...args)};const up=gl.texImage2D.bind(gl);gl.texImage2D=(...a)=>{if(a[8] instanceof Uint8Array)uploads++;return up(...a)}}return context};
 const stream=createFrameStreamSurface({canvas,signal:abort.signal,maxFrameBytes:16,onError:e=>errors.push(String(e)),onFrame:r=>{const bytes=new Uint8Array(4);gl.readPixels(0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,bytes);frames.push({first:r.first,sequence:r.sequence,source:r.source.id,size:r.size.serial,pixel:[...bytes]})}});
 let id=0;
 function offer(permit,sequence,pixels){
  const lease=++id;
  return stream.offerFrame(permit,{sequence,pixels,release:()=>{assert(!seen.has(lease),'duplicate release');seen.add(lease);releases++;}});
 }
 const pixel=color=>new Uint8Array(color);
 const source=(id,revision)=>({id,revision});
 const size=(serial,width=1,height=1)=>({serial,width,height,dpr:1});
 assert(stream.beginSource(source('a',1))&&stream.resize(size(1))&&!stream.currentPermit(),'initial hidden');
 stream.setVisible(true);const p=stream.currentPermit();assert(p,'initial permit');
 const blue=[12,34,200,255],red=[211,40,9,255],green=[11,222,33,255];
 const flood=Array.from({length:100},(_,i)=>offer(p,i+1,pixel(i===99?blue:red)));
 assert(releases===99&&uploads===0,'synchronous flood must release 99, upload zero');
 const receipts=await Promise.all(flood);
 assert(receipts.slice(0,99).every(r=>r.status==='superseded')&&receipts[99].status==='presented'&&receipts[99].first,'latest receipt');
 assert(uploads===1&&equal(frames[0].pixel,blue),'latest exact color');
 assert((await offer(p,100,pixel(red))).status==='stale','duplicate sequence');
 assert((await offer(p,101,new Uint8Array(3))).status==='failed','bad length not admitted');
 assert((await offer(p,101,pixel(red))).status==='presented','retry sequence');
 assert(!frames[1].first&&equal(frames[1].pixel,red),'second pixel');
 const old=offer(p,102,pixel(blue));assert(stream.beginSource(source('b',1)),'new source');
 const zero=new Uint8Array(4);gl.readPixels(0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,zero);assert(equal([...zero],[0,0,0,0]),'retired source not cleared');await next();await next();assert(draws===2,'retired source redrawn');
 assert((await old).status==='stale'&&!stream.beginSource(source('b',1)),'source replacement old');
 assert((await offer(p,103,pixel(red))).status==='stale','old permit');
 const q=stream.currentPermit();const resized=offer(q,1,pixel(red));
 assert(stream.resize(size(2,2,1))&&!stream.resize(size(1)),'resize serial');
 assert((await resized).status==='stale','old size revoked');await next();assert(draws===2,'retired size redrawn');
 const r=stream.currentPermit(),hidden=offer(r,1,pixel([...green,...green]));
 stream.setVisible(false);assert((await hidden).status==='hidden'&&!stream.currentPermit(),'hide revokes');
 await next();assert(uploads===2,'hidden no upload');stream.setVisible(true);
 await next();assert(draws===2,'retired visibility redrawn');assert((await offer(r,2,pixel([...green,...green]))).status==='stale','old visibility permit');
 const s=stream.currentPermit();assert((await offer(s,1,pixel([...green,...green]))).status==='presented','new visible frame');
 assert(frames[2].first&&frames[2].size===2&&frames[2].source==='b'&&equal(frames[2].pixel,green),'resized pixel');
 const late=offer(s,2,pixel([...red,...red]));abort.abort();assert((await late).status==='disposed','abort pending');
 await next();assert(uploads===3&&frames.length===3&&errors.length===0,'no late draw');
 assert(seen.size===id&&releases===id,'every lease released');
 return {passed:true,flood:flood.length,uploads,releases,frames};
}
let result;try{result=await main()}catch(e){result={passed:false,error:String(e),stack:e.stack}}
await fetch('/result',{method:'POST',body:JSON.stringify(result)});
