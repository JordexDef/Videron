// An item can be hidden behind a folded branch in the tree or a folder
// marker on the map. Show the closest available ancestor without navigating.
export function linkedAncestor(parentId,find,parentOf) {
  const seen=new Set();
  for(let id=parentId;id!=null && !seen.has(id);id=parentOf(id)){
    const node=find(id);
    if(node)return node;
    seen.add(id);
  }
}

export function mountLinkedHover({tree,graph,folders,areaById}) {
  const {canvas}=graph, signal=graph.controller.signal;
  const parentOf=id=>areaById(id)?.parentId;
  const treeArea=id=>tree.querySelector('.sidebar-tree-row[data-area-id="'+CSS.escape(id)+'"]');
  const selector='.sidebar-tree-row,.map-folder-card,.map-folder-marker';
  let active=null,clickPoint=null;
  // Only watch mounted rows and the current folder while pointing at an
  // item. Virtual scrolling, switching workspaces or locking may remove a
  // source without a pointerout event.
  const observer=new MutationObserver(()=>{
    if(active && [active.origin,active.row,active.card].some(node=>node && !node.isConnected))clear();
  });
  function clear(){
    if(!active)return;
    observer.disconnect();
    active.row?.classList.remove('is-linked');
    active.row?.style.removeProperty('--linked-tint');
    active.card?.classList.remove('is-linked');
    active=null;
    graph.setLinkedHover(null,null);
  }
  function pair(origin,kind,id,parentId){
    if(active?.origin===origin && active.id===id && active.kind===kind)return;
    clear();
    if(!id || graph.visible===false || graph.drag || graph.pinch)return;
    const fromTree=tree.contains(origin),note=kind==='note';
    const row=fromTree ? origin :
      (note ? tree.querySelector('.tree-note-link[data-note-id="'+CSS.escape(id)+'"]')?.closest('.sidebar-tree-row') : treeArea(id))
        ?? linkedAncestor(parentId,treeArea,parentOf);
    let card=origin===canvas ? null : origin;
    const node=note && graph.nodes.get(id);
    if(fromTree){
      card=folders.card(kind,id);
      if(!card && !node){
        const area=note ? parentId : id, owner=folders.owner(area);
        if(owner){
          if(folders.id)card=linkedAncestor(parentId,p=>folders.card('area',p),parentOf);
          if(!card && !folders.docked)card=folders.marker(owner.id);
        }else if(!note)graph.setLinkedHover(null,id);
      }
      if(node)graph.setLinkedHover(id,null);
    }
    active={origin,kind,id,row,card};
    if(row){
      const tint=card?.style.getPropertyValue('--folder-tint') || (node?.tint && 'rgb('+node.tint+')');
      if(tint)row.style.setProperty('--linked-tint',tint);
      row.classList.add('is-linked');
    }
    card?.classList.add('is-linked');
    observer.observe(tree,{childList:true});
    if(card){
      // The tile wrapper is removed with its button when sorting or resizing.
      const container=card.closest('.folder-tiles') ?? card.parentElement;
      observer.observe(container,{childList:true});
    }
  }
  function point(event){
    if(event.buttons || event.pointerType==='touch' ||
       (event.type==='focusin' && !event.target.matches(':focus-visible,.is-located')))return;
    // Scrolling the folder into view can dispatch a mouse move without any
    // physical motion, even after the search dialog has been removed.
    if(event.type==='pointermove' && clickPoint){
      if(Math.abs(event.clientX-clickPoint.x)<2 && Math.abs(event.clientY-clickPoint.y)<2 &&
          document.activeElement?.classList.contains('is-located'))return;
      clickPoint=null;
    }
    const origin=event.target.closest(selector);
    if(!origin || active?.origin===origin)return;
    const noteId=origin.dataset.noteId ?? origin.querySelector('.tree-note-link')?.dataset.noteId;
    const id=noteId ?? origin.dataset.areaId ?? origin.dataset.dragArea;
    const parent=tree.contains(origin) ? origin.dataset.treeParent : folders.panel.contains(origin) ? folders.id : null;
    pair(origin,noteId?'note':'area',id,parent);
  }
  function leave(event){
    if(active?.origin.contains(event.target) && !active.origin.contains(event.relatedTarget))clear();
  }
  for(const host of [tree,folders.layer,folders.panel]){
    // Closing search can put a different tile under a stationary pointer.
    // Keep the located note paired with its tree row until real movement.
    for(const type of [host===folders.panel?'pointermove':'pointerover','focusin'])host.addEventListener(type,point,{signal});
    for(const type of ['pointerout','focusout'])host.addEventListener(type,leave,{signal});
  }
  // The graph already hit-tests pointer movement synchronously when not
  // dragging. Reuse its result instead of doing a second hit test.
  canvas.addEventListener('pointermove',event=>{
    if(event.buttons || event.pointerType==='touch' || graph.drag || graph.pinch)return;
    const note=graph.hover;
    pair(canvas,note?'note':'area',note ?? graph.hoverGridArea?.id,note ? graph.nodes.get(note)?.areaId : null);
  },{signal});
  canvas.addEventListener('pointerleave',leave,{signal});
  document.addEventListener('pointerdown',event=>{
    clear();
    clickPoint={x:event.clientX,y:event.clientY};
  },{signal,capture:true});
  window.addEventListener('blur',clear,{signal});
  signal.addEventListener('abort',clear,{once:true});
}
