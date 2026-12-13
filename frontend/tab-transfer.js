import {tr} from './i18n.js';

// Native file drags and the editor's pointer-based text selection use the
// same dwell timer. Keep the payload inside this window, off the clipboard.
export function mountTabTransfer({getEditor,available,activate,canOpen,notify}){
  let pending,timer,drag,native=false;
  const marker=document.createElement('i');
  marker.className='ve-text-drop-caret tab-drop-marker';
  marker.setAttribute('aria-hidden','true');
  const label=document.createElement('span');
  label.className='tab-drop-label';
  label.setAttribute('aria-hidden','true');
  function clear(){
    clearTimeout(timer);
    pending?.classList.remove('tab-receiving');
    pending=null;
  }
  function cancel(){
    clear();
    const id=drag?.id;
    drag=null;native=false;
    marker.remove();label.remove();
    document.documentElement.classList.remove('tab-copying');
    if(id!=null && document.documentElement.hasPointerCapture(id))document.documentElement.releasePointerCapture(id);
  }
  function arm(tab){
    if(!tab || tab.classList.contains('is-active') || !available()){clear();return}
    if(tab===pending)return;
    clear();
    const key=tab.dataset.tabKey;
    pending=tab;
    tab.classList.add('tab-receiving');
    timer=setTimeout(async()=>{
      if(!tab.isConnected || !available()){clear();return}
      if(!canOpen(key)){
        tab.classList.remove('tab-receiving');
        notify(tr('Для заметок с отдельным паролем используйте копирование вручную.','For password-protected notes, copy and paste manually.'));
        return;
      }
      clear();
      const session=drag;
      if(session && !session.payload){
        // Materialize the exact selection before closing the source.
        const payload=session.take();
        if(!payload){cancel();return}
        session.payload=payload;
        session.take=null;
        try{document.documentElement.setPointerCapture(session.id)}
        catch{cancel();return}
        document.documentElement.classList.add('tab-copying');
        label.textContent=tr('Копировать','Copy');
        document.body.append(label);
        move(session);
      }
      native=!session;
      await activate(key);
      if(session && session===drag)move(session);
    },500);
  }
  function move(session){
    const {x,y,payload}=session;
    label.style.left=Math.min(x+14,innerWidth-label.offsetWidth-5)+'px';
    label.style.top=Math.min(y+15,innerHeight-label.offsetHeight-5)+'px';
    marker.remove();
    if(!available())return;
    const rect=getEditor()?.receiveDrop?.(payload,x,y,false);
    if(rect){
      Object.assign(marker.style,{left:rect.left+'px',top:rect.top+'px',height:rect.height+'px',width:(rect.width||2)+'px'});
      document.body.append(marker);
    }
  }
  document.addEventListener('videron:copy-drag',e=>{
    if(drag || !available() || !getEditor()?.element.contains(e.target))return;
    drag=e.detail;
    arm(document.elementFromPoint(drag.x,drag.y)?.closest('.note-tab[data-note-id]'));
  });
  document.addEventListener('pointermove',e=>{
    if(!drag || e.pointerId!==drag.id)return;
    if(!(e.buttons&1)){cancel();return}
    drag.x=e.clientX;drag.y=e.clientY;
    const tab=document.elementFromPoint(drag.x,drag.y)?.closest('.note-tab[data-note-id]');
    arm(tab);
    if(drag.payload)move(drag);
  },true);
  document.addEventListener('pointerup',e=>{
    if(!drag || drag.id!==e.pointerId)return;
    const {payload}=drag;
    cancel();
    if(!payload)return;
    e.preventDefault();e.stopImmediatePropagation();
    if(available() && !getEditor()?.receiveDrop?.(payload,e.clientX,e.clientY,true))
      notify(tr('Содержимое не вставлено. Выберите подходящее место в заметке.','Nothing inserted. Choose a compatible target in the note.'));
  },true);
  window.addEventListener('keydown',e=>{
    if((e.key==='Escape' || (drag && !drag.payload)) && (drag || pending || native)){
      const consumed=!!drag?.payload;
      cancel();
      if(consumed){e.preventDefault();e.stopImmediatePropagation()}
    }
  },true);
  document.addEventListener('pointercancel',cancel,true);
  window.addEventListener('blur',cancel);
  document.addEventListener('visibilitychange',()=>{if(document.hidden)cancel()});
  document.addEventListener('dragstart',e=>{
    if(e.target.closest('.ve-credentials,input[type=password],[data-credential-field]')){
      e.preventDefault();cancel();
    }
  },true);
  document.addEventListener('dragover',e=>{
    const tab=e.target.closest('.note-tab[data-note-id]');
    const types=e.dataTransfer?.types;
    if(!tab){
      clear();
      if(native && types?.includes('text/plain') && !types.includes('Files') && getEditor()?.element.contains(e.target)){
        e.preventDefault();e.dataTransfer.dropEffect='copy';
      }
      return;
    }
    if(!(types?.includes('Files') || types?.includes('text/plain')))return;
    e.preventDefault();
    e.dataTransfer.dropEffect='copy';
    arm(tab);
  },true);
  document.addEventListener('dragleave',e=>{
    if(pending && !pending.contains(e.relatedTarget) && pending.contains(e.target))clear();
  },true);
  document.addEventListener('drop',e=>{
    if(e.target.closest('.note-tabs-bar'))e.preventDefault();
    if(native && (!available() || (!e.dataTransfer.files.length && e.dataTransfer.types.includes('text/plain')))){
      e.preventDefault();e.stopImmediatePropagation();
      if(available() && !getEditor()?.receiveDrop?.({text:e.dataTransfer.getData('text/plain')},e.clientX,e.clientY,true))
        notify(tr('Содержимое не вставлено. Выберите подходящее место в заметке.','Nothing inserted. Choose a compatible target in the note.'));
    }
    cancel();
  },true);
  document.addEventListener('dragend',cancel,true);
  return {cancel};
}

// Dispatch once on the first movement of an internal drag. The source remains
// in charge of all local operations until another tab actually activates.
export function offerTabCopy(node,event,take){
  node.dispatchEvent(new CustomEvent('videron:copy-drag',{bubbles:true,
    detail:{id:event.pointerId,x:event.clientX,y:event.clientY,take}}));
}
