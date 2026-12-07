import assert from 'node:assert/strict'
import test from 'node:test'
import vm from 'node:vm'
import { findNotes, findOccurrencePage, installSearchWorker, searchPreview, searchWorkerSource } from '../frontend/search-worker.js'

test('literal title relevance precedes recency; snippets stay on the matching line', () => {
  const rows = [
    {title:'Archive contract',modified:70}, {title:'contract schedule',modified:3},
    {title:'Contract',modified:1}, {title:'Contract draft',modified:5}, {title:'Report',modified:90}
  ].map(row=>({...row,id:row.title,plain:'before\r\nThe contract is ready.\r\nlater',tags:''}))
  const {matches}=findNotes(rows,{query:'contract'})
  assert.deepEqual(matches.map(m=>m.id),['Contract','Contract draft','contract schedule','Archive contract','Report'])
  assert.equal(matches[0].snippet,'The contract is ready.')
  assert.equal(matches[0].snippet.slice(matches[0].start,matches[0].start+matches[0].length),'contract')
  const joined=findNotes(rows,{query:'ready\\.\\r\\nlater',regex:true}).matches[0]
  assert.equal(joined.snippet.slice(joined.start,joined.start+joined.length),'ready.  later')
})
import { searchTarget } from '../frontend/search-location.js'

const paragraph = (...runs) => ({type:'paragraph', runs:runs.map(text => ({text}))})
const note = (plain, body = [], extra = {}) => ({id:'one', title:'Notebook', tags:'#meta', plain, body, modified:1, ...extra})
const result = (n, query, flags) => findNotes([n], {query, ...flags}).matches[0]
const hit = (n, query, flags) => searchTarget(n, result(n, query, flags)?.position)

test('cell matches resolve to table addresses in summary order on canvases and in note blocks', () => {
  const first = {id:'first',type:'table',name:'Costs',cells:{B2:'one'}}
  const second = {id:'ledger',type:'table',name:'Budget',cells:{K90:'Цена 😀',B2:'=SUM(C1:C4)',A1:'last'}}
  const elements = [first, {type:'rect',label:'subtotal'}, second]
  const summary = ['Costs','one','subtotal','Budget','Цена 😀','=SUM(C1:C4)','last'].join('\n')
  const board = {version:2, elements}
  const canvas = note(summary, [], {type:'canvas',board})
  const target = {kind:'tableCell',id:'ledger',address:'B2'}
  assert.deepEqual(hit(canvas, 'sum(c1'),target)
  assert.deepEqual(hit(canvas, '😀'),{...target,address:'K90'})
  assert.equal(hit(canvas, 'Budget'),null)
  for (const presentation of [undefined,'drawing']) {
    const drawing = {type:'drawing',presentation,board:presentation ? board : {elements:[second]}}
    const text = presentation ? summary : 'Budget\nЦена 😀\n=SUM(C1:C4)\nlast'
    const n = note('Введение\n'+text+'\nКонец',[paragraph('Введение'),drawing,paragraph('Конец')])
    assert.deepEqual(hit(n, 'sum(c1'),{...target,index:1})
    assert.deepEqual(hit(n, 'last'),{...target,address:'A1',index:1})
    assert.equal(hit({...n,plain:n.plain.replace('Budget','Changed')}, 'last'),null)
  }
})

test('canvas search locates a caption or plain label after other board content', () => {
  const elements = [
    {id:'tab',type:'table',name:'Costs',cells:{A1:'120'}},
    {id:'shape',type:'rect',label:'Готовый проект'},
    {id:'words',type:'text',text:'Stand-alone text'}
  ]
  const n = note('Costs\n120\nГотовый проект\nStand-alone text', [], {type:'canvas',board:{elements}})
  assert.deepEqual(hit(n, 'проект'), {kind:'canvasLabel', id:'shape',start:8,end:14})
  assert.deepEqual(hit(n, 'alone'), {kind:'canvasLabel', id:'words',start:6,end:11})
})

test('canvas search maps a match in formatted text and code to the right text area', () => {
  const body = [paragraph('📁 ', 'пример'), {type:'code', text:'{"name": "example"}'}]
  const text = '📁 пример\n{"name": "example"}'
  const elements = [{type:'ellipse'}, {type:'rect',id:'heading',label:'В начало'}, {type:'text',id:'box',body,text}]
  const n = note('В начало\n' + text, [], {type:'canvas',board:{elements}})
  assert.deepEqual(hit(n,'пример'), {kind:'canvasText',id:'box',match:{kind:'body',ranges:[{index:0,start:3,end:9}]}})
  assert.deepEqual(hit(n,'example'), {kind:'canvasText',id:'box',match:{kind:'body',ranges:[{index:1,start:10,end:17}]}})
  const drawing={type:'drawing',board:{elements}}
  const inline=note('Intro\n'+n.plain,[paragraph('Intro'),drawing])
  assert.deepEqual(hit(inline,'начало'),{kind:'canvasLabel',id:'heading',index:1,start:2,end:8})
  assert.deepEqual(hit(inline,'example'),{...hit(n,'example'),index:1})
})

