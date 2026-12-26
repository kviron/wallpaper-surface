import {test} from 'node:test';
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {createServer} from 'node:http';
import {readFile,mkdtemp,realpath,rm,access} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {dirname,basename,join} from 'node:path';
const root=new URL('../../',import.meta.url);
test('bounded owned frame stream real WebGL presentation',{timeout:45000},async()=>{
 const chrome=process.env.CHROMIUM_PATH;assert.ok(chrome);await access(chrome);
 const temp=await mkdtemp(join(tmpdir(),'wallpaper-sdk-stream-'));let browser,server;
 try{
  const routes=new Map([['/frame-stream-test.html',['examples/browser-webgl/frame-stream-test.html','text/html']],['/frame-stream-test-client.mjs',['examples/browser-webgl/frame-stream-test-client.mjs','text/javascript']],...['index','renderer','blur','video'].map(name=>['/package/'+name+'.mjs',['packages/browser-webgl/'+name+'.mjs','text/javascript']])]);
  let finish,reject;const result=new Promise((yes,no)=>{finish=yes;reject=no});
  server=createServer(async(req,res)=>{try{
   res.setHeader('content-security-policy',"default-src 'none'; script-src 'self'; connect-src 'self'");
   if(req.method==='POST'&&req.url==='/result'){const chunks=[];let total=0;for await(const chunk of req){total+=chunk.length;if(total>16384)throw Error('oversize');chunks.push(chunk)}const value=JSON.parse(Buffer.concat(chunks).toString('utf8'));res.end();finish(value);return;}
   const route=req.method==='GET'&&routes.get(req.url);if(!route){res.writeHead(404);res.end();return;}res.writeHead(200,{'content-type':route[1],'cache-control':'no-store'});res.end(await readFile(new URL(route[0],root)));
  }catch(error){res.writeHead(500);res.end();reject(error)}});
  server.listen(0,'127.0.0.1');await once(server,'listening');
  const args=['--headless','--disable-extensions','--disable-background-networking','--disable-component-update','--no-first-run','--user-data-dir='+temp];if(process.env.CHROMIUM_SOFTWARE_GL==='1')args.push('--use-angle=swiftshader','--enable-unsafe-swiftshader');
  browser=spawn(chrome,[...args,'http://127.0.0.1:'+server.address().port+'/frame-stream-test.html'],{windowsHide:true,stdio:'ignore'});browser.on('error',reject);browser.on('exit',code=>reject(Error('browser exited before result: '+code)));
  const watchdog=setTimeout(()=>reject(Error('browser probe timed out')),30000);try{const proof=await result;assert.equal(proof.passed,true,JSON.stringify(proof));assert.equal(proof.flood,100);assert.equal(proof.uploads,3);assert.equal(proof.releases,110);console.log(JSON.stringify(proof))}finally{clearTimeout(watchdog)}
 }finally{if(browser&&browser.exitCode===null&&browser.signalCode===null){const exited=once(browser,'exit');browser.kill();await exited.catch(()=>{})}server?.closeAllConnections();server?.close();const actual=await realpath(temp),base=await realpath(tmpdir());assert.equal(dirname(actual),base);assert.ok(basename(actual).startsWith('wallpaper-sdk-stream-'));await rm(actual,{recursive:true,force:true,maxRetries:12,retryDelay:200});}
});

