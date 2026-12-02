import test from 'node:test';
import assert from 'node:assert/strict';
import { visibleWorkspaceAreas, workspaceAreaVisibility } from '../frontend/area-visibility.js';
import { newLibrary, readLibrary, serializeLibrary } from '../frontend/data.js';
import { mergeWorkspace } from '../frontend/workspace-merge.js';
import { placeAreaNotes } from '../frontend/areas.js';
import { rememberMapAction, undoMapAction } from '../frontend/map-history.js';
import { deleteNotes } from '../frontend/note-deletion.js';

const area=(id,parentId=null,extra={})=>({id,parentId,name:id,color:'#a7b9cf',...extra});
const note=(id,areaId)=>({id,areaId,title:id,body:[],links:[],tags:[],x:3,y:5});
const anchor={x:14,y:-7};
const ids=space=>visibleWorkspaceAreas(space).map(a=>a.id);

test('empty legacy import branches vanish from the presentation; pending targets, nested grids and ancestors stay',()=>{
  const space={areas:[area('Import · Crate'),area('RLC','Import · Crate'),area('DMCA','RLC'),area('Hot','DMCA'),
    area('Draft parent'),area('New target','Draft parent',{anchor}),area('Grid parent'),
    area('Seats','Grid parent',{grid:{rows:3,cols:1,x:12,y:0}})],notes:[]};
  const original=structuredClone(space);
  assert.deepEqual(ids(space),['Draft parent','New target','Grid parent','Seats']);
  assert.deepEqual(workspaceAreaVisibility(space).changed,[]);
  assert.deepEqual(space,original);
  space.notes.push({...note('private','Hot'),title:'',sealed:'encrypted'});
  assert.deepEqual(ids(space),space.areas.map(a=>a.id));
  assert.deepEqual(workspaceAreaVisibility(space).changed,[]);
});

test('both a nested placeholder and its parent remember their first occupant across a library save',()=>{
  const lib=newLibrary(),space=lib.spaces.personal;
  space.areas=[area('Parent',null,{anchor}),area('Child','Parent',{anchor})];
  space.notes=[note('m','Child')];
  assert.deepEqual(ids(space),['Parent','Child']);
  assert.ok(space.areas.every(a=>a.wasOccupied===undefined));
  assert.deepEqual(workspaceAreaVisibility(space).changed.map(a=>a.id),['Parent','Child']);
  assert.deepEqual(workspaceAreaVisibility(space).changed,[]);
  space.notes[0].areaId=null;
  const reopened=readLibrary(serializeLibrary(lib)).spaces.personal;
  assert.deepEqual(ids(reopened),[]);
  assert.deepEqual(reopened.areas,space.areas);
});

test('moving the last member hides its complete branch; undo also re-arms the previously empty destination',()=>{
  const space={areas:[area('import'),area('old','import'),area('new',null,{anchor})],notes:[note('m','old')]};
  const original=structuredClone(space);
  const move=placeAreaNotes(space,['m'],'new');
  rememberMapAction(space,{kind:'placement',before:move.before,after:move.after});
  assert.deepEqual(workspaceAreaVisibility(space).changed,[space.areas[2]]);
  assert.deepEqual(ids(space),['new']);
  assert.equal(undoMapAction(space).kind,'placement');
  assert.deepEqual(space,original);
  assert.deepEqual(ids(space),['import','old','new']);
  const removed=deleteNotes(space,['m']);
  rememberMapAction(space,{kind:'deletion',ids:removed.map(n=>n.id)});
  assert.deepEqual(ids(space),['new']);
  assert.equal(undoMapAction(space).kind,'deletion');
  assert.deepEqual(space,original);
});

test('a concurrent new note from an offline client reveals its original path after the last local member leaves',()=>{
  const base={areas:[area('Import · Crate'),area('DMCA','Import · Crate')],notes:[note('one','DMCA')]};
  const local=structuredClone(base), remote=structuredClone(base);
  local.notes[0].areaId=null;
  assert.deepEqual(ids(local),[]);
  remote.notes.push(note('peer','DMCA'));
  const {data,conflicts}=mergeWorkspace(base,local,remote);
  assert.deepEqual(conflicts,[]);
  assert.deepEqual(ids(data),['Import · Crate','DMCA']);
  assert.deepEqual(data.notes.map(n=>n.areaId),[null,'DMCA']);
});

test('undo never re-arms a temporary drop target containing a note added on another computer',()=>{
  const space={areas:[area('target',null,{anchor})],notes:[note('m',null)]};
  const move=placeAreaNotes(space,['m'],'target');
  rememberMapAction(space,{kind:'placement',before:move.before,after:move.after});
  workspaceAreaVisibility(space);
  space.notes.push(note('peer','target'));
  assert.equal(undoMapAction(space).kind,'placement');
  assert.equal(space.areas[0].wasOccupied,true);
  assert.deepEqual(ids(space),['target']);
  space.notes[1].areaId=null;
  assert.deepEqual(ids(space),[]);
});
