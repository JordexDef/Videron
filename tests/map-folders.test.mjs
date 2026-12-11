import assert from 'node:assert/strict';
import test from 'node:test';
import {areaMoveKeepsGroups,mapFolderSelection,projectMapFolders} from '../frontend/map-folder-model.js';
import {workspaceAreaVisibility} from '../frontend/area-visibility.js';
import {deleteAreaWithHistory,rememberMapAction,trackMapLayoutMotion,transferMapItems,undoMapAction} from '../frontend/map-history.js';
import {deleteTreeSelection} from '../frontend/tree-deletion.js';
import {mergeWorkspace} from '../frontend/workspace-merge.js';
import {noteImportAction,undoNoteImport} from '../frontend/note-import.js';

test('only explicit map folders fold their branches and persist while empty',()=>{
  const areas=[{id:'desk',mapStyle:'folder',wasOccupied:true},{id:'shelf',parentId:'desk',mapStyle:'folder'},
    {id:'grid',parentId:'shelf',grid:{}},{id:'vault',mapFolder:true},{id:'imported',parentId:'vault'}];
  const notes=[{id:'inside',areaId:'grid'},{id:'outside',areaId:'imported'}];
  const projected=projectMapFolders(notes,areas);
  assert.deepEqual(projected.notes.map(n=>n.id),['outside']);
  assert.deepEqual(projected.areas.map(a=>a.id),['vault','imported']);
  assert.deepEqual(projected.markers.map(a=>a.id),['desk']);
  assert.equal(projected.owners.get('grid').id,'desk');
  assert.ok(workspaceAreaVisibility({areas,notes:[]}).areas.some(a=>a.id==='desk'));
});

function composition(){
  return {areas:[{id:'f',mapStyle:'folder'},{id:'child',parentId:'f',mapStyle:'folder'},{id:'area'}],
    notes:[{id:'a',x:10,y:15,mapGroupId:'g',areaId:null,pinned:true,plain:'text'},
      {id:'b',x:60,y:30,mapGroupId:'g',areaId:null,type:'data',dataLanguage:'python',dataText:'print(1)'},
      {id:'solo',x:100,y:200,areaId:null}],
    mapInk:[{id:'frame',type:'rect',x:-5,y:2,w:110,h:50,mapGroupId:'g'},
      {id:'caption',type:'text',x:0,y:-20,text:'Before',mapGroupId:'g'},
      {id:'loose',type:'pen',x:20,y:90}]};
}

test('a frame carries notes, a Python script, a caption and their relative positions through nested maps',()=>{
  const space=composition(), initial=structuredClone(space);
  const selected=mapFolderSelection(space,[],['frame']);
  assert.deepEqual(selected.notes.map(n=>n.id),['a','b']);
  assert.deepEqual(selected.ink.map(i=>i.id),['frame','caption']);
  const rootInk=space.mapInk;
  const into=transferMapItems(space,{inkIds:['frame'],areaId:'f',dx:100,dy:-10});
  assert.ok(into.ok);
  assert.notEqual(rootInk,space.mapInk);
  assert.equal(rootInk[0].areaId,undefined);
  assert.deepEqual(space.notes.slice(0,2).map(n=>[n.areaId,n.x,n.y]),[['f',110,5],['f',160,20]]);
  assert.deepEqual(space.mapInk.slice(0,2).map(n=>[n.areaId,n.x,n.y]),[['f',95,-8],['f',100,-30]]);
  const inParent=structuredClone(space);
  const deeper=transferMapItems(space,{noteIds:['b'],areaId:'child',dx:16,dy:200});
  const out=transferMapItems(space,{noteIds:['a'],areaId:null,dx:-30,dy:12});
  assert.equal(undoMapAction(space),out);
  assert.equal(undoMapAction(space),deeper);
  assert.deepEqual(space,inParent);
  space.notes[1].dataText='print(2)';
  space.mapInk[1]={...space.mapInk[1],text:'After'};
  assert.equal(undoMapAction(space),into);
  initial.notes[1].dataText='print(2)';
  initial.mapInk[1].text='After';
  assert.deepEqual(space,initial);
});

