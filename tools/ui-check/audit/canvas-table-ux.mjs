import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const tableUXCases = {
  async 'board.canvas-table-ux'({page, primary, seed, openNote}) {
    for (const [theme, language] of [['light','en'], ['dark','ru']]) {
      await page.emulateMedia({colorScheme:theme});
      await seed({areas:[],notes:[{id:'canvas',title:'Inventory',type:'canvas',x:0,y:0,
        body:[],tags:[],links:[],board:{version:2,elements:[]}}]});
      await selectLanguage(page,language);
      await openNote('canvas');
      await page.waitForFunction(mode=>document.documentElement.dataset.theme===mode,theme);
      await page.getByTitle(language === 'en' ? 'Add table' : 'Добавить таблицу',{exact:true}).click();
      const table=page.locator('.vt-table'), object=page.locator('.vb-object[data-kind=table]');
      const cell=address=>table.locator('[data-vt-addr="'+address+'"]');
      const formula=table.locator('.vt-editor');
      const origin=()=>object.evaluate(el=>[parseFloat(el.style.left),parseFloat(el.style.top)]);
      await page.keyboard.type('21');
      await formula.press('Enter');
      await cell('B2').dblclick();
      await formula.fill('=A1*2');

      // Start moving before pressing Enter, as when repositioning a table mid-edit.
      const before=await origin();
      const grip=table.locator('.vt-grip');
      const box=await grip.boundingBox();
      await page.mouse.move(box.x+box.width/2,box.y+box.height/2);
      await page.mouse.down();
      await page.mouse.move(box.x+box.width/2+74,box.y+box.height/2+49,{steps:9});
      await page.mouse.up();
      const after=await origin();
      assert.notDeepEqual(after,before);
      assert.equal(await cell('B2').locator('.vt-value').innerText(),'42');
      await page.keyboard.press(primary+'+z');
      assert.deepEqual(await origin(),before);
      assert.equal(await cell('B2').locator('.vt-value').innerText(),'42');
      await page.keyboard.press(primary+'+Shift+z');
      assert.deepEqual(await origin(),after);
      await grip.click();
      await page.keyboard.press('Enter');
      assert.equal(await formula.inputValue(),'=A1*2');
      await formula.press('Escape');
      await page.keyboard.press('Escape');
      await page.getByRole('button',{name:language==='en'?'Edit cell':'В ячейку',exact:true}).click();
      assert.equal(await formula.inputValue(),'=A1*2');
      await formula.press('End');
      await page.keyboard.type('+1');
      await formula.press('Enter');
      assert.equal(await cell('B2').locator('.vt-value').innerText(),'43');

      // Tab to the title grip, select the whole object and nudge it without a drag.
      await page.keyboard.press('Escape');
      await table.focus();
      await page.keyboard.press('Tab');
      assert.ok(await grip.evaluate(el=>el===document.activeElement));
      await page.keyboard.press('Space');
      await page.keyboard.press('ArrowRight');
      assert.deepEqual(await origin(),[after[0]+1,after[1]]);
      await table.focus();
      await page.keyboard.press('Enter');
      assert.equal(await formula.getAttribute('aria-label'),(language==='en'?'Cell contents ':'Содержимое ячейки ')+'B3');
      await formula.press('Escape');
      await page.locator('.vd-editor .ve-head > button').first().click();
      await openNote('canvas');
      assert.equal(await cell('A1').locator('.vt-value').innerText(),'21');
      assert.equal(await cell('B2').locator('.vt-value').innerText(),'43');
    }
  }
};
