import { Graph } from './graph.js';
import { initTheme } from './theme.js';
import { createMapCameraMemory } from './map-camera-memory.js';
import { playNoteTransition, cancelNoteTransition, returnToNoteMap } from './note-transition.js';
import { mountMapReading, readingFragments } from './map-reading.js';
import { mountMapRoutes } from './map-routes.js';
import { mountStageControls } from './stage-controls.js';
import { openStageRemoval } from './stage-removal.js';
import { resolveMapMetrics, openMetricPicker, drawAreaMetric, drawNoteMetric } from './map-metrics.js';
import { areaDisplayName, areaPath, createArea, moveArea, descendantAreaIds, placeAreaNotes, releaseGridNotes, moveAreaGrid, isMapFolder } from './areas.js';
import { suggestGrid, slotAt } from './map-slots.js';
import { DEFAULT_GRID_SPACING, MAX_GRID_SPACING, MIN_GRID_SPACING, fullGridIds, gridRowSpacing, gridSpacing, inSlot, isPinned } from './area-grid.js';
import { rememberMapAction, lastMapAction, applyImportLayout, arrangeFolderContents, trackMapLayoutMotion, resizeGridWithHistory, reorderStageWithHistory, insertStageWithHistory, deleteStageWithHistory, deleteAreaWithHistory, editMapInk, deleteMapInk, groupMapItems, ungroupMapItems, moveMapGroup, transferMapItems, undoMapAction } from './map-history.js';
import { mountMapInk } from './map-ink.js';
import { areaPicker } from './area-picker.js';
import { noteLinkPicker } from './note-link-picker.js';
import { mountAreaDrag } from './area-drag.js';
import { mountMapFolders } from './map-folders.js';
import { mountLinkedHover } from './linked-hover.js';
import { listFolderPath,updateFolderPath } from './folder-path.js';
import { mountQuickLook } from './quick-look.js';
import { forgetFolderPreferences } from './folder-preferences.js';
import { areaMoveKeepsGroups, projectMapFolders } from './map-folder-model.js';
import { planFolderStackLayout } from './folder-layout.js';
import { migrateContourFolders } from './folder-migration.js';
import { mountSidebarTree, sidebarRows } from './sidebar-tree.js';
import { mountSidebarWidth } from './sidebar-width.js';
import { openExtensions, dismissExtensions } from './extensions.js';
import { supportsNoteCommand } from './extension-manifest.js';
import { applyExtensionNoteRequest } from './extension-notes.js';
import { openAppearance } from './appearance.js';
import { paintIcons, icon, drawAtlas } from './art.js';
import { newLibrary, readLibrary, serializeLibrary, blankWorkspace, isFolderSpace, demoWorkspace, translateDemoSamples, createNote, colors, validSpaceName } from './data.js';
import { CatalogRecords } from './catalog-records.js';
import { spaceTitle, localFallback, catalogWithStartupFolder, folderEntry, readSpaceFolder, createSpaceFolder, saveSpaceFolder, recoverProtectedPatch, restoreSpaceCopy } from './workspace-storage.js';
import { createWorkspaceActivity } from './workspace-activity.js';
import { serverProtectionDetail, serverProtectionResult } from './space-protection.js';
import { noteTransferChoice, openCreateSpace, openSpaceManager } from './workspace-ui.js';
import { compareIncoming, commitIncoming, commitPreparedMerge, preservesOpenNote } from './workspace-reconcile.js';
import { NoteHistorySessions } from './note-history-sessions.js';
import { openWorkspaceConflicts, dismissWorkspaceConflicts } from './workspace-conflicts.js';
import { conflictDeferrals } from './conflict-deferral.js';
import { openWorkspaceServer, dismissWorkspaceServer, openSyncDevices, openServerBackups } from './workspace-server-ui.js';
import { rememberServerAddress } from './server-address.js';
import { createEditorSaveStatus, mountWorkspaceStatus } from './workspace-status.js';
import { bindStaticTranslations, getLanguage, setLanguage, setLanguagePacks, tr } from './i18n.js';
import { isMacPlatform, primaryCommand, shortcutLabel, shortcutAria } from './shortcuts.js';
import { deleteNotes } from './note-deletion.js';
import { deleteTreeSelection } from './tree-deletion.js';
import { moveMapSelection } from './map-selection-move.js';
import { isProtectedNote, protectedNoteTitle, openNoteSession } from './note-vault.js';
import { searchNoteTypeLabel } from './search-filters.js';
import { noteTags } from './note-tags.js';
import { appearanceOf, iconSvg } from './icons/node-art.js';
import { mountNoteTabs } from './note-tabs.js';
import { createTabMemory, distinguishTabs } from './tab-memory.js';
import { mountReadingMode } from './reading-mode.js';
import { mountTabTransfer } from './tab-transfer.js';
import { mountWorkspaceTasks } from './workspace-tasks.js';
import { configureTitleSpoilers } from './note-title-particles.js';
import { mapNoteColor } from './map-palette.js';
import { noteImportAction, planNoteImport } from './note-import.js';
import { openWorkspaceNoteExport, dismissWorkspaceNoteExport } from './workspace-note-export.js';
import { createQuickEntry, quickNotePatch } from './quick-note.js';
import { openQuickNoteCapture, dismissQuickNoteCapture, confirmQuickNoteExit, forgetQuickNoteDrafts,
  quickDraftChanges, quickDraftIds, hasQuickDraft, updateQuickNoteCapturePosition } from './quick-note-capture.js';
import { mountMapQuickEntry } from './map-quick-entry.js';
import { openVaultSettings, openVaultPassword, showVaultUnlock, interruptVaultDialogs } from './vault-ui.js';
import { deviceUnlocks } from './device-unlock.js';
import {concealPasswordField} from './vault-password-field.js';
import { createIdleLock, normalizeIdleMinutes } from './idle-lock.js';
import { showLockScreen } from './lock-screen.js';
import { createAgentSession } from './agent-session.js';
import { agentTaskInfo, applyAgentTaskRequest } from './agent-tasks.js';
import { agentStatus, openAgentPanel } from './agent-panel.js';

const $ = id => document.getElementById(id);
const element = (tag, className, text) => {
  const el=document.createElement(tag);
  if(className)el.className=className;
  if(text!==undefined)el.textContent=text;
  return el;
};
const iconTemplates=new Map();
function iconEl(name){
  if(!iconTemplates.has(name)){
    const template=element('i');template.innerHTML=icon(name);iconTemplates.set(name,template);
  }
  return iconTemplates.get(name).cloneNode(true);
}
function iconButton(name,label,action){
  const b=element('button','icon-button');
  b.append(iconEl(name));b.title=label;b.setAttribute('aria-label',label);b.onclick=action;return b;
}
function button(text,action,style='secondary'){
  const b=element('button','button '+style,text);b.onclick=action;return b;
}
const visibleNoteTitle=title=>title?.trim()||tr('Без названия','Untitled');
let library=newLibrary(), page='map', currentArea=null, selected=null, editor=null, tool='select';
let graph, areaDrag, mapFolders, quickLook, native, ready=false, revision=0, saved=0, pending=null, timer, dirtySince=0, toastTimer, popover=null;
let reading,routes,mapMetrics,routeCamera,stageControls,ink;
let folderOwners=new Map(), inkProjection=null;
let mapSearch=null;
let noteSession=null, openingNote=null, projectProtected=false, policyWrite=null;
let noteHistories;
// Only IDs and native expiry times are kept here. Native code checks the key on every reopen.
let rememberedNotes=new Map(), expiringNote=null;
const rememberedTitles=new Map();
let rememberedTitleTimer, rememberedTitleDeadline=0;
const noteTabsBySpace=new Map();
const tabMemories=new Map();
let traveling=null,readingMode,tabTransfer;
let noteTabs, changingTab=false, tabHandoff=null;
let dismissNoteImport=null;
let mapQuickEntry, quickCaptureId=null;
let idle=null, lockScreen=null, locking=null, lockDuringStartup=false;
const storageKey='videron.library.v1';
const mapCameraMemory=createMapCameraMemory();
let folderSession=null,spaceOperation=null,catalogSnapshot=null,startupNotice='',startupAccessNotice='';
let deferredStartupFolder='';
// Only IDs for the idle timer and lock button. Folder keys stay in the native process.
const suspendedSpaceIds=new Set();
let catalogRecords=null,catalogRevision=null,pendingCatalogPatch=null;
let folderPoll=null,editorMerge=null,notePrivacyChange=null,reviewing=false,syncTimer,closingApp=false;
const deferredConflicts=conflictDeferrals();
const emptyMap=blankWorkspace();
const workspace=()=>folderSession?.data ?? library.spaces[library.active] ?? emptyMap;
function historyRef(record,type=record.type){
  const protection=isProtectedNote(record)?'note':folderSession?.encrypted?'folder':projectProtected?'project':'plain';
  const kind=type==='canvas'||type==='data'||type==='quick'?type:'text';
  return {space:library.active,folder:folderSession?.folder||'',note:record.id,kind,protection};
}
function byId(id){
  if(id==null)return;
  const notes=workspace().notes,index=graph?.nodes.get(id)?.index;
  return notes[index]?.id===id?notes[index]:notes.find(n=>n.id===id);
}
function revealedTitleFor(record){
  if(lockScreen || closingApp)return null;
  if(noteSession?.note.id===record.id && noteSession.protected &&
    (!noteSession.expiresAt || noteSession.expiresAt>Date.now()))return noteSession.note.title;
  const remembered=rememberedTitles.get(record.id);
  return remembered && remembered.sealed===record.sealed &&
    (!remembered.deadline || remembered.deadline>Date.now())?remembered.title:null;
}
const concealsTitle=record=>isProtectedNote(record) && revealedTitleFor(record)===null;
function noteTitle(record){
  const title=isProtectedNote(record)?revealedTitleFor(record):record.title;
  return title===null?protectedNoteTitle():visibleNoteTitle(title);
}
function noteTitleElement(tag,record){
  const title=element(tag);
  if(!concealsTitle(record))title.textContent=noteTitle(record);
  else{
    const spoiler=element('span','note-title-spoiler');spoiler.setAttribute('role','img');
    spoiler.setAttribute('aria-label',protectedNoteTitle());title.append(spoiler);
  }
  return title;
}
function scheduleRememberedTitles(){
  let next=Infinity;
  for(const {deadline} of rememberedTitles.values())if(deadline)next=Math.min(next,deadline);
  if(next===rememberedTitleDeadline)return;
  rememberedTitleDeadline=next;
  rememberedTitleTimer??=createIdleLock({onIdle:()=>{
    const expires=Math.max(Date.now(),rememberedTitleDeadline);
    for(const [id,{deadline}] of rememberedTitles)if(deadline && deadline<=expires){
      rememberedTitles.delete(id);rememberedNotes.delete(id);
      document.querySelector('.ap-dialog[open][data-note-id="'+CSS.escape(id)+'"]')?.close();
    }
    rememberedTitleDeadline=0;scheduleRememberedTitles();
    if(ready && !lockScreen)render();
    syncIdle();
  }});
  if(Number.isFinite(next))rememberedTitleTimer.until(next);
  else rememberedTitleTimer.configure(0,false);
}
function forgetRememberedTitles(){
  rememberedTitles.clear();scheduleRememberedTitles();
}
function tabsForSpace(){
  const id=library.active;
  if(!id)return [];
  if(!noteTabsBySpace.has(id))noteTabsBySpace.set(id,[]);
  return noteTabsBySpace.get(id);
}
function tabMemory(){
  if(!tabMemories.has(library.active))tabMemories.set(library.active,createTabMemory());
  return tabMemories.get(library.active);
}
function surfacePoint(){
  return {page,folder:showingMap()?mapFolders?.id??null:currentArea,
    camera:showingMap()?graph.captureCamera():null,scroll:$('list-stage').scrollTop};
}
function recordSurface(){
  if(!ready || !library.active || lockScreen || traveling || spaceOperation || editor || openingNote || changingTab)return;
  tabMemory().record(surfacePoint());
  refreshTravel();
}
function validPoint(point){
  if(point.note)return !!byId(point.note);
  return !point.folder || !!areaById(point.folder);
}
function closedTab(){
  return tabMemory().lastClosed(key=>{
    const id=tabRecordId(key);
    return !tabsForSpace().includes(key) && (isFolderTab(key)?!!areaById(id):!!byId(id));
  });
}
function refreshTravel(){
  if(!ready || !library.active || !noteTabs || lockScreen)return;
  const memory=tabMemory();
  noteTabs.navigation(!!memory.peek(-1,validPoint),!!memory.peek(1,validPoint),!!editor,!!closedTab());
}
function canTravel(){
  return ready && library.active && !traveling && !openingNote && !openingSearch && !editorMerge &&
    !changingTab && !lockScreen && !closingApp && !reviewing && !spaceOperation && !quickCaptureId &&
    !popover && !graph?.drag && !mapFolders?.busy && !ink?.busy &&
    !document.querySelector('.shade,dialog[open],[role="dialog"]:not(.vd-editor)');
}
async function travel(direction){
  if(!canTravel())return;
  const memory=tabMemory(),scope=library.active;
  if(!editor)recordSurface();
  const point=memory.peek(direction,validPoint);
  if(!point)return;
  traveling=point;
  try{
    if(point.note){
      if(editor && noteSession.note.id===point.note){
        const view=memory.view(point.note,byId(point.note).modified,point);
        if(view)editor.restoreView?.(view);
      }else if(editor)await edit(point.note,null,null,{switchFrom:editor});
      else await edit(point.note);
      if(!editor || noteSession.note.id!==point.note)return;
    }else{
      if(editor && !await editor.prepareClose('tab'))return;
      if(scope!==library.active || lockScreen || !validPoint(point))return;
      navigate(point.page,point.page==='map'?null:point.folder);
      if(point.page==='map'){
        graph.resize();
        if(point.folder)showArea(point.folder);
        if(point.camera)graph.restoreCamera(point.camera);
      }else $('list-stage').scrollTop=point.scroll;
    }
    if(scope===library.active && !lockScreen)memory.commit(point);
  }catch(error){reportWriteError(error)}
  finally{
    traveling=null;
    releaseTabHandoff();
    refreshTravel();
  }
}
async function reopenTab(){
  if(!canTravel())return;
  const item=closedTab();
  if(!item)return;
  const {key,position}=item,ids=tabsForSpace();
  ids.splice(Math.min(position,ids.length),0,key);
  await changeNoteTab(key);
  if(tabsForSpace()!==ids)return;
  if(activeTabKey()!==key){
    const index=ids.indexOf(key);
    if(index>=0)ids.splice(index,1);
    tabMemory().close(key,position);
  }else tabMemory().forget(key);
  renderNoteTabs();
}
const noteTabKey=id=>'note:'+id;
const folderTabKey=id=>'folder:'+id;
const isFolderTab=key=>key?.startsWith('folder:');
const tabRecordId=key=>key.slice(isFolderTab(key)?7:5);
function activeTabKey(){
  if(editor && noteSession)return noteTabKey(noteSession.note.id);
  if(showingMap() && mapFolders?.docked)return folderTabKey(mapFolders.id);
  if(page==='area' && currentArea && tabsForSpace().includes(folderTabKey(currentArea)))return folderTabKey(currentArea);
  return null;
}
function renderNoteTabs(){
  if(!noteTabs)return;
  if(!ready || !library.active || lockScreen || closingApp){noteTabs.update([],null);return}
  const ids=tabsForSpace(),records=[];
  for(let i=0;i<ids.length;){
    const key=ids[i],id=tabRecordId(key);
    if(isFolderTab(key)){
      const folder=areaById(id);
      if(!folder){ids.splice(i,1);continue}
      records.push({key,id,title:areaDisplayName(folder),type:'folder',color:folder.color,parent:folder.parentId});
      i++;
      continue;
    }
    const record=byId(id);
    if(!record){ids.splice(i,1);continue}
    const style=appearanceOf(record);
    records.push({key,id,title:noteTitle(record),icon:style.icon,parent:record.areaId,
      color:mapNoteColor(style,areaById(record.areaId)?.color,record.color),
      locked:concealsTitle(record),type:isProtectedNote(record)?null:record.type});
    i++;
  }
  distinguishTabs(records,tab=>areaPath(workspace().areas,tab.parent).map(areaDisplayName),tr('Основная карта','Main map'));
  noteTabs.update(records,activeTabKey());
  refreshTravel();
}
async function openWorkspaceTab(key){
  if(isFolderTab(key))openMapFolder(tabRecordId(key));
  else await edit(tabRecordId(key));
}
function coverTabHandoff(){
  tabHandoff=element('div','note-transition-sheet');
  tabHandoff.setAttribute('aria-hidden','true');
  editor.element.before(tabHandoff);
}
function releaseTabHandoff(){
  if(!editor)readingMode?.exit();
  if(!tabHandoff)return;
  tabHandoff.remove();tabHandoff=null;
  $('shell').inert=!!(editor || editorMerge || spaceOperation || reviewing || activeSearch);
  syncMapVisibility();
}
function rememberTabFocus(root){
  const field=document.activeElement;
  if(!root.contains(field))return;
  const {selectionStart,selectionEnd,selectionDirection}=field;
  const {anchorNode,anchorOffset,focusNode,focusOffset}=getSelection();
  return ()=>{
    if(!field.isConnected || !root.contains(field) || document.querySelector('dialog[open]'))return;
    field.focus({preventScroll:true});
    if(selectionStart!=null)field.setSelectionRange(selectionStart,selectionEnd,selectionDirection);
    else if(root.contains(anchorNode) && root.contains(focusNode)){
      getSelection().setBaseAndExtent(anchorNode,anchorOffset,focusNode,focusOffset);
    }
  };
}
async function changeNoteTab(key,close=false,keepTabFocus=false){
  const id=tabRecordId(key),folder=isFolderTab(key);
  const ids=tabsForSpace(),index=ids.indexOf(key),scope=library.active;
  if(index<0 || changingTab || openingNote || spaceOperation || lockScreen || closingApp || reviewing)return;
  changingTab=true;
  try{
    if(editorMerge)await editorMerge;
    if(scope!==library.active || lockScreen || closingApp)return;
    const active=activeTabKey()===key;
    const inFolderList=folder && page==='area' && currentArea===id;
    if(!close && ((active && !inFolderList) || !(folder?areaById(id):byId(id))))return;
    // Keep the current editor (including the selection and undo stack) alive
    // until the destination actually unlocks.
    if(editor && !close && !folder && isProtectedNote(byId(id))){
      if(editor.canLeave?.()===false)return;
      const previous=editor,restore=rememberTabFocus(previous.element);
      try{await edit(id,null,null,{switchFrom:previous})}
      finally{if(previous===editor && !lockScreen && !closingApp)restore?.()}
      return;
    }
    if(editor && (active || !close)){
      if(!close || ids.length>1)coverTabHandoff();
      if(!await editor.prepareClose('tab'))return;
    }
    if(scope!==library.active || lockScreen || closingApp)return;
    if(close){
      const position=ids.indexOf(key);
      if(position>=0){
        ids.splice(position,1);
        tabMemory().close(key,position);
      }
      if(active && folder){
        if(inFolderList)navigate('map');
        else mapFolders.close();
      }
      renderNoteTabs();
      const next=ids[position]??ids[position-1];
      if(active && next){
        await openWorkspaceTab(next);
        if(keepTabFocus && activeTabKey()===next)noteTabs.focus(next);
      }
      // A click on a background close button must leave the caret in the
      // current editor. Keyboard navigation still follows the adjacent tab.
      else if(next && (keepTabFocus || !editor))noteTabs.focus(next);
      else if(active || keepTabFocus){
        if(page==='tasks')openTasks.focusReturn();
        else if(showingMap())$('graph').focus({preventScroll:true});
        else focusListNote(id);
      }
    }else await openWorkspaceTab(key);
  }catch(error){reportWriteError(error)}
  finally{
    changingTab=false;
    releaseTabHandoff();
    if(!editor)recordSurface();
  }
}
function moveNoteTab(id,before){
  const ids=tabsForSpace(),from=ids.indexOf(id);
  if(from<0 || id===before || lockScreen || changingTab || (before!==null && !ids.includes(before)))return;
  ids.splice(from,1);ids.splice(before===null?ids.length:ids.indexOf(before),0,id);renderNoteTabs();
}
function pinMapFolderTab(id,before){
  if(!ready || !mapFolders.owner(id) || lockScreen || openingNote || changingTab || spaceOperation || reviewing || closingApp)return;
  const key=folderTabKey(id),ids=tabsForSpace();
  tabMemory().forget(key);
  if(!ids.includes(key)){
    const position=ids.indexOf(before);
    ids.splice(position<0?ids.length:position,0,key);
  }else if(before!==undefined)moveNoteTab(key,before);
  renderNoteTabs();
  if(!editor && showingMap() && mapFolders.id===id)mapFolders.open(id);
  else void changeNoteTab(key);
}
function unpinMapFolderTab(id){
  const ids=tabsForSpace(),position=ids.indexOf(folderTabKey(id));
  if(position<0 || editor || lockScreen || spaceOperation)return;
  ids.splice(position,1);
  mapFolders.open(id);
}
const areaById=id=>workspace().areas.find(a=>a.id===id);
const gridRecords=id=>({areas:[areaById(id)],notes:workspace().notes.filter(note=>note.areaId===id)});
const showingMap=()=>page==='map';
let agentPanel=null;
const agentContext=()=>ready && library.active && !lockScreen && !closingApp ?
  {id:library.active,folder:folderSession,space:workspace()} : null;
async function commitAgentDraft(noteId){
  const current=editor;
  if(!current || (noteId && noteSession?.note.id!==noteId))return;
  current.flush?.();
  if(await current.commitDraft?.()===false || editor!==current)throw Error(tr('Закончите редактирование блока и повторите.','Finish editing the block and try again.'));
}
async function persistAgentTasks(changed){
  if(changed.notes.length){
    const ids=new Set(changed.notes);
    dirty({notes:workspace().notes.filter(n=>ids.has(n.id))});
    render();
  }
  await flush();
}
const agents=createAgentSession({bridge:()=>native,context:agentContext,
  canEdit:()=>!spaceOperation && !reviewing && !editorMerge && !notePrivacyChange && !locking,
  commitDraft:commitAgentDraft,persist:persistAgentTasks,
  commitTaskDraft(rootId){
    const id=noteSession?.note.id;
    if(id && agentTaskInfo(byId(id))?.rootId===rootId)return commitAgentDraft(id);
  },
  onChange(s){
    const status=$('agent-session');status.hidden=!s;
    const label=s?agentStatus(s.snapshot.status,s.clientName):'';
    status.querySelector('span').textContent=label;
    status.title=s?[label,s.title].filter(Boolean).join(' · '):'';
    editor?.agentControls?.refresh(s);
    if(!s)agentPanel?.close();else agentPanel?.update();
    syncIdle();
  },
  onLive(){graph?.repaint();editor?.refreshAgentTasks?.(workspace().notes)}
});
function endAgentAccess(){agentPanel?.close();agents.reset()}
function showAgent(rootId,mode){
  if(!agentContext() || !native?.OpenAgentAccess)return;
  agentPanel?.close();
  const record=byId(rootId);
  if(!record || isProtectedNote(record))return;
  const panel=openAgentPanel({rootId,title:noteTitle(record),mode,session:agents,native,onClose(){if(agentPanel===panel)agentPanel=null}});
  agentPanel=panel;
}
async function copyForAgent(id,session){
  const current=agentContext();
  try{
    await commitAgentDraft(id);
    const {copyNoteForAI}=await import('./ai-note-export.js');
    if(!agentContext() || library.active!==current?.id || folderSession!==current.folder || (session && session!==noteSession))return;
    const record=byId(id);
    if(!record || (!session && isProtectedNote(record)))return;
    const exported=await copyNoteForAI(session?.protected?session.note:record);
    if(!agentContext())return;
    notify(exported.images>exported.embedded?tr('Заметка скопирована. Картинки перечислены в тексте.','Note copied. Images are listed in the text.'):
      tr('Заметка скопирована для ИИ.','Note copied for AI.'));
  }catch(error){notify(storageErrorMessage(error))}
}
function agentMenuItems(record,session){
  if(!session && isProtectedNote(record))return [];
  const items=[{icon:'copy',name:tr('Скопировать для ИИ','Copy for AI'),run:()=>void copyForAgent(record.id,session)}];
  if(!isProtectedNote(record)){
    if(agents.current?.rootId===record.id){
      items.push({icon:'agent',name:tr('Текущая сессия агента…','Current agent session…'),run:()=>showAgent(record.id,agents.current?.mode)});
    }else{
      if(native?.OpenPairedAgentAccess)items.push({icon:'agent',name:tr('Передать агенту…','Share with agent…'),run:()=>showAgent(record.id,'external')});
      if(native?.StartAgentRun)items.push({icon:'arrowUpRight',name:tr('Запустить агента…','Run an agent…'),run:()=>showAgent(record.id,'launch')});
    }
  }
  return items;
}
function agentEditorButton(record,session){
  const group=element('div','ve-agent-controls'),b=element('button','ve-agent-trigger'),label=element('span');
  const ai=tr('ИИ','AI'),actions=tr('Действия с ИИ','AI actions');
  b.type='button';b.setAttribute('aria-haspopup','menu');b.append(iconEl('agent'),label);
  b.onclick=()=>menu(b,agentMenuItems(record,session));
  const stop=iconButton('x',tr('Закрыть доступ к заметке','Revoke note access'),()=>{
    if(agents.current?.rootId===record.id && agents.current.mode==='external'){void agents.stop();b.focus()}
  });
  group.append(b,stop);
  function refresh(s){
    const shared=!!s?.grant && s.rootId===record.id && s.mode==='external';
    stop.hidden=!shared;group.classList.toggle('is-shared',shared);
    label.textContent=shared?(s.write?tr('{name} · ведёт задачи','{name} · manages tasks',{name:s.clientName}):tr('{name} · чтение','{name} · read only',{name:s.clientName})):ai;
    b.title=shared?label.textContent:actions;
    b.setAttribute('aria-label',shared?actions+' · '+label.textContent:actions);
  }
  refresh(agents.current);
  return {element:group,refresh};
}
async function manualTaskStatus(rootId,key,status){
  try{
    if(!agentContext() || editorMerge || spaceOperation || notePrivacyChange)return;
    const {changed}=applyAgentTaskRequest(workspace(),rootId,'update_task',{key,status});
    await persistAgentTasks(changed);
  }catch(error){notify(storageErrorMessage(error))}
}
function syncMapVisibility(){
  if(editor || lockScreen || !library.active || document.hidden)quickLook?.close();
  if(ink?.active && (editor || lockScreen || !showingMap()))chooseTool('select');
  const visible=showingMap() && !document.hidden && !editor && !tabHandoff && !lockScreen;
  graph?.setVisible(visible);
  if(lockScreen || !library.active)mapFolders?.close();
  mapFolders?.setVisible(visible);
  if(!visible)mapQuickEntry?.hide();
  syncFolderNavigation();
}
function zoomMap(factor){
  reading?.resume();graph.zoomBy(factor);
}
function rememberMapView(){
  // A route temporarily borrows the camera. Resume the overview it started from.
  if(ready && graph && !lockScreen)mapCameraMemory.remember(mapSearch?.origin.camera ?? routeCamera ?? graph.target ?? graph.camera);
}
function saveMapView(){
  rememberMapView();
  mapCameraMemory.flush();
}
function restoreMapView(){
  const camera=mapCameraMemory.open(library.active);
  if(camera){
    graph.restoreCamera({...camera,zoom:Math.max(graph.minZoom,camera.zoom)});
  }else{
    graph.fit({readable:true});
    // A first visit should open already framed, even when switching from a distant map.
    if(graph.target)graph.restoreCamera(graph.target);
  }
}
const collapsedAreas=new Set(), listSelection=new Set();
const openTasks=mountWorkspaceTasks($('list-stage'),{
  open:(id,target)=>edit(id,null,target),create:()=>addNote(graph.worldCenter(),'checklist')
});
let lastListId=null,listRangeBase=null;
function clearListSelection(){
  listSelection.clear();lastListId=null;listRangeBase=null;
}
const translateStatic=bindStaticTranslations(document);
const spaceActivity=createWorkspaceActivity();
spaceActivity.classList.add('workspace-transition');
const noteActivity=createWorkspaceActivity();
noteActivity.classList.add('workspace-transition','note-opening-activity');
$('shell').after(spaceActivity,noteActivity);

