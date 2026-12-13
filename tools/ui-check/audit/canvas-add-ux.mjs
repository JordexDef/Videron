import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const addUXCases = {
  async 'board.canvas-add-ux'({page, seed, openNote}) {
    for (const [theme, lang] of [['light','en'], ['dark','ru']]) {
      await page.setViewportSize({width:1024,height:740});
      await page.emulateMedia({colorScheme:theme});
      await seed({areas:[], notes:[{id:'empty',title:'Sketch',type:'canvas',body:[],
        board:{version:2,elements:[]},x:0,y:0,tags:[],links:[]}]});
      await selectLanguage(page,lang);
      await openNote('empty');
      const ru = lang === 'ru';
      const tools = page.getByRole('group',{name:ru?'Инструменты холста':'Canvas tools',exact:true});
      const button = name => tools.getByRole('button',{name,exact:true});
      const text = button(ru?'Текст':'Text'), draw = button(ru?'Рисовать':'Draw'), table = button(ru?'Таблица':'Table');
      const more = button(ru?'Инструменты рисования':'Drawing tools');
      const stage = page.locator('.vb-stage').first();
      const tool = () => stage.locator('..').getAttribute('data-tool');
      await page.waitForFunction(mode=>document.documentElement.dataset.theme===mode,theme);
      for (const width of [1024,390,360]) {
        await page.setViewportSize({width,height:740});
        for (const button of [text,draw,table]) {
          assert.equal((await button.innerText()).trim(), await button.getAttribute('aria-label'));
          assert.ok(await button.locator('span').evaluate(s=>s.getBoundingClientRect().width>0));
        }
        const size = await tools.evaluate(n=>({height:n.getBoundingClientRect().height,width:n.clientWidth,scroll:n.scrollWidth}));
        assert.ok(size.height<=36 && size.scroll<=size.width+1,lang+' '+width+' '+JSON.stringify(size));
        await more.focus();
        await page.keyboard.press('ArrowDown');
        const menu=tools.getByRole('menu');
        assert.equal(await menu.getByRole('menuitemradio').count(),6);
        const box=await menu.boundingBox();
        assert.ok(box.x>=0 && box.y>=0 && box.x+box.width<=width && box.y+box.height<=740);
        await page.keyboard.press('End');
        assert.ok(await menu.getByRole('menuitemradio',{name:ru?'Ластик':'Eraser'}).evaluate(n=>n===document.activeElement));
        await page.keyboard.press('Escape');
        assert.ok(await more.evaluate(n=>n===document.activeElement));
        assert.equal(await menu.isVisible(),false);
      }

      // Drawing is continuous; pressing the same visible button exits pen mode.
      await page.setViewportSize({width:1024,height:740});
      await draw.click();
      assert.equal(await tool(),'pen');
      const box = await stage.boundingBox(), x = box.x+box.width*.3, y = box.y+box.height*.32;
      await page.mouse.move(x,y);await page.mouse.down();await page.mouse.move(x+55,y+25,{steps:7});await page.mouse.up();
      assert.equal(await page.locator('.vb-objects > .vb-object').count(),1);
      assert.equal(await tool(),'pen');
      await draw.click();
      assert.equal(await tool(),'select');

      // Activate the named shape with the keyboard, then place it on the canvas.
      await more.focus();await page.keyboard.press('Enter');
      await page.keyboard.press('Home');await page.keyboard.press('Enter');
      assert.equal(await tool(),'rect');
      await page.mouse.move(x+100,y);await page.mouse.down();await page.mouse.move(x+170,y+45,{steps:5});await page.mouse.up();
      assert.equal(await page.locator('.vb-objects > .vb-object').count(),2);
      assert.equal(await tool(),'select');
      await more.click();
      await page.keyboard.press('Delete');
      assert.equal(await page.locator('.vb-objects > .vb-object').count(),2,'Menu focus protects the selection');
      await page.keyboard.press('Escape');

      await text.focus();await page.keyboard.press('Enter');
      assert.equal(await tool(),'text');
      await page.keyboard.press('Enter');
      await page.keyboard.insertText('First idea');
      assert.equal(await page.locator('.vb-rich-item .ve-text').first().textContent(),'First idea');
      await table.click();
      await page.keyboard.type('42');
      await page.keyboard.press('Enter');
      assert.equal(await page.locator('.vt-cell[data-vt-addr="A1"] .vt-value').innerText(),'42');
      const back = page.locator('.ve-canvas-editor > .ve-head button').first();
      await back.click();await openNote('empty');
      assert.equal(await page.locator('.vb-objects > .vb-object').count(),4);
      assert.equal(await page.locator('.vt-cell[data-vt-addr="A1"] .vt-value').innerText(),'42');
    }
  }
};
