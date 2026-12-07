import {tr} from './i18n.js';
import {icon} from './art.js';
import {agentTaskInfo} from './agent-tasks.js';
import {agentTaskStatusLabel} from './agent-task-list.js';
import {taskStateOf} from './note-lists.js';
import {blockText} from './search-location.js';
import {isProtectedNote} from './note-vault.js';

// Use the original editor's block coordinates. Plain-text lookalikes (code,
// CSV cells and credentials) are not checkboxes.
function* checklistRows(body, boardId, drawingIndex) {
  for (const [index,block] of (body || []).entries()) {
    if (!boardId && block?.type==='drawing') {
      yield* canvasRows(block.board || block,index);
      continue;
    }
    if (taskStateOf(block) !== 'pending') continue;
    const text=blockText(block);
    if (!text.trim()) continue;
    const match={kind:'body',ranges:[{index,start:0,end:text.length}]};
    const target=boardId ? {kind:'canvasText',id:boardId,match} : match;
    if (drawingIndex !== undefined) target.index=drawingIndex;
    yield {text,target,path:[drawingIndex,boardId,index]};
  }
}

function* canvasRows(board,drawingIndex) {
  for (const item of board?.elements || []) {
    if (item.type==='text' && item.id && Array.isArray(item.body))
      yield* checklistRows(item.body,item.id,drawingIndex);
  }
}

export function* workspaceTasks(notes) {
  const visible=new Map();
  for (const note of notes) if (!isProtectedNote(note)) visible.set(note.id,note);
  for (const note of visible.values()) {
    const linked=agentTaskInfo(note);
    if (linked && visible.has(linked.rootId) && !['done','cancelled'].includes(linked.status)) {
      yield {id:note.id,text:note.title,source:visible.get(linked.rootId).title,status:linked.status,path:['idea'],target:{kind:'linkedTask'}};
    }
    if (note.type==='data' || note.type==='quick') continue;
    if (note.type==='canvas') {
      for (const row of canvasRows(note.board)) yield {...row,id:note.id,source:note.title};
    } else {
      for (const row of checklistRows(note.body)) yield {...row,id:note.id,source:note.title};
    }
  }
}

function el(tag,css,text) {
  const node=document.createElement(tag);
  node.className=css;
  if (text!==undefined) node.textContent=text;
  return node;
}

function glyph(name) {
  const node=el('span','task-glyph');
  node.innerHTML=icon(name);
  return node;
}

export function mountWorkspaceTasks(host,{open,create}) {
  const batch=80;
  let limit=batch,returnKey='',returnIndex=0,space=null;
  function reset() { limit=batch;returnKey='';returnIndex=0;space=null; }
  function focusReturn() {
    const rows=host.querySelectorAll('.workspace-task-link');
    const row=Array.from(rows).find(node=>node.dataset.taskKey===returnKey) || rows[Math.min(returnIndex,rows.length-1)];
    (row || host.querySelector('.workspace-task-create'))?.focus();
  }
  function render(notes,scope) {
    if (space!==scope) { reset();space=scope; }
    const previousFocus=document.activeElement;
    const section=el('section','workspace-tasks');
    const title=el('h1','',tr('Открытые задачи','Open tasks'));
    const header=el('header','workspace-tasks-head');
    const add=el('button','button secondary workspace-task-create');
    add.type='button';
    add.append(glyph('plus'),document.createTextNode(tr('Новый чек-лист','New checklist')));
    add.onclick=create;
    const list=el('ul','workspace-task-rows');
    const untitled=tr('Без названия','Untitled');
    let total=0;
    for (const entry of workspaceTasks(notes)) {
      const position=total++;
      if (position>=limit) continue;
      const row=el('li',''),link=el('button','workspace-task-link');
      link.type='button';link.dataset.taskKey=JSON.stringify([entry.id,...entry.path]);
      const copy=el('span','workspace-task-copy');
      const source=entry.source?.trim() || untitled;
      const detail=entry.status ? tr('Идея «{name}»','Idea “{name}”',{name:source}) : source;
      copy.append(el('strong','',entry.text?.trim() || untitled),el('small','',detail));
      link.append(copy);
      if (entry.status) link.append(el('span','workspace-task-state',agentTaskStatusLabel(entry.status)));
      link.append(glyph('chevron'));
      link.onclick=()=>{returnKey=link.dataset.taskKey;returnIndex=position;open(entry.id,entry.target);};
      row.append(link);list.append(row);
    }
    header.append(title,el('span','workspace-task-count',String(total)),add);
    section.append(header);
    if (total) section.append(list);
    else {
      const empty=el('div','list-empty');
      empty.append(glyph('checklist'),el('h2','',tr('Нет открытых задач','No open tasks')),
        el('p','',tr('Здесь появятся невыполненные пункты чек-листов и открытые задачи, связанные с идеями.',
          'Unfinished checklist items and open tasks linked to ideas appear here.')));
      section.append(empty);
    }
    if (total>limit) {
      const more=el('button','button secondary workspace-task-more',tr('Показать ещё','Show more'));
      more.type='button';more.onclick=()=>{
        const next=limit;limit+=batch;render(notes,scope);
        host.querySelectorAll('.workspace-task-link')[next]?.focus();
      };
      section.append(more);
    }
    host.replaceChildren(section);
    if (previousFocus?.matches('.workspace-task-link')) {
      const row=Array.from(list.querySelectorAll('button')).find(node=>node.dataset.taskKey===previousFocus.dataset.taskKey);
      if (row) row.focus({preventScroll:true});else focusReturn();
    } else if (previousFocus?.matches('.workspace-task-create')) add.focus({preventScroll:true});
    else if (previousFocus?.matches('.workspace-task-more')) host.querySelector('.workspace-task-more')?.focus({preventScroll:true});
  }
  return {render,reset,focusReturn};
}
