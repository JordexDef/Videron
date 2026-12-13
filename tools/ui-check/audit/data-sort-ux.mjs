import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const sortUXCases = {
  async 'editor.data-sort-ux'({page, seed, openNote, primary}) {
    for (const [theme,lang,format] of [['light','en','csv'],['dark','ru','tsv']]) {
      const ru=lang==='ru', separator=format==='csv'?',':'\t';
      const records=[['Product','Price','Batch'],['B','10','Q'],['C','2','Q'],['A','2','Q'],['D','','Q']];
      await page.emulateMedia({colorScheme:theme});
      await seed({areas:[],notes:[{id:'sort',type:'data',title:'Inventory',
        dataLanguage:format,dataText:records.map(row=>row.join(separator)).join('\n'),
        body:[],tags:[],links:[],x:0,y:0}]});
      await selectLanguage(page,lang);
      await openNote('sort');
      await page.getByRole('button',{name:ru?'Таблица':'Table',exact:true}).click();
      const grid=page.getByRole('grid',{name:ru?'Таблица данных':'Data table'});
      const ids=()=>grid.locator('.vd-grid-cell[data-column="0"]').allTextContents();
      const price=grid.getByRole('button',{name:(ru?'Сортировать по столбцу ':'Sort by column ')+'Price',exact:true});
      const product=grid.getByRole('button',{name:(ru?'Сортировать по столбцу ':'Sort by column ')+'Product',exact:true});
      const direction=async (index,order)=>{
        await grid.locator('.vd-grid-heading[data-column="'+index+'"][aria-sort="'+order+'"]').waitFor();
        await page.locator('.vd-grid-root[data-state="ready"]').waitFor();
      };
      await page.mouse.move(8,8);
      await page.waitForFunction(t=>document.documentElement.dataset.theme===t,theme);
      await price.waitFor();
      const affordance=await price.locator('.vd-grid-arrow').evaluate(el=>({
        opacity:Number(getComputedStyle(el).opacity), width:el.getBoundingClientRect().width
      }));
      assert.ok(affordance.opacity>0 && affordance.width>0,'An unsorted heading shows its sort affordance before hover');
      // The worker can skip re-indexing when all keys are equal. That path
      // still has a direction and must leave the order of tied records alone.
      const batch=grid.getByRole('button',{name:(ru?'Сортировать по столбцу ':'Sort by column ')+'Batch',exact:true});
      await batch.click();
      await direction(2,'ascending');
      assert.deepEqual(await ids(),['B','C','A','D']);
      await price.focus();
      await page.keyboard.press('Enter');
      await direction(1,'ascending');
      assert.deepEqual(await ids(),['C','A','B','D']);
      assert.ok(await price.evaluate(el=>el===document.activeElement),'Sorted header keeps keyboard focus');
      await page.keyboard.press('Enter');
      await direction(1,'descending');
      assert.deepEqual(await ids(),['B','C','A','D']);
      // Start a new column at ascending, with only one announced sort direction.
      await product.click();
      await direction(0,'ascending');
      assert.equal(await grid.locator('[aria-sort]').count(),1);
      assert.deepEqual(await ids(),['A','B','C','D']);
      assert.match(await page.locator('.vd-grid-status').innerText(),/Product/);
      await page.keyboard.press(primary+'+z');
      await page.waitForFunction(()=>document.querySelector('.vd-grid-cell')?.textContent==='B');
      assert.deepEqual(await ids(),['B','C','A','D']);
      // The descending pass had restored the original order; undo the other two operations.
      await page.keyboard.press(primary+'+z');
      await page.waitForFunction(()=>document.querySelector('.vd-grid-cell')?.textContent==='C');
      await page.keyboard.press(primary+'+z');
      await page.waitForFunction(()=>document.querySelector('.vd-grid-cell')?.textContent==='B');
      await page.getByRole('button',{name:ru?'Текст':'Text',exact:true}).click();
      assert.deepEqual(await page.locator('.cm-line').allTextContents(),records.map(row=>row.join(separator)));
    }
  }
};
