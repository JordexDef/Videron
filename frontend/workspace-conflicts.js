import { getLanguage, tr } from './i18n.js'
import { checkNote } from './data.js'
import { listMarkers, taskStateOf } from './note-lists.js'
import { taskTextContainer } from './task-preview.js'
import { openVaultPassword } from './vault-ui.js'
import { isProtectedNote as sealed, protectedNoteTitle } from './note-vault.js'
import { compareBlocks, readBlockText as readText, textDifferences } from './conflict-diff.js'
import { sameWorkspaceValue } from './workspace-merge.js'
import { boardDifferences } from './conflict-board.js'
import { agentTaskInfo } from './agent-tasks.js'
import { agentTaskStatusLabel } from './agent-task-list.js'

const raster = /^data:image\/(?:png|jpe?g|gif|webp|bmp|avif);base64,/i
let dismissCurrent = null

function el(tag, className, text) {
  const node = document.createElement(tag)
  if (className) node.className = className
  if (text !== undefined) node.textContent = text
  return node
}

function button(text, kind, action) {
  const node = el('button', 'button ' + kind, text)
  node.type = 'button'
  node.onclick = action
  return node
}

function printed(value) {
  return typeof value === 'string' ? value : JSON.stringify(value, null, 2)
}

function labelFor(conflict) {
  if (conflict.kind === 'ink') return tr('Рисунок на карте','Map drawing')
  if (conflict.kind === 'note') {
    const note = [conflict.local, conflict.remote].find(n => n && !sealed(n))
    return note ? note.title || tr('Без названия', 'Untitled') : protectedNoteTitle()
  }
  if (conflict.kind === 'setting') {
    if(conflict.id==='name')return tr('Название пространства', 'Space name')
    if(conflict.id==='notes')return tr('Список заметок','Note collection')
    return conflict.id
  }
  return conflict.local?.name || conflict.remote?.name || conflict.id
}

function appendMarked(node, text, ranges, offset=0, last=true) {
  const limit=offset+text.length
  let cursor=0
  for(const [from,to] of ranges){
    if(from>limit)break
    if(from===to ? from<offset || (from===limit && !last) : to<=offset || from>=limit)continue
    const start=Math.max(offset,from)-offset,end=Math.min(limit,to)-offset
    node.append(text.slice(cursor,start),el('mark','conflict-difference',text.slice(start,end)))
    cursor=end
  }
  node.append(text.slice(cursor))
}

function appendText(node,text,other) {
  appendMarked(node,text,textDifferences(text,other))
}

const previewBoards = new WeakMap()
function paintPreview(canvas) {
  import('./board.js').then(({renderBoardPreview}) => {
    if (canvas.isConnected) return renderBoardPreview(canvas, previewBoards.get(canvas))
  }).catch(() => { canvas.replaceWith(el('p','',tr('Предпросмотр холста недоступен.', 'Canvas preview unavailable.'))) })
}