function notify(message,action){
  const toast=$('toast');
  const content=element('span','toast-message');
  content.append(message);
  toast.replaceChildren(content);
  if(action){
    const control=element('button','toast-action',action.label);
    control.type='button';control.title=action.shortcut?shortcutLabel(action.label+' ('+action.shortcut+')'):action.label;
    control.onclick=action.run;toast.append(control);
  }
  const schedule=()=>{
    clearTimeout(toastTimer);
    toastTimer=setTimeout(()=>{
      if(!action||!toast.matches(':hover,:focus-within'))toast.hidden=true;
    },action?12000:4200);
  };
  toast.onpointerleave=toast.onfocusout=action?schedule:null;
  toast.hidden=false;schedule();
}
let storageState='local';
const storageIndicator=mountWorkspaceStatus({
  onReview:reviewPendingChanges,
  onManage:()=>{if(ready&&!lockScreen)void serverSettings()},
  onRetry:()=>folderSession?.needsProtection?protectSpace():syncNow(folderSession).catch(error=>notify(storageErrorMessage(error))),
  onRetrySave:()=>flush().catch(reportWriteError),
  onRequirePostQuantum:async ({folder,address,enabled})=>{
    const session=folderSession;
    const current=()=>session && session===folderSession && session.folder===folder && session.connection?.address===address && !lockScreen && !closingApp;
    if(!current())return;
    try{
      await native.SetServerRequirePostQuantum(folder,enabled,address);
      if(!current())return;
      clearServerStatus(session);
      session.connection={...session.connection,requirePostQuantum:enabled,keyExchange:'',tlsVersion:'',postQuantum:false};
      status();
      const info=await native.ServerConnection(folder).catch(()=>null);
      if(!current())return;
      if(info?.address===address){setServerConnection(session,info);status()}
      if(!session.serverPaused)queueSync(0);
    }catch(error){if(current())notify(storageErrorMessage(error))}
  }
});
function status(state=storageState){
  storageState=state;
  if(state==='failed')editor?.saveStatus.failed();
  const session=folderSession, connection=session?.connection;
  const error=session?.serverError;
  let connectionState='local';
  if(error)connectionState=String(error?.message||error).split('|')[0]==='VD_SERVER_OFFLINE'?'offline':'error';
  else if(connection?.address){
    if(session.serverPaused)connectionState='paused';
    else if(session.exchanging)connectionState='syncing';
    else connectionState=session.serverOnline?'online':'connecting';
  }else if(session && connection===undefined && native?.ServerConnection)connectionState='checking';
  const model={
    conflictPending:!!session?.incoming?.conflict && !reviewing && !lockScreen,
    state:connectionState,storageState:state,folder:session?.folder,encrypted:session?session.encrypted:projectProtected,
    localChanges:(session?.dirtyRevision||0)>saved,uploadState:session?.uploadState,
    address:connection?.address,transport:connection?.transport,lastSync:session?.lastSync||connection?.lastSync,
    keyExchange:connection?.keyExchange,tlsVersion:connection?.tlsVersion,postQuantum:connection?.postQuantum,
    requirePostQuantum:connection?.requirePostQuantum,canSetPolicy:!!native?.SetServerRequirePostQuantum,
    pqBlocked:String(error?.message||error)==='VD_SERVER_POST_QUANTUM_REQUIRED',needsProtection:session?.needsProtection,
    error:error?storageErrorMessage(error):'',canManage:ready&&!!native?.ConnectSpaceServer,
    spaceName:spaceTitle(library.active,session?.link??workspace()),serverProjectDeleted:!!session?.serverProjectDeleted
  };
  const protectedSpace=!!(library.active && model.encrypted),avatar=$('space-avatar');
  const avatarIcon=protectedSpace?'lock':'layers';
  if(avatar.dataset.i!==avatarIcon){avatar.dataset.i=avatarIcon;avatar.innerHTML=icon(avatarIcon)}
  const protectionLabel=$('space-protection-label'),text=protectedSpace?tr('Зашифровано · открыто','Encrypted · unlocked'):tr('Пространство','Space');
  protectionLabel.hidden=!protectedSpace;
  if(protectionLabel.textContent!==text)protectionLabel.textContent=text;
  storageIndicator.update(model);
  editor?.saveStatus?.connection(model);
}
function storageErrorMessage(error){
  const message=String(error?.message||error),[code,...parts]=message.split('|');
  const messages={
    VD_SPACE_PROTECTED_REMOTE:tr('На другом устройстве зашифровали пространство. Введите его пароль, чтобы продолжить синхронизацию.','This space was encrypted on another device. Enter its password to resume sync.'),
    VD_SPACE_PROTECTION_PENDING:tr('Не удалось подтвердить смену защиты. Сохраните новый пароль, восстановите соединение и проверьте синхронизацию.','Could not confirm the change. Keep the new password, reconnect and check sync.'),
    VD_SERVER_PROTECTION_UNSUPPORTED:tr('Для шифрования истории и резервных копий обновите Videron Sync на сервере.','Update Videron Sync on the server to encrypt history and backups.'),
    VD_SERVER_BACKUPS:tr('Сервер не смог подготовить резервные копии. Проверьте свободное место и доступ к папке копий, затем повторите попытку.','The server could not prepare backups. Check available disk space and access to the backup folder, then try again.'),
    VD_SERVER_BACKUP_POLICY_CHANGED:tr('Список резервных копий или настройки сервера изменились. Закройте окно и запустите шифрование заново.','The backup list or server settings changed. Close this window and start encryption again.'),
    VD_DEVICE_UNSUPPORTED:tr('Для управления устройствами обновите Videron Sync на сервере.','Update Videron Sync on the server to manage devices.'),
    VD_DEVICE_RELOGIN:tr('Войдите с паролем сервера, чтобы управлять устройствами.','Sign in with the server password to manage devices.'),
    VD_DEVICE_CURRENT:tr('Чтобы отключить этот компьютер, откройте настройки синхронизации.','Open sync settings to disconnect this computer.'),
    VD_SERVER_CODE:tr('Проверьте код подключения, выданный Videron Sync.','Check the pairing code from Videron Sync.'),
    VD_SERVER_ADDRESS:tr('Проверьте адрес сервера и порт.','Check the server address and port.'),
    VD_SERVER_CERT:tr('Не удалось подтвердить подлинность сервера. Проверьте адрес и сертификат.','Could not verify the server’s identity. Check its address and certificate.'),
    VD_SERVER_POST_QUANTUM_REQUIRED:tr('На этом компьютере для сервера включён обязательный постквантовый обмен ключами. Согласовать его не удалось.','This device requires post-quantum key exchange for this server. The connection could not negotiate it.'),
    VD_SERVER_AUTH:tr('Сервер отклонил данные для входа. Проверьте пароль или код подключения.','The server rejected the credentials. Check the password or pairing code.'),
    VD_SERVER_TICKET:tr('Введите пароль и проверьте подключение ещё раз.','Enter the password and check the connection again.'),
    VD_SERVER_RATE:tr('Слишком много попыток. Подождите и попробуйте ещё раз.','Too many attempts. Wait a moment and try again.'),
    VD_SERVER_PROTOCOL:tr('По этому адресу не найден совместимый сервер Videron Sync.','Could not find a compatible Videron Sync server at this address.'),
    VD_SERVER_OFFLINE:tr('Сервер недоступен. Проверьте адрес и подключение.','Server unavailable. Check the address and connection.'),
    VD_SERVER_SPACE:tr('В папке и на сервере разные пространства. Выберите папку с рабочей копией этого пространства или пустую папку.','The folder and the server contain different spaces. Choose a working copy of this space or an empty folder.'),
    VD_SERVER_EMPTY:tr('Сервер пока пуст. Подключите пространство на первом компьютере.','The server is empty. Connect a space on the first computer.'),
    VD_SERVER_FOLDER:tr('В выбранной папке уже есть файлы. Выберите рабочую папку этого пространства или пустую папку для новой копии.','This folder already contains files. Choose this space’s working folder or an empty folder for a new copy.'),
    VD_PROJECT_NAME:tr('Введите название проекта длиной от 1 до 80 символов.','Enter a project name between 1 and 80 characters.'),
    VD_PROJECT_EXISTS:tr('На сервере уже есть проект с этим названием.','A project with this name already exists on the server.'),
    VD_PROJECT_MISSING:tr('Проект недоступен. Заново откройте список проектов.','This project is unavailable. Reopen the project list.'),
    VD_PROJECT_UNSUPPORTED:tr('Для именованных проектов требуется Videron Sync 0.46 или новее.','Named projects require Videron Sync 0.46 or later.'),
    VD_PROJECT_MANAGEMENT_UNSUPPORTED:tr('Для переименования и удаления проектов обновите Videron Sync до 0.47 или новее.','Renaming and deleting projects requires Videron Sync 0.47 or later.'),
    VD_PROJECT_CHANGED:tr('Проект изменился на другом устройстве. Проверьте его название и подтвердите действие ещё раз.','The project changed on another device. Check its name and confirm the action again.'),
    VD_PROJECT_DELETED:tr('Проект удалён с сервера. Локальные заметки и правки сохранены.','The project was deleted from the server. Your local notes and edits are preserved.'),
    VD_SERVER_RESPONSE:tr('Ошибка сервера.','Server error.'),
    VD_SYNC_PENDING:tr('Ожидаем остальные файлы синхронизации.','Waiting for the remaining sync files.'),
    VD_SPACE_IDENTITY:tr('В папке обнаружено другое пространство. Проверьте подключение.','A different space was found in this folder. Check the connection.'),
    VD_CONFIG:tr('Папка данных недоступна.','The data folder is unavailable.'),
    VD_READ:tr('Не удалось прочитать файл.','Could not read the file.'),
    VD_SPACE_EXISTS:tr('В папке уже есть пространство. Выберите другую папку или откройте существующую.','This folder already contains a space. Choose another folder or open the existing space.'),
    VD_SPACE_MISSING:tr('В этой папке нет файла Videron.space.','This folder has no Videron.space file.'),
    VD_ENCRYPTION_CHANGED:tr('Зашифрованный файл заменён открытым. Проверьте папку. Чтобы открыть именно этот файл, уберите старую ссылку и подключите папку снова.','An unencrypted file replaced the encrypted space. Check the folder. To use this file, remove the existing link and open the folder again.'),
    VD_FOLDER_INVALID:tr('Выберите существующую папку.','Choose an existing folder.'),
    VD_FOLDER_MISSING:tr('Папка не найдена. Проверьте путь и подключение к диску.','Folder not found. Check the path and drive connection.'),
    VD_FOLDER_ACCESS:tr('Нет доступа к папке.','Cannot access this folder.'),
    VD_FOLDER_OPEN:tr('Не удалось открыть папку.','Could not open the folder.'),
    VD_CORRUPT:tr('Повреждён файл хранилища.','The workspace file is damaged.'),
    VD_NOT_LOADED:tr('Сначала откройте хранилище.','Open the workspace first.'),
    VD_INVALID:tr('Некорректный документ Videron.','Invalid Videron document.'),
    VD_WRITE:tr('Не удалось записать файл.','Could not write the file.'),
    VD_UNAVAILABLE:tr('Для разблокировки откройте заметку в настольном приложении.','Open the note in the desktop app to unlock it.'),
    VD_VERSION:tr('Для открытия файла требуется более новая версия Videron.','This file requires a newer version of Videron.'),
    VD_LOCKED:tr('Проект или заметка заблокированы.','The project or note is locked.'),
    VD_CREDENTIALS_REQUIRE_LOCK:tr('Для блока с паролями нужно шифрование заметки.','A password block requires note encryption.'),
    VD_CHANGED:tr('Файл проекта изменился на диске. Изменения не записаны.','The project file changed on disk. Your changes have not been written.')
  };
  return Object.hasOwn(messages,code)?[messages[code],...parts].join(' '):message;
}
function dirty(scope,searchableChange=true){
  if(!ready)return;
  if(mapSearch && searchableChange && (!scope?.spaceId || scope.spaceId===library.active)){
    if(!scope || scope.all || scope.notes===true || (mapSearch.state.area && (scope.areas===true || scope.areas?.length)))mapSearch.watch.update();
    else if(scope.notes?.length)mapSearch.watch.update(scope.notes.map(note=>note.id));
  }
  if(scope?.settings)catalogRecords?.markSettings(scope.settings);
  else if(!scope?.catalogOnly){
    const id=scope?.spaceId??library.active;
    if(folderSession && id===library.active){
      folderSession.records?.mark(scope);
      const alreadyDirty=folderSession.dirtyRevision>saved;
      folderSession.dirtyRevision=revision+1;
      if(!alreadyDirty && folderSession.connection?.address)status();
    }
    else catalogRecords?.markSpace(id,scope);
  }
  revision++;clearTimeout(timer);
  const now=performance.now();dirtySince ||= now;
  timer=setTimeout(()=>flush().catch(reportWriteError),Math.min(320,Math.max(0,1400-(now-dirtySince))));
}
function reportWriteError(error){
  if(storageState!=='failed')status('failed');
  notify(tr('Не удалось сохранить изменения. ','Could not save your changes. ')+storageErrorMessage(error));
}
function acknowledgeCatalog(snapshot,catalog){
  if(catalogRecords){
    catalogRecords=new CatalogRecords(JSON.parse(snapshot),catalog);
    catalogRecords.markAll();
    catalogRevision=null;
    pendingCatalogPatch=null;
  }else catalogSnapshot=snapshot;
}
async function writeCatalog(catalog,{selectSpace=false}={}){
  const startupFolder=selectSpace?'':deferredStartupFolder;
  if(catalogRecords){
    for(;;){
      if(pendingCatalogPatch){
        const head=await recoverProtectedPatch(native,pendingCatalogPatch,catalogRevision,catalog);
        if(head!==null){catalogRevision=head;pendingCatalogPatch=null}
      }
      const retry=!!pendingCatalogPatch;
      const stored=catalogWithStartupFolder(catalog,startupFolder);
      const draft=pendingCatalogPatch??catalogRecords.prepare(stored,catalog);
      if(!draft.patch){draft.commit();return}
      if(catalogRevision===null)catalogRevision=await native.CatalogRevision();
      if(!catalogRevision){
        const snapshot=serializeLibrary(catalogWithStartupFolder(catalog,startupFolder));
        await native.Save(snapshot);
        acknowledgeCatalog(snapshot,catalog);
        return;
      }
      // Replay precisely the unacknowledged patch before including any newer edits.
      pendingCatalogPatch=draft;
      catalogRevision=await native.SaveCatalogPatch(catalogRevision,JSON.stringify(draft.patch));
      draft.commit();pendingCatalogPatch=null;
      if(!retry)return;
    }
  }
  const json=serializeLibrary(catalogWithStartupFolder(catalog,startupFolder));
  if(json===catalogSnapshot)return;
  if(native)await native.Save(json);else localStorage.setItem(storageKey,json);
  catalogSnapshot=json;
}
function flush(){
  editor?.flush?.();
  clearTimeout(timer);
  if(editorMerge)return editorMerge.then(flush,flush);
  if(policyWrite)return policyWrite.then(flush);
  if(pending)return pending;
  if(saved===revision)return Promise.resolve();
  dirtySince=0;
  pending=(async()=>{
    while(saved<revision){
      const latest=revision;
      editor?.saveStatus.writing();
      await noteSession?.flush();
      if(await saveSpaceFolder(native,folderSession))branchSaved(folderSession);
      await writeCatalog(library);
      saved=latest;
    }
    editor?.saveStatus.saved();status('local');
  })().catch(error=>{status('failed');throw error}).finally(()=>{pending=null});
  return pending;
}

async function saveOpenEditor(){
  const current=editor;
  if(!current)return;
  try{
    // Finish the active draft only for an explicit save. Background autosave
    // must leave the formula, shape or paragraph the user is typing intact.
    if(await current.commitDraft?.()===false || editor!==current || lockScreen)return;
    await flush();
  }catch(error){reportWriteError(error)}
}

function hasOpenProtectedContent(){
  return projectProtected || folderSession?.encrypted || noteSession?.protected;
}
function hasRememberedNotes(){
  const now=Date.now();
  for(const [id,deadline] of rememberedNotes)if(deadline && deadline<=now)rememberedNotes.delete(id);
  return rememberedNotes.size>0;
}
function forgetNoteAccess(ids){
  for(const id of ids)rememberedTitles.delete(id);
  scheduleRememberedTitles();
  const keys=ids.filter(id=>rememberedNotes.delete(id));
  return Promise.all(keys.map(id=>native.LockNote(id)));
}
function reconcileQuickNoteDrafts(){
  forgetQuickNoteDrafts(library.active,(id,rememberDraft)=>{
    const record=byId(id);
    if(isProtectedNote(record))return rememberDraft;
    return record?.type!=='quick';
  });
}
function draftProtectionWarning(){
  return tr('После включения защиты несохранённые черновики быстрых заметок будут удалены. Чтобы вернуться к ним, нажмите «Отмена».',
    'Turning on protection will discard unsaved quick note drafts. Choose Cancel to go back to them.');
}
function forgetRemovedNoteAccess(){
  reconcileQuickNoteDrafts();
  for(const [id,entry] of rememberedTitles)if(byId(id)?.sealed!==entry.sealed)rememberedTitles.delete(id);
  scheduleRememberedTitles();
  return Promise.all([
    forgetNoteAccess([...rememberedNotes.keys()].filter(id=>!isProtectedNote(byId(id)))),
    noteHistories.reconcile(library.active,workspace().notes,historyRef)
  ]);
}
function syncIdle(){
  idle?.configure(library.autoLockMinutes,ready && !lockScreen && (hasOpenProtectedContent() || hasRememberedNotes() || suspendedSpaceIds.size>0 || reviewing || !!agents.current));
}
async function setIdleMinutes(minutes){
  const previous=normalizeIdleMinutes(library.autoLockMinutes);
  library.autoLockMinutes=normalizeIdleMinutes(minutes);dirty({settings:['autoLockMinutes']});
  try{await flush();syncIdle()}
  catch(error){library.autoLockMinutes=previous;dirty({settings:['autoLockMinutes']});throw error}
}

// Keep the editor and keys available behind the opaque cover until the last
// encrypted write succeeds. The retry uses the same note even after its editor closed.
function requestLock(expired=null){
  if(!native || (expired && (expired!==noteSession || !expired.expiresAt)))return;
  readingMode?.exit();
  tabTransfer?.cancel();
  if(expired)tabMemory().clearView(expired.note.id);
  else tabMemories.clear();
  document.querySelector('.ap-dialog[open]')?.close();
  dismissNoteImport?.();
  dismissWorkspaceNoteExport();
  forgetQuickNoteDrafts();
  const hadRemembered=rememberedNotes.size>0;
  if(!expired){
    // A full lock also takes precedence if it arrives during a timed note lock.
    expiringNote=null;rememberedNotes=new Map();forgetRememberedTitles();endAgentAccess();
  }else{
    rememberedTitles.delete(expired.note.id);scheduleRememberedTitles();
  }
  storageIndicator.close();
  clearSpacePassphrases(document);
  deferredConflicts.clearDrafts();
  dismissWorkspaceConflicts();dismissWorkspaceServer();
  if(!ready){
    if(!lockScreen){lockDuringStartup=true;void interruptVaultDialogs()}
    return;
  }
  if(lockScreen)return locking;
  if(!expired && !hadRemembered && !hasOpenProtectedContent() && !suspendedSpaceIds.size && !openingNote && !spaceOperation && !policyWrite && !document.querySelector('.vault-dialog'))return;
  ink?.flushText();
  expiringNote=expired;
  saveMapView();
  spaceActivity.setMessage('');
  noteActivity.setMessage('');
  cancelNoteTransition();
  searchLifetime?.abort();
  clearMapSearch();
  dismissExtensions();cancelTransfers();closeMenu();routes?.reset();reading?.hide();mapMetrics=null;lockScreen=showLockScreen();sidebarTree?.clear();syncMapVisibility();syncIdle();
  $('list-stage').replaceChildren();$('selection').replaceChildren();renderNoteTabs();
  let target=null, retryTimer;
  function retry(){
    clearTimeout(retryTimer);
    if(!locking)locking=finish().finally(()=>{locking=null});
    return locking;
  }
  async function finish(){
    try{
      await interruptVaultDialogs();
      if(folderPoll)await folderPoll.catch(()=>{});
      if(spaceOperation)await spaceOperation.catch(()=>{});
      if(openingNote)await openingNote;
      // Failed password changes leave the previous protection policy in place.
      if(policyWrite)await policyWrite.catch(()=>{});
      if(!expiringNote){
        await native.ForgetSuspendedFolderKeys?.();
        await native.ForgetRememberedNotes?.();
        suspendedSpaceIds.clear();
      }
      if(target===null){
        if(!hasOpenProtectedContent() || (expiringNote && (expiringNote!==noteSession || !expiringNote.protected))){
          expiringNote=null;lockScreen.close();lockScreen=null;render();syncIdle();return true;
        }
        target=noteSession?.note.id||'';
      }
      if(editor){if(!await editor.prepareClose())throw new Error('VD_WRITE')}
      else if(noteSession){
        if(!await noteSession.beforeClose())throw new Error('VD_WRITE');
        noteSession=null;
      }
      graph.flushPositions();await flush();
      if(expiringNote){
        await native.LockNote(target);
        rememberedNotes.delete(target);
        if(expiringNote){
          expiringNote=null;lockScreen.close();lockScreen=null;render();syncIdle();
          notify(tr('Срок доступа истёк. Заметка заблокирована.','Access expired. The note is locked.'));
          return true;
        }
      }
      await noteHistories.parkForLock();
      await native.LockSession(target);
      ready=false;$('shell').hidden=true;
      location.reload();
      return true;
    }catch{
      lockScreen.failed(retry);
      retryTimer=setTimeout(retry,10000);
      return false;
    }
  }
  return retry();
}

