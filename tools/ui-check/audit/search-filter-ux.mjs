import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict'

export const filterUXCases = {
  async 'search.filters-ux'({page,seed}) {
    const note=(id,title,text,type)=>({id,title,type,plain:text,body:[{type:'paragraph',runs:[{text}]}],tags:[],links:[],modified:9,created:9,x:0,y:0})
    for (const [theme,language,width] of [['light','en',1024],['dark','ru',360]]) {
      const ru=language==='ru'
      const text=note('tag','Inventory','Manual mentions valve. Project: #valve.')
      text.tags=['valve']
      await page.setViewportSize({width:1100,height:720})
      await page.emulateMedia({colorScheme:theme})
      await seed({areas:[],notes:[
        text,note('title','Valve plan','Body without the term'),note('quick','Operations','Check the valve twice.','quick'),
        {...note('data','Codes','','data'),dataText:'valve,value\ncode,357',dataLanguage:'csv'},
        {...note('private','','','quick'),body:[],sealed:'opaque'}
      ]})
      await selectLanguage(page,language)
      await page.setViewportSize({width,height:720})
      await page.locator('#search').click()
      const panel=page.locator('.vs-panel'),q=panel.locator('.query'),status=panel.locator('.vs-status')
      const toggle=panel.getByRole('button',{name:ru?'Фильтры':'Filters',exact:true})
      const clear=panel.getByRole('button',{name:ru?'Сбросить фильтры':'Clear filters',exact:true})
      const field=panel.getByRole('combobox',{name:ru?'Где искать':'Search in',exact:true})
      const type=panel.getByRole('combobox',{name:ru?'Тип заметки':'Note type',exact:true})
      const found=async titles=>page.waitForFunction(expected=>{
        const out=document.querySelector('.vs-results')
        return out && !out.inert && JSON.stringify([...out.querySelectorAll('[role=option] strong')].map(n=>n.textContent).sort())===JSON.stringify(expected)
      },[...titles].sort())
      await found(['Inventory','Valve plan','Operations','Codes'])
      assert.match(await status.textContent(),ru?/Недавно изменённые/:/Recently edited/)
      assert.equal(await toggle.getAttribute('aria-expanded'),'false')
      await q.fill('valve');await found(['Inventory','Valve plan','Operations','Codes'])
      await toggle.click()
      await field.selectOption('title');await found(['Valve plan'])
      await field.selectOption('body');await found(['Inventory','Operations','Codes'])
      await type.selectOption('data');await found(['Codes'])
      await toggle.click()
      assert.equal(await field.isVisible(),false)
      assert.match(await panel.locator('.vs-filter-description').innerText(),ru?/В тексте.*Данные/:/Note contents.*Data/)
      await q.press('Enter')
      await page.locator('.vd-editor').waitFor()
      await page.locator('.vd-editor .ve-head button').first().click()
      await q.waitFor()
      assert.equal(await q.inputValue(),'valve')
      assert.equal(await toggle.getAttribute('aria-expanded'),'false')
      await found(['Codes'])
      await clear.click()
      assert.equal(await q.inputValue(),'valve')
      await found(['Inventory','Valve plan','Operations','Codes'])
      await toggle.click();await field.selectOption('tags')
      await found(['Inventory'])
      await q.press('Enter')
      const hit=page.locator('.ve-search-flash i').first()
      await hit.waitFor()
      assert.equal(await page.evaluate(()=>{
        const range=document.createRange(),selection=getSelection(),field=document.activeElement
        range.selectNodeContents(field);range.setEnd(selection.anchorNode,selection.anchorOffset)
        return field.textContent.slice(range.toString().length)
      }),'#valve.')
      await page.locator('.vd-editor .ve-head button').first().click();await q.waitFor()
      assert.equal(await field.inputValue(),'tags')
      await clear.click();await q.fill('')
      await type.selectOption('quick')
      await found(['Operations'])
      assert.equal(await panel.locator('.vs-map-action').isEnabled(),true)
      await type.selectOption('canvas');await found([])
      assert.equal(await panel.locator('.vs-map-action').isEnabled(),false)
      const close=panel.getByRole('button',{name:ru?'Закрыть поиск':'Close search',exact:true})
      await close.press('Shift+Tab')
      assert.equal(await clear.evaluate(n=>n===document.activeElement),true)
      await page.keyboard.press('Tab')
      assert.equal(await close.evaluate(n=>n===document.activeElement),true)
      await clear.click();await found(['Inventory','Valve plan','Operations','Codes'])
      const box=await panel.boundingBox()
      assert.ok(box.x>=0 && box.x+box.width<=width)
      await q.press('Escape')
    }
  }
}
