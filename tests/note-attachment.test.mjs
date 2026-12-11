import assert from 'node:assert/strict'
import test from 'node:test'
import {blockText,searchTarget} from '../frontend/search-location.js'
import {formatNoteForAI} from '../frontend/ai-note-export.js'
import {readingFragments} from '../frontend/map-reading.js'
import {readBlockText} from '../frontend/conflict-diff.js'

test('only the attachment basename enters search, AI, conflict and map previews',()=>{
  const name='spec.bin'
  const block={type:'attachment',name:'local/path/'+name,data:'bm90IGEgcHJldmlldw=='}
  const note={title:'Files',body:[block],plain:name}
  assert.equal(blockText(block),name)
  assert.deepEqual(searchTarget(note,{field:'body',start:0,end:4}),{kind:'body',ranges:[{index:0,start:0,end:4}]})
  assert.equal(formatNoteForAI(note),'# Files\n\nAttachment: '+name)
  assert.equal(readBlockText(block),name)
  const fragments=readingFragments(note)
  assert.equal(fragments.length,1)
  assert.equal(fragments[0].text,name)
  assert(!JSON.stringify(fragments).includes(block.data))
})
