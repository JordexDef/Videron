import { tr, getLanguage } from './i18n.js'
import {fieldView,restoreFieldView} from './editor-view.js'
import { mountAgentTaskList } from './agent-task-list.js'
import { isLightTheme } from './theme.js'
import { areaTreeRows, planAreaNotes } from './areas.js'
import { nearestMapFolder } from './map-folder-model.js'
import { fullGridIds } from './area-grid.js'
import { mountBoard, normalizeBoard, boardSummary, emptyBoard } from './board.js'
import { openBoardFiles } from './board-files.js'
import { createInlineBoard } from './inline-board.js'
import { createDirectTables, isDirectTableBlock, newTableBlock } from './direct-tables.js'
import { noteWorkbooks, rebaseTableLinks, rebaseTableLinksAfterDelete, rewriteCells } from './board-tables.js'
import { uniqueTableName } from './table-engine.js'
import { createCodeBlockView, pastedCode } from './code-block-view.js'
import { attachTextToolbar } from './canvas-text-toolbar.js'
import { blockText, textTypes } from './search-location.js'
import { historyDirection, primaryCommand, shortcutAria, shortcutLabel } from './shortcuts.js'
import {canRestoreRelations,packEditorHistory,restoreEditorHistory,relationStep} from './editor-history.js'
import { blockTagText } from './board-rich-text.js'
import { readClipboardParagraphs } from './clipboard-runs.js'
import { sliceRuns, selectedBlocks, replaceTextRange, moveTextRange } from './editor-text-range.js'
import { installTextMove, textPointAt } from './editor-text-move.js'
import { offerTabCopy } from './tab-transfer.js'
import { mountBlockInsert } from './editor-block-insert.js'
import { createCredentialBlock } from './credential-block.js'
import { attachmentName, saveNoteAttachment } from './note-attachment.js'
import { displayLegacyDrawing } from './excalidraw-note.js'
import { blockBoundaryAtY, moveListItem } from './vertical-reorder.js'
import { mountBlockMove } from './editor-block-move.js'
import { hasCredentialBlock } from './data.js'
import { offsetAt, textRangeCursor } from './note-text-dom.js'
import { mountNoteFind } from './note-find.js'
import { replaceNoteString } from './note-find-text.js'
import { documentFindRecords, inlineFindTarget, replaceFindDocument } from './note-find-document.js'
import { isListStyle, listStyleOf, indentOf, listMarkers, atParentLevel, isTaskStyle, taskStateOf, taskCounts,
  withListStyle, toggleTask, listItemForPrefix, continuedListItem } from './note-lists.js'
import { createSearchReveal, rangeInText } from './search-reveal.js'
import { createTextSelection } from './editor-text-selection.js'
import { isProtectedNote, protectedNoteTitle } from './note-vault.js'
import { createTagNavigator, noteTags } from './note-tags.js'
import { canPickFolder, pickFolder, openFolder, isFolderPath, folderLabel, folderError } from './folder-links.js'

