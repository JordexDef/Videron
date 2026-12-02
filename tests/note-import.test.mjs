import assert from 'node:assert/strict';
import test from 'node:test';
import { parseImportedNotes } from '../frontend/note-import-markdown.js';
import { noteImportAction, planImportedAreaLayout, planNoteImport } from '../frontend/note-import.js';
import { rememberMapAction, undoMapAction } from '../frontend/map-history.js';
import { importAreaColor, moveArea } from '../frontend/areas.js';
import { Graph } from '../frontend/graph.js';

function mapOf(notes, areas) {
  const graph = Object.assign(Object.create(Graph.prototype), {
    callbacks:{}, nodes:new Map(), selectedIds:new Set(), heating:new Set(), groups:[],
    width:1000, height:620, camera:{x:0,y:0,zoom:1}, view:{manualLayout:true}, repaint() {},
    fly(x,y,zoom) { this.camera={x,y,zoom}; },
  });
  graph.setData(notes,areas);
  graph.measureGroups();
  return graph;
}

function plan(space) {
  const files = parseImportedNotes({files:[
    {path:'Index.md', text:'[[Folder/Page]]'},
    {path:'Folder/Page.md', text:'An imported note.'},
  ]});
  return planNoteImport(space, files, {name:'Import · Vault',
    bounds:{left:-40, right:40, top:-40, bottom:40}, center:{x:0,y:0}});
}

test('import plans an independent, nested batch to the right of existing notes', () => {
  const space = {notes:[{id:'existing', title:'Page'}], areas:[{id:'old', name:'Import · Vault'}]};
  const batch = plan(space);
  assert.equal(batch.root.name, 'Import · Vault · 2');
  assert.equal(batch.root.mapFolder,true);
  assert.equal(batch.areas[1].parentId, batch.root.id);
  const index = batch.notes.find(note => note.title === 'Index');
  const page = batch.notes.find(note => note.title === 'Page');
  assert.deepEqual(index.links, [page.id]);
  assert.equal(page.areaId, batch.areas[1].id);
  assert.ok(batch.notes.every(note => note.x > 40 && Number.isFinite(note.y)));
  assert.notDeepEqual([index.x, index.y], [page.x, page.y]);
  assert.equal(space.notes.length, 1);
  assert.equal(space.areas.length, 1);
});

test('large nested imports pack the real sibling contours and focus at a readable zoom', () => {
  const files=[];
  for (const [folder,count] of [['Drawings',14],['Tasks',6],['Notes/Meetings',8],
    ['Projects/Design',12],['Projects/Traffic',3],['Personal',2],['',2]]) {
    for (let i=0; i<count; i++) files.push({path:(folder ? folder+'/' : '')+`Note ${i}.md`,text:'Imported content. '.repeat(i % 3 ? 4 : 430)});
  }
  const empty={notes:[],areas:[]};
  const batch=planNoteImport(empty,parseImportedNotes({files}),{name:'Import · Crate',bounds:null,center:{x:0,y:0}});
  const graph=mapOf(batch.notes,batch.areas);
  const root=graph.groups.find(g=>g.id===batch.root.id);
  assert.equal(root.count,files.length);
  assert.equal(root.containerOnly,true);
  for (const family of graph.areaFamilies) {
    for (const [i,{hull:a}] of family.entries()) for (const {hull:b} of family.slice(i+1)) {
      assert.ok(Math.hypot(a.x-b.x,a.y-b.y) >= a.r+b.r,'imported siblings overlap before layout starts');
    }
  }
  assert.ok(graph.focusArea(root.id));
  assert.ok(graph.camera.zoom >= .84);
  assert.ok(batch.notes.some(n=>Math.abs(n.x-graph.camera.x)*graph.camera.zoom<graph.width/2 &&
    Math.abs(n.y-graph.camera.y)*graph.camera.zoom<graph.height/2));
});

function applyPositions(space, positions) {
  const notes = new Map(space.notes.map(note => [note.id, note]));
  for (const {id, x, y} of positions) Object.assign(notes.get(id), {x, y});
}

