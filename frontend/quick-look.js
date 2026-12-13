import { icon } from './art.js';
import { tr } from './i18n.js';
import { mountNotePreview } from './note-preview.js';

const itemSelector='.folder-note[data-note-id],.note-row[data-note-id],.tree-note-link[data-note-id]';
const originOf=el=>el.matches('.folder-note')?'folder':el.matches('.tree-note-link')?'sidebar':'list';
const spaceKey=e=>e.code==='Space'||e.key===' ';
function node(tag,cls,text){
  const el=document.createElement(tag);
  el.className=cls;
  if(text)el.textContent=text;
  return el;
}
function action(glyph,label,run){
  const el=node('button','icon-button');
  el.type='button';
  el.innerHTML=icon(glyph);
  el.setAttribute('aria-label',label);
  el.title=label;
  el.onclick=run;
  return el;
}

// Keep only the navigation order while browsing. Read the current record on
// each step, including after a sync, and never request an unlock for a preview.
export function mountQuickLook({graph,folders,enabled,onMap,workspace,byId,noteTitle,openNote,beforeShow}){
  let visible=null,tap=null,pointing=false;
  function order(origin,note){
    if(origin==='map')return [...graph.nodes.keys()];
    if(origin==='sidebar')return workspace().notes.filter(n=>n.areaId===note.areaId).map(n=>n.id);
    const root=origin==='folder'?folders.panel:document.getElementById('list-stage');
    return Array.from(root.querySelectorAll(origin==='folder'?'.folder-note[data-note-id]':'.note-row[data-note-id]'),el=>el.dataset.noteId);
  }
  function close(){
    tap=null;
    visible?.close();
  }
  function show(id,origin){
    const note=byId(id);
    if(!note || !enabled() || visible)return;
    const ids=order(origin,note);
    if(!ids.includes(id))ids.push(id);
    const dialog=node('dialog','quick-look'),header=node('header',''),footer=node('footer','');
    const title=node('h2',''),body=node('div','quick-look-content');
    const counter=node('span','quick-look-count'),nav=node('div','quick-look-navigation');
    const prev=action('back',tr('Предыдущая заметка','Previous note'),()=>step(-1));
    const next=action('back',tr('Следующая заметка','Next note'),()=>step(1));
    const edit=node('button','button secondary',tr('Открыть','Open'));
    const container=workspace();
    let dispose, index=ids.indexOf(id);
    function dismiss(){
      if(visible?.dialog!==dialog)return;
      visible=null;
      dispose?.();
      dialog.close();
      dialog.remove();
    }
    function open(){
      const current=ids[index];
      dismiss();
      if(container===workspace() && byId(current))openNote(current,origin);
    }
    function draw(){
      const current=byId(ids[index]);
      if(!current || container!==workspace()){dismiss();return}
      dispose?.();
      title.textContent=title.title=noteTitle(current);
      counter.textContent=(index+1)+' / '+ids.length;
      nav.hidden=ids.length<2;
      dispose=mountNotePreview(body,current,{large:true});
      const scroller=body.firstElementChild;
      if(scroller){
        scroller.tabIndex=-1;
        scroller.focus({preventScroll:true});
      }
    }
    function step(direction){
      if(ids.length<2)return;
      index=(index+direction+ids.length)%ids.length;
      draw();
    }
    title.setAttribute('aria-live','polite');
    header.append(title,action('x',tr('Закрыть','Close'),dismiss));
    nav.append(prev,counter,next);
    edit.onclick=open;
    const hint=node('span','quick-look-hint',tr('Пробел — закрыть','Space to close'));
    footer.append(hint,nav,edit);
    dialog.setAttribute('aria-label',tr('Быстрый просмотр','Quick Look'));
    dialog.append(header,body,footer);
    dialog.addEventListener('cancel',e=>{e.preventDefault();dismiss()});
    dialog.addEventListener('close',dismiss);
    dialog.addEventListener('click',e=>{if(e.target===dialog)dismiss()});
    dialog.addEventListener('keydown',e=>{
      if(e.altKey||e.ctrlKey||e.metaKey||e.isComposing)return;
      if(spaceKey(e)||e.key==='Escape'){
        e.preventDefault();e.stopPropagation();
        if(!e.repeat)dismiss();
      }else if(e.key==='ArrowLeft'||e.key==='ArrowRight'){
        e.preventDefault();e.stopPropagation();step(e.key==='ArrowLeft'?-1:1);
      }else if(e.key==='Enter' && !e.target.closest('button')){
        e.preventDefault();open();
      }
    });
    beforeShow();
    visible={dialog,close:dismiss,refresh:draw};
    document.body.append(dialog);
    dialog.showModal();
    draw();
  }

  function available(){
    return !visible && enabled() && !graph.drag && !graph.pinch && !folders.busy &&
      !document.querySelector('.shade,[role="dialog"],dialog[open],[role="menu"]');
  }
  // The keyboard can move focus while the cursor stays over an old tile.
  // Conversely, moving the mouse to a new tile does not move focus.
  document.addEventListener('focusin',()=>{pointing=false},true);
  document.addEventListener('pointermove',()=>{pointing=true},{passive:true,capture:true});
  document.addEventListener('keydown',e=>{
    if(!spaceKey(e) || e.defaultPrevented || e.repeat || e.isComposing || e.keyCode===229 ||
      e.shiftKey || e.ctrlKey || e.metaKey || e.altKey || !available())return;
    const target=e.target;
    if(target.isContentEditable || target.closest('input,select,textarea,[role="treeitem"]'))return;
    const focused=target.closest(itemSelector);
    const hovered=document.querySelector('.folder-note:hover,.note-row[data-note-id]:hover,.tree-note-link[data-note-id]:hover');
    if(!pointing && !focused && target.closest('button,a'))return;
    const row=pointing && hovered ? hovered : focused || hovered;
    if(row && row.dataset.noteId){
      e.preventDefault();e.stopPropagation();
      show(row.dataset.noteId,originOf(row));
      return;
    }
    if(target.closest('button,a') || !onMap())return;
    if(target.closest('.map-folder-panel')){
      const tile=folders.panel.querySelector('.folder-note.is-selected') ?? folders.panel.querySelector('.folder-note');
      if(tile){e.preventDefault();show(tile.dataset.noteId,'folder')}
      return;
    }
    // Graph owns held Space for panning. Wait for keyup and cancel the
    // preview as soon as the user starts a pointer gesture.
    if(target!==graph.canvas && target!==document.body)return;
    const id=graph.hover ?? (graph.selectedIds.size===1?[...graph.selectedIds][0]:null);
    if(id){
      tap={id,time:e.timeStamp};
      if(target===document.body)e.preventDefault();
    }
  },true);
  const cancelTap=()=>{tap=null};
  document.addEventListener('pointerdown',cancelTap,true);
  document.addEventListener('wheel',cancelTap,{capture:true,passive:true});
  window.addEventListener('blur',cancelTap);
  window.addEventListener('keyup',e=>{
    if(!tap || !spaceKey(e))return;
    const {id,time}=tap;
    cancelTap();
    if(e.timeStamp-time<350 && available() && onMap() && graph.nodes.has(id))show(id,'map');
  });
  return {show,close,refresh:()=>visible?.refresh()};
}
