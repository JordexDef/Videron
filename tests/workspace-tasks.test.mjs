import assert from 'node:assert/strict';
import test from 'node:test';
import {workspaceTasks} from '../frontend/workspace-tasks.js';

const task=(text,extra={})=>({type:'paragraph',listStyle:'task',runs:[{text}],...extra});
const link=(rootId,status)=>({rootId,status,key:'review',result:'',weight:1});

test('open tasks preserve original block coordinates in notes and nested canvases',()=>{
  const body=[task('Already done',{taskState:'done'}),task('   '),
    task('Send ',{runs:[{text:'Send '},{text:'draft',bold:true}]})];
  const board={elements:[{type:'text',id:'frame',body}]};
  const notes=[{id:'one',title:'One',body:[...body,{type:'drawing',board}]},{id:'two',type:'canvas',title:'Two',board}];
  const matches=[...workspaceTasks(notes)];
  assert.deepEqual(matches.map(row=>row.text),['Send draft','Send draft','Send draft']);
  const match={kind:'body',ranges:[{index:2,start:0,end:10}]};
  assert.deepEqual(matches.map(row=>row.target),[match,{kind:'canvasText',id:'frame',index:3,match},{kind:'canvasText',id:'frame',match}]);
});

test('omit private sources, closed links and text that only looks like a checkbox',()=>{
  const notes=[{id:'sealed',title:'Private',sealed:'envelope',body:[task('Secret')]},
    {id:'orphan',title:'Child of private idea',agentTask:link('sealed','working')},
    {id:'idea',title:'Open idea',body:[{type:'code',text:'[ ] example'},
      {type:'credentials',entries:[{resource:'[ ] internal server'}]},task('Cancelled',{listStyle:'task-choice',taskState:'cancelled'})]},
    {id:'closed',title:'Completed task',agentTask:link('idea','done')},
    {id:'blocked',title:'Ask the editor',agentTask:link('idea','blocked')}];
  const matches=[...workspaceTasks(notes)];
  assert.deepEqual(matches.map(({id,text,source,status})=>({id,text,source,status})),[
    {id:'blocked',text:'Ask the editor',source:'Open idea',status:'blocked'}
  ]);
});
