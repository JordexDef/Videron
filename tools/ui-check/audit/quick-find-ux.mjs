import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const quickFindUXCases = {
  async 'editor.quick-find-ux'({page, seed, openNote, primary}) {
    for (const [theme, language, width] of [['light','en',1024], ['dark','ru',360]]) {
      const ru = language === 'ru';
      const body = Array.from({length:24}, (_,i) => ({
        type:'paragraph', id:'entry-'+i, created:1700000000000-i*60000,
        runs:[{text:'Log '+i+' · '}, ...(i===1 || i===20 ? [{text:'Blue',bold:true},{text:'bird',italic:true}] : [{text:'Clear skies'}])]
      }));
      await page.setViewportSize({width:1024,height:640});
      await page.emulateMedia({colorScheme:theme});
      await seed({areas:[],notes:[{id:'journal',type:'quick',title:'Journal',body,
        plain:body.map(b=>b.runs.map(r=>r.text).join('')).join('\n'),x:0,y:0,tags:[],links:[]}]});
      await selectLanguage(page,language);
      await openNote('journal');
      await page.setViewportSize({width,height:640});
      await page.waitForFunction(t=>document.documentElement.dataset.theme===t,theme);
      const tools = page.locator('.ve-quick-tools');
      const add = tools.getByRole('button',{name:ru?'Добавить запись':'Add entry',exact:true});
      const find = tools.getByRole('button',{name:ru?'Найти запись':'Find entry',exact:true});
      assert.ok((await add.innerText()).trim(),'Add entry has a visible label');
      assert.ok((await find.innerText()).trim(),'The local entry search has a visible label');
      assert.ok(await tools.evaluate(n=>n.scrollWidth<=n.clientWidth && n.offsetHeight<=46));
      await find.click();
      const panel = page.getByRole('search',{name:ru?'Поиск по заметке':'Find in note',exact:true});
      const query = panel.getByRole('textbox',{name:ru?'Найти':'Find',exact:true});
      assert.ok(await query.evaluate(input=>input===document.activeElement));
      await query.fill('bluebird');
      const counter = panel.locator('.nf-count');
      const active = page.locator('.ve-quick-entry.is-find-current');
      async function expectHit(id,position) {
        await page.waitForFunction(expected=>document.querySelector('.nf-count')?.textContent===expected,position);
        assert.equal(await active.getAttribute('data-entry-id'),'entry-'+id);
        await page.waitForFunction(()=>{
          const hit=document.querySelector('.ve-find-current i')?.getBoundingClientRect();
          const bar=document.querySelector('.note-find').getBoundingClientRect();
          const list=document.querySelector('.ve-quick-editor .ve-scroll').getBoundingClientRect();
          const time=document.querySelector('.ve-quick-entry.is-find-current time')?.getBoundingClientRect();
          return hit && time && time.top>=list.top && hit.top>=bar.bottom && hit.top>=list.top && hit.bottom<=list.bottom;
        });
      }
      await expectHit(1,'1 / 2');
      await query.press('Enter');
      await expectHit(20,'2 / 2');
      await query.press('Shift+Enter');
      await expectHit(1,'1 / 2');
      await panel.locator('[data-find-action=next]').click();
      await expectHit(20,'2 / 2');
      await query.press('Escape');
      assert.ok(!await panel.isVisible());
      assert.equal(await page.evaluate(()=>document.activeElement.dataset.entryId),'entry-20');
      assert.equal(await page.evaluate(()=>getSelection().toString()),'Bluebird');
      assert.equal(await active.count(),0);
      assert.equal(await tools.getByRole('button',{name:ru?'Отменить':'Undo',exact:true}).isDisabled(),true,
        'Reading and finding entries must not normalize untouched runs into an edit');
      await page.keyboard.press(primary+'+f');
      assert.equal(await query.inputValue(),'Bluebird');
      await query.fill('no matching entry');
      await page.waitForFunction(expected=>document.querySelector('.nf-count')?.textContent===expected,ru?'Совпадений нет':'No matches');
      assert.equal(await active.count(),0);
      assert.equal(await counter.innerText(),ru?'Совпадений нет':'No matches');
      await query.press('Escape');
      assert.equal(await page.locator('.ve-quick-entry-text[data-entry-id="entry-20"] strong').count()+
        await page.locator('.ve-quick-entry-text[data-entry-id="entry-20"] b').count(),1);
      await find.click();
      await query.fill('bluebird');
      await page.waitForFunction(()=>document.querySelector('.nf-count')?.textContent.endsWith('/ 2'));
      const editedId=await active.getAttribute('data-entry-id');
      await query.press('Escape');
      await page.keyboard.type('Robin');
      const edited=page.locator('.ve-quick-entry-text[data-entry-id="'+editedId+'"]');
      assert.match(await edited.textContent(),/Robin$/);
      await page.keyboard.press(primary+'+z');
      assert.match(await edited.textContent(),/Bluebird$/);
    }
  }
};
