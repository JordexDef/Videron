import { tr, getLanguage } from './i18n.js'
import { descendantAreaIds } from './areas.js'
import { createSearchFilters, searchNoteTypeLabel } from './search-filters.js'
import { tagRanges } from './note-tags.js'
import { isPinned } from './area-grid.js'
import { isProtectedNote } from './note-vault.js'

import { icon } from './art.js'
import { appearanceOf, iconSvg } from './icons/node-art.js'
import { findNotes, findOccurrencePage, searchPreview, searchWorkerSource } from './search-worker.js'
import { mountSearchOccurrences } from './search-occurrences.js'
import { blockText, searchTarget } from './search-location.js'
import { isQuickEntryTime } from './quick-note.js'
import { watchMapMatches } from './map-search-watch.js'
import { primaryCommand, shortcutAria, shortcutLabel } from './shortcuts.js'

function el(tag, className, text) {
  const node=document.createElement(tag)
  if (className) node.className=className
  if (text !== undefined) node.textContent=text
  return node
}
function highlight(node, value, start, length) {
  if (!length || start >= value.length) { node.textContent=value; return }
  node.classList.add('vs-hit')
  if(start){
    const before=el('span','vs-before')
    before.append(el('bdi','',value.slice(0,start)));node.append(before)
  }
  node.append(el('mark','',value.slice(start,start+length)),el('span','vs-after',value.slice(start+length)))
}
function searchEntry(note) {
  const type=['canvas','data','quick'].includes(note.type)?note.type:'text'
  return {id:note.id,title:note.title||tr('Без названия','Untitled'),plain:(note.type==='data'?note.dataText:note.plain)||'',
    tags:(note.tags||[]).map(t=>'#'+t).join(' '),type,areaId:note.areaId??null,pinned:isPinned(note),modified:note.modified||0}
}
function tagPosition(entry, tagMatch) {
  if (!tagMatch) return null
  const [offset,length]=tagMatch
  const start=entry.tags.lastIndexOf('#',offset), space=entry.tags.indexOf(' ',offset)
  const end=space<0?entry.tags.length:space
  if(start<0 || offset+length>end)return null
  const tag=entry.tags.slice(start+1,end).toLowerCase()
  // Data notes index title tags only. Never scan an entire CSV to locate a title tag.
  const fields=entry.type==='data'?['title']:['title','body']
  for(const field of fields){
    const text=field==='title'?entry.title:entry.plain
    const hit=tagRanges(text).find(hit=>hit.tag===tag)
    if(hit)return {field,start:hit.start,end:hit.end}
  }
  return null
}
function resultPreview(note, entry, match) {
  if (note.type === 'quick' && match.position?.field === 'body') {
    const ranges = searchTarget(note,match.position)?.ranges
    // Keep multi-entry regex hits in their original context.
    if (ranges?.length === 1) {
      const {index,start,end} = ranges[0], block = note.body?.[index]
      if (block && end-start === match.position.end-match.position.start) {
        const preview = searchPreview({plain:blockText(block)}, {position:{field:'body',start,end}})
        return {...preview, created:block.created}
      }
    }
  }
  return searchPreview(entry,match)
}
export function watchSearchMap(options) {
  const watch=watchMapMatches({...options,project:searchEntry})
  watch.target=note=>{
    const hit=watch.matches.get(note.id)
    if(!hit || isProtectedNote(note) || (note.modified||0)!==hit.modified)return null
    return searchTarget(note,hit.preferred ?? hit.position ?? (hit.tag && tagPosition(searchEntry(note),hit.tag)))
  }
  return watch
}
export function openSearch({notes, areas=[], spaceName, onOpen, onShowOnMap, onReveal, inFolder, onCreate, defaultArea=null, initialQuery='', initialState={}, onDismiss, onClose, signal}) {
  if(signal?.aborted)return
  const previous=document.activeElement
  const selection=previous?.isContentEditable?window.getSelection():null
  const caret=selection?.rangeCount?selection.getRangeAt(0).cloneRange():null
  const shade=el('div','shade vs-shade'), panel=el('section','dialog wide vs-panel')
  panel.setAttribute('role','dialog');panel.setAttribute('aria-modal','true');panel.setAttribute('aria-label',tr('Поиск по заметкам','Search notes'))
  const heading=el('div','dialog-title')
  const escape=el('button','vs-escape','Esc')
  escape.type='button';escape.title=tr('Закрыть поиск','Close search');escape.setAttribute('aria-label',tr('Закрыть поиск','Close search'))
  heading.append(el('h2','',tr('Поиск по заметкам','Search notes')))
  if(spaceName){
    const scope=el('span','vs-space-name',spaceName)
    scope.title=spaceName;heading.append(scope)
  }
  heading.append(escape)
  const queryRow=el('div','vs-query'),query=el('input','query')
  queryRow.innerHTML=icon('search');queryRow.append(query)
  query.type='text';query.autocomplete='off';query.spellcheck=false;query.placeholder=tr('Название, текст или #тег','Title, text, or #tag')
  query.value=initialState.query??initialQuery;query.setAttribute('aria-label',tr('Поисковый запрос','Search query'))
  query.setAttribute('role','combobox');query.setAttribute('aria-controls','vs-search-results')
  query.setAttribute('aria-autocomplete','list');query.setAttribute('aria-expanded','true')
  const filters=createSearchFilters(areas,initialState,()=>schedule(0),()=>query.focus({preventScroll:true}))
  const {flags,area,field,type}=filters
  queryRow.append(filters.toggleButton)
  let restore
  const summaryRow=el('div','vs-summary'), status=el('div','vs-status'), results=el('div','results vs-results')
  const summaryText=el('div','vs-summary-text'), recovery=el('button','vs-recovery')
  recovery.type='button';recovery.hidden=true
  status.id='vs-search-status'
  recovery.onclick=()=>{
    if(recovery.hidden)return
    query.focus({preventScroll:true})
    if(recovery.dataset.action==='area')filters.clearArea()
    else filters.useLiteral()
  }
  const mapAction=el('button','button secondary vs-map-action')
  mapAction.type='button';mapAction.disabled=true
  mapAction.innerHTML=icon('map')
  mapAction.append(document.createTextNode(tr('Подсветить на карте','Highlight on map')))
  const chord=el('kbd','',shortcutLabel('Ctrl+Enter'))
  chord.setAttribute('aria-hidden','true');mapAction.append(chord)
  mapAction.title=tr('Подсветить найденные заметки на карте','Highlight matching notes on the map')+' ('+chord.textContent+')'
  mapAction.setAttribute('aria-keyshortcuts',shortcutAria('Control+Enter'))
  summaryText.append(status,recovery);summaryRow.append(summaryText)
  if(onShowOnMap)summaryRow.append(mapAction)
  const create=el('button','button secondary vs-create'),createLabel=el('span'),destination=el('small')
  create.type='button';create.hidden=true
  create.innerHTML=icon('plus')
  const details=el('span','vs-create-details')
  details.append(createLabel,destination)
  create.append(details)
  const announcement=el('div','vs-announcement')
  announcement.setAttribute('role','status')
  status.setAttribute('aria-hidden','true')
  results.id='vs-search-results';results.setAttribute('role','listbox')
  results.setAttribute('aria-label',tr('Результаты поиска','Search results'))
  const rows=el('div','vs-rows')
  rows.setAttribute('role','presentation');results.append(rows)
  panel.append(heading,queryRow,filters.element,summaryRow,create,results,announcement);shade.append(panel);document.body.append(shade)
  const background=document.querySelector('.vd-editor')||document.getElementById('shell')
  const wasInert=background?.inert
  if(background)background.inert=true
  let source=[]
  const byId=new Map()
  let noteCount=notes.length
  // Only the searchable projection goes to the worker. Keep editor records and attachments here.
  for(const note of notes){
    if(isProtectedNote(note))continue
    const entry=searchEntry(note)
    source.push(entry);byId.set(note.id,{note,entry})
  }
  const rowHeight=74, mounted=new Map()
  const entryDate = new Intl.DateTimeFormat(getLanguage(),{dateStyle:'medium',timeStyle:'short'})
  rows.style.setProperty('--vs-row-height',rowHeight+'px')
  let worker, blobURL, timer, limitTimer, busy=false, closed=false, serial=0, displayed=-1, list=[], active=-1
  let pendingTimer, announcementTimer, fallbackTimer, occurrenceTimer, occurrenceOptions, occurrenceToken
  const occurrences=mountSearchOccurrences({results,requestPage,
    queryKey:()=>JSON.stringify([occurrenceOptions.query,occurrenceOptions.regex,occurrenceOptions.exactCase,occurrenceOptions.field]),
    redraw:()=>redrawAt(active),openCurrent:()=>{if(list[active])open(list[active])}})
  const selectedMatch=occurrences.selectedMatch
  function requestPage(id,cursor,token){
    occurrenceToken=token
    clearTimeout(occurrenceTimer);occurrenceTimer=null
    const options=occurrenceOptions
    if(worker){
      worker.postMessage({occurrences:{id,cursor,options,token}})
      if(options.regex)occurrenceTimer=setTimeout(()=>{
        stopWorker()
        occurrences.receive({token,positions:[]})
      },1200)
    }else{
      // Regex always runs with a worker time limit. The bounded literal fallback
      // is also used if the desktop WebView cannot start a worker.
      queueMicrotask(()=>{
        if(closed || occurrenceToken!==token || displayed!==serial)return
        const page=options.regex?{positions:[]}:findOccurrencePage(byId.get(id)?.entry,options,cursor)
        occurrences.receive({token,...page})
      })
    }
  }
  let useModule=false, unavailable=false, pendingAction=null
  function stopWorker(){
    clearTimeout(occurrenceTimer);occurrenceTimer=null
    worker?.terminate();worker=null;busy=false
    if(blobURL){URL.revokeObjectURL(blobURL);blobURL=null}
    clearTimeout(limitTimer);limitTimer=null
  }
  function interrupt(){close(false)}
  function close(restoreFocus=true){
    if(closed)return
    closed=true;clearTimeout(timer);clearTimeout(pendingTimer);clearTimeout(announcementTimer);clearTimeout(fallbackTimer)
    stopWorker();resize.disconnect();shade.remove()
    signal?.removeEventListener('abort',interrupt)
    source.length=0;byId.clear();list=[];mounted.clear();query.value='';rows.replaceChildren()
    if(background)background.inert=wasInert
    onClose?.()
    if(!restoreFocus)return
    previous?.focus?.({preventScroll:true})
    if(caret&&previous?.contains(caret.commonAncestorContainer)){
      selection.removeAllRanges();selection.addRange(caret)
    }
  }
  function dismiss(){if(!closed){close();onDismiss?.()}}
  function state(id=list[active]?.id){return {query:query.value,...filters.state(),activeId:id,occurrence:occurrences.saved(id)}}
  // Keep the input (including the platform IME and caret), options and dismiss target mounted during a merge.
  dismiss.refresh=(workspace,delta)=>{
    if(closed)return
    const changed=key=>!delta || Object.hasOwn(delta.lists||{},key) || Object.hasOwn(delta.set||{},key) || delta.unset?.includes(key)
    const notesChanged=changed('notes'),areasChanged=changed('areas')
    if(!notesChanged && !areasChanged)return
    if(areasChanged){areas=workspace.areas;filters.updateAreas(areas)}
    const upsert=[],remove=[]
    let order,emptyChanged=false
    if(notesChanged){
      notes=workspace.notes
      emptyChanged=!!noteCount!==!!notes.length
      noteCount=notes.length
      const patch=delta?.lists?.notes
      const available=patch?null:new Set(notes.map(n=>n.id))
      const removed=patch?(patch.remove||[]):[...byId.keys()].filter(id=>!available.has(id))
      for(const id of removed)if(byId.delete(id))remove.push(id)
      for(const note of patch?(patch.upsert||[]):notes){
        if(isProtectedNote(note)){
          if(byId.delete(note.id))remove.push(note.id)
          continue
        }
        const entry=searchEntry(note),old=byId.get(note.id)?.entry
        byId.set(note.id,{note,entry})
        if(!old || Object.keys(entry).some(key=>entry[key]!==old[key]))upsert.push(entry)
      }
      if(upsert.length || remove.length || !patch || patch.order){
        const next=notes.map(note=>byId.get(note.id)?.entry).filter(Boolean)
        if(next.length!==source.length || next.some((entry,i)=>entry.id!==source[i].id))order=next.map(entry=>entry.id)
        source=next
      }
    }
    if(!areasChanged && !emptyChanged && !upsert.length && !remove.length && !order)return
    // Preserve the visible rows even when the keyboard selection has scrolled
    // out of view. Never reuse offsets from an edited or newly protected note.
    const top=results.scrollTop,first=Math.floor(top/rowHeight)
    const saved=list.length?{activeId:list[active]?.id,occurrence:occurrences.saved(list[active]?.id),
      top,anchor:list[first]?.id,reveal:active>=first && active*rowHeight<top+results.clientHeight}:restore
    if(saved?.occurrence && (remove.includes(saved.activeId) || upsert.some(entry=>entry.id===saved.activeId)))
      saved.occurrence=null
    if(results.contains(document.activeElement)||occurrences.bar.contains(document.activeElement))query.focus({preventScroll:true})
    // A removed or newly sealed hit must vanish even if the next search takes a while.
    rows.replaceChildren();mounted.clear();schedule(0,saved)
    if(worker && (upsert.length || remove.length || order)){
      try {worker.postMessage({upsert,remove,order})}
      catch {stopWorker()} // The scheduled query will create a worker from the current projection.
    }
  }
  function open(result){
    if(closed || results.inert)return
    result=selectedMatch(result)
    const id=result.id,note=byId.get(id)?.note
    if(!note || isProtectedNote(note))return
    const saved=state(id)
    const target=(note.modified||0)===result.modified?searchTarget(note,result.position||tagPosition(byId.get(id).entry,result.tag)):null
    close();onOpen?.(id,saved,target)
  }
  function offerCreation(){
    const title=query.value.trim()
    // A missing tag, regular expression or body match isn't a suggested note title.
    if(!onCreate || !title || title.startsWith('#') || flags.regex || flags.pinned ||
       (type.value && type.value!=='text') || (field.value && field.value!=='title'))return
    const areaId=area.value==='_none'?null:area.value || defaultArea
    const place=areaId?filters.areaLabels.get(areaId):tr('Основная карта','Main map')
    if(!place)return
    createLabel.textContent=tr('Создать «{name}»','Create “{name}”',{name:title})
    destination.textContent=place
    create.title=createLabel.textContent+' · '+place
    create.hidden=false
    create.onclick=()=>{
      if(closed || create.hidden || displayed!==serial || list.length)return
      close();onCreate(title,areaId)
    }
  }
  mapAction.onclick=()=>{
    if(closed || mapAction.disabled || displayed!==serial)return
    const hits=[]
    for(const result of list){
      const {id,modified,position,tag}=result
      const note=byId.get(id)?.note
      if(note && !isProtectedNote(note)){
        const preferred=selectedMatch(result).position
        hits.push({id,modified,position,tag,preferred:preferred!==position?preferred:null})
      }
    }
    if(!hits.length)return
    const saved=state()
    close();onShowOnMap(hits,saved)
  }
  function createRow(i){
    const m=selectedMatch(list[i]), {entry,note}=byId.get(m.id), preview=resultPreview(note,entry,m)
    const row=el('button','result');row.type='button';row.tabIndex=-1
    row.id='vs-result-'+i;row.style.top=i*rowHeight+'px'
    row.setAttribute('role','option');row.setAttribute('aria-selected','false')
    row.setAttribute('aria-posinset',i+1);row.setAttribute('aria-setsize',list.length)
    const symbol=el('span','vs-note-symbol')
    symbol.setAttribute('aria-hidden','true')
    const customIcon=iconSvg(appearanceOf(note).icon)
    if(customIcon)symbol.append(customIcon)
    else symbol.innerHTML=icon(({canvas:'newCanvas',data:'newData',quick:'newQuick'})[note.type] || 'newTextNote')
    row.append(symbol)
    const summary=el('span','note-summary'),title=el('strong'),excerpt=el('small')
    highlight(title,entry.title,...(m.title||[0,0]))
    highlight(excerpt,preview.snippet,preview.start,preview.length)
    const header=el('span','vs-result-heading')
    header.append(title)
    if(entry.pinned){
      const pin=el('span','vs-note-pin')
      pin.innerHTML=icon('pin');pin.title=tr('Закреплена','Pinned')
      pin.setAttribute('role','img');pin.setAttribute('aria-label',pin.title);header.append(pin)
    }
    summary.append(header)
    if(preview.snippet){excerpt.title=preview.snippet;summary.append(excerpt)}
    const meta=el('span','vs-result-meta')
    let kind=searchNoteTypeLabel(note.type)
    if(note.type==='data' && note.dataLanguage && note.dataLanguage!=='text')
      kind+=' · '+note.dataLanguage.toUpperCase()
    meta.append(el('span','vs-result-type',kind))
    const path=filters.areaLabels.get(entry.areaId)
    if(path){
      const place=el('span','vs-location')
      place.title=path;place.append(el('bdi','',path));meta.append(place)
    }
    if(isQuickEntryTime(preview.created)){
      const time=el('time','',entryDate.format(preview.created))
      time.dateTime=new Date(preview.created).toISOString();time.title=time.textContent
      meta.append(time)
    }
    summary.append(meta)
    row.append(summary);row.onclick=()=>open(list[i]);row.onfocus=()=>mark(i)
    return row
  }
  function redrawAt(i){
    const row=mounted.get(i)
    if(row && list[i]){
      row.replaceChildren(...createRow(i).childNodes)
      const count=rowContainer(row).querySelector('.vs-hit-count')
      if(count)count.textContent=occurrences.quantity(list[i].id)
    }
  }
  function rowContainer(row){return row.parentElement?.classList.contains('vs-hit-row')?row.parentElement:row}
  function wrapRow(i,row){
    if(!list[i].multiple && !onReveal)return row
    const shell=el('div','vs-hit-row')
    shell.setAttribute('role','presentation');shell.style.top=row.style.top
    shell.append(row)
    if(onReveal){
      const {id}=list[i], {entry}=byId.get(id)
      const folder=inFolder?.(entry.areaId)
      const locate=el('button','vs-locate')
      locate.type='button';locate.tabIndex=i===active?0:-1
      locate.title=folder?tr('Показать в папке','Show in folder'):tr('Показать на карте','Show on map')
      locate.setAttribute('aria-label',locate.title+' · '+entry.title)
      locate.innerHTML=icon(folder?'folder':'map')
      locate.onfocus=()=>mark(i)
      locate.onclick=()=>{
        if(closed || results.inert || displayed!==serial || !byId.has(id))return
        close();onReveal(id)
      }
      shell.append(locate)
    }
    if(!list[i].multiple)return shell
    const browse=el('button','vs-browse-hits')
    browse.type='button';browse.tabIndex=-1
    browse.title=tr('Совпадения в «{title}»','Matches in “{title}”',{title:byId.get(list[i].id).entry.title})
    browse.setAttribute('aria-label',browse.title)
    browse.append(el('span','vs-hit-count',occurrences.quantity(list[i].id)))
    browse.insertAdjacentHTML('beforeend',icon('chevron'))
    browse.onclick=()=>{mark(i,true);occurrences.browse();query.focus({preventScroll:true})}
    shell.append(browse)
    return shell
  }
  function paint(){
    if(closed || results.inert)return
    const first=Math.max(0,Math.floor(results.scrollTop/rowHeight)-3)
    const end=Math.min(list.length,Math.ceil((results.scrollTop+results.clientHeight)/rowHeight)+3)
    for(const [i,row] of mounted)if(i!==active && (i<first || i>=end)){rowContainer(row).remove();mounted.delete(i)}
    // Keep the active option mounted for the keyboard and the combobox, even during mouse scrolling.
    const indices=[]
    if(active>=0 && active<first)indices.push(active)
    for(let i=first;i<end;i++)indices.push(i)
    if(active>=end && active>=0)indices.push(active)
    let next=null
    for(let j=indices.length-1;j>=0;j--){
      const i=indices[j]
      if(!mounted.has(i)){
        const row=createRow(i);rows.insertBefore(wrapRow(i,row),next);mounted.set(i,row)
      }
      next=rowContainer(mounted.get(i))
    }
  }
  const resize=new ResizeObserver(paint);resize.observe(results)
  results.addEventListener('scroll',paint,{passive:true})
  function mark(index,reveal=false,savedOccurrence){
    const oldIndex=active
    const previous=mounted.get(active)
    if(previous){
      previous.classList.remove('vs-active');previous.tabIndex=-1;previous.setAttribute('aria-selected','false')
      const locate=rowContainer(previous).querySelector('.vs-locate')
      if(locate)locate.tabIndex=-1
    }
    active=index
    occurrences.select(list[index],savedOccurrence)
    if(oldIndex!==index)redrawAt(oldIndex)
    if(reveal && index>=0){
      const top=index*rowHeight,bottom=top+rowHeight
      if(top<results.scrollTop)results.scrollTop=top
      else if(bottom>results.scrollTop+results.clientHeight)results.scrollTop=bottom-results.clientHeight
    }
    paint()
    const current=mounted.get(index)
    if(current){
      current.classList.add('vs-active');current.tabIndex=0;current.setAttribute('aria-selected','true')
      const locate=rowContainer(current).querySelector('.vs-locate')
      if(locate)locate.tabIndex=0
      query.setAttribute('aria-activedescendant',current.id)
    }else query.removeAttribute('aria-activedescendant')
  }
  function showStatus(message,state){
    status.dataset.state=state
    if(status.textContent!==message)status.textContent=message
    clearTimeout(announcementTimer)
    // Wait for typing to pause before announcing the current status.
    announcementTimer=setTimeout(()=>{
      if(announcement.textContent!==message)announcement.textContent=message
    },400)
  }
  function offerRecovery(action,label){
    recovery.dataset.action=action;recovery.textContent=label;recovery.hidden=false
  }
  function display(response){
    clearTimeout(pendingTimer)
    displayed=serial
    const action=document.activeElement===query && pendingAction
    pendingAction=null
    const saved=restore
    restore=null
    list=response.matches||[];active=-1;mounted.clear();rows.replaceChildren()
    mapAction.disabled=!list.length || !(query.value || filters.restrictsNotes)
    query.removeAttribute('aria-activedescendant');rows.style.height=list.length*rowHeight+'px'
    results.inert=false;results.removeAttribute('aria-busy')
    if(filters.missingArea){
      showStatus(filters.missingArea,'unavailable')
      offerRecovery('area',tr('Искать во всём пространстве','Search entire space'))
      return
    }
    if(response.regexError || response.error){
      const error=response.error || (response.regexError==='syntax'
        ? tr('Некорректное регулярное выражение. Проверьте синтаксис шаблона.','Invalid regular expression. Check the pattern syntax.')
        : tr('Слишком сложное регулярное выражение. Упростите шаблон.','The regular expression is too complex. Simplify the pattern.'))
      if(response.regexError)query.setAttribute('aria-invalid','true')
      query.setAttribute('aria-describedby',status.id)
      if(flags.regex)offerRecovery('literal',tr('Искать как текст','Search as text'))
      showStatus(error,'error');return
    }
    let summary
    if(list.length)summary=(!query.value && !filters.restrictsNotes ? tr('Недавно изменённые · ','Recently edited · ') : tr('Найдено заметок · ','Notes found · '))+list.length.toLocaleString(getLanguage())
    else if(source.length && filters.active){
      summary=tr('С этими фильтрами совпадений нет','No matches with these filters')
    }
    else if(source.length)summary=tr('Совпадений нет','No matches')
    else if(noteCount)summary=tr('Заметки с отдельным паролем скрыты из общего поиска.','Notes with their own password are excluded from workspace search.')
    else summary=tr('В этом пространстве пока нет заметок','This workspace has no notes yet')
    showStatus(summary,'ready')
    if(!list.length)offerCreation()
    if(list.length){
      const index=saved?.activeId?list.findIndex(match=>match.id===saved.activeId):-1
      const anchor=saved?.anchor?list.findIndex(match=>match.id===saved.anchor):-1
      results.scrollTop=anchor>=0?anchor*rowHeight+saved.top%rowHeight:Math.max(0,index)*rowHeight
      mark(index>=0?index:Math.max(0,anchor),anchor<0 || saved.reveal,saved?.occurrence)
      if(action==='open'){open(list[active]);return}
      if(action==='map')mapAction.click()
    }
  }
  function lookup(){
    if(closed || displayed===serial)return
    if(filters.missingArea){display({});return}
    const opts={...flags,query:query.value,field:field.value,type:type.value,area:area.value,deferSnippets:true,includeOccurrences:true}
    occurrenceOptions=opts
    if(opts.area && opts.area!=='_none')opts.areaIds=[...descendantAreaIds(areas,opts.area)]
    // Opening the dialog only needs recency and filters. Transfer bodies on the first nonempty query.
    if(!opts.query){display(findNotes(source,opts));return}
    if(busy)return
    const token=serial
    if(unavailable){
      if(opts.regex && opts.query) display({error:tr('Не удалось запустить обработчик регулярных выражений в этом окне.','Could not start the regular expression worker in this window.')})
      else {
        const matches=[]
        let i=0
        function scan(){
          if(closed || token!==serial)return
          const until=performance.now()+6
          do {
            const next=Math.min(source.length,i+32)
            matches.push(...findNotes(source.slice(i,next),opts).matches)
            i=next
          }while(i<source.length && performance.now()<until)
          if(i<source.length)fallbackTimer=setTimeout(scan,0)
          else display({matches:matches.sort((a,b)=>b.rank-a.rank || b.modified-a.modified)})
        }
        scan()
      }
      return
    }
    try {
      if(!worker){
        if(useModule)worker=new Worker(new URL('./search-worker.js',import.meta.url),{type:'module'})
        else{
          blobURL=URL.createObjectURL(new Blob([searchWorkerSource()],{type:'text/javascript'}))
          worker=new Worker(blobURL)
        }
        worker.postMessage({notes:source})
      }
      const currentWorker=worker
      worker.onerror=e=>{
        e.preventDefault()
        if(closed||worker!==currentWorker)return
        if(!busy && displayed===serial)occurrences.receive({token:occurrenceToken,positions:[]})
        stopWorker()
        if(useModule)unavailable=true
        else useModule=true
        if(timer==null)lookup()
      }
      worker.onmessage=e=>{
        if(closed||worker!==currentWorker)return
        if(e.data.occurrences){
          if(e.data.occurrences.token===occurrenceToken){
            clearTimeout(occurrenceTimer);occurrenceTimer=null
            occurrences.receive(e.data.occurrences)
          }
          return
        }
        clearTimeout(limitTimer);limitTimer=null;busy=false
        if(token===serial)display(e.data)
        else if(timer==null)lookup()
      }
      busy=true
      worker.postMessage({options:opts})
      if(opts.regex && opts.query){
        limitTimer=setTimeout(()=>{
          stopWorker()
          if(!closed&&token===serial)display({error:tr('Поиск превысил лимит времени. Уточните выражение или сузьте область поиска.','Search timed out. Refine the expression or narrow the search area.')})
        },1200)
      }
    }catch{
      stopWorker()
      if(useModule)unavailable=true
      else useModule=true
      lookup()
    }
  }
  function schedule(delay,saved){
    restore=saved
    clearTimeout(timer);clearTimeout(fallbackTimer);serial++;pendingAction=null
    mapAction.disabled=true
    if(document.activeElement===recovery || document.activeElement===create)query.focus({preventScroll:true})
    create.hidden=true;create.onclick=null
    recovery.hidden=true;query.removeAttribute('aria-invalid');query.removeAttribute('aria-describedby')
    // Reuse the worker's copy of the workspace for ordinary queries. A regex
    // can run indefinitely, so still interrupt it immediately when superseded.
    if(limitTimer!=null || occurrenceTimer!=null)stopWorker()
    results.inert=true;results.setAttribute('aria-busy','true')
    list=[];mark(-1)
    clearTimeout(pendingTimer);clearTimeout(announcementTimer)
    pendingTimer=setTimeout(()=>{
      const message=rows.childElementCount
        ? tr('Идёт поиск · показаны предыдущие результаты','Searching · showing previous results')
        : tr('Поиск…','Searching…')
      showStatus(message,'pending')
    },250)
    timer=setTimeout(()=>{timer=null;lookup()},delay)
  }
  query.oninput=()=>schedule(50);query.onblur=()=>{pendingAction=null}
  escape.onclick=dismiss
  shade.onpointerdown=e=>{if(e.target===shade)dismiss()}
  shade.onkeydown=e=>{
    if(e.defaultPrevented||e.isComposing||e.keyCode===229||(e.shiftKey&&e.key!=='Tab'))return
    if(onShowOnMap && e.target===query && e.key==='Enter' && primaryCommand(e)){
      e.preventDefault();e.stopPropagation()
      if(!e.repeat){
        if(displayed===serial)mapAction.click()
        else pendingAction='map'
      }
      return
    }
    if(e.altKey && !e.ctrlKey && !e.metaKey && (e.key==='ArrowLeft'||e.key==='ArrowRight') &&
       (e.target===query||results.contains(e.target)||occurrences.bar.contains(e.target)) &&
       occurrences.step(e.key==='ArrowLeft'?-1:1)){
      e.preventDefault();e.stopPropagation();return
    }
    if(e.ctrlKey||e.metaKey||e.altKey)return
    if(e.key==='Escape'){e.preventDefault();e.stopPropagation();dismiss();return}
    const inResults=results.contains(e.target), atQuery=e.target===query
    if((inResults || atQuery) && list.length && (e.key==='ArrowDown'||e.key==='ArrowUp'||
       ((e.key==='Home'||e.key==='End') && inResults) || e.key==='PageDown' || e.key==='PageUp')){
      e.preventDefault()
      const page=Math.max(1,Math.floor(results.clientHeight/rowHeight))
      const index={ArrowDown:active+1,ArrowUp:active-1,PageDown:active+page,PageUp:active-page,Home:0,End:list.length-1}[e.key]
      mark(Math.max(0,Math.min(list.length-1,index)),true)
      if(inResults)mounted.get(active).focus({preventScroll:true})
    }else if(e.target===query&&e.key==='Enter'){
      e.preventDefault()
      if(e.repeat)return
      if(list[active])open(list[active])
      else if(displayed!==serial)pendingAction='open'
    }else if(e.key==='Tab'){
      const stops=[...panel.querySelectorAll('button,input,select,[tabindex]')].filter(n=>n.tabIndex>=0 && !n.disabled && !n.closest('[inert]') && n.getClientRects().length)
      const first=stops[0],last=stops.at(-1)
      if(e.shiftKey&&e.target===first){e.preventDefault();last?.focus()}
      else if(!e.shiftKey&&e.target===last){e.preventDefault();first?.focus()}
    }
  }
  signal?.addEventListener('abort',interrupt,{once:true})
  query.focus()
  if(initialState.selection)query.setSelectionRange(...initialState.selection)
  else query.select()
  restore={activeId:initialState.activeId,occurrence:initialState.occurrence}
  if(query.value)schedule(0,restore)
  else lookup()
  return dismiss
}
