import {tr} from './i18n.js'
import {sameWorkspaceValue} from './workspace-merge.js'
import {richBlocks,richPlain} from './board-rich-text.js'

function objectName(item,index) {
  const kinds={rect:tr('Прямоугольник','Rectangle'),diamond:tr('Ромб','Diamond'),ellipse:tr('Эллипс','Ellipse'),
    arrow:tr('Стрелка','Arrow'),line:tr('Линия','Line'),pen:tr('Штрих','Stroke'),text:tr('Текст','Text'),
    image:tr('Изображение','Image'),table:tr('Таблица','Table'),chart:tr('Диаграмма','Chart')}
  return item.type==='table' && item.name ? item.name : (kinds[item.type] || tr('Объект','Object'))+' '+(index+1)
}

function objects(board) {
  const map=new Map()
  board.elements.forEach((item,index)=>{
    if(item)map.set(item.id ? 'id:'+item.id : 'index:'+index,{item,index})
  })
  return map
}

function textOf(item) {
  if(item.type==='text' && Array.isArray(item.body))return richPlain(richBlocks(item.body))
  return item.text || item.label || item.alt || ''
}

function excerpt(value,other) {
  const text=String(value ?? ''),peer=String(other ?? '')
  if(text.length<=240)return text
  let start=0
  while(start<text.length && start<peer.length && text[start]===peer[start])start++
  start=Math.min(text.length-240,Math.max(0,start-48))
  return (start?'…':'')+text.slice(start,start+240)+(start+240<text.length?'…':'')
}

function* cellChanges(cells,peers,name) {
  // Sort just the changed addresses so both panes read in the same order.
  const changed=[]
  for (const address in cells) {
    if (Object.hasOwn(cells,address) && cells[address]!==peers[address])changed.push(address)
  }
  for (const address in peers) {
    if (Object.hasOwn(peers,address) && !Object.hasOwn(cells,address))changed.push(address)
  }
  for (const address of changed.sort())yield [name+' · '+address,excerpt(cells[address],peers[address]) || tr('Пустая ячейка','Empty cell')]
}

export function* boardDifferences(board,other) {
  if(!Array.isArray(board?.elements) || !Array.isArray(other?.elements))return
  const own=objects(board),peers=objects(other)
  // Compare only surviving layers. Inserting a new object shifts existing indexes
  // without changing their relative stacking order.
  const layers=[...own.keys()].filter(key=>peers.has(key))
  const previousLayers=[...peers.keys()].filter(key=>own.has(key))
  const moved=layers.findIndex((key,i)=>key!==previousLayers[i])
  if(moved>=0){
    const {item,index}=own.get(layers[moved])
    const name=objectName(item,index),label=typeof item.label==='string'?excerpt(item.label,''):''
    yield [tr('Порядок слоёв изменён','Layer order changed'),label ? name+' · '+label : name]
  }
  // Stable display order allows matching the same objects even after a layer move.
  for(const key of [...new Set([...own.keys(),...peers.keys()])].sort()) {
    const entry=own.get(key),peer=peers.get(key),{item,index}=entry || peer
    if(entry && peer && sameWorkspaceValue(item,peer.item))continue
    const name=objectName(item,index)
    if(!entry || !peer || item.type!==peer.item.type){
      yield [name,entry?tr('Есть в этой версии','Present in this version'):tr('Нет в этой версии','Absent in this version')]
      continue
    }
    const previous=peer.item
    let detailed=false
    if(item.type==='table'){
      for(const change of cellChanges(item.cells || {},previous.cells || {},name)){detailed=true;yield change}
      if(item.rows!==previous.rows || item.cols!==previous.cols){detailed=true;yield [name,item.rows+' × '+item.cols]}
      if(item.name!==previous.name){detailed=true;yield [tr('Название таблицы','Table name'),name]}
    }
    if(item.x!==previous.x || item.y!==previous.y){
      detailed=true;yield [name+' · '+tr('Положение','Position'),Math.round(item.x||0)+', '+Math.round(item.y||0)]
    }
    if(item.w!==previous.w || item.h!==previous.h){
      detailed=true;yield [name+' · '+tr('Размер','Size'),Math.round(item.w||0)+' × '+Math.round(item.h||0)]
    }
    if(!sameWorkspaceValue(item.body,previous.body) || item.text!==previous.text || item.label!==previous.label || item.alt!==previous.alt){
      const text=textOf(item),old=textOf(previous)
      if(text!==old){detailed=true;yield [name,excerpt(text,old) || tr('Без текста','No text')]}
    }
    for (const [field,label] of [['stroke',tr('Обводка','Stroke color')],['fill',tr('Заливка','Fill')]]) {
      if(item[field]!==previous[field]){detailed=true;yield [name+' · '+label,item[field] || '—']}
    }
    if(!detailed)yield [name,tr('Объект изменён','Object changed')]
  }
}
