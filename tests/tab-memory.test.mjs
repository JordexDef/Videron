import test from 'node:test';
import assert from 'node:assert/strict';
import {createTabMemory,distinguishTabs} from '../frontend/tab-memory.js';

test('navigation skips deleted pages and branches only after a successful visit',()=>{
  const memory=createTabMemory(),all=()=>true;
  memory.record({page:'map',camera:{x:1}});
  memory.record({page:'map',camera:{x:9}});
  memory.record({note:'missing'});
  memory.record({note:'B'});
  const target=memory.peek(-1,item=>item.note!=='missing');
  assert.equal(target.camera.x,9);
  assert.equal(memory.current.note,'B');
  memory.commit(target);
  assert.equal(memory.peek(-1,all),undefined);
  assert.equal(memory.peek(1,item=>item.note!=='missing').note,'B');
  memory.record({note:'C'});
  assert.equal(memory.peek(1,all),undefined);
});

test('each visit has its own location until the revision changes or the note locks',()=>{
  const memory=createTabMemory();
  memory.record({note:'a'});
  const first=memory.current;
  memory.save('a',1,{cursor:35});
  memory.record({page:'map'});
  memory.record({note:'a'});
  memory.save('a',1,{cursor:79});
  assert.equal(memory.view('a',1).cursor,79);
  assert.equal(memory.view('a',1,first).cursor,35);
  assert.equal(memory.view('a',2,first),undefined);
  memory.clearView('a');
  assert.equal(memory.view('a',1,first),undefined);
  assert.equal(memory.view('a',1),undefined);
});

test('closed stack is bounded, de-duplicates and skips missing or already open tabs',()=>{
  const memory=createTabMemory();
  for(let i=0;i<22;i++)memory.close('note:'+i,i);
  memory.close('note:11',0);
  assert.deepEqual(memory.lastClosed(()=>true),{key:'note:11',position:0});
  memory.forget('note:11');
  assert.equal(memory.lastClosed(key=>key!=='note:21').position,20);
  assert.equal(memory.lastClosed(key=>['note:11','note:0'].includes(key)),undefined);
});

test('duplicate labels use minimal folder paths and stable numbers for siblings only',()=>{
  const items=[['A','Work'],['B','Work'],['B','Work'],['Ideas'],[]].map(path=>({path,title:'Plan'}));
  items.push({title:'Budget'},{title:'Budget',locked:true});
  distinguishTabs(items,t=>t.path,'Map');
  assert.deepEqual(items.map(item=>item.context),['A / Work','B / Work','B / Work','Ideas','Map',undefined,undefined]);
  assert.deepEqual(items.map(item=>item.ordinal),[undefined,1,2,undefined,undefined,undefined,undefined]);
});
