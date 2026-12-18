import { tr, getLanguage } from './i18n.js'
import { primaryCommand, shortcutAria } from './shortcuts.js'
import { openDelimitedSession } from './delimited-worker.js'
import { cellEdit, cellValue } from './delimited-engine.js'

const rowHeight = 28, headerHeight = 34, columnWidth = 164, gutter = 62
// Keep the physical scroll offset within single-pixel precision in WebViews.
const maxExtent = 16_000_000
const clamp = (n, min, max) => Math.max(min, Math.min(max, n))
function columnLetter(index) {
  let label = ''
  for (let n=index+1; n; n=Math.floor((n-1)/26)) label = String.fromCharCode(65+(n-1)%26)+label
  return label
}
function node(tag, className, text) {
  const el = document.createElement(tag)
  el.className = className
  if (text !== undefined) el.textContent = text
  return el
}
function button(className, label) {
  const el = node('button','ve-btn '+className,label)
  el.type = 'button'
  return el
}

// The scroll surface stays within browser layout limits. All cell and header DOM
// lives in a viewport-sized sticky layer, so even the last row uses small CSS coordinates.
export function mountDelimitedGrid(host, {source,format,header=true,restore,onChange,onCellChange,onHeaderChange,onSourceRange}) {
  const separator=format==='tsv'?'\t':','
  const numeric = new Intl.NumberFormat(getLanguage())
  const root = node('div','vd-grid-root'), toolbar = node('div','vd-grid-toolbar')
  const first = node('input','vd-grid-first-row'); first.type = 'checkbox'; first.checked = header
  const headerLabel = node('label','vd-grid-header-option')
  headerLabel.append(first,document.createTextNode(tr('Первая строка — заголовки','First row contains headers')))
  const removeLabel = tr('Удалить дубликаты…','Remove duplicates…')
  const unique = button('vd-grid-unique',removeLabel)
  const comparison = node('section','vd-grid-comparison')
  comparison.id = 'vd-comparison-'+crypto.randomUUID()
  comparison.hidden = true
  comparison.setAttribute('aria-label',tr('Удаление дубликатов','Duplicate removal'))
  unique.setAttribute('aria-controls',comparison.id)
  unique.setAttribute('aria-expanded','false')
  const scopeLabel = node('label','vd-grid-compare-scope',tr('Сравнивать','Compare'))
  const scope = node('select','')
  scope.add(new Option(tr('Все столбцы','All columns'),'all'))
  scope.add(new Option(tr('Выбранные столбцы','Selected columns'),'keys'))
  scopeLabel.append(scope)
  const keySummary = node('span','vd-grid-key-summary')
  keySummary.setAttribute('aria-live','polite')
  const rule = node('span','vd-grid-compare-rule',tr('Из совпадающих строк останется первая.','The first matching row is kept.'))
  const apply = button('vd-grid-apply',tr('Удалить дубликаты','Remove duplicates'))
  comparison.append(scopeLabel,keySummary,apply,rule)
  toolbar.append(headerLabel,unique)
  const scroll = node('div','vd-grid-scroll'), space = node('div','vd-grid-space'), plane = node('div','vd-grid-plane')
  scroll.tabIndex = 0; scroll.setAttribute('role','grid'); scroll.setAttribute('aria-label',tr('Таблица данных','Data table'))
  scroll.setAttribute('aria-keyshortcuts',shortcutAria('Ctrl+C Ctrl+ArrowUp Ctrl+ArrowDown Ctrl+ArrowLeft Ctrl+ArrowRight'))
  scroll.setAttribute('aria-readonly',String(!onCellChange))
  const head = node('div','vd-grid-header'), corner = node('div','vd-grid-corner','#'), headClip = node('div','vd-grid-head-clip')
  head.setAttribute('role','row'); head.setAttribute('aria-rowindex','1')
  corner.setAttribute('role','columnheader')
  const headings = node('div','vd-grid-headings'), bodyClip = node('div','vd-grid-body'), body = node('div','vd-grid-rows')
  const numberClip = node('div','vd-grid-number-clip'), numbers = node('div','vd-grid-numbers')
  numberClip.setAttribute('aria-hidden','true')
  headClip.append(headings); head.append(corner,headClip)
  bodyClip.append(body); numberClip.append(numbers); plane.append(head,numberClip,bodyClip); space.append(plane); scroll.append(space)
  const foot = node('div','vd-grid-footer'), count = node('span','vd-grid-count'), status = node('span','vd-grid-status')
  status.setAttribute('role','status')
  const cancel = button('vd-grid-cancel',tr('Отмена','Cancel'))
  const sourceLabel=tr('Открыть в тексте','Open in text')
  const edit = button('vd-grid-edit',sourceLabel)
  const enterData = button('vd-grid-enter-data',tr('Ввести данные','Enter data'))
  enterData.hidden = true
  enterData.onclick = () => onSourceRange?.(0,0)
  cancel.title=cancel.textContent+' (Esc)';cancel.setAttribute('aria-keyshortcuts','Escape')
  foot.append(count,status,cancel,edit)
  root.append(toolbar,comparison,scroll,enterData,foot); host.replaceChildren(root)
  root.style.setProperty('--vd-grid-row',rowHeight+'px'); root.style.setProperty('--vd-grid-head',headerHeight+'px')
  root.style.setProperty('--vd-grid-col',columnWidth+'px'); root.style.setProperty('--vd-grid-gutter',gutter+'px')

  const checked = new Set(), keyNames = new Map(restore?.keyNames), id = 'vd-grid-'+crypto.randomUUID()
  let session, meta, windowData, request, sort, task, frame, errorOffset
  let editing
  let active = null, headFirst = -1, headNames = [], finished = false, state = 'opening'
  function setState(value,message='') {
    state = value; root.dataset.state = state; status.textContent = message
    if (state!=='ready' && !comparison.hidden) {
      comparison.hidden = true
      unique.setAttribute('aria-expanded','false')
    }
    scroll.setAttribute('aria-busy', String(state==='opening' || state==='working'))
    first.disabled = state!=='ready'
    enterData.hidden = !onSourceRange || state!=='ready' || meta?.rowCount!==0
    cancel.hidden = state!=='working'
    edit.hidden = !onSourceRange || (state==='error' ? errorOffset==null : state!=='ready' || !active)
    refreshControls()
  }
  function updateSortButton(cell,target,sorted) {
    const name=target.firstChild.textContent
    if(sorted)cell.setAttribute('aria-sort',sorted==='asc'?'ascending':'descending')
    else cell.removeAttribute('aria-sort')
    target.setAttribute('aria-label',tr('Сортировать по столбцу ','Sort by column ')+name)
    target.title=sorted==='asc'
      ? tr('{column} · сортировать по убыванию','{column} · sort descending',{column:name})
      : tr('{column} · сортировать по возрастанию','{column} · sort ascending',{column:name})
    target.lastChild.textContent=sorted==='asc'?'↑':sorted==='desc'?'↓':'↕'
  }
  function refreshControls() {
    const picking = !comparison.hidden && scope.value==='keys'
    const launchLabel = comparison.hidden ? removeLabel : tr('Отмена','Cancel')
    if (unique.textContent!==launchLabel) unique.textContent = launchLabel
    unique.disabled = state!=='ready' || dataRows()<2
    apply.disabled = unique.disabled || (picking && !checked.size)
    root.classList.toggle('vd-grid-picking',picking)
    for (const cell of headings.children) {
      const column = Number(cell.dataset.column), chosen = checked.has(column)
      const sorted = sort?.column===column ? sort.direction : null
      cell.classList.toggle('vd-grid-key',picking && chosen)
      const check = cell.firstChild.firstChild, target = cell.lastChild
      check.disabled = target.disabled = state!=='ready'
      check.checked = chosen
      updateSortButton(cell,target,sorted)
    }
    for (const cell of body.querySelectorAll('[data-column]')) cell.classList.toggle('vd-grid-key',picking && checked.has(+cell.dataset.column))
    keySummary.hidden = !picking
    if (picking) {
      const labels = []
      for (const col of checked) {
        labels.push(keyNames.get(col) || columnLetter(col))
        if (labels.length===3) break
      }
      const extra = checked.size-labels.length
      const summary = labels.length ? labels.join(', ')+(extra?' +'+numeric.format(extra):'') :
        tr('Отметьте столбцы в заголовке таблицы.','Select columns in the table header.')
      if (keySummary.textContent!==summary) {keySummary.textContent = summary; keySummary.title = summary}
    }
  }
  const headerOffset = () => Number(first.checked && !!meta?.rowCount)
  function dataRows(){return (meta?.rowCount || 0)-headerOffset()}
  function layOut() {
    const rows=dataRows(), columns=meta?.columnCount||0
    const width=gutter+columns*columnWidth, height=headerHeight+rows*rowHeight
    // Read back the real scroll range for engines that clamp below maxExtent.
    space.style.width=Math.max(scroll.clientWidth,Math.min(width,maxExtent))+'px'
    space.style.height=Math.max(scroll.clientHeight,Math.min(height,maxExtent))+'px'
    plane.style.width=scroll.clientWidth+'px'; plane.style.height=scroll.clientHeight+'px'
    scroll.setAttribute('aria-rowcount',String(rows+1)); scroll.setAttribute('aria-colcount',String(columns+1))
    count.textContent=meta ? tr('Строк: ','Rows: ')+numeric.format(rows)+' · '+tr('Столбцов: ','Columns: ')+numeric.format(columns) : ''
  }
  function geometry() {
    const width=scroll.clientWidth,height=scroll.clientHeight
    const maxX=Math.max(0,gutter+(meta?.columnCount||0)*columnWidth-width)
    const maxY=Math.max(0,headerHeight+dataRows()*rowHeight-height)
    const physicalX=Math.max(0,scroll.scrollWidth-width), physicalY=Math.max(0,scroll.scrollHeight-height)
    return {width,height,maxX,maxY,physicalX,physicalY,
      x:physicalX?clamp(scroll.scrollLeft,0,physicalX)*maxX/physicalX:0,
      y:physicalY?clamp(scroll.scrollTop,0,physicalY)*maxY/physicalY:0}
  }
  function move(g) {
    if (!windowData) return
    const x=Math.round(windowData.col*columnWidth-g.x), y=Math.round(windowData.row*rowHeight-g.y)
    body.style.transform='translate('+x+'px,'+y+'px)'
    numbers.style.transform='translateY('+y+'px)'
    headings.style.transform='translateX('+x+'px)'
    if(editing){
      const {row,col,input}=editing
      const left=Math.round(col*columnWidth-g.x),top=Math.round(row*rowHeight-g.y)
      const width=g.width-gutter,height=g.height-headerHeight
      if(left>=width || top>=height || left+columnWidth<=0 || top+rowHeight<=0){finishCell();return}
      input.style.left=clamp(left,0,Math.max(0,width-columnWidth))+'px'
      input.style.top=clamp(top,0,Math.max(0,height-input.offsetHeight))+'px'
    }
  }
  function paintActive() {
    edit.textContent=onCellChange && activeField()?.missing ? tr('Изменить ячейку','Edit cell') : sourceLabel
    const old=body.querySelector('.vd-grid-active'); if(old){old.classList.remove('vd-grid-active');old.removeAttribute('aria-selected')}
    headings.querySelector('.vd-grid-current')?.classList.remove('vd-grid-current')
    numbers.querySelector('.vd-grid-current')?.classList.remove('vd-grid-current')
    scroll.removeAttribute('aria-activedescendant')
    if(active && windowData){
      headings.children[active.col-windowData.col]?.classList.add('vd-grid-current')
      numbers.children[active.row-windowData.row]?.classList.add('vd-grid-current')
      const el=document.getElementById(id+'-'+active.row+'-'+active.col)
      if(el){el.classList.add('vd-grid-active');el.setAttribute('aria-selected','true');scroll.setAttribute('aria-activedescendant',el.id)}
    }
    edit.hidden = !onSourceRange || (state==='error' ? errorOffset==null : state!=='ready' || !active)
  }
  function paintHead(col, labels) {
    if(headFirst===col && labels.length===headNames.length && labels.every((name,i)=>name===headNames[i]))return
    const focus = headings.contains(document.activeElement) ? document.activeElement.dataset : null
    headFirst=col;headNames=labels
    const next=document.createDocumentFragment()
    labels.forEach((label,i)=>{
      const index=col+i, title=label || columnLetter(index)
      const cell=node('div','vd-grid-heading');cell.dataset.column=index;cell.setAttribute('role','columnheader')
      cell.setAttribute('aria-colindex',String(index+2))
      const choice=node('label','vd-grid-key-choice')
      const check=node('input','vd-grid-keybox');check.type='checkbox';check.dataset.key=index
      if (checked.has(index)) keyNames.set(index,title)
      const hint=tr('Сравнивать по столбцу ','Compare duplicates by column ')+title
      check.title=hint;check.setAttribute('aria-label',hint)
      const target=button('vd-grid-sort','');target.dataset.sort=index
      target.append(node('span','vd-grid-col-name',title),node('span','vd-grid-arrow'))
      target.lastChild.setAttribute('aria-hidden','true')
      choice.append(check,node('span','vd-grid-col-name',title))
      cell.append(choice,target);next.append(cell)
    })
    headings.replaceChildren(next)
    if(focus){
      const target=focus.sort!=null ? headings.querySelector('[data-sort="'+focus.sort+'"]') : headings.querySelector('[data-key="'+focus.key+'"]')
      target?.focus({preventScroll:true})
    }
  }
  function paintValue(cell,raw){
    const preview=raw.slice(0,2048)
    cell.textContent=preview.replace(/\r\n?|\n/g,' ↵ ')+(raw.length>2048?'…':'')
    cell.title=preview
  }
  function paintWindow(view) {
    const next=document.createDocumentFragment(), indices=document.createDocumentFragment()
    view.values.forEach((record,i)=>{
      const rowIndex=view.row+i, row=node('div','vd-grid-row')
      row.dataset.record=rowIndex+headerOffset();row.setAttribute('role','row');row.setAttribute('aria-rowindex',String(rowIndex+2))
      indices.append(node('div','vd-grid-number',numeric.format(rowIndex+1)))
      for(let j=0;j<view.cols;j++){
        const col=view.col+j, cell=node('div','vd-grid-cell')
        paintValue(cell,record[j].value)
        cell.id=id+'-'+rowIndex+'-'+col;cell.dataset.column=col;cell.setAttribute('role','gridcell');cell.setAttribute('aria-colindex',String(col+2))
        row.append(cell)
      }
      next.append(row)
    })
    body.replaceChildren(next);numbers.replaceChildren(indices)
    paintHead(view.col,view.labels);refreshControls();paintActive();move(geometry())
  }
  function schedule() {
    if(!frame && !finished)frame=requestAnimationFrame(()=>{frame=0;void draw()})
  }
  async function draw() {
    if(!meta || finished)return
    const g=geometry();move(g)
    const cols=meta.columnCount,rows=dataRows(),c0=Math.floor(g.x/columnWidth),r0=Math.floor(g.y/rowHeight)
    const c1=Math.min(cols,Math.ceil((g.x+Math.max(0,g.width-gutter))/columnWidth))
    const r1=Math.min(rows,Math.ceil((g.y+Math.max(0,g.height-headerHeight))/rowHeight))
    if(windowData && r0>=windowData.row && c0>=windowData.col &&
      r1<=windowData.row+windowData.values.length && c1<=windowData.col+windowData.cols)return
    if(request)return request.promise
    const col=Math.max(0,c0-2), row=Math.max(0,r0-12)
    const nc=Math.min(cols,c1+2)-col, nr=Math.min(rows,r1+12)-row
    const current=session, firstRow=headerOffset(), token={};request=token
    const labels=firstRow && nc ? (headFirst===col && headNames.length===nc ? Promise.resolve([headNames]) : current.read(0,1,col,nc,256)) : Promise.resolve([])
    token.promise=(async()=>{
      try {
        const [values,names]=await Promise.all([nr&&nc?current.read(row+firstRow,nr,col,nc,2049,true):[],labels])
        if(finished || request!==token)return
        windowData={col,row,cols:nc,values,labels:Array.from({length:nc},(_,i)=>String(names[0]?.[i]||'').slice(0,256))}
        paintWindow(windowData)
      }catch(error){if(request===token && !finished)showError(error)}
      finally{if(request===token){request=null;if(state!=='error')schedule()}}
    })()
    return token.promise
  }
  function clearWindow(){
    request=null;windowData=null;headFirst=-1;headNames=[]
    headings.replaceChildren();body.replaceChildren();numbers.replaceChildren()
  }
  function showError(error){
    meta=null;clearWindow();layOut()
    errorOffset=Number.isInteger(error?.offset)?error.offset:null
    setState('error',error?.code==='MALFORMED'
      ? tr('Не удалось разобрать запись ','Could not parse record ')+numeric.format(error.row)+tr('. Проверьте кавычки.','. Check the quotes.')
      : tr('Не удалось открыть таблицу','Could not open table'))
  }
  async function load(raw,message,bookmark,committing=false) {
    if(finished)return false
    task?.abort();task=null
    if(!committing)session?.close()
    source=raw;meta=null;errorOffset=null;clearWindow()
    setState('opening',tr('Открытие таблицы…','Opening table…'))
    edit.textContent=sourceLabel
    const current=committing?session:openDelimitedSession(raw,separator,bookmark?.cursor);session=current
    try {
      // Re-index the already accepted text in the same worker. Sending it
      // back from the editor would copy the entire file a second time.
      const info=await (committing?current.commit():current.ready)
      if(session!==current || finished)return false
      meta=info
      if(bookmark){
        for(const col of bookmark.columns || [])if(Number.isInteger(col) && col>=0)checked.add(col)
        if (bookmark.comparisonScope === 'keys') scope.value = 'keys'
        const validPosition=bookmark.active
        if(validPosition && Number.isInteger(validPosition.row) && validPosition.row>=0 &&
            Number.isInteger(validPosition.col) && validPosition.col>=0)active={...validPosition}
        const lastSort=bookmark.sort
        if(lastSort && Number.isInteger(lastSort.column) && lastSort.column>=0 && lastSort.column<meta.columnCount &&
            ['asc','desc'].includes(lastSort.direction))sort={...lastSort}
      }
      for(const col of checked)if(col>=meta.columnCount){checked.delete(col);keyNames.delete(col)}
      if(active && (active.row>=dataRows() || active.col>=meta.columnCount))active=null
      layOut()
      if(bookmark){scroll.scrollTop=bookmark.scrollTop || 0;scroll.scrollLeft=bookmark.scrollLeft || 0;restore=null}
      if(info.cell && dataRows()){
        active={row:Math.max(0,info.cell.row-headerOffset()),col:info.cell.col}
        revealActive()
      }
      await draw()
      if(session!==current || finished || state==='error')return false
      setState('ready',message)
      if(!active && document.activeElement===scroll)selectVisible()
      else paintActive()
      return true
    }catch(error){if(!finished && session===current)showError(error);return false}
  }
  function toggleKey(column) {
    if(state!=='ready')return
    if(checked.has(column)){checked.delete(column);keyNames.delete(column)}
    else {checked.add(column);keyNames.set(column,headNames[column-headFirst] || columnLetter(column))}
    refreshControls()
  }
  async function run(op) {
    if(state!=='ready')return
    let sortMessage
    if(op.kind==='sort'){
      const column=headNames[op.column-headFirst] || columnLetter(op.column)
      sortMessage=op.direction==='asc'
        ? tr('{column} · по возрастанию','{column} · ascending',{column})
        : tr('{column} · по убыванию','{column} · descending',{column})
    }
    const current=session, controller=new AbortController();task=controller
    scroll.focus({preventScroll:true})
    setState('working',op.kind==='sort'?tr('Сортировка…','Sorting…'):tr('Поиск дубликатов…','Finding duplicates…'))
    try{
      const result=await current.transform({...op,header:first.checked,language:getLanguage()})
      if(finished || task!==controller || controller.signal.aborted)return
      const message=sortMessage ?? (result.removed
        ? tr('Удалено повторов: ','Duplicates removed: ')+numeric.format(result.removed)
        : tr('Дубликатов нет','No duplicates'))
      if(result.text!==null){
        await onChange(result.text,controller.signal)
        if(finished || task!==controller || controller.signal.aborted)return
      }
      if(op.kind==='sort')sort={column:op.column,direction:op.direction}
      if(result.text!==null){task=null;await load(result.text,message,null,true)}
      else{task=null;setState('ready',message)}
    }catch(error){
      if(!finished && task===controller){
        task=null;setState('ready',error?.name==='AbortError'?tr('Операция отменена','Operation cancelled'):tr('Не удалось применить изменение','Could not apply change'))
      }
    }finally{
      // Re-indexing replaces the heading. Keep Enter/Space on the same sort
      // button unless the user moved focus elsewhere while the worker was busy.
      if(op.kind==='sort' && !finished && !controller.signal.aborted && session===current &&
        state==='ready' && document.activeElement===scroll)
        headings.querySelector('[data-sort="'+op.column+'"]')?.focus({preventScroll:true})
    }
  }
  function sortColumn(col) {
    void run({kind:'sort',column:col,direction:sort?.column===col && sort.direction==='asc'?'desc':'asc'})
  }
  headings.addEventListener('change',event=>{if(event.target.matches('[data-key]'))toggleKey(+event.target.dataset.key)})
  headings.addEventListener('click',event=>{
    const target=event.target.closest('[data-sort]')
    if(!target)return
    if(primaryCommand(event)){
      scope.value='keys'
      setComparison(true)
      toggleKey(+target.dataset.sort)
      headings.querySelector('[data-key="'+target.dataset.sort+'"]')?.focus({preventScroll:true})
    }
    else if(!event.ctrlKey && !event.metaKey && !event.altKey)sortColumn(+target.dataset.sort)
  })
  function setComparison(open) {
    comparison.hidden = !open
    unique.setAttribute('aria-expanded',String(open))
    refreshControls()
    if(open)scope.focus({preventScroll:true})
    else unique.focus({preventScroll:true})
  }
  unique.onclick=()=>setComparison(comparison.hidden)
  scope.onchange=refreshControls
  apply.onclick=()=>void run(scope.value==='all' ? {kind:'unique',allColumns:true} : {kind:'unique',columns:[...checked]})
  root.addEventListener('keydown',event=>{
    if (event.key==='Escape' && !event.defaultPrevented && !event.isComposing && !comparison.hidden) {
      event.preventDefault();event.stopPropagation();setComparison(false)
    }
  })
  function cancelOperation() {
    if(!task)return false
    scroll.focus({preventScroll:true})
    void load(source,tr('Операция отменена','Operation cancelled'))
    return true
  }
  cancel.onclick=cancelOperation
  first.onchange=()=>{
    // The record stays the same even though its displayed number shifts.
    // Scrolling can leave the old selection offscreen. Don't jump back to it.
    const cell=body.querySelector('.vd-grid-active')?.getBoundingClientRect()
    const clip=bodyClip.getBoundingClientRect()
    const visible=cell && cell.top<clip.bottom && cell.bottom>clip.top && cell.left<clip.right && cell.right>clip.left
    const previous=active
    active=null
    sort=null;status.textContent='';keyNames.clear();onHeaderChange?.(first.checked)
    clearWindow();layOut();refreshControls()
    if(!dataRows())paintActive()
    else if(previous && visible)setActive(previous.row+(first.checked?-1:1),previous.col,true)
    else selectVisible()
    schedule()
  }
  function selectVisible(){
    const g=geometry()
    setActive(Math.ceil(g.y/rowHeight),Math.ceil(g.x/columnWidth))
  }
  function revealActive() {
    const g=geometry(), x=active.col*columnWidth, y=active.row*rowHeight
    const left=clamp(g.x,x-Math.max(0,g.width-gutter-columnWidth),x)
    const top=clamp(g.y,y-Math.max(0,g.height-headerHeight-rowHeight),y)
    if(g.maxX)scroll.scrollLeft=Math.round(left*g.physicalX/g.maxX)
    if(g.maxY)scroll.scrollTop=Math.round(top*g.physicalY/g.maxY)
  }
  function setActive(row,col,ensure=false) {
    if(state!=='ready' || !dataRows() || !meta.columnCount)return
    active={row:clamp(row,0,dataRows()-1),col:clamp(col,0,meta.columnCount-1)}
    if(ensure){revealActive();schedule()}
    paintActive()
  }
  function activeField(){
    return active && windowData?.values[active.row-windowData.row]?.[active.col-windowData.col]
  }
  function finishCell(save=true) {
    if(!editing)return
    const {row,col,input,field}=editing
    editing=null
    const focused=document.activeElement===input
    input.remove()
    if(focused)scroll.focus({preventScroll:true})
    if(!save)return
    const patch=cellEdit(source,field,separator,input.value)
    if(!patch)return
    source=onCellChange(patch)
    const current=session
    void current.patch(row+headerOffset(),patch).catch(()=>{
      if(!finished && session===current)void load(source,'')
    })
    // Keep rapid Tab and Enter edits synchronous even before the worker answers.
    // Only the visible range cache needs updating on the UI thread.
    const delta=patch.insert.length-(patch.to-patch.from), added=field.missing
    request=null
    if(windowData) windowData.values.forEach((record,i)=>{
      const r=windowData.row+i
      if(r<row)return
      record.forEach((cell,j)=>{
        const c=windowData.col+j
        if(r===row && c<col){
          if(cell.missing){cell.from+=cell.missing;cell.to=cell.from;cell.missing=0}
          return
        }
        if(r===row && c===col){
          cell.from+=cell.missing;cell.to+=delta;cell.missing=0
          cell.value=cellValue(source,cell).slice(0,2049)
          const el=document.getElementById(id+'-'+row+'-'+col)
          if(el)paintValue(el,cell.value)
        }else{
          cell.from+=delta;cell.to+=delta
          if(r===row && cell.missing)cell.missing-=added
        }
      })
    })
    sort=null;status.textContent=''
    refreshControls();paintActive();schedule()
  }
  function beginCell(initial) {
    if(!onCellChange){void openSource();return}
    const field=activeField()
    if(!field || editing || state!=='ready')return
    const {row,col}=active
    const input=node('textarea','vd-grid-input')
    editing={row,col,field,input}
    input.rows=1;input.wrap='off';input.spellcheck=false
    input.setAttribute('aria-label',(headNames[col-headFirst] || columnLetter(col))+' · '+numeric.format(row+1))
    input.value=initial ?? cellValue(source,field)
    input.oninput=()=>{
      input.style.height=rowHeight+'px'
      input.style.height=clamp(input.scrollHeight+4,rowHeight,5*rowHeight)+'px'
      move(geometry())
    }
    input.onblur=()=>finishCell()
    input.onkeydown=event=>{
      if(event.isComposing || event.keyCode===229 || !['Escape','Enter','Tab'].includes(event.key))return
      if(event.key==='Enter' && event.shiftKey)return
      event.preventDefault();event.stopPropagation()
      finishCell(event.key!=='Escape')
      scroll.focus({preventScroll:true})
      setActive(row+Number(event.key==='Enter'),col+(event.key==='Tab'?(event.shiftKey?-1:1):0),true)
    }
    setActive(row,col,true)
    bodyClip.append(input);input.oninput();input.focus({preventScroll:true})
    if(initial===undefined)input.select()
    else input.setSelectionRange(input.value.length,input.value.length)
  }
  async function openSource() {
    if(!onSourceRange)return
    if(state==='error' && errorOffset!=null){onSourceRange(errorOffset,errorOffset);return}
    if(state!=='ready' || !active)return
    if(onCellChange && activeField()?.missing){beginCell();return}
    const current=session, selection=active
    try{
      const range=await current.cellRange(selection.row+headerOffset(),selection.col)
      if(!finished && current===session && selection===active)onSourceRange(range.from,range.to)
    }catch{if(!finished && current===session)status.textContent=tr('Не удалось открыть ячейку','Could not open cell')}
  }
  body.addEventListener('click',event=>{
    const cell=event.target.closest('[data-column]');if(!cell)return
    scroll.focus({preventScroll:true});setActive(+cell.parentNode.dataset.record-headerOffset(),+cell.dataset.column)
    if(event.detail===2)beginCell()
  })
  edit.onclick=openSource
  async function copyCell() {
    const current=session, {row,col}=active
    // Only read the selected field. The visible text can be truncated or show newline markers.
    const value=current.read(row+headerOffset(),1,col,1).then(rows=>rows[0][0])
    try {
      if(window.runtime?.ClipboardSetText)await window.runtime.ClipboardSetText(await value)
      else if(navigator.clipboard?.write && window.ClipboardItem){
        // WebKit needs the write to begin in this keyboard gesture, before the worker replies.
        const blob=value.then(text=>new Blob([text],{type:'text/plain'}))
        await navigator.clipboard.write([new ClipboardItem({'text/plain':blob})])
      }else {
        const text=await value
        await navigator.clipboard.writeText(text)
      }
    }catch{
      if(!finished && session===current)status.textContent=tr('Не удалось скопировать ячейку','Could not copy cell')
    }
  }
  scroll.addEventListener('focus',()=>{if(!active)selectVisible()})
  scroll.addEventListener('paste',event=>{
    if(event.target!==scroll || !onCellChange || !activeField() || state!=='ready' || !event.clipboardData?.types.includes('text/plain'))return
    event.preventDefault();beginCell(event.clipboardData.getData('text/plain'))
  })
  scroll.addEventListener('keydown',event=>{
    if(event.target!==scroll || state!=='ready' || event.altKey || event.isComposing || event.keyCode===229)return
    if(onCellChange && activeField() && !event.ctrlKey && !event.metaKey && event.key.length===1){
      event.preventDefault();event.stopPropagation();beginCell(event.key);return
    }
    if(event.shiftKey)return
    const row=active?.row??0,col=active?.col??0, command=primaryCommand(event)
    if(!command && (event.ctrlKey || event.metaKey))return
    const step=Math.max(1,Math.floor((scroll.clientHeight-headerHeight)/rowHeight)-1)
    if(command && event.code==='KeyC' && active){
      event.preventDefault();event.stopPropagation()
      if(!event.repeat)void copyCell()
      return
    }
    switch(event.key){
      case 'ArrowDown':setActive(command?dataRows()-1:row+1,col,true);break
      case 'ArrowUp':setActive(command?0:row-1,col,true);break
      case 'ArrowLeft':setActive(row,command?0:col-1,true);break
      case 'ArrowRight':setActive(row,command?meta.columnCount-1:col+1,true);break
      case 'PageDown':if(command)return;setActive(row+step,col,true);break
      case 'PageUp':if(command)return;setActive(row-step,col,true);break
      case 'Home':setActive(command?0:row,0,true);break
      case 'End':setActive(command?dataRows()-1:row,meta.columnCount-1,true);break
      case 'Enter':case 'F2':if(command || !active)return;beginCell();break
      default:return
    }
    event.preventDefault();event.stopPropagation()
  })
  scroll.addEventListener('scroll',schedule,{passive:true})
  const resize=new ResizeObserver(()=>{if(meta){layOut();schedule()}});resize.observe(scroll)
  const ready=load(source,'',restore)
  return {ready,cancelOperation,finishCell,focus(){scroll.focus({preventScroll:true})},
    captureView(){
      // During indexing the scroll range is not ready yet. Preserve the
      // previous position on rapid tab switches, never the column headings.
      const old=!meta && state==='opening' && restore
      return {scrollTop:old ? old.scrollTop : scroll.scrollTop,scrollLeft:old ? old.scrollLeft : scroll.scrollLeft,
        active:old ? old.active : active && {...active},sort:old ? old.sort : sort && {...sort},cursor:old?.cursor}
    },
    snapshot(){
      if(!meta && restore && state==='opening')return restore
      return {scrollTop:scroll.scrollTop,scrollLeft:scroll.scrollLeft,columns:[...checked],keyNames:[...keyNames],comparisonScope:scope.value,
        active:active && {...active},sort:sort && {...sort}}
    },
    refresh(raw){sort=null;return load(raw,'')},
    destroy(){finished=true;task?.abort();task=null;session?.close();resize.disconnect();cancelAnimationFrame(frame);root.remove()}}
}
