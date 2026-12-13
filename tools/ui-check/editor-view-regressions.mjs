import {after,before,describe,it} from 'node:test'
import assert from 'node:assert/strict'
import {chromium,webkit} from 'playwright-core'
import {serveFrontend} from './serve-frontend.mjs'

let host
before(async()=>{host=await serveFrontend()})
after(()=>host?.close())
const paragraph=text=>({type:'paragraph',runs:[{text}]})
const rows=Array.from({length:80},(_,i)=>({...paragraph('Line '+i+' material'),id:'b'+i,created:100-i}))
const sheet={id:'sheet',type:'table',x:10,y:15,w:450,h:240,rows:10,cols:5,cells:{B2:'example'}}
const note=(id,fields)=>({id,title:id,created:1,modified:1,x:0,y:0,tags:[],links:[],plain:'',body:[],...fields})
const active=(p,id)=>p.locator('.note-tab[data-note-id="'+id+'"] .note-tab-open[aria-pressed=true]')
const settle=p=>p.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))))
async function switchTab(p,id){
  await p.locator('.note-tab[data-note-id="'+id+'"] .note-tab-open').click()
  await active(p,id).waitFor()
  await settle(p)
}
async function roundtrip(p){
  await switchTab(p,'Scratch')
  await switchTab(p,'Working')
}
async function reopenLast(p){
  await p.locator('.note-tab[data-note-id="Working"] .note-tab-close').click()
  await p.locator('.note-tab').waitFor({state:'detached'})
  await p.keyboard.press('Control+Shift+t')
  await active(p,'Working').waitFor()
  await settle(p)
}

