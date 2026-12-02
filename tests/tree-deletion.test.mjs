import assert from 'node:assert/strict';
import test from 'node:test';
import { deleteTreeSelection } from '../frontend/tree-deletion.js';
import { rememberMapAction, trackMapLayoutMotion, undoMapAction } from '../frontend/map-history.js';
import { deleteNote } from '../frontend/note-deletion.js';

const area = (id,parentId=null) => ({id,parentId,name:id});
const note = (id,areaId,links=[]) => ({id,areaId,x:27,y:45,links,title:id});
function sample() {
  return {areas:[area('inner','outer'),area('root'),area('child','inner'),area('outer','root'),area('other')],
    notes:[note('stay','inner',['delete']),note('delete','inner',['stay','other-note']),note('other-note','other',['delete']),note('child-note','child')]};
}
function remove(space,noteIds,areaIds) {
  const action=deleteTreeSelection(space,{noteIds,areaIds});
  assert.ok(action);rememberMapAction(space,action);return action;
}

test('mixed and overlapping sidebar rows remove only explicitly selected records, in one undo step', () => {
  const space=sample(),original=structuredClone(space);
  const action=remove(space,['delete','delete'],['inner','outer','outer']);
  assert.deepEqual(action.ids,['delete']);
  assert.deepEqual(space.areas.map(a=>[a.id,a.parentId]),[['root',null],['child','root'],['other',null]]);
  assert.deepEqual(space.notes.map(n=>[n.id,n.areaId,n.links]),[
    ['stay','root',[]],['other-note','other',[]],['child-note','child',[]]
  ]);
  assert.equal(undoMapAction(space),action);
  assert.deepEqual(space,original);assert.equal(undoMapAction(space),null);
});

test('undo merges current note and folder metadata and keeps newly added notes and links', () => {
  const space=sample(),survivor=space.notes[0];
  remove(space,['delete'],['inner','outer']);
  survivor.title='Peer edit';survivor.x=256;survivor.links.push('new');
  space.areas.find(a=>a.id==='child').name='Renamed';space.notes.push(note('new','root'));
  assert.ok(undoMapAction(space));
  assert.equal(survivor.areaId,'inner');assert.equal(survivor.x,256);assert.equal(survivor.title,'Peer edit');
  assert.deepEqual(survivor.links,['delete','new']);assert.equal(space.notes.at(-1).id,'new');
  assert.equal(space.areas.find(a=>a.id==='child').name,'Renamed');
});

test('a stale selection cannot remove part of a batch and a blank selection does nothing', () => {
  const space=sample(),original=structuredClone(space);
  for (const [noteIds,areaIds] of [[['absent','stay'],['inner']], [['delete'],['gone']], [[],[]]]) {
    assert.equal(deleteTreeSelection(space,{noteIds,areaIds}),null);
    assert.deepEqual(space,original);
  }
});

test('after a peer conflict undo consumes only that batch and preserves the older deletion', () => {
  for (const conflict of ['resurrect note','replace folder','move note','move child','delete parent']) {
    const space=sample();
    deleteNote(space,'other-note');rememberMapAction(space,{kind:'deletion',ids:['other-note']});
    remove(space,['delete'],['inner','outer']);
    if (conflict==='resurrect note') space.notes.push(note('delete','other'));
    if (conflict==='replace folder') space.areas.push(area('outer','other'));
    if (conflict==='move note') space.notes[0].areaId='other';
    if (conflict==='move child') space.areas.find(a=>a.id==='child').parentId='other';
    if (conflict==='delete parent') space.areas=space.areas.filter(a=>a.id!=='root');
    const prior=structuredClone(space);
    assert.equal(undoMapAction(space),null,conflict);
    assert.deepEqual(space,prior,conflict);
    assert.equal(undoMapAction(space)?.kind,'deletion');
    assert.equal(space.notes.find(n=>n.id==='other-note').title,'other-note');
  }
});

test('a deleted grid and a parent can be selected together, seats and encrypted records survive undo', () => {
  const root=area('root'),parent=area('parent','root'),middle=area('middle','parent'),grid=area('grid','middle');
  parent.grid={x:0,y:0,rows:1,cols:2};
  grid.grid={x:27,y:45,rows:2,cols:1};
  const resident={...note('resident','parent'),x:0,y:0,slot:0};
  const keep={...note('keep','grid'),slot:0,sealed:'ciphertext'};
  const overflow={...note('overflow','grid'),y:229,slot:1};
  const space={areas:[root,parent,middle,grid],notes:[resident,keep,overflow,note('selected','middle')]};
  const prior=structuredClone(space);
  remove(space,['selected'],['middle','grid']);
  assert.deepEqual([keep.areaId,keep.slot,keep.x],['parent',1,184]);
  assert.deepEqual([overflow.areaId,overflow.slot,overflow.y],['root',null,229]);
  assert.ok(undoMapAction(space));assert.deepEqual(space,prior);
});

test('deleting only folders also restores the locations of notes deleted in a previous action', () => {
  const space=sample(),prior=structuredClone(space);
  deleteNote(space,'delete');rememberMapAction(space,{kind:'deletion',ids:['delete']});
  remove(space,[],['inner','outer']);
  assert.equal(undoMapAction(space)?.kind,'tree-delete');
  assert.equal(undoMapAction(space)?.kind,'deletion');
  assert.deepEqual(space,prior);
});

test('a freed grid member subsequently moved on a peer keeps its new coordinates', () => {
  for (const peerMove of [true,false]) {
    const grid={...area('grid'),grid:{rows:1,cols:1,x:27,y:45}};
    const space={areas:[grid],notes:[{...note('loose','grid'),slot:0},note('explicit',null)]};
    const previous=structuredClone(space);
    remove(space,['explicit'],['grid']);
    const member=space.notes[0];
    if (peerMove) member.x=190;
    trackMapLayoutMotion(space,member,{x:200,y:40});member.x=200;member.y=40;
    const current=structuredClone(space);
    assert.equal(!!undoMapAction(space),!peerMove);
    assert.deepEqual(space,peerMove?current:previous);
  }
});