test('an excerpt near the bottom of a code block maps to the original offsets after rich text and nested tables', () => {
  const prefix = '😀 заголовок'
  const summary = 'Таблица 1\n11\n22'
  const code = '// line\n'.repeat(160) + '  const target = true'
  const blocks = [paragraph('😀 ', 'заголовок'), {type:'drawing', board:{elements:[
    {type:'table', name:'Таблица 1', cells:{A1:'11', A2:'22'}}
  ]}}, {type:'code', text:code}]
  const n = note([prefix, summary, code].join('\n'), blocks, {title:'Target'})
  const m = result(n, 'target')
  const start = code.indexOf('target')
  assert.equal(m.snippet.slice(m.start, m.start + m.length), 'target')
  assert.ok(m.position.start > 1000)
  assert.deepEqual(searchTarget(n, m.position), {kind:'body', ranges:[{index:2, start, end:start + 6}]})
  assert.equal(hit(n, 'Таблица'), null)
})

test('global regex positions map across formatting runs and block separators', () => {
  const n = note('first 😀red\nblue text', [paragraph('first ', '😀', 'red'), paragraph('blue text')])
  assert.deepEqual(hit(n, '😀re.\\nbl.e', {regex:true}), {kind:'body', ranges:[
    {index:0, start:6, end:11}, {index:1, start:0, end:4}
  ]})
  assert.deepEqual(hit(n, '(?=red)', {regex:true}), {kind:'body', ranges:[{index:0,start:8,end:8}]})
  assert.deepEqual(hit(n, '\n'), {kind:'body', ranges:[{index:0,start:11,end:11}]})
})

test('opening a global result in CRLF code lands on the textarea characters', () => {
  const code='a\r\nb\r\n🚀 target', n=note(code,[{type:'code',text:code}])
  const ranges=(query,flags)=>hit(n,query,flags).ranges
  assert.deepEqual(ranges('target'),[{index:0,start:7,end:13}])
  for(const query of ['\\r','\\n','\\r\\n'])
    assert.deepEqual(ranges(query,{regex:true}),[{index:0,start:1,end:2}])
  assert.deepEqual(ranges('(?=\\n)',{regex:true}),[{index:0,start:1,end:1}])
})

test('a visual divider preserves search offsets in ordinary notes and canvas text', () => {
  const body = [paragraph('Intro'), {type:'divider'}, paragraph('Next section')]
  const plain = 'Intro\n\nNext section'
  const target = {kind:'body', ranges:[{index:2,start:0,end:4}]}
  assert.deepEqual(hit(note(plain,body),'next'),target)
  const area = {id:'area',type:'text',body,text:plain}
  assert.deepEqual(hit(note(plain,[],{type:'canvas',board:{elements:[area]}}),'next'),
    {kind:'canvasText',id:'area',match:target})
})

test('plain legacy notes open at the right paragraph and metadata-only results have no body target', () => {
  const n = note('first\n\nlast')
  assert.deepEqual(hit(n, 'last'), {kind:'body', ranges:[{index:2, start:0, end:4}]})
  assert.deepEqual(hit(n, 'book'), {kind:'title',start:4,end:8})
  assert.equal(hit(n, '#meta'), null)
  assert.equal(hit(n, ''), null)
  assert.equal(hit({...n, type:'canvas'}, 'last'), null)
  assert.equal(hit({...n, body:[paragraph('old')]}, 'last'), null)
  assert.equal(searchTarget({...n, title:''}, {field:'title',start:0,end:8}), null)
})

test('literal case folding keeps original UTF-16 offsets before and inside an expanded character', () => {
  const n = note('İ😀x İ')
  assert.deepEqual(result(n, 'x').position, {field:'body',start:3,end:4})
  assert.deepEqual(result(n, 'i\u0307').position, {field:'body',start:0,end:1})
  assert.deepEqual(result(n, '\u0307').position, {field:'body',start:0,end:1})
  assert.deepEqual(result(note('i\u0307'), 'İ').position, {field:'body',start:0,end:2})
  assert.equal(result(n, 'i', {exactCase:true}), undefined)
})

