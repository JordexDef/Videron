// Reveal controls over the page, without moving the caret or resizing the
// document each time the pointer passes across its top edge.
export function mountReadingMode({getEditor,allowed}){
  const html=document.documentElement;
  const control=document.querySelector('.tab-reading-mode');
  let active=false,hideTimer;
  const size=new ResizeObserver(([entry])=>{
    if(active && entry.target.isConnected)
      entry.target.parentElement.style.setProperty('--reading-head',entry.target.offsetHeight+'px');
  });
  function observeHeader(){
    size.disconnect();
    const header=getEditor()?.element.querySelector(':scope > .ve-head');
    if(active && header)size.observe(header);
  }
  function show(value){
    clearTimeout(hideTimer);hideTimer=null;
    html.classList.toggle('reading-tools',value);
  }
  function exit(){
    if(!active)return;
    active=false;
    size.disconnect();
    html.classList.remove('reading-mode');
    show(false);
    control.setAttribute('aria-pressed','false');
  }
  function toggle(){
    if(!getEditor() || !allowed())return;
    if(active){exit();return}
    const root=getEditor().element;
    root.querySelector('.ve-details-toggle[aria-expanded=true]')?.click();
    const focused=document.activeElement;
    if(focused.closest('.note-tabs-bar,.ve-head,.ve-under-head') || !root.contains(focused)){
      const field=root.querySelector('.ve-content .ve-text,.ve-quick-list [contenteditable=true],.cm-content,.vb-stage');
      (field || focused).focus({preventScroll:true});
      if(!field)focused.blur();
    }
    active=true;
    observeHeader();
    control.setAttribute('aria-pressed','true');
    html.classList.add('reading-mode');
    show(false);
  }
  function move(e){
    if(!active || (e.buttons && e.clientY>9 && !html.classList.contains('reading-tools')))return;
    const target=e.buttons ? document.elementFromPoint(e.clientX,e.clientY) : e.target;
    if(e.clientY<=9 || target?.closest('.note-tabs-bar,.ve-head,.ve-under-head,[role=menu]')){
      show(true);
    }else if(!hideTimer && html.classList.contains('reading-tools'))hideTimer=setTimeout(()=>show(false),280);
  }
  document.addEventListener('pointermove',move,{passive:true});
  document.addEventListener('dragover',move);
  document.addEventListener('keydown',e=>{
    if(e.isComposing || e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey)return;
    if(!getEditor() || !(e.key==='F8' || (active && e.key==='Escape')) || !allowed())return;
    if(e.key==='Escape' && document.querySelector('.vd-editor [role="search"]:not([hidden]),.vd-editor .cm-panel,.vd-editor [aria-haspopup][aria-expanded=true]'))return;
    e.preventDefault();e.stopPropagation();
    if(!e.repeat)toggle();
  },true);
  return {exit,toggle,observeHeader};
}