test('an existing legacy import uses the fresh nested layout around its current centre', () => {
  const files = ['Index.md', 'Links/A.md', 'Links/Nested/B.md', 'Visits/C.md', 'Visits/D.md'];
  const batch = planNoteImport({notes:[], areas:[]}, parseImportedNotes({files:files.map(path => ({
    path, text:path === 'Index.md' ? '[[Links/A]]' : 'Saved bookmark'
  }))}), {name:'Импорт · Crate', center:{x:350, y:700}});
  delete batch.root.mapFolder;
  assert.equal(planImportedAreaLayout(batch, batch.root.id), null);

  const original = structuredClone(batch.notes);
  const outside = {id:'outside', x:5000, y:5000, links:[original[0].id]};
  for (const [i, note] of batch.notes.entries()) {
    note.x = 37 * i;
    note.y = -29 * i;
  }
  batch.notes.push(outside);
  const snapshot = structuredClone(batch);
  const layout = planImportedAreaLayout(batch, batch.root.id);
  assert.deepEqual(batch, snapshot, 'planning must be read-only');
  assert.ok(layout.after.every(p => p.id !== outside.id));
  applyPositions(batch, layout.after);
  const delta = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);
  const centre = notes => notes.reduce((c, n) => ({x:c.x+n.x/notes.length, y:c.y+n.y/notes.length}), {x:0, y:0});
  assert.ok(delta(centre(batch.notes.slice(0,-1)), centre(snapshot.notes.slice(0,-1))) < 1e-6);
  for (const [i, note] of original.entries()) {
    const current = batch.notes[i];
    assert.ok(Math.abs(current.x-batch.notes[0].x - (note.x-original[0].x)) < 1e-6);
    assert.ok(Math.abs(current.y-batch.notes[0].y - (note.y-original[0].y)) < 1e-6);
  }
  assert.equal(planImportedAreaLayout(batch, batch.root.id), null, 'repeating should be a no-op');
  applyPositions(batch, layout.before);
  assert.deepEqual(batch, snapshot, 'restoring positions must restore the exact original batch and links');
});

test('rearranging an import leaves grid seats, pins, drawing groups and outside notes in place', () => {
  const root = {id:'root', mapFolder:true, name:'Renamed import', parentId:'outer'};
  const areas = [{id:'outer'}, root, {id:'sub', parentId:'root'},
    {id:'grid', parentId:'sub', grid:{x:0,y:0,rows:4,cols:4,spacing:100}},
    {id:'empty', parentId:'root', anchor:{x:-20, y:0}}];
  const movable = ['a', 'b', 'c'].map((id, i) => ({
    id, x:i, y:i, areaId:'sub', links:[], appearance:{radius:68}
  }));
  const fixed = [
    {id:'pin', pinned:true, areaId:'sub', x:3, y:2},
    {id:'group', mapGroupId:'frame', areaId:'root', x:12, y:8},
    {id:'seat', areaId:'grid', slot:0, x:0, y:0},
    {id:'neighbour', areaId:'outer', x:-130, y:2}
  ];
  const space = {notes:[...movable, ...fixed], areas, mapInk:[{id:'label', mapGroupId:'frame'}]};
  const saved = structuredClone(space);
  const layout = planImportedAreaLayout(space, root.id);
  assert.deepEqual(layout.after.map(p => p.id).sort(), ['a', 'b', 'c']);
  applyPositions(space, layout.after);
  const graph = mapOf(space.notes, space.areas);
  for (const note of movable) {
    assert.ok(note.x + 68 <= -50 || note.y + 68 <= -50 || note.x - 68 >= 350 || note.y - 68 >= 350);
    for (const other of fixed) assert.ok(Math.hypot(note.x-other.x,note.y-other.y) >= 68 + graph.nodes.get(other.id).r);
  }
  assert.equal(planImportedAreaLayout(space, root.id), null);
  assert.equal(planImportedAreaLayout(space, 'outer'), null);
  assert.equal(planImportedAreaLayout(space, 'missing'), null);
  applyPositions(space, layout.before);
  assert.deepEqual(space, saved);
  assert.equal(planImportedAreaLayout({areas, notes:fixed}, root.id), null);
});

test('opening a widely spread existing import lands on a real note inside its busiest branch', () => {
  const areas=[{id:'root',name:'Import · Vault',mapFolder:true},
    {id:'branch',parentId:'root'},{id:'left',parentId:'branch'},{id:'right',parentId:'branch'}];
  const notes=[{id:'a',x:-8000,y:0,areaId:'left'},{id:'b',x:8000,y:0,areaId:'right'}];
  const graph=mapOf(notes,areas);
  assert.ok(graph.focusArea('root'));
  assert.ok(notes.some(n=>Math.hypot(n.x-graph.camera.x,n.y-graph.camera.y)<1));
});

