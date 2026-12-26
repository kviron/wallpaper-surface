import {test} from 'node:test';
import assert from 'node:assert/strict';
import {spawn,execFileSync} from 'node:child_process';
import {once} from 'node:events';
import {createHash} from 'node:crypto';
import {mkdtemp,readFile,realpath,rm,access,mkdir} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {dirname,basename,resolve,join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {createDemoServer} from './server.mjs';
const here=dirname(fileURLToPath(import.meta.url)),source=resolve(here,'../../packages/browser-webgl');
const files=['LICENSE','NOTICE','README.md','blur.mjs','index.d.ts','index.mjs','package.json','renderer.mjs','video.mjs'];
async function installedNpm(){
 const node=dirname(process.execPath);
 for(const candidate of [process.env.npm_execpath,join(node,'node_modules/npm/bin/npm-cli.js'),resolve(node,'../lib/node_modules/npm/bin/npm-cli.js'),'/usr/share/nodejs/npm/bin/npm-cli.js'].filter(Boolean)){
  try{await access(candidate);if(candidate.endsWith('.js')||candidate.endsWith('.cjs'))return candidate;}catch{}
 }
 throw Error('Installed npm CLI not found; no package download is attempted');
}
test('packed ESM silent local video snapshot lifecycle', {timeout:90000},async()=>{
 const chrome=process.env.CHROMIUM_PATH;assert.ok(chrome,'CHROMIUM_PATH must name an installed Chrome/Chromium; browser check is not skipped');await access(chrome);
 const npmCli=await installedNpm(),temp=await mkdtemp(join(tmpdir(),'wallpaper-sdk-standalone-video-'));
 let browser,server;
 try{
  const npm=args=>execFileSync(process.execPath,[npmCli,...args],{cwd:source,encoding:'utf8',stdio:['ignore','pipe','pipe']});
  const tar=args=>execFileSync('tar',args,{cwd:temp,encoding:'utf8',stdio:['ignore','pipe','pipe']});
  const [packed]=JSON.parse(npm(['pack','--offline','--ignore-scripts','--pack-destination',temp,'--json']));
  assert.equal(packed.name,'@wallpaper-surface/browser-webgl');assert.deepEqual(packed.files.map(f=>f.path).sort(),files);
  const bytes=await readFile(join(temp,packed.filename));
  assert.equal(packed.integrity,'sha512-'+createHash('sha512').update(bytes).digest('base64'));
  assert.deepEqual(tar(['-tf',packed.filename]).trim().split(/\r?\n/).sort(),files.map(f=>'package/'+f));
  assert.ok(tar(['-tvf',packed.filename]).trim().split(/\r?\n/).every(line=>line.startsWith('-')),'only regular files');
  tar(['-xf',packed.filename]);const extracted=join(temp,'package');
  for(const name of files)assert.deepEqual(await readFile(join(extracted,name)),await readFile(join(source,name)));
  const profile=join(temp,'browser-profile');await mkdir(profile);
  let finish,reject;const result=new Promise((yes,no)=>{finish=yes;reject=no;});
  server=createDemoServer({packageRoot:extracted,onResult:finish});server.listen(0,'127.0.0.1');await once(server,'listening');
  const software=process.env.CHROMIUM_SOFTWARE_GL==='1';
  const args=['--headless','--disable-extensions','--disable-background-networking','--disable-component-update','--no-first-run','--user-data-dir='+profile];
  if(software)args.push('--use-angle=swiftshader','--enable-unsafe-swiftshader');
  browser=spawn(chrome,[...args,'http://127.0.0.1:'+server.address().port+'/video-test.html'],{windowsHide:true,stdio:'ignore'});browser.on('error',reject);browser.on('exit',code=>reject(Error('Browser exited before proof: '+code)));
  const watchdog=setTimeout(()=>reject(Error('Video browser proof timed out')),65000);
  try{
   const proof=await result;
   assert.equal(proof.passed,true,JSON.stringify(proof));assert.equal(proof.silentInput,true);assert.equal(proof.independentDecoded.length,2);assert.ok(proof.colorWitness.snapshot.samples>0&&proof.colorWitness.direct.samples>0);
   assert.ok(proof.positive.frames>=3);assert.equal(proof.positive.last.serial,2);
   assert.ok(proof.positive.counts.uploads>=3&&proof.positive.counts.decodes>proof.positive.counts.uploads);
   assert.equal(proof.positive.counts.revokes,1);assert.equal(proof.positive.counts.deletes,1);assert.equal(proof.errors.length,3);
   assert.equal(proof.counts.urls,proof.counts.revokes);
   assert.ok(proof.direct.positive.frames>=3&&proof.direct.positive.uploads>=3);
   assert.equal(proof.direct.positive.last.serial,2);assert.equal(proof.direct.positive.decodes,0);
   assert.equal(proof.direct.positive.hideRetired,true);assert.equal(proof.direct.positive.abortRetired,true);
   assert.equal(proof.direct.negatives.length,2);
   assert.deepEqual(proof.display,['snapshot','direct'].map(mode=>({mode,retainedRedraw:true,hiddenInert:true,ownerUnchanged:true})));
   assert.deepEqual(proof.blur,['snapshot','direct'].map(mode=>({mode,retainedEdge:true,hiddenInert:true,ownerUnchanged:true,sourceUploadReused:true})));
   assert.deepEqual(proof.pacing.map(({cappedFrames,...record})=>{assert.ok(cappedFrames>=3);return record;}),['snapshot','direct'].map(mode=>({mode,candidateDropped:true,rateCeiling:true,pendingRetired:true,retainedRedraw:true,hiddenInert:true,ownerUnchanged:true})));
   console.log(JSON.stringify({version:packed.version,integrity:packed.integrity,softwareGLRequested:software,proof}));
  }finally{clearTimeout(watchdog);}
 }finally{
  if(browser&&browser.exitCode===null&&browser.signalCode===null){const exited=once(browser,'exit');browser.kill();await exited.catch(()=>{});}
  server?.closeAllConnections();server?.close();
  const checked=await realpath(temp),base=await realpath(tmpdir());assert.equal(dirname(checked),base);assert.ok(basename(checked).startsWith('wallpaper-sdk-standalone-video-'));
  await rm(checked,{recursive:true,force:true,maxRetries:12,retryDelay:200});
 }
});
