import {after,before,describe,it} from 'node:test'
import assert from 'node:assert/strict'
import {chromium,webkit} from 'playwright-core'
import {serveFrontend} from './serve-frontend.mjs'

let host
before(async()=>{host=await serveFrontend()})
after(()=>host?.close())
const block={id:'entry',created:1,type:'paragraph',runs:[{text:'Draft'}]}
const cases=[
  ['text','.ve-content .ve-text',{body:[block]}],
  ['quick','.ve-quick-entry-text',{body:[block]}],
  ['canvas','.vb-text',{board:{version:2,elements:[
    {id:'label',type:'text',x:0,y:0,w:180,h:48,fontSize:18,text:'Draft'}
  ]}}],
  ['data','.cm-content',{dataText:'Draft',dataLanguage:'text'}]
]
// Opacity and hit testing matter here. A visually hidden toolbar still
// occupies a box and therefore matches Playwright's :visible selector.
async function panels(p,shown){
  await p.waitForFunction(show=>{
    const nodes=document.querySelectorAll('.note-tabs-bar,body>.vd-editor>.ve-head,body>.vd-editor>.ve-under-head')
    return nodes.length===3 && [...nodes].every(node=>{
      const style=getComputedStyle(node)
      return style.opacity===(show?'1':'0') && (style.pointerEvents!=='none')===show
    })
  },shown)
}

for(const engine of [chromium,webkit])describe('focus mode in '+engine.name(),()=>{
  let browser
  before(async()=>{browser=await engine.launch()})
  after(()=>browser?.close())
  for(const [type,selector,fields] of cases)it(type+' keeps edits and focus, reveals controls, and closes Find before the mode',async t=>{
    const note={type,id:'current',title:'Current',created:1,modified:1,x:0,y:0,tags:[],links:[],plain:'Draft',body:[],...fields}
    const library={version:1,active:'personal',spaces:{personal:{notes:[note],areas:[]}},plugins:[],view:{manualLayout:true}}
    const p=await browser.newPage({colorScheme:engine===chromium?'light':'dark',reducedMotion:'reduce',
      viewport:{width:1160,height:750},storageState:{cookies:[],origins:[{origin:host.origin,localStorage:[
        {name:'videron.library.v1',value:JSON.stringify(library)}, {name:'videron.interface-language.v1',value:'en'}
      ]}]}})
    const errors=[]
    p.on('pageerror',err=>errors.push(err.stack))
    t.after(async()=>{await p.close();assert.deepEqual(errors,[])})
    p.setDefaultTimeout(4500)
    await p.goto(host.origin)
    await p.locator('.tree-note-link[data-note-id=current]').click()
    const field=p.locator(selector),button=p.locator('.tab-reading-mode')
    const focused=()=>field.evaluate(el=>el===document.activeElement)
    const text=()=>field.evaluate(el=>el.value??el.textContent)
    await field.focus()
    await p.keyboard.press('End')
    await p.keyboard.insertText('1')
    await p.keyboard.press('F8')
    await panels(p,false)
    assert.ok(await focused())
    const position=await field.boundingBox()
    await p.mouse.move(380,3)
    await panels(p,true)
    assert.deepEqual(await field.boundingBox(),position,'The floating controls must not move the document')
    await p.mouse.move(380,480)
    await panels(p,false)
    assert.ok(await focused())
    await p.keyboard.insertText('2')
    await p.keyboard.press('Escape')
    await panels(p,true)
    assert.equal(await button.getAttribute('aria-pressed'),'false')
    assert.ok(await focused())
    await button.click()
    await panels(p,false)
    assert.ok(await focused())
    await p.keyboard.insertText('3')
    assert.equal(await text(),'Draft123')
    await p.keyboard.press('Control+f')
    const find=p.locator(type==='data'?'.cm-search input[name=search]':'.note-find .nf-input').first()
    await find.waitFor()
    await find.fill('Draft')
    await p.keyboard.press('Escape')
    assert.equal(await button.getAttribute('aria-pressed'),'true','Esc should leave the editor in focus mode')
    await find.waitFor({state:'hidden'})
    await p.keyboard.press('Escape')
    await panels(p,true)
    assert.equal(await button.getAttribute('aria-pressed'),'false')
    assert.equal(await text(),'Draft123')
  })
})
