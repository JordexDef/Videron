import test from 'node:test'
import assert from 'node:assert/strict'
import {prepareFolderLayout,planFolderStackLayout} from '../frontend/folder-layout.js'
import {applyImportLayout,undoMapAction} from '../frontend/map-history.js'

test('opening a legacy folder separates overlapping list entries once without moving a frame or pin',()=>{
  const folder={id:'folder'},notes=['frame-member','pin','script','plain','other'].map(id=>({id,areaId:folder.id,x:20,y:90}))
  notes[0].mapGroupId='group'
  notes[1].pinned=true
  notes[4].areaId='elsewhere'
  const space={areas:[folder],notes}
  assert.deepEqual(prepareFolderLayout(space,folder).map(n=>n.id),['script','plain'])
  assert.equal(new Set(notes.slice(1,4).map(n=>[n.x,n.y].join(','))).size,3)
  for(const n of [notes[0],notes[1],notes[4]]) assert.deepEqual([n.x,n.y],[20,90])
  // Overlaps made deliberately on the new canvas survive the next open.
  notes[2].x=20; notes[2].y=90
  assert.deepEqual(prepareFolderLayout(space,folder),[])
  assert.deepEqual([notes[2].x,notes[2].y],[20,90])
})

test('repair a stack created after migration, preserve pins, groups and the rest of the layout, undo as one action',()=>{
  const folder={id:'folder',folderLayoutVersion:1}
  const notes=['pinned','grouped','a','b','aside','child'].map(id=>({id,areaId:folder.id,x:5,y:7}))
  notes[0].pinned=true
  notes[1].mapGroupId='group'
  notes[4].x=110
  notes[5].areaId='other'
  const space={areas:[folder],notes},before=structuredClone(space)
  const plan=planFolderStackLayout(space,folder)
  assert.deepEqual(space,before)
  assert.deepEqual(plan.before.map(p=>p.id),['a','b'])
  assert.ok(applyImportLayout(space,plan))
  assert.equal(planFolderStackLayout(space,folder),null)
  assert.ok(undoMapAction(space))
  assert.deepEqual(space,before)
})
