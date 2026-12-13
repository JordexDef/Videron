import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const dataViewUXCases = {
  async 'editor.data-view-ux'({page, seed, openNote, primary}) {
    for (const [theme, lang, format] of [['light','en','csv'], ['dark','ru','tsv']]) {
      const ru = lang === 'ru', sep = format === 'tsv' ? '\t' : ',';
      const rows = [
        ['City','Guests'], ['"York, UK"','12'], ['Москва','30'], ['Омск','41']
      ].map(fields=>fields.join(sep));
      const source = rows.join('\r\n'), prose = 'First thought\nAnother thought';
      const note = (id, text) => ({
        id,title:id,type:'data',body:[],plain:'',dataText:text,dataLanguage:'text',x:0,y:0,tags:[],links:[]
      });
      await page.setViewportSize({width:1080,height:740});
      await page.emulateMedia({colorScheme:theme});
      await seed({areas:[],notes:[note('Guests',source),note('Ideas',prose),note('Empty','')]});
      await selectLanguage(page,lang);
      await openNote('Guests');
      await page.waitForFunction(mode=>document.documentElement.dataset.theme===mode,theme);

      const switcher = page.getByRole('group',{name:ru?'Представление данных':'Data view',exact:true});
      const text = switcher.getByRole('button',{name:ru?'Текст':'Text',exact:true});
      const table = switcher.getByRole('button',{name:ru?'Таблица':'Table',exact:true});
      const editor = page.locator('.cm-content');
      const active = control=>control.evaluate(node=>node===document.activeElement);
      assert.equal(await page.locator('.vd-data-format').inputValue(),'text');
      // The switch is also available on a raw, unclassified data note.
      assert.ok(await table.isVisible());
      assert.ok((await text.innerText()).trim() && (await table.innerText()).trim());
      await editor.locator('.cm-line').last().click();
      await page.keyboard.press(primary==='Meta'?'Meta+ArrowRight':'End');
      await page.keyboard.type('0');
      const changed = [...rows.slice(0,-1),rows.at(-1)+'0'];
      assert.deepEqual(await editor.locator('.cm-line').allTextContents(),changed);
      for (const width of [360,1080]) {
        await page.setViewportSize({width,height:740});
        assert.equal(await text.getAttribute('aria-pressed'),'true');
        const origin = await table.boundingBox(), tools=page.locator('.vd-data-bar');
        const barBefore = await tools.boundingBox();
        const narrow = width < 450;
        const more = tools.getByRole('button',{name:narrow ? (ru?'Ещё':'More') : (ru?'Строки':'Lines'),exact:true});
        await more.press('Enter');
        const menu=tools.getByRole('menu');
        await page.keyboard.press('End');
        const last=narrow ? (ru?'Вставить файл…':'Insert file…') : (ru?'Обрезать пробелы по краям':'Trim surrounding whitespace');
        assert.ok(await active(menu.getByRole('menuitem',{name:last,exact:true})));
        const rect=await menu.boundingBox();
        assert.ok(rect.x>=0 && rect.x+rect.width<=width,'The actions menu is clipped');
        await page.keyboard.press('Escape');
        assert.ok(await active(more));
        await text.focus(); await page.keyboard.press('Tab');
        assert.ok(await active(table));
        await page.keyboard.press('Enter');
        await page.getByRole('gridcell',{name:'410',exact:true}).waitFor();
        assert.ok(await page.getByRole('gridcell',{name:'York, UK',exact:true}).isVisible());
        assert.equal(await page.locator('.vd-data-format').inputValue(),format);
        assert.equal(await table.getAttribute('aria-pressed'),'true');
        const target = await table.boundingBox(), barAfter = await tools.boundingBox();
        assert.ok(Math.abs(target.x-origin.x)<=1 && Math.abs(target.y-origin.y)<=1,'View controls move on toggling');
        assert.ok(Math.abs(barAfter.height-barBefore.height)<=1,
          `${lang} ${width}px toolbar changes height: ${barBefore.height} → ${barAfter.height}`);
        await text.press('Space');
        assert.ok(await active(editor));
        assert.deepEqual(await editor.locator('.cm-line').allTextContents(),changed);
      }

      await page.keyboard.press(primary+'+z');
      assert.deepEqual(await editor.locator('.cm-line').allTextContents(),rows);
      await page.keyboard.press(primary+'+Shift+z');
      await page.locator('.ve-data-editor .ve-head button').first().click();
      const libraryKey='videron.library.v1';
      await page.waitForFunction(({key,expected})=>
        JSON.parse(localStorage.getItem(key)).spaces.personal.notes.find(n=>n.id==='Guests')?.dataText===expected,
        {key:libraryKey,expected:changed.join('\r\n')});
      await openNote('Ideas');
      await table.press('Enter');
      const chooser=page.getByRole('menu',{name:ru?'Разделитель столбцов':'Column separator'});
      const comma=chooser.getByRole('menuitem',{name:ru?'Запятая (CSV)':'Comma (CSV)',exact:true});
      const tab=chooser.getByRole('menuitem',{name:ru?'Табуляция (TSV)':'Tab (TSV)',exact:true});
      assert.ok(await comma.isVisible() && await tab.isVisible());
      assert.ok(await page.locator('.cm-content').isVisible());
      await page.keyboard.press('Escape');
      assert.ok(await active(table));
      assert.equal(await page.locator('.vd-data-format').inputValue(),'text');
      assert.equal(await page.locator('.vd-grid-root').count(),0);
      assert.deepEqual(await editor.locator('.cm-line').allTextContents(),prose.split('\n'));
      await table.press('Enter'); await page.keyboard.press('End');
      assert.ok(await active(tab)); await page.keyboard.press('Enter');
      await page.getByRole('gridcell',{name:'Another thought',exact:true}).waitFor();
      assert.equal(await page.locator('.vd-data-format').inputValue(),'tsv');
      await page.locator('.ve-data-editor .ve-head button').first().click();
      await openNote('Empty');
      await table.press('Enter');
      await comma.click();
      await page.getByRole('button',{name:ru?'Ввести данные':'Enter data',exact:true}).click();
      const mixed = 'key,value\tx\na,b\tc';
      await page.keyboard.insertText(mixed);
      await table.click();
      await page.waitForFunction(()=>document.querySelector('.vd-grid-cell[data-column="1"]')?.textContent==='b\tc');
      await page.locator('.vd-data-format').selectOption('tsv');
      await page.getByRole('gridcell',{name:'a,b',exact:true}).waitFor();
      assert.equal(await table.getAttribute('aria-pressed'),'true');
      await text.press('Enter');
      assert.deepEqual(await editor.locator('.cm-line').allTextContents(), mixed.split('\n'));
    }
  }
};
