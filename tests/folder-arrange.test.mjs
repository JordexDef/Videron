import assert from 'node:assert/strict';
import test from 'node:test';
import {arrangeFolderContents,lastMapAction,undoMapAction} from '../frontend/map-history.js';

function library(){
  return {
    areas:[
      {id:'root',mapStyle:'folder',mapFolder:true,anchor:{x:12,y:14}},
      {id:'b',mapStyle:'folder',name:'Folder 10',parentId:'root',anchor:{x:4200,y:5000}},
      {id:'a',mapStyle:'folder',name:'Folder 2',parentId:'root',anchor:{x:-4200,y:-5000}},
      {id:'nested',mapStyle:'folder',parentId:'a',anchor:{x:-7000,y:100}},
    ],
    notes:[
      {id:'big',title:'Entry 12',areaId:'root',x:-7000,y:1100,links:['other']},
      {id:'small',title:'Entry 3',areaId:'root',x:7000,y:1100},
      {id:'other',title:'Child note',areaId:'a',x:550,y:0},
      {id:'outside',title:'Outside',x:0,y:0},
    ],
    mapInk:[{id:'inner',areaId:'a',x:-1000,y:-1000,w:2000,h:2000}],
  };
}

test('compact a migrated import in numeric name order, directories first, as one undoable change',()=>{
  const space=library(),before=structuredClone(space);
  const action=arrangeFolderContents(space,'root');
  assert.equal(action.kind,'map-selection-move');
  assert.equal(action.folderId,'root');
  assert.equal(action.layout,true);
  const [big,small]=space.notes, [,b,a]=space.areas;
  assert.equal(a.anchor.y,b.anchor.y);
  assert.equal(small.y,big.y);
  assert.ok(a.anchor.x<b.anchor.x && small.x<big.x && a.anchor.y<small.y);
  assert.ok(big.x-a.anchor.x<180 && big.y-a.anchor.y<130);
  assert.deepEqual(space.notes.slice(2),before.notes.slice(2));
  assert.deepEqual(space.areas[0],before.areas[0]);
  assert.deepEqual(space.areas[3],before.areas[3]);
  assert.deepEqual(space.mapInk,before.mapInk);
  assert.equal(arrangeFolderContents(space,'root'),null);
  assert.equal(lastMapAction(space),action);
  big.title=before.notes[0].title='Peer edit';
  b.name=before.areas[1].name='Peer renamed folder';
  assert.equal(undoMapAction(space),action);
  assert.deepEqual(space,before);
  assert.equal(undoMapAction(space),null);
});

test('a folder containing only child folder icons also supports arrangement and undo',()=>{
  const space=library();
  space.notes=space.notes.slice(2);
  const before=structuredClone(space);
  const action=arrangeFolderContents(space,'root');
  assert.equal(action.entries.length,2);
  assert.equal(action.notes.length,0);
  assert.equal(undoMapAction(space),action);
  assert.deepEqual(space,before);
});

test('legacy records without stored coordinates return to their displayed positions',()=>{
  const space=library();
  delete space.areas[1].anchor;
  delete space.notes[1].x;
  const before=structuredClone(space);
  before.areas[1].anchor={x:0,y:0};
  Object.assign(before.notes[1],{x:90,y:0});
  const action=arrangeFolderContents(space,'root');
  assert.ok(action);
  assert.ok(Number.isFinite(space.areas[1].anchor.x));
  assert.ok(Number.isFinite(space.notes[1].x));
  assert.equal(undoMapAction(space),action);
  assert.deepEqual(space,before);
});

test('leave pins, grouped notes, seats, drawings and grids fixed with room for captions',()=>{
  const space=library();
  space.areas.push({id:'grid',parentId:'root',grid:{x:0,y:10,rows:4,cols:5}});
  space.notes.push(
    {id:'pin',areaId:'root',pinned:true,x:10,y:15},
    {id:'frameTitle',areaId:'root',mapGroupId:'one',x:60,y:-40},
    {id:'reserved',areaId:'root',slot:0,x:0,y:-10},
    {id:'seat',areaId:'grid',slot:0,x:0,y:10},
  );
  space.mapInk.push({id:'frame',areaId:'root',mapGroupId:'one',x:-350,y:-180,w:700,h:360});
  for(const n of space.notes.slice(0,2))n.appearance={radius:78};
  const before=structuredClone(space);
  const action=arrangeFolderContents(space,'root');
  assert.equal(action.notes.length,2);
  assert.equal(action.entries.length,2);
  const items=[...action.notes,...action.entries].map(e=>e.after);
  for(const {x,y} of items){
    assert.ok(x+78<=-350 || x-78>=350 || y+78+26<=-180 || y-78>=180);
  }
  for(const [index,p] of items.entries())for(const q of items.slice(index+1)){
    assert.ok(Math.abs(p.x-q.x)>=156 || Math.abs(p.y-q.y)>=182);
  }
  assert.deepEqual(space.notes.slice(2),before.notes.slice(2));
  assert.deepEqual(space.areas.slice(3),before.areas.slice(3));
  assert.deepEqual(space.mapInk,before.mapInk);
  assert.equal(arrangeFolderContents(space,'root'),null);
  assert.equal(arrangeFolderContents(space,'grid'),null);
  assert.equal(arrangeFolderContents(space,'unknown'),null);
  assert.equal(undoMapAction(space),action);
  assert.deepEqual(space,before);
});

test('a conflicting change to a moved note or child prevents partial undo',()=>{
  for(const change of [
    s=>s.areas[1].anchor.x++,
    s=>s.areas[1].parentId='a',
    s=>s.notes[0].y++,
    s=>s.notes[0].pinned=true,
    s=>s.notes[1].mapGroupId='group',
  ]){
    const space=library();
    assert.ok(arrangeFolderContents(space,'root'));
    change(space);
    const latest=structuredClone(space);
    assert.equal(undoMapAction(space),null);
    assert.deepEqual(space,latest);
  }
});

test('legacy imports without independent folder maps retain contour arrangement and undo',()=>{
  const space=library();
  for(const area of space.areas)delete area.mapStyle;
  const before=structuredClone(space);
  const action=arrangeFolderContents(space,'root');
  assert.ok(action.notes.some(n=>n.id==='other'));
  assert.deepEqual(space.areas,before.areas);
  assert.equal(undoMapAction(space),action);
  assert.deepEqual(space,before);
});
