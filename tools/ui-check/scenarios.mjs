import assert from 'node:assert/strict';
import {after, before, describe, it} from 'node:test';
import {serveFrontend} from './serve-frontend.mjs';
import {chromium, webkit} from 'playwright-core';
import {checkTableSelection} from './selection-scope.mjs';
import {scriptedPeer} from './audit/workspace-sync.mjs';

const libraryKey = 'videron.library.v1';
let origin, host;
before(async () => { host=await serveFrontend(); origin=host.origin; });
after(() => host?.close());

function testNote() {
  const paragraphs = ['fox fox', 'fox stays here'];
  return {id:'sample', title:'Sample note', x:300, y:-160, pinned:true, tags:[], links:[],
    bodyVersion:1, body:paragraphs.map(text => ({type:'paragraph', runs:[{text}]})),
    plain:paragraphs.join('\n'), created:1, modified:1};
}

// The first and third strokes share a marquee. The middle layer is outside it.
function mapStrokes() {
  return [{id:'one', x:-85}, {id:'keep', x:140}, {id:'three', x:10}]
    .map(stroke => ({...stroke, type:'pen', y:-20, w:40, h:25, stroke:'#969696',
      lineWidth:3, points:[[0,0], [.4,.8], [1,1]]}));
}

async function startSession(browser, t, notes = [testNote()], otherSpaces = {}) {
  const space = {areas:[], notes, mapInk:mapStrokes()};
  const library = {version:1, active:'personal', spaces:{personal:space,...otherSpaces}, plugins:[], view:{manualLayout:true}};
  const context = await browser.newContext({viewport:{width:1200, height:780}, reducedMotion:'reduce',
    storageState:{cookies:[], origins:[{origin, localStorage:[
      {name:libraryKey, value:JSON.stringify(library)},
      {name:'videron.interface-language.v1', value:'en'},
      {name:'videron.map-camera.v1.personal', value:JSON.stringify({x:0, y:0, zoom:1})}
    ]}]}});
  t.after(() => context.close());
  const page = await context.newPage();
  page.setDefaultTimeout(5000);
  await page.goto(origin,{waitUntil:'domcontentloaded',timeout:30000});
  // Wait for the initial workspace to mount, including the note tree and keyboard handlers.
  await page.locator('.tree-note-link').first().waitFor({timeout:15000});
  const mac = await page.evaluate(() => /Mac|iPhone|iPad|iPod/i.test(navigator.userAgentData?.platform || navigator.platform));
  return {page, mac};
}

async function savedStrokes(page, expected) {
  const ids = expected.map(i => i.id);
  try {
    await page.waitForFunction(({key, ids}) => {
      const items = JSON.parse(localStorage.getItem(key)).spaces.personal.mapInk ?? [];
      return items.map(i => i.id).join(',') === ids.join(',');
    }, {key:libraryKey, ids}, {timeout:5000});
  } catch (cause) {
    const saved = await page.evaluate(key => JSON.parse(localStorage.getItem(key)).spaces.personal.mapInk, libraryKey);
    throw new Error('Expected saved strokes [' + ids + '], found [' + (saved ?? []).map(i => i.id) + ']', {cause});
  }
  const items = await page.evaluate(key => JSON.parse(localStorage.getItem(key)).spaces.personal.mapInk, libraryKey);
  assert.deepEqual(items, expected, 'stroke contents and layer order');
}