// Version 1 stores content as text runs and media blocks. DOM nodes are only an editing view.
const lightPaperInk = ['#303137', '#755841', '#295b86', '#a34340', '#68498e', '#84621a']
const darkPaperInk = ['#d4d4d4', '#e8dfc8', '#9dc9e2', '#e6aaa0', '#bba6db', '#dbbf79']
let taskTextId = 0
const icons = {
  padlock:'M5 10h14v11H5z M8 10V7a4 4 0 0 1 8 0v3',
  key:'M15 3a6 6 0 1 1-1.8 11.7L7 21H3v-4l6.3-6.2A6 6 0 0 1 15 3z M17 7h.01',
  openPadlock:'M5 10h14v11H5z M8 10V7a4 4 0 0 1 7.6-1.8',
  search: 'M16 10a6 6 0 1 1-12 0 6 6 0 1 1 12 0m-1.5 4.5L21 21',
  findInNote: 'M10 21H6a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h7l5 5v1 M13 3v5h5 M18 15a3.5 3.5 0 1 1-7 0 3.5 3.5 0 0 1 7 0m-1 2.5 4 4',
  back: 'M19 12H5m7 7-7-7 7-7', file: 'M6 3h8l4 4v14H6z M14 3v5h4',
  plus: 'M12 5v14M5 12h14',
  more: 'M4 12h1m6.5 0h1m6.5 0h1',
  paragraph: 'M13 20V4m5 16V4M20 4H9a4 4 0 0 0 0 8h4',
  rule: 'M3 12h18',
  folder: 'M3 7V5a1 1 0 0 1 1-1h5l2 3h9a1 1 0 0 1 1 1v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z M3 9h18',
  bold: 'M6 4h7a4 4 0 0 1 0 8H6z M6 12h8a4 4 0 0 1 0 8H6z',
  italic: 'M19 4h-9m4 16H5m11-16-8 16', link: 'm10 13 4-4m-5 6-2 2a3.5 3.5 0 0 1-5-5l4-4a3.5 3.5 0 0 1 5 0m2 1 2-2a3.5 3.5 0 0 1 5 5l-4 4a3.5 3.5 0 0 1-5 0',
  image: 'M3 4h18v16H3z m0 12 5-5 4 4 3-3 6 6 M16 8h.01',
  pen: 'm4 20 5-1 11-11-4-4L5 15z m9-13 4 4', color: 'm5 16 6-12h2l6 12m-11-4h8 M5 20h14',
  undo: 'm9 4-5 5 5 5 M4 9h9a6 6 0 0 1 0 12', redo: 'm15 4 5 5-5 5m5-5h-9a6 6 0 0 0 0 12',
  close: 'm6 6 12 12m0-12L6 18', pin: 'm15 3 6 6-3 1-4 5-1 3-7-7 3-1 5-4z M9 15l-6 6',
  board: 'M3 4h18v16H3z M6.5 8h5v4h-5z M14 14h3.5v3H14z',
  table: 'M3 4h18v16H3z M3 9h18 M3 14h18 M9 9v11',
  code: 'm8 7-5 5 5 5m8-10 5 5-5 5m-3-14-2 18',
  copy: 'M8 8h12v13H8z M16 8V3H3v13h5',
  continue: 'M20 5v7a3 3 0 0 1-3 3H4m5-5-5 5 5 5',
  details: 'M3 4h18v16H3z M15 4v16',
  trash: 'M3 6h18 M9 6V3h6v3 M5 6l1 15h12l1-15 M10 10v7m4-7v7',
  hash: 'M5 9h15 M4 15h15 M10 3 7 21m10-18-3 18', check: 'm4 12 5 5L20 6',
  task: 'M6 3h12a3 3 0 0 1 3 3v12a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3z M7.5 12l3 3 6-6',
  taskChoice: 'M6 3h12a3 3 0 0 1 3 3v12a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3z M8.5 8.5l7 7m0-7-7 7',
  indent: 'M4 5h16M12 10h8m-8 5h8M4 20h16M4 9l3 3-3 3',
  outdent: 'M4 5h16M12 10h8m-8 5h8M4 20h16M7 9l-3 3 3 3',
}
function el(tag, className, value) {
  const n = document.createElement(tag)
  if (className) n.className = className
  if (value !== undefined) n.textContent = value
  return n
}
function icon(name) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
  svg.setAttribute('viewBox', '0 0 24 24')
  svg.classList.add('ve-icon')
  svg.setAttribute('aria-hidden', 'true')
  const p = document.createElementNS(svg.namespaceURI, 'path')
  p.setAttribute('d', icons[name])
  svg.append(p)
  return svg
}
function button(label, symbol, action, visible = false) {
  const b = el('button', 've-btn')
  b.type = 'button'
  b.title = label
  b.setAttribute('aria-label', label)
  if (symbol) b.append(icon(symbol))
  if (visible) b.append(document.createTextNode(label))
  b.addEventListener('click', action)
  return b
}
const paragraph = () => ({type: 'paragraph', runs: []})
const option = (value, name) => new Option(name, value)
function keepTabInEditor(event, root){
  if(event.key!=='Tab'||document.documentElement.classList.contains('has-note-tabs'))return
  const selectors='button:not(:disabled),select:not(:disabled),input:not(:disabled),textarea:not(:disabled),[contenteditable=true],[tabindex="0"]'
  const controls=[...root.querySelectorAll(selectors)].filter(control=>control.getClientRects().length)
  if(!controls.length)return
  if(event.shiftKey&&document.activeElement===controls[0]){event.preventDefault();controls.at(-1).focus()}
  else if(!event.shiftKey&&document.activeElement===controls.at(-1)){event.preventDefault();controls[0].focus()}
}
const safeColor = v => typeof v === 'string' && /^(?:#[0-9a-f]{3,8}|rgba?\([\d.,%\s]+\))$/i.test(v) ? v : ''
const safeImage = v => typeof v === 'string' && /^data:image\/(?:png|jpe?g|gif|webp|bmp|avif);base64,/i.test(v)
function safeLink(value) {
  try { const url = new URL(value); return ['https:', 'http:', 'mailto:'].includes(url.protocol) ? url.href : '' }
  catch { return '' }
}
function appendRuns(parent, runs) {
  let previousLink = null, previousAddress = null
  for (const run of runs || []) {
    if (!run.text) continue
    let n = document.createTextNode(run.text)
    for (const [prop, tag] of [['bold','strong'],['italic','em'],['underline','u'],['color','span']]) {
      if (!run[prop]) continue
      const wrapper = el(tag)
      if (prop === 'color') { const color = safeColor(run.color); if (!color) continue; wrapper.style.color = color }
      wrapper.append(n); n = wrapper
    }
    const folder = isFolderPath(run.folderPath), href = run.href && safeLink(run.href)
    const address = folder ? run.folderPath : href
    if (address && previousLink && address === previousAddress) {
      previousLink.append(n)
      continue
    }
    previousLink = null; previousAddress = address
    if (address) {
      const link = el('a')
      if (folder) {
        link.href = '#'; link.dataset.folderPath = run.folderPath; link.tabIndex = 0
        link.title = tr('Открыть папку', 'Open folder') + ' · ' + run.folderPath
        link.draggable = false
      } else { link.href = href; link.rel = 'noreferrer' }
      link.append(n); n = previousLink = link
    }
    parent.append(n)
  }
}
function marksForElement(node, inherited) {
  const marks = {...inherited}, tag = node.tagName, style = node.style
  if (['STRONG','B'].includes(tag) || style?.fontWeight === 'bold' || Number(style?.fontWeight) >= 600) marks.bold = true
  if (['I','EM'].includes(tag) || style?.fontStyle === 'italic') marks.italic = true
  if (tag === 'U' || style?.textDecorationLine?.includes('underline')) marks.underline = true
  const color = safeColor(style?.color || node.getAttribute?.('color'))
  if (color) marks.color = color
  if (tag === 'A') {
    if (isFolderPath(node.dataset.folderPath)) marks.folderPath = node.dataset.folderPath
    else if (safeLink(node.getAttribute('href'))) marks.href = safeLink(node.getAttribute('href'))
  }
  return marks
}
function readRuns(root) {
  const runs = []
  function add(value, marks) {
    if (!value) return
    const last = runs.at(-1)
    if (last && ['bold','italic','underline','color','href','folderPath'].every(k => last[k] === marks[k])) last.text += value
    else runs.push({text: value, ...marks})
  }
  function walk(node, inherited) {
    if (node.nodeType === Node.TEXT_NODE) { add(node.data.replace(/\u00a0/g, ' '), inherited); return }
    if (node.nodeType !== Node.ELEMENT_NODE && node.nodeType !== Node.DOCUMENT_FRAGMENT_NODE) return
    const tag = node.tagName
    if (['SCRIPT','STYLE','IFRAME','OBJECT','TEMPLATE','NOSCRIPT'].includes(tag)) return
    if (tag === 'BR') { if (node.parentNode.childNodes.length > 1) add('\n', inherited); return }
    const marks = marksForElement(node, inherited)
    const block = ['P','DIV','LI','H1','H2','H3','BLOCKQUOTE','PRE','SECTION','TR'].includes(tag)
    if (block && node !== root && runs.length && !runs.at(-1).text.endsWith('\n')) add('\n', inherited)
    for (const child of node.childNodes) walk(child, marks)
    if (block && node !== root && node.nextSibling && runs.length && !runs.at(-1).text.endsWith('\n')) add('\n', inherited)
  }
  walk(root, {})
  return runs
}
function setCaret(root, offset, end = offset, backward = false) {
  root.focus({preventScroll: true})
  const selection = getSelection()
  const range = rangeInText(root,offset,end)
  if(backward)selection.setBaseAndExtent(range.endContainer,range.endOffset,range.startContainer,range.startOffset)
  else {selection.removeAllRanges(); selection.addRange(range)}
}
function modal(root, label, className = '', requestDismiss = dlg => dlg.close()) {
  const dialog = el('dialog', 've-dialog ' + className)
  const head = el('div', 've-dialog-head')
  head.append(el('h2', '', label), button(tr('Закрыть','Close'), 'close', () => requestDismiss(dialog)))
  dialog.append(head); root.append(dialog)
  dialog.setAttribute('aria-label', label)
  dialog.addEventListener('click', e => { if (e.target === dialog && (e.offsetX < 0 || e.offsetY < 0 || e.offsetX > dialog.clientWidth || e.offsetY > dialog.clientHeight)) requestDismiss(dialog) })
  dialog.addEventListener('close', () => dialog.remove(), {once: true})
  dialog.showModal()
  return dialog
}
const hasTables = block => block?.board?.elements?.some(e=>e.type==='table')

export { button as editorButton, noteRelations, noteDetails, notePrivacyButton, noteSearchButton, finishNoteSession, keepTabInEditor,
  appendRuns, readRuns, marksForElement, setCaret, safeLink, safeColor, modal as editorDialog }

function noteRelations(note) {
  return {links:[...(note.links || [])], pinned:!!note.pinned, areaId:note.areaId || null, slot:note.slot ?? null}
}

function noteDetails({root,note,notes,areas,current,update,openNote,openTag}) {
  const panel=el('aside','ve-side'), tags=el('div','ve-tags')
  panel.id='ve-note-details'
  const caption=tr('Папка и связи','Folder and links')
  panel.setAttribute('aria-label',caption)
  let expanded=false
  try { expanded=localStorage.getItem('videron.note-details.v1')==='open' } catch {}
  function show(){
    panel.hidden=!expanded
    root.classList.toggle('ve-with-details',expanded)
    toggle.setAttribute('aria-expanded',String(expanded))
  }
  function setExpanded(value){
    expanded=value
    show()
    if(expanded)sync()
    try { localStorage.setItem('videron.note-details.v1',expanded?'open':'closed') } catch {}
  }
  const toggle=button(caption,'details',()=>setExpanded(!expanded))
  toggle.append(el('span','ve-details-label',caption))
  toggle.classList.add('ve-details-toggle')
  toggle.setAttribute('aria-controls',panel.id)
  show()

  const areaSelect=el('select','ve-input'),areaStatus=el('small','ve-side-label')
  areaStatus.setAttribute('role','status');areaStatus.hidden=true
  let mapRecord=notes.find(n=>n.id===note.id)
  const areaSpace={areas,notes:mapRecord?notes:[...notes,note]}
  const gridOptions=[]
  let previousArea
  areaSelect.setAttribute('aria-label',tr('Папка или сетка заметки','Note folder or grid'))
  areaSelect.onchange=()=>{
    const id=areaSelect.value||null
    if(id && !areas.some(area=>area.id===id)){refresh(notes,areas);return}
    const grouped=areaSpace.notes.find(n=>n.id===note.id)?.mapGroupId
    if(grouped){
      const byId=new Map(areas.map(a=>[a.id,a]))
      if(nearestMapFolder(byId,id)!==nearestMapFolder(byId,current().areaId)){
        areaStatus.textContent=tr('Перенесите группу целиком на карте или сначала разгруппируйте её.','Move the group on the map or ungroup it first.')
        areaStatus.hidden=false;sync();return
      }
    }
    areaStatus.hidden=true
    const plan=planAreaNotes(areaSpace,[note.id],id)
    if(!plan.ok){sync();return}
    const next=plan.after[0]
    if(next)update({areaId:id,slot:next.slot},{x:next.x,y:next.y})
  }
  const pin=button(tr('Закрепить на карте','Pin to map'),'pin',()=>update({pinned:!current().pinned}),true)
  pin.classList.add('ve-pin')
  const connections=el('div','ve-connections'),backlinks=el('section','ve-backlinks')
  const available=el('select','ve-input')
  available.setAttribute('aria-label',tr('Связать с заметкой','Link to a note'))
  available.onchange=()=>{
    const id=available.value
    if(!id || id===note.id || current().links.includes(id) || !notes.some(other=>other.id===id)){sync();return}
    update({links:[...current().links,id]})
  }
  const areaLabel=el('label','ve-side-label',tr('Папка или сетка','Folder or grid'))
  areaLabel.append(areaSelect)
  const linksSection=el('section','ve-side-links')
  linksSection.append(el('h3','',tr('Связи','Links')),connections,available)
  panel.append(areaLabel,areaStatus,pin,linksSection,backlinks,tags)

  function connectionRow(other, name){
    const row=el('div','ve-connection')
    row.append(icon('link'))
    if(openNote){
      const link=button(name,null,()=>openNote(other.id),true)
      link.classList.add('ve-note-link')
      row.append(link)
    } else row.append(el('span','',name))
    return row
  }
  function sync(){
    if(!expanded)return
    const focused=document.activeElement
    const hadPanelFocus=panel.contains(focused)
    const {areaId,pinned,links}=current()
    if(!areaSelect.length || areaId!==previousArea){
      areaSelect.replaceChildren(option('',tr('Верхний уровень','Top level')))
      gridOptions.length=0
      for(const {area,pathLabel} of areaTreeRows(areaSpace.areas)){
        const choice=option(area.id,pathLabel)
        areaSelect.add(choice)
        if(area.grid)gridOptions.push({area,choice,pathLabel})
      }
      previousArea=areaId
    }
    areaSelect.value=areaId||''
    const full=gridOptions.length && fullGridIds(areaSpace,[note.id])
    for(const {area,choice,pathLabel} of gridOptions){
      choice.disabled=area.id!==areaId && full.has(area.id)
      choice.textContent=pathLabel+(choice.disabled?tr(' · мест нет',' · full'):'')
    }
    const seated=gridOptions.some(({area})=>area.id===areaId)
    pin.disabled=seated
    pin.lastChild.textContent=seated?tr('На месте в сетке','Pinned to grid'):pinned?tr('Закреплена','Pinned'):tr('Закрепить на карте','Pin to map')
    pin.title=seated?pin.lastChild.textContent:pinned?tr('Открепить от карты','Unpin from map'):tr('Закрепить на карте','Pin to map')
    pin.setAttribute('aria-label',pin.title)
    pin.setAttribute('aria-pressed',String(seated||pinned))
    connections.replaceChildren();backlinks.replaceChildren()
    const choices=document.createDocumentFragment()
    choices.append(option('',tr('Добавить связь…','Add a link…')))
    for(const other of notes){
      if(other.id===note.id)continue
      const name=isProtectedNote(other)?protectedNoteTitle():other.title||tr('Без названия','Untitled')
      if(links.includes(other.id)){
        const row=connectionRow(other,name)
        row.append(button(tr('Убрать связь с «{name}»','Remove link to “{name}”',{name}),'close',()=>{
          update({links:current().links.filter(id=>id!==other.id)})
        }))
        connections.append(row)
      } else choices.append(option(other.id,name))
      if(other.links?.includes(note.id)){
        if(!backlinks.children.length)backlinks.append(el('h3','',tr('Обратные ссылки','Backlinks')))
        backlinks.append(connectionRow(other,name))
      }
    }
    available.replaceChildren(choices)
    available.disabled=available.options.length===1
    if(available.disabled)available.options[0].text=notes.length<2?tr('Других заметок пока нет','No other notes yet'):tr('Все заметки связаны','All notes are linked')
    // Removing a link drops its button, and adding the last link disables the
    // picker. Keep keyboard Undo in this editor after either change.
    if(hadPanelFocus && (!focused.isConnected || focused.disabled))
      (available.disabled ? areaSelect : available).focus({preventScroll:true})
  }
  let lastTags=[]
  function setTags(values) {
    if(lastTags.length===values.length && values.every((tag,i)=>lastTags[i]===tag))return
    lastTags=values
    tags.replaceChildren(...values.map(tag=>{
      const chip=el(openTag?'button':'span','ve-tag','#'+tag)
      if(openTag){chip.type='button';chip.onclick=()=>openTag(tag,chip)}
      return chip
    }))
  }
  function uncoverNote(){
    if(expanded && getComputedStyle(panel).position==='fixed'){expanded=false;show()}
  }
  root.addEventListener('keydown',event=>{
    if(event.key==='Escape' && !event.defaultPrevented && !event.isComposing &&
        expanded && getComputedStyle(panel).position==='fixed' && !event.target.closest('dialog,[popover]')){
      event.preventDefault();event.stopPropagation()
      setExpanded(false);toggle.focus({preventScroll:true})
    }
  })
  root.addEventListener('pointerdown',event=>{
    if(expanded && !panel.contains(event.target) && !toggle.contains(event.target) &&
        !event.target.closest('dialog,[popover]') && getComputedStyle(panel).position==='fixed')setExpanded(false)
  })
  function refresh(nextNotes,nextAreas){
    notes=nextNotes;areas=nextAreas
    mapRecord=notes.find(n=>n.id===note.id)
    areaSpace.notes=mapRecord?notes:[...notes,note]
    areaSpace.areas=areas
    previousArea=undefined
    sync()
  }
  function snapshot(){
    const {x,y}=mapRecord || note
    return {relations:current(),point:{x,y}}
  }
  function canRestore(next){
    return canRestoreRelations(note.id,current(),next,notes,areas)
  }
  function replay({before,after}){
    const live=snapshot(),next=relationStep(before,after,live)
    if(!next || !canRestore(next.relations))return
    const moved=live.relations.areaId!==next.relations.areaId || live.relations.slot!==next.relations.slot
    if(!moved && live.relations.pinned===next.relations.pinned && live.relations.links===next.relations.links)return
    update(next.relations,moved ? next.point : null,true)
  }
  return {panel,toggle,sync,setTags,uncoverNote,refresh,snapshot,canRestore,replay}
}

function noteSearchButton(onSearch){
  const label=tr('Поиск по заметкам','Search notes')
  const control=button(label,'search',onSearch)
  control.title=label+' ('+shortcutLabel('Ctrl+Shift+F')+')'
  control.setAttribute('aria-keyshortcuts',shortcutAria('Ctrl+Shift+F'))
  return control
}

function notePrivacyButton(manageProtection, isProtected, openPrivacyMenu) {
  const control = button('', null, () => {
    if(isProtected() && openPrivacyMenu)openPrivacyMenu(control,changePassword)
    else void changePassword()
  })
  control.classList.add('ve-note-privacy')
  async function changePassword() {
    control.disabled = true
    try { await manageProtection() }
    finally {
      control.disabled = false; refresh()
      if(control.isConnected && document.activeElement===document.body)control.focus({preventScroll:true})
    }
  }
  function refresh() {
    const protectedNow = isProtected()
    const label = protectedNow ? tr('Разблокирована','Unlocked') : tr('Задать пароль','Set password')
    control.title = protectedNow ? tr('Заметка зашифрована и сейчас разблокирована','This note is encrypted and currently unlocked')
      : tr('Задать отдельный пароль для заметки','Set a separate password for this note')
    control.setAttribute('aria-label', protectedNow ? tr('Разблокирована · защита заметки','Unlocked · note protection') : label)
    control.setAttribute('aria-haspopup', protectedNow && openPrivacyMenu ? 'menu' : 'dialog')
    if(protectedNow && openPrivacyMenu)control.setAttribute('aria-expanded','false')
    else control.removeAttribute('aria-expanded')
    const compact=protectedNow?tr('Открыта','Unlocked'):tr('Пароль','Password')
    control.replaceChildren(icon(protectedNow ? 'openPadlock' : 'key'),el('span','ve-privacy-label',label),el('span','ve-privacy-compact',compact))
  }
  refresh()
  control.refresh=refresh
  return control
}

async function finishNoteSession(root, beforeClose, beforeRelease, reason) {
  const previous = document.activeElement, wasInert = root.inert
  let closing = false
  root.inert = true
  try {
    if(beforeClose)closing=await beforeClose(beforeRelease,reason!=='lock-note')
    else {await beforeRelease?.();closing=true}
    return closing
  }
  finally {
    if (!closing) {
      root.inert = wasInert
      if (root.contains(previous) && document.activeElement === document.body) previous.focus({preventScroll:true})
    }
  }
}

function mountCanvasText(noteId,notes,onOpenNote){
  return (host,options)=>openEditor({
    note:{id:noteId,body:options.body,plain:options.text},notes,
    onChange:options.onChange,onOpenNote,embed:{...options,host}
  })
}

function canvasEditor({note,notes,areas,onChange,onClose,onOpenNote,onSearch,backLabel,onReturn,beforeClose,manageProtection,isProtected,openPrivacyMenu,textAreaDefaults,saveIndicator,agentButton,agentTaskActions,historySession}){
  const previousFocus=document.activeElement
  const root=el('section','vd-editor ve-canvas-editor'), head=el('header','ve-head')
  root.setAttribute('role','region')
  root.setAttribute('aria-label',tr('Заметка-холст','Canvas note'))
  const title=el('input','ve-head-title ve-canvas-title')
  title.type='text';title.value=note.title||'';title.placeholder=tr('Без названия','Untitled')
  title.setAttribute('aria-label',tr('Название заметки','Note title'))
  const searchReveal=createSearchReveal({root,title})
  const toolbar=el('div','ve-under-head ve-board-tools')
  const workspace=el('div','ve-board-layout'), host=el('div','ve-board-host')
  let boardDoc=normalizeBoard(note.board), summary=boardSummary(boardDoc), relations=noteRelations(note)
  let finished=false, closePending, navigating=false, savedTitle=title.value, localFind
  async function navigateTo(id){
    if(navigating||!onOpenNote)return
    navigating=true
    try{if(await close())onOpenNote(id)}finally{navigating=false}
  }
  const tagNav=createTagNavigator({root,notes,noteId:note.id,onOpenNote:onOpenNote && navigateTo})
  tagNav.trackTitle(title)
  const details=noteDetails({root,note,notes,areas,current:()=>relations,update:(patch,point,replaying)=>{
    if(!replaying)board.rememberDetails()
    relations={...relations,...patch};onChange?.({...patch,...point});details.sync()
  },openNote:onOpenNote && navigateTo,openTag:onOpenNote && tagNav.open})
  function emit(){
    savedTitle=title.value
    const tags=noteTags(title.value,summary.tagText)
    details.setTags(tags)
    onChange?.({title:title.value,type:'canvas',board:boardDoc,plain:summary.plain,tags,weight:summary.weight})
  }
  function saveTitle(){
    if(title.value!==savedTitle){board.noteTitleEdited(savedTitle);emit()}
  }
  title.oninput=saveTitle
  const back=button(backLabel,'back',goBack,true)
  head.append(back,el('span','ve-head-divider'),title,saveIndicator ?? el('span','ve-spacer'))
  const findBtn=button(shortcutLabel(tr('Найти в заметке (Ctrl+F)','Find in note (Ctrl+F)')),'findInNote',()=>localFind.open())
  findBtn.setAttribute('aria-keyshortcuts',shortcutAria('Ctrl+F'))
  findBtn.onmousedown=e=>e.preventDefault()
  head.append(findBtn)
  if(onSearch)head.append(noteSearchButton(onSearch))
  if(agentButton)head.append(agentButton)
  if(manageProtection)head.append(notePrivacyButton(manageProtection,isProtected,openPrivacyMenu))
  head.append(details.toggle)
  const tasks=mountAgentTaskList(note.id,notes,{...agentTaskActions,openNote:navigateTo})
  workspace.append(host,details.panel);root.append(head,toolbar,tasks.element,workspace);document.body.append(root)
  const board=mountBoard(host,{document:boardDoc,noteTitle:title,noteDetails:details,toolbarHost:toolbar,historySession,onFileMenu:openBoardFiles,textAreaDefaults,
    mountRichText:mountCanvasText(note.id,notes,onOpenNote && navigateTo),onChange:doc=>{
    boardDoc=doc;summary=boardSummary(doc);emit();localFind?.refresh()
  }})
  localFind=mountNoteFind(root,{
    records:()=>[{id:'title',text:title.value},...board.findRecords()],
    selection(){
      if(document.activeElement!==title)return board.findSelection()
      const from=title.selectionStart,to=title.selectionEnd
      return {id:'title',from,to,text:title.value.slice(from,to)}
    },
    paint(matches,index,{reveal}){
      const match=matches[index]
      board.paintFind(matches,index,reveal)
      if(match?.id==='title')searchReveal.reveal({kind:'title',start:match.from,end:match.to},{persistent:true,scrollTo:reveal})
      else searchReveal.clear()
    },
    focus(match){
      if(match?.id==='title'){
        title.focus({preventScroll:true})
        title.setSelectionRange(match.from,match.to)
      }else board.focus()
    },
    replace(edits){
      const titleEdits=edits.filter(edit=>edit.id==='title')
      board.replaceFind(edits.filter(edit=>edit.id!=='title'),titleEdits.length?replaceNoteString(title.value,titleEdits):undefined)
    }
  })
  function focus(){
    if(!title.value)title.focus()
    else board.focus()
  }
  function commitDraft(){
    saveTitle()
    return board.commitDraft()
  }
  function captureView(){
    return {kind:'canvas',title:fieldView(title),board:board.captureView()}
  }
  function restoreView(saved){
    if(finished || saved?.kind!=='canvas')return
    board.restoreView(saved.board)
    restoreFieldView(title,saved.title)
  }
  function close(reason){
    if(finished)return Promise.resolve(true)
    if(closePending)return closePending
    closePending=(async()=>{
      const saved=captureView()
      saveTitle()
      if(!await board.prepareClose())return false
      if(!await finishNoteSession(root,beforeClose,()=>historySession?.save(board.captureHistory()),reason))return false
      localFind.destroy();searchReveal.clear();tagNav.destroy();board.destroy();root.remove();finished=true
      previousFocus?.focus?.({preventScroll:true})
      onClose?.(reason,saved)
      return true
    })().finally(()=>{closePending=null})
    return closePending
  }
  async function goBack(){if(await close('back'))onReturn?.()}
  title.onkeydown=e=>{
    if(e.key==='Enter'&&!e.isComposing)board.focus()
  }
  root.addEventListener('keydown',e=>{
    if(e.defaultPrevented||e.isComposing||e.keyCode===229)return
    const direction=historyDirection(e)
    if(direction && !host.contains(e.target) &&
        (!e.target.closest('dialog,input,select,textarea,[contenteditable="true"]') ||
          e.target===title || details.panel.contains(e.target))){
      e.preventDefault();e.stopPropagation()
      board.undo(direction==='redo')
      return
    }
    if(e.key==='Escape'){e.preventDefault();e.stopPropagation();goBack()}
    keepTabInEditor(e,root)
  })
  details.sync();details.setTags(noteTags(title.value,summary.tagText));focus()
  return {element:root,focus,close,captureView,restoreView,receiveDrop:board.receiveDrop,commitDraft,prepareClose:close,clearHistory:board.clearHistory,refreshDetails:details.refresh,refreshAgentTasks:tasks.refresh,revealSearchMatch(target){
    if(target?.kind==='canvasText')board.revealTextBlock(target.id,target.match)
    else if(target?.kind==='canvasLabel')board.revealTextBlock(target.id,target)
    else if(target?.kind==='tableCell')board.revealTableCell(target.id,target.address)
    else searchReveal.reveal(target)
  }}
}

export function openEditor({note, notes = [], areas = [], onChange, onClose, onOpenNote, onSearch, onReturn, beforeClose, manageProtection, isProtected, openPrivacyMenu, textAreaDefaults, saveIndicator, agentButton, agentTaskActions, historySession, embed, backLabel=tr('К карте','Back to map')}) {
  if(note.type==='canvas')return canvasEditor({note,notes,areas,onChange,onClose,onOpenNote,onSearch,backLabel,onReturn,beforeClose,manageProtection,isProtected,openPrivacyMenu,textAreaDefaults,saveIndicator,agentButton,agentTaskActions,historySession})
  let body = Array.isArray(note.body) && note.body.length ? note.body :
    (note.plain || '').split('\n').map(s => ({type:'paragraph',runs:s ? [{text:s}] : []}))
  if (!embed) body = displayLegacyDrawing(note.title, body)
  if (!body.length) body = [paragraph()]
  let title = note.title || '', relations = noteRelations(note), navigating=false
  let active = 0, finished = false, closePending, lastKey = '', lastInput = 0
  const pendingImages = new Set()
  const inlineIds = new WeakMap(), inlineViews = new Map()
  let activeInline = null, toolMenu = null
  const previousFocus = document.activeElement
  const root = el('section',embed?'vd-editor ve-embedded-editor':'vd-editor')
  if(!embed)root.setAttribute('role','region')
  root.setAttribute('aria-label',embed?tr('Текстовая область','Text area'):tr('Редактор заметки','Note editor'))
  const head = el('header','ve-head'), scroll = el('div','ve-scroll'), layout = el('div','ve-layout')
  const main = el('main','ve-main')
  const titleBox = el('input','ve-head-title ve-title')
  titleBox.type='text';titleBox.placeholder=tr('Без названия','Untitled');titleBox.setAttribute('aria-label',tr('Название заметки','Note title'));titleBox.value=title
  const toolbar=el('div',embed?'ve-toolbar':'ve-toolbar ve-under-head'), content=el('div','ve-content'), count=el('span','ve-count'), message=el('span','ve-message')
  let blockInsert
  let privacyControl, localFind, addingCredentials=false
  toolbar.setAttribute('role','group')
  toolbar.setAttribute('aria-label',tr('Форматирование текста','Text formatting'))
  message.setAttribute('role','status')
  let blockRefs = [], codeViews = new Map(), blockMove
  const textSelection=createTextSelection({
    content,rowAt:i=>textTypes.has(body[i]?.type)?blockRefs[i]:null,
    lengthAt:i=>blockText(body[i]).length,scroll:embed?null:scroll,
    visibleTop:()=>embed?0:toolbar.getBoundingClientRect().bottom,
    moveVertically,reveal:revealTextCaret,
  })
  function findSelection(){
    const field=document.activeElement
    if(activeInline?.row.contains(field)){
      const mark=activeInline.findSelection?.()
      if(!mark)return null
      const index=blockRefs.indexOf(activeInline.row)
      const nested=r=>({...r,id:index+'/'+r.id})
      return mark.ranges?{...mark,ranges:mark.ranges.map(nested)}:nested(mark)
    }
    if(field===titleBox || field?.matches('.ve-code-source') && blockRefs[active]?.contains(field)){
      const from=field.selectionStart,to=field.selectionEnd
      return {id:field===titleBox?'title':String(active),from,to,text:field.value.slice(from,to)}
    }
    if(!content.contains(field) && !toolbar.contains(field))return null
    const range=selectedTextRange()
    if(range){
      const ranges=[]
      for(let index=range.start.index;index<=range.end.index;index++){
        const text=blockText(body[index])
        const from=index===range.start.index?range.start.offset:0,to=index===range.end.index?range.end.offset:text.length
        ranges.push({id:String(index),from,to,text:text.slice(from,to)})
      }
      if(ranges.length===1)return ranges[0]
      return {ranges,text:ranges.map(range=>range.text).join('\n')}
    }
    const mark=currentSelection()
    return mark && textTypes.has(body[mark.index]?.type)
      ? {id:String(mark.index),from:mark.start,to:mark.end,text:''} : null
  }
  function selectedTextRange(){return textSelection.selected()}
  function selectTextRange(anchor,focus){textSelection.select(anchor,focus)}
  function copyTextRange(event,range){
    const html=el('div'), plain=[]
    for(const {runs} of selectedBlocks(body,range)){
      const row=el('div')
      row.style.whiteSpace='pre-wrap'
      appendRuns(row,runs);html.append(row)
      plain.push(runs.map(run=>run.text).join(''))
    }
    event.clipboardData.setData('text/html',html.innerHTML)
    event.clipboardData.setData('text/plain',plain.join('\n'))
    event.preventDefault()
  }
  content.addEventListener('copy',event=>{
    const range=selectedTextRange()
    if(event.target.closest('.ve-content')===content && event.clipboardData && range && range.start.index!==range.end.index)copyTextRange(event,range)
  })
  async function navigateTo(id){
    if(navigating||!onOpenNote)return
    navigating=true
    try{if(embed || await prepareClose())onOpenNote(id)}finally{navigating=false}
  }
  const tagNav=createTagNavigator({root,notes,noteId:note.id,onOpenNote:onOpenNote && navigateTo})
  if(!embed)tagNav.trackTitle(titleBox)
  const searchReveal=createSearchReveal({root,scroll:embed?content:scroll,title:titleBox,focusBlock,
    onSearchPoint:embed?.onSearchPoint,blockAt(index,persistent){
    const block=body[index],row=blockRefs[index]
    if(!row||!block)return null
    if(block.type==='code')return {node:row.querySelector('.ve-code-mirror'),input:row.querySelector('.ve-code-source')}
    if(block.type==='attachment')return {node:row.querySelector('.ve-attachment-name')}
    if(!textTypes.has(block.type))return null
    // A native line break in a still-open contenteditable may currently be a
    // <br>. Restore the saved runs before mapping its searchable text offsets.
    if(!persistent && row.textContent!==blockText(block)){row.replaceChildren();appendRuns(row,block.runs);tagNav.paint(row)}
    return {node:row}
  }})
  // offsetHeight/clientHeight are layout pixels, independent of board zoom and rotation.
  const overflowHeight=()=>Math.max(0,content.offsetHeight-embed.host.clientHeight)
  const sizeObserver = new ResizeObserver(() => {
    if(overflowHeight())embed.onOverflow?.()
  })
  function currentSelection() {
    if(textSelection.across)return null
    if (body[active]?.type === 'code') {
      const input = blockRefs[active]?.querySelector('.ve-code-source')
      if (input) return {index:active,start:input.selectionStart,end:input.selectionEnd}
    }
    const sel = getSelection()
    if (!sel.rangeCount) return null
    const r = sel.getRangeAt(0), root = blockRefs[active]
    if (!root || !root.contains(r.startContainer) || !root.contains(r.endContainer) || !textTypes.has(body[active]?.type)) return null
    return {index:active,start:offsetAt(root,r.startContainer,r.startOffset),end:offsetAt(root,r.endContainer,r.endOffset)}
  }
  function captureView(){
    const saved={kind:'text',scrollTop:scroll.scrollTop,title:fieldView(titleBox)}
    if(saved.title)return saved
    if(activeInline){
      const view=activeInline.captureView?.()
      if(view)return {...saved,inline:{index:blockRefs.indexOf(activeInline.row),view}}
    }
    if(body[active]?.type==='code'){
      const field=fieldView(blockRefs[active]?.querySelector('.ve-code-source'))
      if(field)return {...saved,code:{index:active,field}}
    }
    return {...saved,range:textSelection.endpoints()}
  }
  function restoreView(saved){
    if(finished || saved?.kind!=='text')return
    const {inline,code,range}=saved
    if(saved.title)restoreFieldView(titleBox,saved.title)
    else if(inline && body[inline.index]?.type==='drawing'){
      const view=inlineRows.get(blockRefs[inline.index])
      if(view){
        view.mount()
        activateInline(view)
        view.restoreView?.(inline.view)
      }
    }else if(code && body[code.index]?.type==='code'){
      restoreFieldView(blockRefs[code.index]?.querySelector('.ve-code-source'),code.field)
    }else if(range){
      selectTextRange(range.anchor,range.focus)
      syncTools()
    }
    if(!embed)scroll.scrollTop=saved.scrollTop
  }
  const mapRecord=notes.find(n=>n.id===note.id)||note
  const currentState=()=>({title,body,relations,point:{x:mapRecord.x,y:mapRecord.y}})
  const {past,future}=restoreEditorHistory(historySession?.take(),currentState())
  function capture() {
    return {...currentState(),mark:currentSelection() || {index:active,start:0}, range:textSelection.across, inTitle:document.activeElement === titleBox, titleOffset:titleBox.selectionStart}
  }
  let checkpoint=false
  function remember(key) {
    const now=performance.now()
    checkpoint=!key || key!==lastKey || now-lastInput>750
    if (!embed && checkpoint) {
      past.push(capture())
      if(past.length>80)past.shift()
    }
    future.length=0;lastKey=key||'';lastInput=now
  }
  function meta() {
    let mediaWeight=0
    const tagParts=[]
    const parts=body.map(block=>{
      if(block.type==='drawing' && block.board){
        const {plain,tagText,weight}=boardSummary(block.board)
        tagParts.push(tagText)
        mediaWeight+=150+weight-plain.length
        return plain
      }
      if(block.type==='image')mediaWeight+=300
      if(block.type==='drawing')mediaWeight+=150+(block.strokes?.length||0)*8
      const text=blockText(block)
      tagParts.push(blockTagText(block,text))
      return text
    })
    const plain=parts.join('\n')
    return {title,bodyVersion:1,body,plain,tags:noteTags(title,tagParts.join('\n')),weight:plain.length+mediaWeight,...relations}
  }
  function indicators(data) {
    if(embed){refreshEmbeddedHistory();return}
    const words=data.plain.trim() ? data.plain.trim().split(/\s+/u).length : 0
    const wordCount={count:words.toLocaleString(getLanguage())}
    const summary=[words===1?tr('{count} сл.','{count} word',wordCount):tr('{count} сл.','{count} words',wordCount)]
    const {pending,done,cancelled}=taskCounts(body)
    const total=pending+done
    if(total+cancelled>=2){
      if(total)summary.push(tr('Готово {done} из {total}','{done} of {total} done',{done,total}))
      if(cancelled)summary.push(tr('Отменено {count}','{count} cancelled',{count:cancelled}))
    }
    count.textContent=summary.join(' · ')
    undoBtn.disabled=!past.length;redoBtn.disabled=!future.length
    details.setTags(data.tags)
    activeInline?.refreshHistory?.()
  }
  function emit(point){
    const data=meta()
    if(embed)onChange?.({body,plain:data.plain},checkpoint)
    else onChange?.(point?{...data,...point}:data)
    checkpoint=false
    indicators(data)
    localFind?.refresh()
  }
  function refreshEmbeddedHistory(){
    const available=embed.historyState()
    undoBtn.disabled=!available.undo;redoBtn.disabled=!available.redo
  }
  function history(redo) {
    if(embed){lastKey='';embed.onUndo(redo);return}
    activeInline?.flush()
    const from=redo?future:past,to=redo?past:future
    if(!from.length)return
    if(!details.canRestore(from.at(-1).relations)){
      from.length=0;indicators(meta());return
    }
    to.push(capture())
    const snap=from.pop()
    const moved=snap.relations.areaId!==relations.areaId||snap.relations.slot!==relations.slot
    ;({title,body,relations}=snap)
    lastKey='';titleBox.value=title;tagNav.syncTitle()
    render();emit(moved?snap.point:null);details.sync()
    if(activeInline && content.contains(activeInline.row) && activeInline.row.contains(document.activeElement)) {
      active=blockRefs.indexOf(activeInline.row)
    } else if(snap.inTitle){titleBox.focus();titleBox.setSelectionRange(snap.titleOffset,snap.titleOffset)}
    else if(snap.range)selectTextRange(snap.range.anchor,snap.range.focus)
    else focusBlock(snap.mark.index,snap.mark.start,snap.mark.end)
  }
  function focusBlock(i,offset=0,end=offset,showCaret=true){
    if (!body.length) return
    textSelection.clear()
    active=Math.max(0,Math.min(i,body.length-1))
    if(textTypes.has(body[active].type)){
      setCaret(blockRefs[active],offset,end)
      if(showCaret)revealTextCaret(blockRefs[active])
    }
    else if(body[active].type==='code'){
      const input=blockRefs[active].querySelector('.ve-code-source')
      input.focus({preventScroll:true});input.setSelectionRange(offset,end)
    }else blockRefs[active]?.focus()
    syncTools()
  }
  function revealTextCaret(row){
    if(embed)return
    const sel=getSelection()
    if(!sel.rangeCount || !row.contains(sel.focusNode))return
    const range=document.createRange()
    range.setStart(sel.focusNode,sel.focusOffset);range.collapse(true)
    const box=range.getBoundingClientRect(),caret=box.height?box:row.getBoundingClientRect()
    const view=scroll.getBoundingClientRect(), top=Math.max(view.top,toolbar.getBoundingClientRect().bottom)+4
    if(caret.top<top)scroll.scrollTop+=caret.top-top
    else if(caret.bottom>view.bottom-4)scroll.scrollTop+=caret.bottom-view.bottom+4
  }
  // Closing can interrupt input-method composition. Compare the editing
  // surface with the model before an awaited import or board flush can redraw it.
  function finishTextInput(){
    let updated=false
    function captureInput(){
      if(!updated)remember();updated=true
    }
    if(title!==titleBox.value)captureInput()
    title=titleBox.value
    const block=body[active], row=blockRefs[active]
    if(row && textTypes.has(block?.type)){
      const runs=readRuns(row)
      if(runs.map(run=>run.text).join('')!==blockText(block)){
        captureInput();body=[...body];body[active]={...block,runs}
      }
    }else if(row && block?.type==='code'){
      const input=row.querySelector('.ve-code-source')
      if(input && input.value!==(block.text||'').replace(/\r\n?/g,'\n')){
        captureInput();body=[...body];body[active]={...block,text:input.value}
      }
    }
    if(updated){checkpoint=true;emit()}
  }
  async function flush(closing=true){
    if(finished)return true
    finishTextInput()
    if((await Promise.all([...inlineViews.values()].map(v=>closing?v.prepareClose():v.commitDraft()))).includes(false))return false
    if(pendingImages.size)await Promise.allSettled([...pendingImages])
    if(embed){
      const loading=[...content.querySelectorAll('img')].filter(image=>!image.complete)
      await Promise.allSettled(loading.map(image=>image.decode()))
    }
    return true
  }
  let removeFloatingTools, stopColorPicker
  function destroy(){
    stopTextMove()
    if(finished)return
    blockMove?.destroy()
    toolMenu?.dismiss()
    removeFloatingTools?.()
    stopColorPicker?.()
    blockInsert?.destroy()
    finished=true;localFind?.destroy();textSelection.destroy();searchReveal.clear();tagNav.destroy();sizeObserver.disconnect()
    for(const v of inlineViews.values())v.destroy()
    inlineViews.clear()
    document.removeEventListener('selectionchange',syncTools)
    root.remove()
  }
  function close(reason){
    if(finished)return Promise.resolve(true)
    if(closePending)return closePending
    closePending=(async()=>{
      const saved=captureView()
      if(!await flush())return false
      if(!await finishNoteSession(root,beforeClose,()=>historySession?.save(packEditorHistory(currentState(),past,future)),reason))return false
      destroy();previousFocus?.focus?.({preventScroll:true})
      onClose?.(reason,saved)
      return true
    })().finally(()=>{closePending=null})
    return closePending
  }
  const prepareClose=close
  async function goBack(){if(await close('back'))onReturn?.()}
  function applyBody(next, focus, offset, end=offset) {
    body=next.length?next:[paragraph()]
    active=Math.min(Math.max(0,focus),body.length-1)
    render();focusBlock(active,offset,end)
    emit()
  }
  function multiTextRange(){
    const range=selectedTextRange()
    return range && range.start.index!==range.end.index ? range : null
  }
  function applyTextEdit(result,select=false){
    applyBody(result.body,result.end.index,result.end.offset)
    if(select)selectTextRange(result.start,result.end)
  }
  function replaceSelectedRuns(range,runs,split=false){
    const first=body[range.start.index]
    remember()
    const fragment=split ? [{...first,runs:[]},continuedListItem(first,[])] : [{...first,runs}]
    applyTextEdit(replaceTextRange(body,range,fragment))
  }
  function formatRange(range,command,value){
    const key=command==='foreColor'?'color':command
    const fragment=selectedBlocks(body,range)
    const enabled=value ?? !fragment.every(block=>block.runs.every(run=>run[key]))
    if(!fragment.length)return
    remember()
    const next=[...body]
    for(const [i,part] of fragment.entries()){
      const index=range.start.index+i, block=body[index]
      const from=i===0?range.start.offset:0, to=index===range.end.index?range.end.offset:Infinity
      const marked=part.runs.map(run=>{
        const updated={...run}
        if(key==='href')delete updated.folderPath
        if(key==='folderPath')delete updated.href
        if(enabled)updated[key]=enabled;else delete updated[key]
        return updated
      })
      next[index]={...block,runs:[...sliceRuns(block.runs,0,from),...marked,...sliceRuns(block.runs,to)]}
    }
    applyTextEdit({body:next,...range},true)
  }
  function ensureText(){
    if(textTypes.has(body[active]?.type)) {
      if(!currentSelection())focusBlock(active,blockText(body[active]).length)
    } else {
      remember()
      const next=[...body];next.splice(active+1,0,paragraph());applyBody(next,active+1,0)
    }
  }
  function format(command,value){
    const range=multiTextRange()
    if(range){formatRange(range,command,value);return}
    ensureText()
    // Native rich editing preserves selection and IME behavior in WebView2 and WebKit.
    document.execCommand(command,false,value)
    syncTools()
  }
  function replaceAtMark(blocks,mark,appendText=false){
    remember()
    if(Number.isInteger(mark.boundary)){
      const index=Math.max(0,Math.min(mark.boundary,body.length)), next=[...body]
      next.splice(index,0,...blocks)
      // Only a terminal non-editable block needs a new typing line.
      if(appendText && index===body.length)next.push(paragraph())
      applyBody(next,appendText?index+blocks.length:index,0)
      return
    }
    let {index,start,end}=mark
    index=Math.min(index,body.length-1)
    const b=body[index], next=[...body]
    if(textTypes.has(b.type)){
      const before=sliceRuns(b.runs,0,start), after=sliceRuns(b.runs,end)
      const inserted=[]
      if(before.length)inserted.push({...b,runs:before})
      inserted.push(...blocks)
      const focus=index+inserted.length
      if(after.length||appendText){
        const keepTask=after.length && !before.length
        if(isTaskStyle(listStyleOf(b)) && !keepTask)inserted.push(continuedListItem(b,after))
        else inserted.push({...(listStyleOf(b) ? b : paragraph()),runs:after})
      }
      next.splice(index,1,...inserted)
      applyBody(next,Math.min(focus,next.length-1),0)
    }else{
      const trailing=appendText && !textTypes.has(next[index+1]?.type)?[paragraph()]:[]
      next.splice(index+1,0,...blocks,...trailing)
      applyBody(next,index+blocks.length+Number(appendText),0)
    }
  }
  async function changeNoteProtection(purpose){
    const wasProtected=isProtected()
    if(wasProtected && hasCredentialBlock(body)){
      message.textContent=tr('Чтобы снять шифрование, сначала удалите блоки с логинами и паролями.',
        'Remove the credential blocks before turning off note encryption.')
      return false
    }
    const changed=await manageProtection(purpose)
    if(changed && wasProtected && !isProtected()){
      // Older undo entries may still contain a removed password block.
      clearHistory()
    }
    privacyControl?.refresh()
    return changed
  }
  function clearHistory(){
    past.length=0;future.length=0;lastKey='';indicators(meta())
  }
  async function insertCredentials(mark=position()){
    if(embed || !manageProtection || addingCredentials)return
    const resolveMark=trackInsertion(mark)
    addingCredentials=true
    try{
      if(!isProtected() && !await changeNoteProtection('credentials'))return
      if(!isProtected() || closePending || finished || document.querySelector('.vault-lock-screen'))return
      const block={type:'credentials',entries:[{resource:'',login:'',password:''}]}
      replaceAtMark([block],resolveMark(),true)
      blockRefs[body.indexOf(block)]?.querySelector('[data-credential-field="resource"]')?.focus()
      message.textContent=''
    }finally{addingCredentials=false;syncTools()}
  }
  function position(){
    return currentSelection() || {index:active,start:blockText(body[active]).length,end:blockText(body[active]).length}
  }
  function trackInsertion(mark){
    const atBoundary=Number.isInteger(mark.boundary)
    const boundary=atBoundary?mark.boundary:mark.index+1
    const left=body[boundary-1],right=body[boundary]
    return ()=>{
      const previous=body.indexOf(left)
      if(!atBoundary && previous>=0)return {...mark,index:previous}
      // The paragraph may have been rewritten while the picker or file reader
      // was open. Fall back to its edge without consuming a newer selection.
      const next=body.indexOf(right)
      if(next>=0)return {boundary:next}
      return {boundary:previous>=0?previous+1:Math.min(boundary,body.length)}
    }
  }
  const filePicker=el('input','ve-hidden')
  filePicker.type='file';filePicker.multiple=true;filePicker.accept='image/png,image/jpeg,image/webp,image/gif,image/bmp,image/avif'
  let pickerPosition
  function insertImages(files, mark, attachments=false) {
    const isImage=f=>/^image\/(?:png|jpe?g|webp|gif|bmp|avif)$/i.test(f.type)
    const images=attachments?[...files]:[...files].filter(isImage)
    if(attachments && (images.length>5000 || images.some(f=>f.size>16*1024*1024) ||
       images.reduce((n,f)=>n+f.size,0)>32*1024*1024)){
      message.textContent=tr('До 16 МиБ на файл и 32 МиБ за раз.','Up to 16 MiB per file and 32 MiB at a time.')
      return
    }
    if(!images.length){message.textContent=tr('Выберите PNG, JPEG, WebP, GIF, BMP или AVIF','Choose a PNG, JPEG, WebP, GIF, BMP, or AVIF image.');return}
    const resolveMark=trackInsertion(mark)
    const task=Promise.all(images.map(file=>new Promise((resolve,reject)=>{
        const reader=new FileReader()
        reader.onload=()=>resolve(isImage(file)?{type:'image',src:reader.result,alt:file.name||''}
          :{type:'attachment',name:file.name,data:reader.result.slice(reader.result.indexOf(',')+1)})
        reader.onerror=()=>reject(reader.error)
        reader.readAsDataURL(file)
    }))).then(blocks=>{
      if(!finished){
        replaceAtMark(blocks,resolveMark(),true);message.textContent=''
      }
    }).catch(()=>{message.textContent=tr('Не удалось прочитать файл','Could not read the file.')})
      .finally(()=>pendingImages.delete(task))
    pendingImages.add(task)
    return task
  }
  filePicker.onchange=()=>{insertImages(filePicker.files,pickerPosition?.()||position());filePicker.value='';pickerPosition=null}
  filePicker.oncancel=()=>{pickerPosition=null}
  function paste(e) {
    e.preventDefault()
    if(e.clipboardData.files.length){insertImages(e.clipboardData.files,position());return}
    const range=multiTextRange(), mark=position()
    const plain=e.clipboardData.getData('text/plain')
    const snippet=pastedCode(plain,blockText(body[mark.index]).trim()==='')
    if(snippet && !range){insertCode(snippet,mark);return}
    const html=e.clipboardData.getData('text/html')
    const template=html ? el('template') : null
    // Template contents are inert. Only validated text marks are rebuilt in the editor.
    if(template)template.innerHTML=html
    const paragraphs=readClipboardParagraphs(template?.content,plain || null,marksForElement)
    if(!paragraphs.length)return
    if(paragraphs.length>1){
      const target=range || {start:{index:mark.index,offset:mark.start},end:{index:mark.index,offset:mark.end}}
      const first=body[target.start.index]
      const fragment=paragraphs.map((runs,i)=>i?continuedListItem(first,runs):{...first,runs})
      remember()
      applyTextEdit(replaceTextRange(body,target,fragment))
      return
    }
    const [runs]=paragraphs
    if(range){replaceSelectedRuns(range,runs);return}
    const clean=el('div')
    appendRuns(clean,runs)
    document.execCommand('insertHTML',false,clean.innerHTML)
  }
  function autoList(e,i){
    if(e.isComposing || !e.cancelable || e.inputType!=='insertText' || e.data!==' ' || body[i].type!=='paragraph')return
    const mark=currentSelection()
    if(!mark || mark.start!==mark.end || mark.start>5)return
    const block=body[i], item=listItemForPrefix(block,blockText(block).slice(0,mark.start))
    if(!item)return
    e.preventDefault();remember()
    const next=[...body]
    next[i]={...item,runs:sliceRuns(block.runs,mark.start)}
    applyBody(next,i,0)
  }
  function visualLineEdge(row, direction) {
    const selection=getSelection(), saved=selection.getRangeAt(0).cloneRange()
    selection.modify('move',direction,'lineboundary')
    const edge=row.contains(selection.focusNode)?offsetAt(row,selection.focusNode,selection.focusOffset):null
    selection.removeAllRanges();selection.addRange(saved)
    return edge
  }
  function moveVertically(i,offset,up) {
    const next=up?i-1:i+1
    if(!body[next])return false
    const limit=up?0:blockText(body[i]).length
    const row=blockRefs[i]
    const edge=up?blockText(body[next]).length:0
    if(!getSelection().modify){
      if(offset!==limit)return false
      focusBlock(next,edge);return true
    }
    if(offset!==limit && visualLineEdge(row,up?'backward':'forward')!==limit)return false
    const column=up?offset:offset-(visualLineEdge(row,'backward')??offset)
    focusBlock(next,edge)
    if(!textTypes.has(body[next].type))return true
    const other=visualLineEdge(blockRefs[next],up?'backward':'forward')??edge
    const text=blockText(body[next])
    let target=Math.min(Math.min(edge,other)+column,Math.max(edge,other))
    if(target>0 && /[\uDC00-\uDFFF]/.test(text.charAt(target)))target--
    setCaret(blockRefs[next],target)
    revealTextCaret(blockRefs[next])
    return true
  }
  function textKeys(e,i){
    if(e.isComposing || e.keyCode===229)return
    const range=multiTextRange()
    if(range){
      if(primaryCommand(e) && !e.shiftKey && ['KeyB','KeyI','KeyK'].includes(e.code)){
        e.preventDefault();e.stopPropagation()
        if(!e.repeat){if(e.code==='KeyK')linkDialog();else format(e.code==='KeyB'?'bold':'italic')}
      }else if(['Backspace','Delete','Enter'].includes(e.key) && !e.ctrlKey && !e.metaKey && !e.altKey){
        e.preventDefault()
        replaceSelectedRuns(range,e.shiftKey && e.key==='Enter'?[{text:'\n'}]:[],e.key==='Enter' && !e.shiftKey)
      }else if(e.key==='Tab' && !e.altKey && !e.ctrlKey && !e.metaKey){
        e.preventDefault();e.stopPropagation();indent(e.shiftKey?-1:1)
      }
      return
    }
    const mark=currentSelection()
    if(!mark)return
    if(primaryCommand(e) && !e.shiftKey && ['KeyB','KeyI','KeyK'].includes(e.code)){
      e.preventDefault();e.stopPropagation()
      if(!e.repeat){
        if(e.code==='KeyK')linkDialog()
        else format(e.code==='KeyB'?'bold':'italic')
      }
      return
    }
    if(!e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey && mark.start===mark.end){
      if((e.key==='ArrowUp'||e.key==='ArrowDown') && moveVertically(i,mark.start,e.key==='ArrowUp')){
        e.preventDefault();return
      }
      if(e.key==='ArrowLeft'&&mark.start===0&&i>0){
        e.preventDefault();focusBlock(i-1,blockText(body[i-1]).length);return
      }
      if(e.key==='ArrowRight'&&mark.end===blockText(body[i]).length&&i+1<body.length){
        e.preventDefault();focusBlock(i+1,0);return
      }
    }
    const block=body[i], style=listStyleOf(block)
    if(isTaskStyle(style) && primaryCommand(e) && !e.shiftKey && e.key==='Enter'){
      e.preventDefault();e.stopPropagation()
      if(!e.repeat)changeTask(i,'done')
      return
    }
    if(style && e.key==='Tab' && !e.altKey && !e.ctrlKey && !e.metaKey){
      e.preventDefault();e.stopPropagation();indent(e.shiftKey?-1:1);return
    }
    const emptyEnter=e.key==='Enter' && blockText(block)===''
    const initialBackspace=e.key==='Backspace' && mark.start===0 && mark.end===0
    if(style && !e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey && (emptyEnter || initialBackspace)){
      e.preventDefault();remember()
      const next=[...body];next[i]=atParentLevel(body,i);applyBody(next,i,0);return
    }
    if(e.key==='Enter' && !e.shiftKey && !e.ctrlKey && !e.metaKey){
      e.preventDefault()
      if(!e.altKey && block.type==='paragraph' && !style && mark.start===3 && mark.end===3 && blockText(block)==='---'){
        insertDivider(mark,true)
        return
      }
      remember()
      const b=body[i],next=[...body]
      const first=sliceRuns(b.runs,0,mark.start), rest=sliceRuns(b.runs,mark.end)
      if(isTaskStyle(style) && !mark.start && !mark.end && rest.length){
        next.splice(i,1,continuedListItem(b,first),{...b,runs:rest})
      }else next.splice(i,1,{...b,runs:first},continuedListItem(b,rest))
      applyBody(next,i+1,0)
    }else if(mark.start===mark.end && ((e.key==='Backspace' && mark.start===0 && i>0)||(e.key==='Delete'&&mark.end===blockText(body[i]).length&&i+1<body.length))){
      e.preventDefault()
      const left=e.key==='Backspace'?i-1:i,right=left+1
      const adjacent=e.key==='Backspace'?left:right
      if(body[adjacent].type==='divider' && !e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey){
        removeBlock(adjacent,left,mark.start);return
      }
      if(!textTypes.has(body[left].type)||!textTypes.has(body[right].type)){
        focusBlock(e.key==='Backspace'?left:right,0);return
      }
      remember()
      const offset=blockText(body[left]).length,next=[...body]
      next.splice(left,2,{...body[left],runs:[...body[left].runs,...body[right].runs]})
      applyBody(next,left,offset)
    }
  }
  function external(e){
    const a=e.target.closest('a')
    if(!a)return
    e.preventDefault()
    if(a.dataset.folderPath){
      if(!getSelection()?.isCollapsed && e.detail) return
      message.textContent=''
      openFolder(a.dataset.folderPath).catch(error=>{message.textContent=folderError(error)})
      return
    }
    const href=safeLink(a.href)
    if (!href || (!e.ctrlKey && !e.metaKey))return
    if(window.runtime?.BrowserOpenURL)window.runtime.BrowserOpenURL(href)
    else window.open(href,'_blank','noopener,noreferrer')
  }
  content.addEventListener('keydown',event=>{
    if(event.key==='Enter' && event.target.matches('a[data-folder-path]')){
      event.stopPropagation();external(event)
    }
  },true)
  function removeBlock(i,focus=i,offset=0) {
    remember()
    const next=[...body];next.splice(i,1)
    applyBody(next,focus,offset)
  }
  function insertDivider(mark,fromTyping=false) {
    activeInline?.flush()
    if(Number.isInteger(mark.boundary)){replaceAtMark([{type:'divider'}],mark,true);return}
    const {index,start}=mark
    remember()
    const block=body[index], inserted=[]
    const isText=textTypes.has(block.type), splitText=isText && !fromTyping
    const before=splitText ? sliceRuns(block.runs,0,start) : []
    const after=splitText ? sliceRuns(block.runs,start) : []
    if(before.length)inserted.push({...block,runs:before})
    else if(!isText)inserted.push(block)
    inserted.push({type:'divider'})
    const focus=index+inserted.length
    if(after.length){
      const splitTask=before.length && isTaskStyle(listStyleOf(block))
      inserted.push(splitTask ? continuedListItem(block,after) : {...block,runs:after})
    }
    else if(!textTypes.has(body[index+1]?.type))inserted.push(paragraph())
    const next=[...body]
    next.splice(index,1,...inserted)
    applyBody(next,focus,0)
  }
  function insertCode(snippet,mark=position()) {
    activeInline?.flush()
    const selection=textTypes.has(body[mark.index]?.type) ? blockText(body[mark.index]).slice(mark.start,mark.end) : ''
    const block=snippet||{type:'code',language:'auto',text:selection}
    replaceAtMark([block],mark,true)
    const index=body.indexOf(block)
    focusBlock(index,block.text.length)
    blockRefs[index].scrollIntoView({block:'nearest'})
  }
  function moveFromBlock(index,direction,continueText) {
    const next=index+direction
    if(continueText && !textTypes.has(body[next]?.type)){
      remember()
      const blocks=[...body];blocks.splice(index+1,0,paragraph())
      applyBody(blocks,index+1,0)
    }else if(next>=0 && next<body.length){
      focusBlock(next,direction<0?blockText(body[next]).length:0)
    }else if(direction<0 && !embed){titleBox.focus();return true}else return false
    blockRefs[active]?.scrollIntoView({block:'nearest'})
    return true
  }
  const inlineRows = new WeakMap()
  const workbooks = noteWorkbooks()
  let refreshedRevision = -1
  function refreshWorkbooks(){
    if(refreshedRevision===workbooks.revision)return
    for(const view of inlineViews.values())view.refreshWorkbook()
    refreshedRevision=workbooks.revision
  }
  function updatedPeers(index,next,structure){
    const before=body[index].board?.elements, after=next.board?.elements
    if(!before || !after || before===after)return []
    const names=new Map()
    const updatedTables=new Map(after.filter(e=>e.type==='table').map(e=>[e.id,e]))
    for(const item of before){
      if(item.type!=='table' || !item.name)continue
      const updated=updatedTables.get(item.id)
      if(!updated || updated.name===item.name)continue
      // A duplicated old name could only have resolved inside its own block.
      if(uniqueTableName(workbooks.peers(inlineIds.get(body[index])),item.name)===item.name)names.set(item.name,updated.name)
    }
    const sourceKey=inlineIds.get(body[index])
    const sourceTable=structure && updatedTables.get(structure.id)
    if(!names.size && !sourceTable)return []
    let deletedIndices
    if(sourceTable && structure.kind==='delete'){
      const previous=before.find(item=>item.type==='table' && item.id===sourceTable.id)
      deletedIndices=[...structure.indices].filter(i=>Number.isInteger(i) && i>=0 && i<previous[structure.axis])
    }
    const affected=[]
    body.forEach((block,i)=>{
      if(i===index || !hasTables(block))return
      const original=block.board.elements
      let elements=original
      if(names.size)elements=elements.map(e=>e.type==='table'?rewriteCells(e,names):e)
      if(sourceTable && workbooks.canReference(inlineIds.get(block),sourceKey,sourceTable)){
        elements=deletedIndices
          ? rebaseTableLinksAfterDelete(elements,sourceTable.name,structure.axis,deletedIndices)
          : rebaseTableLinks(elements,sourceTable.name,structure.axis,structure.index,structure.count)
      }
      if(elements!==original && elements.some((e,j)=>e!==original[j])) {
        affected.push([i,{...block,board:{...block.board,elements}}])
      }
    })
    return affected
  }
  function activateInline(view){
    if(!view || finished)return
    if(activeInline!==view){
      const previous=activeInline
      activeInline=view
      previous?.setActive(false)
    }
    const index=blockRefs.indexOf(view.row)
    if(index>=0)active=index
    view.setActive(true)
    syncTools()
  }
  function leaveInline(){
    const previous=activeInline
    activeInline=null
    previous?.setActive(false)
  }
  function inlineFor(block){
    let id=inlineIds.get(block)
    if(!id){id=Symbol();inlineIds.set(block,id)}
    if(!hasTables(block))workbooks.forget(id)
    let view=inlineViews.get(id)
    const direct=isDirectTableBlock(block)
    if(view && Boolean(view.direct)!==direct){
      if(activeInline===view)activeInline=null
      inlineViews.delete(id);view.destroy();view=null
    }
    if(view){view.update(block);return view}
    const index=()=>body.findIndex(b=>inlineIds.get(b)===id)
    const createView=direct?createDirectTables:createInlineBoard
    view=createView(block,{
      key:id,
      mountRichText:mountCanvasText(note.id,notes,onOpenNote && navigateTo),
      peerTables:()=>workbooks.peers(id),
      workbook:elements=>workbooks.workbook(id,elements),
      canRenameTable:(_table,name)=>uniqueTableName(workbooks.peers(id),name)===name.trim(),
      activate:()=>activateInline(view),
      exit(){
        const i=index()
        leaveInline()
        if(i>=0 && textTypes.has(body[i+1]?.type))focusBlock(i+1)
        else if(i>0 && textTypes.has(body[i-1]?.type))focusBlock(i-1,blockText(body[i-1]).length)
        else titleBox.focus({preventScroll:true})
      },
      remove(){const i=index();if(i>=0)removeBlock(i)},
      undo:history,
      message:text=>{message.textContent=text},
      historyState:()=>({undo:!!past.length,redo:!!future.length}),
      change(next,checkpoint,structure){
        const i=index()
        if(i<0 || finished || inlineViews.get(id)!==view)return
        if(checkpoint)remember()
        const switchView=Boolean(view.direct)!==isDirectTableBlock(next)
        const affected=workbooks.revision===refreshedRevision && !structure && !switchView ? [] : updatedPeers(i,next,structure)
        inlineIds.set(next,id)
        body=[...body];body[i]=next
        if(!hasTables(next))workbooks.forget(id)
        for(const [index,other] of affected){
          const key=inlineIds.get(body[index])
          inlineIds.set(other,key);body[index]=other
          inlineViews.get(key)?.update(other)
        }
        if(switchView){
          render()
          const replacement=inlineViews.get(id)
          activateInline(replacement);replacement.row.focus({preventScroll:true})
        }
        refreshWorkbooks()
        emit()
      }
    })
    inlineViews.set(id,view);inlineRows.set(view.row,view)
    return view
  }
  function insertInline(table,mark=position()){
    activeInline?.flush()
    const block=table
      ? newTableBlock(uniqueTableName(workbooks.peers(),tr('Таблица 1','Table 1')))
      : {type:'drawing',presentation:'drawing',board:emptyBoard()}
    replaceAtMark([block],mark,true)
    const view=inlineViews.get(inlineIds.get(block))
    activateInline(view)
    view.row.scrollIntoView({block:'nearest'})
    if(table)view.focus()
    else view.startDrawing()
  }
  function trackInline(event){
    const frame=event.target.closest('[data-note-embed]')
    if(frame){
      const target=inlineRows.get(frame)
      if(event.type==='pointerdown' && target && activeInline && target!==activeInline){
        const table=target.tableAt(event.target)
        if(table && activeInline.pickExternalCell(event,table,workbooks.canReference(activeInline.key,target.key,table)))return
      }
      activateInline(target)
    }
    else if(insertButton?.contains(event.target) || toolMenu?.contains(event.target))return
    else if(activeInline && !event.target.closest('dialog'))leaveInline()
  }
  root.addEventListener('pointerdown',trackInline,true)
  root.addEventListener('focusin',trackInline,true)
  function syncTaskRow(wrapper,block){
    const state=taskStateOf(block)
    wrapper.dataset.taskState=state
    for(const control of wrapper.querySelectorAll('.ve-task-control')){
      const done=control.dataset.outcome==='done', selected=state===control.dataset.outcome
      control.setAttribute('aria-checked',String(selected))
      const action=selected ? tr('Вернуть в работу','Reopen task') :
        done ? tr('Отметить выполненной','Mark complete') : tr('Отменить задачу','Cancel task')
      control.title=done ? action+' ('+shortcutLabel('Ctrl+Enter')+')' : action
      if(!done)control.lastElementChild.textContent=selected?tr('Отменено','Cancelled'):tr('Отменить','Cancel')
    }
  }
  function changeTask(i,outcome){
    const next=toggleTask(body[i],outcome)
    if(next===body[i])return
    remember()
    body=[...body];body[i]=next
    // Keep the native selection, keyboard focus and any adjacent editor intact.
    syncTaskRow(blockRefs[i].parentNode,next)
    emit()
  }
  function taskRow(row,block,i){
    const wrapper=el('div','ve-task-row'), controls=el('div','ve-task-controls')
    wrapper.style.marginInlineStart=indentOf(block)*20+'px'
    row.id='ve-task-text-'+(++taskTextId)
    wrapper.append(controls,row)
    for(const outcome of block.listStyle==='task-choice'?['done','cancelled']:['done']){
      const done=outcome==='done'
      const control=el('button','ve-task-control')
      control.type='button';control.dataset.outcome=outcome
      control.setAttribute('role','checkbox')
      control.setAttribute('aria-label',done?tr('Задача выполнена','Task complete'):tr('Задача отменена','Task cancelled'))
      control.setAttribute('aria-describedby',row.id)
      control.append(icon(done?'check':'close'))
      control.onmousedown=e=>{if(e.button===0)e.preventDefault()}
      control.onfocus=()=>{active=i;syncTools()}
      control.onclick=()=>changeTask(i,outcome)
      if(done)controls.append(control)
      else{
        control.append(el('span'))
        wrapper.append(control)
      }
    }
    row.setAttribute('aria-keyshortcuts',shortcutAria('Ctrl+Enter'))
    syncTaskRow(wrapper,block)
    return wrapper
  }
  function render() {
    toolMenu?.dismiss()
    textSelection.clear()
    tagNav.clearPaint()
    blockRefs=[]
    const previousCodeViews=codeViews
    codeViews=new Map()
    const keep=new Set()
    const markers=listMarkers(body)
    const rows=body.map((b,i)=>{
      if(textTypes.has(b.type)){
        const row=el('div','ve-text ve-'+b.type);row.contentEditable='true';row.dataset.index=i
        const task=isTaskStyle(listStyleOf(b))
        if(!task)row.style.marginInlineStart=indentOf(b)*20+'px'
        row.spellcheck=true;row.setAttribute('role','textbox');row.setAttribute('aria-multiline','true')
        const label=tr('Текст заметки, блок ','Note text, block ')+(i+1)
        if(markers[i] && !task){
          row.classList.add('ve-list-item')
          row.dataset.marker=markers[i]
          row.style.setProperty('--ve-marker-width',Math.max(2,markers[i].length)+'ch')
        }
        row.setAttribute('aria-label',task ? tr('Текст задачи, блок ','Task text, block ')+(i+1) :
          markers[i]?label+' · '+tr('Пункт списка','List item')+' '+markers[i]:label)
        row.dataset.placeholder=task?tr('Задача…','Task…'):body.length===1?tr('Начните писать…','Start writing…'):''
        appendRuns(row,b.runs)
        tagNav.paint(row)
        row.onfocus=()=>{active=i;syncTools()}
        row.onkeydown=e=>{if(!tagNav.keydown(e,row))textKeys(e,i)}
        row.onbeforeinput=e=>autoList(e,i);row.onpaste=paste
        row.onclick=e=>{if(!tagNav.activate(e,row))external(e)}
        row.oninput=()=>{
          remember('block-'+i);body=[...body];body[i]={...body[i],runs:readRuns(row)}
          tagNav.paint(row)
          emit();syncTools()
        }
        blockRefs.push(row);return task?taskRow(row,b,i):row
      }
      if(b.type==='code'){
        let view=previousCodeViews.get(b)
        if(view)view.setIndex(i)
        else view=createCodeBlockView(b,{el,button,index:i,
          activate:index=>{active=index;syncTools()},
          beforeEdit:remember,history,
          change(next,index){
            codeViews.delete(body[index]);codeViews.set(next,view)
            body=[...body];body[index]=next;emit()
          },
          move:moveFromBlock,remove:removeBlock,
        })
        codeViews.set(b,view)
        blockRefs.push(view.row);return view.row
      }
      if(b.type==='credentials' && !embed && isProtected?.()){
        const row=createCredentialBlock({block:b,onChange(next,key){
          if(finished || !isProtected())return
          remember(key?'credentials-'+i+'-'+key:undefined)
          body=[...body];body[i]=next;emit()
        },onRemove:()=>removeBlock(i)})
        row.addEventListener('focusin',()=>{active=i;syncTools()})
        blockRefs.push(row)
        return row
      }
      if(b.type==='divider'){
        const row=el('hr','ve-rule')
        row.tabIndex=0;row.setAttribute('aria-label',tr('Горизонтальная линия','Horizontal rule'))
        row.onfocus=()=>{active=i;syncTools()}
        row.onkeydown=e=>{
          if(e.isComposing || e.keyCode===229 || e.shiftKey || e.altKey || e.ctrlKey || e.metaKey)return
          if(e.key==='Delete'||e.key==='Backspace'){e.preventDefault();removeBlock(i);return}
          if(['ArrowUp','ArrowLeft','ArrowDown','ArrowRight','Enter'].includes(e.key)){
            e.preventDefault()
            moveFromBlock(i,e.key==='ArrowUp'||e.key==='ArrowLeft'?-1:1,e.key==='Enter')
          }
        }
        blockRefs.push(row);return row
      }
      if(b.type==='drawing'&&(Array.isArray(b.strokes)||b.board)){
        const view=inlineFor(b)
        keep.add(inlineIds.get(b));blockRefs.push(view.row)
        return view.row
      }
      const row=el('figure','ve-media');blockRefs.push(row);row.tabIndex=0
      row.onfocus=()=>{active=i;syncTools()}
      row.onkeydown=e=>{if(e.target===row&&(e.key==='Backspace'||e.key==='Delete')){e.preventDefault();removeBlock(i)}}
      const ops=el('div','ve-media-actions')
      if(b.type==='attachment'){
        row.classList.add('ve-attachment')
        row.append(icon('file'),el('figcaption','ve-attachment-name',attachmentName(b)))
        const label=tr('Сохранить файл…','Save file…')
        const save=button(label,null,async()=>{
          save.disabled=true
          try{await saveNoteAttachment(b,label)}
          catch{message.textContent=tr('Не удалось сохранить файл.','Could not save the file.')}
          finally{save.disabled=false}
        },true)
        row.append(save)
      }else if(b.type==='image' && safeImage(b.src)){
        const img=el('img');img.src=b.src;img.alt=b.alt||tr('Изображение','Image');img.draggable=false;row.append(img)
      }else row.append(el('figcaption','',tr('Вложение','Attachment')))
      if(!embed && (b.type==='image' || b.type==='attachment')){
        row.addEventListener('pointerdown',event=>{
          if(event.button===0 && !event.target.closest('button'))offerTabCopy(row,event,()=>mediaCopy(b))
        })
      }
      ops.append(button(tr('Убрать блок','Remove block'),'trash',()=>removeBlock(i)))
      row.append(ops)
      row.addEventListener('click',e=>{if(!e.target.closest('button'))row.focus()})
      return row
    })
    for(const [id,view] of inlineViews)if(!keep.has(id)){
      if(activeInline===view)activeInline=null
      inlineViews.delete(id);workbooks.forget(id);view.destroy()
    }
    // Keep surviving board nodes attached so a text edit in a neighbouring
    // paragraph preserves their viewport, input focus and pending imports.
    const scrollTop=scroll.scrollTop, retained=new Set(rows)
    for(const row of [...content.children])if(!retained.has(row))row.remove()
    rows.forEach((row,i)=>{if(content.children[i]!==row)content.insertBefore(row,content.children[i]||null)})
    blockMove?.refresh(active)
    blockInsert?.refresh()
    if(scrollTop)scroll.scrollTop=scrollTop
    for(const view of inlineViews.values())view.mount()
    refreshWorkbooks()
    syncTools()
  }
  function insertLinkAt(mark, link) {
    const block=body[mark.index]
    if(!textTypes.has(block.type)){
      replaceAtMark([{...paragraph(),runs:[link]}],mark)
      return
    }
    const next=[...body], after=sliceRuns(block.runs,mark.end)
    const selected=sliceRuns(block.runs,mark.start,mark.end)
    const runs=selected.length && selected.map(r=>r.text).join('')===link.text
      ? selected.map(({href,folderPath,...run})=>({...run,...link,text:run.text}))
      : [link]
    remember()
    next[mark.index]={...block,runs:[...sliceRuns(block.runs,0,mark.start),...runs,...after]}
    applyBody(next,mark.index,mark.start+link.text.length)
    // Position subsequent typing outside the editable link, including at the end of a paragraph.
    const selection=getSelection(), anchor=selection.focusNode?.parentElement?.closest('a')
    if(anchor && blockRefs[mark.index].contains(anchor)){
      const range=document.createRange()
      range.setStartAfter(anchor);range.collapse(true)
      selection.removeAllRanges();selection.addRange(range)
    }
  }
  async function insertFolder(){
    if(!canPickFolder()){linkDialog(true);return}
    const range=multiTextRange(), mark=position(), block=body[mark.index], original=body
    message.textContent=''
    try{
      const path=await pickFolder()
      if(!path||finished||closePending||document.querySelector('.vault-lock-screen'))return
      if(range){if(original===body)formatRange(range,'folderPath',path);return}
      const index=body.indexOf(block)
      if(index<0)return
      const label=blockText(block).slice(mark.start,mark.end)
      insertLinkAt({...mark,index},{text:label||folderLabel(path),folderPath:path})
    }catch(error){message.textContent=folderError(error)}
  }
  function linkDialog(folderOnly=false){
    const range=multiTextRange()
    if(!range)ensureText()
    const mark=range?null:currentSelection()
    if(!mark && !range)return
    const existing=mark && mark.start===mark.end ? linkAtCursor(mark) : null
    if(existing){mark.start=existing.start;mark.end=existing.end}
    const selected=mark?blockText(body[mark.index]).slice(mark.start,mark.end):''
    const dlg=modal(root,folderOnly?tr('Ссылка на папку','Folder link'):tr('Вставить ссылку','Insert link')),form=el('form','ve-link-form')
    const label=el('label','',folderOnly?tr('Путь к папке','Folder path'):tr('Адрес ссылки или путь к папке','Link address or folder path')),input=el('input','ve-input')
    input.placeholder=folderOnly?'C:\\…':'https://';input.type='text';input.required=true
    input.value=existing?.address||(isFolderPath(selected)?selected:safeLink(selected))||'';label.append(input)
    const textLabel=el('label','',tr('Текст ссылки','Link text')),linkText=el('input','ve-input')
    linkText.value=selected;linkText.placeholder=tr('Текст или адрес','Text or URL');textLabel.append(linkText)
    const actions=el('div','ve-actions'),cancel=button(tr('Отмена','Cancel'),null,()=>dlg.close(),true)
    const save=el('button','ve-btn ve-primary',tr('Вставить','Insert'));save.type='submit'
    actions.append(cancel,save);form.append(label,...(range?[]:[textLabel]),actions);dlg.append(form);input.focus()
    input.oninput=()=>input.setCustomValidity('')
    input.oninvalid=()=>{if(!input.value.trim())input.setCustomValidity(tr('Введите адрес ссылки.','Enter a link address.'))}
    form.onsubmit=e=>{
      e.preventDefault()
      const address=input.value.trim(), folder=isFolderPath(address), href=!folderOnly && safeLink(address)
      if(!folder && !href){
        input.setCustomValidity(folderOnly?folderError('VD_FOLDER_INVALID'):tr('Введите веб-адрес, mailto: или полный путь к папке.','Enter a web address, mailto: link or full folder path.'))
        input.reportValidity();return
      }
      const link=folder?{text:linkText.value||folderLabel(address),folderPath:address}:{text:linkText.value||href,href}
      dlg.close()
      if(range)formatRange(range,folder?'folderPath':'href',folder?address:href)
      else insertLinkAt(mark,link)
    }
  }
  function linkAtCursor(mark){
    const runs=body[mark.index].runs
    let end=0
    for(let i=0;i<runs.length;i++){
      const start=end, address=runs[i].folderPath||runs[i].href
      end+=runs[i].text.length
      if(!address)continue
      while(i+1<runs.length && (runs[i+1].folderPath||runs[i+1].href)===address)end+=runs[++i].text.length
      if(start<=mark.start && mark.start<end)return {start,end,address}
    }
    return null
  }
  function colors(){
    const multi=multiTextRange()
    if(!multi)ensureText()
    const range=multi?null:getSelection().getRangeAt(0).cloneRange()
    const dlg=modal(root,tr('Цвет текста','Text color')), choices=el('div','ve-color-choices')
    const apply=color=>{
      dlg.close()
      if(multi){formatRange(multi,'foreColor',color);return}
      blockRefs[active].focus()
      const selection=getSelection();selection.removeAllRanges();selection.addRange(range)
      format('foreColor',color)
    }
    const frame=root.closest('.vb-rich-frame')
    const custom=el('input');custom.type='color';custom.setAttribute('aria-label',tr('Произвольный цвет текста','Custom text color'))
    let customPicked=false
    custom.oninput=()=>{customPicked=true}
    function syncPalette(){
      const ink=(frame ? frame.dataset.light==='true' : isLightTheme()) ? lightPaperInk : darkPaperInk
      ink.forEach((color,index)=>{
        let swatch=choices.children[index]
        const name=tr('Выбрать ','Choose ')+color
        if(!swatch){
          swatch=button(name,null,()=>apply(swatch.dataset.color))
          swatch.classList.add('ve-swatch');choices.append(swatch)
        }
        swatch.dataset.color=color;swatch.title=name;swatch.setAttribute('aria-label',name)
        swatch.style.setProperty('--ve-ink',color)
      })
      if(!customPicked)custom.value=ink[0]
    }
    stopColorPicker?.()
    syncPalette()
    window.addEventListener('videron:themechange',syncPalette)
    const stop=()=>window.removeEventListener('videron:themechange',syncPalette)
    stopColorPicker=stop
    dlg.addEventListener('close',()=>{stop();if(stopColorPicker===stop)stopColorPicker=null},{once:true})
    const actions=el('div','ve-actions'),pick=button(tr('Применить цвет','Apply color'),null,()=>apply(custom.value),true)
    actions.append(custom,pick);dlg.append(choices,actions)
  }
  const kind=el('select','ve-kind');kind.setAttribute('aria-label',tr('Стиль абзаца','Paragraph style'))
  for(const [name,label] of [['paragraph',tr('Текст','Paragraph')],['heading',tr('Заголовок','Heading')],['subheading',tr('Подзаголовок','Subheading')],['quote',tr('Цитата','Quote')]])kind.add(option(name,label))
  kind.add(option('bullet',tr('• Список','• List')))
  kind.add(option('decimal',tr('1. Список','1. List')))
  kind.add(option('parenthesis',tr('1) Список','1) List')))
  kind.add(option('task',tr('Чек-лист','Checklist')))
  kind.add(option('task-choice',tr('Чек-лист с отменой','Cancellable checklist')))
  if(embed){
    const insertGroup=el('optgroup');insertGroup.label=tr('Вставить','Insert')
    insertGroup.append(option('divider',tr('Горизонтальная линия','Horizontal rule')))
    kind.append(insertGroup)
  }
  let typeMark
  kind.onpointerdown=()=>{typeMark={...position(),range:multiTextRange()}}
  kind.onblur=()=>{typeMark=null}
  kind.onkeydown=e=>{
    if(e.key!=='Escape'||e.isComposing)return
    e.stopPropagation()
    const mark=typeMark||position()
    if(mark.range)selectTextRange(mark.range.start,mark.range.end)
    else focusBlock(mark.index,mark.start,mark.end)
  }
  function setParagraphStyle(type,mark){
    const range=mark.range || multiTextRange()
    const styledBlock=block=>isListStyle(type)?withListStyle(block,type):{...withListStyle(block,null),type}
    if(range){
      changeParagraphs(range,styledBlock)
      return
    }
    const block=body[mark.index]
    if(!block || block.type==='code')return
    const isText=textTypes.has(block.type)
    const base=isText?block:paragraph()
    const styled=styledBlock(base)
    const index=isText?mark.index:mark.index+1
    remember()
    const next=[...body]
    next.splice(index,isText?1:0,styled)
    applyBody(next,index,isText?mark.start:0,isText?mark.end:0)
  }
  kind.onchange=()=>{
    const type=kind.value, mark=typeMark||position();typeMark=null
    if(type==='divider')insertDivider(mark)
    else setParagraphStyle(type,mark)
  }
  const checklistBtn=button(tr('Чек-лист','Checklist'),'task',()=>{
    const mark=position(),range=multiTextRange()
    if(!range){
      setParagraphStyle(isTaskStyle(listStyleOf(body[mark.index]))?'paragraph':'task',mark)
      return
    }
    const last=range.end.offset===0?range.end.index-1:range.end.index
    const onlyTasks=body.slice(range.start.index,last+1).every(block=>isTaskStyle(listStyleOf(block)))
    changeParagraphs(range,block=>{
      if(onlyTasks)return withListStyle(block,null)
      return isTaskStyle(listStyleOf(block))?block:withListStyle(block,'task')
    })
  },true)
  checklistBtn.dataset.taskStyle='task'
  const boldBtn=button(shortcutLabel(tr('Полужирный (Ctrl+B)','Bold (Ctrl+B)')),'bold',()=>format('bold')),italicBtn=button(shortcutLabel(tr('Курсив (Ctrl+I)','Italic (Ctrl+I)')),'italic',()=>format('italic'))
  function changeParagraphs(range,transform){
    remember()
    const next=[...body]
    const last=range.end.offset===0?range.end.index-1:range.end.index
    for(let i=range.start.index;i<=last;i++)next[i]=transform(body[i],i)
    applyTextEdit({body:next,...range},true)
  }
  function indent(delta){
    const range=multiTextRange()
    if(range){
      changeParagraphs(range,(block,index)=>listStyleOf(block) && delta<0?atParentLevel(body,index):
        {...block,indent:Math.max(0,Math.min(8,indentOf(block)+delta))})
      return
    }
    ensureText()
    const index=active, mark=position(), block=body[index], depth=indentOf(block)
    const level=Math.max(0,Math.min(8,depth+delta))
    if(level===depth && !(listStyleOf(block) && delta<0))return
    remember();const next=[...body]
    next[index]=listStyleOf(block) && delta<0 ? atParentLevel(body,index) : {...block,indent:level}
    applyBody(next,index,mark.start,mark.end)
  }
  const undoBtn=button(shortcutLabel(tr('Отменить (Ctrl+Z)','Undo (Ctrl+Z)')),'undo',()=>history(false)),redoBtn=button(shortcutLabel(tr('Повторить (Ctrl+Shift+Z)','Redo (Ctrl+Shift+Z)')),'redo',()=>history(true))
  const insertLabel=tr('Вставить','Insert')
  const insertButton=embed?null:button(insertLabel,'plus',()=>openInsertMenu(insertButton),true)
  function chooseImage(mark){pickerPosition=trackInsertion(mark);filePicker.click()}
  function openInsertMenu(anchor,mark=position()){
    const range=multiTextRange()
    function insertText(style){
      const base=paragraph(),current=body[mark.index]
      if(textTypes.has(current?.type))base.runs=sliceRuns(current.runs,mark.start,mark.end)
      const block=style?withListStyle(base,style):base
      replaceAtMark([block],mark)
      focusBlock(body.indexOf(block),blockText(block).length)
    }
    const items=[
      [tr('Текст','Paragraph'),'paragraph',()=>insertText()],
      [tr('Пункт чек-листа','Checklist item'),'task',()=>insertText('task')],
      [tr('Пункт чек-листа с отменой','Cancellable checklist item'),'taskChoice',()=>insertText('task-choice')],
      null,
      [tr('Изображение','Image'),'image',()=>chooseImage(mark)],
      [tr('Рисунок','Drawing'),'pen',()=>insertInline(false,mark)],
      [tr('Таблица','Table'),'table',()=>insertInline(true,mark)],
      [tr('Блок кода','Code block'),'code',()=>insertCode(undefined,mark)],
      [tr('Горизонтальная линия','Horizontal rule'),'rule',()=>insertDivider(mark)]
    ]
    if(manageProtection)items.push([tr('Логины и пароли','Logins and passwords'),'key',()=>insertCredentials(mark)])
    if(mark.boundary==null && body[mark.index]?.type!=='code'){
      items.push(null,[tr('Ссылка на папку','Link to folder'),'folder',()=>{
        if(range)selectTextRange(range.start,range.end)
        else focusBlock(mark.index,mark.start,mark.end,false)
        void insertFolder()
      }])
    }
    openToolMenu(anchor,insertLabel,items)
  }
  function openToolMenu(anchor,label,items){
    const alreadyOpen=toolMenu?.anchor===anchor
    toolMenu?.dismiss()
    if(alreadyOpen)return
    const menu=el('div','menu ve-insert-menu')
    menu.anchor=anchor
    menu.setAttribute('role','menu');menu.setAttribute('aria-label',label)
    for(const entry of items){
      if(!entry){menu.append(el('hr'));continue}
      const [name,symbol,run,disabled=false]=entry
      const control=button(name,symbol,()=>{menu.dismiss();run()},true)
      control.setAttribute('role','menuitem');control.disabled=disabled;menu.append(control)
    }
    root.append(menu);toolMenu=menu;anchor.setAttribute('aria-expanded','true')
    function place(){
      if(!anchor.getClientRects().length){menu.dismiss();return}
      const rect=anchor.getBoundingClientRect(), gap=5
      const below=innerHeight-rect.bottom-gap*2,above=rect.top-gap*2
      const up=menu.scrollHeight+2>below && above>below
      menu.style.maxHeight=Math.max(32,up?above:below)+'px'
      menu.style.left=Math.max(gap,Math.min(rect.left,innerWidth-menu.offsetWidth-gap))+'px'
      menu.style.top=Math.max(gap,up?rect.top-gap-menu.offsetHeight:rect.bottom+gap)+'px'
    }
    const listeners=new AbortController(), options={capture:true,signal:listeners.signal}
    function outside(e){if(!menu.contains(e.target) && !anchor.contains(e.target))menu.dismiss()}
    menu.dismiss=()=>{
      listeners.abort();toolMenu=null;menu.remove();anchor.setAttribute('aria-expanded','false')
    }
    document.addEventListener('pointerdown',outside,options)
    document.addEventListener('focusin',outside,options)
    scroll.addEventListener('scroll',place,{signal:listeners.signal})
    window.addEventListener('resize',place,{signal:listeners.signal})
    const choices=[...menu.querySelectorAll('button:enabled')]
    menu.onkeydown=e=>{
      if(e.key==='Escape'||e.key==='Tab'){
        if(e.key==='Escape'){e.preventDefault();e.stopPropagation()}
        menu.dismiss();anchor.focus({preventScroll:true});return
      }
      const index=choices.indexOf(document.activeElement)
      let next
      if(e.key==='ArrowDown')next=(index+1)%choices.length
      else if(e.key==='ArrowUp')next=(index+choices.length-1)%choices.length
      else if(e.key==='Home')next=0
      else if(e.key==='End')next=choices.length-1
      else return
      e.preventDefault();e.stopPropagation();choices[next].focus()
    }
    place();choices[0].focus({preventScroll:true})
  }
  const findBtn=!embed && button(shortcutLabel(tr('Найти в заметке (Ctrl+F)','Find in note (Ctrl+F)')),'findInNote',()=>localFind.open())
  if(findBtn)findBtn.setAttribute('aria-keyshortcuts',shortcutAria('Ctrl+F'))
  const colorBtn=button(tr('Цвет текста','Text color'),'color',colors),linkBtn=button(tr('Вставить ссылку','Insert link'),'link',()=>linkDialog())
  linkBtn.title+=' ('+shortcutLabel('Ctrl+K')+')'
  for(const [control,key] of [[boldBtn,'Ctrl+B'],[italicBtn,'Ctrl+I'],[linkBtn,'Ctrl+K']])control.setAttribute('aria-keyshortcuts',shortcutAria(key))
  const folderBtn=embed?button(tr('Ссылка на папку','Link to folder'),'folder',insertFolder):null
  const outdentBtn=button(tr('Уменьшить отступ','Decrease indent'),'outdent',()=>indent(-1)),indentBtn=button(tr('Увеличить отступ','Increase indent'),'indent',()=>indent(1))
  const divider=()=>el('span','ve-divider')
  if(embed){
    toolbar.append(kind,checklistBtn,divider(),boldBtn,italicBtn,colorBtn,linkBtn,folderBtn,divider(),outdentBtn,indentBtn,divider(),
      button(tr('Вставить изображение','Insert image'),'image',()=>chooseImage(position())),
      button(tr('Вставить блок кода','Insert code block'),'code',()=>insertCode()),el('span','ve-spacer'),undoBtn,redoBtn)
  }else{
    insertButton.classList.add('ve-insert-trigger')
    const secondary=el('div','ve-toolbar-secondary')
    secondary.append(divider(),outdentBtn,indentBtn,divider(),findBtn,undoBtn,redoBtn)
    const moreLabel=tr('Ещё','More actions')
    const more=button(moreLabel,'more',()=>{
      const mark=position(),range=multiTextRange()
      function action(control,symbol){
        return [control.title,symbol,()=>{
          if(range)selectTextRange(range.start,range.end)
          else focusBlock(mark.index,mark.start,mark.end,false)
          control.click()
        },control.disabled]
      }
      openToolMenu(more,moreLabel,[action(outdentBtn,'outdent'),action(indentBtn,'indent'),null,
        action(findBtn,'findInNote'),null,action(undoBtn,'undo'),action(redoBtn,'redo')])
    })
    more.classList.add('ve-more-trigger')
    for(const trigger of [insertButton,more]){
      trigger.setAttribute('aria-haspopup','menu');trigger.setAttribute('aria-expanded','false')
      trigger.onkeydown=e=>{if(e.key==='ArrowDown'){e.preventDefault();trigger.click()}}
    }
    toolbar.append(insertButton,divider(),kind,checklistBtn,boldBtn,italicBtn,colorBtn,linkBtn,secondary,more)
  }
  toolbar.addEventListener('mousedown',e=>{if(e.target.closest('button'))e.preventDefault()})
  function syncTools(){
    const b=body[active]
    if(!b)return
    const style=listStyleOf(b)
    kind.value=style || (textTypes.has(b.type)?b.type:'paragraph')
    for(const control of [kind,checklistBtn,boldBtn,italicBtn,colorBtn,linkBtn,outdentBtn,indentBtn])control.disabled=b.type==='code'
    if(folderBtn)folderBtn.disabled=b.type==='code'
    const pressed=isTaskStyle(style)
    checklistBtn.setAttribute('aria-pressed',String(pressed))
    checklistBtn.title=pressed?tr('Убрать чекбокс и оставить текст','Remove the checkbox and keep the text'):tr('Преобразовать текст в чек-лист','Turn paragraphs into a checklist')
    // May be called before toolbar insertion on initial render.
    for(const [btn,cmd] of [[boldBtn,'bold'],[italicBtn,'italic']])btn.setAttribute('aria-pressed',String(!!currentSelection()&&document.queryCommandState(cmd)))
  }
  const details=embed?null:noteDetails({root,note,notes,areas,current:()=>relations,update:(patch,point)=>{
    remember();relations={...relations,...patch};emit(point);details.sync()
  },openNote:onOpenNote && navigateTo,openTag:onOpenNote && tagNav.open})
  titleBox.onfocus=()=>textSelection.clear()
  titleBox.oninput=()=>{remember('title');title=titleBox.value;tagNav.syncTitle();emit()}
  titleBox.onkeydown=e=>{
    if(!e.isComposing&&e.key==='Enter'){e.preventDefault();focusBlock(0,0)}
  }
  titleBox.onpaste=e=>{
    e.preventDefault();const str=e.clipboardData.getData('text/plain').replace(/[\r\n]+/g,' ')
    document.execCommand('insertText',false,str)
  }
  function editorKeydown(e){
    if(e.target.closest('dialog'))return
    if(e.defaultPrevented||e.isComposing||e.keyCode===229)return
    const direction=historyDirection(e)
    const frame=e.target.closest('[data-note-embed]')
    if(frame && root.contains(frame)){
      if(direction && !e.target.closest('input,textarea,select,[contenteditable="true"]')){
        e.preventDefault();e.stopPropagation();history(direction==='redo')
      }
      else if(e.key==='Escape' && !e.defaultPrevented){
        e.preventDefault();e.stopPropagation()
        leaveInline()
        if(textTypes.has(body[active+1]?.type))focusBlock(active+1);else titleBox.focus({preventScroll:true})
      }
      return
    }
    if(e.key==='Escape'){e.preventDefault();e.stopPropagation();if(embed)embed.onExit();else goBack();return}
    if(direction){
      e.preventDefault();e.stopPropagation()
      history(direction==='redo')
    }
    if(!embed)keepTabInEditor(e,root)
  }
  root.addEventListener('keydown',editorKeydown)
  const stopTextMove=installTextMove({content,scroll:embed?null:scroll,getSelectionRange:selectedTextRange,
    copy:embed?null:range=>textCopy(selectedBlocks(body,range)),
    placeCaret:point=>focusBlock(point.index,point.offset),
    move(source,target){
      const result=moveTextRange(body,source,target)
      if(!result)return false
      remember();applyTextEdit(result,true);return true
    }
  })
  content.addEventListener('beforeinput',event=>{
    if(event.target.closest('.ve-content')!==content || !event.cancelable)return
    const range=multiTextRange()
    if(!range)return
    if(event.inputType==='insertText' || event.inputType==='insertReplacementText'){
      event.preventDefault();replaceSelectedRuns(range,[{text:event.data||''}])
    }else if(event.inputType.startsWith('delete')){
      event.preventDefault();replaceSelectedRuns(range,[])
    }else if(event.inputType==='insertParagraph' || event.inputType==='insertLineBreak'){
      event.preventDefault();replaceSelectedRuns(range,event.inputType==='insertLineBreak'?[{text:'\n'}]:[],event.inputType==='insertParagraph')
    }
  },true)
  content.addEventListener('compositionstart',event=>{
    const range=event.target.closest('.ve-content')===content && multiTextRange()
    if(range)replaceSelectedRuns(range,[])
  },true)
  content.addEventListener('cut',event=>{
    const range=event.target.closest('.ve-content')===content && multiTextRange()
    if(range && event.clipboardData){copyTextRange(event,range);replaceSelectedRuns(range,[])}
  })
  function textCopy(blocks){
    if(!blocks.length)return null
    return {text:blocks.map(blockText).join('\n'),blocks:blocks.map(b=>({type:'paragraph',runs:b.runs}))}
  }
  function mediaCopy(block){
    return {media:block.type==='image'?{type:'image',src:block.src,alt:block.alt}
      :{type:'attachment',name:block.name,data:block.data}}
  }
  function receiveDrop(payload,x,y,commit){
    const hit=document.elementFromPoint(x,y)
    if(finished || closePending || !scroll.contains(hit) || hit.closest('.ve-side,.ve-inline-board,.ve-credentials'))return
    const point=textPointAt(content,x,y)
    const mark=point ? {index:point.index,start:point.offset,end:point.offset}
      : {boundary:blockBoundaryAtY(content.children,y)}
    if(!commit){
      if(point)return point.rect
      const box=content.getBoundingClientRect()
      return {left:box.left,width:box.width,height:2,top:content.children[mark.boundary]?.getBoundingClientRect().top??box.bottom}
    }
    if(payload.media)replaceAtMark([payload.media],mark,true)
    else if(payload.text){
      const fragment=payload.blocks || payload.text.split(/\r\n?|\n/).map(text=>({type:'paragraph',runs:[{text}]}))
      if(point){
        const {index,offset}=point, at={index,offset}
        remember();applyTextEdit(replaceTextRange(body,{start:at,end:at},fragment))
      }else replaceAtMark(fragment,mark)
    }else return false
    return true
  }
  const dropZone=embed?content:scroll
  function outsideDropZone(e){
    return e.target.closest('.ve-side,.ve-agent-tasks,.ve-inline-board,.ve-credentials') ||
      (e.target.matches('input,textarea') && !e.dataTransfer.types.includes('Files'))
  }
  dropZone.ondragover=e=>{
    if(outsideDropZone(e))return
    e.preventDefault()
    e.dataTransfer.dropEffect=e.dataTransfer.types.includes('Files') || (!embed && e.dataTransfer.types.includes('text/plain'))?'copy':'none'
  }
  dropZone.ondrop=e=>{
    if(outsideDropZone(e))return
    e.preventDefault()
    if(!e.dataTransfer.files.length){
      if(!embed)receiveDrop({text:e.dataTransfer.getData('text/plain')},e.clientX,e.clientY,true)
      return
    }
    const point=e.target.closest('.ve-text') && textPointAt(content,e.clientX,e.clientY)
    const mark=point ? {index:point.index,start:point.offset,end:point.offset}
      : {boundary:blockBoundaryAtY(content.children,e.clientY)}
    insertImages(e.dataTransfer.files,mark,!embed)
  }
  if(embed){
    root.append(toolbar,content,message,filePicker)
    embed.host.append(root)
    removeFloatingTools=attachTextToolbar(root,toolbar,editorKeydown)
    sizeObserver.observe(content)
    function caretBounds(){
      const field=document.activeElement
      if(!content.contains(field))return null
      if(field.matches('.ve-code-source')){
        const mirror=field.closest('.ve-code').querySelector('.ve-code-mirror')
        const rect=rangeInText(mirror,field.selectionEnd).getBoundingClientRect()
        return rect.height ? rect : field.getBoundingClientRect()
      }
      const selection=getSelection()
      if(!field.matches('.ve-text') || !selection?.isCollapsed || !field.contains(selection.focusNode))return null
      const rect=selection.getRangeAt(0).getBoundingClientRect()
      if(rect.height)return rect
      const row=field.getBoundingClientRect()
      return new DOMRect(row.left,row.top,0,row.height)
    }
    content.addEventListener('keyup',event=>{
      if (['ArrowUp','ArrowDown','ArrowLeft','ArrowRight','Home','End','PageUp','PageDown'].includes(event.key))embed.onCaretMove?.()
    })
    root.addEventListener('focusin',()=>document.addEventListener('selectionchange',syncTools))
    let caretOnExit
    root.addEventListener('focusout',event=>{
      if(!root.contains(event.relatedTarget)){
        const mark=currentSelection()
        caretOnExit=mark && {...mark,block:body[mark.index]}
        lastKey=''
        document.removeEventListener('selectionchange',syncTools)
      }
    })
    content.addEventListener('pointerdown',event=>{
      if(event.target===content && !event.defaultPrevented){
        event.preventDefault()
        focusBlock(body.length-1,blockText(body[body.length-1]).length)
      }
    })
    render()
    function resumeEditing(){
      const index=caretOnExit?body.indexOf(caretOnExit.block):-1
      if(index>=0)focusBlock(index,caretOnExit.start,caretOnExit.end)
      else focusBlock(active,blockText(body[active]).length)
    }
    return {focus:resumeEditing,captureView,restoreView,focusEnd:()=>focusBlock(body.length-1,blockText(body.at(-1)).length),flush,prepareClose:flush,destroy,overflowHeight,caretBounds,findSelection,
      refreshHistory:refreshEmbeddedHistory,revealSearchMatch:(target,options)=>searchReveal.reveal(target,options),clearSearchMatch:()=>searchReveal.clear(),
      update(next){
        if(next?.length && body!==next){
          const focused=content.contains(document.activeElement), mark=focused && currentSelection()
          body=next;lastKey='';active=Math.min(active,body.length-1)
          render()
          if(focused)focusBlock(active,mark?.start||0,mark?.end||0)
        }
        refreshEmbeddedHistory()
      }}
  }
  head.append(button(backLabel,'back',goBack,true),el('span','ve-head-divider'),titleBox,saveIndicator ?? el('span','ve-spacer'),message,count)
  if(onSearch)head.append(noteSearchButton(onSearch))
  if(agentButton)head.append(agentButton)
  if(manageProtection){privacyControl=notePrivacyButton(changeNoteProtection,isProtected,openPrivacyMenu);head.append(privacyControl)}
  head.append(details.toggle)
  const tasks=mountAgentTaskList(note.id,notes,{...agentTaskActions,openNote:navigateTo})
  main.append(tasks.element,content)
  blockMove=mountBlockMove(main,content,scroll,(from,to)=>{
    if(finished || closePending || from<0 || to<0 || to>=body.length || from===to)return
    activeInline?.flush()
    remember()
    applyBody(moveListItem(body,from,to),to)
    return true
  },(event,index)=>{
    const block=body[index]
    if(block?.type==='image' || block?.type==='attachment')offerTabCopy(content,event,()=>mediaCopy(block))
    else if(textTypes.has(block?.type))offerTabCopy(content,event,()=>textCopy([block]))
  })
  layout.append(main,details.panel);scroll.append(layout);root.append(head,toolbar,scroll,filePicker)
  blockInsert=mountBlockInsert(main,content,(anchor,index)=>openInsertMenu(anchor,{boundary:index}))
  document.body.append(root);document.addEventListener('selectionchange',syncTools)
  let paintedMatches,paintedPage,clearInlineFind
  localFind=mountNoteFind(root,{
    records:()=>[{id:'title',text:title},...documentFindRecords(body)],
    selection:findSelection,
    paint(matches,activeIndex,{reveal=true}={}){
      clearInlineFind?.();clearInlineFind=null
      // Native ranges paint behind editable text and syntax tokens without touching saved markup.
      // Navigation/counts/replacements use all matches. Keep only the current page
      // of passive native ranges when a large code block contains a common term.
      const pageSize=2000,page=Math.floor(Math.max(0,activeIndex)/pageSize)
      if(paintedMatches!==matches || paintedPage!==page){
        paintedMatches=matches;paintedPage=page
        const registry=globalThis.CSS?.highlights
        const titleInk=titleBox.parentElement?.querySelector('.ve-tag-ink')
        const painted=matches.slice(page*pageSize,(page+1)*pageSize)
        titleInk?.parentElement.classList.toggle('ve-find-title',painted.some(hit=>hit.id==='title'))
        if(registry && globalThis.Highlight){
          const highlight=new Highlight()
          let previousId,cursor
          for(const {id,from,to} of painted){
            if(id!==previousId){
              previousId=id
              const row=blockRefs[Number(id)]
              const node=id==='title'?titleInk:body[id]?.type==='code'?row?.querySelector('.ve-code-mirror'):row
              cursor=node && textRangeCursor(node)
            }
            if(cursor && to>from)highlight.add(cursor(from,to))
          }
          if(highlight.size)registry.set('videron-find-match',highlight)
          else registry.delete('videron-find-match')
        }
      }
      const match=matches[activeIndex]
      if(!match){searchReveal.clear();return}
      const targetInline=inlineFindTarget(match.id)
      if(targetInline){
        searchReveal.clear()
        const view=inlineRows.get(blockRefs[targetInline.index])
        if(!view)return
        if(reveal){details.uncoverNote();view.row.scrollIntoView({block:'nearest'})}
        view.mount()
        if(view.paintFind){
          view.paintFind([{...match,id:targetInline.id}],0,reveal)
          clearInlineFind=()=>view.paintFind([],-1,false)
        }else{
          const [id,,address]=JSON.parse(targetInline.id)
          const cell=reveal?view.revealTableCell(id,address,true):
            view.row.querySelector('[data-table-id="'+CSS.escape(id)+'"] [data-vt-addr="'+CSS.escape(address)+'"]')
          if(cell){
            if(reveal)cell.scrollIntoView({block:'nearest',inline:'nearest'})
            cell.classList.add('vb-find-active')
            clearInlineFind=()=>cell.classList.remove('vb-find-active')
          }
        }
        return
      }
      const target=match.id==='title'?{kind:'title',start:match.from,end:match.to}
        : {kind:'body',ranges:[{index:Number(match.id),start:match.from,end:match.to}]}
      if(reveal && target.kind==='body')details.uncoverNote()
      searchReveal.reveal(target,{persistent:true,scrollTo:reveal})
    },
    replace(edits){
      if(!edits.length || finished)return
      remember()
      const titleChanges=edits.filter(edit=>edit.id==='title')
      if(titleChanges.length){
        title=replaceNoteString(title,titleChanges)
        titleBox.value=title;tagNav.syncTitle()
      }
      const bodyChanges=edits.filter(edit=>edit.id!=='title')
      if(bodyChanges.length){
        const next=replaceFindDocument(body,bodyChanges)
        // Keep mounted boards and workbook identities. Undo can then restore
        // the old cells while retaining the viewport and peer formula links.
        next.forEach((block,index)=>{
          if(block!==body[index] && inlineIds.has(body[index]))inlineIds.set(block,inlineIds.get(body[index]))
        })
        body=next;render()
      }
      emit()
    },
    focus(match){
      if(!match){focus();return}
      if(match.id==='title'){titleBox.focus({preventScroll:true});titleBox.setSelectionRange(match.from,match.to)}
      else focusBlock(inlineFindTarget(match.id)?.index??Number(match.id),match.from,match.to)
    },
  })
  render();details.sync();indicators(meta())
  const focus=()=>{
    if(!title||body[0]?.type==='drawing'){titleBox.focus();if(!title)titleBox.select()}
    else focusBlock(0,0,0,false)
  }
  focus()
  function revealSearchMatch(target){
    if(target && Number.isInteger(target.index)){
      details.uncoverNote()
      const view=inlineRows.get(blockRefs[target.index])
      if(!view)return
      view.mount()
      activateInline(view)
      if(target.kind!=='tableCell'){
        view.row.scrollIntoView({block:'nearest'})
        view.revealTextBlock?.(target.id,target.match ?? target)
        return
      }
      const cell=view.revealTableCell(target.id,target.address)
      if(cell){
        const bounds=scroll.getBoundingClientRect(), box=cell.getBoundingClientRect()
        if(box.top<bounds.top+32 || box.bottom>bounds.bottom-16)
          scroll.scrollTop+=(box.top+box.bottom-bounds.top-bounds.bottom)/2
      }
      return
    }
    if(target?.kind==='body')details.uncoverNote()
    searchReveal.reveal(target)
  }
  return {element:root,close,focus,captureView,restoreView,receiveDrop,commitDraft:()=>flush(false),prepareClose,clearHistory,refreshDetails:details?.refresh,refreshAgentTasks:tasks.refresh,revealSearchMatch}
}