function applyProjectProtection(write,enabled){
  if(policyWrite)return policyWrite;
  editor?.flush?.();
  graph.flushPositions();
  clearTimeout(timer);
  policyWrite=(async()=>{
    if(pending)await pending;
    const latest=revision;
    if(await saveSpaceFolder(native,folderSession))branchSaved(folderSession);
    const snapshot=serializeLibrary(catalogWithStartupFolder(library,deferredStartupFolder));
    await write(snapshot);acknowledgeCatalog(snapshot,library);
    saved=latest;projectProtected=enabled;
    if(enabled)forgetQuickNoteDrafts();
    await noteHistories.forget('');
    status('local');syncIdle();
  })().finally(()=>{
    policyWrite=null;
    if(saved<revision)timer=setTimeout(()=>flush().catch(reportWriteError),320);
  });
  return policyWrite;
}
async function protectSpace(){
  const session=folderSession, id=library.active;
  const current=()=>ready && !lockScreen && !closingApp && library.active===id && folderSession===session;
  if(!current() || !id || session?.encrypted || spaceOperation)return;
  storageIndicator.close();
  try{
    const info=session && await native.ServerConnection(session.folder);
    if(!current())return;
    const connected=!!info?.address, adopt=connected && !!session.needsProtection;
    let backupPolicy={mode:'',count:0},serverBackups='';
    if(connected && !adopt){
      session.protecting=true;
      try{
        backupPolicy=await changeSpace(()=>native.ServerBackupPolicy(session.folder),
          tr('Проверяем настройки резервных копий на сервере…','Checking server backup settings…'));
      }finally{session.protecting=false}
      if(!current())return;
    }
    const name=spaceTitle(id,session?.link??workspace());
    const detail=adopt
      ?tr('«{name}» уже зашифровано на сервере. Введите пароль пространства. Videron зашифрует эту копию вместе с локальными правками и сверит версии.','“{name}” is already encrypted on the server. Enter the space password to encrypt this copy, including offline edits, and compare versions.',{name})
      :connected
        ?serverProtectionDetail(name,info.address,backupPolicy)
        :session?tr('Карта, заметки и история «{name}» будут зашифрованы в текущей папке. Резервные копии и отключённые серверы не изменятся.','The map, notes and history of “{name}” will be encrypted in this folder. Backups and disconnected servers stay unchanged.',{name})
        :tr('«{name}» будет храниться в отдельной зашифрованной папке Videron на этом устройстве. Остальные пространства сохранят свои настройки.','“{name}” will be stored in its own encrypted Videron folder on this device. Other spaces keep their settings.',{name});
    let warning=false;
    const done=await promptForVault({mode:adopt?'unlock':'set',scope:'space',
      detail:quickDraftIds(id).length?detail+' '+draftProtectionWarning():detail,
      describeError:error=>{
        const code=String(error?.message||error).split('|')[0];
        if(code==='VD_CHANGED')return connected
          ?tr('Пространство или список резервных копий изменились. Закройте окно, дождитесь синхронизации и запустите шифрование заново.','The space or backup list changed. Close this window, wait for sync and start encryption again.')
          :tr('Во время шифрования появились изменения. Повторите попытку.','Changes arrived during encryption. Try again.');
        if(/^VD_(SERVER_|SPACE_|DEVICE_|PROJECT_|SYNC_)/.test(code))return storageErrorMessage(error);
      },
      onSubmit:async({password},showProgress)=>{
        if(!current())throw new Error('VD_CHANGED');
        if(!session){
          const folder=await native.NewProtectedFolder();
          if(!current())throw new Error('VD_CHANGED');
          await createSpace({name,folder,password},id);
          await noteHistories.forget(id);
          return;
        }
        session.protecting=true;
        const steps={
          prepare:tr('Проверяем рабочую копию…','Checking the working copy…'),
          download:tr('Сверяем историю с сервером…','Checking history with the server…'),
          recover:tr('Продолжаем прерванное шифрование…','Resuming encryption…'),
          encrypt:tr('Шифруем заметки и предыдущие версии…','Encrypting notes and previous versions…'),
          verify:tr('Проверяем зашифрованные данные…','Verifying encrypted data…'),
          upload:tr('Передаём зашифрованную историю на сервер…','Sending encrypted history to the server…'),
          backups:tr('Сервер шифрует и проверяет резервные копии…','The server is encrypting and verifying backups…'),
          commit:tr('Завершаем замену локальных файлов…','Finishing the local update…')
        };
        const stop=window.runtime?.EventsOn?.('videron:space-protection',step=>{
          if(current() && Object.hasOwn(steps,step))showProgress(steps[step]);
        });
        try{
          await changeSpace(async()=>{
            if(!current())throw new Error('VD_CHANGED');
            await noteHistories.parkForLock(id);
            const result=await native.ProtectFolderSpace(session.folder,password,session.head,connected,adopt,backupPolicy);
            serverBackups=result.serverBackups;
            noteHistories.folderProtected(id,session.folder);
            session.head=result.head;
            session.encrypted=session.link.encrypted=library.spaces[id].encrypted=true;
            session.incoming=null;session.syncError='';session.needsProtection=false;
            clearServerStatus(session);
            if(connected){session.serverPaused=false;session.connection=undefined;session.uploadState=''}
            deferredConflicts.forget(id);forgetQuickNoteDrafts(id);endAgentAccess();
            warning=result.cleanupPending || result.profilePending;
            try{await writeCatalog(library)}catch{warning=true;dirty({catalogOnly:true})}
            if(!lockScreen){status();syncBadge();syncIdle()}
          });
        }catch(error){
          if(current() && String(error?.message||error)==='VD_SPACE_PROTECTED_REMOTE'){
            session.needsProtection=true;session.serverError=error;status();
          }
          throw error;
        }finally{stop?.();session.protecting=false;queueSync(50)}
      }});
    if(done && !lockScreen && !closingApp)notify(warning
      ?tr('Шифрование включено. Откройте пространство заново, чтобы завершить очистку и проверить подключение.','Encryption enabled. Reopen this space to finish cleanup and check the connection.')
      :connected?serverProtectionResult(serverBackups,backupPolicy.count)
      :tr('Пространство зашифровано на этом компьютере.','Space encrypted on this computer.'));
  }catch(error){if(current())notify(storageErrorMessage(error))}
}
function serverDevices(){
  const session=folderSession;
  if(!session?.connection?.address || lockScreen || closingApp)return;
  openSyncDevices({dialog,native,folder:session.folder,address:session.connection.address,onError:storageErrorMessage,
    onRegistered:()=>{
      if(session!==folderSession || lockScreen || closingApp)return;
      clearServerStatus(session);status();queueSync(0);
    }});
}
function serverBackups(){
  const session=folderSession,sourceId=library.active;
  if(!session?.connection?.address || session.needsProtection || lockScreen || closingApp)return;
  const {folder,serverEpoch,connection}=session;
  const current=()=>ready && !lockScreen && !closingApp && library.active===sourceId && session===folderSession &&
    session.serverEpoch===serverEpoch && !session.needsProtection && !session.protecting && session.connection?.address===connection.address &&
    session.connection?.projectId===connection.projectId;
  function requireCurrent(){if(!current())throw Error(session.serverProjectDeleted?'VD_PROJECT_DELETED':'VD_CHANGED')}
  async function request(task){
    requireCurrent();
    const catalog=await task();
    requireCurrent();
    return catalog;
  }
  openServerBackups({dialog,spaceName:spaceTitle(sourceId,session.link),onError:storageErrorMessage,
    existing:Object.entries(library.spaces).map(([id,space])=>spaceTitle(id,space)),
    load:()=>request(()=>native.ServerBackups(folder)),
    setLimit:(limit,revision)=>request(()=>native.SetServerBackupLimit(folder,limit,revision)),
    create:session.serverPaused?null:revision=>changeSpace(async()=>{
      requireCurrent();
      // Leaving a space tolerates offline edits. A manual backup requires a successful upload.
      await exchangeServer(true);
      if(session.serverError)throw session.serverError;
      if(session.serverPaused || session.uploadState==='pending')throw Error('VD_SYNC_PENDING');
      return request(()=>native.CreateServerBackup(folder,revision));
    }),
    restore:(item,name)=>changeSpace(async()=>{
      const copy=await restoreSpaceCopy(native,library.spaces,session,item,name,current);
      const id=crypto.randomUUID();
      await activateSpace({...library,active:id,spaces:{...library.spaces,[id]:copy.link}},copy);
      if(!lockScreen && !closingApp)notify(tr('Копия открыта. Синхронизация отключена.','Copy opened with sync off.'));
    })
  });
}
function settings(focusProtection=false){
  closeMenu();
  openVaultSettings({
    native,agentSession:agents,
    draftWarning:()=>Object.keys(library.spaces).some(id=>quickDraftIds(id).length)?draftProtectionWarning():undefined,
    onLanguage:chooseLanguage,onExtensions:()=>launchExtensions(),
    focusProtection:focusProtection===true,spaceName:library.active?spaceTitle(library.active,folderSession?.link??workspace()):'',
    folderProtection:folderSession?!!folderSession.encrypted:null,
    onProtectSpace:library.active && (folderSession?!folderSession.encrypted && native?.ProtectFolderSpace:native?.NewProtectedFolder)?protectSpace:null,
    needsProtection:folderSession?.needsProtection,
    onBackups:folderSession?.connection?.address && !folderSession.needsProtection && native?.ServerBackups?serverBackups:null,
    onDevices:folderSession?.connection?.address && native?.ListSyncDevices?serverDevices:null,
    onSeparate:library.active && native?.PickFolder && !folderSession?.encrypted && (folderSession || !native?.NewProtectedFolder)?()=>newSpaceForm(true,true):null,
    available:!!native,protected:projectProtected,canLock:!!folderSession?.encrypted || suspendedSpaceIds.size>0 || hasRememberedNotes(),
    idleMinutes:normalizeIdleMinutes(library.autoLockMinutes),onIdleMinutesChange:setIdleMinutes,
    onEnable:password=>applyProjectProtection(payload=>native.ProtectProject(payload,password),true),
    onChange:(current,password)=>applyProjectProtection(payload=>native.ChangeProjectPassword(payload,current,password),true),
    onDisable:current=>applyProjectProtection(payload=>native.RemoveProjectPassword(payload,current),false),
    onLock:requestLock
  });
}
function closeMenu(){
  const menu=popover;popover=null;
  menu?.dispose?.();menu?.remove();
}
document.addEventListener('pointerdown',event=>{
  if(popover&&!popover.contains(event.target)&&!popover.anchor?.contains(event.target))closeMenu();
});
function menu(anchor, items, {scrollChoices=false}={}){
  if(popover&&popover.anchor===anchor){closeMenu();return}
  closeMenu();
  const box=element('div',scrollChoices?'menu workspace-menu':'menu');box.setAttribute('role','menu');box.anchor=anchor instanceof Element?anchor:null;
  const origin=box.anchor || document.elementFromPoint(anchor.x,anchor.y)?.closest('button,input,[tabindex]') || document.activeElement;
  function dismiss(){closeMenu();if(origin?.isConnected)origin.focus({preventScroll:true})}
  const parents=[];
  function populate(rows,focusItem){
    box.replaceChildren();
    let group=box,resume=null;
    if(scrollChoices){
      group=element('div','workspace-menu-list');group.setAttribute('role','group');box.append(group);
    }
    const level=parents.length?[{icon:'back',name:tr('Назад','Back'),back:true},null,...rows]:rows;
    for(const item of level){
      if(!item){group=box;box.append(element('hr'));continue}
      const b=element('button'),label=element('span','menu-label',item.name);
      b.setAttribute('role',typeof item.checked==='boolean'?(scrollChoices?'menuitemradio':'menuitemcheckbox'):'menuitem');
      if(typeof item.checked==='boolean')b.setAttribute('aria-checked',String(item.checked));
      if(item.disabled)b.disabled=true;
      b.append(iconEl(item.icon),label);
      b.title=item.title||item.name;
      if(item.checked){const c=iconEl('check');c.className='check';b.append(c)}
      if(item.back)b.onclick=back;
      else if(item.children){
        b.setAttribute('aria-haspopup','menu');
        const arrow=iconEl('chevron');arrow.className='check';b.append(arrow);
        b.onclick=()=>{parents.push({rows,item});populate(item.children)};
      }else b.onclick=()=>{dismiss();item.run()};
      group.append(b);
      if(item===focusItem)resume=b;
    }
    place();
    const target=resume || (scrollChoices && box.querySelector('button:enabled[aria-checked=true]')) || box.querySelector('button:enabled');
    target?.focus({preventScroll:true});if(scrollChoices || parents.length || resume)target?.scrollIntoView({block:'nearest'});
  }
  function back(){
    const parent=parents.pop();
    if(parent)populate(parent.rows,parent.item);
  }
  document.body.append(box);popover=box;
  box.onkeydown=e=>{
    const buttons=[...box.querySelectorAll('button:enabled')],index=buttons.indexOf(document.activeElement);
    if(e.key==='ArrowDown'||e.key==='ArrowUp'){
      e.preventDefault();buttons[(index+(e.key==='ArrowDown'?1:buttons.length-1))%buttons.length]?.focus();
    }else if(e.key==='Home'||e.key==='End'){e.preventDefault();buttons.at(e.key==='Home'?0:-1)?.focus()}
    else if(e.key==='ArrowRight' && e.target.getAttribute('aria-haspopup')==='menu'){e.preventDefault();e.target.click()}
    else if((e.key==='ArrowLeft'||e.key==='Escape') && parents.length){e.preventDefault();e.stopPropagation();back()}
    else if(e.key==='Escape'){e.preventDefault();e.stopPropagation();dismiss()}
    else if(e.key==='Tab')dismiss();
  };
  function place(){
    const rect=box.anchor?box.anchor.getBoundingClientRect():{left:anchor.x,bottom:anchor.y};
    box.style.left=Math.max(5,Math.min(rect.left,innerWidth-box.offsetWidth-6))+'px';
    box.style.top=Math.max(5,Math.min(rect.bottom+5,innerHeight-box.offsetHeight-6))+'px';
  }
  box.anchor?.setAttribute('aria-expanded','true');
  box.dispose=()=>{window.removeEventListener('resize',place);box.anchor?.setAttribute('aria-expanded','false')};
  window.addEventListener('resize',place);populate(items);
}
function clearSpacePassphrases(root){
  for(const input of root.querySelectorAll('.space-passphrase input:is([type="password"],[data-vault-secret])')){
    concealPasswordField(input);
    input.value='';input.setCustomValidity('');
  }
}
function dialog(title, dismissible=true, onClose){
  closeMenu();
  const focus=document.activeElement;
  const shade=element('div','shade'),box=element('div','dialog'),heading=element('div','dialog-title');
  box.setAttribute('role','dialog');box.setAttribute('aria-modal','true');box.setAttribute('aria-label',title);
  function close(){clearSpacePassphrases(box);shade.remove();onClose?.();focus?.focus?.({preventScroll:true})}
  heading.append(element('h2','',title));if(dismissible)heading.append(iconButton('x',tr('Закрыть','Close'),close));
  box.append(heading);shade.append(box);document.body.append(shade);
  shade.addEventListener('pointerdown',e=>{if(e.target===shade&&dismissible)close()});
  shade.addEventListener('keydown',e=>{
    if(e.key==='Escape'){e.preventDefault();e.stopPropagation();if(dismissible)close();return}
    if(e.key!=='Tab')return;
    const list=[...box.querySelectorAll('button:enabled,input:enabled,select:enabled')].filter(control=>control.getClientRects().length);
    const i=list.indexOf(document.activeElement);
    if((e.shiftKey&&i===0)||(!e.shiftKey&&i===list.length-1)){
      e.preventDefault();list[e.shiftKey?list.length-1:0]?.focus();
    }
  });
  box.querySelector('button')?.focus();return {box,close};
}
function gridSettingsPanel(anchor,staged){
  closeMenu();
  const title=staged?tr('Настроить дорожку','Stage track settings'):tr('Настроить сетку','Grid settings');
  const box=element('section','dialog stage-settings'),heading=element('div','dialog-title');
  box.setAttribute('role','dialog');box.setAttribute('aria-label',title);
  box.anchor=anchor instanceof Element?anchor:null;
  const focusTarget=box.anchor||$('graph');
  let at=box.anchor?.getBoundingClientRect()||anchor;
  const close=()=>{
    if(popover!==box)return;
    closeMenu();
    (focusTarget.getClientRects().length?focusTarget:$('graph')).focus({preventScroll:true});
  };
  heading.append(element('h2','',title),iconButton('x',tr('Закрыть','Close'),close));box.append(heading);
  box.onkeydown=e=>{if(e.key==='Escape'){e.preventDefault();e.stopPropagation();close()}};
  function place(){
    if(box.anchor?.getClientRects().length)at=box.anchor.getBoundingClientRect();
    const gap=8,w=box.offsetWidth,h=box.offsetHeight,right=(at.right??at.x)+gap,left=(at.left??at.x)-gap-w;
    const x=right+w<=innerWidth-gap?right:left>=gap?left:Math.max(gap,Math.min(innerWidth-gap-w,at.x));
    const y=Math.max(gap,Math.min(innerHeight-gap-h,at.y));
    box.style.left=Math.round(x)+'px';box.style.top=Math.round(y)+'px';
  }
  const observer=new ResizeObserver(place);
  box.dispose=()=>{observer.disconnect();window.removeEventListener('resize',place);box.anchor?.setAttribute('aria-expanded','false')};
  box.anchor?.setAttribute('aria-expanded','true');
  box.followMap=place;
  document.body.append(box);popover=box;observer.observe(box);window.addEventListener('resize',place);
  return {box,close};
}
function gridSpacingField(grid,columns,rows){
  const field=element('fieldset','grid-spacing-field');
  const label=tr('Шаг сетки','Grid spacing');
  const container=grid?field:element('details','grid-spacing-disclosure');
  if(grid)field.append(element('legend','',label));
  else{
    field.setAttribute('aria-label',label);
    container.append(element('summary','',label),field);
    field.addEventListener('invalid',()=>{container.open=true},true);
  }
  function axis(caption,accessibleName,value){
    const controls=element('div','grid-spacing-inputs'),slider=element('input'),number=element('input');
    slider.type='range';number.type='number';number.required=true;
    slider.setAttribute('aria-label',accessibleName);number.setAttribute('aria-label',accessibleName);
    for(const control of [slider,number]){
      control.min=String(MIN_GRID_SPACING);control.max=String(MAX_GRID_SPACING);control.step='1';control.value=String(value);
    }
    slider.oninput=()=>{number.value=slider.value;update()};
    number.oninput=()=>{if(number.validity.valid)slider.value=number.value;update()};
    controls.append(element('span','',caption),slider,number);field.append(controls);
    return {slider,number};
  }
  const horizontal=axis(tr('По горизонтали','Horizontal'),tr('Шаг по горизонтали','Horizontal spacing'),grid?gridSpacing(grid):DEFAULT_GRID_SPACING);
  const vertical=axis(tr('По вертикали','Vertical'),tr('Шаг по вертикали','Vertical spacing'),grid?gridRowSpacing(grid):DEFAULT_GRID_SPACING);
  const preview=element('div','grid-spacing-preview'),sample=element('span','grid-spacing-sample');
  const dots=element('span','grid-spacing-dots'),size=element('span','grid-spacing-size');
  sample.setAttribute('aria-hidden','true');sample.append(dots);
  function update(){
    const c=columns.valueAsNumber,r=rows.valueAsNumber;
    if([horizontal.number,vertical.number,columns,rows].some(n=>!n.validity.valid)){size.textContent='';dots.hidden=true;return}
    dots.hidden=false;
    const {spacing,rowSpacing}=value();
    const spanX=(c-1)*spacing,spanY=(r-1)*rowSpacing;
    const scale=Math.min(.13,105/Math.max(1,spanX),43/Math.max(1,spanY));
    const width=spanX*scale,height=spanY*scale;
    // On a dense grid show a representative set of rows/columns, including both edges.
    const intervalsX=Math.max(1,Math.min(c-1,Math.floor(width/3.5)));
    const intervalsY=Math.max(1,Math.min(r-1,Math.floor(height/3.5)));
    dots.style.backgroundSize=(c===1?4:Math.max(3.1,width/intervalsX))+'px '+(r===1?4:Math.max(3.1,height/intervalsY))+'px';
    dots.style.width=(width+3)+'px';dots.style.height=(height+3)+'px';
    size.textContent=tr('Размер на карте','Map size')+' · '+(c*spacing)+' × '+(r*rowSpacing);
  }
  function value(){return {spacing:horizontal.number.valueAsNumber,rowSpacing:vertical.number.valueAsNumber}}
  columns.addEventListener('input',update);rows.addEventListener('input',update);
  preview.append(sample,size);field.append(preview);update();
  return {field,container,value,slider:horizontal.slider};
}
function areaDialog(area=null,{parentId=null,point=null,startAsGrid=false,startAsFolder=false,focusSpacing=false,anchor=null,stageIndex=null}={}){
  const parent=areaById(parentId);
  const chooseType=!area && !point && !startAsGrid && !startAsFolder;
  const folderTitle=tr('Новая папка','New folder');
  const newGridTitle=parent?tr('Сетка в «{name}»','New grid in “{name}”',{name:areaDisplayName(parent)}):tr('Новая сетка','New grid');
  const d=anchor && area?.grid?gridSettingsPanel(anchor,!!area.grid.stages):
    dialog(area?.grid?tr('Изменить сетку','Edit grid'):area?tr('Изменить папку','Edit folder'):startAsGrid?newGridTitle:folderTitle);
  const form=element('form'),field=element('label','field',tr('Название','Name')),input=element('input');
  input.maxLength=80;input.value=area?.name||'';field.append(input);
  const palette=element('div','palette');let color=area?.color||colors[workspace().areas.length%colors.length];
  for(const [i,value] of colors.entries()){
    const b=element('button','swatch');b.type='button';b.style.setProperty('--dot',value);
    b.setAttribute('aria-label',[tr('Серебристый','Silver'),tr('Синий','Blue'),tr('Охра','Ochre'),tr('Сиреневый','Lilac'),tr('Коралловый','Coral'),tr('Стальной синий','Steel blue'),tr('Песочный','Sand')][i]);
    function update(){b.classList.toggle('chosen',color===value);b.setAttribute('aria-pressed',String(color===value))}
    b.onclick=()=>{color=value;palette.dispatchEvent(new Event('change'))};palette.addEventListener('change',update);update();palette.append(b);
  }
  let areaType=area?.grid?.stages?'track':area?.grid || startAsGrid?'grid':'folder';
  const types=element('div','area-type-options');
  types.setAttribute('role','group');types.setAttribute('aria-label',tr('Создать на карте','Create on the map'));
  const dimensions=element('div','area-grid-dimensions');
  function dimension(label,value){
    const field=element('label','field',label),number=element('input');
    number.type='number';number.min='1';number.max='100';number.step='1';number.required=true;number.value=String(value);
    number.oninput=()=>message.textContent='';
    field.append(number);dimensions.append(field);return number;
  }
  const columns=dimension(tr('Столбцы','Columns'),area?.grid?.cols||6);
  const rows=dimension(tr('Строки','Rows'),area?.grid?.rows||4);
  const spacing=gridSpacingField(area?.grid,columns,rows);
  const message=element('p','area-form-status');message.setAttribute('role','status');
  const stageField=element('fieldset','stage-names'),stageInputs=element('div','stage-inputs');
  stageField.append(element('legend','',tr('Этапы слева направо','Stages from left to right')),stageInputs);
  const stageNames=area?.grid?.stages?.slice()??[];
  function updateStages(){
    const count=columns.valueAsNumber;
    if(areaType!=='track'||!columns.validity.valid)return;
    const fields=[...stageInputs.children];
    for(const field of fields.slice(count))field.remove();
    for(let i=fields.length;i<count;i++){
      const field=element('label'),number=element('span','',String(i+1)),name=element('input');
      name.required=true;name.maxLength=80;name.value=stageNames[i]??tr('Этап ','Stage ')+(i+1);
      name.setAttribute('aria-label',tr('Название этапа ','Stage name ')+(i+1));
      name.oninput=()=>{stageNames[i]=name.value;message.textContent=''};
      field.append(number,name);stageInputs.append(field);
    }
  }
  columns.addEventListener('input',updateStages);
  const submit=element('button','button primary');submit.type='submit';
  function setType(type){
    areaType=type;
    const grid=type==='grid'||type==='track',track=type==='track';
    input.required=!grid;
    input.placeholder=grid?tr('Необязательно','Optional'):tr('Например, Исследования','For example, Research');
    dimensions.hidden=!grid;
    rows.disabled=columns.disabled=!grid;
    spacing.container.hidden=spacing.field.disabled=!grid;
    columns.parentNode.firstChild.textContent=track?tr('Число этапов','Stage count'):tr('Столбцы','Columns');
    rows.parentNode.firstChild.textContent=track?tr('Мест на этапе','Seats per stage'):tr('Строки','Rows');
    stageField.hidden=stageField.disabled=!track;
    columns.dispatchEvent(new Event('input'));
    for(const b of types.children)b.setAttribute('aria-pressed',String(b.dataset.type===type));
    if(!area){
      const title=grid?newGridTitle:folderTitle;
      d.box.querySelector('.dialog-title h2').textContent=title;
      d.box.setAttribute('aria-label',title);
    }
    submit.textContent=area?tr('Сохранить','Save'):grid?tr('Создать сетку','Create grid'):tr('Создать папку','Create folder');
  }
  if(chooseType){
    for(const [type,label,symbol] of [['folder',tr('Папка','Folder'),'folder'],['grid',tr('Сетка','Grid'),'slots']]){
      const b=button(label,()=>setType(type));b.type='button';b.dataset.type=type;b.prepend(iconEl(symbol));types.append(b);
    }
  }
  setType(areaType);
  const actions=element('div','dialog-actions'),cancel=button(tr('Отмена','Cancel'),d.close);cancel.type='button';
  if(area?.grid){
    const remove=button(areaDeleteLabel(area),()=>{d.close();deleteFolder(area)},'area-delete');
    remove.type='button';actions.append(remove);
  }
  actions.append(cancel,submit);
  if(chooseType)form.append(types);
  form.append(field,dimensions,stageField,spacing.container,element('div','nav-label',tr('Цвет','Color')),palette,message,actions);d.box.append(form);
  form.onsubmit=e=>{
    e.preventDefault();if(input.required&&!input.value.trim()){input.focus();return}
    const space=workspace(),r=rows.valueAsNumber,c=columns.valueAsNumber,pitch=spacing.value();
    const stages=areaType==='track'?[...stageInputs.querySelectorAll('input')].map(i=>i.value.trim()):undefined;
    if(stages?.includes('')){message.textContent=tr('Укажите название для каждого этапа.','Give each stage a name.');return}
    const appearance=area?.grid && (input.value.trim()!==area.name || color!==area.color)?{name:input.value.trim(),color}:undefined;
    const resized=area?.grid && (r!==area.grid.rows || c!==area.grid.cols || pitch.spacing!==gridSpacing(area.grid) || pitch.rowSpacing!==gridRowSpacing(area.grid) || JSON.stringify(stages)!==JSON.stringify(area.grid.stages) || !!appearance);
    if(resized && !resizeGridWithHistory(space,area.id,r,c,pitch,stages,appearance)){
      message.textContent=stages?tr('Сначала перенесите заметки с удаляемого этапа или оставьте больше мест на этапе.','Move notes out of removed stages or keep more seats per stage.'):tr('В сетке недостаточно мест для её заметок. Увеличьте число строк или столбцов.','The notes need more slots. Increase the number of rows or columns.');return;
    }
    let result=area;
    if(area){
      if(isMapFolder(area))area.mapFolder=true;
      Object.assign(area,{name:input.value.trim(),color});
    }
    else {
      const origin=point||graph.worldCenter();
      const grid=areaType==='grid'||areaType==='track'?(point?{rows:r,cols:c,x:point.x,y:point.y,...pitch}:
        suggestGrid(r,c,origin,space,pitch)):undefined;
      result=createArea(space,{name:input.value.trim(),color,parentId,grid});
      if(!result)return;
      if(!grid)result.anchor=mapFolders?.owner(parentId)
        ? (point || mapFolders.freePoint(parentId)) : graph.suggestAreaAnchor(origin,parentId);
      if(areaType==='folder'){result.mapStyle='folder';result.folderLayoutVersion=1}
      expandTo(parentId);
    }
    dirty(resized?gridRecords(result.id):{areas:[result]});d.close();render();
    if(!area && result.mapStyle==='folder')openMapFolder(result.id);
    else if(!area&&showingMap())graph.focusArea(result.id);
    if(resized)notify(stages?tr('Дорожка обновлена','Stage track updated'):tr('Настройки сетки сохранены','Grid settings saved'),undoButton());
  };
  const first=Number.isInteger(stageIndex)?stageInputs.children[stageIndex]?.querySelector('input'):null;
  if(focusSpacing)spacing.slider.focus();else{(first||input).focus({preventScroll:true});(first||input).select()}
}
function expandTo(id){
  let changed=false;
  for(const a of areaPath(workspace().areas,id))if(collapsedAreas.delete(a.id))changed=true;
  return changed;
}
function cancelTransfers(){
  graph?.cancelDrag();
  areaDrag?.clear();
  stageControls?.reset();
}
function placeNotes(ids,id,created=false,slot=null,positions=[]){
  if(!ready||editor||openingNote||lockScreen)return false;
  const area=areaById(id);
  if(id!==null&&!area)return false;
  const space=workspace();
  // The folder picker can create a destination before the next projection.
  // The transfer must still include grouped ink, even on this first move.
  const folder=area?.mapStyle==='folder' || mapFolders.owner(id);
  const pickedIds=new Set(ids);
  if(folder && !positions.length && slot==null){
    for(const n of space.notes)if(n.areaId===id)pickedIds.delete(n.id);
    if(!pickedIds.size && !created)return true;
  }
  if(folder || (folderOwners.size && space.notes.some(n=>pickedIds.has(n.id) && mapFolders.owner(n.areaId)))){
    const picked=Array.from(pickedIds);
    const source=byId(positions[0]?.id ?? picked[0]);
    return moveFolderItems({noteIds:picked,targetId:id,sourcePoint:source,
      targetPoint:positions[0] || (!created && folder?mapFolders.freePoint(id):null),slot,created});
  }
  const change=placeAreaNotes(space,ids,id,slot,positions);
  if(!change.ok){
    if(change.reason==='full')notify(area?.grid?.stages?tr('На этапе недостаточно мест для всех выбранных заметок.','This stage needs more free seats for the selected notes.'):tr('В сетке недостаточно свободных мест для выделения.','The grid needs more free slots for this selection.'));
    return false;
  }
  const count=change.after.length;
  if(!count && !created)return true;
  if(count)rememberMapAction(space,{kind:'placement',before:change.before,after:change.after});
  dirty({notes:change.after.map(p=>byId(p.id)),areas:created?[area]:[]});expandTo(id);
  if(!positions.length){graph.select(null);selected=null}
  clearListSelection();
  if(!created && showingMap())renderMapPlacement(change.after);
  else render();
  if(showingMap())$('graph').focus({preventScroll:true});
  if(area?.grid && ids.length===1 && count===2)notify(tr('Заметки поменялись местами','Notes swapped places'),undoButton());
  else if(count && area?.grid?.stages && Number.isInteger(slot))notify(areaDisplayName(area)+' → '+area.grid.stages[slot%area.grid.cols]+' · '+count,undoButton());
  else if(count)notify(area
    ?tr('Перемещено в «{name}» · {count}','Moved to “{name}” · {count}',{name:areaDisplayName(area),count})
    :tr('Перемещено на верхний уровень · {count}','Moved to the top level · {count}',{count}),undoButton());
  return true;
}
function placeArea(id,parentId,point=null){
  const previous=areaById(id)?.parentId??null;
  const space=workspace(),area=areaById(id);
  if(!ready||editor||openingNote||lockScreen||!area)return;
  if(!areaMoveKeepsGroups(space,id,parentId)){
    notify(tr('Переместите связанную группу целиком.','Move the whole group together.'));return false;
  }
  const before={parentId:previous,anchor:area.anchor && {...area.anchor}};
  if(previous!==parentId && !moveArea(space,id,parentId))return false;
  if(point && area.mapStyle==='folder'){
    area.anchor={x:point.x,y:point.y};
    rememberMapAction(space,{kind:'map-folder-position',id,before,after:{parentId,anchor:{...area.anchor}}});
  }else if(previous!==parentId)rememberMapAction(space,{kind:'folder',id,parentId:previous,afterParentId:parentId});
  else return false;
  expandTo(parentId);dirty({areas:[areaById(id)]});render();
  notify(area.grid?tr('Сетка перемещена','Grid moved'):tr('Папка перемещена','Folder moved'),undoButton());
  return true;
}
function saveFolderTransfer(change,area){
  const space=workspace(),noteIds=new Set(change.after.map(item=>item.id)),inkIds=new Set(change.inkAfter.map(item=>item.id));
  dirty({notes:space.notes.filter(item=>noteIds.has(item.id)),mapInk:(space.mapInk || []).filter(item=>inkIds.has(item.id)),areas:area?[area]:[]});
  if(showingMap())renderMapPlacement(change.after);else render();
}
function folderTransferPosition(note){
  if(Number.isFinite(note?.x) && Number.isFinite(note?.y))return note;
  const live=graph?.nodes.get(note?.id);
  return live && Number.isFinite(live.x) && Number.isFinite(live.y)?live:{x:0,y:0};
}
function moveFolderItems({noteIds=[],inkIds=[],targetId=null,sourcePoint,targetPoint,slot=null,created=false}){
  if(!ready || editor || openingNote || reviewing || lockScreen || spaceOperation || closingApp)return false;
  const area=areaById(targetId);
  if(targetId!==null && !area)return false;
  const origin=folderTransferPosition(sourcePoint);
  const dx=targetPoint && sourcePoint ? targetPoint.x-origin.x : 0;
  const dy=targetPoint && sourcePoint ? targetPoint.y-origin.y : 0;
  const change=transferMapItems(workspace(),{noteIds,inkIds,areaId:targetId,dx,dy,slot,positionForNote:folderTransferPosition});
  if(!change.ok){
    if(change.reason==='full')notify(tr('В сетке недостаточно свободных мест для выделения.','The grid needs more free slots for this selection.'));
    if(change.reason==='group-grid')notify(tr('Для рамки с заметками выберите свободное место на карте или в папке.','Choose an open spot on the map or in a folder for the frame and its notes.'));
    return false;
  }
  if(!created && !change.after.length && !change.inkAfter.length)return true;
  expandTo(targetId);
  clearListSelection();
  saveFolderTransfer(change,created?area:null);
  if(change.before.some(item=>item.areaId!==targetId) || change.inkBefore.some(item=>(item.areaId??null)!==targetId))
    notify(area?tr('Перемещено в «{name}»','Moved to “{name}”',{name:areaDisplayName(area)}):tr('Перенесено на карту','Moved onto the map'),undoButton());
  return true;
}
function dropOnFolderMap({fromId,noteIds,inkIds,childIds,sourcePoint,targetId,targetPoint,clientX,clientY}){
  if(!ready || !showingMap() || mapFolders.id!==fromId || editor || openingNote || reviewing || lockScreen || spaceOperation || closingApp)return false;
  if(!targetPoint){
    if(mapFolders.owner(targetId))targetPoint=mapFolders.freePoint(targetId);
    else if(Number.isFinite(clientX) && Number.isFinite(clientY) && document.elementFromPoint(clientX,clientY)===$('graph'))
      targetPoint=graph.world(graph.local({clientX,clientY}));
  }
  if(childIds.length){
    if(targetId===fromId && targetPoint){
      return commitMapSelection({areaIds:new Set(childIds),noteIds:new Set(noteIds),inkIds:new Set(inkIds),
        dx:targetPoint.x-sourcePoint.x,dy:targetPoint.y-sourcePoint.y},fromId);
    }
    if(childIds.length!==1 || noteIds.length || inkIds.length)return false;
    const child=areaById(childIds[0]),anchor=child?.grid ?? child?.anchor;
    const point=anchor && sourcePoint && targetPoint?{x:anchor.x+targetPoint.x-sourcePoint.x,y:anchor.y+targetPoint.y-sourcePoint.y}:targetPoint;
    return placeArea(childIds[0],targetId,point);
  }
  const grid=areaById(targetId)?.grid;
  const slot=grid && targetPoint?slotAt(grid,targetPoint):null;
  return moveFolderItems({noteIds,inkIds,targetId,sourcePoint,targetPoint,slot});
}
function dropFolderItemOnMap(item,clientX,clientY){
  if(!ready || !showingMap() || editor || openingNote || lockScreen || spaceOperation || item.space!==workspace())return;
  const point=graph.world(graph.local({clientX,clientY}));
  if(item.mapSelection){
    const {selection,start}=item.mapSelection;
    commitMapSelection({...selection,dx:point.x-start.x,dy:point.y-start.y});
    return;
  }
  if(item.kind==='notes'){
    moveFolderItems({noteIds:item.ids,sourcePoint:byId(item.ids[0]),targetPoint:point});return;
  }
  placeArea(item.id,null,point);
}
function previewDraggedMapFolder(item,clientX,clientY){
  if(!item){
    const selection=graph.externalFolderSelection;
    graph.externalFolderSelection=null;
    if(selection)graph.previewFolderSelection(selection,0,0);
    return;
  }
  if(!canChangeMapGroup())return;
  const start=item.mapSelection?.start ?? graph.world(graph.local({clientX:item.start.x,clientY:item.start.y}));
  const selection=graph.externalFolderSelection ??= graph.selectedAreaIds.has(item.id)
    ?graph.startFolderSelection():graph.startFolderSelection(new Set([item.id]),new Set(),new Set());
  const point=graph.world(graph.local({clientX,clientY}));
  graph.previewFolderSelection(selection,point.x-start.x,point.y-start.y);
  return {selection,start,mixed:selection.areaIds.size+selection.noteIds.size+selection.inkIds.size>1};
}
function commitMapSelection(selection,folderId=null){
  if(!folderId && !canChangeMapGroup())return false;
  const space=workspace(),change=moveMapSelection(space,selection);
  if(!change)return false;
  change.folderId=folderId;
  rememberMapAction(space,change);
  const notes=new Set(change.notes.map(item=>item.id)),ink=new Set(change.ink.map(item=>item.id));
  dirty({areas:change.entries.map(item=>areaById(item.id)),notes:space.notes.filter(item=>notes.has(item.id)),
    mapInk:space.mapInk?.filter(item=>ink.has(item.id)) ?? []});
  renderMapPlacement(change.notes);
  if(folderId)mapFolders.panel.querySelector('.map-folder-items').focus({preventScroll:true});
  else{
    graph.changeSelection(selection.noteIds,selection.areaIds,selection.inkIds);
    $('graph').focus({preventScroll:true});
  }
  notify(tr('Выделение перемещено','Selection moved'),undoButton());
  return true;
}
function pickForNotes(ids,anchor){
  if(!ready||editor||lockScreen)return;
  const space=workspace(), wanted=new Set(ids), records=space.notes.filter(note=>wanted.has(note.id));
  if(!records.length)return;
  if(popover?.anchor===anchor){closeMenu();return}
  closeMenu();
  const parents=new Set(records.map(note=>note.areaId||null));
  const common=parents.size===1?records[0].areaId||null:undefined;
  const parentId=common||null;
  const complete=(id,created=false)=>{
    closeMenu();
    if(space===workspace())placeNotes(wanted,id,created);
  };
  popover=areaPicker({anchor,title:tr('Переместить заметки','Move notes'),areas:space.areas,
    full:fullGridIds(space,wanted),
    rootLabel:records.some(note=>note.areaId)?tr('На основную карту','To the main map'):null,currentId:common,
    createIn:parentId?areaPath(space.areas,parentId).map(areaDisplayName).join(' / '):'',
    choose:id=>complete(id),create:name=>{
      const area=createArea(space,{name,parentId,color:colors[space.areas.length%colors.length]});
      if(area){
        const x=records.reduce((sum,n)=>sum+n.x,0)/records.length,y=records.reduce((sum,n)=>sum+n.y,0)/records.length;
        area.anchor={x,y};area.mapStyle='folder';area.folderLayoutVersion=1;complete(area.id,true);
      }
    },close:closeMenu});
}
function pickParent(area,anchor){
  closeMenu();
  const space=workspace(), excluded=descendantAreaIds(space.areas,area.id);
  excluded.add(area.parentId||null);
  popover=areaPicker({anchor,title:tr('Переместить в папку','Move to folder'),areas:space.areas,
    rootLabel:tr('Верхний уровень','Top level'), allowed:id=>!excluded.has(id),
    choose:id=>{
      closeMenu();if(space===workspace())placeArea(area.id,id);
    },close:closeMenu});
}
function areaDeleteLabel(area){
  if(area.mapStyle==='folder')return tr('Удалить папку…','Delete folder…');
  if(area.grid?.stages)return tr('Удалить дорожку','Delete stage track');
  return area.grid?tr('Удалить сетку','Delete grid'):tr('Удалить папку…','Delete folder…');
}
function deleteFolder(area){
  const space=workspace(), parent=areaById(area.parentId);
  function remove(){
    if(!ready || lockScreen || editor || openingNote || spaceOperation || reviewing ||
       space!==workspace() || areaById(area.id)!==area)return;
    cancelTransfers();graph.flushPositions();
    if(!deleteAreaWithHistory(space,area.id))return;
    collapsedAreas.delete(area.id);dirty();
    if(currentArea===area.id)navigate(parent?'area':'list',parent?.id||null);
    else render();
    if(showingMap())focusMapSurface(parent?.id);
    const message=area.grid?.stages?tr('Дорожка удалена','Stage track deleted'):
      area.grid?tr('Сетка удалена','Grid deleted'):tr('Папка удалена','Folder deleted');
    notify(message+tr('. Все заметки сохранены.','. All notes were kept.'),undoButton());
  }
  if(area.grid || (!space.notes.some(n=>n.areaId===area.id) && !space.areas.some(a=>a.parentId===area.id))){remove();return}
  const d=dialog(tr('Удалить папку «{name}»?','Delete folder “{name}”?',{name:area.name}));
  const detail=parent?.grid
    ?tr('Заметки займут свободные места в «{name}». Остальные поднимутся выше по дереву.','Notes will take available slots in “{name}”. Any remaining notes move up the tree.',{name:areaDisplayName(parent)})
    :parent ?tr('Содержимое папки перейдёт в «{name}».','The folder contents will move to “{name}”.',{name:areaDisplayName(parent)})
    :tr('Содержимое папки перейдёт на основную карту.','The folder contents will move to the main map.');
  d.box.append(element('p','',detail));
  const actions=element('div','dialog-actions');
  actions.append(button(tr('Отмена','Cancel'),d.close),button(tr('Удалить папку','Delete folder'),()=>{d.close();remove()}));d.box.append(actions);
}
function areaActions(area,anchor){
  if(area.mapStyle==='folder'){
    menu(anchor,[{icon:'folder',name:tr('Открыть на карте','Open on map'),run:()=>openMapFolder(area.id,{locate:true})},
      {icon:'newTextNote',name:tr('Открыть во вкладке','Open in a tab'),run:()=>pinMapFolderTab(area.id)},
      {icon:'list',name:tr('Открыть списком','Open as list'),run:()=>navigate('area',area.id)},
      ...(planFolderStackLayout(workspace(),area)?[{icon:'slots',name:tr('Развести совпавшие заметки','Separate overlapping notes'),run:()=>separateStacks(area)}]:[]),
      {icon:'tiles',name:tr('Упорядочить на карте','Arrange on map'),run:()=>arrangeFolderOnMap(area)},
      {icon:'plus',name:tr('Новая вложенная папка…','New subfolder…'),run:()=>areaDialog(null,{parentId:area.id,startAsFolder:true})},
      {icon:'edit',name:tr('Изменить папку','Edit folder'),run:()=>areaDialog(area)},
      {icon:'folder',name:tr('Переместить папку…','Move folder…'),run:()=>pickParent(area,anchor)},metricAction(area,'area',anchor),null,
      {icon:'trash',name:areaDeleteLabel(area),run:()=>deleteFolder(area)}]);return;
  }
  const items=[{icon:'map',name:tr('Показать на карте','Show on map'),run:()=>showArea(area.id)},
    {icon:'list',name:tr('Открыть списком','Open as list'),run:()=>navigate('area',area.id)},
    {icon:'edit',name:area.grid?.stages?tr('Настроить дорожку…','Stage track settings…'):tr('Изменить сетку','Edit grid'),run:()=>areaDialog(area,{anchor})},metricAction(area,'area',anchor)];
  if(area.parentId || descendantAreaIds(workspace().areas,area.id).size<workspace().areas.length)
    items.push({icon:'folder',name:tr('Переместить в папку…','Move to folder…'),run:()=>pickParent(area,anchor)});
  items.push(null,{icon:'trash',name:areaDeleteLabel(area),run:()=>deleteFolder(area)});
  menu(anchor,items);
}
function showArea(id){
  if(mapFolders?.owner(id)) {openMapFolder(id,{locate:true});return}
  navigate('map',id);graph.resize();graph.focusArea(id);graph.changeSelection(new Set(),id);$('graph').focus({preventScroll:true});
}
function openMapFolder(id,{locate=false}={}){
  if(!ready || lockScreen || editor || openingNote || reviewing || spaceOperation)return;
  if(!showingMap()){navigate('map');locate=true}
  closeMenu();chooseTool('select');reading?.hide();
  const anchor=mapFolders.owner(id)?.anchor;
  if(locate && anchor){
    graph.resize();
    graph.fly(anchor.x,anchor.y,Math.max(.75,graph.zoom));
    expandTo(id);
  }
  mapFolders.open(id);graph.repaint();
}
function presentImportLayout(positions){
  const ids=new Set(positions.map(p=>p.id));
  dirty({notes:workspace().notes.filter(note=>ids.has(note.id))});
  if(!showingMap())navigate('map');
  graph.applyLayoutPositions(positions);
  if(mapFolders.id)render();
  focusMapSurface(mapFolders.id);
}
function displayFolderLayout(change){
  const ids=new Set(change.notes.map(n=>n.id));
  dirty({areas:change.entries.map(entry=>areaById(entry.id)),notes:workspace().notes.filter(n=>ids.has(n.id))},false);
  renderMapPlacement(change.notes);
  if(showingMap() && mapFolders.id===change.folderId){
    mapFolders.fit();
    focusMapSurface(change.folderId);
  }
}
function arrangeFolderOnMap(area){
  if(!ready || !area || area.grid || editor || openingNote || lockScreen || spaceOperation || reviewing || closingApp || areaById(area.id)!==area)return;
  cancelTransfers();graph.flushPositions();
  if(!showingMap() || mapFolders.id!==area.id)openMapFolder(area.id,{locate:true});
  mapFolders.showMap();
  const change=arrangeFolderContents(workspace(),area.id);
  if(!change){
    mapFolders.fit();
    notify(tr('Переставлять нечего','Nothing to rearrange'));
    return;
  }
  displayFolderLayout(change);
  notify(tr('Папка упорядочена','Folder arranged'),undoButton());
}
function separateStacks(area){
  if(!ready || editor || openingNote || lockScreen || spaceOperation || reviewing || closingApp || areaById(area.id)!==area)return;
  cancelTransfers();graph.flushPositions();
  const space=workspace(),plan=planFolderStackLayout(space,area);
  const change=plan && applyImportLayout(space,plan);
  if(!change){notify(tr('Нет заметок, которые нужно переместить','No notes need moving'));return}
  presentImportLayout(change.after);
  openMapFolder(area.id,{locate:true});mapFolders.showMap();mapFolders.fit();
  notify(tr('Заметки упорядочены на карте','Notes arranged on the map'),undoButton());
}
function showHelp(){
  const d=dialog(tr('Управление картой','Map controls')),rows=element('div','shortcuts');
  for(const [label,key] of [
    [tr('Создать заметку','Create a note'),'Ctrl N'],
    [tr('Создать заметку-холст','Create a canvas note'),'Ctrl Shift N'],
    [tr('Отменить перенос или удаление','Undo a move or deletion'),'Ctrl Z'],
    [tr('Поиск с карты','Search from the map'),'Ctrl K'],
    [tr('Поиск из любого редактора','Search from any editor'),'Ctrl Shift F'],
    [tr('Найти в открытой заметке','Find in the current note'),'Ctrl F'],
    [tr('Заменить в открытой заметке','Replace in the current note'),isMacPlatform()?'⌥⌘F':'Ctrl H'],
    [tr('Открыть выбранную заметку','Open the selected note'),tr('Enter или двойной щелчок','Enter or double-click')],
    [tr('Быстрый просмотр заметки','Quick Look for a note'),tr('Пробел, затем ← и →','Space, then ← and →')],
    [tr('Назад и вперёд','Back and forward'),isMacPlatform()?'⌘[ / ⌘]':'Alt ← / →'],
    [tr('Вернуть закрытую вкладку','Reopen closed tab'),'Ctrl Shift T'],
    [tr('Режим сосредоточения','Focus mode'),'F8'],
    [tr('Действия и внешний вид','Actions and appearance'),tr('Правый щелчок','Right-click')],
    [tr('Выбрать заметки и рисунки на карте','Select notes and drawings on the map'),tr('Рамка или Ctrl / Shift + щелчок','Drag a box or Ctrl / Shift + click')],
    [tr('Сгруппировать','Group'),'Ctrl G'],
    [tr('Разгруппировать','Ungroup'),'Ctrl Shift G'],
    [tr('Выделить сетку или дорожку целиком','Select a whole grid or stage track'),tr('Обвести рамкой','Drag a box around it')],
    [tr('Выбрать все заметки и рисунки на карте','Select all notes and drawings on the map'),'Ctrl A'],
    [tr('Удалить выбранные заметки, сетку или дорожку','Delete selected notes, grid or track'),isMacPlatform()?'⌫ / Delete':'Delete'],
    [tr('Переместить заметки в папку','Move notes into a folder'),tr('Потянуть на значок папки или её строку в дереве','Drag onto the folder icon or its sidebar row')],
    [tr('Изменить порядок этапов','Reorder stages'),tr('Потянуть ручку у названия этапа','Drag the handle beside a stage name')],
    [tr('Вставить этап','Insert a stage'),tr('Плюс между заголовками','Plus between stage headings')],
    [tr('Удалить этап','Delete a stage'),tr('Правый щелчок по названию этапа','Right-click its heading')],
    [tr('Изменить шаг сетки','Change grid spacing'),tr('Потянуть правый нижний угол','Drag the bottom-right corner')],
    [tr('Выбор / перемещение','Select / pan'),'V / H'],
    [tr('Рисовать на карте','Draw on the map'),'P'],
    [tr('Связать две заметки','Link two notes'),'L'],
    [tr('Масштаб','Zoom'),tr('+ / − или колесо','+ / − or wheel')],
    [tr('Масштаб 100% / уместить карту','Actual size / fit map'),'0 / F'],
    [tr('Скрыть или показать боковую панель','Toggle sidebar'),'Ctrl + \\']
  ]){
    const row=element('div');row.append(element('span','',label),element('kbd','',shortcutLabel(key)));rows.append(row);
  }
  d.box.append(element('p','',tr('В разделе «Внешний вид» можно задать размер фигуры или оставить его зависимым от содержимого. Частые открытия добавляют мягкое свечение.','In Appearance, choose a fixed shape size or let it grow with the note. Frequently opened notes have a soft glow.')),rows);
}
function changeSpace(work,message){
  if(spaceOperation || !ready || lockScreen || editor || openingNote)return Promise.reject(new Error('VD_LOCKED'));
  if(!dismissQuickNoteCapture())return Promise.reject(new Error(tr('Завершите диктовку и повторите.','Finish dictation and try again.')));
  quickLook?.close();
  ink?.flushText();
  $('shell').inert=true;
  cancelTransfers();graph.flushPositions();
  graph.remaining=0; // Keep the flushed positions stable during the folder picker or password prompt.
  if(message)spaceActivity.setMessage(message);
  spaceOperation=(async()=>{
    if(folderPoll)await folderPoll.catch(()=>{});
    await flush();
    if(folderSession?.protecting)await folderSession.serverPoll?.catch(()=>{});
    else await finishServerWrites();
    if(lockScreen)throw new Error('VD_LOCKED');
    return work();
  })().finally(()=>{
    if(message)spaceActivity.setMessage('');
    spaceOperation=null;$('shell').inert=!!editor;
  });
  return spaceOperation;
}
async function showSpace(next,session){
  mapFolders?.close();
  document.querySelector('.ap-dialog[open]')?.close();
  dismissNoteImport?.();
  dismissWorkspaceNoteExport();
  dismissQuickNoteCapture();
  if(library.active!==next.active || folderSession!==session){
    if(projectProtected || folderSession?.encrypted || !Object.hasOwn(next.spaces,library.active) || library.active===next.active)
      forgetQuickNoteDrafts(library.active);
    if(session?.encrypted)forgetQuickNoteDrafts(next.active);
    rememberedNotes=new Map();forgetRememberedTitles();renderNoteTabs();
    await native?.ForgetRememberedNotes?.();
  }
  endAgentAccess();
  saveMapView();
  if(library.active && !Object.hasOwn(next.spaces,library.active)){
    mapCameraMemory.forget(library.active);forgetFolderPreferences(library.active);
    tabMemories.delete(library.active);noteTabsBySpace.delete(library.active);
  }
  cancelNoteTransition();
  searchLifetime?.abort();
  clearMapSearch();
  dismissExtensions();
  dismissWorkspaceConflicts();
  storageIndicator.close();
  routes.reset();reading.hide();cancelTransfers();closeMenu();
  $('toast').hidden=true;$('toast').replaceChildren();$('list-stage').replaceChildren();
  graph.select(null);graph.setData([],[]);collapsedAreas.clear();clearListSelection();
  library=next;folderSession=session;
  reconcileQuickNoteDrafts();
  await noteHistories.reconcile(library.active,workspace().notes,historyRef);
  suspendedSpaceIds.delete(next.active);
  $('shell').classList.remove('mobile-open');updateSidebarToggle();
  page='map';currentArea=null;selected=null;chooseTool('select');status('local');render();
  graph.resize();restoreMapView();syncIdle();
  queueSync(80);syncBadge();
}
async function activateSpace(next,session=null){
  const previous=folderSession,previousId=library.active;
  try{await writeCatalog(next,{selectSpace:true})}
  catch(error){
    if(session && session!==previous)await native.CloseFolderSpace(session.folder);
    throw error;
  }
  deferredStartupFolder='';
  await showSpace(next,session);
  if(previous && previous!==session){
    if(previous.encrypted && native.SuspendFolderSpace && !lockScreen && !closingApp){
      if(await native.SuspendFolderSpace(previous.folder))suspendedSpaceIds.add(previousId);
      syncIdle();
    }else await native.CloseFolderSpace(previous.folder);
  }
}
function promptForVault(options){
  if(lockScreen || lockDuringStartup || closingApp)return Promise.resolve(false);
  return openVaultPassword({...options,onEnrollmentError:showAccessWarning});
}
function showAccessWarning(message){
  if(ready)notify(message);
  else startupAccessNotice=message;
}
function switchSpace(id){
  if(id===library.active && !deferredStartupFolder)return;
  changeSpace(async()=>{
    const entry=library.spaces[id];
    if(isFolderSpace(entry)){
      const info=await native.InspectSpaceFolder(entry.folder);
      const doc=await readSpaceFolder(native,info,promptForVault,entry);
      if(doc)await activateSpace({...library,active:id,spaces:{...library.spaces,[id]:doc.link}},doc);
    }else if(entry)await activateSpace({...library,active:id});
    else if(id==='demo')await activateSpace({...library,active:id,demoHidden:false,spaces:{...library.spaces,demo:demoWorkspace()}});
  },tr('Переключаем пространство…','Switching spaces…')).catch(error=>notify(storageErrorMessage(error)));
}
async function createSpace({name,folder,password},sourceId,makeCopy=false){
  if(!validSpaceName(name))throw new Error('VD_INVALID');
  await changeSpace(async()=>{
    const migrating=sourceId!==undefined;
    if(migrating && (library.active!==sourceId || !folder || (makeCopy?!folderSession || !password:!!folderSession)))throw new Error('VD_CHANGED');
    const id=migrating && !makeCopy?sourceId:crypto.randomUUID();
    const data={...(migrating?workspace():blankWorkspace()),name:name.trim()};
    let doc=null;
    if(folder){
      const info=await native.InspectSpaceFolder(folder);
      if(folderEntry(library.spaces,info.folder))throw new Error('VD_SPACE_EXISTS');
      doc=await createSpaceFolder(native,info,data,password||'');
    }
    try{await activateSpace({...library,active:id,spaces:{...library.spaces,[id]:doc?.link??data}},doc)}
    catch(error){
      if(!doc)throw error;
      throw new Error(tr('Файл создан. Чтобы подключить его после восстановления записи библиотеки, выберите «Открыть из папки». ',
        'The file was created. Once the library is writable, use “Open from folder” to connect it. ')+storageErrorMessage(error));
    }
  });
}
async function attachSpace(){
  try{
    const path=await native.PickFolder(tr('Выберите папку','Choose a folder'));
    if(!path || lockScreen)return;
    await changeSpace(async()=>{
      const info=await native.InspectSpaceFolder(path),entry=folderEntry(library.spaces,info.folder);
      const id=entry?.[0]??crypto.randomUUID();
      if(id===library.active)return;
      const doc=await readSpaceFolder(native,info,promptForVault,entry?.[1]);
      if(doc)await activateSpace({...library,active:id,spaces:{...library.spaces,[id]:doc.link}},doc);
    },tr('Открываем пространство из папки…','Opening space from folder…'));
  }catch(error){notify(storageErrorMessage(error))}
}
async function deleteSpace(id,deleteFile){
  await changeSpace(async()=>{
    if(!Object.hasOwn(library.spaces,id))throw new Error('VD_CHANGED');
    const current=id===library.active,previous=folderSession;
    if(deleteFile && (!current || !previous))throw new Error('VD_INVALID');
    const removed=library.spaces[id],spaces={...library.spaces};delete spaces[id];
    let next={...library,spaces};
    if(id==='demo')next.demoHidden=true;
    if(current)next=localFallback(next);
    await writeCatalog(next);
    if(deleteFile){
      try{await native.DeleteFolderSpace(previous.folder)}
      catch(error){
        // Keep the link registered if a cloud client replaced the file before confirmation.
        try{await writeCatalog(library)}
        catch{await showSpace(next,null);await native.CloseFolderSpace(previous.folder)}
        throw error;
      }
    }
    forgetQuickNoteDrafts(id);
    deferredConflicts.forget(id);
    await noteHistories.forget(id);
    if(id===deferredStartupFolder)deferredStartupFolder='';
    if(current){
      await showSpace(next,null);
      if(previous && !deleteFile)await native.CloseFolderSpace(previous.folder);
    }else{
      if(isFolderSpace(removed))await native?.CloseFolderSpace(removed.folder);
      suspendedSpaceIds.delete(id);mapCameraMemory.forget(id);forgetFolderPreferences(id);
      tabMemories.delete(id);noteTabsBySpace.delete(id);library=next;render();syncIdle();
    }
  });
}
function newSpaceForm(link=false,requirePassword=false){
  const id=link?library.active:undefined;
  const copy=requirePassword && !!folderSession;
  openCreateSpace({dialog,native,projectProtected,copy,requirePassword,sourceName:link?spaceTitle(id,workspace()):undefined,
    onCreate:options=>createSpace(options,id,copy),onCreated:()=>(link?$('graph'):$('first-note')).focus({preventScroll:true}),onError:storageErrorMessage});
}
function manageSpaces(){
  const entries=Object.entries(library.spaces).map(([id,space])=>({id,name:spaceTitle(id,space),folder:space.folder,
    encrypted:isFolderSpace(space)?space.encrypted:projectProtected,noteCount:space.notes?.length ?? (id===library.active?workspace().notes.length:undefined)}));
  openSpaceManager({dialog,entries,active:library.active,native,onLink:()=>newSpaceForm(true),onDelete:deleteSpace,
    onOpenFolder:folder=>native.OpenFolder(folder),onError:storageErrorMessage});
}
function syncBadge(){
  const b=$('sync-review'),incoming=folderSession?.incoming;
  b.hidden=!incoming || reviewing || !!lockScreen;
  const changed=b.hasAttribute('data-conflict')!==(!b.hidden && !!incoming?.conflict);
  b.toggleAttribute('data-conflict',!b.hidden && !!incoming?.conflict);
  b.textContent=incoming?.conflict?tr('Сравнить версии','Compare versions'):tr('Открыть изменения','Review updates');
  if(changed)status();
}
async function reviewPendingChanges(){
  const session=folderSession;
  if(lockScreen || !session?.incoming || reviewing || session.reviewRequested)return;
  session.reviewRequested=true;
  try{
    if(editor && !await editor.prepareClose())return;
    if(folderPoll)await folderPoll;
    if(session===folderSession && session.reviewRequested && session.incoming && !lockScreen)await pollFolder(true);
  }finally{session.reviewRequested=false}
}
function queueSync(delay=5000){
  clearTimeout(syncTimer);
  if(!native?.PollFolderSpace || !folderSession || closingApp || lockScreen)return;
  syncTimer=setTimeout(()=>{
    void exchangeServer(false).catch(()=>{});
    void checkIncoming().catch(()=>{});
    queueSync();
  },delay);
}
function blockedForMerge(){
  return editor || openingNote || spaceOperation || lockScreen || closingApp || policyWrite || graph?.drag || ink?.busy ||
    routes?.isEditing() || popover || [...document.querySelectorAll('.shade:not(.vs-shade),dialog[open],[role="dialog"]:not(.vs-panel)')]
      .some(dialog=>dialog.getClientRects().length>0);
}
function branchSaved(session){
  if(!session)return;
  session.sendAgain=true;session.uploadState='pending';
  if(session.serverError && Date.now()<session.nextExchange)return;
  session.nextExchange=0;
  if(session.connection?.address && !session.serverPaused && !lockScreen && !closingApp)void exchangeServer(true).catch(()=>{});
}
async function finishServerWrites(){
  const session=folderSession;
  if(!session?.connection?.address || session.serverPaused || session.serverError)return;
  try{
    if(session.serverPoll)await session.serverPoll;
    if(session.sendAgain)await exchangeServer(true,{finalWrite:true});
  }catch{/* The branch is saved in the folder for the next connection. */}
}
function clearServerStatus(session){
  session.serverEpoch=(session.serverEpoch||0)+1;
  Object.assign(session,{serverOnline:false,lastSync:0,serverError:null,exchanging:false,
    serverPoll:null,watching:false,cursor:'',sendAgain:false,nextExchange:0});
}
function setServerConnection(session,info){
  // Read the preference once on opening this working copy. A manual connection
  // stays active for the rest of this visit, including after network outages.
  if(!info?.address){session.serverPaused=false;session.needsProtection=false}
  else if(session.serverPaused===undefined)session.serverPaused=info.autoConnect===false;
  session.connection=info?.address?info:null;
  if(!info?.address)session.uploadState='';
  else if(info.uploadState==='pending' || !session.uploadState)session.uploadState=info.uploadState;
  const name=info?.projectName||session.data.name;
  if(info?.address)session.serverProjectDeleted=false;
  if(session.link.name===name)return;
  // The catalog can display a server-side rename without creating a content
  // revision in the (possibly encrypted) workspace on each device.
  session.link.name=name;
  if(session===folderSession && !lockScreen){
    $('space-name').textContent=$('crumb-space').textContent=name;
    dirty({catalogOnly:true});
  }
}
function serverProjectGone(session){
  const message=storageErrorMessage('VD_PROJECT_DELETED');
  clearServerStatus(session);
  setServerConnection(session,null);
  session.serverProjectDeleted=true;
  if(session===folderSession && !lockScreen){status();notify(message)}
}
function serverLinked(session,info){
  clearServerStatus(session);
  session.serverPaused=false;
  session.uploadState=info?.uploadState;
  setServerConnection(session,info);
  if(info?.address){rememberServerAddress(info.address);session.lastSync=info.lastSync||0;session.serverOnline=!!info.lastSync}
  if(session===folderSession)status();
}
async function syncNow(session){
  if(!session || session!==folderSession || lockScreen || closingApp)return;
  session.serverPaused=false;
  status();
  await flush();
  if(session!==folderSession)return;
  await exchangeServer(true);
  if(session===folderSession)queueSync(100);
}
async function watchServer(session,epoch){
  if(session.watching || !native?.WaitSpaceServerChange)return;
  const current=()=>session===folderSession && session.serverEpoch===epoch && session.connection?.address && !session.serverPaused && !lockScreen && !closingApp;
  session.watching=true;
  try{
    while(current()){
      const since=session.cursor||'';
      const cursor=await native.WaitSpaceServerChange(session.folder,since);
      if(!current() || !cursor)return;
      if(cursor!==since){await exchangeServer(true);void checkIncoming().catch(()=>{})}
    }
  }catch(error){
    if(current()){
      if(String(error?.message||error)==='VD_PROJECT_DELETED')serverProjectGone(session);
      else {session.serverError=error;session.nextExchange=Date.now()+2500;status();queueSync(2600)}
    }
  }finally{if(session.serverEpoch===epoch)session.watching=false}
}
async function exchangeServer(force,{finalWrite=false}={}){
  const session=folderSession;
  if(session?.protecting || session?.needsProtection)return;
  if(session?.serverPoll)return session.serverPoll;
  if(!session || lockScreen || (closingApp && !finalWrite) || (!force && (spaceOperation || Date.now()<(session.nextExchange||0))))return;
  if(session.serverPaused && session.connection!==undefined)return;
  const epoch=session.serverEpoch;
  const current=()=>session===folderSession && session.serverEpoch===epoch && !lockScreen;
  session.serverPoll=(async()=>{
    if(session.connection===undefined){
      const info=await native.ServerConnection(session.folder);
      if(!current())return;
      rememberServerAddress(info?.address);
      setServerConnection(session,info);session.serverError=null;status();
    }
    if(!session.connection?.address || session.serverPaused || !current())return;
    session.exchanging=true;session.serverError=null;status();
    do{
      session.sendAgain=false;
      const cursor=await native.SyncSpaceServer(session.folder);
      if(!current())return;
      if(!cursor){
        session.connection=undefined;session.serverPaused=undefined;clearServerStatus(session);status();return;
      }
      session.cursor=cursor;
      session.lastSync=Date.now();
      session.serverOnline=true;session.serverError=null;
      if(!session.sendAgain)session.uploadState='confirmed';
      // Read the route the authenticated request actually used (including fallback).
      const info=await native.ServerConnection(session.folder).catch(()=>null);
      if(!current())return;
      if(info?.address){setServerConnection(session,info);session.lastSync=info.lastSync||session.lastSync}
    }while(session.sendAgain);
    session.nextExchange=Date.now()+60000;
    if(!closingApp){
      void watchServer(session,epoch);
      if(!spaceOperation)void checkIncoming().catch(()=>{});
    }
  })().catch(error=>{
    if(current() && String(error?.message||error)==='VD_PROJECT_DELETED'){serverProjectGone(session);return}
    if(current()){
      if(String(error?.message||error)==='VD_SPACE_PROTECTED_REMOTE')session.needsProtection=true;
      session.nextExchange=Date.now()+4000;session.serverError=error;
    }
    throw error;
  }).finally(()=>{
    if(session.serverEpoch===epoch){
      session.serverPoll=null;session.exchanging=false;
      if(current())status();
    }
  });
  return session.serverPoll;
}
function checkFolderUpdate(session,knownToken='',force=false){
  if(session.records && native.PrepareFolderMerge && native.CommitFolderMergeChoices){
    return native.PrepareFolderMerge(session.folder,force,knownToken||'');
  }
  return !force && knownToken && native.CheckFolderSpace
    ? native.CheckFolderSpace(session.folder,knownToken)
    : native.PollFolderSpace(session.folder,force);
}
function previewFolderUpdate(session,update){
  return update.prepared?{...update,conflicts:update.conflicts||[]}:compareIncoming(session,update);
}
async function checkIncoming(){
  const session=folderSession,shown=session?.choiceToken;
  if(!shown)return pollFolder(false);
  if(session.rechecking || lockScreen || closingApp)return;
  session.rechecking=true;
  try{
    const fresh=await checkFolderUpdate(session,shown);
    if(session===folderSession && session.choiceToken===shown && fresh.token!==shown){
      dismissWorkspaceConflicts();
      await folderPoll;
      if(session===folderSession)return pollFolder(true);
    }
  }finally{session.rechecking=false}
}
function pollFolder(force){
  const session=folderSession;
  if(folderPoll)return folderPoll;
  if(!session || !ready || lockScreen || closingApp || policyWrite || spaceOperation)return Promise.resolve();
  if(graph?.drag || graph?.pinch || ink?.busy){session.pollAfterGesture=true;return Promise.resolve()}
  session.pollAfterGesture=false;
  let returnToReview=false;
  folderPoll=(async()=>{
    let readHead;
    const readUpdate=(knownToken='',refresh=false)=>{
      readHead=session.head;
      return checkFolderUpdate(session,knownToken,refresh);
    };
    const space=library.active;
    let update=await readUpdate(force?'':session.incoming?.token||'',force);
    for(;;){
      if(session!==folderSession || lockScreen || closingApp)return;
      if(!update.token){session.incoming=null;deferredConflicts.forget(space);return}
      // The native read can finish after the user has started moving a note.
      if(graph?.drag || graph?.pinch || ink?.busy){session.pollAfterGesture=true;return}
      // A save may have finished while the native preview was on its way back.
      // Its local version must still match before we show it or use changedNotes.
      if(readHead!==session.head){update=await readUpdate('',true);continue}
      if(!force && !session.reviewRequested && session.incoming?.conflict && session.incoming.token===update.token &&
          deferredConflicts.matches(space,update.token))return;
      if(!blockedForMerge()){
        // A search can follow conflict-free changes. Leave conflicts for after dismissal.
        const previous=session.incoming;
        if(!force && (activeSearch || openingSearch) && previous?.conflict &&
            previous.token===update.token && previous.revision===revision)return;
        break;
      }
      editor?.flush?.();
      const openId=editor && !openingNote && !pending && saved===revision && !policyWrite && !notePrivacyChange &&
        !spaceOperation && !lockScreen ? noteSession?.note.id : null;
      const previous=session.incoming;
      if(!force && previous?.token===update.token && previous.revision===revision &&
          (!openId || previous.conflict || previous.openId===openId))return;
      if(!update.remote && !update.prepared){
        update=await readUpdate();
        continue;
      }
      const merged=previewFolderUpdate(session,update);
      if(openId && preservesOpenNote(session,merged,openId)){
        graph.remaining=0;
        const write=update.prepared?commitPreparedMerge(native,session,update):commitIncoming(native,session,update,merged,openId);
        editorMerge=write.then(delta=>{refreshOpenSearch(delta);return forgetRemovedNoteAccess()});
        try{await editorMerge}finally{editorMerge=null;$('shell').inert=!!editor}
        session.incoming=null;deferredConflicts.forget(space);
        library.spaces[library.active]=session.link;dirty({catalogOnly:true});render();branchSaved(session);
      }else session.incoming={token:update.token,conflict:merged.conflicts.length>0,revision,openId};
      return;
    }
    cancelTransfers();graph.flushPositions();graph.remaining=0;
    reviewing=true;$('shell').inert=true;syncBadge();
    try{
      await flush();
      if(lockScreen || closingApp || spaceOperation)return;
      if(!update.prepared || readHead!==session.head){
        update=await readUpdate('',true);
        if(lockScreen || closingApp || spaceOperation)return;
        if(readHead!==session.head)throw new Error('VD_CHANGED');
      }
      if(!update.token){session.incoming=null;deferredConflicts.forget(space);return}
      let merged=previewFolderUpdate(session,update),choices;
      session.incoming={token:update.token,conflict:merged.conflicts.length>0,revision};
      if(merged.conflicts.length){
        if(activeSearch || openingSearch || (!session.reviewRequested && deferredConflicts.matches(space,update.token)))return;
        syncIdle();
        session.reviewRequested=false;
        const draft=deferredConflicts.draft(space,update.token);
        session.choiceToken=update.token;
        try{
          choices=await openWorkspaceConflicts({spaceName:session.link.name,conflicts:merged.conflicts,draft,getNote:byId,
            previewSealed:(id,sealed,password)=>native.PreviewSealedNote(id,sealed,password)});
        }finally{session.choiceToken=null}
        if(!choices){
          if(draft.deferred && !lockScreen && !closingApp){
            deferredConflicts.remember(space,update.token,draft);
            returnToReview=true;
          }
          return;
        }
        if(!update.prepared)merged=compareIncoming(session,update,choices);
      }
      if(lockScreen || closingApp || spaceOperation || session!==folderSession)return;
      const delta=update.prepared?await commitPreparedMerge(native,session,update,choices):await commitIncoming(native,session,update,merged);
      refreshOpenSearch(delta);
      // A deliberately discarded local version is no longer an ancestor of
      // the chosen note, even when both versions contain identical passages.
      if(choices?.['setting:notes']==='remote')await noteHistories.forget(library.active);
      else if(choices){
        const rejected=Object.keys(choices).filter(key=>key.startsWith('note:') && choices[key]==='remote');
        if(rejected.length)await noteHistories.forget(library.active,rejected.map(key=>key.slice(5)));
      }
      await forgetRemovedNoteAccess();
      branchSaved(session);
      library.spaces[library.active]=session.link;
      session.incoming=null;deferredConflicts.forget(space);session.nextExchange=0;session.syncError='';
      routes.reset();reading.suspend();closeMenu();
      if(selected && !byId(selected))selected=null;
      if(currentArea && !areaById(currentArea)){page='map';currentArea=null}
      $('toast').hidden=true;render();dirty({catalogOnly:true});
      if(choices)notify(tr('Выбор версий применён','Version choices applied'));
      queueSync(250);
    }finally{reviewing=false;$('shell').inert=!!editor || !!activeSearch;syncIdle()}
  })().catch(error=>{
    if(lockScreen || closingApp || session!==folderSession)return;
    const code=String(error?.message||error).split('|')[0];
    if(code==='VD_CHANGED'){queueSync(350);return}
    if(code==='VD_SYNC_PENDING')return;
    if(session.syncError!==code || force)notify(storageErrorMessage(error));
    session.syncError=code;
  }).finally(()=>{
    folderPoll=null;syncBadge();
    if(returnToReview && session===folderSession && !$('sync-review').hidden)$('sync-review').focus({preventScroll:true});
  });
  return folderPoll;
}
async function serverSettings(){
  let session=folderSession;
  let id=library.active, draft=null;
  const isCurrent=()=>!lockScreen && !closingApp && folderSession===session && library.active===id;
  function requireCurrent(){if(!isCurrent())throw new Error('VD_CHANGED')}
  async function linked(doc){
    try{
      const connection=await native.ServerConnection(doc.folder);
      if(doc===folderSession && !lockScreen)serverLinked(doc,connection);
    }catch(error){
      doc.connection=undefined;notify(storageErrorMessage(error));
    }
    queueSync(100);
  }
  async function copiesFor(ticket){
    requireCurrent();
    const folders=Object.values(library.spaces).filter(isFolderSpace).map(space=>space.folder);
    if(!folders.length || !native.MatchingServerFolders)return [];
    const matches=await native.MatchingServerFolders(ticket,folders);
    requireCurrent();
    return matches.map(folder=>({folder,name:folderEntry(library.spaces,folder)?.[1].name}));
  }
  async function connect(code){
    await changeSpace(async()=>{
      requireCurrent();
      if(!session)throw new Error('VD_CHANGED');
      await native.ConnectSpaceServer(session.folder,code);
      await linked(session);
    });
  }
  try{
    const info=session?await native.ServerConnection(session.folder):null;
    if(!isCurrent())return;
    if(session && session.connection===undefined){setServerConnection(session,info);status()}
    const name=spaceTitle(id,session?.link??workspace());
    const managesActive=projectId=>!!session && !!info?.address && (info.projectId||'')===projectId;
    openWorkspaceServer({dialog,native,folder:session?.folder,folderEncrypted:session?.encrypted,spaceName:name,projectProtected,connection:info?.address?info:null,onError:storageErrorMessage,
      onBackups:!session?.needsProtection && native.ServerBackups?serverBackups:null,
      onDevices:native.ListSyncDevices?serverDevices:null,onProtect:session?.needsProtection?protectSpace:null,
      autoConnect:info?.autoConnect!==false,paused:!!session?.serverPaused,
      onAutoConnectChange:native.SetServerAutoConnect && (async enabled=>{
        requireCurrent();
        await native.SetServerAutoConnect(session.folder,enabled);
        if(!isCurrent() || !session.connection?.address)return;
        session.connection={...session.connection,autoConnect:enabled};
        if(enabled && session.serverPaused){
          session.serverPaused=false;session.nextExchange=0;
          status();queueSync(0);
        }
      }),
      onRenameServerProject:(ticket,projectId,name,expectedName)=>changeSpace(async()=>{
        requireCurrent();
        const updated=await native.RenameServerProject(ticket,projectId,name,expectedName);
        if(managesActive(projectId) && isCurrent()){
          setServerConnection(session,{...session.connection,projectName:updated.projectName});status();
          queueSync(50);
        }
        return updated;
      }),
      onDeleteServerProject:(ticket,projectId,expectedName)=>changeSpace(async()=>{
        requireCurrent();
        await native.DeleteServerProject(ticket,projectId,expectedName);
        if(managesActive(projectId) && isCurrent()){
          // Let the client verify the tombstone against the saved identity
          // before discarding this folder's credentials.
          session.serverPaused=false;
          try{await exchangeServer(true)}catch{queueSync(100)}
        }
      }),
      onFindCopies:copiesFor,
      onPrepareFolder:!session && library.spaces[id]?async(folder,password,ticket)=>{
        requireCurrent();
        folder ||= await native.ManagedServerFolder(ticket);
        requireCurrent();
        await createSpace({name,folder,password},id);
        session=folderSession;
        return session.folder;
      }:null,
      onConnect:connect,
      onNewProject:async(ticket,projectName,path,password)=>{
        requireCurrent();
        if(!draft || draft.id!==id || draft.ticket!==ticket || draft.name!==projectName || draft.path!==path){
          const folder=path || await native.ManagedServerFolder(ticket);
          requireCurrent();
          await createSpace({name:projectName,folder,password});
          id=library.active;session=folderSession;
          draft={id,ticket,name:projectName,path};
        }
        await connect(ticket);
      },
      onMoveFolder:path=>changeSpace(async()=>{
        requireCurrent();
        if(!session)throw new Error('VD_CHANGED');
        const info=await native.InspectSpaceFolder(path),entry=folderEntry(library.spaces,info.folder);
        if(entry?.[0]===id)return session.folder;
        if(entry || info.exists)throw new Error('VD_SPACE_EXISTS');
        const link={...session.link,folder:info.folder};
        const next={...library,spaces:{...library.spaces,[id]:link}};
        const snapshot=serializeLibrary(next);
        const moved=await native.MoveFolderSpace(session.folder,link.folder,snapshot);
        acknowledgeCatalog(snapshot,next);
        const paused=session.serverPaused;
        clearServerStatus(session);
        session={folder:link.folder,link,encrypted:link.encrypted,raw:session.raw,data:session.data,records:session.records,head:session.head,serverPaused:paused};
        await showSpace(next,session);
        if(moved.keptSource)notify(tr('Перенос завершён. Часть файлов осталась в прежней папке.','Move complete. Some files remain in the previous folder.'));
        return link.folder;
      }),
      onJoin:(code,folder,existingOnly=false,report)=>changeSpace(async()=>{
        requireCurrent();
        report?.(tr('Ищем рабочую копию…','Looking for a working copy…'));
        if(!folder){
          const copies=await copiesFor(code);
          folder=copies[0]?.folder || await native.ManagedServerFolder(code);
          requireCurrent();
        }
        let info=await native.InspectSpaceFolder(folder);
        const entry=folderEntry(library.spaces,info.folder);
        let doc=entry?.[0]===id?session:null;
        if((existingOnly || doc || entry?.[1].encrypted) && !info.exists)throw new Error('VD_SPACE_MISSING');
        if(doc?.encrypted && !info.encrypted)throw new Error('VD_ENCRYPTION_CHANGED');
        try{
          requireCurrent();
          if(info.exists && !doc){
            report?.(tr('Открываем рабочую копию…','Opening the working copy…'));
            doc=await readSpaceFolder(native,info,promptForVault,entry?.[1]);
            if(!doc)return false;
          }
          requireCurrent();
          report?.(info.exists ? tr('Синхронизируем рабочую копию…','Syncing the working copy…') :
            tr('Загружаем проект…','Downloading the project…'));
          await native.JoinSpaceServer(code,info.folder);
          requireCurrent();
          report?.(tr('Открываем пространство…','Opening the workspace…'));
          if(!doc){
            info=await native.InspectSpaceFolder(info.folder);
            requireCurrent();
            doc=await readSpaceFolder(native,info,promptForVault,entry?.[1]);
            if(!doc)return {savedFolder:info.folder};
          }
          requireCurrent();
        }catch(error){
          if(doc && doc!==session)await native.CloseFolderSpace(doc.folder);
          throw error;
        }
        if(doc!==session){
          const key=entry?.[0]??crypto.randomUUID();
          await activateSpace({...library,active:key,spaces:{...library.spaces,[key]:doc.link}},doc);
        }
        await linked(doc);
      }),
      onSync:()=>syncNow(session),
      onDisconnect:()=>changeSpace(async()=>{
        if(!isCurrent())throw new Error('VD_CHANGED');
        await native.DisconnectSpaceServer(session.folder);setServerConnection(session,null);clearServerStatus(session);status();
      })
    });
  }catch(error){notify(storageErrorMessage(error))}
}
function spaceMenu(anchor){
  const ids=Object.keys(library.spaces);
  if(!library.demoHidden && !ids.includes('demo'))ids.push('demo');
  const items=ids.map(id=>{
    const space=library.spaces[id];
    return {name:spaceTitle(id,space),title:space?.folder,icon:isFolderSpace(space)?(space.encrypted?'lock':'folder'):projectProtected && space?'lock':id==='demo'?'space':'layers',
      checked:id===library.active,run:()=>switchSpace(id)};
  });
  items.push(null,{name:tr('Создать пространство…','Create space…'),icon:'plus',run:()=>newSpaceForm()});
  if(native?.PickFolder)items.push({name:tr('Открыть из папки…','Open from folder…'),icon:'folder',run:attachSpace});
  if(native && library.active)items.push({name:tr('Защита пространства…','Space protection…'),icon:'lock',run:()=>settings(true)});
  if(native?.ConnectSpaceServer)items.push({name:folderSession?.connection?.address
    ?tr('Настройки синхронизации…','Sync settings…'):tr('Подключиться к серверу…','Connect to server…'),icon:'globe',run:serverSettings});
  items.push(null);
  if(native?.ReadNoteImport && library.active)items.push(importMenuItem());
  if(native?.WriteNoteExport && library.active)items.push({name:tr('Экспорт в Markdown или ZIP…','Export to Markdown or ZIP…'),icon:'export',run:showNoteExport});
  items.push({name:tr('Пространства на этом компьютере…','Spaces on this computer…'),icon:'sliders',run:manageSpaces});
  menu(anchor,items,{scrollChoices:true});
}
function noteImportError(error){
  switch(String(error?.message||error).split('|')[0]){
    case 'VD_IMPORT_FORMAT': return tr('Выберите Markdown, CSV, TSV, Excalidraw или ZIP с такими файлами.','Choose Markdown, CSV, TSV, Excalidraw or a ZIP containing those files.');
    case 'VD_IMPORT_ZIP_NAME_ENCODING': return tr('Не удалось прочитать имена файлов в ZIP. Выберите распакованную папку с заметками или создайте ZIP с именами в UTF-8.',
      'Could not read the file names in this ZIP. Choose the unpacked notes folder or create a ZIP with UTF-8 file names.');
    case 'VD_IMPORT_EMPTY': return tr('В источнике нет подходящих заметок.','This source contains no supported notes.');
    case 'VD_IMPORT_LIMIT': return tr('Источник слишком большой. Разделите его на несколько частей.','This source is too large. Split it into smaller batches.');
    case 'VD_IMPORT_READ': return tr('Не удалось прочитать источник. Проверьте доступ к файлам.','Could not read the source. Check access to its files.');
    default: return storageErrorMessage(error);
  }
}
function showNoteExport(){
  if(!native?.WriteNoteExport || !ready || !library.active || spaceOperation || editor || openingNote || lockScreen || reviewing || closingApp)return;
  const scope=library.active,session=folderSession;
  const encrypted=!!(projectProtected || session?.encrypted);
  const name=spaceTitle(scope,session?.link??workspace());
  const isCurrent=()=>ready && library.active===scope && folderSession===session && !spaceOperation && !lockScreen && !closingApp &&
    encrypted===!!(projectProtected || folderSession?.encrypted);
  const initialArea=page==='area'?currentArea:page==='map'?(mapFolders.id ?? graph.selectedAreaId):null;
  openWorkspaceNoteExport({dialog,native,workspace,folder:session?.folder??'',name,initialArea,encrypted,isCurrent,onError:storageErrorMessage,
    onExported:(folder,result,kind)=>{
      let message=tr('Заметок экспортировано · {count}','Exported notes · {count}',{count:result.notes});
      if(result.images)message+=' · '+tr('изображений {count}','images {count}',{count:result.images});
      if(result.skippedImages)message+=' · '+tr('пропущено изображений {count}','{count} images skipped',{count:result.skippedImages});
      if(result.omittedDrawings)message+=' · '+tr('без графики: {count}','drawings omitted: {count}',{count:result.omittedDrawings});
      const label=kind==='folder'?tr('Открыть папку экспорта','Open export folder'):tr('Показать папку архива','Show archive folder');
      notify(message,{label,run:()=>native.OpenFolder(folder).catch(error=>notify(storageErrorMessage(error)))});
    }});
}
function importMenuItem(){
  return {name:tr('Импорт из Obsidian и файлов…','Import from Obsidian or files…'),icon:'import',run:showNoteImport};
}
async function importMapFolderFiles(areaId,files,point){
  if(!ready || !files?.length || lockScreen || spaceOperation || closingApp)return;
  const space=workspace(), area=areaById(areaId), scope=library.active;
  if(!area)return;
  const current=()=>ready && library.active===scope && workspace()===space && area===areaById(areaId) && !lockScreen && !closingApp && !spaceOperation;
  try{
    const {readMapFolderFiles}=await import('./map-folder-files.js');
    const notes=await readMapFolderFiles(Array.from(files),area,current,point || mapFolders.freePoint(areaId));
    if(!current() || !notes.length)return;
    if(area.grid && !placeAreaNotes({...space,notes:space.notes.concat(notes)},notes.map(n=>n.id),areaId).ok){
      notify(tr('Для этих файлов не хватает свободных мест.','There are not enough free slots for these files.'));return;
    }
    space.notes.push(...notes);
    rememberMapAction(space,noteImportAction({notes,areas:[]}));
    dirty({notes});render();
    notify(tr('Добавлено в папку: {count}','Added to folder: {count}',{count:notes.length}),undoButton());
    await flush();
  }catch(error){if(current())notify(storageErrorMessage(error))}
}
function showNoteImport(){
  if(!native?.ReadNoteImport || !ready || !library.active || spaceOperation || editor || openingNote || lockScreen || reviewing || closingApp || dismissNoteImport)return;
  const scope=library.active,space=workspace();
  const d=dialog(tr('Импорт заметок','Import notes'),true,()=>{dismissNoteImport=null});
  dismissNoteImport=d.close;
  d.box.classList.add('note-import-dialog');
  const valid=()=>ready && scope===library.active && space===workspace() && !lockScreen && !closingApp;
  const name=spaceTitle(scope,folderSession?.link??space);
  const destination=element('p','space-hint',tr('Копии появятся в отдельной папке пространства «{name}».',
    'Copies will appear in a new folder in “{name}”.',{name}));
  let source,files,busy=false;
  const choices=element('div','note-transfer-choices');
  const folder=noteTransferChoice({label:tr('Папка с заметками…','Notes folder…'),symbol:'folder',
    description:tr('Хранилище Obsidian, папка Logseq или распакованный экспорт Markdown с картинками.',
      'An Obsidian vault, a Logseq folder, or an unpacked Markdown export with images.'),run:()=>void pick('folder')});
  const file=noteTransferChoice({label:tr('ZIP или файл…','ZIP or file…'),symbol:'import',
    description:tr('ZIP с заметками и картинками или отдельный файл Markdown, CSV, TSV или Excalidraw.',
      'A ZIP with notes and images, or a single Markdown, CSV, TSV or Excalidraw file.'),run:()=>void pick('file')});
  choices.append(folder,file);
  const summary=element('div','note-import-summary');
  summary.tabIndex=-1;
  summary.setAttribute('role','status');
  summary.setAttribute('aria-atomic','true');
  const confirm=button(tr('Добавить на карту','Add to map'),()=>void apply(),'primary');confirm.hidden=true;
  const actions=element('div','dialog-actions');actions.append(button(tr('Отмена','Cancel'),d.close),confirm);
  d.box.append(destination,choices,summary,actions);folder.focus();

  function setBusy(value){
    busy=value;folder.disabled=file.disabled=value;confirm.disabled=value || !files?.length;
    summary.classList.toggle('workspace-activity',value);
    d.box.setAttribute('aria-busy',String(value));
    if(value)summary.focus({preventScroll:true});
  }
  async function pick(kind){
    if(busy || !valid())return;
    const previous=[...summary.childNodes],wasError=summary.classList.contains('is-error');
    let prepared=false;
    summary.classList.remove('is-error');
    summary.textContent=tr('Читаем заметки…','Reading notes…');setBusy(true);
    try{
      const result=await native.ReadNoteImport(kind,kind==='folder'?tr('Выберите папку заметок','Choose a notes folder'):
        tr('Выберите файл экспорта','Choose an export file'));
      if(!d.box.isConnected || !valid())return;
      if(!result){summary.replaceChildren(...previous);summary.classList.toggle('is-error',wasError);return}
      const {parseImportedNotes}=await import('./note-import-markdown.js');
      if(!d.box.isConnected || !valid())return;
      files=parseImportedNotes(result);source=result.name;
      if(!files.length)throw new Error('VD_IMPORT_EMPTY');
      const directories=new Set();
      let images=0,omitted=0;
      for(const note of files){
        let parent=note.path.lastIndexOf('/');
        while(parent>=0){
          const path=note.path.slice(0,parent);
          if(directories.has(path))break;
          directories.add(path);parent=path.lastIndexOf('/');
        }
        for(const block of note.body)if(block.type==='image')images++;
        omitted+=note.omittedImages||0;
      }
      const counts=tr('Заметок: {notes} · Папок: {folders} · Картинок: {images}',
        'Notes: {notes} · Folders: {folders} · Images: {images}',{notes:files.length,folders:directories.size,images});
      const skipped=[];
      if(result.skipped)skipped.push(tr('Пропущено файлов: {count}','Files skipped: {count}',{count:result.skipped}));
      if(omitted)skipped.push(tr('Пропущено изображений: {count}','Image references skipped: {count}',{count:omitted}));
      summary.replaceChildren(element('strong','',source),element('span','',counts));
      if(skipped.length)summary.append(element('span','',skipped.join(' · ')));
      prepared=true;
    }catch(error){files=null;summary.classList.add('is-error');summary.textContent=noteImportError(error)}
    finally{
      setBusy(false);confirm.hidden=!files?.length;
      if(d.box.isConnected)(prepared?confirm:kind==='folder'?folder:file).focus();
    }
  }
  async function apply(){
    if(busy || !files?.length || !valid())return;
    summary.textContent=tr('Импортируем заметки…','Importing notes…');setBusy(true);
    let batch;
    try{
      await changeSpace(async()=>{
        if(!d.box.isConnected || !valid())return;
        batch=planNoteImport(space,files,{name:tr('Импорт · {name}','Import · {name}',{name:source}),
          bounds:graph.contentBounds(),center:graph.worldCenter()});
        space.notes.push(...batch.notes);space.areas.push(...batch.areas);
        migrateContourFolders({areas:batch.areas,notes:batch.notes});
        for(const area of batch.areas)area.folderLayoutVersion=1;
        rememberMapAction(space,noteImportAction(batch));
        dirty({notes:batch.notes,areas:batch.areas});
        d.close();navigate('map');
        await flush();
      });
      if(!batch || !valid())return;
      openMapFolder(batch.root.id,{locate:true});
      $('graph').focus({preventScroll:true});
      const {id,name}=batch.root;
      const result=element('span','note-import-result');
      const location=button('',()=>{
        if(!valid() || !areaById(id) || editor || openingNote || spaceOperation)return;
        $('toast').hidden=true;
        navigate('area',id);
        $('workspace-view-map').focus({preventScroll:true});
      },'plain');
      location.title=tr('Открыть папку «{name}»','Open folder “{name}”',{name});
      location.setAttribute('aria-label',location.title);
      location.append(iconEl('folder'),element('span','',name),iconEl('chevron'));
      result.append(element('span','',tr('Добавлено заметок · {count}','Notes added · {count}',{count:batch.notes.length})),location);
      notify(result,undoButton());
    }catch(error){
      if(batch)reportWriteError(error);else summary.textContent=noteImportError(error);
    }finally{setBusy(false)}
  }
}
function navigate(target,area=null,{keepTaskList=false}={}){
  if(!dismissQuickNoteCapture())return;
  if(!editor && !tabMemory().current?.note)recordSurface();
  quickLook?.close();
  mapFolders?.close();
  const newList=(target==='area'||target==='list'||target==='pinned') && (page!==target || currentArea!==area);
  if(page!==target && !keepTaskList)openTasks.reset();
  clearMapSearch();
  ink?.flushText();
  cancelNoteTransition();
  routes?.reset();reading?.hide();
  cancelTransfers();closeMenu();page=target;currentArea=area;selected=null;clearListSelection();
  if(area)expandTo(areaById(area)?.parentId);
  graph.select(null);chooseTool('select');render();
  if(newList)$('list-stage').scrollTop=0;
  $('shell').classList.remove('mobile-open');updateSidebarToggle();
  queueMicrotask(recordSurface);
}
function mapSearchTarget(id){
  const record=mapSearch && byId(id);
  return record?mapSearch.watch.target(record):null;
}
function editFromMap(id,searchTarget=null){
  return edit(id,null,searchTarget ?? mapSearchTarget(id),{origin:'map'});
}
function editFromSidebar(id){
  return edit(id,null,mapSearchTarget(id),{origin:'sidebar'});
}
function editFromFolder(id){
  return edit(id,null,mapSearchTarget(id),{origin:'folder'});
}
function edit(id,returnToResults=null,searchTarget=null,navigation={}){
  if(editorMerge)return editorMerge.then(()=>edit(id,returnToResults,searchTarget,navigation),()=>{});
  const record=byId(id);if(!record||(editor && editor!==navigation.switchFrom)||openingNote||spaceOperation||lockScreen||closingApp||!ready)return;
  if(!editor && !tabMemory().current?.note)recordSurface();
  if(!navigation.switchFrom && !dismissQuickNoteCapture())return;
  ink?.flushText();
  cancelNoteTransition();
  const origin=navigation.origin,fromMap=origin==='map' && showingMap();
  const visit=fromMap || origin==='sidebar' || origin==='folder'
    ? {origin,space:library.active,noteId:id,camera:showingMap()?graph.captureCamera():null}
    : navigation.visit;
  routes?.reset();reading?.suspend(id);
  // A route can start flying back to its first view as it closes.
  if(origin && visit?.camera)graph.restoreCamera(visit.camera);
  cancelTransfers();closeMenu();
  const scope=library.active;
  const loading=setTimeout(()=>{
    if(scope===library.active && !lockScreen && !closingApp)
      noteActivity.setMessage(tr('Открываем заметку…','Opening note…'));
  },250);
  openingNote=openRecord(record,returnToResults,searchTarget,visit,fromMap,navigation.switchFrom).finally(()=>{
    clearTimeout(loading);
    noteActivity.setMessage('');
    openingNote=null;
  });
  return openingNote;
}
async function openRecord(record,returnToResults,searchTarget,visit,fromMap,switchFrom){
  const id=record.id;
  const hiddenRouteFragments=new Map();
  const unlocks=rememberedNotes;
  let session,openEditor,deadline,historyHandle,historySetup;
  const historySession={
    take:()=>historyHandle?.take(),
    save:async value=>{await historySetup;return historyHandle?.save(value)}
  };
  function changeHistoryProtection(){
    historyHandle=null;
    editor?.clearHistory?.();
    historySetup=(async()=>{
      await noteHistories.forget(library.active,[id]);
      historyHandle=await noteHistories.open(historyRef(record,session.note.type||'text'));
    })();
    return historySetup;
  }
  try{
    if(lockScreen || closingApp)return;
    session=await openNoteSession({record,bridge:native,spaceId:library.active,tryResume:unlocks.has(id),
      prompt:options=>promptForVault(options.mode==='set'&&hasQuickDraft(library.active,id)
        ?{...options,detail:draftProtectionWarning()}:options),
      onRemember(id,expiresAt){
        if(expiresAt===null){unlocks.delete(id);rememberedTitles.delete(id);scheduleRememberedTitles()}
        else unlocks.set(id,expiresAt);
      },
      dirty:()=>dirty({notes:[record]}),persist:flush,hasPlainHistory:!!folderSession && !folderSession.encrypted,onPrivacyChange:()=>{
      // Fragment keys can include a fingerprint of the selected paragraph.
      // Strip them before the first encrypted write, including on save retry.
      if(isProtectedNote(record)){
        forgetQuickNoteDrafts(library.active,key=>key===id);
        for(const route of Array.isArray(workspace().routes)?workspace().routes:[])for(const stop of Array.isArray(route?.stops)?route.stops:[]){
          if(stop?.noteId===id && stop.fragment){hiddenRouteFragments.set(stop,stop.fragment);stop.fragment=null}
        }
      }else{
        for(const [stop,key] of hiddenRouteFragments)stop.fragment=key;
        hiddenRouteFragments.clear();
      }
      refreshOpenSearch();
      dirty({meta:true});
      $('list-stage').replaceChildren();$('toast').hidden=true;render();syncIdle();
      return changeHistoryProtection();
    },onError:reportWriteError});
  }catch(error){notify(storageErrorMessage(error));return}
  if(!session)return;
  if(switchFrom){
    let accepted=false;
    try{
      if(editor!==switchFrom || lockScreen || closingApp)return;
      coverTabHandoff();
      if(!await switchFrom.prepareClose('tab') || lockScreen || closingApp)return;
      accepted=true;
    }finally{
      if(!accepted)await session.discard();
    }
  }
  noteSession=session;
  try{
    openEditor=session.note.type==='data'?(await import('./data-editor.js')).openDataEditor:
      session.note.type==='quick'?(await import('./quick-note-editor.js')).openQuickNoteEditor:(await import('./editor.js')).openEditor;
    historyHandle=await noteHistories.open(historyRef(record,session.note.type||'text'));
  }catch(error){
    if(await session.beforeClose())noteSession=null;
    notify(storageErrorMessage(error));return;
  }
  if(closingApp){if(await session.beforeClose())noteSession=null;return}
  if(lockScreen && (projectProtected||folderSession?.encrypted||session.protected))return;
  if(session.expiresAt){
    deadline=createIdleLock({onIdle:()=>requestLock(session)});
    deadline.until(session.expiresAt);
    if(lockScreen){deadline.destroy();return}
  }
  syncIdle();
  chooseTool('select');selected=id;graph.select(id);record.opens=(record.opens||0)+1;dirty({notes:[record]},false);
  const backLabels={map:tr('К карте','Back to map'),list:tr('К списку','Back to list'),pinned:tr('К закреплённым','Back to pinned'),area:tr('К папке','Back to folder'),tasks:tr('К задачам','Back to tasks')};
  const saveStatus=createEditorSaveStatus();
  const source=fromMap && visit.space===library.active && showingMap() && !lockScreen?graph.noteViewportRect(id):null;
  const agentControls=agentEditorButton(record,session);
  editor=openEditor({spaceId:library.active,note:session.note,notes:workspace().notes,areas:workspace().areas,saveIndicator:saveStatus.element,historySession,
    agentButton:agentControls.element,agentTaskActions:{setStatus:manualTaskStatus},
    textAreaDefaults:{style:library.view?.textAreaStyle,save(style){
      library.view={...library.view,textAreaStyle:style};dirty({settings:['view']})
    }},
    backLabel:returnToResults?tr('К результатам','Back to results'):mapFolders?.id && showingMap()?tr('К папке','Back to folder'):backLabels[page],
    onReturn:returnToResults,onSearch:()=>search(),
    onChange:patch=>{
      const previousArea=record.areaId;
      session.changed(patch);saveStatus.edited();
      if(record.areaId!==previousArea)mapAreas();
      if(Object.hasOwn(patch,'title'))renderNoteTabs();
    },beforeClose:session.beforeClose,
    manageProtection:native?purpose=>{
      if(notePrivacyChange)return notePrivacyChange;
      // A concurrent merge may introduce new route stops. Finish applying
      // them before sealing the note and clearing its private passage references.
      notePrivacyChange=(async()=>{
        if(editorMerge)await editorMerge;
        if(noteSession!==session || lockScreen || closingApp)return false;
        return session.manageProtection(purpose);
      })().finally(()=>{notePrivacyChange=null});
      return notePrivacyChange;
    }:null,isProtected:()=>session.protected,
    openPrivacyMenu:(anchor,removePassword)=>menu(anchor,[
      {icon:'lock',name:tr('Заблокировать заметку','Lock note now'),run:()=>editor?.close('lock-note')},
      {icon:'key',name:tr('Снять пароль заметки…','Remove note password…'),run:removePassword}
    ]),
    onClose:(reason,view)=>{
      if(!lockScreen && !closingApp && reason!=='lock-note')tabMemory().save(id,record.modified,view);
      else tabMemory().clearView(id);
      if(reason!=='tab')readingMode?.exit();
      deadline?.destroy();
      cancelNoteTransition();
      const rememberedDeadline=unlocks.get(id);
      if(!lockScreen && !closingApp && session.protected && unlocks===rememberedNotes &&
        (rememberedDeadline===0 || rememberedDeadline>Date.now())){
        rememberedTitles.set(id,{title:session.note.title,sealed:record.sealed,deadline:rememberedDeadline});
        scheduleRememberedTitles();
      }
      saveStatus.close();editor=null;noteSession=null;$('shell').inert=!!(editorMerge || tabHandoff);syncIdle();
      if(lockScreen)return;
      render();
      if(reason==='back' && showingMap() && !returnToResults && !closingApp)
        returnToNoteMap(graph,id,visit,library.active);
      const treeNote=visit?.origin==='sidebar' && visit.space===library.active && visit.noteId;
      if(reason!=='tab' && document.activeElement===document.body && !(treeNote && sidebarTree?.focusNote(treeNote))){
        if(mapFolders.id && showingMap())(mapFolders.panel.querySelector('[data-note-id="'+CSS.escape(id)+'"]')||mapFolders.panel).focus({preventScroll:true});
        else if(page==='tasks')openTasks.focusReturn();
        else if(showingMap())$('graph').focus({preventScroll:true});
        else focusListNote(id);
      }
      if(reason==='back' || reason==='lock-note')recordSurface();
      flush().catch(reportWriteError);
      queueSync(100);
    },
    onOpenNote:target=>edit(target,returnToResults,null,{visit})
  });
  editor.agentControls=agentControls;
  editor.saveStatus=saveStatus;
  status();
  editor.returnToResults=returnToResults;
  editor.visit=visit;
  readingMode?.observeHeader();
  const tabs=tabsForSpace(),tab=noteTabKey(id);
  if(!tabs.includes(tab))tabs.push(tab);
  tabMemory().forget(tab);
  if(!traveling)tabMemory().record({note:id});
  renderNoteTabs();
  syncMapVisibility();
  $('shell').inert=true;
  if(searchTarget?.kind==='linkedTask')editor.element.querySelector('.ve-agent-state')?.focus();
  else if(searchTarget)editor.revealSearchMatch(searchTarget);
  else {
    const savedView=tabMemory().view(id,record.modified,traveling);
    if(savedView)editor.restoreView?.(savedView);
  }
  if(source && !lockScreen)playNoteTransition('open',source,editor.element);
}
function renderQuickDrafts(){
  const control=$('quick-drafts'),count=lockScreen?0:quickDraftIds(library.active).length;
  control.hidden=!count;
  if(!count)return;
  const title=tr('Черновики','Drafts');
  control.querySelector('span').textContent=title;
  control.querySelector('small').textContent=count;
  control.setAttribute('aria-label',title+' · '+count);
  control.title=tr('Продолжить черновик быстрой заметки','Resume a quick note draft');
  if(count>1)control.setAttribute('aria-haspopup','menu');
  else control.removeAttribute('aria-haspopup');
}
function refreshQuickDrafts(){
  if(popover?.anchor===$('quick-drafts'))closeMenu();
  renderQuickDrafts();
  // A system lock can clear drafts without rebuilding the current list.
  for(const label of $('list-stage').querySelectorAll('.note-draft-label')){
    if(!hasQuickDraft(library.active,label.closest('.note-row').dataset.noteId))label.remove();
  }
}
function openQuickDrafts(){
  const space=library.active;
  const records=quickDraftIds(space).flatMap(id=>{
    const record=byId(id);
    if(record?.type!=='quick' || isProtectedNote(record))return [];
    return [{key:id,title:noteTitle(record),parent:record.areaId}];
  });
  distinguishTabs(records,tab=>areaPath(workspace().areas,tab.parent).map(areaDisplayName),tr('Основная карта','Main map'));
  const items=records.map(({key:id,title,context,ordinal})=>{
    const name=context?title+' · '+context+(ordinal?' '+ordinal:''):title;
    return {name,icon:'newQuick',run:async()=>{
      if(space!==library.active || !hasQuickDraft(space,id) || editor || lockScreen || activeSearch)return;
      await edit(id);
      if(space===library.active && !lockScreen && noteSession?.note.id===id && hasQuickDraft(space,id))
        editor?.resumeDraft?.();
    }};
  });
  if(items.length===1)void items[0].run();
  else if(items.length)menu($('quick-drafts'),items,{scrollChoices:true});
}
function canQuickCapture(id){
  if(!ready || !showingMap() || tool!=='select' || editor || openingNote || spaceOperation || lockScreen || reviewing || closingApp || routes?.isEditing())return false;
  const record=byId(id);
  return record?.type==='quick' && !isProtectedNote(record);
}
function captureOnMap(id,focusTarget=$('graph'),startDictation=false){
  if(!canQuickCapture(id) || (quickCaptureId!==id && !dismissQuickNoteCapture()))return;
  closeMenu();reading?.suspend(id);
  const scope=library.active;
  quickCaptureId=id;graph.repaint();
  openQuickNoteCapture({spaceId:scope,noteId:id,rememberDraft:true,focusTarget,startDictation,
    anchor:()=>{
      const rect=graph.noteViewportRect(id);
      return rect && new DOMRect(rect.left-5,rect.top+rect.height/2,rect.width+10,0);
    },
    onClose:()=>{if(quickCaptureId===id)quickCaptureId=null;graph.repaint()},onError:storageErrorMessage,
    onSave(text){
      if(scope!==library.active || !canQuickCapture(id))return false;
      const record=byId(id),entry=createQuickEntry(text);
      if(!entry)return false;
      Object.assign(record,quickNotePatch(record.title,[entry,...record.body]),{modified:Date.now()});
      dirty({notes:[record]});render();
      notify(tr('Запись добавлена','Entry added'));
      flush().catch(reportWriteError);
      return true;
    }});
}
function addNote(pos=graph.worldCenter(),type='text',seat=null,title=''){
  if(!ready || !library.active || editor || openingNote || spaceOperation || lockScreen)return;
  if(!dismissQuickNoteCapture())return;
  const checklist=type==='checklist';
  const parent=seat?.areaId??(page==='area'?currentArea:null);
  if(seat?.slot==null && parent && mapFolders.owner(parent))pos=mapFolders.freePoint(parent) || pos;
  const space=workspace(),n=createNote(pos.x,pos.y,null,checklist?'text':type);
  if(title){n.title=title;n.tags=noteTags(title,'')}
  if(checklist)n.body=[{type:'paragraph',listStyle:'task',runs:[]}];
  space.notes.push(n);
  const placement=(seat || page==='area')?placeAreaNotes(space,[n.id],seat?.areaId??currentArea,seat?.slot??null):null;
  if(placement && !placement.ok){
    space.notes.pop();notify(areaById(seat?.areaId??currentArea)?.grid?.stages?tr('Этап заполнен. Перенесите заметку дальше или добавьте мест на этапе.','This stage is full. Advance a note or add seats per stage.'):tr('Все места заняты. Увеличьте сетку или освободите ячейку.','All slots are occupied. Enlarge the grid or free a slot.'));return;
  }
  if(!parent && showingMap())mapFolders.close();
  const changed=[n];
  for(const {id} of placement?.after??[])if(id!==n.id)changed.push(byId(id));
  selected=n.id;dirty({notes:changed});render();
  if(type==='quick' && showingMap() && !mapFolders.owner(n.areaId)){
    routes?.reset();chooseTool('select');captureOnMap(n.id);
  }
  else edit(n.id,null,checklist?{kind:'body',ranges:[{index:0,start:0,end:0}]}:null);
}
function noteTypeItems(pos,seat=null){
  return [
    {icon:'newTextNote', name:tr('Текстовая заметка','Text note'),run:()=>addNote(pos,'text',seat)},
    ...otherNoteTypes(pos,seat)
  ];
}
function otherNoteTypes(pos,seat=null){
  return [
    {icon:'newCanvas',name:tr('Заметка-холст','Canvas note'),run:()=>addNote(pos,'canvas',seat)},
    {icon:'newData',name:tr('Заметка с данными','Data note'),run:()=>addNote(pos,'data',seat)},
    {icon:'newData',name:tr('Python-скрипт','Python script'),run:()=>addNote(pos,'python',seat)},
    {icon:'newQuick',name:tr('Быстрая заметка','Quick note'),run:()=>addNote(pos,'quick',seat)}
  ];
}
function chooseTool(next){
  if(next!=='select' && !dismissQuickNoteCapture())return;
  if(tool==='ink' && next!==tool)ink?.flushText();
  if(next!=='select')routes?.reset();
  if(next==='ink' && (!library.active || lockScreen || editor || spaceOperation || !showingMap()))return;
  if(next==='link'&&workspace().notes.length<2){notify(tr('Для связи нужны две заметки.','Create at least two notes to link them.'));return}
  if(next==='link'&&!showingMap()){
    const source=selected;
    navigate('map');
    selected=source;
    graph.select(source);
    graph.fit();
  }
  tool=next;graph?.setTool(next==='hand'?'hand':'select');graph?.setLinkMode(next==='link',selected);
  if(next==='ink'){reading?.hide();selected=null;graph?.select(null)}
  ink?.setActive(next==='ink');
  $('map-stage').classList.toggle('drawing-on-map',next==='ink');
  $('map-stage').querySelectorAll('[data-tool]').forEach(b=>{
    b.classList.toggle('active',b.dataset.tool===next);b.setAttribute('aria-pressed',String(b.dataset.tool===next));
  });
  updateEmptyMap();
  renderLinkHint();
  renderSelection();
}
function renderLinkHint(){
  const bar=$('link-message'),hint=$('link-hint');
  bar.hidden=tool!=='link';
  let message='';
  if(!bar.hidden){
    const source=byId(graph.linkSource);
    message=source ? tr('Выберите заметку для связи с «{name}»','Select a note to link with “{name}”',{name:noteTitle(source)})
      : tr('Выберите первую заметку','Select the first note');
  }
  if(hint.textContent!==message)hint.textContent=hint.title=message;
}
function linkClick(id){
  const linkSource=graph.linkSource;
  if(!linkSource){selected=id;graph.select(id);chooseTool('link');return}
  if(linkSource===id)return;
  addManualLink(linkSource,id);
}
function addManualLink(sourceId,id){
  const a=byId(sourceId),b=byId(id);if(!a||!b||a===b)return;
  if(a.links.includes(id)||b.links.includes(a.id))notify(tr('Заметки уже связаны вручную.','These notes already have a manual link.'));
  else{a.links.push(id);a.modified=Date.now();dirty({notes:[a]});notify(tr('Связь добавлена','Link added'))}
  chooseTool('select');render();
}
function chooseLinkTarget(source,anchor){
  if(!ready || lockScreen || editor || spaceOperation || openingNote || reviewing || !source)return;
  const space=workspace(),origin=document.activeElement;
  if(space.notes.length<2){notify(tr('Для связи нужны две заметки.','Create at least two notes to link them.'));return}
  closeMenu();
  popover=noteLinkPicker({space,source,noteTitle,anchor,close:closeMenu,choose:id=>{
    closeMenu();
    if(!ready || lockScreen || editor || spaceOperation || openingNote || reviewing || closingApp ||
       space!==workspace() || byId(source.id)!==source)return;
    origin?.focus({preventScroll:true});
    addManualLink(source.id,id);
  }});
}
function pinLabel(n){
  return inSlot(n)?tr('Извлечь из сетки','Take out of grid'):n.pinned?tr('Открепить','Unpin'):tr('Закрепить','Pin');
}
function pin(n){
  if(inSlot(n)){
    const path=areaPath(workspace().areas,n.areaId);
    const parent=path.slice(0,-1).reverse().find(area=>!area.grid);
    placeNotes([n.id],parent?.id??null);return;
  }
  n.pinned=!n.pinned;dirty({notes:[n]});render();
}
function appearance(n){
  const spaceId=library.active;
  const currentNote=()=>spaceId===library.active && !lockScreen && !closingApp && byId(n.id);
  openAppearance({note:mapNote(n),concealed:concealsTitle(n),areaColor:areaById(n.areaId)?.color,onChange:value=>{
    const current=currentNote();
    if(!current)return;
    current.appearance=value;dirty({notes:[current]});render();
  }});
}
function undoButton(){
  return lastMapAction(workspace()) ? {label:tr('Отменить','Undo'),shortcut:'Ctrl+Z',run:undoWorkspaceChange} : null;
}
function canChangeMapGroup(){
  return ready && library.active && showingMap() && tool==='select' && !spaceOperation && !reviewing && !editor && !openingNote && !lockScreen && !closingApp && !routes?.isEditing();
}
function focusMapSurface(folderId){
  const inFolder=mapFolders.id && (folderId===mapFolders.id || mapFolders.docked);
  (inFolder?mapFolders.panel.querySelector('.map-folder-items'):$('graph')).focus({preventScroll:true});
}
function folderSelectionAction({action,folderId,noteIds,inkIds,childIds,groupId}){
  if(!ready || !showingMap() || mapFolders.id!==folderId || editor || openingNote || reviewing ||
     lockScreen || spaceOperation || closingApp || graph.drag || graph.pinch || popover || document.querySelector('.shade,[role="dialog"],dialog[open]'))return;
  const space=workspace();
  if(action==='delete'){
    if(inkIds.length){
      if(noteIds.length || childIds.length){
        notify(tr('Для удаления заметок выделите их отдельно.','Select the notes separately to delete them.'));return;
      }
      const change=deleteMapInk(space,inkIds);
      if(!change)return;
      change.folderId=folderId;
      dirty({removedInk:inkIds});render();
      notify(tr('Рисунок удалён','Drawing deleted'),undoButton());
    }else if(!noteIds.length && childIds.length===1)deleteFolder(areaById(childIds[0]));
    else removeNotes(noteIds,childIds,folderId);
    return;
  }
  if(childIds.length || areaById(folderId)?.grid)return;
  const change=action==='group'?groupMapItems(space,noteIds,inkIds):ungroupMapItems(space,groupId);
  if(change){
    change.folderId=folderId;
    applyGroupChange(change);
  }
}
function groupAction(noteIds,inkIds){
  if(noteIds.size+inkIds.size<2)return null;
  return graph.selectionGroupId(noteIds,inkIds)?'ungroup':'group';
}
function applyGroupChange(change){
  if(!change)return false;
  const {noteIds,inkIds}=change,inkSet=new Set(inkIds);
  const notes=noteIds.map(byId).filter(Boolean);
  dirty({notes,mapInk:(workspace().mapInk??[]).filter(item=>inkSet.has(item.id))});
  if(change.placements?.before.length)renderMapPlacement(notes);
  else setMapContents(workspace().notes,workspace().areas,new Set(noteIds));
  if(!change.folderId)graph.changeSelection(new Set(noteIds),null,inkSet);
  return true;
}
function changeMapGroup(action){
  if(!canChangeMapGroup() || graph.drag || graph.pinch || groupAction(graph.selectedIds,graph.selectedInkIds)!==action)return;
  graph.flushPositions();
  const notes=graph.selectedIds,drawings=graph.selectedInkIds;
  const change=action==='group'
    ? groupMapItems(workspace(),notes,drawings,[...notes].map(id=>graph.nodes.get(id)))
    : ungroupMapItems(workspace(),graph.selectionGroupId(notes,drawings));
  if(applyGroupChange(change))$('graph').focus({preventScroll:true});
}
function undoWorkspaceChange(){
  if(!ready||editor||openingNote||lockScreen||spaceOperation||reviewing||closingApp)return;
  cancelTransfers();graph.flushPositions();
  const previous=lastMapAction(workspace());
  const change=undoMapAction(workspace());
  if(!change){
    const message=previous?.kind==='import-layout' || previous?.layout
      ? tr('Расположение заметок изменилось. Текущая раскладка сохранена.','Note positions have changed. The current layout was kept.')
      : previous?.kind==='note-import'
      ? tr('Импорт сохранён. Заметки или папки уже изменились либо используются на карте.','Import kept. Its notes or folders have changed or are in use on the map.')
      : previous?.kind==='deletion' && (previous.ids??[previous.id]).some(id=>byId(id))
        ? tr('На карте уже есть заметки из этого выделения. Их текущие версии сохранены.','The map already contains restored notes from this selection. Their versions were kept.')
        : tr('Прежнее место больше недоступно.','The previous location is no longer available.');
    notify(message,undoButton());return;
  }
  if(change.kind==='import-layout'){
    presentImportLayout(change.before);
    notify(tr('Прежняя раскладка восстановлена','Previous layout restored'),undoButton());return;
  }
  if(change.kind==='map-transfer'){
    saveFolderTransfer(change);
    notify(tr('Перемещение отменено','Move undone'),undoButton());return;
  }
  if(change.kind==='note-import'){
    selected=null;graph.select(null);dirty();render();
    if(showingMap()){$('graph').focus({preventScroll:true});graph.fit({readable:true})}
    notify(tr('Импорт отменён','Import undone'),undoButton());return;
  }
  if(change.kind==='tree-delete'){
    dirty();render();
    if(showingMap())focusMapSurface(change.folderId);
    else $('new-note').focus({preventScroll:true});
    notify(tr('Удаление отменено','Deletion undone'),undoButton());return;
  }
  if(change.kind==='ink-delete'){
    const restored=change.removed.map(({item})=>item);
    dirty({mapInk:restored,mapInkOrder:true});
    if(change.folderId)render();else graph.refreshMapGroups();
    if(showingMap() && !change.folderId){
      chooseTool('select');graph.changeSelection(new Set(),null,new Set(restored.map(item=>item.id)));
    }
    if(showingMap())focusMapSurface(change.folderId);
    graph.repaint();updateEmptyMap();
    notify(tr('Изменение рисунка отменено','Drawing change undone'),undoButton());return;
  }
  if(change.kind==='ink'){
    dirty(change.before ? {mapInk:[change.before],mapInkOrder:!change.after} : {removedInk:change.id});
    if(change.before?.mapGroupId!==change.after?.mapGroupId || (!change.before && graph.selectedInkIds.has(change.id)))graph.refreshMapGroups();
    ink?.refreshSelection();graph.repaint();updateEmptyMap();
    notify(tr('Изменение рисунка отменено','Drawing change undone'),undoButton());return;
  }
  if(change.kind==='map-selection-move'){
    if(change.layout){
      displayFolderLayout(change);
      notify(tr('Прежняя раскладка восстановлена','Previous layout restored'),undoButton());return;
    }
    dirty();
    render();
    if(showingMap()){
      const target=change.folderId && change.folderId===mapFolders.id?mapFolders.panel.querySelector('.map-folder-items'):$('graph');
      target.focus({preventScroll:true});
    }
    notify(tr('Перемещение отменено','Move undone'),undoButton());return;
  }
  if(['map-group','map-ungroup','map-group-move'].includes(change.kind)){
    applyGroupChange(change);
    if(showingMap())focusMapSurface(change.folderId);
    const message=change.kind==='map-group-move'?tr('Перемещение отменено','Move undone'):
      change.kind==='map-ungroup'?tr('Группа восстановлена','Group restored'):tr('Группировка отменена','Grouping undone');
    notify(message,undoButton());return;
  }
  let ids=[];
  if(['stage-order','stage-insert','stage-delete'].includes(change.kind))ids=[...graph.selectedIds];
  else if(change.kind==='deletion')ids=change.ids??[change.id];
  else if(change.kind!=='area-delete' && Array.isArray(change.before))ids=change.before.map(p=>p.id);
  const gridId=change.kind==='area-delete' && change.area.grid && showingMap()?change.id:null;
  if(!showingMap() && change.kind==='deletion'){
    clearListSelection();
    if(ids.length>1)for(const id of ids)listSelection.add(id);
    lastListId=ids[0];
  }
  selected=!change.folderId && ids.length===1?ids[0]:null;chooseTool('select');
  if(!change.folderId)graph.changeSelection(new Set(ids),gridId);
  dirty();
  if(showingMap() && (change.kind==='placement' || change.kind==='positions'))renderMapPlacement(change.before);
  else render();
  if(showingMap()){
    if(change.kind==='deletion' && !change.folderId && ids.length===1)graph.focus(ids[0]);
    focusMapSurface(change.folderId ?? change.area?.parentId);
  }else focusListNote(ids[0]);
  const msg=change.kind==='area-delete'?tr('Восстановлена «{name}»','Restored “{name}”',{name:areaDisplayName(change.area)}):
    change.kind==='deletion'?(ids.length===1?tr('Заметка восстановлена','Note restored'):tr('Восстановлено заметок · ','Notes restored · ')+ids.length):
    change.kind==='stage-insert' && change.releasedCount?tr('Вставка отменена. Новые заметки на карте · {count}',
      'Insertion undone. New notes moved onto the map · {count}',{count:change.releasedCount}):
    change.kind==='stage-insert'?tr('Вставка этапа отменена','Stage insertion undone'):
    change.kind==='stage-delete'?tr('Этап и места заметок восстановлены','Stage and note positions restored'):
    change.kind==='stage-order'?tr('Прежний порядок этапов восстановлен','Previous stage order restored'):
    change.kind==='grid-size' && change.before.stages?tr('Настройки дорожки восстановлены','Previous track settings restored'):
    change.kind==='grid-size'?tr('Настройки сетки восстановлены','Grid settings restored'):tr('Перемещение отменено','Move undone');
  notify(msg,undoButton());
}
function deleteSidebarItems(items){
  const noteIds=items.filter(item=>item.kind==='note').map(item=>item.id);
  const areaIds=items.filter(item=>item.kind==='area').map(item=>item.id);
  removeNotes(noteIds,areaIds);
}
function removeNotes(ids,areaIds=[],folderId=null){
  const space=workspace();
  const single=ids.length===1 && !areaIds.length;
  const record=single?byId(ids[0]):null;
  if((!ids.length && !areaIds.length) || (single && !record))return;
  const title=single?(isProtectedNote(record)?protectedNoteTitle():noteTitle(record)):'';
  let d;
  async function remove(event){
    const confirm=event?.currentTarget;
    if(ids.some(id=>rememberedNotes.has(id))){
      confirm.disabled=true;
      try{await forgetNoteAccess(ids)}
      catch(error){confirm.disabled=false;notify(storageErrorMessage(error));return}
    }
    if(d && !d.box.isConnected)return;
    d?.close();
    if(space!==workspace() || !ready || lockScreen || spaceOperation || editor || openingNote || reviewing || closingApp)return;
    cancelTransfers();graph.flushPositions();
    let action;
    if(areaIds.length)action=deleteTreeSelection(space,{noteIds:ids,areaIds});
    else{
      const removed=deleteNotes(space,ids);
      if(removed)action={kind:'deletion',ids:removed.map(n=>n.id)};
    }
    if(!action)return;
    if(action.ids.length){
      const removedIds=new Set(action.ids);
      forgetQuickNoteDrafts(library.active,id=>removedIds.has(id));
      void noteHistories.forget(library.active,action.ids).catch(reportWriteError);
    }
    for(const id of areaIds)collapsedAreas.delete(id);
    if(folderId)action.folderId=folderId;
    rememberMapAction(space,action);
    const neighbor=!showingMap() && page!=='tasks' && action.ids.length ? survivingListNeighbor(action.ids) : null;
    selected=null;graph.select(null);clearListSelection();chooseTool('select');dirty();render();
    if(showingMap())focusMapSurface(folderId);
    else if(neighbor)focusListNote(neighbor);
    else ($('list-stage').querySelector('.note-row')||$('new-note')).focus({preventScroll:true});
    const message=areaIds.length?tr('Удалено папок и сеток · {areas}, заметок · {notes}','Deleted folders and grids · {areas}, notes · {notes}',{areas:areaIds.length,notes:ids.length})
      :single?tr('Удалена «{title}»','Deleted “{title}”',{title}):tr('Удалено заметок · ','Notes deleted · ')+ids.length;
    notify(message,undoButton());
  }
  if(!ids.length){void remove();return}
  d=dialog(areaIds.length?tr('Удалить выделение?','Delete selection?'):
    single?tr('Удалить заметку?','Delete note?'):tr('Удалить выбранные заметки?','Delete selected notes?'));
  const detail=areaIds.length?tr('Выбрано папок и сеток · {areas}, заметок · {notes}. Остальные заметки сохранятся.',
    'Selected folders and grids · {areas}, notes · {notes}. All other notes will be kept.',{areas:areaIds.length,notes:ids.length}):
    single?tr('«{title}» и её связи будут удалены из этого пространства.','“{title}” and its links will be removed from this workspace.',{title}):
    tr('Выбрано заметок · ','Selected notes · ')+ids.length+shortcutLabel(tr('. Удаление можно отменить через Ctrl+Z.','. You can undo this with Ctrl+Z.'));
  d.box.append(element('p','',detail));
  if(ids.some(id=>hasQuickDraft(library.active,id)))d.box.append(element('p','',tr(
    'В выделении есть несохранённые черновики. При отмене удаления они не восстановятся.',
    'These notes contain unsaved drafts. Undoing the deletion won’t restore the drafts.')));
  const actions=element('div','dialog-actions');
  actions.append(button(tr('Отмена','Cancel'),d.close),button(tr('Удалить','Delete'),remove));d.box.append(actions);
}
function metricAction(target,kind,anchor){
  const space=workspace();
  return {icon:'metric',name:kind==='area'?tr('Прогресс из таблицы…','Progress from table…'):tr('График из таблицы…','Chart from table…'),run:()=>{
    closeMenu();
    popover=openMetricPicker({target,kind,space,anchor,onClose:closeMenu,onChange:binding=>{
      if(workspace()!==space || lockScreen || isProtectedNote(target))return;
      if(binding)target.mapMetric=binding;else delete target.mapMetric;
      dirty(kind==='area'?{areas:[target]}:{notes:[target]});render();
    }});
  }};
}
const stageMapActive=()=>ready && showingMap() && !editor && !openingNote && !lockScreen;
function insertMapStage(id,index,name){
  if(!stageMapActive())return false;
  if(!insertStageWithHistory(workspace(),id,index,name).ok)return false;
  dirty(gridRecords(id));render();
  notify(tr('Добавлен этап «{name}»','Added stage “{name}”',{name}),undoButton());
  return true;
}
function stageContext(id,index,anchor){
  if(!stageMapActive())return;
  const space=workspace(),area=areaById(id),stages=area?.grid?.stages;
  if(!stages || !Number.isInteger(index) || index<0 || index>=stages.length)return;
  const current=()=>stageMapActive() && workspace()===space && areaById(id)?.grid?.stages===stages;
  menu(anchor,[
    {icon:'edit',name:tr('Переименовать этап…','Rename stage…'),run:()=>{
      if(current())areaDialog(area,{anchor,stageIndex:index});
    }},
    {icon:'trash',name:tr('Удалить этап…','Delete stage…'),run:()=>{
      if(!current())return;
      popover=openStageRemoval({space,area,index,anchor,onClose:closeMenu,onRemove:destination=>{
        if(!current())return false;
        graph.flushPositions();
        const affected=gridRecords(id); // Includes notes released to the map by this deletion.
        if(!deleteStageWithHistory(space,id,index,destination).ok)return false;
        dirty(affected);render();
        notify(tr('Удалён этап «{name}»','Deleted stage “{name}”',{name:stages[index]}),undoButton());
        return true;
      }});
    }}
  ]);
}
function extensionMenuItems(note=null, position=null){
  const items=[];
  for(const plugin of library.plugins){
    if(plugin.unavailableReason)continue;
    for(const command of plugin.commands??[]){
      const available=note ? supportsNoteCommand(command,note) : command.scope==='workspace';
      if(!available)continue;
      items.push({icon:'extensions',name:command.title,title:plugin.name+' · '+command.title,
        run:()=>launchExtensions({pluginId:plugin.id,id:command.id,noteId:note?.id??null},position)});
    }
  }
  if(!items.length)return [];
  if(items.length===1)return [null,items[0]];
  return [null,{icon:'extensions',name:tr('Команды расширений…','Extension commands…'),
    children:items.map(item=>({...item,name:item.title}))}];
}
function moveNoteActions(ids,anchor){
  const items=[{icon:'folder',name:tr('Переместить в папку…','Move to folder…'),run:()=>pickForNotes(ids,anchor)}];
  if(ids.some(id=>byId(id)?.areaId))
    items.push({icon:'arrowUpRight',name:tr('На основную карту','To the main map'),run:()=>placeNotes(ids,null)});
  return items;
}
function selectedNoteActions(ids,anchor,folderId=null){
  return [...moveNoteActions(ids,anchor),null,
    {icon:'trash',name:tr('Удалить выбранные заметки','Delete selected notes'),run:()=>removeNotes(ids,[],folderId)}];
}
function context(id,x,y,{origin='list',gridId=null,folderSelection=null,folderId=null}={}){
  const n=byId(id);
  const gridArea=areaById(gridId);
  const mapOrigin=origin==='map';
  const openNote=mapOrigin?editFromMap:origin==='folder'?editFromFolder:origin==='sidebar'?editFromSidebar:edit;
  let grouping=[];
  if(mapOrigin && canChangeMapGroup() && !gridArea?.grid){
    const drawing=!id && ink.itemAt(graph.world(graph.local({clientX:x,clientY:y})));
    const hitSelection=id ? graph.selectedIds.has(id) : drawing && graph.selectedInkIds.has(drawing.id);
    const members=graph.mapGroups?.get(n?.mapGroupId || drawing?.mapGroupId);
    if(members && !hitSelection)graph.changeSelection(new Set(members.noteIds),null,new Set(members.inkIds));
    if(members || (hitSelection && graph.selectedInkIds.size)){
      const action=groupAction(graph.selectedIds,graph.selectedInkIds);
      if(action){
        grouping=[{icon:'layers',name:action==='group'?tr('Сгруппировать','Group'):tr('Разгруппировать','Ungroup'),
          run:()=>changeMapGroup(action)}];
        if(!n){menu({x,y},grouping);return}
        grouping.push(null);
      }
    }
  }
  const sizeAction=gridArea?.grid?.stages?{icon:'sliders',name:tr('Настроить дорожку…','Stage track settings…'),run:()=>areaDialog(gridArea,{anchor:{x,y}})}:
    gridArea?.grid?{icon:'slots',name:tr('Изменить размер сетки…','Resize grid…'),run:()=>areaDialog(gridArea,{focusSpacing:true,anchor:{x,y}})}:null;
  if(!n){
    const pos=graph.world(graph.local({clientX:x,clientY:y}));
    const slot=gridArea?.grid?slotAt(gridArea.grid,pos):null;
    menu({x,y},[...(gridArea?[...(sizeAction?[sizeAction]:[]),metricAction(gridArea,'area',{x,y}),
      {icon:'trash',name:areaDeleteLabel(gridArea),run:()=>deleteFolder(gridArea)},null]:[]),...noteTypeItems(pos,slot===null?null:{areaId:gridId,slot}),null,
      {icon:'folder',name:tr('Создать папку здесь…','Create folder here…'),run:()=>areaDialog(null,{point:pos,startAsFolder:true})},
      {icon:'slots',name:tr('Создать сетку здесь…','Create grid here…'),run:()=>areaDialog(null,{point:pos,startAsGrid:true})},
      null,{icon:'fit',name:tr('Уместить карту','Fit map'),run:()=>graph.fit()},...extensionMenuItems(null,pos)]);return;
  }
  const group=mapOrigin && !graph.selectedInkIds.size?graph.selectedIds:origin==='list'?listSelection:null;
  const ids=folderSelection ?? (group?.has(id)?[...group]:null);
  if(ids?.length>1){
    menu({x,y},[...grouping,...selectedNoteActions(ids,{x,y},folderId)]);return;
  }
  if(mapOrigin && !grouping.length){selected=id;graph.select(id);renderSelection()}
  const protectedNote=isProtectedNote(n), needsPassword=concealsTitle(n);
  const openLabel=needsPassword?tr('Разблокировать заметку…','Unlock note…'):tr('Открыть заметку','Open note');
  const protectionAction=!protectedNote?{icon:'key',name:tr('Задать пароль заметки…','Set note password…'),run:async()=>{
    await openNote(id);
    if(byId(id)===n && noteSession?.note.id===id && !noteSession.protected)editor?.element.querySelector('.ve-note-privacy')?.click();
  }}:!needsPassword?{icon:'lock',name:tr('Заблокировать заметку','Lock note now'),run:async()=>{
    try {await forgetNoteAccess([id]);render();syncIdle()}catch(error){reportWriteError(error)}
  }}:null;
  const advanced=protectedNote?[]:[metricAction(n,'note',{x,y}),...agentMenuItems(n),...extensionMenuItems(n)];
  if(sizeAction)advanced.unshift(sizeAction);
  menu({x,y},[...grouping,{icon:protectedNote?'lock':'edit',name:openLabel,run:()=>openNote(id)},
    {icon:'preview',name:tr('Быстрый просмотр','Quick Look'),run:()=>quickLook.show(id,origin)},
    ...(canQuickCapture(id) && graph.nodes.has(id)?[{icon:'plus',name:tr('Добавить запись','Add entry'),run:()=>captureOnMap(id)}]:[]),
    null,...moveNoteActions([id],{x,y}),
    {icon:'link',name:tr('Связать с заметкой','Link to another note'),run:()=>{
      if(mapOrigin && graph.nodes.has(id) && graph.nodes.size>1){
        selected=id;chooseTool('link');
      }else chooseLinkTarget(byId(id),{x,y});
    }},
    ...(inSlot(n) && areaById(n.areaId)?.grid?.stages?[{icon:'track',name:tr('Изменить этап…','Change stage…'),run:()=>chooseNoteStage(n,{x,y})}]:[]),
    {icon:inSlot(n)?'slots':'pin',name:pinLabel(n),run:()=>pin(n)},
    {icon:'appearance',name:tr('Внешний вид','Appearance'),run:()=>appearance(n)},
    ...(native && protectionAction?[protectionAction]:[]),
    ...(advanced.length?[{icon:'more',name:tr('Дополнительно','More actions'),children:advanced}]:[]),
    null,{icon:'trash',name:tr('Удалить заметку','Delete note'),run:()=>removeNotes([id],[],folderId)}]);
}
function renderSelection(){
  const s=$('selection'),n=byId(selected);s.hidden=!n||tool==='link'||!!graph.selectedAreaIds.size;
  if(n)s.replaceChildren(noteTitleElement('strong',n),iconButton(isProtectedNote(n)?'lock':'edit',tr('Открыть заметку','Open note'),()=>editFromMap(n.id)),
    iconButton('appearance',tr('Внешний вид','Appearance'),()=>appearance(n)),iconButton(inSlot(n)?'slots':'pin',pinLabel(n),()=>pin(n)),iconButton('more',tr('Действия','More actions'),e=>{
      const r=e.currentTarget.getBoundingClientRect();context(n.id,r.left,r.top-175,{origin:'map'});
    }));
}
function listNoteRow(id){
  return id==null?null:$('list-stage').querySelector('.note-row[data-note-id="'+CSS.escape(id)+'"]');
}
function focusListNote(id){
  const row=listNoteRow(id);
  (row||$('new-note')).focus({preventScroll:true});
  // Editing can move a note to the top of a date-sorted list.
  row?.scrollIntoView({block:'nearest',inline:'nearest'});
}
function chooseNoteStage(note,anchor){
  const space=workspace(), area=areaById(note.areaId), grid=area?.grid;
  const stages=grid?.stages;
  if(!stages || !inSlot(note))return;
  const current=note.slot%grid.cols,occupied=new Array(grid.cols).fill(0);
  for(const item of space.notes){
    if(item.areaId===area.id && inSlot(item))occupied[item.slot%grid.cols]++;
  }
  menu(anchor,stages.map((name,col)=>{
    const full=col!==current && occupied[col]>=grid.rows;
    return {name:full?tr('{name} · нет мест','{name} · full',{name}):name,
      icon:'track',checked:col===current,disabled:full,run:()=>{
        const live=byId(note.id);
        if(col===current || space!==workspace() || live?.areaId!==area.id ||
          areaById(area.id)?.grid?.stages!==stages || live.slot%grid.cols!==current)return;
        if(placeNotes([note.id],area.id,false,col) && !showingMap()){
          (listNoteRow(note.id)?.parentElement.querySelector('.note-stage-choice') || listNoteRow(note.id))?.focus();
        }
      }};
  }),{scrollChoices:true});
}
function listRows(){return [...$('list-stage').querySelectorAll('.note-row[data-note-id]')]}
function survivingListNeighbor(ids){
  const removed=new Set(ids);
  let before=null,hit=false;
  for(const {dataset:{noteId}} of listRows()){
    if(removed.has(noteId))hit=true;
    else if(hit)return noteId;
    else before=noteId;
  }
  return hit?before:null;
}
function selectListNote(id,event,checkbox,control=checkbox){
  // WebKit leaves focus on the page after pointer selection. Keep subsequent
  // list commands attached to the checkbox or row the user actually picked.
  control.focus({preventScroll:true});
  if(event.shiftKey && lastListId!=null){
    const rows=listRows().map(row=>row.dataset.noteId);
    const start=rows.indexOf(lastListId),end=rows.indexOf(id);
    if(start>=0 && end>=0){
      // Recompute the range from a fixed anchor, like the sidebar tree.
      // Only Ctrl/Cmd+Shift retains disjoint picks as the range shrinks.
      if(event.ctrlKey || event.metaKey)listRangeBase??=new Set(listSelection);
      else listRangeBase=null;
      listSelection.clear();
      if(listRangeBase)for(const key of listRangeBase)listSelection.add(key);
      for(const key of rows.slice(Math.min(start,end),Math.max(start,end)+1))listSelection.add(key);
      renderListSelection();
      checkbox.parentElement.scrollIntoView({block:'nearest'});
      return;
    }
  }
  listRangeBase=null;
  if(listSelection.has(id))listSelection.delete(id);else listSelection.add(id);
  lastListId=listSelection.size?id:null;
  renderListSelection(checkbox);
  checkbox.parentElement.scrollIntoView({block:'nearest'});
}
function renderListSelection(changedCheckbox){
  const list=$('list-stage'),bar=$('list-selection');
  bar.hidden=showingMap()||!listSelection.size;
  list.classList.toggle('selecting-notes',!bar.hidden);
  const checks=changedCheckbox?[changedCheckbox]:list.querySelectorAll(listSelection.size?'.note-check':'.is-selected .note-check');
  for(const check of checks){
    const selected=listSelection.has(check.value);
    if(check.checked!==selected)check.checked=selected;
    check.parentElement.classList.toggle('is-selected',selected);
  }
  if(bar.hidden){bar.replaceChildren();return}
  const move=button(tr('В папку…','Move to folder…'),e=>pickForNotes([...listSelection],e.currentTarget));
  move.prepend(iconEl('folder'));
  bar.replaceChildren(element('span','',tr('Выбрано · ','Selected · ')+listSelection.size),move,
    iconButton('trash',tr('Удалить выбранные заметки','Delete selected notes'),()=>removeNotes([...listSelection])),
    iconButton('x',tr('Снять выделение','Clear selection'),()=>{
      const row=listNoteRow(lastListId??listSelection.values().next().value);
      clearListSelection();renderListSelection();row?.focus();
    }));
}
function renderList(areas){
  const list=$('list-stage');list.replaceChildren();
  const {notes}=workspace(), folder=page==='area'?areaById(currentArea):null;
  const grid=folder?.grid,children=folder?areas.filter(a=>a.parentId===folder.id):[];
  list.classList.toggle('folder-list',!!folder);
  if(folder){
    list.append(listFolderPath(areas,currentArea,id=>navigate(id?'area':'list',id)));
    for(const child of children){
      const row=element('button','note-row child-area');row.dataset.areaId=child.id;row.title=areaDisplayName(child);
      const glyph=iconEl(child.grid?.stages?'track':child.grid?'slots':'folder');glyph.style.color=child.color;
      row.append(glyph,element('strong','',row.title),iconEl('chevron'));
      row.onclick=()=>navigate('area',child.id);
      row.oncontextmenu=e=>{e.preventDefault();areaActions(child,{x:e.clientX,y:e.clientY})};
      list.append(row);
    }
  }
  const items=notes.filter(n=>page==='pinned'?isPinned(n):page==='area'?n.areaId===currentArea:true)
    .sort((a,b)=>grid?(grid.stages?(a.slot%grid.cols)-(b.slot%grid.cols):0)||a.slot-b.slot:(b.modified||0)-(a.modified||0));
  if(listSelection.size){
    const visible=new Set(items.map(item=>item.id));
    for(const id of listSelection)if(!visible.has(id))listSelection.delete(id);
    if(!visible.has(lastListId)){lastListId=null;listRangeBase=null}
    if(listRangeBase)for(const id of listRangeBase)if(!visible.has(id))listRangeBase.delete(id);
  }
  if(!items.length && !children.length){
    const empty=element('div','list-empty');
    if(!folder)empty.append(iconEl(page==='pinned'?'pin':'list'));
    empty.append(element('h2','',page==='pinned'?tr('Пока нет закреплённых заметок','No pinned notes yet'):tr('Здесь пока нет заметок','No notes here yet')));
    if(page==='pinned')empty.append(element('p','',tr('Закрепите заметку через меню круга или в редакторе.','Pin a note from its map menu or in the editor.')));
    if(page!=='pinned')empty.append(button(tr('Создать заметку','Create a note'),()=>addNote(),'primary'));list.append(empty);
  }
  const areaIndex=new Map(areas.map(a=>[a.id,a]));
  const fragment=document.createDocumentFragment(),batchSize=32;
  let batch=fragment;
  for(const [index,n] of items.entries()){
    if(items.length>128 && index%batchSize===0){
      batch=element('div','note-list-batch');
      batch.style.setProperty('--batch-height',Math.min(batchSize,items.length-index)*(folder?46:68)+'px');
      fragment.append(batch);
    }
    const entry=element('div','note-list-entry'),check=element('input','note-check');
    check.type='checkbox';check.value=n.id;check.setAttribute('aria-label',tr('Выбрать «{name}»','Select “{name}”',{name:noteTitle(n)}));
    check.onclick=e=>selectListNote(n.id,e,check);
    const row=element('button','note-row'),symbol=element('span','row-symbol'),summary=element('span','note-summary');
    row.dataset.noteId=n.id;
    const canvas=n.type==='canvas',data=n.type==='data',quick=n.type==='quick',locked=isProtectedNote(n);
    symbol.title=locked?protectedNoteTitle():canvas?tr('Заметка-холст','Canvas note'):data?tr('Заметка с данными','Data note'):
      quick?tr('Быстрая заметка','Quick note'):tr('Текстовая заметка','Text note');
    symbol.append(iconEl(locked?'lock':canvas?'board':data?'newData':quick?'newQuick':inSlot(n)?'slots':n.pinned?'pin':'list'));
    const content=data?n.dataText:n.plain;
    const snippet=locked?(concealsTitle(n)?tr('Нужен пароль заметки','Note password required'):tr('Разблокирована','Unlocked')):
      typeof content==='string' && content?content:canvas?tr('Холст','Canvas'):tr('Пустая заметка','Empty note');
    const preview=snippet.length>320?snippet.slice(0,320).replace(/[\uD800-\uDBFF]$/u,'')+'…':snippet;
    summary.append(noteTitleElement('strong',n));
    if(quick&&!locked&&hasQuickDraft(library.active,n.id))
      summary.append(element('small','note-draft-label',tr('Несохранённый черновик','Unsaved draft')));
    if(!folder || (typeof content==='string' && content.trim() && !locked))summary.append(element('small','',preview));
    row.append(symbol,summary);
    const area=areaIndex.get(n.areaId);
    const trackStage=grid?.stages?.[n.slot%grid.cols];
    if(area && !trackStage && (!folder || grid)){
      const coords=area.grid&&Number.isInteger(n.slot)?(Math.floor(n.slot/area.grid.cols)+1)+', '+(n.slot%area.grid.cols+1):'';
      const stage=area.grid?.stages?.[n.slot%area.grid.cols];
      const label=areaDisplayName(area)+(stage?' · '+stage:coords?' · '+coords:'');
      const pill=element('span','area-pill');
      pill.title=label+(coords?' ('+tr('Строка, столбец','Row, column')+' · '+coords+')':'');
      pill.append(areaMarker(area),element('span','area-pill-label',label));row.append(pill);
    }
    if(!trackStage && !folder)row.append(iconEl('chevron'));
    row.onclick=e=>{
      if(e.shiftKey||e.ctrlKey||e.metaKey||listSelection.size)selectListNote(n.id,e,check,row);
      else edit(n.id);
    };
    row.oncontextmenu=e=>{e.preventDefault();context(n.id,e.clientX,e.clientY)};
    entry.append(check,row);
    if(trackStage){
      const choice=element('button','note-stage-choice');
      choice.type='button';choice.setAttribute('aria-haspopup','menu');choice.setAttribute('aria-expanded','false');
      choice.setAttribute('aria-label',tr('Этап заметки «{note}»: {stage}','Stage of “{note}”: {stage}',{note:noteTitle(n),stage:trackStage}));
      choice.title=choice.getAttribute('aria-label');
      choice.append(element('small','',tr('Этап','Stage')),element('span','',trackStage),iconEl('chevronDown'));
      choice.onclick=()=>chooseNoteStage(n,choice);
      entry.append(choice);
    }
    batch.append(entry);
  }
  list.append(fragment);
  renderListSelection();
}
function dot(color){const d=element('span','area-dot');d.style.setProperty('--dot',color);return d}
function areaMarker(area){
  if(!area.grid)return dot(area.color);
  const i=iconEl(area.grid.stages?'track':'slots');i.className='area-grid-mark';i.style.color=area.color;return i;
}
let sidebarTree, treeSpaceId;
function toggleTreeArea(item){
  if(item.expanded)collapsedAreas.add(item.id);else collapsedAreas.delete(item.id);
  renderAreas(workspace().areas);
}
function sidebarSelectionMenu(item,anchor){
  const items=sidebarTree.contextSelection(item);
  if(items.length<2)return false;
  const actions=items.every(row=>row.kind==='note')?selectedNoteActions(items.map(row=>row.id),anchor):
    [{icon:'trash',name:tr('Удалить выбранное','Delete selection'),run:()=>deleteSidebarItems(items)}];
  menu(anchor,actions);return true;
}
function sidebarRow(item){
  const folder=item.kind==='area';
  const row=element('div',folder?'area-tree-row':'tree-note-row');
  const open=element('button',folder?'nav-item area-tree-link':'nav-item tree-note-link');
  open.type='button';open.setAttribute('role','treeitem');
  const glyph=iconEl(item.icon);if(folder)glyph.style.color=item.color;
  const title=element('span',item.concealed?'note-title-spoiler':'',item.concealed?'':item.title);
  if(item.concealed){title.setAttribute('aria-hidden','true');open.setAttribute('aria-label',item.title)}
  open.append(glyph,title);
  if(folder){
    row.dataset.areaId=item.id;
    if(item.branch){
      const toggle=iconButton(item.expanded?'chevronDown':'chevron',
        (item.expanded?tr('Свернуть ','Collapse '):tr('Развернуть ','Expand '))+item.title,()=>toggleTreeArea(item));
      toggle.classList.add('area-disclosure');toggle.tabIndex=-1;
      toggle.setAttribute('aria-expanded',String(item.expanded));open.setAttribute('aria-expanded',String(item.expanded));
      row.append(toggle);
    }else row.append(element('span','area-disclosure-space'));
    open.title=item.path+(item.gridSize?' · '+item.gridSize:'');
    open.onclick=()=>{
      $('shell').classList.remove('mobile-open');updateSidebarToggle();
      if(mapFolders?.owner(item.id))openMapFolder(item.id,{locate:true});
      else showArea(item.id);
    };
    const actions=anchor=>{
      if(sidebarSelectionMenu(item,anchor))return;
      const area=areaById(item.id);if(area)areaActions(area,anchor);
    };
    row.oncontextmenu=e=>{e.preventDefault();actions(e.clientX||e.clientY?{x:e.clientX,y:e.clientY}:open)};
    const more=iconButton('more',tr('Действия с папкой «{name}»','Actions for folder “{name}”',{name:item.title}),e=>actions(e.currentTarget));
    more.classList.add('area-more');more.tabIndex=-1;more.setAttribute('aria-haspopup','menu');
    row.append(open,more);
  }else if(item.kind==='note'){
    open.dataset.noteId=item.id;
    const kind=item.icon==='board'?tr('Заметка-холст','Canvas note'):item.icon==='newData'?tr('Заметка с данными','Data note'):
      item.icon==='newQuick'?tr('Быстрая заметка','Quick note'):tr('Текстовая заметка','Text note');
    open.title=item.icon==='lock'?item.title:item.title+' · '+kind;
    open.onclick=()=>editFromSidebar(item.id);
    open.oncontextmenu=e=>{
      e.preventDefault();const box=open.getBoundingClientRect();
      if(sidebarSelectionMenu(item,e.clientX||e.clientY?{x:e.clientX,y:e.clientY}:open))return;
      context(item.id,e.clientX||box.left,e.clientY||box.bottom,{origin:'sidebar'});
    };
    row.append(open);
  }else{
    open.classList.add('add-area-inline');open.onclick=()=>areaDialog();row.append(open);
  }
  if(folder || item.kind==='note')open.onkeydown=e=>{
    if(!isDeleteKey(e) || e.defaultPrevented || e.isComposing || e.keyCode===229 || e.repeat || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey ||
        !ready || editor || openingNote || lockScreen || reviewing || spaceOperation || popover)return;
    e.preventDefault();e.stopPropagation();
    const items=sidebarTree.selection(item);
    if(items.length>1)deleteSidebarItems(items);
    else if(items.length){
      const target=items[0];
      if(target.kind==='note')removeNotes([target.id]);
      else{const area=areaById(target.id);if(area)deleteFolder(area)}
    }
  };
  return row;
}
function renderAreas(areas){
  sidebarTree??=mountSidebarTree($('areas'),sidebarRow,toggleTreeArea);
  if(lockScreen || !library.active){sidebarTree.clear();return}
  if(treeSpaceId!==library.active){
    sidebarTree.clear();treeSpaceId=library.active;$('areas').closest('nav').scrollTop=0;
  }
  const rows=sidebarRows(areas,workspace().notes,collapsedAreas,n=>({
    title:noteTitle(n),concealed:concealsTitle(n),icon:isProtectedNote(n)?'lock':n.type==='canvas'?'board':n.type==='data'?'newData':n.type==='quick'?'newQuick':'newTextNote'
  }));
  if(!rows.length)rows.push({kind:'add',depth:0,parentId:null,icon:'folder',title:tr('Создать папку','Create folder')});
  sidebarTree.update(rows,tr('Папки и заметки','Folders and notes'));
  syncFolderNavigation();
}
const mapNote=n=>isProtectedNote(n)?{...n,title:noteTitle(n)}:n;
function updateEmptyMap(){
  const space=workspace();
  $('empty').hidden=!showingMap() || tool==='ink' || !!(space.notes.length || graph?.groups.length || mapFolders?.markers.length || space.mapInk?.length);
}
function mapAreas(){
  const space=workspace();
  if(!ready || lockScreen || !library.active)return space.areas;
  const changed=migrateContourFolders(space);
  if(changed.length)dirty({areas:changed});
  return space.areas;
}
function renderMapPlacement(states){
  const {notes}=workspace(),areas=mapAreas();
  if(states.some(state=>Object.hasOwn(state,'areaId')) && notes.some(n=>n.agentTask))mapMetrics=resolveMapMetrics(workspace());
  setMapContents(notes,areas,new Set(states.map(state=>state.id)));
  $('pin-count').textContent=notes.filter(isPinned).length;
  renderNoteTabs();
  renderAreas(areas);
  renderSelection();
}
function setMapContents(notes,areas,placementIds=null){
  const projected=projectMapFolders(notes,areas);
  folderOwners=projected.owners;
  inkProjection=null;
  if(lockScreen || !library.active)mapFolders.update(emptyMap,[],projectMapFolders([],[]));
  else mapFolders.update(workspace(),areas,projected);
  graph.setData(projected.notes.map(mapNote),projected.areas,placementIds);
  mapFolders.highlight(mapSearch?.watch.matches);
  mapFolders.sync(graph);
}
function mainMapInk(){
  const items=workspace().mapInk;
  if(!items?.length || !folderOwners.size)return items || [];
  if(inkProjection?.source!==items)inkProjection={source:items,visible:items.filter(i=>!folderOwners.has(i.areaId))};
  return inkProjection.visible;
}
function render(){
  const {notes}=workspace(),areas=mapAreas();
  renderQuickDrafts();
  if(page==='area' && !areas.some(a=>a.id===currentArea)){
    const live=new Set(areas.map(a=>a.id));
    currentArea=areaPath(workspace().areas,currentArea).reverse().find(a=>live.has(a.id))?.id ?? null;
    if(!currentArea)page='list';
  }
  renderNoteTabs();
  agents.reconcile();
  editor?.refreshAgentTasks?.(workspace().notes);
  editor?.refreshDetails?.(workspace().notes,workspace().areas);
  syncMapVisibility();
  quickLook?.refresh();
  const map=showingMap(),area=areaById(currentArea);
  const views={map:tr('Карта заметок','Note map'),list:tr('Все заметки','All notes'),pinned:tr('Закреплённые','Pinned notes'),tasks:tr('Открытые задачи','Open tasks')};
  const title=views[page]||(area?areaDisplayName(area):tr('Папка','Folder'));
  $('crumb-page').textContent=page==='map'?tr('Карта','Map'):title;
  const hasSpace=!!library.active;
  $('space-name').textContent=$('crumb-space').textContent=hasSpace?spaceTitle(library.active,folderSession?.link??workspace()):tr('Выберите пространство','Choose a space');
  $('shell').classList.toggle('no-space',!hasSpace);
  $('space-welcome').hidden=hasSpace;
  $('welcome-folder').hidden=!native?.PickFolder;
  $('welcome-server').hidden=!native?.ConnectSpaceServer;
  if(!hasSpace){
    const existing=Object.keys(library.spaces).length>0;
    $('welcome-create').replaceChildren(iconEl(existing?'layers':'plus'),document.createTextNode(existing?
      tr('Выбрать пространство','Choose a space'):tr('Создать пространство','Create space')));
  }
  for(const control of document.querySelectorAll('[data-page],#new-area,#search'))control.disabled=!hasSpace;
  $('all-count').textContent=notes.length;$('pin-count').textContent=notes.filter(isPinned).length;
  document.querySelectorAll('[data-page]').forEach(b=>{
    const active=b.dataset.page===page;
    b.classList.toggle('active',active);
    if(active)b.setAttribute('aria-current','page');else b.removeAttribute('aria-current');
  });
  renderAreas(areas);
  $('map-stage').hidden=!map;$('list-stage').hidden=map;
  mapMetrics=map && !lockScreen?resolveMapMetrics(workspace()):null;
  graph.setView(library.view);setMapContents(notes,areas);
  if(mapSearch)refreshMapSearch();
  if(ink?.active)ink.refreshSelection();
  if(tool==='link')renderLinkHint();
  reading?.invalidate();routes?.refresh();
  if(!graph.selectedInkIds.size && !graph.selectedAreaIds.size && (selected || graph.selectedIds.size<2))graph.select(selected);
  updateEmptyMap();$('try-demo').hidden=library.active==='demo'||!!library.demoHidden;
  $('view').hidden=!map&&page!=='area';
  $('view').replaceChildren(iconEl(map?'sliders':area?.grid?'slots':'folder'),
    document.createTextNode(map?tr('Вид','View'):area?.grid?tr('Сетка','Grid'):tr('Папка','Folder')));
  document.querySelector('.surface-actions').hidden=page==='tasks';
  if(page==='tasks'){
    $('list-selection').hidden=true;
    if(!hasSpace || lockScreen)$('list-stage').replaceChildren();
    else if(!editor)openTasks.render(notes,library.active);
  }else if(!map)renderList(areas);
  else{
    $('list-selection').hidden=true;
    if($('list-stage').firstElementChild?.classList.contains('workspace-tasks'))$('list-stage').replaceChildren();
  }
  renderSelection();
}
let openingSearch=false,searchLifetime=null,activeSearch=null;
function renderSearchHeader(){
  const active=!!mapSearch;
  $('search-label').hidden=active;
  $('map-search-query').hidden=$('map-search-count').hidden=$('clear-map-search').hidden=!active;
  const state=mapSearch?.state;
  let label=state?.query || '';
  if(state && !label){
    const area=areaById(state.area);
    label=[state.type && searchNoteTypeLabel(state.type),
      area?areaDisplayName(area):state.area==='_none'?tr('Верхний уровень','Top level'):
        state.area && tr('Папка недоступна','Folder unavailable'),
      state.flags.pinned && tr('Закреплённые','Pinned')].filter(Boolean).join(' · ');
  }
  $('map-search-query').textContent=label;
  const count=active?tr('Результаты · {count}','Results · {count}',{count:mapSearch.watch.matches.size}):'';
  const badge=$('map-search-count');
  if(badge.textContent!==count){
    badge.textContent=count;
    badge.dataset.total=active?String(mapSearch.watch.matches.size):'';
  }
  if(active)$('search').setAttribute('aria-label',[tr('К результатам поиска','Back to search results'),label,count].filter(Boolean).join(' · '));
  else $('search').removeAttribute('aria-label');
}
function refreshMapSearch(force=false){
  // Drop stale IDs before repainting if another device removes or seals a note.
  let changed=false;
  const {matches}=mapSearch.watch;
  for(const id of matches.keys()){
    const record=byId(id);
    if(!record || isProtectedNote(record)){matches.delete(id);changed=true}
  }
  let anchors;
  if(changed || force){
    graph.setSearchMatches(matches.keys());
    anchors=mapFolders.highlight(matches);
    sidebarTree?.setMatches(matches);
  }
  renderSearchHeader();
  return anchors;
}
function clearMapSearch(returnToOrigin=false){
  if(!mapSearch)return;
  const {origin,watch}=mapSearch;mapSearch=null;watch.close();
  graph.setSearchMatches(null);mapFolders.highlight(null);sidebarTree?.setMatches(null);renderSearchHeader();
  graph.restoreCamera(origin.camera);
  if(returnToOrigin){
    let focus;
    if(origin.page!=='map' && (origin.page!=='area' || areaById(origin.area))){
      navigate(origin.page,origin.area,{keepTaskList:true});
      const list=$('list-stage');
      list.scrollTop=origin.scroll;
      focus=origin.taskKey?list.querySelector('[data-task-key="'+CSS.escape(origin.taskKey)+'"]'):listNoteRow(origin.rowId);
    }
    if(origin.folder && mapFolders.owner(origin.folder) && showingMap()){mapFolders.open(origin.folder);focus=mapFolders.panel}
    if(origin.note && byId(origin.note))edit(origin.note,origin.back,null,{visit:origin.visit});
    else (focus || (showingMap()?$('graph'):$('search'))).focus({preventScroll:true});
  }
}
function refreshOpenSearch(delta){
  if(lockScreen || closingApp)return;
  if(mapSearch){
    if(!delta || Object.hasOwn(delta.set||{},'notes') || delta.unset?.includes('notes') ||
      (mapSearch.state.area && (delta.lists?.areas || Object.hasOwn(delta.set||{},'areas') || delta.unset?.includes('areas'))))mapSearch.watch.update();
    else if(delta.lists?.notes)mapSearch.watch.update([...(delta.lists.notes.remove||[]),...(delta.lists.notes.upsert||[]).map(note=>note.id)]);
  }
  if(!activeSearch)return;
  const space=workspace(),areas=space.areas;
  // A note arriving or leaving can change which folders appear in the scope picker.
  const changes=delta?.lists?.notes || delta?.set?.notes ? {...delta,set:{...delta.set,areas:true}} : delta;
  activeSearch.refresh({notes:space.notes,areas},changes);
}
async function search(initialState=mapSearch?.state ?? {},onDismiss){
  if(!ready||lockScreen||closingApp||spaceOperation||openingSearch||document.querySelector('.vs-shade'))return;
  cancelTransfers();
  openingSearch=true;
  searchLifetime?.abort();
  const lifetime=new AbortController();
  searchLifetime=lifetime;
  const origin=editor,originId=selected;
  const mapOrigin=mapSearch?.origin ?? {camera:routeCamera ?? graph.captureCamera(),page,area:currentArea,folder:mapFolders.id,
    scroll:$('list-stage').scrollTop,taskKey:document.activeElement?.dataset.taskKey,
    rowId:document.activeElement?.closest?.('.note-row[data-note-id]')?.dataset.noteId,
    note:origin?originId:null,visit:origin?.visit,back:origin?.returnToResults};
  const returnToOrigin=origin?edit.bind(null,originId,origin.returnToResults,null,{visit:origin.visit}):onDismiss;
  const unavailable=()=>lifetime.signal.aborted || lockScreen || closingApp || spaceOperation;
  async function leaveEditor(){
    if(reviewing)await folderPoll;
    if(editorMerge)await editorMerge.catch(()=>{});
    if(unavailable() || editor!==origin)return false;
    if(origin && !await origin.prepareClose())return false;
    return !unavailable() && !editor;
  }
  closeMenu();
  try{
    const {openSearch,watchSearchMap}=await import('./search.js');
    if(reviewing)await folderPoll;
    if(editorMerge)await editorMerge.catch(()=>{});
    if(lockScreen||closingApp||spaceOperation||!ready||lifetime.signal.aborted)return;
    editor?.flush?.();
    const dialog=openSearch({notes:workspace().notes,areas:workspace().areas,
      spaceName:spaceTitle(library.active,folderSession?.link??workspace()),initialState,signal:lifetime.signal,
      defaultArea:origin?byId(originId)?.areaId:folderForView(),inFolder:areaId=>!!mapFolders.owner(areaId),
      onClose:()=>{
        if(searchLifetime===lifetime)activeSearch=null;
        if(reviewing)$('shell').inert=true;
      },
      onDismiss:async()=>{
        if(reviewing)await folderPoll;
        if(!lifetime.signal.aborted && !lockScreen && !closingApp)onDismiss?.();
      },
      onCreate:async(title,areaId)=>{
        if(!await leaveEditor())return;
        if(areaId && !areaById(areaId)){
          notify(tr('Папка больше недоступна. Заметка не создана.','The folder is no longer available. No note was created.'));
          return;
        }
        clearMapSearch();
        if(areaId!==folderForView()){
          if(areaId)showArea(areaId);else navigate('map');
        }
        addNote(graph.worldCenter(),'text',areaId?{areaId}:null,title);
      },
      onReveal:async id=>{
        if(!await leaveEditor())return;
        const note=byId(id);
        if(!note || isProtectedNote(note))return;
        navigate('map');
        if(mapFolders.owner(note.areaId)){
          openMapFolder(note.areaId,{locate:true});
          mapFolders.revealNote(id);
          return;
        }
        graph.resize();
        selected=id;graph.focus(id);renderSelection();
        $('graph').focus({preventScroll:true});
        // A distant node has no visible bounds until the camera reaches it.
        const flight=graph.target;
        function cue(){
          if(unavailable() || !showingMap() || selected!==id || editor || mapFolders.id || graph.drag || graph.pinch)return;
          if(flight && graph.target===flight)requestAnimationFrame(cue);
          else if(!graph.target)graph.showReturnCue(id);
        }
        cue();
      },
      onShowOnMap:async(hits,state)=>{
        const searchRevision=revision;
        if(!await leaveEditor())return;
        if(!showingMap())navigate('map',null,{keepTaskList:true});
        routes?.reset();cancelNoteTransition();reading?.hide();
        // Cancel an old camera flight before framing the results.
        graph.restoreCamera(graph.captureCamera());graph.resize();
        mapSearch?.watch.close();
        const watch=watchSearchMap({hits,state,workspace,getNote:byId,onChange:()=>refreshMapSearch(true),
          onError:()=>{clearMapSearch();notify(tr('Не удалось обновить подсветку. Откройте поиск и уточните запрос.','Could not update highlights. Open search and refine the query.'))}});
        mapSearch={origin:mapOrigin,state,watch};
        mapFolders.close();
        const anchors=refreshMapSearch(true);
        graph.frameSearchMatches(watch.matches.keys(),anchors);
        if(revision!==searchRevision)watch.update();
        $('graph').focus({preventScroll:true});
      },
      onOpen:async(id,state,target)=>{
        const original=byId(id);
        if(reviewing)await folderPoll;
        if(editorMerge)await editorMerge.catch(()=>{});
        const searchable=()=>{
          const note=byId(id);
          return !lifetime.signal.aborted && !lockScreen && !closingApp && note && !isProtectedNote(note);
        };
        if(!searchable())return;
        if(origin && id===originId){
          if(target && byId(id)===original)origin.revealSearchMatch(target);
          return;
        }
        if(origin && !await origin.prepareClose())return;
        if(!searchable())return;
        if(byId(id)!==original)target=null;
        edit(id,search.bind(null,state,returnToOrigin),target);
      }});
    if(dialog)activeSearch=dialog;
  }
  catch(error){notify(tr('Не удалось открыть поиск. ','Could not open search. ')+String(error))}
  finally{openingSearch=false}
}
const narrowSidebar=matchMedia('(max-width:680px)');
function folderForView(){
  if(page==='area')return currentArea;
  return showingMap()?(mapFolders?.id ?? (areaById(currentArea)?.grid?currentArea:null)):null;
}
function syncFolderNavigation(){
  const map=showingMap(),folder=areaById(folderForView());
  $('workspace-view-switch').hidden=!library.active || !!lockScreen;
  $('workspace-view-map').setAttribute('aria-pressed',String(map));
  $('workspace-view-list').setAttribute('aria-pressed',String(page==='list' || page==='area'));
  if(map)$('crumb-page').textContent=folder?areaDisplayName(folder):tr('Карта','Map');
  updateFolderPath($('crumb-page'),workspace().areas,map && library.active && !lockScreen && !editor && !tabHandoff ? folder?.id : null,id=>{
    if(!showingMap() || !ready || editor || openingNote || reviewing || spaceOperation || lockScreen || closingApp)return;
    if(id)showArea(id);else navigate('map');
  });
  if(noteSession?.note)sidebarTree?.setCurrent('note',noteSession.note.id);
  else sidebarTree?.setCurrent('area',folder?.id);
}
function updateSidebarToggle(){
  const open=narrowSidebar.matches?$('shell').classList.contains('mobile-open'):!$('shell').classList.contains('collapsed');
  const b=$('sidebar-toggle'),label=open?tr('Скрыть боковую панель','Hide sidebar'):tr('Показать боковую панель','Show sidebar');
  b.title=shortcutLabel(label+' (Ctrl+\\)');b.setAttribute('aria-keyshortcuts',shortcutAria('Ctrl+\\'));b.setAttribute('aria-label',label);b.setAttribute('aria-expanded',String(open));
  b.replaceChildren(iconEl(open?'panelClose':'panelOpen'));
}
function toggleSidebar(){
  $('shell').classList.toggle(narrowSidebar.matches?'mobile-open':'collapsed');updateSidebarToggle();
}
function isDeleteKey(event){
  return event.key==='Delete' || (event.key==='Backspace' && isMacPlatform());
}
function loadLibraryLanguages(){
  setLanguagePacks(library.languagePacks ?? []);
  translateStatic();
}
function refreshLanguage(){
  stageControls?.reset();
  ink?.refreshLanguage();
  translateStatic();closeMenu();$('toast').hidden=true;
  if(translateDemoSamples(library.spaces.demo))dirty({spaceId:'demo',all:true});
  status();syncBadge();updateSidebarToggle();render();
}
function chooseLanguage(code){
  const persisted=setLanguage(code);
  refreshLanguage();
  if(!persisted)notify(tr('Выбор языка действует до закрытия окна.','Your language choice will last until this window closes.'));
}
function saveExtensions(items,changed){
  if(changed.type==='language'){
    const packs=items.filter(item=>item.type==='language');
    const previous=getLanguage();
    setLanguagePacks(packs);
    if(packs.length)library.languagePacks=packs;
    else delete library.languagePacks;
    dirty({settings:['languagePacks']});
    if(previous!==getLanguage() || changed.locale===getLanguage())refreshLanguage();
  }else{
    library.plugins=items.filter(item=>item.type!=='language');
    dirty({settings:['plugins']});
  }
}
function launchExtensions(command=null,position=null){
  const spaceId=library.active, session=folderSession;
  function getWorkspace(){
    if(!ready || library.active!==spaceId || folderSession!==session || lockScreen || closingApp ||
        reviewing || editorMerge || spaceOperation || policyWrite || openingNote || editor)return null;
    return workspace();
  }
  if(!getWorkspace())return;
  openExtensions({workspace:workspace(),getWorkspace,hasWorkspace:!!spaceId,plugins:[...library.plugins,...(library.languagePacks??[])],
    command,onSavePlugins:saveExtensions,onSelectLanguage:chooseLanguage,notify,
    onOpenNote:id=>{
      const space=getWorkspace(),note=space?.notes.find(n=>n.id===id);
      if(note && !isProtectedNote(note))edit(id);
    },
    onRequest:(method,params,{noteId})=>{
      const space=getWorkspace();
      if(!spaceId || !space)throw Error(tr('Пространство сейчас недоступно.','The workspace is currently unavailable.'));
      return applyExtensionNoteRequest(space,method,params,{noteId,position:position??graph.worldCenter(),
        onChange:note=>{dirty({notes:[note]});render()}});
    }});
}
function bindUI(){
  $('sync-review').onclick=reviewPendingChanges;
  window.addEventListener('focus',()=>queueSync(150));
  window.addEventListener('online',()=>{if(folderSession)folderSession.nextExchange=0;queueSync(20)});
  window.addEventListener('offline',()=>{if(folderSession?.connection?.address){folderSession.nextExchange=0;queueSync(20)}});
  document.addEventListener('visibilitychange',()=>{
    if(document.hidden)saveMapView();else queueSync(100);
    syncMapVisibility();
  });
  window.addEventListener('pagehide',saveMapView);
  const resumeFolderPoll=()=>{if(folderSession?.pollAfterGesture)queueSync(60)};
  for(const type of ['pointerup','pointercancel','lostpointercapture'])
    document.addEventListener(type,resumeFolderPoll,{capture:true});
  narrowSidebar.addEventListener('change',updateSidebarToggle);updateSidebarToggle();
  $('workspace-switch').onclick=e=>spaceMenu(e.currentTarget);
  $('workspace-create').onclick=()=>newSpaceForm();
  $('welcome-create').onclick=e=>Object.keys(library.spaces).length?spaceMenu(e.currentTarget):newSpaceForm();
  $('welcome-folder').onclick=attachSpace;
  $('welcome-server').onclick=serverSettings;
  document.querySelectorAll('[data-page]').forEach(b=>b.onclick=()=>navigate(b.dataset.page));
  $('sidebar-toggle').onclick=toggleSidebar;
  mountSidebarWidth($('shell'),$('sidebar-resize'),narrowSidebar);
  $('workspace-view-map').onclick=()=>{
    if(showingMap()){if(folderForView())navigate('map');return}
    const folder=folderForView();
    if(folder)showArea(folder);else navigate('map');
  };
  $('workspace-view-list').onclick=()=>{
    if(page==='list' || page==='area')return;
    const folder=folderForView();
    if(folder)navigate('area',folder);else navigate('list');
  };
  $('new-area').onclick=()=>areaDialog();$('try-demo').onclick=()=>switchSpace('demo');
  const folderSeat=()=>showingMap() && mapFolders.id?{areaId:mapFolders.id}:null;
  $('new-note').onclick=$('first-note').onclick=()=>addNote(graph.worldCenter(),'text',folderSeat());
  $('map-add').onclick=e=>{
    const items=otherNoteTypes(graph.worldCenter(),folderSeat());
    if(native?.ReadNoteImport && library.active)items.push(importMenuItem());
    if(showingMap())items.push(null,
      {icon:'folder',name:tr('Папка…','Folder…'),run:()=>areaDialog(null,{parentId:null,point:graph.worldCenter(),startAsFolder:true})},
      {icon:'slots',name:tr('Сетка…','Grid…'),run:()=>areaDialog(null,{startAsGrid:true})});
    menu(e.currentTarget,items);
  };
  $('import-notes-empty').hidden=!native?.ReadNoteImport;
  $('import-notes-empty').onclick=showNoteImport;
  $('cancel-link').onclick=()=>chooseTool('select');
  for(const [id,changeView] of [
    ['plus',()=>zoomMap(1.2)],['minus',()=>zoomMap(1/1.2)],
    ['actual-size',()=>zoomMap(1/graph.zoom)],['fit',()=>graph.fit()]
  ]){
    $(id).onclick=event=>{
      changeView();
      // A pointer user can act on the selection immediately. Keep keyboard focus
      // on the button when it was activated with Enter or Space.
      if(event.detail>0)$('graph').focus({preventScroll:true});
    };
  }
  $('map-stage').querySelectorAll('[data-tool]').forEach(b=>b.onclick=()=>chooseTool(tool===b.dataset.tool && (tool==='link'||tool==='ink')?'select':b.dataset.tool));
  $('view').onclick=e=>{
    if(page==='area'){areaActions(areaById(currentArea),e.currentTarget);return}
    if($('map-stage').dataset.routeMode==='list')routes.reset();
    const options=[
      ['manualLayout','pointer',tr('Свободная расстановка','Free layout'),tr('Расставлять заметки вручную и скрыть линии связей','Position notes by hand and hide link lines')],
      ['labels','text',tr('Названия заметок','Note titles')],
      ...(!graph.view.manualLayout ? [['links','link',tr('Линии связей','Link lines')]] : []),
      ['grid','grid',tr('Точечная сетка','Dot grid')],['reading','zoomIn',tr('Читать приближением','Read as you zoom')]
    ].map(([key,symbol,name,title])=>({
      name,title,icon:symbol,checked:graph.view[key],run:()=>{library.view[key]=!graph.view[key];graph.setView(library.view);dirty({settings:['view']})}
    }));
    menu(e.currentTarget,[...options,null,{icon:'route',name:tr('Маршруты','Routes'),run:()=>{
      mapFolders.close();if(tool!=='select')chooseTool('select');routes.open($('view'));
    }}]);
  };
  $('help').onclick=showHelp;$('search').onclick=()=>search();$('settings').onclick=settings;
  $('clear-map-search').onclick=()=>clearMapSearch(true);
  $('agent-session').onclick=()=>{const s=agents.current;if(s)showAgent(s.rootId,s.mode)};
  document.addEventListener('keydown',e=>{
    const find=e.code==='KeyF' && e.shiftKey, save=e.code==='KeyS' && !e.shiftKey && ((editor && !editor.element.inert) || ink?.editingText);
    if(!(find||save)||!primaryCommand(e)||e.isComposing||e.keyCode===229||e.defaultPrevented)return;
    if(!ready||!library.active||spaceOperation||openingNote||lockScreen||reviewing)return;
    if(document.querySelector('.shade,dialog[open],[role="dialog"]:not(.vd-editor)'))return;
    e.preventDefault();e.stopPropagation();
    if(!e.repeat){
      if(!save)search();
      else if(editor)void saveOpenEditor();
      else{ink.flushText();flush().catch(reportWriteError)}
    }
  },true);
  document.addEventListener('keydown',e=>{
    if(e.defaultPrevented||e.isComposing||e.keyCode===229||e.altKey)return;
    const command=primaryCommand(e);
    if((e.ctrlKey||e.metaKey) && !command)return;
    if(!ready||!library.active||spaceOperation||openingNote||openingSearch||reviewing||editor||lockScreen||popover||
        document.querySelector('.shade,[role="dialog"],dialog[open]'))return;
    if(e.target.isContentEditable || e.target.closest?.('input:not([type=checkbox]),textarea,select'))return;
    const mapFocused=showingMap() && (e.target===document.body || e.target.closest?.('.page'));
    if(mapFocused && ink?.active){
      if(!command && e.key==='Escape' && ink.cancel()){e.preventDefault();return}
      if(!command && isDeleteKey(e)){e.preventDefault();if(!e.repeat)ink.deleteSelection();return}
      if(ink.busy)return;
    }
    if(mapFocused && routes.keydown(e))return;
    if(mapFocused && command && e.code==='KeyG' && canChangeMapGroup()){
      e.preventDefault();
      if(!e.repeat)changeMapGroup(e.shiftKey?'ungroup':'group');
      return;
    }
    if(!command && !e.shiftKey && e.key==='Escape'){
      if(e.repeat)return;
      if(mapFolders.id){e.preventDefault();mapFolders.close(true);return}
      if(mapSearch){e.preventDefault();clearMapSearch(true);return}
      selected=null;graph.select(null);clearListSelection();chooseTool('select');renderSelection();renderListSelection();return;
    }
    if(!showingMap() && page!=='tasks' && (e.key==='ArrowDown' || e.key==='ArrowUp') &&
        $('list-stage').contains(e.target) && e.target.matches('.note-check,.note-row[data-note-id]')){
      const current=e.target.closest('.note-list-entry').querySelector('.note-row');
      const rows=listRows(),next=rows[rows.indexOf(current)+(e.key==='ArrowUp'?-1:1)];
      e.preventDefault();
      if(!next)return;
      const check=next.parentElement.querySelector('.note-check');
      const control=e.target===current?next:check;
      if(e.shiftKey){
        lastListId??=current.dataset.noteId;
        selectListNote(next.dataset.noteId,e,check,control);
      }else{
        if(!command){clearListSelection();renderListSelection()}
        control.focus({preventScroll:true});
      }
      if(!e.shiftKey)next.parentElement.scrollIntoView({block:'nearest'});
      return;
    }
    if(command && !e.shiftKey && e.code==='KeyA'){
      if(e.target===$('graph') && showingMap()){
        e.preventDefault();
        if(!e.repeat && !graph.drag && !graph.pinch && !$('map-stage').dataset.routeMode){
          if(tool!=='select')chooseTool('select');
          graph.changeSelection(new Set(graph.nodes.keys()),null,new Set(mainMapInk().map(item=>item.id)));
        }
      }else if(!showingMap() && page!=='tasks' && $('list-stage').contains(e.target)){
        e.preventDefault();
        if(!e.repeat){
          clearListSelection();
          for(const row of listRows())listSelection.add(row.dataset.noteId);
          renderListSelection();
        }
      }
      return;
    }
    if(command && !e.shiftKey && e.code==='KeyZ' && lastMapAction(workspace())){
      e.preventDefault();if(!e.repeat)undoWorkspaceChange();return;
    }
    if(command && !e.shiftKey && e.code==='KeyK'){e.preventDefault();if(!e.repeat)search();return}
    if(command && e.code==='KeyN'){e.preventDefault();if(!e.repeat)addNote(graph.worldCenter(),e.shiftKey?'canvas':'text',folderSeat());return}
    if(command && !e.shiftKey && e.code==='Backslash'){e.preventDefault();if(!e.repeat)toggleSidebar();return}
    if(command)return;
    if(e.key==='?' || (e.key==='F1' && !e.shiftKey)){e.preventDefault();if(!e.repeat)showHelp();return}
    if(isDeleteKey(e) && !e.shiftKey && !e.repeat){
      if(showingMap() && e.target===$('graph') && tool==='select' && !graph.drag && !graph.pinch && !$('map-stage').dataset.routeMode){
        const area=areaById(graph.selectedAreaId);
        if(area){e.preventDefault();deleteFolder(area)}
        else if(graph.selectedAreaIds.size>1){e.preventDefault();removeNotes([],Array.from(graph.selectedAreaIds))}
        else if(graph.selectedInkIds.size && graph.selectedIds.size){
          e.preventDefault();notify(tr('Для удаления заметок выделите их отдельно.','Select the notes separately to delete them.'));
        }else if(graph.selectedInkIds.size){
          e.preventDefault();
          const change=deleteMapInk(workspace(),graph.selectedInkIds);
          if(change){
            dirty({removedInk:change.removed.map(({item})=>item.id)});
            graph.refreshMapGroups();graph.repaint();updateEmptyMap();
            notify(tr('Удалено рисунков · {count}','Drawings deleted · {count}',{count:change.removed.length}),undoButton());
          }
        }else if(graph.selectedIds.size){e.preventDefault();removeNotes([...graph.selectedIds])}
      }else if(!showingMap() && page!=='tasks' && ($('list-stage').contains(e.target) || $('list-selection').contains(e.target))){
        const row=e.target.closest('[data-note-id]');
        const ids=listSelection.size?[...listSelection]:row?[row.dataset.noteId]:[];
        if(ids.length){e.preventDefault();removeNotes(ids)}
      }
      return;
    }
    if(!mapFocused || graph.drag || graph.pinch)return;
    if(e.key==='+' || e.key==='=' || e.key==='-' || e.key==='0'){
      e.preventDefault();
      if(e.key==='0')zoomMap(1/graph.zoom);
      else zoomMap(e.key==='-'?1/1.2:1.2);
      return;
    }
    if(e.shiftKey || e.repeat)return;
    if(e.code==='KeyF'){e.preventDefault();graph.fit();return}
    const nextTool={KeyV:'select',KeyH:'hand',KeyL:'link',KeyP:'ink'}[e.code];
    if(nextTool){e.preventDefault();chooseTool(nextTool);return}
    if(e.key==='Enter'&&e.target===$('graph')&&selected){e.preventDefault();editFromMap(selected)}
  });
}
async function loadDesktopLibrary(){
  await native.ResetAgentConnections?.();
  await native.ForgetRememberedNotes?.();
  // A WebView reload starts with a fresh idle timer and no remembered unlocks.
  await native.ForgetSuspendedFolderKeys?.();
  let resume='';
  let loaded;
  for(;;){
    if(lockDuringStartup){
      lockDuringStartup=false;
      if(await native.IsProjectProtected())await native.LockProject();
    }
    try{
      loaded=await native.Load();library=readLibrary(loaded);
      projectProtected=await native.IsProjectProtected();
    }catch(error){
      if(String(error?.message||error).split('|')[0]!=='VD_LOCKED')throw error;
      if(lockDuringStartup)continue;
      projectProtected=true;
      const deviceAccess=deviceUnlocks(native,{scope:'project'},{
        touchID:native.UnlockProjectWithTouchID && (async()=>{
          loaded=await native.UnlockProjectWithTouchID();library=readLibrary(loaded);
        }),
        savedUnlock:native.UnlockProjectWithSavedKey && (async()=>{
          loaded=await native.UnlockProjectWithSavedKey();library=readLibrary(loaded);
        })
      });
      const opened=await showVaultUnlock({...deviceAccess,onEnrollmentError:showAccessWarning,
        onUnlock:async password=>{loaded=await native.UnlockProject(password);library=readLibrary(loaded)}
      });
      if(!opened || lockDuringStartup){lockDuringStartup=true;continue}
    }
    resume=(await native.TakeResumeNote())||resume;
    if(lockDuringStartup)continue;
    if(native.SaveCatalogPatch && native.CatalogRevision){
      catalogRevision=await native.CatalogRevision();
      catalogRecords=new CatalogRecords(loaded?JSON.parse(loaded):library,library);
      catalogRecords.markAll(); // Persist migrations applied by readLibrary before accepting later record edits.
      loaded=null;
    }else catalogSnapshot=serializeLibrary(library);
    loadLibraryLanguages();
    const entry=library.spaces[library.active];
    if(isFolderSpace(entry)){
      let notice='';
      try{
        const info=await native.InspectSpaceFolder(entry.folder);
        folderSession=await readSpaceFolder(native,info,promptForVault,entry);
      }catch(error){notice=storageErrorMessage(error)}
      if(lockDuringStartup){
        if(folderSession)await native.CloseFolderSpace(folderSession.folder);
        folderSession=null;continue;
      }
      if(folderSession)library.spaces[library.active]=folderSession.link;
      else{
        deferredStartupFolder=library.active;
        library=localFallback(library);resume='';startupNotice=notice;
      }
    }
    return resume;
  }
}
async function init(){
  initTheme();
  $('quick-drafts').onclick=openQuickDrafts;
  quickDraftChanges.addEventListener('change',refreshQuickDrafts);
  configureTitleSpoilers(document);
  noteTabs=mountNoteTabs($('note-tabs'),{onOpen:id=>changeNoteTab(id),onClose:(id,keyboard)=>changeNoteTab(id,true,keyboard),
    onMove:moveNoteTab,onTravel:travel,onReopen:reopenTab,onFocusMode:()=>readingMode.toggle()});
  readingMode=mountReadingMode({getEditor:()=>editor,allowed:canTravel});
  tabTransfer=mountTabTransfer({getEditor:()=>editor,available:canTravel,activate:changeNoteTab,notify,
    canOpen:key=>{
      const target=byId(tabRecordId(key));
      return !!target && !isProtectedNote(target) && !noteSession?.protected;
    }});
  document.addEventListener('keydown',e=>{
    if(e.defaultPrevented || e.isComposing || e.keyCode===229)return;
    const reopen=primaryCommand(e) && e.shiftKey && e.code==='KeyT';
    const arrow=e.altKey && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.target.closest('.note-tab') &&
      !(isMacPlatform() && (e.target.isContentEditable || e.target.closest('input,textarea'))) &&
      (e.key==='ArrowLeft' || e.key==='ArrowRight');
    const bracket=isMacPlatform() && primaryCommand(e) && !e.shiftKey && ['BracketLeft','BracketRight'].includes(e.code);
    if(!(arrow || bracket || reopen) || !canTravel())return;
    e.preventDefault();e.stopPropagation();
    if(e.repeat)return;
    if(reopen)void reopenTab();
    else void travel((arrow?e.key==='ArrowLeft':e.code==='BracketLeft')?-1:1);
  },true);
  for(const name of ['mousedown','mouseup','auxclick'])document.addEventListener(name,e=>{
    if(e.button!==3 && e.button!==4)return;
    e.preventDefault();e.stopPropagation();
    if(e.type==='mouseup')void travel(e.button===3?-1:1);
  },true);
  translateStatic();status();
  paintIcons();drawAtlas($('atlas'));
  window.addEventListener('videron:themechange',()=>{
    drawAtlas($('atlas'));graph?.repaint();reading?.invalidate();
  });
  native=window.go?.main?.App;
  noteHistories=new NoteHistorySessions(native);
  if(!native&&(!/^https?:$/.test(location.protocol)||!['localhost','127.0.0.1','[::1]'].includes(location.hostname)))
    throw new Error(tr('Не удалось подключить локальное хранилище.','Could not connect to local storage.'));
  if(native&&window.runtime){
    window.runtime.EventsOn('videron:agent-call',(g,r,tool,params)=>agents.handle(g,r,tool,params));
    idle=createIdleLock({onIdle:requestLock});
    async function consumeLock(){
      if(await native.ConsumeSessionLock())requestLock();
    }
    window.runtime.EventsOn('videron:session-lock',()=>{
      requestLock();void native.ConsumeSessionLock();
    });
    window.addEventListener('focus',consumeLock);
    document.addEventListener('visibilitychange',()=>{if(!document.hidden)void consumeLock()});
    await consumeLock();
    let closing=false;
    window.runtime.EventsOn('videron:close-requested',async()=>{
      if(closing)return;closing=true;
      try{
        if(!await confirmQuickNoteExit()){closing=false;return}
        ink?.flushText();
        saveMapView();
        closingApp=true;endAgentAccess();dismissWorkspaceConflicts();dismissWorkspaceServer();
        dismissNoteImport?.();
        dismissWorkspaceNoteExport();
        dismissQuickNoteCapture();
        if(folderPoll)await folderPoll.catch(()=>{});
        if(spaceOperation){await interruptVaultDialogs();await spaceOperation.catch(()=>{})}
        if(openingNote){await interruptVaultDialogs();await openingNote}
        if(locking)await locking;
        if(ready&&lockScreen){closingApp=closing=false;return}
        if(policyWrite)await policyWrite;
        if(editor && !await editor.prepareClose()){closingApp=closing=false;queueSync();return}
        if(ready){cancelTransfers();graph.flushPositions();await flush()}
        if(ready)await finishServerWrites();
        forgetQuickNoteDrafts();
        await native.FinishClose();
      }catch(error){closingApp=closing=false;queueSync();reportWriteError(error)}
    });
    await native.EnableCloseGuard();
  }
  let resume='';
  if(native)resume=await loadDesktopLibrary();
  else{
    library=readLibrary(localStorage.getItem(storageKey));
    loadLibraryLanguages();
    catalogSnapshot=serializeLibrary(library);
    if(isFolderSpace(library.spaces[library.active])){
      deferredStartupFolder=library.active;
      library=localFallback(library);startupNotice=tr('Откройте папку пространства в настольном приложении.','Open the space folder in the desktop app.');
    }
  }
  const demoChanged=translateDemoSamples(library.spaces.demo);
  $('shell').hidden=false;
  const stage=$('map-stage');
  mapFolders=mountMapFolders(stage,{openNote:editFromFolder,actions:areaActions,remove:deleteFolder,files:importMapFolderFiles,
    onNoteMenu:(id,x,y,folderSelection,folderId)=>context(id,x,y,{origin:'folder',folderSelection,folderId}),
    previewNote:id=>quickLook.show(id,'folder'),
    spaceId:()=>library.active,arrangeFolder:arrangeFolderOnMap,
    folderMetric:id=>mapMetrics?.areas.get(id),
    tabs:{
      pinned:id=>tabsForSpace().includes(folderTabKey(id)),
      drop:(point,id)=>noteTabs.folderDrop(point,folderTabKey(id)),
      pin:pinMapFolderTab,unpin:unpinMapFolderTab
    },
    onFolderChange:()=>{renderNoteTabs();syncFolderNavigation();queueMicrotask(recordSurface)},
    onSpatialDrop:dropOnFolderMap,
    onSelectionAction:folderSelectionAction,
    previewGrid:(point,ids)=>graph?.previewFolderDrop(point && graph.local(point),ids),
    noteLabel:noteTitle,noteIcon:n=>{
      if(isProtectedNote(n))return 'lock';
      return iconSvg(appearanceOf(n).icon) || ({canvas:'board',data:'newData',quick:'newQuick'}[n.type] || 'newTextNote');
    },
    add:(area,anchor,pickFiles)=>menu(anchor,[...noteTypeItems(area.anchor || graph.worldCenter(),{areaId:area.id}),
      {icon:'import',name:tr('Добавить файлы…','Add files…'),run:pickFiles},null,
      {icon:'folder',name:tr('Новая папка…','New folder…'),run:()=>areaDialog(null,{parentId:area.id,point:mapFolders.freePoint(area.id),startAsFolder:true})}])});
  areaDrag=mountAreaDrag({sidebar:$('sidebar'),tree:$('areas'),list:$('list-stage'),canvas:$('graph'),mapFolders,dropOnMap:dropFolderItemOnMap,onMapFolderPreview:previewDraggedMapFolder,
    getWorkspace:workspace,getListSelection:()=>listSelection,getTreeSelection:()=>sidebarTree?.selection()??[],
    onAssign:(ids,id,point,source)=>{
      if(point && mapFolders.owner(id))return moveFolderItems({noteIds:ids,targetId:id,sourcePoint:source || byId(ids[0]),targetPoint:point});
      return placeNotes(ids,id);
    },onMove:placeArea,
    onExpand:id=>{if(collapsedAreas.delete(id))renderAreas(workspace().areas)}
  });
  reading=mountMapReading({stage,getNote:byId,getMetric:id=>mapMetrics?.notes.get(id),
    isActive:()=>ready && showingMap() && tool!=='ink' && !lockScreen && !editor && !openingNote && !tabHandoff && !quickCaptureId &&
      !spaceOperation && !reviewing && !closingApp && !routes?.isEditing(),
    onChange:note=>dirty({notes:[note]}),onOpen:editFromMap});
  routes=mountMapRoutes({stage,getSpace:workspace,getFragments:readingFragments,onChange:()=>dirty({meta:true}),
    onVisit:(id,fragment)=>{
      const node=graph.nodes.get(id) || graph.callbacks.foldedNoteAnchor(id);if(!node)return;
      routeCamera??={...graph.camera};
      graph.fly(node.x,node.y,Math.min(2.25,Math.max(1.35,graph.zoom)));
      reading.present(graph,id,fragment);
    },onStop:()=>{
      reading.release();
      if(routeCamera){graph.fly(routeCamera.x,routeCamera.y,routeCamera.zoom);routeCamera=null}
    },onModeChange:()=>graph?.repaint()});
  const editMapGrid=(id,anchor,stageIndex=null)=>{
    const area=areaById(id);
    if(!area?.grid || !ready || editor || lockScreen)return;
    if(popover?.classList.contains('stage-settings') && popover.anchor===anchor){closeMenu();return}
    areaDialog(area,{anchor,stageIndex});
  };
  stageControls=mountStageControls({canvas:$('graph'),onEdit:editMapGrid,onInsert:insertMapStage});
  mapQuickEntry=mountMapQuickEntry($('graph'),canQuickCapture,captureOnMap,()=>graph.repaint());
  graph=new Graph($('graph'),{onSelect:id=>{selected=id;renderSelection()},onAreaAction:pickForNotes,onOpen:editFromMap,onLink:linkClick,
    mapFolderAnchors:()=>mapFolders.markers,
    onMoveFolderSelection:commitMapSelection,
    onGroupFolderHover:mapFolders.groupTarget,
    foldedNoteAnchor:id=>{
      const point=mapFolders.owner(byId(id)?.areaId)?.anchor;
      return point && {id,...point,r:24/graph.zoom};
    },
    onDropGroupInFolder:(group,x,y,sourcePoint)=>{
      const target=document.elementFromPoint(x,y)?.closest('[data-folder-target],.area-tree-row[data-area-id],.sidebar .area-label');
      if(!target)return false;
      const id=target.dataset.folderTarget ?? target.dataset.areaId ?? null;
      const point=mapFolders.pointAt(x,y,id) || (mapFolders.owner(id)?mapFolders.freePoint(id):null);
      moveFolderItems({noteIds:group.noteIds,inkIds:group.inkIds,targetId:id,sourcePoint,targetPoint:point});
      return true;
    },
    concealsTitle,
    getInkItems:mainMapInk,inkItemAt:point=>ink?.itemAt(point),
    inkIdsInRect:rect=>ink?.idsInRect(rect)??[],inkSelectionBounds:ids=>ink?.selectionBounds(ids),
    groupAction,onGroupAction:changeMapGroup,
    onMoveMapGroup:({groupId,dx,dy})=>canChangeMapGroup() && applyGroupChange(moveMapGroup(workspace(),groupId,dx,dy)),
    onDrawInk:(ctx,view)=>ink?.draw(ctx,view),onDrawInkSelection:(ctx,view)=>ink?.drawSelection(ctx,view),inkBounds:()=>ink?.bounds(),
    onPickInk:point=>{
      if(tool!=='select' || editor || !ready || openingNote || reviewing || lockScreen || spaceOperation)return false;
      const item=ink?.itemAt(point);
      if(!item)return false;
      chooseTool('ink');
      ink.selectItem(item.id,{fromMap:true});
      return true;
    },
    onContext:(id,x,y,gridId)=>context(id,x,y,{origin:'map',gridId}),
    onEditStage:(id,col,anchor)=>editMapGrid(id,anchor,col),
    onStageContext:stageContext,
    onStageReorder:(id,from,to)=>{
      if(!ready || editor || openingNote || lockScreen || !showingMap())return false;
      if(!reorderStageWithHistory(workspace(),id,from,to))return false;
      const names=areaById(id).grid.stages;
      dirty(gridRecords(id));render();
      notify(tr('«{name}» · этап {index} из {total}','“{name}” · stage {index} of {total}',
        {name:names[to],index:to+1,total:names.length}),undoButton());
      return true;
    },
    onNewGridNote:(areaId,slot,point)=>addNote(point,'text',{areaId,slot}),
    recordingRoute:routes.isEditing,onRoutePick:routes.pick,onMapFrame:g=>{
      rememberMapView();
      reading.sync(g);if(showingMap()){
        mapFolders.sync(g);
        stageControls.sync(g);popover?.followMap?.();mapQuickEntry.sync(g,quickCaptureId);
        if(quickCaptureId)updateQuickNoteCapturePosition();
      }
    },onDrawRoute:routes.draw,
    onDrawAreaMetric:(ctx,group,view)=>{const metric=mapMetrics?.areas.get(group.id);if(metric)drawAreaMetric(ctx,group,metric,view)},
    onDrawNoteMetric:(ctx,id,point)=>{const metric=mapMetrics?.notes.get(id);if(metric)drawNoteMetric(ctx,metric,point)},
    onNoteDragMove:areaDrag.hoverNotes,onNoteDrop:areaDrag.dropNotes,onNoteDragEnd:areaDrag.clear,
    onMapDrop:(ids,id,slot,positions)=>placeNotes(ids,id,false,slot,positions),
    onReleaseSeats:positions=>{
      if(!ready || editor || openingNote || lockScreen)return;
      const space=workspace(),change=releaseGridNotes(space,positions,{movePinned:graph.view.manualLayout});
      if(!change.ok || !change.after.length)return;
      rememberMapAction(space,{kind:'placement',before:change.before,after:change.after});
      dirty({notes:change.after.map(p=>byId(p.id))});
      if(showingMap())renderMapPlacement(change.after);else render();
      notify(tr('Перенесено на карту','Moved onto the map'),undoButton());
    },
    onManualMove:(before,after)=>{
      if(!before.length)return;
      rememberMapAction(workspace(),{kind:'positions',before,after});
      if(before.length>1)notify(tr('Перемещено заметок · ','Notes moved · ')+before.length,undoButton());
      else if($('toast').querySelector('.toast-action'))$('toast').hidden=true;
    },
    onGridSpacing:(id,spacing)=>{
      const grid=areaById(id)?.grid;
      if(!grid||!resizeGridWithHistory(workspace(),id,grid.rows,grid.cols,spacing))return false;
      dirty(gridRecords(id));render();notify(grid.stages?tr('Шаг дорожки изменён','Stage spacing updated'):tr('Размер сетки изменён','Grid resized'),undoButton());return true;
    },
    onGridMove:(id,x,y)=>{
      const g=areaById(id)?.grid;
      if(!g)return false;
      const before={x:g.x,y:g.y};
      if(!moveAreaGrid(workspace(),id,x,y))return false;
      rememberMapAction(workspace(),{kind:'grid',id,before,after:{x,y}});dirty(gridRecords(id));render();
      notify(g.stages?tr('Дорожка перемещена','Stage track moved'):tr('Сетка перемещена','Grid moved'),undoButton());return true;
    },
    onMove:(changes,manuallyMoved)=>{
      const moved=[],space=workspace();
      for(const p of changes){
        const n=byId(p.id);
        if(!n)continue;
        if(!manuallyMoved?.has(p.id))trackMapLayoutMotion(space,n,p);
        n.x=p.x;n.y=p.y;moved.push(n);
      }
      if(moved.length)dirty({notes:moved},false); // Map motion does not change searchable fields.
    },onZoom:scale=>$('actual-size').textContent=Math.round(scale*100)+'%'});
  mountLinkedHover({tree:$('areas'),graph,folders:mapFolders,areaById});
  quickLook=mountQuickLook({
    graph,folders:mapFolders,workspace,byId,noteTitle,onMap:showingMap,
    enabled:()=>ready && library.active && !editor && !openingNote && !openingSearch && !lockScreen && !tabHandoff &&
      !spaceOperation && !quickCaptureId && !reviewing && !closingApp && !popover && page!=='tasks' &&
      (!showingMap() || (tool==='select' && !stage.dataset.routeMode)),
    beforeShow:()=>reading?.hide(),
    openNote:(id,origin)=>edit(id,null,mapSearchTarget(id),{origin})
  });
  ink=mountMapInk({graph,getItems:mainMapInk,onExit:()=>chooseTool('select'),
    onChange:(id,before,after)=>{
      if(!ready || editor || openingNote || lockScreen || reviewing || spaceOperation || !library.active || !showingMap())return false;
      if(!editMapInk(workspace(),id,before,after))return false;
      dirty(after ? {mapInk:[after]} : {removedInk:id});
      if(before?.mapGroupId!==after?.mapGroupId || (!after && graph.selectedInkIds.has(id)))graph.refreshMapGroups();
      graph.repaint();updateEmptyMap();return true;
    }});
  ready=true;bindUI();render();status();syncIdle();
  queueSync(200);
  if(catalogRecords)dirty({catalogOnly:true});
  else if(demoChanged || catalogSnapshot!==serializeLibrary(catalogWithStartupFolder(library,deferredStartupFolder)))dirty();
  if(startupNotice || startupAccessNotice)notify([startupNotice,startupAccessNotice].filter(Boolean).join(' '));
  restoreMapView();
  recordSurface();
  if(resume && byId(resume))await edit(resume);
  if(!native)window.addEventListener('pagehide',()=>{
    ink?.flushText();editor?.flush?.();graph.flushPositions();
    if(saved!==revision)localStorage.setItem(storageKey,serializeLibrary(catalogWithStartupFolder(library,deferredStartupFolder)));
  });
}
init().catch(error=>{
  ready=false;status('unavailable');
  const d=dialog(tr('Не удалось открыть пространство','Could not open the workspace'),false),retry=button(tr('Повторить открытие','Try again'),()=>location.reload());
  d.box.append(element('p','',storageErrorMessage(error)),retry);$('shell').inert=true;retry.focus();
});
