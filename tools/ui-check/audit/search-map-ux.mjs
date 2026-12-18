import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict'

export const mapSearchUXCases={
  async 'search.map-task-return'({page:p,seed,primary}){
    const body=Array.from({length:96},(_,i)=>({type:'paragraph',listStyle:'task',runs:[{text:'Task '+(i+1)}]}))
    await seed({areas:[],notes:[{id:'tasks',title:'Release checks',body,
      plain:body.map(b=>b.runs[0].text).join('\n'),tags:[],links:[],x:0,y:0}]})
    await p.getByRole('button',{name:'Open tasks',exact:true}).click()
    await p.getByRole('button',{name:'Show more',exact:true}).click()
    const row=p.locator('.workspace-task-link').filter({has:p.getByText('Task 89',{exact:true})})
    await row.focus()
    // WebKit can deliver focus before scrolling the newly appended task into view.
    await p.waitForFunction(el=>{
      const box=el.getBoundingClientRect(),list=el.closest('#list-stage').getBoundingClientRect()
      return box.top>=list.top && box.bottom<=list.bottom
    },await row.elementHandle())
    const scroll=await p.locator('#list-stage').evaluate(el=>el.scrollTop)
    assert.ok(scroll>1000,'The selected task starts far below the first screen')
    await p.keyboard.press(primary+'+Shift+f')
    const query=p.locator('.vs-panel input.query')
    await query.fill('Release checks')
    await p.getByRole('button',{name:'Highlight on map',exact:true}).click()
    await p.locator('#clear-map-search').waitFor()
    await p.locator('#graph').press('Escape')
    await p.locator('.workspace-task-link').first().waitFor()
    assert.equal(await p.locator('.workspace-task-link').count(),96)
    assert.ok(await row.evaluate(el=>el===document.activeElement))
    assert.equal(await p.locator('#list-stage').evaluate(el=>el.scrollTop),scroll)
  },
  async 'search.map-ux'({page:p,seed,primary}){
    for(const [theme,lang,width] of [['light','en',1000],['dark','ru',360]]){
      const ru=lang==='ru',word=ru?'договор':'contract'
      const sections=Array.from({length:42},(_,i)=>'Section '+i)
      sections[3]+=' · '+word;sections[39]+=' · '+word
      const note=(id,title,x,y,paras)=>({id,title,x,y,pinned:true,created:1,modified:1,tags:[],links:[],
        plain:paras.join('\n'),body:paras.map(text=>({type:'paragraph',runs:[{text}]}))})
      await p.setViewportSize({width:1000,height:720})
      await p.emulateMedia({colorScheme:theme})
      await seed({notes:[note('design','Documents',0,0,sections),note('logs','Materials',95,72,['Local '+word]),
        note('ideas','Ideas',-85,70,['Meeting notes'])],areas:[]})
      await selectLanguage(p,lang)
      await p.setViewportSize({width,height:720})
      await p.locator('#search').click()
      const query=p.locator('.vs-panel input.query'),canvas=p.locator('#graph')
      await query.fill(word)
      const next=p.locator('.vs-occurrences').getByRole('button',{name:ru?'Следующее совпадение':'Next match',exact:true})
      await next.click()
      await p.waitForFunction(()=>document.querySelector('.vs-occurrences [role=status]')?.textContent.match(/2\D+2/))
      const show=p.getByRole('button',{name:ru?'Подсветить на карте':'Highlight on map',exact:true})
      await show.click()
      async function expectCount(n){
        await p.waitForFunction(n=>document.querySelector('#map-search-count:not([hidden])')?.textContent.endsWith(' '+n),n)
      }
      await expectCount(2)
      const count=await p.locator('#map-search-count').boundingBox(),clear=await p.locator('#clear-map-search').boundingBox()
      assert.ok(count.x+count.width<=clear.x && clear.x+clear.width<=width,'map result count and close button fit')
      if(width===360)await p.evaluate(()=>{
        window.Worker=class {constructor(){throw new Error('Workers unavailable in this webview')}}
      })
      const box=await canvas.boundingBox(),x=box.x+box.width/2,y=box.y+box.height/2
      await p.mouse.dblclick(x,y)
      const editor=p.locator('.vd-editor'),paragraphs=editor.locator('.ve-text')
      await p.waitForFunction(()=>document.activeElement?.textContent.startsWith('Section 39'))
      await editor.locator('.ve-search-flash i').first().waitFor()
      await p.waitForFunction(()=>{
        const box=document.querySelector('.ve-search-flash i')?.getBoundingClientRect(),scroll=document.activeElement.closest('.ve-scroll')?.getBoundingClientRect()
        return scroll && box?.height>0 && box.top>=scroll.top && box.bottom<=scroll.bottom
      })
      // Remove every hit from this note, then add a hit to an unrelated note.
      await paragraphs.nth(39).fill('Updated later section')
      await paragraphs.nth(3).fill('Updated early section')
      await editor.locator('.ve-head button').first().click()
      await expectCount(1)
      await p.mouse.dblclick(x-85,y+70)
      await paragraphs.first().fill('Revised '+word)
      await editor.locator('.ve-head button').first().click()
      await expectCount(2)
      await p.getByRole('button',{name:ru?/К результатам поиска/:/Back to search results/}).click()
      assert.equal(await query.inputValue(),word)
      await p.waitForFunction(()=>document.querySelectorAll('.vs-results [role=option]').length===2)
      assert.deepEqual((await p.locator('.vs-results [role=option] strong').allTextContents()).sort(),['Ideas','Materials'])
      await query.press('Escape')
      await expectCount(2)
      await canvas.press('Escape')
      await p.locator('#clear-map-search').waitFor({state:'hidden'})
      assert.equal(await p.locator('#actual-size').innerText(),'100%')
      await p.locator('#search').click()
      await p.locator('.vs-filter-toggle').click()
      await p.locator('.vs-panel select.vs-type').selectOption('text')
      await show.click()
      await expectCount(3)
      assert.equal(await p.locator('#map-search-query').innerText(),ru?'Текстовая заметка':'Text note')
      await p.locator('#clear-map-search').click()
    }
  }
}