function boardContent(node, board, other) {
  const changes=boardDifferences(board,other)
  let current=changes.next()
  if(!current.done){
    const list=el('div','conflict-board-differences')
    const more=button(tr('Ещё отличия','More differences'),'secondary',showBatch)
    function showBatch(){
      more.remove()
      for(let i=0;i<8 && !current.done;i++,current=changes.next()){
        const [name,value]=current.value,row=el('p')
        row.append(el('small','conflict-block-label',name),el('mark','conflict-difference',value))
        list.append(row)
      }
      if(!current.done)list.append(more)
    }
    showBatch()
    const full=el('details','conflict-full-board')
    full.append(el('summary','',tr('Весь холст','Full canvas')))
    full.ontoggle=()=>{
      if(full.open && full.childElementCount===1)boardContent(full,board)
    }
    node.append(list,full)
    return
  }
  const items = board?.elements || []
  const canvas = el('canvas', 'conflict-board')
  canvas.width = 700; canvas.height = 320
  canvas.setAttribute('role','img')
  canvas.setAttribute('aria-label', tr('Холст, объектов · ', 'Canvas, objects · ') + (items.length || board?.strokes?.length || 0))
  node.append(canvas)
  previewBoards.set(canvas, board)
  paintPreview(canvas)
  // Provide full-size readable text, including formulas and cells outside
  // the visible portion of a canvas/table thumbnail.
  for (const item of items) {
    if (!item) continue
    if (item.type === 'table') {
      const details = el('details'), name = item.name || tr('Таблица','Table')
      details.append(el('summary','',name + ' · ' + item.rows + ' × ' + item.cols))
      details.ontoggle=()=>{
        if(!details.open || details.childElementCount>1)return
        const lines=Object.entries(item.cells || {}).map(([address,value])=>address+'   '+value)
        details.append(el('pre','',lines.join('\n') || tr('Пустая таблица','Empty table')))
      }
      node.append(details)
    } else if (item.type === 'text' && Array.isArray(item.body)) {
      for (const block of item.body) {
        if (!block || block.type==='credentials')continue
        if (block?.type === 'divider') node.append(el('hr'))
        else {
          const part = el('p')
          taskTextContainer(part, taskStateOf(block)).textContent = block?.alt || readText(block)
          node.append(part)
        }
      }
    } else if (item.type === 'text' || item.label || item.alt) {
      const text = item.text || item.label || item.alt
      if (text) node.append(el('p','',text))
    }
  }
}

function dataContent(node, text, other) {
  const width = 4096, pages = Math.max(1, Math.ceil(text.length / width))
  const ranges = textDifferences(text,other)
  let page = Math.min(pages - 1, Math.floor((ranges[0]?.[0] || 0) / width))
  const pre = el('pre'), nav = el('div','conflict-data-pages'), number = el('span')
  const previous = button(tr('Назад','Previous'),'secondary',()=>show(page-1))
  const next = button(tr('Далее','Next'),'secondary',()=>show(page+1))
  const changedPages=[...new Set(ranges.map(([start])=>Math.min(pages-1,Math.floor(start/width))))]
  const jump=button(tr('Следующее отличие','Next difference'),'secondary',()=>{
    show(changedPages.find(p=>p>page)??changedPages[0])
    nav.parentElement?.querySelector('mark')?.scrollIntoView({block:'nearest'})
  })
  function show(index) {
    page = index
    const start = page * width, end = Math.min(start + width, text.length)
    pre.replaceChildren()
    appendMarked(pre,text.slice(start,end),ranges,start,end===text.length)
    previous.disabled = page === 0
    next.disabled = page === pages - 1
    number.textContent = (page + 1) + ' / ' + pages
  }
  if (pages > 1) {
    nav.append(previous,number,next)
    if(changedPages.length>1)nav.append(jump)
    node.append(nav)
  }
  node.append(pre)
  show(page)
}