for (const engine of [chromium, webkit]) {
  describe(engine.name(), () => {
    let browser;
    before(async () => { browser = await engine.launch(); });
    after(async () => { await browser?.close(); });

    it('marquee, Delete, one Undo, reload restores stroke geometry and layers', async t => {
      const {page, mac} = await startSession(browser, t);
      const canvas = await page.locator('#graph').boundingBox();
      const centerX = canvas.x + canvas.width / 2, centerY = canvas.y + canvas.height / 2;
      await page.mouse.move(centerX-120, centerY-60);
      await page.mouse.down();
      await page.mouse.move(centerX+75, centerY+40, {steps:8});
      await page.mouse.up();
      await page.getByRole('button', {name:'Group', exact:true}).waitFor();
      await page.keyboard.press('Delete');
      const strokes = mapStrokes();
      await savedStrokes(page, [strokes[1]]);
      await page.keyboard.press(mac ? 'Meta+z' : 'Control+z');
      await savedStrokes(page, strokes);
      // Using a map control with the mouse must leave the selection actionable.
      await page.getByRole('button', {name:'Zoom in', exact:true}).click();
      await page.keyboard.press('Delete');
      await savedStrokes(page, [strokes[1]]);
      await page.keyboard.press(mac ? 'Meta+z' : 'Control+z');
      await savedStrokes(page, strokes);
      await page.reload();
      await page.getByRole('treeitem', {name:'Sample note', exact:true}).waitFor();
      await savedStrokes(page, strokes);
    });

    it('replace in selection stays on the selected occurrence after inserting text before it', async t => {
      const {page, mac} = await startSession(browser, t);
      await page.getByRole('treeitem', {name:'Sample note', exact:true}).click();
      const paragraphs = page.locator('.ve-text[contenteditable="true"]');
      const first = paragraphs.first();
      await first.click();
      await page.keyboard.press(mac ? 'Meta+ArrowRight' : 'End');
      for (let i=0; i<3; i++) await page.keyboard.press('Shift+ArrowLeft');
      assert.equal(await page.evaluate(() => getSelection().toString()), 'fox');
      await page.keyboard.press(mac ? 'Meta+Alt+f' : 'Control+h');
      const panel = page.getByRole('search', {name:'Find in note'});
      assert.equal(await panel.getByRole('textbox', {name:'Find', exact:true}).inputValue(), 'fox');
      await panel.getByRole('button', {name:'Find in selection'}).click();
      await panel.getByRole('textbox', {name:'Replace with'}).fill('CAT');
      await first.click();
      await page.keyboard.press(mac ? 'Meta+ArrowLeft' : 'Home');
      await page.keyboard.insertText('fox ');
      await panel.getByRole('button', {name:'Replace all'}).click();
      const texts = await paragraphs.allInnerTexts();
      assert.deepEqual(texts, ['fox fox CAT', 'fox stays here']);
    });

    it('replace in selected table cells respects the selected range and can be undone', async () => {
      await checkTableSelection(browser, origin);
    });

    it('typing a map quick entry keeps the caret when the dictation download offer arrives', async t => {
      const quick = {...testNote(), type:'quick', x:-160, y:90, body:[], plain:''};
      const {page, mac} = await startSession(browser,t,[quick]);
      await page.evaluate(() => {
        localStorage.setItem('videron.voice.v1', JSON.stringify({model:'fast', language:'en'}));
        window.downloads = 0;
        window.go = {main:{App:{
          VoiceStatus:() => new Promise(resolve => { window.offerModel = () => resolve({supported:true,ready:false}); }),
          PrepareVoice:() => { window.downloads++; }, TranscribeVoice(){},
        }}};
      });
      const graph = await page.locator('#graph').boundingBox();
      await page.mouse.move(graph.x+graph.width/2-160,graph.y+graph.height/2+90);
      await page.getByRole('button',{name:'Dictate an entry',exact:true}).click();
      const input = page.locator('.quick-capture-input');
      await page.keyboard.type('Keep');
      await page.evaluate(() => window.offerModel());
      await page.getByRole('button',{name:'Download and record'}).waitFor();
      await page.keyboard.type(' typing');
      assert.equal(await input.inputValue(),'Keep typing');
      assert.equal(await page.evaluate(() => window.downloads),0);
      await page.keyboard.press(mac ? 'Meta+Enter' : 'Control+Enter');
      await input.waitFor({state:'detached'});
      await page.getByRole('treeitem',{name:quick.title,exact:true}).click();
      await page.locator('.ve-quick-entry-text').first().waitFor();
      assert.deepEqual(await page.locator('.ve-quick-entry-text').allTextContents(),['Keep typing']);
    });

    it('the quick entry checkmark and shortcut finish dictation, wait for the last words and preserve an unsuccessful draft', async t => {
      const quick = {...testNote(), type:'quick', body:[], plain:''};
      const {page} = await startSession(browser,t,[quick]);
      await page.evaluate(() => {
        localStorage.setItem('videron.voice.v1', JSON.stringify({model:'live',language:'en'}));
        Object.defineProperty(navigator,'platform',{configurable:true,value:'MacIntel'});
        window.go = {main:{App:{
          VoiceStatus(){}, PrepareVoice(){}, TranscribeVoice(){}, PrepareVoiceStream(){},
          VoiceStreamStatus:() => ({supported:true,ready:true}), StartVoiceStream:async () => 1,
          NativeVoiceDevices:() => [], AuthorizeNativeVoice(){},
          StartNativeVoice:() => ({id:1,label:'Test input',sampleRate:16000}),
          ReadNativeVoice:() => ({}), FinishNativeVoice:() => ({}), StopNativeVoice:async () => {},
          FinishVoiceStream:() => new Promise(resolve => { window.finalWords = text => resolve({text}); }),
          CancelVoiceStream(){},
        }}};
      });
      await page.getByRole('treeitem',{name:quick.title,exact:true}).click();
      const add = page.locator('.ve-quick-tools').getByRole('button',{name:'Add entry',exact:true});
      const input = page.locator('.quick-capture-input');
      const save = page.locator('.quick-capture-save');
      async function dictate(words, useShortcut) {
        await page.locator('.quick-capture-mic').click();
        await page.locator('.quick-capture-mic[aria-pressed="true"]').waitFor();
        assert(await save.isEnabled(),'confirming must work while the microphone is recording');
        if (useShortcut) await input.press((await save.getAttribute('aria-keyshortcuts')).split(' ')[0]);
        else await save.click();
        await page.waitForFunction(() => typeof window.finalWords === 'function');
        assert(await save.isDisabled(),'only one submission while the final transcription is pending');
        await page.evaluate(text => { window.finalWords(text); delete window.finalWords; },words);
      }
      await add.click();
      await dictate('first result',false);
      await input.waitFor({state:'detached'});
      await add.click();
      await input.fill('My draft');
      await dictate('',true);
      await page.locator('.quick-capture-voice.is-error').waitFor();
      assert.equal(await input.inputValue(),'My draft');
      await dictate('final words',true);
      await input.waitFor({state:'detached'});
      assert.deepEqual(await page.locator('.ve-quick-entry-text').allTextContents(),['My draft final words','first result']);
    });

    it('quick entry drafts follow their own notes across the map and editors until saved or discarded', async t => {
      const quick=(id,title,x)=>({...testNote(),id,title,x,y:90,type:'quick',body:[],plain:''});
      const notes=[quick('a','Quick A',-160),quick('b','Quick B',180)];
      const other={name:'Second workspace',notes:[quick('a','Quick elsewhere',0)],areas:[]};
      const {page}=await startSession(browser,t,notes,{other});
      await page.evaluate(()=>{
        localStorage.setItem('videron.voice.v1', JSON.stringify({model:'fast',language:'en'}));
        window.dictationStarts=0;
        window.go={main:{App:{VoiceStatus(){window.dictationStarts++;return {supported:true,ready:false}},
          PrepareVoice(){},TranscribeVoice(){}}}};
      });
      const input=page.locator('.quick-capture-input');
      const add=page.locator('.ve-quick-tools').getByRole('button',{name:'Add entry',exact:true});
      const back=page.getByRole('button',{name:'Back to map',exact:true});
      const plus=page.locator('.map-quick-entry');
      const resume=page.locator('.ve-quick-tools').getByRole('button',{name:'Resume draft',exact:true});
      const openNote=title=>page.getByRole('treeitem',{name:title,exact:true}).click();
      const graph=await page.locator('#graph').boundingBox();
      async function mapEntry(x, dictate = false){
        await page.mouse.move(graph.x+graph.width/2+x,graph.y+graph.height/2+90);
        await (dictate ? page.getByRole('button',{name:'Dictate an entry',exact:true}) : plus).click();
      }
      await mapEntry(-160,true);
      assert.equal(await page.evaluate(()=>window.dictationStarts),1);
      await input.fill('First unfinished entry');
      await plus.click();
      assert.equal(await input.inputValue(),'First unfinished entry');
      await openNote('Quick B');
      await add.click();
      assert.equal(await input.inputValue(),'');
      await input.fill('Second unfinished entry');
      await back.click();
      await mapEntry(-160);
      assert.equal(await input.inputValue(),'First unfinished entry');
      assert.equal(await page.evaluate(()=>window.dictationStarts),1,'resuming the text keeps the microphone off');
      assert.doesNotMatch(await page.evaluate(()=>JSON.stringify(localStorage)),/unfinished entry/);
      await input.press('Escape');
      await openNote('Quick A');
      await resume.click();
      assert.equal(await input.inputValue(),'First unfinished entry','Escape parks the draft in its own note');
      await page.getByRole('button',{name:'Discard draft',exact:true}).click();
      await add.click();
      assert.equal(await input.inputValue(),'','explicit cancellation clears the draft');
      await back.click();
      await openNote('Quick B');
      await resume.click();
      assert.equal(await input.inputValue(),'Second unfinished entry');
      await page.locator('.quick-capture-save').click();
      assert.deepEqual(await page.locator('.ve-quick-entry-text').allTextContents(),['Second unfinished entry']);
      await add.click();
      assert.equal(await input.inputValue(),'','confirming consumes the draft exactly once');
      await back.click();
      await openNote('Quick A');
      await add.click();
      await input.fill('Workspace-only draft');
      await back.click();
      await page.locator('#workspace-switch').click();
      await page.getByRole('menuitemradio',{name:'Second workspace',exact:true}).click();
      await openNote('Quick elsewhere');
      await add.click();
      assert.equal(await input.inputValue(),'','same ID in a different project');
      await input.fill('Second workspace draft');
      await back.click();
      await page.locator('#workspace-switch').click();
      await page.getByRole('menuitemradio',{name:'Personal',exact:true}).click();
      await openNote('Quick A');
      await resume.click();
      assert.equal(await input.inputValue(),'Workspace-only draft','returning to the original project restores its own draft');
      await back.click();
      await page.locator('#workspace-switch').click();
      await page.getByRole('menuitemradio',{name:'Second workspace',exact:true}).click();
      await openNote('Quick elsewhere');
      await resume.click();
      assert.equal(await input.inputValue(),'Second workspace draft');
      await page.reload();
      await openNote('Quick elsewhere');
      await add.click();
      assert.equal(await input.inputValue(),'','a new renderer session starts with no drafts');
    });

    it('a session lock clears open and parked quick drafts, and a password-protected note never parks a draft', async t => {
      const a={...testNote(),id:'a',title:'Quick A',type:'quick',body:[],plain:''};
      const b={...a,id:'b',title:'Quick B'};
      const privateNote={...a,id:'private',title:'Inside the envelope'};
      const {page}=await startSession(browser,t,[a,b,{...privateNote,title:'',sealed:'opaque-test-envelope'}]);
      await page.addInitScript(({key,privateNote})=>{
        const events=new Map();
        window.runtime={EventsOn:(name,callback)=>events.set(name,callback)};
        window.simulateSessionLock=()=>events.get('videron:session-lock')();
        window.go={main:{App:{
          EnableCloseGuard(){},ConsumeSessionLock:()=>false,TakeResumeNote:()=>'',
          Load:()=>localStorage.getItem(key),Save:raw=>localStorage.setItem(key,raw),
          IsProjectProtected:()=>false,UnlockNote:()=>JSON.stringify(privateNote),LockNote(){}
        }}};
      },{key:libraryKey,privateNote});
      await page.reload();
      const add=page.locator('.ve-quick-tools').getByRole('button',{name:'Add entry',exact:true});
      const back=page.getByRole('button',{name:'Back to map',exact:true});
      const input=page.locator('.quick-capture-input');
      async function enter(title){
        await page.getByRole('treeitem',{name:title,exact:true}).click();
        if(title==='Encrypted note'){
          await page.locator('.vault-dialog input[type="password"]').fill('local-fixture-only');
          await page.getByRole('button',{name:'Unlock',exact:true}).click();
        }
        await add.click();
      }
      await enter('Quick A');
      await input.fill('Parked before locking');
      await back.click();
      await enter('Quick B');
      await input.fill('Open while locking');
      await page.evaluate(()=>window.simulateSessionLock());
      await input.waitFor({state:'detached'});
      await add.click();
      assert.equal(await input.inputValue(),'');
      await back.click();
      await enter('Quick A');
      assert.equal(await input.inputValue(),'');
      await back.click();
      await enter('Encrypted note');
      await input.fill('Only while unlocked');
      await back.click();
      await page.locator('.quick-capture-decision').getByRole('button',{name:'Discard',exact:true}).click();
      await back.click();
      await enter('Encrypted note');
      assert.equal(await input.inputValue(),'');
      assert.doesNotMatch(await page.evaluate(()=>JSON.stringify(localStorage)),/Parked before locking|Open while locking|Only while unlocked/);
    });

    it('global search reveals captions and text inside an embedded drawing below the fold', async t => {
      const note=testNote();
      const blocks=Array.from({length:40},(_,i)=>({type:'paragraph',runs:[{text:'Section '+i}]}));
      const elements=[
        {id:'caption',type:'rect',x:0,y:0,w:230,h:100,label:'Milestone approval'},
        {id:'box',type:'text',x:600,y:100,w:220,h:120,text:'Embedded checklist',
          body:[{type:'paragraph',runs:[{text:'Embedded checklist'}]}]},
        {id:'words',type:'text',x:300,y:100,w:170,h:80,text:'Review schedule'}
      ];
      const code='one\r\ntwo\r\n  flagged_token';
      note.body=[...blocks,{type:'drawing',presentation:'drawing',board:{version:2,elements}},{type:'code',text:code}];
      note.plain=[...blocks.map(block=>block.runs[0].text),...elements.map(el=>el.label??el.text),code].join('\n');
      const {page,mac}=await startSession(browser,t,[note]);
      async function openHit(query) {
        await page.keyboard.press((mac?'Meta':'Control')+'+Shift+f');
        const search=page.locator('.vs-query input');
        await search.fill(query);
        await page.locator('.vs-results:not([inert]) .result').filter({hasText:query}).click();
      }
      for (const [query,id] of [['approval','caption'],['checklist','box'],['schedule','words']]) {
        await openHit(query);
        const target=page.locator('.ve-inline-board.is-active [data-id="'+id+'"]');
        await target.waitFor({timeout:3000});
        if(id==='caption')assert.equal(await target.locator('.vb-search-caption').textContent(),query);
        if(id==='box')await page.locator('.ve-inline-board .ve-search-flash i').first().waitFor({state:'visible'});
        if(id==='words')assert.equal(await target.locator('textarea').evaluate(el=>el.value.slice(el.selectionStart,el.selectionEnd)),query);
        const box=await target.boundingBox(),view=await page.locator('.ve-scroll').boundingBox();
        assert.ok(box.y<view.y+view.height && box.y+box.height>view.y,'drawing match is visible');
      }
      await openHit('flagged_token');
      const caret=await page.locator('.ve-code-source').evaluate(el=>({focus:el===document.activeElement,after:el.value.slice(el.selectionStart)}));
      assert.deepEqual(caret,{focus:true,after:'flagged_token'});
      await page.keyboard.press((mac?'Meta':'Control')+'+f');
      await page.getByRole('textbox',{name:'Find',exact:true}).fill('checklist');
      await page.locator('.ve-inline-board .ve-find-current i').first().waitFor({state:'visible'});
    });

    it('an incoming peer edit updates an open search without interrupting typing or revealing sealed notes', async t => {
      const {page}=await startSession(browser,t);
      const peer=await scriptedPeer(page);
      await page.evaluate(()=>{
        const post=Worker.prototype.postMessage;
        window.searchTransfers=[];
        Worker.prototype.postMessage=function(data,...args){
          if(data.notes || data.upsert)window.searchTransfers.push({rows:(data.notes||data.upsert).map(row=>row.id),removed:data.remove||[]});
          return post.call(this,data,...args);
        };
      });
      await page.locator('#search').click();
      const query=page.getByRole('combobox',{name:'Search query'}), status=page.locator('.vs-status[data-state="ready"]');
      await page.getByRole('button',{name:'Filters',exact:true}).click();
      await page.getByRole('button',{name:'Pinned only'}).click();
      await page.getByRole('button',{name:'Match case'}).click();
      await query.fill('written on A');
      await status.filter({hasText:'No matches'}).waitFor();
      await query.evaluate(el=>{
        window.originalQuery=el;el.setSelectionRange(8,10,'backward');
        // An inactive editor or extension may keep its controls inside a hidden ancestor.
        const hidden=document.createElement('section'),dialog=document.createElement('div');
        hidden.hidden=true;dialog.setAttribute('role','dialog');hidden.append(dialog);document.body.append(hidden);
      });
      const pending=peer.hold('commit');
      await peer.publish('draft','Base','A line written on A');
      try{
        await pending.wait();
        await query.press('End');
        await page.keyboard.insertText('!');
        await query.press('Backspace');
        await query.evaluate(el=>el.setSelectionRange(3,6,'backward'));
      }finally{pending.release()}
      await status.filter({hasText:'Notes found · 1'}).waitFor();
      assert.equal(await query.evaluate(el=>el===window.originalQuery && document.activeElement===el),true,'same focused input');
      assert.deepEqual(await query.evaluate(el=>[el.value,el.selectionStart,el.selectionEnd,el.selectionDirection]),['written on A',3,6,'backward']);
      assert.equal(await page.getByRole('button',{name:'Pinned only'}).getAttribute('aria-pressed'),'true');
      assert.equal(await page.getByRole('button',{name:'Match case'}).getAttribute('aria-pressed'),'true');
      assert.match(await page.locator('.vs-results [role="option"]').textContent(),/A line written on A/);
      await peer.publishFields('draft','A line written on A',{sealed:'opaque-test-envelope'});
      await status.filter({hasText:'No matches'}).waitFor();
      assert.equal(await page.locator('.vs-results').innerText(),'');
      assert.deepEqual(await page.evaluate(()=>window.searchTransfers),[
        {rows:['draft','peer'],removed:[]},{rows:['draft'],removed:[]},{rows:[],removed:['draft']}
      ],'the worker receives the initial projection once, then just the updated or removed record');
    });

    it('a failed save keeps the current CSV cell, table tools and undo usable until retry', async t => {
      const {page}=await startSession(browser,t);
      await page.evaluate(async()=>{
        const {openDataEditor}=await import('/data-editor.js');
        let attempt=0;
        window.dataTestEditor=openDataEditor({note:{id:'csv',title:'Ledger',type:'data',dataLanguage:'csv',dataText:'Name,Count\nbeta,2\nalpha,1'},
          beforeClose(){attempt++;if(attempt===2)throw new Error('save rejected');return attempt>=3}});
      });
      await page.locator('[data-data-view="table"]').click();
      const grid=page.getByRole('grid');
      await grid.getByRole('gridcell',{name:'alpha',exact:true}).click();
      const activeId=()=>grid.getAttribute('aria-activedescendant');
      const selected=await activeId();
      assert.ok(selected);
      assert.equal(await page.evaluate(()=>window.dataTestEditor.close()),false);
      assert.equal(await grid.isVisible(),true);
      assert.equal(await activeId(),selected);
      await assert.rejects(page.evaluate(()=>window.dataTestEditor.close()),/save rejected/);
      assert.equal(await activeId(),selected);
      await grid.locator('[data-sort="0"]').click();
      await page.waitForFunction(()=>document.querySelector('[role=gridcell]')?.textContent==='alpha');
      await grid.focus();
      await page.keyboard.press((await page.evaluate(()=>/Mac/.test(navigator.platform))?'Meta':'Control')+'+z');
      await page.waitForFunction(()=>document.querySelector('[role=gridcell]')?.textContent==='beta');
      assert.equal(await page.evaluate(()=>window.dataTestEditor.close()),true);
      assert.equal(await page.locator('.ve-data-editor').count(),0);
    });

    it('workspace search explains why a space containing only protected notes has no results', async t => {
      const note={...testNote(),title:'',body:[],plain:'',sealed:'opaque-test-envelope'};
      const {page}=await startSession(browser,t,[note]);
      await page.locator('#search').click();
      const status=page.locator('.vs-status');
      await status.waitFor();
      assert.match(await status.textContent(),/Notes with their own password/);
      assert.equal(await page.getByRole('listbox').getByRole('option').count(),0);
    });
  });
}
