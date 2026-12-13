import { icon } from './art.js';
import { highlightCode } from './code-block.js';
import { createDelimitedIndex } from './delimited-engine.js';
import { detectDelimitedFormat, delimiterSampleLimit } from './delimited-format.js';
import { displayLegacyDrawing } from './excalidraw-note.js';
import { isDrawingPath } from './excalidraw-source.js';
import { getLanguage, tr } from './i18n.js';
import { attachmentName } from './note-attachment.js';
import { taskStateOf } from './note-lists.js';
import { isQuickEntryTime } from './quick-note.js';
import { taskTextContainer } from './task-preview.js';

const raster = /^data:image\/(?:png|jpe?g|gif|webp|bmp|avif);base64,/i;
const paragraphs = new Set(['paragraph','heading','subheading','quote']);
const privateItem = item => item && (Object.hasOwn(item,'sealed') || item.type==='credentials');
const privateBody = body => Array.isArray(body) && body.some(privateItem);
const clip = (value, limit) => typeof value!=='string' ? '' :
  value.length>limit ? value.slice(0,limit-1)+'…' : value;

// Stop at the last complete record in a bounded sample. A quoted line break
// must not split a row, even when the file contains millions of lines.
function records(sample, limit) {
  if(sample.length<=limit)return sample;
  let end=0, quoted=false;
  for(let i=0;i<limit;i++){
    const c=sample[i];
    if(c==='"')quoted=!quoted;
    if(!quoted && (c==='\r' || c==='\n'))end=i+1;
  }
  return sample.slice(0,end);
}

function dataPart(note, large) {
  if(!note.dataText || typeof note.dataText!=='string')return null;
  const limit=large?65536:delimiterSampleLimit;
  const sample=note.dataText.slice(0,limit+1);
  const format=!note.dataLanguage || note.dataLanguage==='text'
    ? detectDelimitedFormat(sample) : note.dataLanguage;
  if(format==='csv' || format==='tsv'){
    try {
      const source=records(sample,limit);
      const index=createDelimitedIndex(source,format==='csv'?',':'\t');
      const rows=index.read(0,large?80:8,0,large?12:4,large?256:35);
      if(rows.length)return {kind:'table',rows,header:note.dataHasHeader!==false,
        truncated:large && (source.length<sample.length || rows.length<index.rowCount || rows[0].length<index.columnCount)};
    } catch { /* An incomplete edit remains readable as source text. */ }
  }
  return {kind:'code',text:clip(sample,large?16384:700),language:note.dataLanguage};
}

function runText(block,limit) {
  let value='';
  if(Array.isArray(block.runs))for(const run of block.runs){
    if(!privateItem(run))value+=clip(run?.text,limit-value.length);
    if(value.length>=limit)break;
  }
  return value;
}

function drawing(board) {
  if(!board)return null;
  if(privateItem(board) || board.board)return {kind:'locked'};
  if(Array.isArray(board.elements)){
    if(!board.elements.length)return null;
    // Never pass a private text frame (including any cached plain text)
    // through to the board painter.
    if(board.elements.some(item=>privateItem(item) || privateBody(item?.body)))return {kind:'locked'};
  }else if(!board.strokes?.length)return null;
  return {kind:'drawing',board};
}

// This is an allowlist of displayable content, not a serialization of a note.
// In particular plain text is only a fallback for records with no blocks.
export function notePreviewParts(note, large=false) {
  if(!note || privateItem(note) || privateBody(note.body))return [{kind:'locked'}];
  if(note.type==='data')return [dataPart(note,large)].filter(Boolean);
  if(note.type==='canvas')return [drawing(note.board)].filter(Boolean);
  let budget=large?24576:700;
  if(!note.body?.length){
    const text=clip(note.plain,budget);
    return text.trim()?[{kind:'text',text}]:[];
  }
  // Use the editor's conversion without rewriting older imports. Obsidian
  // metadata can precede the scene by hundreds of lines.
  const body=note.type==='quick' ? note.body : displayLegacyDrawing(note.title,note.body);
  const scene=body!==note.body || isDrawingPath(note.title);
  const cover=body.find(b=>b?.type==='drawing' && (scene || (!large && b.presentation==='drawing')));
  const first=cover && drawing(cover.board || cover);
  if(first && (!large || first.kind==='locked'))return [first];
  const parts=first?[first]:[];
  let media=parts.length;
  for(const block of body){
    if(!block || block===cover)continue;
    if(parts.length>=(large?100:7) || !budget){
      if(large)parts.push({kind:'more'});
      break;
    }
    if(block.type==='drawing' || block.type==='image'){
      const part=block.type==='drawing' ? drawing(block.board || block)
        : typeof block.src==='string' && raster.test(block.src) ? {kind:'image',src:block.src,alt:clip(block.alt,180)} : null;
      if(!part)continue;
      if(part.kind==='locked')return [part];
      if(++media>(large?5:1)){
        if(large)parts.push({kind:'more'});
        break;
      }
      parts.push(part);
      if(!large && parts.length===1)break;
    }else if(block.type==='divider'){
      if(parts.length)parts.push({kind:'divider'});
    }else if(block.type==='code' || block.type==='attachment' || paragraphs.has(block.type)){
      const text=block.type==='code'?clip(block.text,budget)
        : block.type==='attachment'?clip(attachmentName(block),budget):runText(block,budget);
      budget-=text.length;
      if(!text.trim())continue;
      if(block.type==='code')parts.push({kind:'code',text,language:block.language});
      else parts.push({kind:'text',text,style:block.type,task:taskStateOf(block),bullet:block.listStyle==='bullet',
        created:note.type==='quick' && isQuickEntryTime(block.created) ? block.created : null});
      if(note.type==='quick' && !large)break;
    }
  }
  return parts;
}

