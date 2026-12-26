import {test} from 'node:test';
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {createServer} from 'node:http';
import {readFile,mkdtemp,realpath,rm,access} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {dirname,basename,join} from 'node:path';
const root=new URL('../../',import.meta.url);
test('synthetic local direct video texture redefine vs reuse (public default unchanged)',{timeout:120000},async()=>{
 const chrome=process.env.CHROMIUM_PATH;
 assert.ok(chrome,'CHROMIUM_PATH must name local Chrome or Chromium');
 await access(chrome);
 const temp=await mkdtemp(join(tmpdir(),'wallpaper-sdk-upload-ab-'));
 let browser,server;
 try{
  const full=process.env.SDK_UPLOAD_AB_MATRIX==='full';
  const routes=new Map([
   ['/upload-ab.html',['examples/browser-webgl/upload-ab.html','text/html']],
   ['/upload-ab-client.mjs',['examples/browser-webgl/upload-ab-client.mjs','text/javascript']],
   ['/package/renderer.mjs',['packages/browser-webgl/renderer.mjs','text/javascript']],
   ['/package/blur.mjs',['packages/browser-webgl/blur.mjs','text/javascript']],
  ]);
  let finish,reject;const result=new Promise((yes,no)=>{finish=yes;reject=no});
  server=createServer(async(req,res)=>{
   try{
    res.setHeader('content-security-policy',"default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; connect-src 'self'; media-src blob:");
    if(req.url==='/result'&&req.method==='POST'){
     const chunks=[];let total=0;for await(const chunk of req){total+=chunk.length;if(total>65536)throw Error('result too large');chunks.push(chunk);}
     const json=JSON.parse(Buffer.concat(chunks).toString('utf8'));res.end();finish(json);return;
    }
    const route=req.method==='GET'&&routes.get(new URL(req.url,'http://127.0.0.1').pathname);
    if(!route){res.writeHead(404);res.end();return;}
    res.writeHead(200,{'content-type':route[1],'cache-control':'no-store'});res.end(await readFile(new URL(route[0],root)));
   }catch(error){res.writeHead(500);res.end();reject(error);}
  });
  server.listen(0,'127.0.0.1');await once(server,'listening');
  const args=['--headless','--disable-extensions','--disable-background-networking','--disable-component-update','--no-first-run','--user-data-dir='+temp];
  if(process.env.CHROMIUM_SOFTWARE_GL==='1')args.push('--use-angle=swiftshader','--enable-unsafe-swiftshader');
  browser=spawn(chrome,[...args,'http://127.0.0.1:'+server.address().port+'/upload-ab.html?matrix='+(full?'full':'small')],{windowsHide:true,stdio:'ignore'});
  browser.on('error',reject);browser.on('exit',code=>reject(Error('browser exited before result: '+code)));
  const watchdog=setTimeout(()=>reject(Error('A/B browser probe timed out')),full?100000:30000);
  try{
   const proof=await result;
   console.log(JSON.stringify({softwareGLRequested:process.env.CHROMIUM_SOFTWARE_GL==='1',...proof}));
   assert.ok(Array.isArray(proof.records),JSON.stringify(proof));
   assert.equal(proof.records.length,full?4:1);
   for(const record of proof.records){
    assert.equal(record.passed,true,JSON.stringify(record));
    assert.equal(record.baseline.textureDefinitions,18);
    assert.equal(record.reuse.textureDefinitions,1);
    assert.equal(record.reuse.subUploads,17);
    assert.deepEqual(record.baseline.pixels,record.reuse.pixels);
    assert.equal(record.baseline.unresolvedFences,0,"reference GPU completion probe");
    assert.equal(record.reuse.unresolvedFences,0,"reuse GPU completion probe");
   }
  }finally{clearTimeout(watchdog);}
 }finally{
  if(browser&&browser.exitCode===null&&browser.signalCode===null){const exited=once(browser,'exit');browser.kill();await exited.catch(()=>{});}
  server?.closeAllConnections();server?.close();
  const actual=await realpath(temp),base=await realpath(tmpdir());assert.equal(dirname(actual),base);assert.ok(basename(actual).startsWith('wallpaper-sdk-upload-ab-'));
  await rm(actual,{recursive:true,force:true,maxRetries:12,retryDelay:200});
 }
});
