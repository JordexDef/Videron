import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const credentialAddUXCases = {
  async 'editor.credential-add-ux'({page}) {
    for (const [theme,language,width] of [['light','en',1024],['dark','ru',360]]) {
      const ru = language === 'ru';
      await page.setViewportSize({width:1024,height:700});
      await page.emulateMedia({colorScheme:theme});
      await selectLanguage(page,language);
      await page.waitForFunction(t=>document.documentElement.dataset.theme===t,theme);
      // Start with an already unlocked note. windows-credentials exercises the actual password dialog.
      await page.evaluate(async () => {
        const {openEditor} = await import('/editor.js');
        openEditor({note:{id:'credential-add',title:'Draft',body:[],links:[],tags:[]},
          isProtected:()=>true,manageProtection:()=>true,onChange(){}});
      });
      await page.setViewportSize({width,height:700});
      const editor = page.locator('.vd-editor');
      const button = (parent,name) => parent.getByRole('button',{name,exact:true});
      await button(editor,ru?'Вставить':'Insert').click();
      const title = ru?'Логины и пароли':'Logins and passwords';
      await page.getByRole('menuitem',{name:title,exact:true}).click();
      const block = page.getByRole('region',{name:title,exact:true});
      const entries = block.locator('.ve-credential-entry');
      const field = (row,key) => entries.nth(row).locator('[data-credential-field="'+key+'"]');
      const add = button(block,ru?'Добавить учётную запись':'Add account');
      const focused = locator => locator.evaluate(el=>document.activeElement===el);
      assert.equal(await entries.count(),1);
      assert.ok(await focused(field(0,'resource')));
      await page.mouse.move(1,1);
      const {x,y,width:buttonWidth,height} = await add.boundingBox();
      assert.ok(x>=0 && x+buttonWidth<=width && y>=0 && y+height<=700);
      assert.ok(await add.evaluate(el=>{
        const box=el.getBoundingClientRect();
        return el.contains(document.elementFromPoint(box.x+box.width/2,box.y+box.height/2));
      }),'Add account is actionable before hover');
      await add.click();
      assert.equal(await entries.count(),1,'Repeated add reuses the blank row');
      assert.ok(await focused(field(0,'resource')));
      await field(0,'resource').fill('Example');
      await field(0,'resource').press('Enter');
      assert.ok(await focused(field(0,'login')));
      await field(0,'login').press('Enter');
      assert.ok(await focused(field(0,'password')));
      await field(0,'password').press('Enter');
      assert.ok(await focused(add));
      await add.press('Enter');
      assert.ok(await focused(field(1,'resource')));
      assert.equal(await field(0,'resource').inputValue(),'Example','A partially filled account is retained');
      await field(0,'password').press('Enter');
      assert.ok(await focused(field(1,'resource')),'Editing an earlier password keeps the keyboard in its part of the list');
      await add.click();
      assert.equal(await entries.count(),2);
      assert.ok(await focused(field(1,'resource')));
      await button(editor,ru?'К карте':'Back to map').click();
      await editor.waitFor({state:'hidden'});
    }
  }
};
