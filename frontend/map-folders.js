import {areaDisplayName} from './areas.js';
import {icon} from './art.js';
import {tr} from './i18n.js';
import {mountFolderSurface} from './folder-surface.js';

function node(tag,cls,text) {
  const result=document.createElement(tag);result.className=cls;
  if (text!==undefined) result.textContent=text;
  return result;
}
function action(label,glyph,click,cls='icon-button') {
  const result=node('button',cls);result.type='button';result.title=label;result.setAttribute('aria-label',label);
  const mark=node('i','');mark.setAttribute('aria-hidden','true');
  if(typeof glyph==='string')mark.innerHTML=icon(glyph);else mark.append(glyph);
  result.append(mark);result.onclick=click;return result;
}

export function mountMapFolders(stage,{openNote,add,actions,files,noteLabel,noteIcon,remove,onSpatialDrop,prepareFolder,tabs,onFolderChange,folderMetric}) {
  const layer=node('div','map-folder-layer'), panel=node('section','map-folder-panel');
  const header=node('header','map-folder-head'),title=node('h2',''),body=node('div','map-folder-items');
  const up=action('','back',()=>openInside(current.parentId)),closeBtn=action('','x',()=>close(true));
  const dockBtn=action('','arrowUpRight',()=>tabs.pin(current.id));
  const undockBtn=action('','panelOpen',()=>tabs.unpin(current.id));
  const more=action('','more',()=>actions(current,more));
  let pickerTarget=null;
  const newItem=action('','plus',()=>add(current,newItem,()=>{
    pickerTarget={space,folder:current?.id};picker.click();
  }),'button secondary');
  const picker=node('input','');picker.type='file';picker.multiple=true;picker.hidden=true;
  picker.onchange=()=>{const target=pickerTarget,items=[...picker.files];pickerTarget=null;picker.value='';
    if(visible && target?.space===space && current?.id===target.folder && items.length)files(target.folder,items)};
  const addLabel=node('span','');newItem.append(addLabel);newItem.setAttribute('aria-haspopup','menu');
  more.setAttribute('aria-haspopup','menu');panel.setAttribute('role','region');panel.hidden=true;panel.tabIndex=-1;
  header.append(up,title,newItem,more,dockBtn,undockBtn,closeBtn);panel.append(header,body,picker);stage.append(layer,panel);
  let current=null,space=null,projection=null,visible=false,docked=false;
  let headerDrag=null;
  const windowPositions=new WeakMap();
  const buttons=new Map();
  const surface=mountFolderSurface(body,{button:action,onDrop:onSpatialDrop,openNote,openFolder:openInside});
  function openInside(id) {
    if(docked)tabs.pin(id);
    else open(id);
  }
  function updatePresentation() {
    panel.hidden=!visible || !current;
    panel.classList.toggle('is-docked',docked);
    stage.toggleAttribute('data-folder-docked',visible && docked);
    layer.hidden=!visible || docked;
    dockBtn.hidden=docked;
    undockBtn.hidden=!docked;
    closeBtn.hidden=docked;
  }
  function close(focus=false) {
    if(!current)return;
    finishHeaderDrag();
    const marker=projection?.owners.get(current?.id);
    current=null;pickerTarget=null;docked=false;updatePresentation();
    panel.removeAttribute('data-folder-target');surface.close();title.textContent='';
    panel.classList.remove('file-over');
    onFolderChange?.();
    if(focus)(buttons.get(marker?.id) || stage.querySelector('canvas'))?.focus({preventScroll:true});
  }
  function open(id,focus=true) {
    const area=space?.areas.find(a=>a.id===id);
    if (!area || !projection?.owners.has(id)) return;
    if(current?.id!==id)finishHeaderDrag();
    if(current?.id!==id)prepareFolder?.(area);
    current=area;docked=!!tabs?.pinned(id);panel.dataset.folderTarget=id;
    updatePresentation();placeWindow();
    renderPanel();
    onFolderChange?.(id);
    if(focus && visible) panel.focus({preventScroll:true});
  }
  function localized(button,label) {button.title=label;button.setAttribute('aria-label',label)}
  function renderPanel() {
    const label=areaDisplayName(current);
    const children=space.areas.filter(area=>area.parentId===current.id && visibleAreas.has(area.id))
      .map(item=>({item,label:areaDisplayName(item),icon:item.grid?'slots':'folder'}));
    surface.show(space,current,children,noteLabel,noteIcon);
    surface.highlight(matches,matchedAreas);
    title.textContent=label;panel.setAttribute('aria-label',label);
    localized(up,tr('В родительскую папку','Go to parent folder'));up.hidden=!projection.owners.has(current.parentId);
    localized(closeBtn,tr('Закрыть папку','Close folder'));localized(more,tr('Действия с папкой','Folder actions'));
    localized(dockBtn,tr('Открыть во вкладке','Open in a tab'));
    localized(undockBtn,tr('Открыть поверх карты','Open over the map'));
    localized(newItem,tr('Добавить в папку','Add to folder'));addLabel.textContent=tr('Добавить','Add');

  }
  let visibleAreas=new Set(),matches=null,matchedAreas=new Set(),cameraKey='',movingAreas=null,showLinks=true;
  let selectedAreas=null,selectedCount=0;
  function update(next,areas,projected) {
    space=next;projection=projected;visibleAreas=new Set(areas.map(a=>a.id));cameraKey='';
    const keep=new Set();
    for (const a of projected.markers) {
      keep.add(a.id);let b=buttons.get(a.id);
      if (!b) {
        b=action('','folder',()=>open(a.id),'map-folder-marker');
        b.append(node('span',''));b.dataset.folderTarget=a.id;b.dataset.dragArea=a.id;
        b.oncontextmenu=e=>{e.preventDefault();const record=space.areas.find(r=>r.id===a.id);if(record)actions(record,b)};
        b.onkeydown=e=>{if(e.key==='Delete'&&!e.repeat){e.preventDefault();const record=space.areas.find(r=>r.id===a.id);if(record)remove(record)}};
        buttons.set(a.id,b);layer.append(b);
      }
      const label=areaDisplayName(a);b.lastElementChild.textContent=label;
      localized(b,tr('Открыть папку «{name}»','Open folder “{name}”',{name:label}));
      b.style.setProperty('--folder-tint',a.color);
      const ratio=folderMetric?.(a.id)?.ratio;
      b.classList.toggle('has-progress',Number.isFinite(ratio));
      if(Number.isFinite(ratio)){
        const progress=Math.round(ratio*100);
        b.style.setProperty('--folder-progress',progress+'%');
        b.title+=' · '+progress+'%';
      }
    }
    for(const [id,b] of buttons) if(!keep.has(id)){b.remove();buttons.delete(id)}
    if(current) {
      const live=next.areas.find(a=>a.id===current.id);
      if (live && projected.owners.has(live.id)) {current=live;renderPanel()}
      else close();
    }
  }
  function sync(graph) {
    if (!visible || !projection || !buttons.size) return;
    const links=graph.view?.links!==false && !graph.view?.manualLayout;
    if(links!==showLinks){showLinks=links;body.classList.toggle('hide-links',!links)}
    const {x,y,zoom}=graph.camera;
    const moving=graph.folderSelection;
    const selected=graph.drag?.preview ? graph.drag.previewAreas : graph.selectedAreaIds;
    const key=[x,y,zoom,graph.width,graph.height,moving?.dx,moving?.dy].join('/');
    const moved=key!==cameraKey || movingAreas!==moving?.areaIds;
    const selectionChanged=!cameraKey || selectedAreas!==selected || selectedCount!==selected?.size;
    if(!moved && !selectionChanged)return;
    cameraKey=key;
    movingAreas=moving?.areaIds;
    selectedAreas=selected;selectedCount=selected?.size;
    for (const folder of projection.markers) {
      const b=buttons.get(folder.id),p=folder.anchor || {x:0,y:0};
      if(selectionChanged)b.classList.toggle('is-selected',!!selected?.has(folder.id));
      if(!moved)continue;
      const offset=moving?.areaIds.has(folder.id)?moving:null;
      b.classList.toggle('is-moving',!!offset);
      const left=(p.x+(offset?.dx??0)-x)*zoom+graph.width/2,top=(p.y+(offset?.dy??0)-y)*zoom+graph.height/2;
      b.hidden=left< -65 || top< -35 || left>graph.width+65 || top>graph.height+35;
      if(!b.hidden)b.style.transform='translate('+left+'px,'+top+'px) translate(-50%,-50%)';
    }
  }
  function highlight(found) {
    matches=found;matchedAreas=new Set();
    const anchors=[];
    if(found?.size && buttons.size) {
      const byId=new Map(space.areas.map(a=>[a.id,a]));
      for (const n of space.notes) if(found.has(n.id) && projection.owners.has(n.areaId)) {
        for(let a=byId.get(n.areaId);a && !matchedAreas.has(a.id);a=byId.get(a.parentId))matchedAreas.add(a.id);
      }
    }
    for(const [id,b] of buttons){
      b.classList.toggle('is-match',matchedAreas.has(id));
      const anchor=projection.owners.get(id)?.anchor;
      if(anchor && matchedAreas.has(id))anchors.push(anchor);
    }
    if(current)surface.highlight(found,matchedAreas);
    return anchors;
  }
  function setVisible(show) {
    if(!show){surface.cancelGesture();finishHeaderDrag()}
    visible=show;updatePresentation();
  }
  function movementLimits() {
    return { right: Math.max(0,stage.clientWidth-panel.offsetWidth), bottom: Math.max(0,stage.clientHeight-panel.offsetHeight) };
  }
  function moveWindow(point,limits) {
    const left=Math.round(Math.max(0,Math.min(limits.right,point.left)));
    const top=Math.round(Math.max(0,Math.min(limits.bottom,point.top)));
    panel.style.left=left+'px';
    panel.style.top=top+'px';
    panel.style.right='auto';
    return {left,top};
  }
  function placeWindow() {
    if(headerDrag || !current || panel.hidden)return;
    const point=windowPositions.get(space)?.get(current.id);
    if(point && !docked)moveWindow(point,movementLimits());
    else for(const key of ['left','right','top'])panel.style.removeProperty(key);
  }
  const observer=new ResizeObserver(placeWindow);
  observer.observe(stage);
  function finishHeaderDrag(event) {
    if(!headerDrag)return;
    const drag=headerDrag;
    const target=event && drag.active && tabs.drop({x:event.clientX,y:event.clientY},current.id);
    headerDrag=null;
    tabs.drop(null,current.id);
    panel.classList.remove('is-moving-window');
    if(header.hasPointerCapture(drag.pointer))header.releasePointerCapture(drag.pointer);
    if(target){placeWindow();tabs.pin(current.id,target.before)}
    else if(event && drag.point){
      let positions=windowPositions.get(space);
      if(!positions)windowPositions.set(space,positions=new Map());
      positions.set(current.id,drag.point);
    }else if(drag.active)placeWindow();
  }
  header.addEventListener('pointerdown',event=>{
    if(docked || !tabs || headerDrag || !event.isPrimary || event.button!==0 ||
       event.target.closest('button,input,select,a'))return;
    const rect=panel.getBoundingClientRect(),bounds=stage.getBoundingClientRect();
    headerDrag={pointer:event.pointerId,x:event.clientX,y:event.clientY,
      left:rect.left-bounds.left,top:rect.top-bounds.top,limits:movementLimits()};
    header.setPointerCapture(event.pointerId);
  });
  header.addEventListener('pointermove',event=>{
    const drag=headerDrag;
    if(drag?.pointer!==event.pointerId)return;
    const dx=event.clientX-drag.x,dy=event.clientY-drag.y;
    if(!drag.active && Math.hypot(dx,dy)<5)return;
    drag.active=true;
    panel.classList.add('is-moving-window');
    drag.point=moveWindow({left:drag.left+dx,top:drag.top+dy},drag.limits);
    tabs.drop({x:event.clientX,y:event.clientY},current.id);
  });
  header.addEventListener('pointerup',event=>{if(headerDrag?.pointer===event.pointerId)finishHeaderDrag(event)});
  for(const type of ['pointercancel','lostpointercapture'])header.addEventListener(type,event=>{
    if(headerDrag?.pointer===event.pointerId)finishHeaderDrag();
  });
  window.addEventListener('blur',()=>finishHeaderDrag());
  document.addEventListener('keydown',event=>{
    if(event.key!=='Escape' || !headerDrag)return;
    event.preventDefault();event.stopPropagation();finishHeaderDrag();
  },true);
  let groupHover=null;
  function groupTarget(x,y) {
    const target=Number.isFinite(x) && buttons.size ? document.elementFromPoint(x,y)?.closest('[data-folder-target]') : null;
    if(groupHover!==target){
      groupHover?.classList.remove('group-over');target?.classList.add('group-over');groupHover=target;
    }
    return target;
  }
  function fileDrop(e) {
    const target=e.target.closest('[data-folder-target]');
    if(!target || !e.dataTransfer?.types.includes('Files'))return;
    e.preventDefault();e.stopPropagation();
    if(e.type==='drop'){target.classList.remove('file-over');const items=[...e.dataTransfer.files];if(items.length)files(target.dataset.folderTarget,items,surface.pointAt(e.clientX,e.clientY,target.dataset.folderTarget))}
    else {e.dataTransfer.dropEffect='copy';target.classList.add('file-over')}
  }
  for(const host of [layer,panel]){
    host.addEventListener('dragover',fileDrop);host.addEventListener('drop',fileDrop);
    host.addEventListener('dragleave',e=>{const t=e.target.closest('[data-folder-target]');if(!t?.contains(e.relatedTarget))t?.classList.remove('file-over')});
  }
  return {layer,panel,open,close,update,sync,highlight,setVisible,groupTarget,pointAt:surface.pointAt,center:surface.center,fit:surface.fit,
    freePoint:(id=current?.id)=>surface.freePoint(id,space),get id(){return current?.id},get docked(){return docked},
    get markers(){return projection?.markers || []},
    owner:id=>projection?.owners.get(id)};
}
