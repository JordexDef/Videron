import {after,before,describe,it} from 'node:test'
import assert from 'node:assert/strict'
import {chromium,webkit} from 'playwright-core'
import {serveFrontend} from './serve-frontend.mjs'

let host
before(async()=>{host=await serveFrontend()})
after(()=>host?.close())
const paragraph=text=>({type:'paragraph',runs:[{text}]})
const cell=(p,address,id='sheet')=>p.locator('[data-table-id="'+id+'"] [data-vt-addr="'+address+'"]')
const value=(p,address)=>cell(p,address).locator('.vt-value').textContent()
const selected=p=>p.locator('.vt-selected').evaluateAll(cells=>cells.map(c=>c.dataset.vtAddr))
const clipboard=(p,type,initial={})=>p.evaluate(({type,initial})=>{
  const clipboardData=new DataTransfer()
  for(const [name,value] of Object.entries(initial))clipboardData.setData(name,value)
  const event=new Event(type,{bubbles:true,cancelable:true})
  Object.defineProperty(event,'clipboardData',{value:clipboardData})
  if(document.activeElement.dispatchEvent(event))throw new Error('Unhandled '+type)
  return Object.fromEntries([...clipboardData.types].map(name=>[name,clipboardData.getData(name)]))
},{type,initial})

for(const engine of [chromium,webkit])describe('embedded sheets in '+engine.name(),()=>{
  let browser
  before(async()=>{browser=await engine.launch()})
  after(()=>browser?.close())
  for(const colorScheme of ['light','dark'])describe(colorScheme,()=>{
    async function start(t,otherSheet=false){
      const sheet={id:'sheet',type:'table',name:'Sheet',x:10,y:15,w:450,h:240,rows:4,cols:4,
        cells:{A1:'1',B1:'2',C1:'3',A2:'4',B2:'5',C2:'6'}}
      const body=[paragraph('Before'),{type:'drawing',board:{version:2,elements:[sheet]}},paragraph('After')]
      if(otherSheet)body.push({type:'drawing',board:{version:2,elements:[
        {...sheet,id:'prices',name:'Prices',rows:2,h:130,cells:{A1:'20',B1:'40'}}
      ]}})
      const note={id:'Working',title:'Working',created:1,modified:1,x:0,y:0,tags:[],links:[],plain:'',body}
      const library={version:1,active:'personal',spaces:{personal:{notes:[note],areas:[]}},plugins:[],view:{manualLayout:true}}
      const p=await browser.newPage({colorScheme,reducedMotion:'reduce',viewport:{width:1160,height:750},
        storageState:{cookies:[],origins:[{origin:host.origin,localStorage:[
          {name:'videron.library.v1',value:JSON.stringify(library)}, {name:'videron.interface-language.v1',value:'en'}
        ]}]}})
      const errors=[]
      p.on('pageerror',err=>errors.push(err.stack))
      t.after(async()=>{await p.close();assert.deepEqual(errors,[])})
      p.setDefaultTimeout(4000)
      await p.goto(host.origin)
      await p.locator('.tree-note-link[data-note-id="Working"]').click()
      assert.equal(await p.locator('html').getAttribute('data-theme'),colorScheme)
      return p
    }

    it('keeps focus and disjoint columns after undoing a cut',async t=>{
      const p=await start(t)
      await p.locator('[data-vt-col="0"]').click()
      await p.locator('[data-vt-col="2"]').click({modifiers:['ControlOrMeta']})
      const original=await selected(p)
      assert.deepEqual(original,['A1','C1','A2','C2','A3','C3','A4','C4'])
      const data=await clipboard(p,'cut')
      assert.equal(data['text/plain'],'1\t3\n4\t6\n\t\n\t')
      assert.equal(await value(p,'A1'),'')
      assert.equal(await value(p,'B1'),'2')
      await p.keyboard.press('ControlOrMeta+z')
      assert.equal(await value(p,'A1'),'1')
      assert.deepEqual(await selected(p),original)
      assert.equal((await clipboard(p,'copy'))['text/plain'],data['text/plain'])
    })

    it('undoes formula reference picks individually without leaving the edit',async t=>{
      const p=await start(t)
      await cell(p,'D2').click()
      await p.keyboard.press('F2')
      const field=p.locator('.vt-editor')
      await field.fill('=SUM(')
      await cell(p,'A1').click()
      await cell(p,'B1').dragTo(cell(p,'C2'))
      assert.equal(await field.inputValue(),'=SUM(A1,B1:C2')
      const ink=await p.locator('.vt-formula-ink [data-vt-color]').evaluateAll(tokens=>tokens.map(el=>{
        const style=getComputedStyle(el)
        return {line:style.textDecorationLine,color:style.textDecorationColor}
      }))
      assert.deepEqual(ink.map(s=>s.line),['underline','underline'])
      assert.notEqual(ink[0].color,ink[1].color)
      await p.keyboard.press('ControlOrMeta+z')
      assert.equal(await field.inputValue(),'=SUM(A1')
      await p.keyboard.press('ControlOrMeta+z')
      assert.equal(await field.inputValue(),'=SUM(')
      await p.keyboard.press('ControlOrMeta+Shift+z')
      await p.keyboard.press('ControlOrMeta+Shift+z')
      assert.equal(await field.inputValue(),'=SUM(A1,B1:C2')
      await p.keyboard.insertText(')')
      await p.keyboard.press('Enter')
      assert.equal(await value(p,'D2'),'17')
      await p.keyboard.press('ControlOrMeta+z')
      assert.equal(await value(p,'D2'),'')
    })

    it('can undo a range picked from another table in the middle of a formula',async t=>{
      const p=await start(t,true)
      await cell(p,'D1').click()
      await p.keyboard.press('F2')
      const field=p.locator('.vt-editor')
      await field.fill('=SUM(A1)+3')
      await field.evaluate(el=>el.setSelectionRange(5,7))
      await cell(p,'A1','prices').dragTo(cell(p,'B1','prices'))
      assert.equal(await field.inputValue(),"=SUM('Prices'::A1:B1)+3")
      await p.keyboard.press('ControlOrMeta+z')
      assert.equal(await field.inputValue(),'=SUM(A1)+3')
      await p.keyboard.press('ControlOrMeta+Shift+z')
      await p.keyboard.press('Enter')
      assert.equal(await value(p,'D1'),'63')
    })

    it('keeps multiline cells intact on Tab, editing, copy and undo',async t=>{
      const p=await start(t)
      await cell(p,'C3').click()
      await clipboard(p,'paste',{'text/plain':'"first\nsecond"\t"third\r\nfourth"'})
      assert.equal(await value(p,'C3'),'first\nsecond')
      await p.keyboard.press('F2')
      await p.keyboard.press('Tab')
      assert.equal(await value(p,'C3'),'first\nsecond')
      assert.deepEqual(await selected(p),['D3'])
      await p.keyboard.press('F2')
      await p.keyboard.insertText('!')
      await p.keyboard.press('Enter')
      await cell(p,'D3').click()
      assert.equal((await clipboard(p,'copy'))['text/plain'],'"third\r\nfourth!"')
      await p.keyboard.press('ControlOrMeta+z')
      assert.equal(await value(p,'D3'),'third\r\nfourth')
    })
  })
})
