import assert from 'node:assert/strict';
import {after, before, describe, it} from 'node:test';
import {chromium, webkit} from 'playwright-core';
import {serveFrontend} from './serve-frontend.mjs';

let host;
before(async () => { host = await serveFrontend(); });
after(() => host?.close());

async function openCapture(browser, t, colorScheme, fromMap, platform, another=false) {
  const note = {id:'q', title:'Inbox', type:'quick', x:0, y:0, pinned:true, body:[], plain:'',
    tags:[], links:[], created:1, modified:1};
  const library = {version:1, active:'personal', spaces:{personal:{areas:[], notes:[note]}},
    plugins:[], view:{manualLayout:true}};
  if(another){
    note.x=-100;
    library.spaces.personal.notes.push({...note,id:'other',x:100});
  }
  const page = await browser.newPage({colorScheme, reducedMotion:'reduce'});
  const errors = [];
  page.on('pageerror', err => errors.push(err.message));
  t.after(async () => { await page.close(); assert.deepEqual(errors, []); });
  page.setDefaultTimeout(5000);
  if (platform) await page.addInitScript(value => {
    Object.defineProperty(navigator, 'userAgentData', {configurable:true, value:undefined});
    Object.defineProperty(navigator, 'platform', {configurable:true, value});
  }, platform);
  await page.addInitScript(library => {
    const events = new Map();
    window.fixture = {
      closed:0,
      saved:library,
      exit:() => events.get('videron:close-requested')(),
      lock:() => events.get('videron:session-lock')(),
    };
    localStorage.setItem('videron.interface-language.v1','en');
    localStorage.setItem('videron.map-camera.v1.personal',JSON.stringify({x:0,y:0,zoom:1}));
    localStorage.setItem('videron.voice.v1', JSON.stringify({model:'live',language:'en'}));
    window.runtime = {EventsOn:(name,cb) => events.set(name,cb)};
    window.go = {main:{App:{
      EnableCloseGuard(){}, ConsumeSessionLock:() => false, TakeResumeNote:() => '',
      Load:() => JSON.stringify(window.fixture.saved), Save:raw => {window.fixture.saved=JSON.parse(raw);},
      IsProjectProtected:() => false, FinishClose:() => window.fixture.closed++,
      VoiceStatus(){}, PrepareVoice(){}, TranscribeVoice(){}, PrepareVoiceStream(){},
      VoiceStreamStatus:() => ({supported:true,ready:true}), StartVoiceStream:async () => 1,
      NativeVoiceDevices:() => [], AuthorizeNativeVoice(){},
      StartNativeVoice:() => ({id:1,label:'Test input',sampleRate:16000}),
      ReadNativeVoice:() => ({}), FinishNativeVoice:() => ({}), StopNativeVoice:async () => {},
      FinishVoiceStream:() => new Promise(resolve => { window.fixture.finish = () => resolve({text:'final words'}); }),
      CancelVoiceStream(){},
    }}};
  },library);
  await page.goto(host.origin);
  const tree = page.locator('.tree-note-link[data-note-id=q]');
  await tree.waitFor();
  if (fromMap) {
    const graph = await page.locator('#graph').boundingBox();
    await page.mouse.move(graph.x+graph.width/2+note.x,graph.y+graph.height/2);
    await page.locator('.map-quick-entry').click();
  } else {
    await tree.click();
    await page.locator('.ve-quick-tools').getByRole('button',{name:'Add entry'}).click();
  }
  const panel = page.locator('.quick-capture');
  const input = panel.locator('textarea');
  await input.fill('My draft');
  assert.equal(await page.locator('html').getAttribute('data-theme'),colorScheme);
  return {page, input, panel, tree};
}