test('a legacy import hides its wrapper and a reparented import adds no contour padding', () => {
  const imported={id:'import',name:'Импорт · Crate',color:importAreaColor};
  const child={id:'child',name:'Drawings',parentId:'import'};
  const normal={id:'normal',name:'Normal',anchor:{x:-70,y:50}};
  const notes=[{id:'imported',x:0,y:0,areaId:'child'}];
  const legacy=mapOf(notes,[imported,child,normal]);
  assert.equal(legacy.groups[0].containerOnly,true);
  assert.strictEqual(legacy.groups[1].contourParentId,null);
  assert.ok(legacy.areaFamilies.some(family=>family.map(a=>a.id).sort().join(',')==='child,normal'));
  assert.equal(legacy.contentBounds().right,legacy.groups[1].hull.x+legacy.groups[1].hull.r);
  assert.equal(imported.mapFolder,undefined);

  const workspace={areas:[normal,imported,child]};
  assert.ok(moveArea(workspace,imported.id,normal.id));
  imported.name='Bookmarks';
  const reparented=mapOf(notes,workspace.areas);
  const direct=mapOf(notes,[normal,{...child,parentId:'normal'}]);
  assert.equal(reparented.groups[1].containerOnly,true);
  assert.equal(reparented.groups[2].contourParentId,'normal');
  assert.deepEqual(reparented.groups[0].hull,direct.groups[0].hull);
});

test('map undo removes the import batch after layout settles and keeps other work', () => {
  const existing = {id:'existing', links:[], areaId:null};
  const space = {notes:[existing], areas:[]};
  const batch = plan(space);
  space.notes.push(...batch.notes);
  space.areas.push(...batch.areas);
  rememberMapAction(space, noteImportAction(batch));
  batch.notes[0].x += 15;
  batch.notes[0].opens++;
  assert.equal(undoMapAction(space)?.kind, 'note-import');
  assert.deepEqual(space.notes, [existing]);
  assert.deepEqual(space.areas, []);
});

test('import undo preserves notes changed after import or cited by other notes', () => {
  const space = {notes:[], areas:[]};
  const batch = plan(space);
  space.notes.push(...batch.notes);
  space.areas.push(...batch.areas);
  const action = noteImportAction(batch);
  const originalTitle = batch.notes[0].title;
  batch.notes[0].title = 'Changed on another client';
  rememberMapAction(space, action);
  assert.equal(undoMapAction(space), null);
  assert.equal(space.notes.length, 2);
  assert.equal(space.areas.length, 2);

  batch.notes[0].title = originalTitle;
  space.notes.push({id:'existing', links:[batch.notes[0].id]});
  rememberMapAction(space, action);
  assert.equal(undoMapAction(space), null);
  assert.equal(space.notes.length, 3);
  assert.equal(space.areas.length, 2);
});

test('import undo keeps an in-place edit to an imported block', () => {
  const space = {notes:[], areas:[]};
  const batch = plan(space);
  space.notes.push(...batch.notes);
  space.areas.push(...batch.areas);
  rememberMapAction(space, noteImportAction(batch));
  batch.notes[0].body[0].runs[0].bold = true;
  assert.equal(undoMapAction(space), null);
  assert.equal(space.notes[0].body[0].runs[0].bold, true);
});

test('import undo keeps notes used by a saved route or a map metric', () => {
  for (const dependency of ['route','note-metric','area-metric']) {
    const space = {notes:[], areas:[]};
    const batch = plan(space);
    space.notes.push(...batch.notes);
    space.areas.push(...batch.areas);
    rememberMapAction(space, noteImportAction(batch));
    const id = batch.notes[0].id;
    if (dependency === 'route') space.routes = [{id:'r',name:'Reading',stops:[{noteId:id}]}];
    if (dependency === 'note-metric') space.notes.push({id:'n',links:[],mapMetric:{sourceId:id}});
    if (dependency === 'area-metric') space.areas.push({id:'a',mapMetric:{sourceId:id}});
    assert.equal(undoMapAction(space), null, dependency);
    assert.ok(space.notes.some(note => note.id === id));
  }
});
