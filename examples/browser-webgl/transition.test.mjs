import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createTransitionClock,checkedTransition} from '../../packages/browser-webgl/renderer.mjs';
test('exact transition weights, readiness start and visible-only elapsed time',()=>{
 const linear=createTransitionClock({durationMs:1000,easing:'linear'});
 linear.resume(100);
 assert.deepEqual(linear.at(100),{weight:0,complete:false});
 assert.deepEqual(linear.at(350),{weight:250,complete:false});
 linear.pause(350);
 assert.deepEqual(linear.at(5000),{weight:250,complete:false});
 linear.resume(5000);linear.resume(5040);
 assert.deepEqual(linear.at(5250),{weight:500,complete:false});
 assert.deepEqual(linear.at(5750),{weight:1000,complete:true});
 const smooth=createTransitionClock({durationMs:1000,easing:'smoothstep'});
 smooth.resume(0);
 assert.deepEqual(smooth.at(250),{weight:156,complete:false});
 assert.deepEqual(smooth.at(500),{weight:500,complete:false});
 assert.deepEqual(smooth.at(750),{weight:844,complete:false});
 assert.deepEqual(smooth.at(1000),{weight:1000,complete:true});
});
test('zero duration readiness cut and strict complete options',()=>{
 const z=createTransitionClock({durationMs:0,easing:'linear'});
 z.resume(0);assert.deepEqual(z.at(0),{weight:1000,complete:true});
 assert.equal(checkedTransition({durationMs:Number.MAX_SAFE_INTEGER,easing:'smoothstep'}).durationMs,Number.MAX_SAFE_INTEGER);
 for(const value of [undefined,null,[],{}, {durationMs:0,easing:'linear',extra:1},{durationMs:-1,easing:'linear'},{durationMs:1.5,easing:'linear'},{durationMs:Infinity,easing:'linear'},{durationMs:0,easing:'ease'}])
  assert.throws(()=>checkedTransition(value),/Invalid image transition options/);
});
