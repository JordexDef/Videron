import { icon } from './art.js'
import { areaTreeRows } from './areas.js'
import { tr } from './i18n.js'

export function searchNoteTypeLabel(type) {
  switch (type) {
    case 'canvas': return tr('Холст','Canvas')
    case 'data': return tr('Данные','Data')
    case 'quick': return tr('Быстрая заметка','Quick note')
    default: return tr('Текстовая заметка','Text note')
  }
}

function node(tag, className, text) {
  const element=document.createElement(tag)
  element.className=className
  if(text)element.textContent=text
  return element
}

export function createSearchFilters(areas, initialState, onChange, focusQuery) {
  const title=tr('Фильтры','Filters')
  const toggleButton=node('button','button secondary vs-filter-toggle')
  const panel=node('div','vs-filter-panel'), element=node('div','vs-filter-area')
  const summary=node('div','vs-filter-summary'), description=node('span','vs-filter-description')
  const clear=node('button','vs-filter-clear',tr('Сбросить','Clear'))
  clear.type='button';clear.setAttribute('aria-label',tr('Сбросить фильтры','Clear filters'))
  toggleButton.type='button';toggleButton.innerHTML=icon('sliders')
  toggleButton.append(document.createTextNode(title))
  panel.id='vs-search-filters';panel.setAttribute('role','group');panel.setAttribute('aria-label',title)
  toggleButton.setAttribute('aria-controls',panel.id)
  const selects=node('div','vs-filter-selects'), modes=node('div','vs-filter-modes')
  panel.append(selects,modes);summary.append(description,clear);element.append(panel,summary)
  function select(key,label,items) {
    const wrap=node('label','vs-filter-field'), control=node('select','option vs-'+key)
    control.append(...items.map(([value,name])=>new Option(name,value)))
    control.value=initialState[key]||''
    if(control.selectedIndex<0)control.selectedIndex=0
    wrap.append(node('span','',label),control); selects.append(wrap)
    control.onchange=changed
    return control
  }
  const field=select('field',tr('Где искать','Search in'),[
    ['',tr('Везде','Everywhere')],['title',tr('В названиях','Titles')],['body',tr('В тексте','Note contents')],['tags',tr('В тегах','Tags')]
  ])
  const type=select('type',tr('Тип заметки','Note type'),[
    ['',tr('Все типы','All types')],...['text','canvas','data','quick'].map(value=>[value,searchNoteTypeLabel(value)])
  ])
  const area=select('area',tr('Папка или сетка','Folder or grid'),[])
  let areaLabels,unavailable
  const missingLabel=tr('Папка недоступна','Folder unavailable')
  function updateAreas(areas,selected) {
    const previousLabel=area.selectedOptions[0]?.textContent
    areaLabels=new Map(areaTreeRows(areas).map(row=>[row.area.id,row.pathLabel]))
    area.replaceChildren(new Option(tr('Всё пространство','Entire space'),''),new Option(tr('Верхний уровень','Top level'),'_none'))
    for(const [id,label] of areaLabels)area.add(new Option(label,id))
    // A sync update can remove the scoped folder while a query is open. Keep
    // its ID until the user chooses another scope or the folder reappears.
    unavailable=null
    if(selected && selected!=='_none' && !areaLabels.has(selected)){
      unavailable=new Option(previousLabel || missingLabel,selected)
      unavailable.disabled=true
      area.add(unavailable)
    }
    area.value=selected
  }
  updateAreas(areas,initialState.area||'')
  const flags={},flagButtons=new Map()
  function addFlag(key,label) {
    const button=node('button','option',label);button.type='button'
    flags[key]=!!initialState.flags?.[key]
    flagButtons.set(key,button)
    button.onclick=()=>{flags[key]=!flags[key];changed()}
    modes.append(button)
  }
  addFlag('pinned',tr('Только закреплённые','Pinned only'))
  addFlag('exactCase',tr('Учитывать регистр','Match case'))
  addFlag('regex',tr('Регулярное выражение','Regular expression'))
  function refresh() {
    if(unavailable && !unavailable.selected){unavailable.remove();unavailable=null}
    const active=[]
    for(const control of [field,type,area])if(control.value)active.push(control.selectedOptions[0].textContent)
    for(const [key,button] of flagButtons){
      button.classList.toggle('on',flags[key]);button.setAttribute('aria-pressed',String(flags[key]))
      if(flags[key])active.push(button.textContent)
    }
    toggleButton.setAttribute('aria-expanded',String(!panel.hidden))
    toggleButton.classList.toggle('vs-filtered',!!active.length)
    clear.hidden=!active.length
    const clearHost=panel.hidden?summary:modes
    if(clear.parentNode!==clearHost)clearHost.append(clear)
    summary.hidden=!active.length || !panel.hidden
    description.textContent=active.join(' · ')
    description.title=description.textContent
  }
  function changed(){refresh();onChange()}
  function reset(){
    field.value=type.value=area.value=''
    for(const key of flagButtons.keys())flags[key]=false
    focusQuery();changed()
  }
  clear.onclick=reset
  panel.hidden=!initialState.filtersOpen
  toggleButton.onclick=()=>{panel.hidden=!panel.hidden;refresh()}
  refresh()
  return {element,toggleButton,flags,area,field,type,get areaLabels(){return areaLabels},
    get missingArea(){return unavailable?missingLabel:null},
    clearArea(){area.value='';changed()},
    updateAreas(areas){updateAreas(areas,area.value);refresh()},
    state(){return {field:field.value,type:type.value,area:area.value,flags:{...flags},filtersOpen:!panel.hidden}},
    useLiteral(){flags.regex=false;changed()},
    get restrictsNotes(){return !!(type.value || area.value || flags.pinned)},
    get active(){return !clear.hidden}}
}
