import {after,before,describe,it} from 'node:test'
import assert from 'node:assert/strict'
import {chromium,webkit} from 'playwright-core'
import {serveFrontend} from './serve-frontend.mjs'

let host
before(async()=>{host=await serveFrontend()})
after(()=>host?.close())

for(const engine of [chromium,webkit])describe('data table navigation in '+engine.name(),()=>{
  let browser
  before(async()=>{browser=await engine.launch()})
  after(()=>browser?.close())
  for(const [format,theme] of [['csv','light'],['tsv','dark']]){
    it(format+' keeps a distant cell visible after editing its source',async t=>{
      const sep=format==='csv'?',':'\t'
      const line=i=>[i,'"<'+i+sep+'\r\nline>"',2,3,4,5,6,'value '+i].join(sep)
      const dataText='A,B,C,D,E,F,G,H'.replaceAll(',',sep)+'\r\n'+Array.from({length:400},(_,i)=>line(i)).join(format==='csv'?'\r\n':'\n')
      const note={id:'data',title:'Records',type:'data',dataText,dataLanguage:format,plain:'',tags:[],links:[],body:[],x:0,y:0}
      const library={version:1,active:'personal',spaces:{personal:{notes:[note],areas:[]}},plugins:[],view:{manualLayout:true}}
      const page=await browser.newPage({colorScheme:theme,reducedMotion:'reduce',viewport:{width:980,height:680},
        storageState:{cookies:[],origins:[{origin:host.origin,localStorage:[{name:'videron.library.v1',value:JSON.stringify(library)}]}]}})
      const errors=[]
      page.on('pageerror',err=>errors.push(err.stack))
      t.after(async()=>{await page.close();assert.deepEqual(errors,[])})
      page.setDefaultTimeout(5000)
      await page.goto(host.origin)
      await page.locator('.tree-note-link[data-note-id=data]').click()
      const table=page.locator('[data-data-view=table]')
      const grid=page.locator('.vd-grid-scroll[aria-busy=false]')
      const active=page.locator('.vd-grid-active')
      const input=page.locator('.vd-grid-input')
      await table.click()
      await grid.press('Control+End')
      await active.filter({hasText:'value 399'}).waitFor()
      await page.locator('.vd-grid-edit').click()
      await page.locator('.cm-content').waitFor()
      await page.keyboard.insertText('Edited')
      await table.click()
      await grid.waitFor()
      assert.deepEqual(await active.allTextContents(),['Edited'])
      await page.keyboard.press('F2')
      assert.equal(await input.inputValue(),'Edited')
      await input.fill('Discard me')
      await input.press('Escape')
      await page.keyboard.press('Control+z')
      await grid.waitFor()
      assert.deepEqual(await active.allTextContents(),['value 399'])
      await page.keyboard.press('Control+Shift+z')
      await grid.waitFor()
      assert.deepEqual(await active.allTextContents(),['Edited'])
      const header=page.locator('.vd-grid-first-row')
      await header.uncheck()
      await grid.locator('.vd-grid-heading[data-column="7"]').waitFor()
      assert.deepEqual(await active.allTextContents(),['Edited'])
      assert.equal(await grid.locator('.vd-grid-number.vd-grid-current').textContent(),'401')
      await header.check()
      await grid.locator('.vd-grid-heading[data-column="7"]').waitFor()
      assert.equal(await grid.locator('.vd-grid-number.vd-grid-current').textContent(),'400')
      assert.equal(await grid.locator('.vd-grid-heading.vd-grid-current').getAttribute('data-column'),'7')
      await grid.press('F2')
      assert.equal(await input.inputValue(),'Edited')
      await input.press('Escape')
      await page.locator('.vd-grid-edit').click()
      await page.locator('.cm-content').waitFor()
      await page.keyboard.press('Control+Home')
      await page.keyboard.press('ArrowDown')
      await page.keyboard.press('ArrowRight')
      await page.keyboard.press('ArrowRight')
      await table.click()
      await grid.waitFor()
      assert.deepEqual(await active.allTextContents(),['<0'+sep+' ↵ line>'])
      assert.equal(await grid.evaluate(el=>el.scrollTop),0)
      await grid.evaluate(el=>{el.scrollTop=el.scrollHeight})
      await grid.locator('.vd-grid-row[data-record="400"]').waitFor()
      await header.uncheck()
      await grid.locator('.vd-grid-heading').first().waitFor()
      assert.ok(await grid.evaluate(el=>el.scrollTop>1000))
    })
  }
})