test('a peer-edited group or moved item rejects the entire undo; content-only edits survive',()=>{
  for(const edit of [
    s=>{s.mapInk[0]={...s.mapInk[0],x:9}},
    s=>{s.notes[0].areaId=null},
    s=>{s.notes[1].mapGroupId='other'},
    s=>{s.mapInk.push({id:'peer',x:4,y:3,mapGroupId:'g'})},
    s=>{s.mapInk.splice(0,1)}
  ]){
    const space=composition();
    assert.ok(transferMapItems(space,{noteIds:['a'],areaId:'f',dx:12,dy:3}).ok);
    edit(space);
    const prior=structuredClone(space);
    assert.equal(undoMapAction(space),null);
    assert.deepEqual(space,prior);
  }
});

test('a synced move retains independent script, caption and stroke style edits',()=>{
  const base=composition();
  for(const area of base.areas)area.parentId ??= null;
  for(const note of base.notes)note.links=[];
  const local=structuredClone(base), remote=structuredClone(base);
  assert.ok(transferMapItems(local,{inkIds:['frame'],areaId:'child',dx:100,dy:80}).ok);
  remote.notes[1].dataText='print("updated on another computer")';
  remote.mapInk[0].stroke='#654abc';
  remote.mapInk[1].text='Updated';
  const expected=structuredClone(local);
  expected.notes[1].dataText=remote.notes[1].dataText;
  expected.mapInk[0].stroke=remote.mapInk[0].stroke;
  expected.mapInk[1].text=remote.mapInk[1].text;
  for(const [first,second] of [[local,remote],[remote,local]]){
    const merged=mergeWorkspace(base,first,second);
    assert.deepEqual(merged.conflicts,[]);
    assert.deepEqual(merged.data,expected);
  }
});

test('import undo keeps a folder that since acquired a drawing',()=>{
  const space={areas:[{id:'import'}],notes:[],mapInk:[]};
  const action=noteImportAction({areas:space.areas,notes:[]});
  space.mapInk.push({id:'late',areaId:'import',x:10,y:15});
  assert.equal(undoNoteImport(space,action),false);
  assert.equal(space.areas[0].id,'import');
});

test('moving an ungrouped note within a folder or after passive physics can be undone',()=>{
  const space=composition(), note=space.notes[2];
  const into=transferMapItems(space,{noteIds:['solo'],areaId:'f'});
  const shift=transferMapItems(space,{noteIds:['solo'],areaId:'f',dx:35,dy:-50});
  trackMapLayoutMotion(space,note,{x:160,y:170});
  Object.assign(note,{x:160,y:170});
  assert.equal(undoMapAction(space),shift);
  assert.equal(undoMapAction(space),into);
  assert.deepEqual(note,{id:'solo',x:100,y:200,areaId:null});
});

test('a legacy note without saved coordinates can enter a folder and return to its displayed position',()=>{
  const space=composition(), loose=space.notes.at(-1);
  delete loose.x;
  const change=transferMapItems(space,{noteIds:['solo'],areaId:'child',dx:100,dy:-10,
    positionForNote:note=>note.id==='solo'?{x:-43,y:550}:null});
  assert.ok(change.ok);
  assert.deepEqual([loose.x,loose.y],[57,190]);
  assert.equal(undoMapAction(space),change);
  assert.deepEqual([loose.areaId,loose.x,loose.y],[null,-43,200]);
  delete loose.x;delete loose.y;
  assert.ok(transferMapItems(space,{noteIds:['solo'],areaId:'f',dx:4,dy:6}).ok);
  assert.ok(undoMapAction(space));
  assert.deepEqual([loose.x,loose.y],[0,0]);
});

