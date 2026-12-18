import assert from 'node:assert/strict';
import {after, before, describe, it} from 'node:test';
import {chromium, webkit} from 'playwright-core';
import {serveFrontend} from './serve-frontend.mjs';

let host;
before(async () => { host = await serveFrontend(); });
after(() => host?.close());

async function openAccounts(browser, t, colorScheme) {
  const page = await browser.newPage({colorScheme, reducedMotion:'reduce',
    viewport:{width:colorScheme==='dark' ? 390 : 1120, height:730}});
  const errors = [];
  page.on('pageerror', err => errors.push(err.message));
  t.after(async () => { await page.close(); assert.deepEqual(errors, []); });
  page.setDefaultTimeout(5000);
  await page.addInitScript(() => {
    localStorage.setItem('videron.interface-language.v1','en');
    window.writes=[];
    window.runtime = {ClipboardSetText:async text => { window.writes.push(text); return true; }};
    Object.defineProperty(navigator,'clipboard',{value:undefined});
  });
  await page.goto(host.origin);
  await page.waitForFunction(t=>document.documentElement.dataset.theme===t,colorScheme);
  await page.evaluate(async () => {
    const {openEditor} = await import('/editor.js');
    const entries = ['Apple','Pear','Kiwi'].map(resource =>
      ({resource,login:resource+'User',password:'sample-'+resource}));
    openEditor({note:{id:'qa-accounts',title:'Accounts',links:[],tags:[],
      body:[{type:'credentials',entries},{type:'paragraph',runs:[{text:'Contact'}]}]},
      isProtected:()=>true,onChange(){},onClose(){}});
  });
  const block = page.locator('.ve-credentials');
  await block.waitFor();
  const entries = block.locator('.ve-credential-entry');
  const visible = block.locator('.ve-credential-entry:visible');
  const search = block.getByRole('searchbox');
  await search.fill('PearUser');
  assert.equal(await visible.count(),1);
  return {page, block, entries, visible, search};
}

for (const engine of [chromium, webkit]) describe(engine.name(), () => {
  let browser;
  before(async () => { browser = await engine.launch(); });
  after(() => browser?.close());
  for (const theme of ['dark','light']) {
    it(theme+' · undo immediately after removing the last matching account',async t=>{
      const {page, entries, visible} = await openAccounts(browser,t,theme);
      await visible.getByRole('button',{name:'Remove entry'}).click();
      assert.equal(await entries.count(),2);
      assert.equal(await visible.count(),0);
      await page.keyboard.press('Control+z');
      assert.equal(await entries.count(),3);
      const restored = entries.nth(1).getByLabel('Password',{exact:true});
      assert.equal(await restored.inputValue(),'sample-Pear');
      assert.equal(await restored.getAttribute('type'),'password');
      await page.keyboard.press('Control+Shift+z');
      assert.equal(await entries.count(),2);
    });

    it(theme+' · Escape hides the password, then clears the filter before leaving the editor',async t=>{
      const {page, block, visible, search} = await openAccounts(browser,t,theme);
      await search.press('Enter');
      const show = visible.locator('.ve-credential-reveal');
      await show.click();
      assert.equal(await show.getAttribute('aria-pressed'),'true');
      await page.keyboard.press('Escape');
      assert.equal(await block.isVisible(),true);
      assert.equal(await show.getAttribute('aria-pressed'),'false');
      assert.equal(await visible.getByLabel('Password',{exact:true}).getAttribute('type'),'password');
      assert.equal(await search.inputValue(),'PearUser');
      await page.keyboard.press('Escape');
      assert.equal(await visible.count(),3);
      assert.equal(await search.inputValue(),'');
      await page.keyboard.press('Escape');
      await block.waitFor({state:'hidden'});
    });

    it(theme+' · a renamed match can still copy its login before it leaves the results',async t=>{
      const {page, visible, search} = await openAccounts(browser,t,theme);
      await visible.getByLabel('Login',{exact:true}).fill('NewAlias');
      await visible.getByRole('button',{name:'Copy login',exact:true}).click();
      assert.deepEqual(await page.evaluate(()=>window.writes),['NewAlias']);
      await search.focus();
      assert.equal(await visible.count(),0);
    });

    it(theme+' · typing in the filter retains native text undo after deletion',async t=>{
      const {page, entries, visible, search} = await openAccounts(browser,t,theme);
      await visible.getByRole('button',{name:'Remove entry'}).click();
      await page.keyboard.press('Enter');
      assert.equal(await search.inputValue(),'');
      await search.pressSequentially('Kiwi');
      await search.press('Control+z');
      assert.notEqual(await search.inputValue(),'Kiwi');
      assert.equal(await entries.count(),2);
    });

    it(theme+' · a renamed match does not move the next action out from under the pointer',async t=>{
      const {page, visible, search} = await openAccounts(browser,t,theme);
      await search.fill('User');
      await visible.first().getByLabel('Login',{exact:true}).fill('NewAlias');
      await visible.nth(1).getByRole('button',{name:'Copy login',exact:true}).click();
      assert.deepEqual(await page.evaluate(()=>window.writes),['PearUser']);
    });

    it(theme+' · emptying the search field with one account left does not steal focus',async t=>{
      const {page, entries, visible, search} = await openAccounts(browser,t,theme);
      await visible.getByRole('button',{name:'Remove entry'}).click();
      await search.fill('Kiwi');
      await visible.getByRole('button',{name:'Remove entry'}).click();
      assert.equal(await entries.count(),1);
      await search.selectText();
      await search.press('Backspace');
      assert.ok(await search.isVisible());
      await page.keyboard.type('Apple');
      assert.equal(await search.inputValue(),'Apple');
      await search.selectText();
      await search.press('Backspace');
      const resource = visible.getByLabel('Resource',{exact:true});
      await resource.focus();
      assert.equal(await resource.inputValue(),'Apple');
      assert.ok(await search.isHidden());
    });
  }
});