for(const engine of [chromium,webkit])describe('editor tab positions in '+engine.name(),()=>{
  let browser
  before(async()=>{browser=await engine.launch()})
  after(()=>browser?.close())
  async function start(t,fields,{single=false}={}){
    const notes=[note('Scratch',{body:[paragraph('Other tab')]}),note('Working',fields)]
    const library={version:1,active:'personal',spaces:{personal:{notes,areas:[]}},plugins:[],view:{manualLayout:true}}
    const p=await browser.newPage({colorScheme:engine===chromium?'dark':'light',reducedMotion:'reduce',
      viewport:{width:1160,height:750},storageState:{cookies:[],origins:[{origin:host.origin,localStorage:[
        {name:'videron.library.v1',value:JSON.stringify(library)}, {name:'videron.interface-language.v1',value:'en'}
      ]}]}})
    const errors=[]
    p.on('pageerror',err=>errors.push(err.stack))
    t.after(async()=>{await p.close();assert.deepEqual(errors,[])})
    p.setDefaultTimeout(5000)
    await p.goto(host.origin)
    if(!single){
      await p.locator('.tree-note-link[data-note-id="Scratch"]').click()
      await active(p,'Scratch').waitFor()
      await p.keyboard.press('Escape')
    }
    await p.locator('.tree-note-link[data-note-id="Working"]').click()
    await active(p,'Working').waitFor()
    return p
  }

  for(const type of ['text','quick'])it(type+' restores the selected word and scroll position for editing',async t=>{
    const p=await start(t,{type,body:rows})
    const row=p.locator('.ve-text').nth(57)
    await row.scrollIntoViewIfNeeded()
    await row.evaluate(el=>{
      el.focus({preventScroll:true})
      getSelection().setBaseAndExtent(el.firstChild,7,el.firstChild,5)
    })
    await settle(p)
    const offset=()=>p.locator('.ve-scroll').evaluate(el=>el.scrollTop)
    const before=await offset()
    assert.ok(before>300)
    await roundtrip(p)
    assert.equal(await p.evaluate(()=>getSelection().toString()),'57')
    assert.equal(await p.evaluate(()=>getSelection().focusOffset),5)
    assert.ok(Math.abs(before-await offset())<2)
    await p.keyboard.insertText('NEW')
    assert.equal(await row.textContent(),'Line NEW material')
    await p.keyboard.press('Control+z')
    assert.equal(await row.textContent(),'Line 57 material')
  })

  it('Ctrl+Shift+T restores the last closed text tab with the original caret and scroll',async t=>{
    const p=await start(t,{body:rows},{single:true})
    const row=p.locator('.ve-text').nth(63)
    await row.scrollIntoViewIfNeeded()
    await row.evaluate(el=>{
      el.focus({preventScroll:true})
      getSelection().collapse(el.firstChild,7)
    })
    await settle(p)
    const before=await p.locator('.ve-scroll').evaluate(el=>el.scrollTop)
    await reopenLast(p)
    assert.ok(Math.abs(before-await p.locator('.ve-scroll').evaluate(el=>el.scrollTop))<2)
    await p.keyboard.insertText('!')
    assert.equal(await row.textContent(),'Line 63! material')
  })

  it('Ctrl+Shift+T restores the last closed CSV tab in table mode at the selected record',async t=>{
    const dataText='Key,Value\n'+Array.from({length:400},(_,i)=>i+',Record '+i).join('\n')
    const p=await start(t,{type:'data',dataText,dataLanguage:'csv'},{single:true})
    await p.locator('[data-data-view=table]').click()
    const grid=p.locator('.vd-grid-scroll[aria-busy=false]')
    await grid.getByRole('button',{name:'Sort by column Key'}).click()
    await grid.locator('[aria-sort=ascending]').waitFor()
    await grid.press('Control+End')
    await grid.press('ArrowUp')
    const target=p.locator('.vd-grid-active').filter({hasText:'Record 398'})
    await target.waitFor()
    const offset=await grid.evaluate(el=>el.scrollTop)
    await reopenLast(p)
    await target.waitFor()
    assert.equal(await grid.locator('[aria-sort=ascending]').count(),1)
    assert.equal(await grid.evaluate(el=>el.scrollTop),offset)
    await p.keyboard.press('ArrowLeft')
    assert.equal(await p.locator('.vd-grid-active').textContent(),'398')
  })

  it('ordinary notes restore an inline spreadsheet and its selected cells',async t=>{
    const p=await start(t,{body:[paragraph('Before'),{type:'drawing',board:{version:2,elements:[sheet]}}]})
    await p.locator('[data-vt-addr="B2"]').click()
    await p.keyboard.press('Shift+ArrowRight')
    await roundtrip(p)
    assert.deepEqual(await p.locator('.vt-selected').evaluateAll(cells=>cells.map(c=>c.dataset.vtAddr)),['B2','C2'])
  })

  it('canvas restores a manually positioned camera and selected object',async t=>{
    const board={version:2,elements:[{id:'one',type:'rect',x:-10,y:100,w:160,h:90,stroke:'#ce8049',fill:'#92becd',lineWidth:3}]}
    const p=await start(t,{type:'canvas',board})
    const stage=p.locator('.vb-stage')
    await p.locator('.vb-object[data-kind=rect]').click()
    const camera=()=>p.locator('.vb-world').evaluate(el=>el.style.transform)
    const initial=await camera()
    await stage.hover({position:{x:100,y:120}})
    await p.mouse.wheel(0,-110)
    await p.waitForFunction(value=>document.querySelector('.vb-world').style.transform!==value,initial)
    await settle(p)
    const transformed=await camera()
    await roundtrip(p)
    assert.equal(await camera(),transformed)
    await p.keyboard.press('Delete')
    assert.equal(await p.locator('.vb-object[data-kind=rect]').count(),0)
  })

  for(const dataLanguage of ['csv','tsv'])it(dataLanguage+' restores the table view and a distant active cell',async t=>{
    const sep=dataLanguage==='csv'?',':'\t'
    const dataText='Key'+sep+'Value\n'+Array.from({length:5600},(_,i)=>i+sep+'Record '+i).join('\n')
    const p=await start(t,{type:'data',dataText,dataLanguage})
    await p.locator('[data-data-view=table]').click()
    const grid=p.locator('.vd-grid-scroll[aria-busy=false]')
    await grid.waitFor()
    await grid.press('Control+End')
    const last=p.locator('.vd-grid-active').filter({hasText:'Record 5599'})
    await last.waitFor()
    const offset=await grid.evaluate(el=>el.scrollTop)
    assert.ok(offset>10000)
    await roundtrip(p)
    await last.waitFor()
    assert.equal(await grid.evaluate(el=>el.scrollTop),offset)
    await p.keyboard.press('ArrowLeft')
    assert.equal(await p.locator('.vd-grid-active').textContent(),'5599')
  })

  it('code without edits restores its cursor and scroll without adding undo history',async t=>{
    const dataText=Array.from({length:3000},(_,i)=>'message_'+i+' = '+i).join('\n')
    const p=await start(t,{type:'data',dataText,dataLanguage:'python'})
    await p.locator('.cm-content').press('Control+End')
    await p.keyboard.press('Shift+ArrowLeft')
    await p.waitForFunction(()=>document.querySelector('.cm-scroller').scrollTop>1000)
    await settle(p)
    const top=()=>p.locator('.cm-scroller').evaluate(el=>el.scrollTop)
    const before=await top()
    await roundtrip(p)
    assert.ok(Math.abs(before-await top())<2)
    await p.keyboard.insertText('X')
    const last=p.locator('.cm-line').last()
    assert.equal(await last.textContent(),'message_2999 = 299X')
    await p.keyboard.press('Control+z')
    assert.equal(await last.textContent(),'message_2999 = 2999')
  })
})
