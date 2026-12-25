import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createPresentationPacer} from '../../packages/browser-webgl/video.mjs';

const cap=fps=>({mode:'atMost',fps});
test('source default and rate changes preserve actual presentation witness',()=>{
 const p=createPresentationPacer();
 assert.equal(p.eligible(0),true);p.presented(0);
 assert.equal(p.eligible(0),true);p.presented(50);
 assert.equal(p.eligible(49),false);
 assert.equal(p.setRate(cap(2)),true);
 assert.equal(p.eligible(549.999),false);
 assert.equal(p.eligible(550),true);
 // Candidate admission never creates time debt or advances the witness.
 assert.equal(p.eligible(550),true);
 p.presented(620); // real submission was delayed after candidate arrival
 assert.equal(p.eligible(1119.999),false);
 assert.equal(p.eligible(1120),true);
 p.presented(10000); // skip the entire idle/hidden interval, no catch-up
 assert.equal(p.eligible(10000),false);
 assert.equal(p.eligible(10499),false);
 assert.equal(p.eligible(10500),true);
 assert.equal(p.setRate({mode:'source'}),true);
 assert.equal(p.eligible(10000),true);
 assert.equal(p.setRate({mode:'source'}),false);
});
test('positive exact u32 ceiling, no arbitrary FPS cap or malformed partial changes',()=>{
 const p=createPresentationPacer(cap(4294967295));p.presented(0);
 assert.equal(p.eligible(0),false);
 assert.equal(p.eligible(0.000001),true);
 for(const wrong of [undefined,null,[],{}, {mode:'atMost'},cap(0),cap(-1),cap(1.5),cap(4294967296),cap(Infinity),cap('5'),{mode:'source',fps:30},{mode:'atMost',fps:30,extra:true}]){
  assert.throws(()=>p.setRate(wrong),/Invalid video presentation rate/);
  assert.equal(p.eligible(0),false);
  assert.equal(p.eligible(0.000001),true);
 }
 assert.throws(()=>p.presented(-1),/Invalid monotonic/);
 assert.equal(p.eligible(NaN),false);
 assert.equal(p.setRate(cap(1)),true);
 assert.equal(p.eligible(999.99),false);
 assert.equal(p.eligible(1000),true);
});
