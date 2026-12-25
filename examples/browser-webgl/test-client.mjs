import {mountDemo} from './demo.mjs';
const assert=(condition,message)=>{if(!condition)throw Error(message);};
const equal=(a,b)=>assert(JSON.stringify(a)===JSON.stringify(b),JSON.stringify({a,b}));
const wait=async(pred)=>{const start=performance.now();while(!pred()){if(performance.now()-start>5000)throw Error('Frame/status timeout');await new Promise(r=>setTimeout(r,15));}};
const nextFrames=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
let frames=[],decodeCount=0;
const decode=globalThis.createImageBitmap.bind(globalThis);globalThis.createImageBitmap=(...args)=>{decodeCount++;return decode(...args);};
const demo=mountDemo(document.querySelector('#demo'),{observeFrame(canvas,frame,source){
 const c=document.createElement('canvas');c.width=c.height=1;const g=c.getContext('2d');g.drawImage(canvas,Math.floor(frame.width/4),Math.floor(frame.height/2),1,1,0,0,1,1);
 frames.push({serial:frame.serial,width:frame.width,height:frame.height,source:source.revision,pixel:[...g.getImageData(0,0,1,1).data]});
}});
const last=()=>frames.at(-1),status=()=>demo.status.value;
try {
 demo.pause();await demo.replace();await nextFrames();equal(decodeCount,0);equal(frames.length,0);equal(status(),'paused');
 demo.resume();await wait(()=>status()==='live');equal(decodeCount,1);equal(last().pixel,[135,26,15,255]);assert(demo.fallback.hidden,'live frame reveals surface');
 const first=frames.length;demo.resize();await wait(()=>status()==='live'&&last().width===320&&last().height===180);assert(frames.length>first,'resize presents latest size');equal(decodeCount,1);
 demo.pause();equal(status(),'paused');assert(!demo.fallback.hidden,'pause retains fallback');const paused=frames.length;await nextFrames();equal(frames.length,paused);
 demo.resume();await wait(()=>status()==='live');equal(decodeCount,1);
 await demo.replace({alternate:true});await wait(()=>status()==='live'&&last().source===2);equal(last().pixel,[30,60,120,255]);equal(decodeCount,2);
 demo.dispose();const disposed=frames.length;await nextFrames();equal(frames.length,disposed);equal(status(),'disposed fallback');assert(!demo.stage.querySelector('canvas'),'disposed canvas detached');
 await demo.replace({invalid:true});await wait(()=>status()==='error fallback');equal(frames.length,disposed);assert(!demo.stage.querySelector('canvas'),'failed canvas detached');equal(decodeCount,3);
 demo.destroy();
 globalThis.createImageBitmap=decode;
 await fetch('/result',{method:'POST',body:JSON.stringify({passed:true,decodeCount,frames,final:'error fallback',notes:'synthetic procedural PNG, logical browser frames only'})});
}catch(error){demo.destroy();await fetch('/result',{method:'POST',body:JSON.stringify({passed:false,error:String(error)})});}
