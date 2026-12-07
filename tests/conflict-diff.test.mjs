import test from 'node:test'
import assert from 'node:assert/strict'
import {compareBlocks,textDifferences} from '../frontend/conflict-diff.js'

test('conflict previews align unchanged paragraphs after an insertion and quick entries by identity',()=>{
  const rows=values=>values.map(text=>({type:'paragraph',runs:[{text}]}))
  const before=rows(['Introduction','Meeting','Tuesday','Wrap up'])
  const after=rows(['Introduction','Agenda','Meeting','Friday','Wrap up'])
  assert.deepEqual(compareBlocks(before,after),[[0,0],[-1,1],[1,2],[2,3],[3,4]])
  assert.deepEqual(compareBlocks(after,before),[[0,0],[1,-1],[2,1],[3,2],[4,3]])
  assert.deepEqual(compareBlocks([{id:'b',text:'red'},{id:'a',text:'hello'}],[{id:'a',text:'bye'}]),[[0,-1],[1,0]])
})

test('separate edits keep the matching text in between unmarked and preserve emoji boundaries',()=>{
  const a='Meet on Tuesday with the partners to order red folders'
  const b='Meet on Friday with the partners to order blue folders'
  assert.deepEqual(textDifferences(a,b).map(([l,r])=>a.slice(l,r)),['Tuesday','red'])
  assert.deepEqual(textDifferences(b,a).map(([l,r])=>b.slice(l,r)),['Friday','blue'])
  assert.deepEqual(textDifferences('Meet 🦁','Meet 🦄'),[[5,7]])
  assert.deepEqual(textDifferences('same','same'),[])
  assert.deepEqual(textDifferences('same','same again'),[[4,4]])
})

test('distant edits in a large report leave the shared pages unmarked',()=>{
  const middle='unchanged field\n'.repeat(100000)
  const a='FIRST\n'+middle+'LAST'
  const b='OTHER\n'+middle+'TAIL'
  assert.deepEqual(textDifferences(a,b).map(([l,r])=>a.slice(l,r)),['FIRST','LAST'])
})
