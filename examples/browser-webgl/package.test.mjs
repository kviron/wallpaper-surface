import {test} from 'node:test';
import assert from 'node:assert/strict';
import {spawn,execFileSync} from 'node:child_process';
import {once} from 'node:events';
import {createHash} from 'node:crypto';
import {mkdtemp,readFile,realpath,rm,access,mkdir,rename} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {dirname,basename,resolve,join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {createDemoServer} from './server.mjs';
const here=dirname(fileURLToPath(import.meta.url)),source=resolve(here,'../../packages/browser-webgl');
const files=['LICENSE','NOTICE','README.md','blur.mjs','index.d.ts','index.mjs','package.json','renderer.mjs','video.mjs'];
const digest=(bytes,algorithm,encoding)=>createHash(algorithm).update(bytes).digest(encoding);
async function installedNpm(){
 const node=dirname(process.execPath);
 for(const candidate of [process.env.npm_execpath,join(node,'node_modules/npm/bin/npm-cli.js'),resolve(node,'../lib/node_modules/npm/bin/npm-cli.js'),'/usr/share/nodejs/npm/bin/npm-cli.js'].filter(Boolean)){
  try{await access(candidate);if(candidate.endsWith('.js')||candidate.endsWith('.cjs'))return candidate;}catch{}
 }
 throw Error('Installed npm CLI not found; no package download is attempted');
}

test('private ESM tarball and standalone procedural browser example', {timeout:60000},async()=>{
 const chrome=process.env.CHROMIUM_PATH;assert.ok(chrome,'CHROMIUM_PATH must name an installed Chrome/Chromium; browser check is not skipped');await access(chrome);
 const npmCli=await installedNpm(),temp=await mkdtemp(join(tmpdir(),'wallpaper-sdk-standalone-browser-'));
 let browser,server;
 try {
  const npm=args=>execFileSync(process.execPath,[npmCli,...args],{cwd:source,encoding:'utf8',stdio:['ignore','pipe','pipe']});
  const tar=args=>execFileSync('tar',args,{cwd:temp,encoding:'utf8',stdio:['ignore','pipe','pipe']});
  const check=record=>{assert.equal(record.name,'@wallpaper-surface/browser-webgl');assert.equal(record.version,'0.1.0');assert.deepEqual(record.files.map(f=>f.path).sort(),files);assert.deepEqual(record.bundled,[]);};
  const [dry]=JSON.parse(npm(['pack','--offline','--ignore-scripts','--dry-run','--json']));check(dry);
  const [packed]=JSON.parse(npm(['pack','--offline','--ignore-scripts','--pack-destination',temp,'--json']));check(packed);
  assert.equal(packed.filename,'wallpaper-surface-browser-webgl-0.1.0.tgz');
  const archive=join(temp,packed.filename),bytes=await readFile(archive),integrity='sha512-'+digest(bytes,'sha512','base64');
  assert.equal(packed.integrity,integrity);assert.equal(dry.integrity,integrity);assert.equal(packed.shasum,digest(bytes,'sha1','hex'));
  assert.deepEqual(tar(['-tf',archive]).trim().split(/\r?\n/).sort(),files.map(f=>'package/'+f));
  assert.ok(tar(['-tvf',archive]).trim().split(/\r?\n/).every(line=>line.startsWith('-')),'only regular files');
  tar(['-xf',archive]);const consumer=join(temp,'consumer'),extracted=join(consumer,'node_modules','@wallpaper-surface','browser-webgl');
  await mkdir(dirname(extracted),{recursive:true});await rename(join(temp,'package'),extracted);
  for(const file of files)assert.deepEqual(await readFile(join(extracted,file)),await readFile(join(source,file)));
  const packageJson=JSON.parse(await readFile(join(extracted,'package.json'),'utf8'));
  assert.equal(packageJson.private,true);assert.equal(packageJson.license,'Apache-2.0');assert.equal(packageJson.author,'kviron');assert.equal(packageJson.repository.url,'https://github.com/kviron/wallpaper-surface.git');assert.deepEqual(await readFile(join(extracted,'LICENSE')),await readFile(resolve(here,'../../','LICENSE')));const browserNotice=await readFile(join(extracted,'NOTICE'));assert.ok((await readFile(resolve(here,'../../','NOTICE'),'utf8')).startsWith(browserNotice.toString('utf8').trimEnd()));assert.equal(browserNotice.toString('utf8').trimEnd(),'Wallpaper Surface SDK\nCopyright 2026 kviron');assert.equal(packageJson.scripts,undefined);assert.equal(packageJson.dependencies,undefined);
  execFileSync(process.execPath,['--input-type=module','-e',"import {imageSurfaceFactory,createImageSurface,videoSurfaceFactory,createVideoSurface,createCompressedTextureSurface,createRgbaSurface,createFrameStreamSurface} from '@wallpaper-surface/browser-webgl';if(imageSurfaceFactory.apiVersion!==1||imageSurfaceFactory.create!==createImageSurface||videoSurfaceFactory.apiVersion!==1||videoSurfaceFactory.create!==createVideoSurface||typeof createCompressedTextureSurface!=='function'||typeof createRgbaSurface!=='function'||typeof createFrameStreamSurface!=='function')throw Error('wrong public export');"],{cwd:consumer,stdio:['ignore','pipe','pipe']});
  const profile=join(temp,'browser-profile');await mkdir(profile);
  let finish,reject;
  const result=new Promise((yes,no)=>{finish=yes;reject=no;});
  server=createDemoServer({packageRoot:extracted,onResult:finish});server.listen(0,'127.0.0.1');await once(server,'listening');
  // Software GL is explicit and opt-in for hosts with no physical GPU. This
  // flag is only appropriate for our trusted local synthetic page, not untrusted wallpaper content.
  const software=process.env.CHROMIUM_SOFTWARE_GL==='1';
  const args=['--headless','--disable-extensions','--disable-background-networking','--disable-component-update','--no-first-run','--user-data-dir='+profile];
  if(software)args.push('--use-angle=swiftshader','--enable-unsafe-swiftshader');
  browser=spawn(chrome,[...args,'http://127.0.0.1:'+server.address().port+'/test.html'],{windowsHide:true,stdio:'ignore'});browser.on('error',reject);browser.on('exit',code=>reject(Error('Browser exited before proof: '+code)));
  const watchdog=setTimeout(()=>reject(Error('Standalone browser proof timed out')),30000);
  try{const proof=await result;assert.equal(proof.passed,true,proof.error);assert.equal(proof.decodeCount,3);assert.ok(proof.frames.length>=4);assert.deepEqual(proof.display,{rustCases:13,frames:14,sourceUploads:1,decodes:1,hiddenRetained:true,invalidRetained:true});assert.deepEqual(proof.wideFit,{width:4001,height:1081,checkedPixels:4001,diagnosticSource:2577});assert.deepEqual(proof.blur,{frames:6,decodes:1,sourceUploads:1,offscreenPasses:6,allocated:2,released:3,hiddenInert:true,identity:true});assert.deepEqual(proof.largeBlur,{pixels:66563,frames:3,passes:40,storage:5,uploads:2,deletes:6,wideCarry:true});assert.deepEqual(proof.reentrantBlur,{uploads:3,passes:4,frames:2,hiddenInert:true,retiredInert:true});assert.deepEqual(proof.rawTransition,{mixExact:true,transparentEndpoints:true,interior:true,independentFit:true});assert.deepEqual(proof.reentrantCandidate,{hideInert:true,closedInert:true,retained:true});assert.deepEqual(proof.imageTransition,{supersededClosed:true,latestCoalesced:true,hiddenFreeze:true,candidateFailureRetained:true,disposedLateClosed:true,maxSourceTextures:2,uploads:4,retired:4});console.log(JSON.stringify({version:packed.version,integrity,files,softwareGLRequested:software,proof}));}
  finally{clearTimeout(watchdog);}
 }finally{
  if(browser&&browser.exitCode===null&&browser.signalCode===null){const exited=once(browser,'exit');browser.kill();await exited.catch(()=>{});}
  server?.closeAllConnections();server?.close();
  const resolved=await realpath(temp),base=await realpath(tmpdir());assert.equal(dirname(resolved),base);assert.ok(basename(resolved).startsWith('wallpaper-sdk-standalone-browser-'));
  await rm(resolved,{recursive:true,force:true,maxRetries:12,retryDelay:200});
 }
});

test('root Git-entry ESM package exports the canonical browser implementation', {timeout:30000},async()=>{
 const root=resolve(here,'../..'),npmCli=await installedNpm(),temp=await mkdtemp(join(tmpdir(),'wallpaper-sdk-root-browser-'));
 const expected=['LICENSE','NOTICE','README.md','package.json','packages/browser-webgl/LICENSE','packages/browser-webgl/NOTICE','packages/browser-webgl/README.md','packages/browser-webgl/blur.mjs','packages/browser-webgl/index.d.ts','packages/browser-webgl/index.mjs','packages/browser-webgl/renderer.mjs','packages/browser-webgl/video.mjs'];
 try {
  const npm=args=>execFileSync(process.execPath,[npmCli,...args],{cwd:root,encoding:'utf8',stdio:['ignore','pipe','pipe']});
  const tar=args=>execFileSync('tar',args,{cwd:temp,encoding:'utf8',stdio:['ignore','pipe','pipe']});
  const check=record=>{assert.equal(record.name,'@wallpaper-surface/sdk');assert.equal(record.version,'0.1.0');assert.deepEqual(record.files.map(f=>f.path).sort(),expected);assert.deepEqual(record.bundled,[]);};
  const [dry]=JSON.parse(npm(['pack','--offline','--ignore-scripts','--dry-run','--json']));check(dry);
  const [packed]=JSON.parse(npm(['pack','--offline','--ignore-scripts','--pack-destination',temp,'--json']));check(packed);
  assert.equal(packed.filename,'wallpaper-surface-sdk-0.1.0.tgz');
  const bytes=await readFile(join(temp,packed.filename)),integrity='sha512-'+digest(bytes,'sha512','base64');
  assert.equal(packed.integrity,integrity);assert.equal(dry.integrity,integrity);assert.equal(packed.shasum,digest(bytes,'sha1','hex'));
  assert.deepEqual(tar(['-tf',packed.filename]).trim().split(/\r?\n/).sort(),expected.map(f=>'package/'+f));
  assert.ok(tar(['-tvf',packed.filename]).trim().split(/\r?\n/).every(line=>line.startsWith('-')),'only regular files');
  tar(['-xf',packed.filename]);const consumer=join(temp,'consumer'),extracted=join(consumer,'node_modules','@wallpaper-surface','sdk');
  await mkdir(dirname(extracted),{recursive:true});await rename(join(temp,'package'),extracted);
  for(const file of expected)assert.deepEqual(await readFile(join(extracted,file)),await readFile(join(root,file)));
  const manifest=JSON.parse(await readFile(join(extracted,'package.json'),'utf8'));
  assert.equal(manifest.private,true);assert.equal(manifest.license,'Apache-2.0');assert.equal(manifest.author,'kviron');assert.equal(manifest.repository.url,'https://github.com/kviron/wallpaper-surface.git');
  assert.equal(manifest.scripts,undefined);assert.equal(manifest.dependencies,undefined);
  assert.deepEqual(manifest.exports,{'./browser-webgl':{types:'./packages/browser-webgl/index.d.ts',import:'./packages/browser-webgl/index.mjs'}});
  execFileSync(process.execPath,['--input-type=module','-e',"import {imageSurfaceFactory,createImageSurface,videoSurfaceFactory,createVideoSurface,createCompressedTextureSurface,createRgbaSurface,createFrameStreamSurface} from '@wallpaper-surface/sdk/browser-webgl';if(imageSurfaceFactory.apiVersion!==1||imageSurfaceFactory.create!==createImageSurface||videoSurfaceFactory.apiVersion!==1||videoSurfaceFactory.create!==createVideoSurface||typeof createCompressedTextureSurface!=='function'||typeof createRgbaSurface!=='function'||typeof createFrameStreamSurface!=='function')throw Error('wrong public export');"],{cwd:consumer,stdio:['ignore','pipe','pipe']});
  console.log(JSON.stringify({name:packed.name,version:packed.version,integrity,files:expected}));
 }finally{
  const resolved=await realpath(temp),base=await realpath(tmpdir());assert.equal(dirname(resolved),base);assert.ok(basename(resolved).startsWith('wallpaper-sdk-root-browser-'));
  await rm(resolved,{recursive:true,force:true,maxRetries:12,retryDelay:200});
 }
});