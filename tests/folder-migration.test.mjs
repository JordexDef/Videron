import assert from 'node:assert/strict';
import test from 'node:test';
import {migrateContourFolders} from '../frontend/folder-migration.js';
import {projectMapFolders} from '../frontend/map-folder-model.js';
import {moveMapSelection} from '../frontend/map-selection-move.js';
import {deleteTreeSelection,undoTreeDeletion} from '../frontend/tree-deletion.js';
import {rememberMapAction,undoMapAction} from '../frontend/map-history.js';

function library(){
  return {
    areas:[
      {id:'root',name:'Old contour',wasOccupied:true},
      {id:'sub',name:'Child',parentId:'root',anchor:{x:120,y:20}},
      {id:'empty',name:'Empty folder',wasOccupied:true},
      {id:'grid',name:'Grid',grid:{rows:1,cols:1,x:30,y:0}},
    ],
    notes:[
      {id:'contained',areaId:'sub',x:200,y:40,links:['outside']},
      {id:'outside',areaId:null,x:0,y:0,links:['contained']},
      {id:'seated',areaId:'grid',slot:0,x:30,y:0},
    ],
    mapInk:[{id:'frame',areaId:'sub',x:200,y:100},{id:'drawing',x:50,y:50}],
  };
}

test('legacy contours become nested folders with stable IDs, including empty contours',()=>{
  const space=library(),notes=structuredClone(space.notes),ink=structuredClone(space.mapInk);
  const changed=migrateContourFolders(space);
  assert.deepEqual(changed.map(area=>area.id),['root','sub','empty']);
  assert.ok(changed.every(area=>area.mapStyle==='folder' && Number.isFinite(area.anchor.x)));
  assert.deepEqual(space.areas[1].anchor,{x:120,y:20});
  assert.equal(space.areas[1].parentId,'root');
  assert.deepEqual(space.notes,notes);
  assert.deepEqual(space.mapInk,ink);
  assert.equal(migrateContourFolders(space).length,0);
  const projected=projectMapFolders(space.notes,space.areas);
  assert.deepEqual(new Set(projected.markers.map(area=>area.id)),new Set(['root','empty']));
  assert.deepEqual(projected.notes.map(note=>note.id),['outside','seated']);
});

test('move and undo a folder, a grid and loose map items without changing their membership',()=>{
  const space=library();
  migrateContourFolders(space);
  const old=structuredClone(space);
  const change=moveMapSelection(space,{
    areaIds:new Set(['root','grid']),noteIds:new Set(['outside']),
    inkIds:new Set(['drawing']),dx:25,dy:-12,
  });
  assert.ok(change);
  rememberMapAction(space,change);
  assert.deepEqual(space.areas[0].anchor,{x:old.areas[0].anchor.x+25,y:old.areas[0].anchor.y-12});
  assert.deepEqual(space.areas[1],old.areas[1]);
  assert.deepEqual(space.notes[0],old.notes[0]);
  assert.deepEqual(space.notes[1],{...old.notes[1],x:25,y:-12});
  assert.deepEqual(space.notes[2],{...old.notes[2],x:55,y:-12});
  assert.deepEqual(space.mapInk[0],old.mapInk[0]);
  assert.deepEqual(space.mapInk[1],{...old.mapInk[1],x:75,y:38});
  space.notes[1].title='Peer edit';
  old.notes[1].title='Peer edit';
  assert.ok(undoMapAction(space));
  assert.deepEqual(space,old);
});

test('deleting selected folders promotes notes, drawings and surviving nested folders',()=>{
  const space=library();
  migrateContourFolders(space);
  const before=structuredClone(space);
  const change=deleteTreeSelection(space,{areaIds:['root','sub']});
  assert.ok(change);
  assert.deepEqual(space.notes[0].links,['outside']);
  assert.equal(space.notes[0].areaId,null);
  assert.equal(space.mapInk[0].areaId,null);
  assert.ok(undoTreeDeletion(space,change));
  assert.deepEqual(space,before);
});
