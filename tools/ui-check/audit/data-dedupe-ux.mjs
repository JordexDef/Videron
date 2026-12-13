import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const dataDedupeUXCases = {
  async 'editor.data-dedupe-ux'({page, seed, openNote, primary}) {
    for (const [theme, language, format] of [['light','en','csv'], ['dark','ru','tsv']]) {
      await page.emulateMedia({colorScheme:theme});
      const ru = language==='ru', separator = format==='csv'?',':'\t';
      const records = [
        ['id','team','note'], ['1','A','first'], ['1','B','other'], ['1','A','later'],
        ['"1"','A','"first"'], ['2','A','last']
      ];
      await seed({areas:[],notes:[{id:'records',title:'Records',type:'data',body:[],
        dataLanguage:format,dataText:records.map(row=>row.join(separator)).join('\n'),x:0,y:0,tags:[],links:[]}]});
      await selectLanguage(page,language);
      await openNote('records');
      await page.waitForFunction(mode=>document.documentElement.dataset.theme===mode,theme);
      const btn = name=>page.getByRole('button',{name,exact:true});
      await btn(ru?'Таблица':'Table').click();
      const launcher = btn(ru?'Удалить дубликаты…':'Remove duplicates…');
      const scope = page.getByRole('combobox',{name:ru?'Сравнивать':'Compare',exact:true});
      const apply = btn(ru?'Удалить дубликаты':'Remove duplicates');
      const rowValues = ()=>page.getByRole('gridcell').allTextContents();
      const readyRows = async rows=>{
        await page.waitForFunction(rows=>document.querySelector('.vd-grid-root[data-state=ready] [role=grid]')?.getAttribute('aria-rowcount')===String(rows+1),rows);
      };
      await readyRows(5);
      const original=await rowValues();
      assert.equal(original.length,15);
      assert.equal(await page.locator('.vd-grid-keybox:visible').count(),0);
      await launcher.focus();
      await page.keyboard.press('Enter');
      assert.equal(await scope.inputValue(),'all');
      assert.ok(await scope.evaluate(el=>el===document.activeElement));
      assert.ok(await page.getByText(ru?'Из совпадающих строк останется первая.':'The first matching row is kept.',{exact:true}).isVisible());
      await apply.click();
      await readyRows(4);
      assert.deepEqual(await rowValues(),[...records[1],...records[2],...records[3],...records[5]]);
      await page.keyboard.press(primary+'+z');
      await readyRows(5);
      assert.deepEqual(await rowValues(),original);

      await launcher.click();
      await scope.selectOption('keys');
      assert.equal(await apply.isDisabled(),true);
      await btn(ru?'Текст':'Text').click();
      await btn(ru?'Таблица':'Table').click();
      await launcher.click();
      assert.equal(await scope.inputValue(),'keys');
      assert.equal(await apply.isDisabled(),true,'Returning from the text must not broaden an empty column selection');
      const key=name=>page.getByRole('checkbox',{name:(ru?'Сравнивать по столбцу ':'Compare duplicates by column ')+name,exact:true});
      await key('id').focus();
      await page.keyboard.press('Space');
      await page.locator('.vd-grid-key-choice').filter({hasText:'team'}).click();
      assert.equal(await apply.isEnabled(),true);
      assert.equal(await page.locator('.vd-grid-key-summary').textContent(),'id, team');
      assert.deepEqual(await rowValues(),original,'Choosing keys cannot sort or change the source');
      await page.keyboard.press('Escape');
      assert.equal(await launcher.getAttribute('aria-expanded'),'false');
      assert.ok(await launcher.evaluate(el=>el===document.activeElement));
      await launcher.click();
      await apply.click();
      await readyRows(3);
      await page.getByText((ru?'Удалено повторов: ':'Duplicates removed: ')+'2',{exact:true}).waitFor();
      assert.deepEqual(await rowValues(),[...records[1],...records[2],...records[5]]);
      await launcher.click();
      await apply.click();
      await page.getByText(ru?'Дубликатов нет':'No duplicates',{exact:true}).waitFor();
      await page.keyboard.press(primary+'+z');
      await readyRows(5);
      assert.deepEqual(await rowValues(),original,'A no-op must not create another undo step');
    }

    const header=Array.from({length:24},(_,i)=>'Field '+(i+1));
    const dataText=[header,header.map((_,i)=>i),header.map((_,i)=>i+1)].map(row=>row.join(',')).join('\n');
    await seed({areas:[],notes:[{id:'wide',title:'Wide CSV',type:'data',body:[],
      dataLanguage:'csv',dataText,x:0,y:0,tags:[],links:[]}]});
    await openNote('wide');
    const btn=name=>page.getByRole('button',{name,exact:true});
    const scope=page.getByRole('combobox',{name:'Compare',exact:true});
    const launcher=btn('Remove duplicates…');
    await btn('Table').click();
    await launcher.click();
    await scope.selectOption('keys');
    await page.getByRole('checkbox',{name:'Compare duplicates by column Field 1',exact:true}).check();
    const scroller=page.getByRole('grid');
    await scroller.focus();
    await page.keyboard.press(primary+'+ArrowRight');
    await page.getByRole('checkbox',{name:'Compare duplicates by column Field 24',exact:true}).check();
    await btn('Text').click();
    await btn('Table').click();
    await launcher.click();
    assert.equal(await page.locator('.vd-grid-key-summary').textContent(),'Field 1, Field 24',
      'Returning at the right edge must still identify the offscreen key by its column name');
    await btn('Text').click();
    await page.locator('.cm-content').focus();
    await page.keyboard.insertText('New ');
    await btn('Table').click();
    await launcher.click();
    assert.equal(await scope.inputValue(),'keys','Editing the source must not silently switch duplicate removal to comparing all columns');
    assert.ok(await btn('Remove duplicates').isDisabled(),'Choose new keys after the column layout may have changed');
  }
};
