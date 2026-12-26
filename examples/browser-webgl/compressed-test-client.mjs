import {createCompressedTextureSurface,createRgbaSurface} from '/package/index.mjs';
const assert=(condition,why)=>{if(!condition)throw Error(why)};
const next=()=>new Promise(resolve=>requestAnimationFrame(resolve));
const wait=async(predicate)=>{for(let i=0;i<180;i++){if(predicate())return;await next()}throw Error('timeout')};
const rgb=(...bytes)=>new Uint8Array(bytes);
const cpu=await (await fetch('/fallback-fixtures.json')).json();
const variants=cpu.map(({format,blocks,expected})=>[format,new Uint8Array(blocks),expected]);
const size=(serial,width=4,height=4)=>({serial,width,height,dpr:1});
function fixture(format,bytes,width=4,height=4){return {kind:'compressed-texture',id:'synthetic',revision:1,format,width,height,blocks:new Blob([bytes],{type:'application/octet-stream'})};}
async function probe(format,bytes,expected){
 const canvas=document.createElement('canvas'),abort=new AbortController();let gl,uploads=[],raw=0,frames=[],errors=[],opens=0;
 const get=canvas.getContext.bind(canvas);
 canvas.getContext=(...args)=>{opens++;gl=get(...args);const compressed=gl.compressedTexImage2D.bind(gl),rgba=gl.texImage2D.bind(gl);
  gl.compressedTexImage2D=(...args)=>{uploads.push(args[6].byteLength);return compressed(...args)};
  gl.texImage2D=(...args)=>{raw++;return rgba(...args)};return gl;};
 const surface=createCompressedTextureSurface({canvas,source:fixture(format,bytes),dim:0,signal:abort.signal,onFrame:s=>{const pixel=new Uint8Array(4);gl.readPixels(0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixel);frames.push({serial:s.serial,pixel:[...pixel]})},onError:e=>errors.push(String(e))});
 surface.resize(size(1));await next();assert(opens===0,'hidden startup');surface.setVisible(true);await wait(()=>frames.length||errors.length);
 assert(!errors.length,errors.join(';'));assert(JSON.stringify(frames[0].pixel)===JSON.stringify(expected),'pixel '+JSON.stringify(frames));
 surface.resize(size(2,8,8));await wait(()=>frames.at(-1).serial===2);assert(JSON.stringify(frames.at(-1).pixel)===JSON.stringify(expected),'resized pixel');
 surface.setVisible(false);const count=frames.length;surface.resize(size(3));await next();await next();assert(frames.length===count,'hidden frame submitted');surface.setVisible(true);await wait(()=>frames.at(-1).serial===3);assert(uploads.length===1&&uploads[0]===bytes.byteLength&&raw===0,'compressed-only upload');
 abort.abort();surface.resize(size(4));await next();assert(frames.at(-1).serial===3,'post-abort callback');return {format,expected,uploads,raw,frames};
}
async function delayedAndRows(){
 const bytes=rgb(0,248,0,0,0,0,0,0,31,0,0,0,0,0,0,0); // top red, bottom blue
 const source=fixture('bc1-rgba',bytes,4,8);const reads=[];
 source.blocks.arrayBuffer=()=>new Promise(resolve=>reads.push(()=>resolve(bytes.slice().buffer)));
 const canvas=document.createElement('canvas'),abort=new AbortController();let gl,uploads=0,frames=[],errors=[];
 const get=canvas.getContext.bind(canvas);canvas.getContext=(...args)=>{gl=get(...args);const up=gl.compressedTexImage2D.bind(gl);gl.compressedTexImage2D=(...args)=>{uploads++;return up(...args)};return gl;};
 const surface=createCompressedTextureSurface({canvas,source,dim:0,signal:abort.signal,onFrame:()=>{const samples=[];for(const y of [7,0]){const p=new Uint8Array(4);gl.readPixels(0,y,1,1,gl.RGBA,gl.UNSIGNED_BYTE,p);samples.push([...p]);}frames.push(samples)},onError:e=>errors.push(String(e))});
 surface.resize(size(1,4,8));surface.setVisible(true);await wait(()=>reads.length===1);surface.setVisible(false);reads[0]();await next();await next();assert(uploads===0&&frames.length===0,'hidden delayed read admitted');
 surface.setVisible(true);await wait(()=>reads.length===2);reads[1]();await wait(()=>frames.length||errors.length);assert(!errors.length&&uploads===1&&JSON.stringify(frames[0])===JSON.stringify([[255,0,0,255],[0,0,255,255]]),'row order or retry');surface.dispose();
 const revoked=fixture('bc1-rgba',bytes,4,8);let release;revoked.blocks.arrayBuffer=()=>new Promise(resolve=>release=()=>resolve(bytes.slice().buffer));const c2=document.createElement('canvas');const abort2=new AbortController();let late=0;const get2=c2.getContext.bind(c2);c2.getContext=(...args)=>{const context=get2(...args),up=context.compressedTexImage2D.bind(context);context.compressedTexImage2D=(...args)=>{late++;return up(...args)};return context;};
 const pending=createCompressedTextureSurface({canvas:c2,source:revoked,dim:0,signal:abort2.signal,onFrame:()=>late++,onError:()=>late++});pending.resize(size(1,4,8));pending.setVisible(true);await wait(()=>release);abort2.abort();release();await next();await next();assert(late===0,'abort delayed read admitted');return {reads:reads.length,uploads,frames,late};
}
async function explicitFallback({format,blocks,rgba,expected}){
 const canvas=document.createElement('canvas'),abort=new AbortController();let gl,compressedReads=0,rawReads=0,compressedUploads=0,uploads=[],frames=[],errors=[],fallback;
 const get=canvas.getContext.bind(canvas);canvas.getContext=(...args)=>{const context=get(...args);if(!gl){gl=context;const ext=gl.getExtension.bind(gl),up=gl.texImage2D.bind(gl),comp=gl.compressedTexImage2D.bind(gl);
  gl.getExtension=name=>name==='WEBGL_compressed_texture_s3tc'?null:ext(name);
  gl.texImage2D=(...args)=>{if(args[8] instanceof Uint8Array)uploads.push(args[8].byteLength);return up(...args)};
  gl.compressedTexImage2D=(...args)=>{compressedUploads++;return comp(...args)};}return context;};
 const source=fixture(format,new Uint8Array(blocks));const compressedRead=source.blocks.arrayBuffer.bind(source.blocks); source.blocks.arrayBuffer=()=>{compressedReads++;return compressedRead()};
 const pixels=new Blob([new Uint8Array(rgba)],{type:'application/octet-stream'}),rawRead=pixels.arrayBuffer.bind(pixels);pixels.arrayBuffer=()=>{rawReads++;return rawRead()};
 const denied=createCompressedTextureSurface({canvas,source,dim:0,signal:abort.signal,onFrame:()=>{throw Error('compressed frame despite missing extension')},onError:e=>{
  errors.push(String(e)); // Explicit host choice only after the unsupported renderer disposed itself.
  fallback=createRgbaSurface({canvas,source:{kind:'rgba8',id:'cpu-fallback',revision:1,width:4,height:4,pixels},dim:0,signal:abort.signal,onError:error=>errors.push(String(error)),onFrame:s=>{const data=new Uint8Array(4);gl.readPixels(0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,data);frames.push({serial:s.serial,pixel:[...data]})}});
  fallback.resize(size(1));fallback.setVisible(true);
 }});
 denied.resize(size(1));denied.setVisible(true);await wait(()=>frames.length||errors.length>1);
 assert(errors.length===1&&errors[0].includes('S3TC unavailable'),'unexpected fallback error '+errors);assert(compressedReads===0&&compressedUploads===0,'unsupported compressed input read/uploaded');
 assert(JSON.stringify(frames[0].pixel)===JSON.stringify(expected),'CPU fallback mismatch');
 fallback.resize(size(2,8,8));await wait(()=>frames.at(-1).serial===2);fallback.setVisible(false);const previous=frames.length;fallback.resize(size(3));await next();await next();assert(frames.length===previous,'hidden fallback drew');fallback.setVisible(true);await wait(()=>frames.at(-1).serial===3);
 assert(rawReads===1&&uploads.length===1&&uploads[0]===64,'fallback uploaded repeatedly');assert(frames.every(f=>JSON.stringify(f.pixel)===JSON.stringify(expected)),'fallback changed pixel');abort.abort();await next();return {format,expected,pixels:frames.at(-1).pixel,compressedReads,rawReads,compressedUploads,uploads};
}
async function main(){
 const records=[];for(const variant of variants)records.push(await probe(...variant));
 const canvas=document.createElement('canvas');const args={canvas,dim:0,signal:new AbortController().signal,onFrame:()=>{},onError:()=>{}};
 for(const source of [fixture('bc1-rgba',rgb(1)),fixture('bc1-rgba',rgb(0,0,0,0,0,0,0,0),5,4),fixture('bc7',rgb(0,0,0,0,0,0,0,0))]){let rejected=false;try{createCompressedTextureSurface({...args,source})}catch{rejected=true}assert(rejected,'invalid block descriptor accepted');}
 let errors=[],draws=0;const get=canvas.getContext.bind(canvas);canvas.getContext=(...args)=>{const gl=get(...args),extension=gl.getExtension.bind(gl);gl.getExtension=name=>name==='WEBGL_compressed_texture_s3tc'?null:extension(name);return gl;};
 const unsupported=createCompressedTextureSurface({...args,source:fixture(variants[0][0],variants[0][1]),onError:e=>errors.push(String(e)),onFrame:()=>draws++});unsupported.resize(size(1));unsupported.setVisible(true);await wait(()=>errors.length);assert(errors[0].includes('S3TC unavailable')&&draws===0,'unsupported extension not fail-closed');
 const fallbacks=[];for(const data of cpu)fallbacks.push(await explicitFallback(data));return {passed:true,records,errors,delayed:await delayedAndRows(),fallbacks};
}
let result;try{result=await main()}catch(error){result={passed:false,error:String(error),stack:error.stack}}await fetch('/result',{method:'POST',body:JSON.stringify(result)});