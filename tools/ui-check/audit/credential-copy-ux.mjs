import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const credentialCopyUXCases = {
  async 'editor.credential-copy-ux'({page}) {
    const sample={resource:'Example site',login:'demo.user',password:'sample:code'};
    for (const [theme,language,width] of [['light','en',1024],['dark','ru',360]]) {
      const ru=language==='ru';
      await page.setViewportSize({width:1024,height:740});
      await page.emulateMedia({colorScheme:theme});
      await selectLanguage(page,language);
      await page.waitForFunction(t=>document.documentElement.dataset.theme===t,theme);
      await page.evaluate(async entry=>{
        const {openEditor}=await import('/editor.js');
        window.credentialWrites=[];
        window.runtime={...window.runtime,ClipboardSetText:async text=>{
          if (window.denyCredentialCopy) return false;
          window.credentialWrites.push(text);
          return true;
        }};
        const entries=Array.from({length:18},(_,i)=>i ? {...entry,resource:'Site '+i} : entry);
        openEditor({note:{id:'credential-copy',title:'Draft',tags:[],links:[],
          body:[{type:'credentials',entries}]},isProtected:()=>true,onChange(){}});
      },sample);
      await page.setViewportSize({width,height:740});
      const editor=page.locator('.vd-editor');
      const entries=editor.locator('.ve-credential-entry');
      const row=entries.first();
      const button=name=>row.getByRole('button',{name,exact:true});
      const login=button(ru?'Скопировать логин':'Copy login');
      const password=button(ru?'Скопировать пароль':'Copy password');
      const pair=button(ru?'Скопировать логин:пароль':'Copy login:password');
      const show=button(ru?'Показать пароль':'Show password');
      const secret=row.getByLabel(ru?'Пароль':'Password',{exact:true});
      const status=editor.locator('.ve-credential-status');
      assert.equal(await pair.innerText(),ru?'Логин:пароль':'Login:password');
      assert.equal(await secret.getAttribute('type'),'password');
      for (const action of [login,password,show,pair]) {
        const box=await action.boundingBox();
        assert.ok(box && box.x>=0 && box.x+box.width<=width && box.width>=24 && box.height>=24);
      }
      if(width===360){
        const [left,right]=await Promise.all([login.boundingBox(),password.boundingBox()]);
        assert.ok(Math.abs(left.x-right.x)<1,'Field copy uses the same position in both mobile rows');
      }
      await login.focus();await login.press('Enter');
      await status.filter({hasText:ru?'Логин скопирован':'Login copied'}).waitFor({state:'attached'});
      assert.equal(await row.locator('.is-copied').count(),1);
      await show.click();
      assert.equal(await secret.getAttribute('type'),'text');
      await button(ru?'Скрыть пароль':'Hide password').click();
      assert.equal(await secret.getAttribute('type'),'password');
      await show.click();
      await row.getByLabel(ru?'Логин':'Login',{exact:true}).click();
      assert.equal(await secret.getAttribute('type'),'password','Leaving the password field masks it within the same row');
      await show.click();
      await password.click();
      assert.equal(await secret.getAttribute('type'),'password');
      assert.ok(await password.evaluate(b=>b.classList.contains('is-copied')));
      assert.equal(await row.locator('.is-copied').count(),1);
      assert.equal(await status.textContent(),ru?'Пароль скопирован':'Password copied');
      await page.evaluate(()=>{window.denyCredentialCopy=true});
      await pair.click();
      await status.filter({hasText:ru?'Не удалось скопировать':'Could not copy'}).waitFor();
      assert.ok(await status.evaluate(el=>el.classList.contains('is-error') && el.getBoundingClientRect().height>12));
      assert.ok(await row.locator('.ve-credential-status.is-error').evaluate(el=>el.getBoundingClientRect().bottom<=innerHeight),
        'Clipboard failures are visible beside the clicked account in a long list');
      assert.equal(await row.locator('.is-copied').count(),0);
      assert.ok(!(await status.textContent()).includes(sample.password));
      await entries.nth(1).getByLabel(ru?'Логин':'Login',{exact:true}).focus();
      assert.equal(await status.textContent(),'');
      await page.evaluate(()=>{window.denyCredentialCopy=false});
      await pair.click();
      assert.deepEqual(await page.evaluate(()=>window.credentialWrites),[sample.login,sample.password,sample.login+':'+sample.password]);
      assert.equal(await status.textContent(),ru?'Логин и пароль скопированы':'Login and password copied');
      assert.ok(await status.evaluate(el=>!el.classList.contains('is-error') && el.getBoundingClientRect().height<=1));
      await row.locator('.is-copied').waitFor({state:'detached'});
      await editor.getByRole('button',{name:ru?'К карте':'Back to map',exact:true}).click();
      await editor.waitFor({state:'hidden'});
    }
  }
};
