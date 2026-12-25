import { test } from "node:test";
import assert from "node:assert/strict";
import {spawn} from "node:child_process";
import {createServer} from "node:http";
import {createInterface} from "node:readline";
import {once} from "node:events";
import {access,mkdtemp,readFile,realpath,rm} from "node:fs/promises";
import {basename,dirname,join} from "node:path";
import {tmpdir} from "node:os";
import {fileURLToPath} from "node:url";

const here=new URL("../",import.meta.url);
async function removeProfile(profile){
 const resolved=await realpath(profile);
 const root=await realpath(tmpdir());
 if(dirname(resolved)!==root||!basename(resolved).startsWith("wallpaper-sdk-"))throw Error("Unexpected QA profile path");
 await rm(resolved,{recursive:true,force:true,maxRetries:5,retryDelay:120});
}
const fixture=`<!doctype html><meta charset="utf-8"><canvas></canvas><script type="module">
import {createCanvasPresenter} from "/presenter";
const c=document.querySelector("canvas"),host=createCanvasPresenter(c);
try{
 let generation=null, permit=null;
 for (const expected of [[20,30,60,70],[10,20,30,40,50,60,70,80],[5,10,15,20,25,30,35,40]]) {
  const {g,s,w,h,bytes}=await (await fetch("/frame")).json();
  if(g!==generation){permit=host.configure(g,w,h);generation=g;}
  if(host.paint(permit,s,new Uint8ClampedArray(bytes))!=="presented")throw Error("not presented");
  const actual=[...c.getContext("2d").getImageData(0,0,w,h).data];
  if(JSON.stringify(actual)!==JSON.stringify(expected.flatMap(v=>[v,v,v,255])))throw Error("pixel mismatch");
  if(!(await fetch("/ack",{method:"POST",body:"presented "+g+" "+s})).ok)throw Error("ack rejected");
 }
 await fetch("/complete",{method:"POST",body:"received three frames"});
}catch(e){await fetch("/complete",{method:"POST",body:"failed: "+e.message});}finally{host.close();}
</script>`;

test("native Rust leases -> browser canvas readback -> exact native acknowledgements", {timeout:30000}, async()=>{
 const executable=process.env.CHROMIUM_PATH;
 assert.ok(executable,"Set CHROMIUM_PATH to an installed Chromium/Chrome executable.");
 const binary=process.env.SDK_PROBE_PATH??fileURLToPath(new URL("target/release/examples/stdio_probe"+(process.platform==="win32"?".exe":""),here));
 await access(executable);await access(binary);
 const profile=await mkdtemp(join(tmpdir(),"wallpaper-sdk-browser-"));
 const probe=spawn(binary,[],{stdio:["pipe","pipe","inherit"],windowsHide:true});
 const exit=once(probe,"exit");
 const lines=createInterface({input:probe.stdout,crlfDelay:Infinity})[Symbol.asyncIterator]();
 let resolve,reject,pending=null;
 const finished=new Promise((yes,no)=>{resolve=yes;reject=no;});
 let browser;
 const server=createServer(async(req,res)=>{
  try{
   const url=req.url;
   if(req.method==="GET"&&url==="/"){res.writeHead(200,{"content-type":"text/html"});res.end(fixture);return;}
   if(req.method==="GET"&&url==="/presenter"){res.writeHead(200,{"content-type":"text/javascript"});res.end(await readFile(new URL("web/canvas-presenter.mjs",here)));return;}
   if(req.method==="GET"&&url==="/frame"&&pending===null){
    const {value}=await lines.next();
    const m=/^(\d+) (\d+) (\d+) (\d+) (\[.*\])$/.exec(value??""); assert.ok(m,"native frame missing");
    const [,g,s,w,h,data]=m;pending="presented "+g+" "+s;res.setHeader("content-type","application/json");
    res.end(JSON.stringify({g,s,w:+w,h:+h,bytes:JSON.parse(data)}));return;
   }
   if(req.method==="POST"&&(url==="/ack"||url==="/complete")){
    let message="";for await(const chunk of req){message+=chunk.toString();if(message.length>128)throw Error("unexpected test message");}
    if(url==="/ack"){assert.equal(message,pending);probe.stdin.write(message+"\n");pending=null;res.end();return;}
    assert.equal(message,"received three frames");res.end();resolve();return;
   }
   res.writeHead(404);res.end();
  } catch(e){res.writeHead(400);res.end();reject(e);}
 });
 const watchdog=setTimeout(()=>reject(Error("Timed out waiting for the synthetic bridge")),24000);
 try {
  server.listen(0,"127.0.0.1");await once(server,"listening");
  browser=spawn(executable,["--headless", "--no-first-run","--disable-extensions","--disable-background-networking","--user-data-dir="+profile,
    "http://127.0.0.1:"+server.address().port+"/"],{stdio:"ignore",windowsHide:true});
  browser.on("error",reject); probe.on("error",reject);
  await finished;assert.deepEqual(await exit,[0,null]);
 } finally {
  clearTimeout(watchdog);probe.stdin.end();probe.kill();
  if(browser&&browser.exitCode===null){const exited=once(browser,"exit");browser.kill();await exited.catch(()=>{});}
  server.closeAllConnections();server.close();
  // Only the private mkdtemp profile created above belongs to this QA run.
  await removeProfile(profile);
 }
});

test("canvas fixture: real pixels, stale permits, failure recovery and terminal close", {timeout:30000}, async()=>{
 const executable=process.env.CHROMIUM_PATH;
 assert.ok(executable,"Set CHROMIUM_PATH to an installed Chromium/Chrome executable.");
 await access(executable);
 const profile=await mkdtemp(join(tmpdir(),"wallpaper-sdk-fixture-"));
 const routes=new Map([
  ["/tests/canvas.html",["tests/canvas.html","text/html"]],
  ["/web/canvas-presenter.mjs",["web/canvas-presenter.mjs","text/javascript"]],
 ]);
 let browser;
 const server=createServer(async(req,res)=>{
  try{
   const item=req.method==="GET"&&routes.get(req.url);
   if(!item){res.writeHead(404);res.end();return;}
   res.writeHead(200,{"content-type":item[1]});
   res.end(await readFile(new URL(item[0],here)));
  }catch{res.writeHead(500);res.end();}
 });
 try{
  server.listen(0,"127.0.0.1");await once(server,"listening");
  let output="",stderr="";
  browser=spawn(executable,["--headless","--no-first-run","--disable-extensions","--disable-background-networking",
   "--enable-logging=stderr","--dump-dom","--virtual-time-budget=3000","--user-data-dir="+profile,
   "http://127.0.0.1:"+server.address().port+"/tests/canvas.html"],{windowsHide:true,stdio:["ignore","pipe","pipe"]});
  browser.stdout.on("data",chunk=>output+=chunk.toString());
  browser.stderr.on("data",chunk=>stderr+=chunk.toString());
  assert.deepEqual(await once(browser,"close"),[0,null]);
  assert.match(output,/<output id="result">passed<\/output>/);
  assert.doesNotMatch(stderr,/CONSOLE.*(?:Uncaught|TypeError|RangeError|unexpected value|failed: )/);
 }finally{
  if(browser&&browser.exitCode===null&&browser.signalCode===null){const exited=once(browser,"close");browser.kill();await exited.catch(()=>{});}
  server.closeAllConnections();server.close();
  await removeProfile(profile);
 }
});