for (const engine of [chromium, webkit]) describe(engine.name(), () => {
  let browser;
  before(async () => { browser = await engine.launch(); });
  after(() => browser?.close());
  for (const [theme, map] of [['light',true],['dark',false]]) {
    const where = map ? 'map' : 'editor';
    it(theme+' · '+where+' · review two drafts, save one and discard only the remaining draft on exit',async t=>{
      const {page,input,panel}=await openCapture(browser,t,theme,map,undefined,true);
      await input.press('Escape');
      const back=page.getByRole('button',{name:/Back to (map|list)/});
      if(!map)await back.click();
      await page.locator('.tree-note-link[data-note-id=other]').click();
      await page.locator('.ve-quick-tools').getByRole('button',{name:'Add entry'}).click();
      await input.fill('Other draft');
      await input.press('Escape');
      await page.locator('.ve-note-privacy').click();
      const hint=page.locator('.vault-space-scope');
      assert.match(await hint.innerText(),/will discard unsaved quick note drafts/);
      await page.keyboard.press('Escape');
      await hint.waitFor({state:'detached'});
      await page.getByRole('button',{name:'Open unsaved entry'}).click();
      assert.equal(await input.inputValue(),'Other draft');
      await back.click();
      const drafts=page.locator('#quick-drafts');
      assert.equal(await drafts.locator('small').innerText(),'2');
      await page.locator('#workspace-view-list').click();
      assert.equal(await page.locator('.note-draft-label:visible').count(),2);
      assert.doesNotMatch(await page.locator('#list-stage').innerText(),/Empty note|My draft|Other draft/);
      await page.locator('.note-check[value=q]').click();
      await page.keyboard.press('Delete');
      const confirm=page.getByRole('dialog');
      assert.match(await confirm.innerText(),/won’t restore the drafts/);
      await confirm.getByRole('button',{name:'Cancel'}).click();
      await page.keyboard.press('Escape');
      await drafts.click();
      assert.equal(await page.getByRole('menuitem',{name:'Inbox · Main map 1'}).count(),1);
      await page.getByRole('menuitem',{name:'Inbox · Main map 2'}).click();
      await input.waitFor();
      assert.equal(await input.inputValue(),'My draft');
      await panel.locator('.quick-capture-save').click();
      await back.click();
      assert.equal(await drafts.locator('small').innerText(),'1');
      assert.equal(await page.locator('.note-draft-label:visible').count(),1);
      await page.evaluate(()=>{void window.fixture.exit()});
      const prompt=page.locator('.quick-draft-exit');
      await prompt.waitFor();
      assert.doesNotMatch(await prompt.innerText(),/Other draft/);
      await prompt.getByRole('button',{name:'Quit without saving'}).click();
      await page.waitForFunction(()=>window.fixture.closed===1);
      assert.doesNotMatch(await page.evaluate(()=>JSON.stringify(window.fixture.saved)),/Other draft/);
      assert.deepEqual(await page.evaluate(()=>window.fixture.saved.spaces.personal.notes[0].body.map(entry=>entry.runs[0].text)),['My draft']);
    });
    it(theme+' · '+where+' · a parked draft is discoverable and quitting requires a decision',async t=>{
      const {page,input,panel}=await openCapture(browser,t,theme,map);
      const exit=()=>page.evaluate(()=>{void window.fixture.exit()});
      await input.press('Escape');
      await panel.waitFor({state:'detached'});
      assert.equal(await page.locator('body').innerText().then(s=>s.includes('My draft')),false);
      if(!map)await page.getByRole('button',{name:'Back to map'}).click();
      const drafts=page.locator('#quick-drafts');
      assert.equal(await drafts.isVisible(),true);
      await exit();
      const guard=page.locator('.quick-draft-exit');
      await guard.waitFor();
      assert.equal(await page.evaluate(()=>window.fixture.closed),0);
      await page.keyboard.press('Escape');
      await guard.waitFor({state:'detached'});
      await drafts.click();
      await input.waitFor();
      assert.equal(await input.inputValue(),'My draft');
      await panel.locator('.quick-capture-save').click();
      await panel.waitFor({state:'detached'});
      assert.deepEqual(await page.locator('.ve-quick-entry-text').allTextContents(),['My draft']);
      await exit();
      await page.waitForFunction(()=>window.fixture.closed===1);
    });
    it(theme+' · '+where+' · session lock dismisses the parked-draft prompt and clears drafts',async t=>{
      const {page,input}=await openCapture(browser,t,theme,map);
      await input.press('Escape');
      await page.evaluate(()=>{void window.fixture.exit()});
      const guard=page.locator('.quick-draft-exit');
      assert.ok(await guard.isVisible());
      await page.evaluate(()=>window.fixture.lock());
      await guard.waitFor({state:'detached'});
      assert.equal(await page.evaluate(()=>window.fixture.closed),0);
      await page.evaluate(()=>window.fixture.exit());
      assert.equal(await page.evaluate(()=>window.fixture.closed),1);
    });
    it(theme+' · '+where+' · closing the desktop app offers to save the active draft', async t => {
      const {page,input,panel} = await openCapture(browser,t,theme,map);
      const exit = () => page.evaluate(() => {void window.fixture.exit();});
      await exit();
      const decision = panel.locator('.quick-capture-decision');
      assert.equal(await decision.isVisible(),true,'closing the app must not silently erase the draft');
      assert.equal(await page.evaluate(() => window.fixture.closed),0);
      await page.keyboard.press('Escape');
      assert.equal(await input.inputValue(),'My draft');
      assert.equal(await decision.isVisible(),false);
      await exit();
      await decision.getByRole('button',{name:'Save',exact:true}).click();
      await page.waitForFunction(() => window.fixture.closed===1);
      assert.deepEqual(await page.evaluate(() =>
        window.fixture.saved.spaces.personal.notes[0].body.map(entry => entry.runs[0].text)),['My draft']);
    });

    it(theme+' · '+where+' · locking cancels a pending quit and clears the draft', async t => {
      const {page,input,panel} = await openCapture(browser,t,theme,map);
      await page.evaluate(() => {void window.fixture.exit();});
      await panel.locator('.quick-capture-decision').waitFor();
      await page.evaluate(() => window.fixture.lock());
      await input.waitFor({state:'detached'});
      assert.equal(await page.evaluate(() => window.fixture.closed),0);
      assert.doesNotMatch(await page.evaluate(() => JSON.stringify(window.fixture.saved)),/My draft/);
      await page.evaluate(() => window.fixture.exit());
      assert.equal(await page.evaluate(() => window.fixture.closed),1);
    });

    it(theme+' · '+where+' · explicit discard permits quitting without adding a note entry', async t => {
      const {page,panel} = await openCapture(browser,t,theme,map);
      await page.evaluate(() => {void window.fixture.exit();});
      await panel.getByRole('button',{name:'Discard',exact:true}).click();
      await page.waitForFunction(() => window.fixture.closed===1);
      assert.deepEqual(await page.evaluate(() => window.fixture.saved.spaces.personal.notes[0].body),[]);
    });

    it(theme+' · '+where+' · a pending dictation save survives navigation', async t => {
      const {page,panel,tree} = await openCapture(browser,t,theme,map);
      // Route capture through the simulated native voice device.
      await page.evaluate(() => Object.defineProperty(navigator,'platform',{configurable:true,value:'MacIntel'}));
      await panel.locator('.quick-capture-mic').click();
      await panel.locator('.quick-capture-mic[aria-pressed=true]').waitFor();
      await panel.locator('.quick-capture-save').click();
      await page.waitForFunction(() => typeof window.fixture.finish==='function');
      if (map) await tree.click();
      else await page.getByRole('button',{name:'Back to map'}).click();
      assert.equal(await panel.isVisible(),true,'the save must wait for final words');
      await page.evaluate(() => window.fixture.finish());
      await panel.waitFor({state:'detached'});
      if (map) await tree.click();
      await page.locator('.ve-quick-entry-text').waitFor();
      assert.deepEqual(await page.locator('.ve-quick-entry-text').allTextContents(),['My draft final words']);
    });

    for (const [platform,modifier] of [['MacIntel','Meta'],['Win32','Control']])
    it(theme+' · '+where+' · '+modifier+'+S adds the entry exactly once', async t => {
      const {page,input,panel,tree} = await openCapture(browser,t,theme,map,platform);
      const shortcut = await panel.locator('.quick-capture-save').getAttribute('aria-keyshortcuts');
      assert.equal(shortcut,modifier+'+Enter '+modifier+'+S');
      await input.press(modifier+'+s');
      assert.equal(await panel.isVisible(),false,'the active capture handles the save command');
      if (map) await tree.click();
      await page.locator('.ve-quick-entry-text').waitFor();
      assert.deepEqual(await page.locator('.ve-quick-entry-text').allTextContents(),['My draft']);
    });
  }
});
