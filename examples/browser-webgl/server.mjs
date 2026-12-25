import {createServer} from 'node:http';
import {readFile} from 'node:fs/promises';
import {dirname,resolve,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
const here=dirname(fileURLToPath(import.meta.url));
/** Only fixed demo/package members are served; no request-derived paths. */
export function createDemoServer({packageRoot=resolve(here,'../../packages/browser-webgl'),onResult}={}){
 const routes=new Map([['/',[join(here,'index.html'),'text/html']],['/demo.mjs',[join(here,'demo.mjs'),'text/javascript']],['/entry.mjs',[join(here,'entry.mjs'),'text/javascript']],['/package/index.mjs',[join(packageRoot,'index.mjs'),'text/javascript']],['/package/renderer.mjs',[join(packageRoot,'renderer.mjs'),'text/javascript']],['/package/blur.mjs',[join(packageRoot,'blur.mjs'),'text/javascript']],['/package/video.mjs',[join(packageRoot,'video.mjs'),'text/javascript']]]);
 if(onResult){routes.set('/blur-goldens.json',[resolve(here,'../../tests/blur-goldens.json'),'application/json']);routes.set('/display-goldens.json',[resolve(here,'../../tests/display-goldens.json'),'application/json']);routes.set('/test.html',[join(here,'test.html'),'text/html']);routes.set('/test-client.mjs',[join(here,'test-client.mjs'),'text/javascript']);routes.set('/video-test.html',[join(here,'video-test.html'),'text/html']);routes.set('/video-test-client.mjs',[join(here,'video-test-client.mjs'),'text/javascript']);}
 return createServer(async(req,res)=>{
  try{
   res.setHeader('content-security-policy',"default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; img-src blob: data:; media-src blob:");
   res.setHeader('cache-control','no-store');
   if(onResult&&req.method==='POST'&&req.url==='/result'){
    const chunks=[];let total=0;for await(const chunk of req){total+=chunk.length;if(total>16384)throw Error('Oversized test result');chunks.push(chunk);}
    const value=JSON.parse(Buffer.concat(chunks).toString('utf8'));res.end();onResult(value);return;
   }
   const file=req.method==='GET'&&routes.get(req.url);
   if(!file){res.writeHead(404);res.end();return;}
   res.writeHead(200,{'content-type':file[1]});res.end(await readFile(file[0]));
  }catch(error){res.writeHead(500);res.end();if(onResult)onResult({passed:false,error:String(error)});}
 });
}
if(process.argv[1]&&pathToFileURL(resolve(process.argv[1])).href===import.meta.url){
 const server=createDemoServer();server.listen(0,'127.0.0.1',()=>console.log('Open the local synthetic demo at http://127.0.0.1:'+server.address().port+'/'));
}