test('the standalone desktop worker sends the same range as the module worker', () => {
  let response
  const self = {postMessage:value=>{response=JSON.parse(JSON.stringify(value))}}
  vm.runInNewContext(searchWorkerSource(), {self})
  const n = note('İ😀x')
  self.onmessage({data:{notes:[n]}})
  self.onmessage({data:{options:{query:'x'}}})
  assert.deepEqual(response.matches[0].position, {field:'body', start:3,end:4})
})

test('a deferred regex compilation error keeps the worker and its corpus usable', () => {
  const responses = [], self = {postMessage:value=>responses.push(value)}
  const context = vm.createContext({self, findNotes})
  vm.runInContext('('+installSearchWorker.toString()+')((notes, options) => { if (options.regex) throw new SyntaxError(); return findNotes(notes, options) })', context)
  self.onmessage({data:{notes:[note('retry succeeds')]}})
  self.onmessage({data:{options:{query:'pattern',regex:true,language:'en'}}})
  self.onmessage({data:{options:{query:'retry'}}})
  assert.equal(responses[0].regexError,'complexity')
  assert.equal(findNotes([], {query:'[',regex:true}).regexError,'syntax')
  assert.equal(responses[1].matches[0].id,'one')
})

test('literal typing matches punctuation and preserves lowercase semantics in mixed Unicode text', () => {
  const n = note('ſs ОΣ [тест].\\ ${x} (1+2)? İ😀İ')
  assert.equal(result(n,'s').position.start,1)
  assert.equal(result(n,'ς').position.start,n.plain.indexOf('Σ'))
  assert.equal(result(n,'σ'),undefined)
  for (const q of ['[ТЕСТ].\\', '${x}', '(1+2)?']) {
    assert.equal(result(n,q).position.start, n.plain.toLowerCase().indexOf(q.toLowerCase()))
  }
  assert.deepEqual(result(n,'😀i\u0307').position,{field:'body',start:n.plain.indexOf('😀'),end:n.plain.length})
  assert.deepEqual(result(note('𐐀'),'𐐨').position,{field:'body',start:0,end:2})
})

test('compact results materialize only the requested preview, preserving offsets and privacy', () => {
  for (const [query,n] of [
    ['#meta', note('no tag in body')], ['notebook', note('first paragraph')],
    ['needle', note('abc '.repeat(80)+'Needle\nnext')], ['', note('recent note')]
  ]) {
    const options = {query, deferSnippets:true}
    const sealed = {...n, id:'private', sealed:'ciphertext'}
    const {matches} = findNotes([sealed,n],options)
    assert.deepEqual(matches.map(m=>m.id),['one'])
    assert.equal(Object.hasOwn(matches[0],'snippet'),false)
    const {snippet,start,length} = result(n,query)
    assert.deepEqual(searchPreview(n,matches[0]),{snippet,start,length})
  }
})

test('occurrence navigation bounds each worker response and continues at the next original offset', () => {
  const n=note('x'.repeat(1_000_000),[],{title:'x x'})
  const opts={query:'x',deferSnippets:true,includeOccurrences:true}
  const matches=findNotes([n],opts).matches
  assert.equal(matches.length,1)
  assert.equal(matches[0].multiple,true)
  assert.equal(JSON.stringify(matches).includes('positions'),false)
  const first=findOccurrencePage(n,opts)
  assert.equal(first.positions.length,32)
  assert.deepEqual(first.next,{field:'body',start:32,end:33})
  const more=findOccurrencePage(n,opts,first.next)
  assert.deepEqual(more.positions[0],first.next)
  assert.equal(more.next.start,64)
  assert.deepEqual(findOccurrencePage(n,opts,{field:'body',start:999999}).positions,[
    {field:'body',start:999999,end:1000000},{field:'title',start:0,end:1},{field:'title',start:2,end:3}])
  assert.deepEqual(findOccurrencePage({...n,sealed:'ciphertext'},opts).positions,[])
})

test('later hits use the same Unicode boundaries and field scope as the search result', () => {
  const n=note('🚀İİ😀',[],{title:'İ'})
  assert.deepEqual(findOccurrencePage(n,{query:'i\u0307'}).positions,[
    {field:'body',start:2,end:3},{field:'body',start:3,end:4},{field:'title',start:0,end:1}])
  assert.deepEqual(findOccurrencePage(n,{query:'(?=.)',regex:true,field:'body'}).positions.map(p=>p.start),[0,2,3,4])
  assert.deepEqual(findOccurrencePage(n,{query:'i',exactCase:true,field:'title'}).positions,[])
  assert.deepEqual(findOccurrencePage(n,{query:'İ',field:'tags'}).positions,[])
})