function node(tag, name, text) {
  const el=document.createElement(tag);
  el.className='np-'+name;
  if(text!==undefined)el.textContent=text;
  return el;
}

function paintDrawing(board,large,signal) {
  const canvas=node('canvas','board');
  canvas.width=large?1360:456;
  canvas.height=large?850:295;
  const label=tr('Рисунок','Drawing');
  canvas.setAttribute('role','img');
  canvas.setAttribute('aria-label',label);
  async function paint(){
    try {
      // The board renderer normalizes images before allocating Image objects.
      // Its safeImage check accepts only embedded raster data, never URLs.
      const {renderBoardPreview}=await import('./board.js');
      if(!signal.aborted)await renderBoardPreview(canvas,board);
    } catch {
      if(!signal.aborted)canvas.replaceWith(unavailable());
    }
  }
  window.addEventListener('videron:themechange',paint,{signal});
  signal.addEventListener('abort',()=>{canvas.width=canvas.height=0},{once:true});
  paint();
  return canvas;
}

function tablePreview(part) {
  const table=node('table','table');
  for(const [index,fields] of part.rows.entries()){
    const row=table.insertRow();
    for(const text of fields)row.append(node(part.header && !index?'th':'td','cell',text));
  }
  return table;
}

function renderPart(part,large,signal,dates) {
  if(part.kind==='drawing')return paintDrawing(part.board,large,signal);
  if(part.kind==='image'){
    const img=node('img','image');
    img.alt=part.alt;img.decoding='async';img.draggable=false;img.src=part.src;
    return img;
  }
  if(part.kind==='table')return tablePreview(part);
  if(part.kind==='code'){
    const pre=node('pre','code');
    const tokens=highlightCode(part.text,typeof part.language==='string'?part.language:'auto');
    // Bound the number of DOM nodes for unusually dense source.
    if(tokens.length>(large?1500:150))pre.textContent=part.text;
    else for(const {text,kind} of tokens){
      if(kind==='plain')pre.append(text);
      else{
        const token=document.createElement('span');
        token.className='ve-code-'+kind;token.textContent=text;pre.append(token);
      }
    }
    return pre;
  }
  if(part.kind==='divider')return node('hr','divider');
  if(part.kind==='locked'){
    const lock=node('div','locked');
    lock.innerHTML=icon('lock');
    const label=tr('Зашифрованная заметка','Encrypted note');
    lock.setAttribute('role','img');
    lock.setAttribute('aria-label',label);
    if(large)lock.append(node('span','message',label));
    return lock;
  }
  if(part.kind==='more')return node('div','message',tr('Откройте заметку, чтобы увидеть продолжение','Open the note to see more'));
  const row=node('div',part.style || 'paragraph');
  if(part.created!=null)row.append(node('div','date',dates.format(part.created)));
  if(part.bullet)row.append('• ');
  taskTextContainer(row,part.task,'np-task').append(part.text);
  return row;
}

function unavailable(){
  return node('div','empty',tr('Предпросмотр недоступен','Preview unavailable'));
}

export function mountNotePreview(host,note,{large=false}={}) {
  const controller=new AbortController();
  const root=document.createElement('div');
  root.className='note-preview'+(large?' is-large':'');
  try {
    const parts=notePreviewParts(note,large);
    const dates=parts.some(part=>part.created!=null) &&
      new Intl.DateTimeFormat(getLanguage(),{dateStyle:'medium',timeStyle:'short'});
    if(!parts.length)root.append(node('div','empty',tr('Пока пусто','Empty note')));
    if(parts.length===1 && ['image','drawing','locked'].includes(parts[0].kind))root.classList.add('np-cover');
    for(const part of parts){
      root.append(renderPart(part,large,controller.signal,dates));
      if(part.truncated)root.append(renderPart({kind:'more'}));
    }
  } catch {
    // A malformed note must never interrupt rendering of the remaining tiles.
    controller.abort();
    root.replaceChildren(unavailable());
  }
  host.append(root);
  return ()=>{
    controller.abort();
    root.replaceChildren();
    root.remove();
  };
}