function renderBlock(node,block,other,marker,changed) {
  if(!block){
    node.append(el('p','conflict-absent',tr('Блока нет в этой версии','No block in this version')))
    return
  }
  if(block.type==='credentials'){
    const row=el('p',changed?'conflict-block-changed':'',tr('Учётные данные · {count}','Credentials · {count}',{count:block.entries.length}))
    if(changed)row.append(el('small','conflict-block-label',tr('Учётные данные отличаются','Credentials differ')))
    node.append(row);return
  }
  if(block.type==='attachment'){
    const row=el('p',changed?'conflict-block-changed':'',readText(block))
    if(other?.type==='attachment' && block.data!==other.data)
      row.append(el('small','conflict-block-label',tr('Содержимое файла отличается','File contents differ')))
    node.append(row);return
  }
  if(block.type==='divider'){node.append(el('hr',changed?'conflict-divider-change':''));return}
  if(block.type==='drawing' || block.type==='image'){
    const figure=el('div',changed?'conflict-block-changed':'')
    if(block.type==='drawing')boardContent(figure,block.board || block,other?.type==='drawing' ? other.board || other : null)
    else if(typeof block.src==='string' && raster.test(block.src)){
      const image=el('img');image.alt=block.alt || tr('Изображение','Image');image.src=block.src;figure.append(image)
    }else figure.textContent=block.alt || tr('Изображение','Image')
    node.append(figure);return
  }
  const tag=block.type==='code'?'pre':block.type==='heading'||block.type==='subheading'?'h4':block.type==='quote'?'blockquote':'p'
  const part=el(tag),state=taskStateOf(block)
  if(marker && !state)part.append(marker+' ')
  if(block.indent)part.style.paddingInlineStart=Math.min(8,Math.max(0,block.indent))+'em'
  const text=taskTextContainer(part,state,changed && state!==taskStateOf(other)?'conflict-difference':'')
  const plain=readText(block)
  const ranges=changed?textDifferences(plain,readText(other)):[]
  if(changed && !ranges.length)part.classList.add('conflict-block-changed')
  if(block.type==='code' || !block.runs?.length)appendMarked(text,plain,ranges)
  else {
    let offset=0
    for(const run of block.runs){
      if(typeof run?.text!=='string')continue
      const span=el('span')
      if(run.bold)span.style.fontWeight='bold'
      if(run.italic)span.style.fontStyle='italic'
      if(run.underline)span.style.textDecoration='underline'
      if(/^#[\da-f]{6}$/i.test(run.color))span.style.color=run.color
      if(run.href || run.folderPath){span.style.textDecoration='underline';span.title=run.href || run.folderPath}
      appendMarked(span,run.text,ranges,offset,offset+run.text.length===plain.length)
      text.append(span);offset+=run.text.length
    }
  }
  node.append(part)
}

function documentBlocks(note){
  return note.body?.length ? note.body : [{type:'paragraph',text:note.plain || ''}]
}

function documentContent(node,note,other){
  const blocks=documentBlocks(note),markers=listMarkers(blocks)
  if(!other){blocks.forEach((block,i)=>renderBlock(node,block,null,markers[i],false));return}
  const peers=documentBlocks(other),pairs=compareBlocks(blocks,peers)
  let common=[]
  function draw(target,[i,j],changed){renderBlock(target,blocks[i],peers[j],markers[i],changed)}
  function flush(){
    if(common.length<3)common.forEach(pair=>draw(node,pair,false))
    else{
      const group=common,details=el('details','conflict-unchanged')
      details.append(el('summary','',tr('Без изменений · {count}','Unchanged blocks · {count}',{count:group.length})))
      details.ontoggle=()=>{
        if(!details.open || details.childElementCount>1)return
        group.forEach(pair=>draw(details,pair,false))
      }
      node.append(details)
    }
    common=[]
  }
  for(const pair of pairs){
    const [i,j]=pair
    if(i>=0 && j>=0 && sameWorkspaceValue(blocks[i],peers[j]))common.push(pair)
    else{flush();draw(node,pair,true)}
  }
  flush()
}

function taskChanges(node,note,other,getNote) {
  function linked(record) {
    const task=agentTaskInfo(record), idea=task && getNote?.(task.rootId)
    if(!idea || sealed(idea))return null
    return {task,idea}
  }
  const own=linked(note),peer=linked(other)
  if(!own && !peer)return
  const list=el('div','conflict-task-differences')
  function field(label,value) {
    const row=el('p')
    row.append(el('small','conflict-block-label',label),el('mark','conflict-difference',value || '—'))
    list.append(row)
  }
  if(own?.task.status!==peer?.task.status)field(tr('Статус задачи','Task status'),own && agentTaskStatusLabel(own.task.status))
  if(own?.idea.id!==peer?.idea.id)field(tr('Идея','Idea'),own && (own.idea.title || tr('Без названия','Untitled')))
  if(own?.task.weight!==peer?.task.weight)field(tr('Оценка трудоёмкости','Estimated effort'),own?.task.weight)
  if(own?.task.result!==peer?.task.result)field(tr('Результат','Result'),own?.task.result)
  if(list.childElementCount)node.append(list)
}

function noteContent(node, note, other, sharedTitle, getNote) {
  const openOther = other && !sealed(other) ? other : null
  if(!sharedTitle){
    const title=el('h3')
    appendText(title,note.title || tr('Без названия','Untitled'),openOther?.title)
    node.append(title)
  }
  if(openOther)taskChanges(node,note,openOther,getNote)
  if (note.type === 'data') dataContent(node, note.dataText, openOther?.dataText)
  else if (note.type === 'canvas') boardContent(node, note.board,openOther?.type==='canvas' ? openOther.board : null)
  else documentContent(node,note,openOther)
  if (!openOther) return
  const mapNames = {dataLanguage:tr('Формат данных','Data format'),dataHasHeader:tr('Первая строка — заголовки','First row is a header'),areaId:tr('Папка или сетка','Folder or grid'), slot:tr('Место в сетке','Grid seat'), links:tr('Связи','Links'),
    tags:tr('Теги','Tags'),color:tr('Цвет','Color'),mapExcerpt:tr('Закреплённый фрагмент','Pinned passage'),
    pinned:tr('Закрепление','Pin'), appearance:tr('Внешний вид','Appearance'), mapMetric:tr('График','Chart'),mapGroupId:tr('Группа','Group')}
  if(note.pinned || openOther.pinned || note.mapGroupId || openOther.mapGroupId){
    mapNames.x=tr('Координата X','X coordinate')
    mapNames.y=tr('Координата Y','Y coordinate')
  }
  for (const [key,name] of Object.entries(mapNames)) {
    if (JSON.stringify(note[key])===JSON.stringify(openOther[key])) continue
    const details=el('details')
    details.append(el('summary','',name),el('pre','',printed(note[key]) ?? '—'))
    node.append(details)
  }
}

export function dismissWorkspaceConflicts() { dismissCurrent?.() }

export function openWorkspaceConflicts({conflicts, spaceName, previewSealed, draft, getNote}) {
  dismissWorkspaceConflicts()
  if (!conflicts.length) return Promise.resolve({})
  return new Promise(resolve => {
    const dialog = el('dialog','workspace-conflicts')
    const top=el('header'), heading=el('h2','',tr('Какую версию оставить?', 'Which version should be kept?'))
    heading.id='conflict-dialog-title';dialog.setAttribute('aria-labelledby',heading.id)
    const context=el('p','conflict-context'); context.setAttribute('aria-live','polite')
    top.append(heading,context)
    const versions=el('div','conflict-versions')
    const hint=el('p','conflict-outcome')
    hint.id='conflict-outcome';hint.setAttribute('role','status')
    versions.setAttribute('role','group');versions.setAttribute('aria-labelledby',heading.id)
    const foot=el('footer'), choices=new Map(), lifetime=new AbortController()
    for (const conflict of conflicts) {
      const saved=draft?.choices?.[conflict.key]
      if (saved==='local' || saved==='remote') choices.set(conflict.key,saved)
    }
    window.addEventListener('videron:themechange', () => {
      versions.querySelectorAll('canvas.conflict-board').forEach(paintPreview)
    }, {signal:lifetime.signal})
    let index=0
    function finish(result){
      if (dismissCurrent!==dismiss) return
      dismissCurrent=null
      lifetime.abort()
      dialog.close();dialog.replaceChildren();dialog.remove()
      choices.clear();resolve(result)
    }
    const dismiss=()=>finish(null)
    dismissCurrent=dismiss
    function defer() {
      if (draft) {draft.choices=Object.fromEntries(choices);draft.index=index;draft.deferred=true}
      dismiss()
    }
    const later=button(tr('Решить позже','Decide later'),'secondary',defer)
    later.title=tr('Вернуться через «Сравнить версии»','Return using “Compare versions”')
    const back=button(tr('Назад','Back'),'secondary',()=>show(index-1))
    const next=button('','primary',()=>{
      if (!choices.has(conflicts[index].key)) return
      if(index===conflicts.length-1)finish(Object.fromEntries(choices))
      else show(index+1)
    })
    next.setAttribute('aria-describedby',hint.id)
    foot.append(later,back,next)
    dialog.append(top,versions,hint,foot);document.body.append(dialog)
    dialog.oncancel=e=>{e.preventDefault();defer()}

    function updateAction() {
      const conflict=conflicts[index], side=choices.get(conflict.key)
      const last=index===conflicts.length-1, single=conflicts.length===1
      const deletion=!!side && conflict[side]==null
      const hasDeletion=conflict.local==null || conflict.remote==null
      next.disabled=!side
      if(!last)next.textContent=tr('Далее','Next')
      else if(!single)next.textContent=tr('Применить выбор','Apply choices')
      else if(!side)next.textContent=tr('Оставить версию','Keep version')
      else if(deletion)next.textContent=conflict.kind==='note'?tr('Удалить заметку','Delete note'):tr('Подтвердить удаление','Confirm deletion')
      else next.textContent=side==='local'?tr('Оставить локальную версию','Keep local version'):tr('Оставить общую версию','Keep shared version')
      const deletions=last?conflicts.filter(c=>choices.has(c.key) && c[choices.get(c.key)]==null).length:0
      next.classList.toggle('conflict-delete',deletions>0)
      if(!single && last && deletions) {
        hint.textContent=tr('После синхронизации на всех устройствах будут применены выбранные версии. К удалению · {count}.',
          'These choices will sync to all devices, including deletions · {count}.',{count:deletions})
      } else if(hasDeletion && conflict.kind==='note') {
        hint.textContent= !side?tr('Заметка изменена в одной копии и удалена в другой.','The note was edited in one copy and deleted in the other.'):
          deletion?tr('После синхронизации заметка будет удалена на всех устройствах.','Sync will delete this note on all devices.'):
          tr('После синхронизации заметка сохранится на всех устройствах.','Sync will keep this note on all devices.')
      } else {
        hint.textContent=conflict.kind==='note'?tr('После синхронизации все устройства получат выбранную версию заметки целиком.',
          'All devices will receive the entire selected version of the note when they sync.'):
          tr('После синхронизации выбор применится на всех устройствах.','Your choice will apply to all devices when they sync.')
      }
    }

    function show(position) {
      index=position
      const conflict=conflicts[index]
      context.replaceChildren(el('strong','conflict-name',labelFor(conflict)))
      if(spaceName)context.append(el('span','conflict-space',spaceName))
      if(conflicts.length>1)context.append(el('span','conflict-progress',tr('{n} из {total}','{n} of {total}',{n:index+1,total:conflicts.length})))
      versions.replaceChildren()
      // Revealed contents belong only to this comparison, never to the saved decision.
      const previews=new Map()
      const sharedTitle=conflict.kind==='note' && conflict.local && conflict.remote &&
        !sealed(conflict.local) && !sealed(conflict.remote) && conflict.local.title===conflict.remote.title
      function showNote(side,body,note) {
        const peerSide=side==='local'?'remote':'local'
        const peer=previews.get(peerSide)
        previews.set(side,{body,note})
        body.replaceChildren()
        noteContent(body,note,peer?.note??conflict[peerSide],sharedTitle,getNote)
        if(peer && sealed(conflict[side])) {
          peer.body.replaceChildren()
          noteContent(peer.body,peer.note,note,false,getNote)
        }
      }
      for (const side of ['local','remote']) {
        const value=conflict[side], other=conflict[side==='local'?'remote':'local']
        const version=el('section','conflict-version')
        const caption=side==='local'?tr('Этот компьютер','This computer'):tr('Из общего пространства','From the shared space')
        const choice=el('label','conflict-source'), radio=el('input')
        radio.type='radio';radio.name='conflict-version';radio.value=side;radio.checked=choices.get(conflict.key)===side
        radio.setAttribute('aria-label',caption)
        radio.onchange=()=>{ choices.set(conflict.key,side);updateAction() }
        choice.append(radio,el('span','',caption))
        const stamp=value?.modified
        if (Number.isFinite(stamp) && stamp>0) {
          const date=new Date(stamp)
          if (Number.isFinite(date.valueOf())) {
            const time=el('time','',date.toLocaleString(getLanguage(),{dateStyle:'short',timeStyle:'short'}))
            time.dateTime=date.toISOString();choice.append(time)
          }
        }
        const body=el('div','conflict-body')
        body.tabIndex=0;body.setAttribute('role','region');body.setAttribute('aria-label',caption)
        if (value==null) body.append(el('p','conflict-removed',conflict.kind==='note'?tr('Заметка удалена','Note deleted'):tr('Удалено','Deleted')))
        else if (conflict.kind==='note' && sealed(value)) {
          body.append(el('p','conflict-empty',tr('Заметка защищена отдельным паролем.','This note has its own password.')))
          if ((value.mapGroupId || other?.mapGroupId) && Number.isFinite(value.x) && Number.isFinite(value.y))
            body.append(el('p','',tr('Положение на карте · {x}, {y}', 'Map position · {x}, {y}', {x:Math.round(value.x),y:Math.round(value.y)})))
          if (previewSealed) {
            const unlock=button(tr('Показать содержимое','Show contents'),'secondary',async()=>{
              let note
              const ok=await openVaultPassword({mode:'unlock',scope:'note',signal:lifetime.signal,onSubmit:async({password})=>{
                note=JSON.parse(await previewSealed(value.id,value.sealed,password))
                checkNote(note,{insideEnvelope:true})
                if(note.id!==value.id || sealed(note))throw new Error('VD_INVALID')
              }})
              if(ok && note && body.isConnected) { showNote(side,body,note);body.focus() }
            })
            body.append(unlock)
          }
        } else if (conflict.kind==='note') showNote(side,body,value)
        else if (conflict.kind==='ink' && ['pen','rect','ellipse','text'].includes(value.type)) {
          boardContent(body,{version:1,elements:[value]})
          if (Number.isFinite(value.x) && Number.isFinite(value.y))
            body.append(el('p','',tr('Положение на карте · {x}, {y}', 'Map position · {x}, {y}', {x:Math.round(value.x),y:Math.round(value.y)})))
          if (value.glow) body.append(el('p','',tr('Свечение','Glow')))
        }
        else if(conflict.kind==='setting' && conflict.id==='notes') {
          // In older or irregular collections the merge can only offer the entire list.
          // Preview display names without serializing note bodies or sealed envelopes.
          if(Array.isArray(value)){
            body.append(el('p','',tr('Заметок в этой копии · {count}','Notes in this copy · {count}',{count:value.length})))
            for(const item of value.slice(0,20)){
              const title=typeof item?.title==='string' && item.title
              body.append(el('p','',sealed(item)?protectedNoteTitle():title || tr('Без названия','Untitled')))
            }
            if(value.length>20)body.append(el('p','','…'))
          }else body.append(el('p','',tr('Предпросмотр списка недоступен','Note collection preview unavailable')))
        }else {
          const part=el('pre')
          appendText(part,printed(value),other==null?undefined:printed(other))
          body.append(part)
        }
        version.append(choice,body);versions.append(version)
      }
      back.hidden=index===0
      updateAction()
      if(dialog.open)focusVersion()
      requestAnimationFrame(()=>{
        if (!dialog.isConnected || position!==index) return
        for (const body of versions.querySelectorAll('.conflict-body')) {
          const first=body.querySelector('mark,.conflict-block-changed,.conflict-divider-change,.conflict-absent')
          if (first && first.offsetTop>body.clientHeight-28) body.scrollTop=Math.max(0, first.offsetTop-40)
        }
      })
    }
    function focusVersion(){ (versions.querySelector('input:checked') || versions.querySelector('input')).focus({preventScroll:true}) }
    const firstUnanswered=conflicts.findIndex(c=>!choices.has(c.key))
    const resume=Number.isInteger(draft?.index)?Math.max(0,Math.min(draft.index,conflicts.length-1)):0
    show(firstUnanswered<0?resume:Math.min(resume,firstUnanswered))
    dialog.showModal();focusVersion()
  })
}
