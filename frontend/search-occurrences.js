import {icon} from './art.js'
import {tr} from './i18n.js'

// Keep offsets only for the note being browsed. A common word in a large
// document should never require sending its full list of offsets to the UI.
export function mountSearchOccurrences({results, initial, requestPage, queryKey, redraw, openCurrent}) {
  const bar=document.createElement('div')
  bar.className='vs-occurrences'
  bar.hidden=true
  const count=document.createElement('span')
  count.setAttribute('role','status')
  function button(label,glyph,action) {
    const b=document.createElement('button')
    b.type='button'
    b.title=label
    b.setAttribute('aria-label',label)
    b.innerHTML=icon(glyph)
    b.onclick=()=>{b.focus({preventScroll:true});action()}
    return b
  }
  const prev=button(tr('Предыдущее совпадение','Previous match'),'chevron',()=>step(-1))
  const next=button(tr('Следующее совпадение','Next match'),'chevron',()=>step(1))
  prev.className='vs-prev-match'
  prev.setAttribute('aria-keyshortcuts','Alt+ArrowLeft')
  next.setAttribute('aria-keyshortcuts','Alt+ArrowRight')
  const open=button(tr('Открыть совпадение','Open match'),'arrowUpRight',openCurrent)
  open.className='vs-open-match'
  open.prepend(document.createTextNode(tr('Открыть','Open')))
  bar.append(count,prev,next,open)
  results.after(bar)
  let page=null,pending=false,queued=0,token=0

  function render() {
    bar.hidden=!page
    if(!page)return
    const total=quantity(page.id)
    count.textContent=tr('Совпадение {current} из {total}','Match {current} of {total}',{current:page.index+1,total})
    const atStart=page.index===0,atEnd=page.index+1>=page.positions.length && !page.next && !pending
    if((atStart && document.activeElement===prev) || (atEnd && document.activeElement===next))open.focus({preventScroll:true})
    prev.disabled=atStart
    next.disabled=atEnd
  }
  function load() {
    pending=true
    const job=++token
    requestPage(page.id,page.next,job)
  }
  function select(m) {
    if(!m?.multiple) {
      page=null;pending=false;queued=0;token++;render()
      return
    }
    if(page?.id===m.id && page.modified===m.modified)return
    pending=false;queued=0;token++
    const saved=initial
    initial=null
    if(saved?.id===m.id && saved.modified===m.modified && saved.key===queryKey() && saved.positions.length &&
       saved.positions[0].start===m.position.start && saved.positions[0].field===m.position.field)page=saved
    else page={id:m.id,modified:m.modified,key:queryKey(),index:0,positions:[],next:null}
    if(!page.positions.length)load()
    render()
  }
  function receive(response) {
    if(!page || !pending || response.token!==token)return
    pending=false
    page.positions.push(...response.positions)
    page.next=response.next
    if(!page.positions.length){page=null;render();return}
    if(queued)page.index=Math.min(page.index+queued,page.positions.length-1)
    queued=0
    render();redraw()
  }
  function step(direction) {
    if(!page)return false
    if(direction>0 && page.index+1>=page.positions.length && (pending || page.next)) {
      queued=1
      if(!pending)load()
    }else{
      queued=0
      page.index=Math.max(0,Math.min(page.positions.length-1,page.index+direction))
      redraw()
    }
    render()
    return true
  }
  function selectedMatch(m) {
    const position=page && m?.id===page.id && m.modified===page.modified && page.positions[page.index]
    return position ? {...m,position,title:position.field==='title'?[position.start,position.end-position.start]:m.title} : m
  }
  function quantity(id) {
    if(!page || page.id!==id || !page.positions.length)return '2+'
    return page.next ? page.positions.length+'+' : String(page.positions.length)
  }
  function browse() {
    if(!page)return
    if(page.index===page.positions.length-1 && !page.next && !pending) {
      page.index=0;render();redraw()
    }else step(1)
  }
  return {bar,select,receive,step,browse,selectedMatch,quantity,saved:id=>page?.id===id && page?.positions.length ? {...page} : null}
}