test('ink-only moves update the folder, mark a freeform area occupied, and undo',()=>{
  const space=composition(), area=space.areas[2];
  area.anchor={x:4,y:5};
  const move=transferMapItems(space,{inkIds:['loose'],areaId:area.id});
  assert.ok(move.ok);
  assert.ok(workspaceAreaVisibility(space).areas.includes(area));
  assert.equal(area.wasOccupied,true);
  assert.equal(undoMapAction(space),move);
  assert.equal(area.wasOccupied,undefined);
  assert.equal(space.mapInk.at(-1).areaId,undefined);
});

test('invalid targets, stale members, infinite coordinates and occupied grid rules are atomic',()=>{
  const space=composition();
  space.areas.push({id:'grid',grid:{rows:1,cols:1,x:0,y:0}});
  const initial=structuredClone(space);
  for(const options of [
    {areaId:'missing',noteIds:['a']}, {areaId:'f',noteIds:['missing']}, {areaId:'f',inkIds:['missing']},
    {areaId:'f',noteIds:['a'],dx:Infinity}, {areaId:'grid',noteIds:['a']},
    {areaId:'f',noteIds:['a'],slot:0}
  ]){
    assert.equal(transferMapItems(space,options).ok,false);
    assert.deepEqual(space,initial);
    assert.equal(undoMapAction(space),null);
  }
  assert.ok(transferMapItems(space,{noteIds:['solo'],areaId:'grid'}).ok);
  assert.equal(space.notes[2].slot,0);
  assert.ok(transferMapItems(space,{noteIds:['solo'],areaId:'f',dx:4,dy:5}).ok);
  assert.equal(space.notes[2].slot,null);
  assert.ok(undoMapAction(space));
  assert.deepEqual([space.notes[2].areaId,space.notes[2].slot],['grid',0]);
});

test('reparenting a whole branch checks both notes and artwork',()=>{
  const space=composition();
  for(const n of space.notes.slice(0,2))n.areaId='area';
  assert.equal(areaMoveKeepsGroups(space,'area','f'),false);
  for(const item of space.mapInk.slice(0,2))item.areaId='area';
  assert.equal(areaMoveKeepsGroups(space,'area','f'),true);
});

test('deleting a folder from either menu or tree promotes its entire frame and undo restores it',()=>{
  for(const fromTree of [false,true])for(const gridParent of [false,true]){
    const space=composition();
    if(gridParent)space.areas[0].grid={rows:1,cols:3,x:1,y:3};
    assert.ok(transferMapItems(space,{inkIds:['frame'],areaId:'child'}).ok);
    const before=structuredClone(space);
    if(fromTree){
      const action=deleteTreeSelection(space,{areaIds:['child']});
      rememberMapAction(space,action);
    }else deleteAreaWithHistory(space,'child');
    const parent=gridParent?null:'f';
    assert.deepEqual(space.notes.slice(0,2).map(n=>[n.areaId,n.x,n.y]),[[parent,10,15],[parent,60,30]]);
    assert.deepEqual(space.mapInk.slice(0,2).map(n=>[n.areaId,n.x,n.y]),[[parent,-5,2],[parent,0,-20]]);
    assert.ok(undoMapAction(space));
    assert.deepEqual(space,before);
  }
});

test('undoing a folder drag restores both hierarchy and anchor, respecting subsequent peer edits',()=>{
  const parent={id:'parent',mapStyle:'folder'},area={id:'desk',mapStyle:'folder',parentId:null,anchor:{x:140,y:21}};
  const space={areas:[parent,area],notes:[]};
  const change={kind:'map-folder-position',id:area.id,before:{parentId:parent.id,anchor:{x:4,y:3}},
    after:{parentId:null,anchor:{...area.anchor}}};
  rememberMapAction(space,change);assert.equal(undoMapAction(space),change);
  assert.deepEqual([area.parentId,area.anchor],['parent',{x:4,y:3}]);
  area.parentId=null;area.anchor={x:999,y:21};rememberMapAction(space,change);
  assert.equal(undoMapAction(space),null);assert.deepEqual(area.anchor,{x:999,y:21});
});
