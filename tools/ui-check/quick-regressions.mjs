import assert from 'node:assert/strict';
import {after, before, describe, it} from 'node:test';
import {chromium, webkit} from 'playwright-core';
import {serveFrontend} from './serve-frontend.mjs';

const libraryKey = 'videron.library.v1';
let host;
before(async () => { host = await serveFrontend(); });
after(() => host?.close());

async function openQuick(browser, t, colorScheme, locked = false) {
  const note = {id:'q', title:'Quick', type:'quick', x:0, y:0, pinned:true, tags:[], links:[], created:1, modified:1,
    plain:'Task\nTask', body:[0,1].map(i => ({id:'entry-'+i, type:'paragraph', created:1000-i, runs:[{text:'Task'}]}))};
  const stored = locked ? {...note, title:'', body:[], plain:'', sealed:'test-envelope'} : note;
  const library = {version:1, active:'personal', spaces:{personal:{areas:[], notes:[stored]}}, plugins:[], view:{manualLayout:true}};
  const page = await browser.newPage({colorScheme, reducedMotion:'reduce',
    storageState:{cookies:[], origins:[{origin:host.origin, localStorage:[
      {name:libraryKey, value:JSON.stringify(library)}, {name:'videron.interface-language.v1', value:'en'}
    ]}]}});
  t.after(() => page.close());
  page.setDefaultTimeout(5000);
  if (locked) await page.addInitScript(({key, note}) => {
    const events = new Map();
    window.runtime = {EventsOn:(name, callback) => events.set(name, callback)};
    window.simulateSessionLock = () => events.get('videron:session-lock')();
    window.go = {main:{App:{
      EnableCloseGuard(){}, ConsumeSessionLock:() => false, TakeResumeNote:() => '',
      Load:() => localStorage.getItem(key), Save:raw => localStorage.setItem(key,raw),
      IsProjectProtected:() => false, UnlockNote:() => JSON.stringify(note), LockNote(){}
    }}};
  }, {key:libraryKey, note});
  await page.goto(host.origin);
  await page.locator('.tree-note-link[data-note-id=q]').click();
  if (locked) {
    await page.locator('.vault-dialog input[type="password"]').fill('fixture-only');
    await page.getByRole('button', {name:'Unlock', exact:true}).click();
  }
  await page.locator('.ve-quick-entry-text').first().waitFor();
  assert.equal(await page.locator('html').getAttribute('data-theme'), colorScheme);
  return page;
}

async function savedEntries(page, expected) {
  await page.waitForFunction(({key, expected}) => {
    const body = JSON.parse(localStorage.getItem(key)).spaces.personal.notes[0].body;
    return JSON.stringify(body.map(entry => [entry.id, entry.runs.map(r => r.text).join('')])) === JSON.stringify(expected);
  }, {key:libraryKey, expected});
}

for (const engine of [chromium, webkit]) describe(engine.name(), () => {
  let browser;
  before(async () => { browser = await engine.launch(); });
  after(() => browser?.close());
  for (const theme of ['light', 'dark']) {
    it(theme+' · Enter creates a usable final line and preserves consecutive line breaks', async t => {
      const page = await openQuick(browser, t, theme);
      const field = page.locator('.ve-quick-entry-text').first();
      await field.click();
      await page.keyboard.press('End');
      await page.keyboard.press('Enter');
      await page.keyboard.type('x');
      await page.keyboard.press('Backspace');
      await savedEntries(page, [['entry-0','Task\n'], ['entry-1','Task']]);
      await page.keyboard.type('second');
      await page.keyboard.press('Enter');
      await page.keyboard.press('Shift+Enter');
      await page.keyboard.type('fourth');
      await savedEntries(page, [['entry-0','Task\nsecond\n\nfourth'], ['entry-1','Task']]);
      await page.reload();
      await page.locator('.tree-note-link[data-note-id=q]').click();
      assert.equal(await field.textContent(), 'Task\nsecond\n\nfourth');
    });

    it(theme+' · replace in selection follows the entry ID when identical entries swap places', async t => {
      const page = await openQuick(browser, t, theme);
      const mac = await page.evaluate(() => /Mac|iPhone|iPad|iPod/i.test(navigator.userAgentData?.platform || navigator.platform));
      await page.locator('.ve-quick-entry-text').first().click();
      await page.keyboard.press('End');
      await page.keyboard.press('Shift+Home');
      await page.keyboard.press(mac ? 'Meta+Alt+f' : 'Control+h');
      const panel = page.locator('.note-find');
      await panel.locator('[data-find-action=scope]').click();
      assert.equal(await panel.locator('input').first().inputValue(), 'Task');
      await panel.locator('input').last().fill('Done');
      await page.locator('.ve-quick-grip').first().press('ArrowDown');
      await panel.locator('[data-find-action=replaceAll]').click();
      await savedEntries(page, [['entry-1','Task'], ['entry-0','Done']]);
      await page.locator('.ve-quick-entry').last().getByRole('button',{name:'Delete entry'}).click();
      await panel.locator('input').first().fill('Task');
      assert.ok(await panel.locator('[data-find-action=replaceAll]').isDisabled());
      await savedEntries(page, [['entry-1','Task']]);
    });

    it(theme+' · Escape offers a choice for a protected draft and locking always clears it', async t => {
      const page = await openQuick(browser, t, theme, true);
      const add = page.locator('.ve-quick-tools').getByRole('button',{name:'Add entry', exact:true});
      const input = page.locator('.quick-capture-input');
      const prompt = page.locator('.quick-capture-decision');
      await add.click();
      await input.fill('Ephemeral entry');
      await input.press('Escape');
      await prompt.getByRole('button', {name:'Continue editing'}).click();
      assert.equal(await input.inputValue(),'Ephemeral entry');
      await page.locator('.ve-head-title').press('Escape');
      await prompt.waitFor();
      await page.keyboard.press('Escape');
      assert.equal(await input.inputValue(),'Ephemeral entry');
      await input.press('Escape');
      await prompt.getByRole('button', {name:'Discard', exact:true}).click();
      await input.waitFor({state:'detached'});
      await add.click();
      assert.equal(await input.inputValue(),'');
      await input.fill('Ephemeral entry');
      await input.press('Escape');
      await prompt.waitFor();
      await page.evaluate(() => window.simulateSessionLock());
      await input.waitFor({state:'detached'});
      assert.doesNotMatch(await page.evaluate(() => JSON.stringify(localStorage)), /Ephemeral entry/);
    });
  }
});
