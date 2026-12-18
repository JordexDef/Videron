import assert from 'node:assert/strict';
import {after,before,describe,it} from 'node:test';
import {chromium,webkit} from 'playwright-core';
import {serveFrontend} from './serve-frontend.mjs';

let host;
before(async()=>{host=await serveFrontend()});
after(()=>host?.close());
const key='videron.library.v1';
const control=(p,name)=>p.locator('.note-tabs-bar').getByRole('button',{name,exact:true});
const tab=(p,id)=>p.locator('.note-tab[data-note-id="'+id+'"]');
const tree=(p,id)=>p.locator('.tree-note-link[data-note-id="'+id+'"]');
const title=p=>p.locator('.vd-editor .ve-title');
const order=p=>p.locator('.note-tab').evaluateAll(items=>items.map(item=>item.dataset.noteId));
async function active(p,id){
  await p.locator('.note-tab.is-active[data-note-id="'+id+'"]').waitFor();
  await title(p).waitFor();
  assert.equal(await p.locator('.vd-editor').count(),1);
}
async function onMap(p){
  await p.locator('.vd-editor').waitFor({state:'detached'});
  await p.locator('#graph').waitFor();
  assert.equal(await p.locator('.note-tab.is-active').count(),0);
}
async function launch(t,browser,colorScheme,withVault=false,prepare){
  const areas=['Design','Finance'].map((name,i)=>({
    id:'f'+i,name,mapStyle:'folder',anchor:{x:140+i*120,y:0},color:'#7088b8'
  }));
  const note=(id,title,areaId=null,links=[])=>({
    id,title,areaId,links,tags:[],created:1,modified:1,x:-100,y:0,pinned:true,plain:'Text '+id,
    body:[{type:'paragraph',runs:[{text:'Text '+id}]}]
  });
  const notes=[note('a','Start',null,['b']),note('b','Plan','f0',['c']),note('c','Plan','f1')];
  const unlocked=note('safe','Protected title','f1');
  if(withVault)notes.push({...unlocked,title:'',body:[],plain:'',sealed:'test-envelope'});
  const library={version:1,active:'personal',spaces:{personal:{areas,notes}},plugins:[],view:{manualLayout:true}};
  prepare?.(library.spaces.personal);
  const p=await browser.newPage({colorScheme,reducedMotion:'reduce',viewport:{width:1280,height:821},
    storageState:{cookies:[],origins:[{origin:host.origin,localStorage:[
      {name:key,value:JSON.stringify(library)}, {name:'videron.interface-language.v1',value:'en'},
      {name:'videron.note-details.v1',value:'open'}
    ]}]}});
  const errors=[];
  p.on('pageerror',err=>errors.push(err.message));
  t.after(async()=>{await p.close();assert.deepEqual(errors,[])});
  if(withVault)await p.addInitScript(({key,unlocked})=>{
    window.go={main:{App:{
      Load:()=>localStorage.getItem(key),Save:raw=>localStorage.setItem(key,raw),
      EnableCloseGuard(){},TakeResumeNote:()=>'',IsProjectProtected:()=>false,ConsumeSessionLock:()=>false,
      UnlockNote:()=>JSON.stringify(unlocked),LockNote(){}
    }}};
  },{key,unlocked});
  p.setDefaultTimeout(7500);
  await p.goto(host.origin);
  await tree(p,'a').waitFor();
  return p;
}

for(const engine of [chromium,webkit])describe(engine.name(),()=>{
  let browser;
  before(async()=>{browser=await engine.launch()});
  after(()=>browser?.close());
  for(const theme of ['light','dark'])describe(theme,()=>{
    it('closing a background tab with the mouse preserves the editor selection and typing',async t=>{
      const p=await launch(t,browser,theme);
      await tree(p,'a').click();await active(p,'a');
      await p.keyboard.press('Escape');await onMap(p);
      await tree(p,'b').click();await active(p,'b');
      const field=p.locator('.vd-editor .ve-text[contenteditable=true]').first();
      await field.click();
      await p.keyboard.press('End');
      await p.keyboard.press('Shift+ArrowLeft');
      await tab(p,'a').locator('.note-tab-close').click();
      await tab(p,'a').waitFor({state:'detached'});
      assert.equal(await field.evaluate(el=>el===document.activeElement),true);
      await p.keyboard.insertText('updated');
      assert.equal(await field.innerText(),'Text updated');
      await p.keyboard.press('Control+z');
      await p.waitForFunction(()=>document.querySelector('.vd-editor .ve-text').innerText==='Text b');
    });
    it('long duplicates retain a visible identity after a keyboard reorder',async t=>{
      const text='Quarterly forecast for next year with detailed calculations';
      const p=await launch(t,browser,theme,false,({notes})=>{
        for(const n of notes)n.title=text;
        notes[0].areaId=notes[1].areaId;
      });
      for(const id of ['a','b','c']){
        await tree(p,id).click();await active(p,id);
        await p.keyboard.press('Escape');await onMap(p);
      }
      const labels=async()=>Promise.all(['a','b','c'].map(id=>tab(p,id).locator('.note-tab-open').getAttribute('aria-label')));
      const before=await labels();
      assert.equal(new Set(before).size,3);
      await tab(p,'b').locator('.note-tab-open').focus();
      await p.keyboard.press('Alt+ArrowLeft');
      assert.deepEqual(await order(p),['b','a','c']);
      assert.deepEqual(await labels(),before);
      for(const id of ['a','b','c']){
        const shown=await tab(p,id).locator('.note-tab-context').evaluate(el=>{
          const suffix=el.getBoundingClientRect(),box=el.closest('.note-tab-open').getBoundingClientRect();
          return suffix.width>20 && suffix.left>=box.left && suffix.right<=box.right+1;
        });
        assert.ok(shown,'the folder name fits beside the title');
      }
    });
    it('returning to a long list keeps the edited note visible after resorting',async t=>{
      const p=await launch(t,browser,theme,false,({notes})=>{
        for(let i=0;i<80;i++)notes.push({...notes[0],id:'r'+i,title:'Receipt '+i,modified:100+i});
      });
      await p.locator('#workspace-view-list').click();
      const row=p.locator('.note-row[data-note-id=r7]');
      await row.click();await active(p,'r7');
      await title(p).fill('Edited receipt');
      await p.getByRole('button',{name:'Back to list',exact:true}).click();
      await p.locator('.vd-editor').waitFor({state:'detached'});
      assert.equal(await row.evaluate(el=>{
        const bounds=el.closest('#list-stage').getBoundingClientRect(),r=el.getBoundingClientRect();
        return r.top>=bounds.top-1 && r.bottom<=bounds.bottom+1 && document.activeElement===el;
      }),true);
    });
    it('returning to a deeply nested folder reveals its tree row without taking focus from the list',async t=>{
      const p=await launch(t,browser,theme,false,({areas,notes})=>{
        for(let i=2;i<=10;i++)areas.push({...areas[1],id:'f'+i,parentId:'f'+(i-1),name:'December report '+i});
        notes[2].areaId='f10';
      });
      await p.setViewportSize({width:980,height:680});
      const folder=p.locator('.area-tree-row[data-area-id="f10"]');
      await folder.locator('.area-tree-link').click();
      await p.locator('.map-folder-panel[data-folder-target="f10"]').waitFor();
      await p.locator('#workspace-view-list').click();
      const row=p.locator('.note-row[data-note-id=c]');
      await row.click();await active(p,'c');
      await p.keyboard.press('Escape');
      await p.locator('.vd-editor').waitFor({state:'detached'});
      assert.equal(await row.evaluate(el=>document.activeElement===el),true);
      const visible=el=>{
        const nav=el.closest('nav').getBoundingClientRect(),r=el.getBoundingClientRect();
        return el.classList.contains('is-active') && r.top>=nav.top-1 && r.bottom<=nav.bottom+1;
      };
      assert.equal(await folder.evaluate(visible),true);
      await p.setViewportSize({width:720,height:520});
      await p.waitForFunction(visible,await folder.elementHandle());
      await p.locator('#sidebar-resize').press('End');
      assert.equal(await p.locator('#search-label').evaluate(el=>el.clientHeight<22 && el.scrollWidth<=el.clientWidth+1),true);
      assert.equal(await p.locator('#search kbd').isVisible(),false);
      await p.locator('#sidebar-resize').press('Home');
      assert.equal(await p.locator('#search kbd').isVisible(),true);
    });
    it('mouse side buttons traverse a folder, its list and the editor once per click',async t=>{
      const p=await launch(t,browser,theme);
      async function side(button){
        await p.evaluate(button=>{
          for(const type of ['mousedown','mouseup','auxclick']){
            const event=new MouseEvent(type,{bubbles:true,cancelable:true,button});
            document.body.dispatchEvent(event);
            if(!event.defaultPrevented)throw Error('Host navigation not suppressed');
          }
        },button);
      }
      const list=p.locator('.area-breadcrumbs strong');
      const panel=p.locator('.map-folder-panel[data-folder-target="f0"]');
      await p.locator('.area-tree-row[data-area-id="f0"] .area-tree-link').click();
      await panel.waitFor();
      await p.locator('#workspace-view-list').click();
      assert.equal(await list.innerText(),'Design');
      await tree(p,'b').click();await active(p,'b');
      await side(3);await p.locator('.vd-editor').waitFor({state:'detached'});
      assert.equal(await list.innerText(),'Design');
      await side(3);await panel.waitFor();
      await side(4);await list.waitFor();
      await side(4);await active(p,'b');
    });
    it('links, tab switches and Esc participate in the same back and forward history',async t=>{
      const p=await launch(t,browser,theme);
      await tree(p,'a').click();await active(p,'a');
      await title(p).fill('Edited first note');
      await p.locator('.ve-connections .ve-note-link').click();await active(p,'b');
      await p.keyboard.press('Alt+ArrowLeft');await active(p,'a');
      assert.equal(await title(p).inputValue(),'Edited first note');
      await control(p,'Forward').click();await active(p,'b');
      await control(p,'Back').click();await active(p,'a');
      await p.keyboard.press('Alt+ArrowRight');await active(p,'b');
      await tab(p,'a').locator('.note-tab-open').click();await active(p,'a');
      await p.keyboard.press('Alt+ArrowLeft');await active(p,'b');
      await p.keyboard.press('Alt+ArrowRight');await active(p,'a');
      await p.keyboard.press('Escape');await onMap(p);
      await control(p,'Back').click();await active(p,'a');
      await control(p,'Forward').click();await onMap(p);
      assert.ok(await control(p,'Forward').isDisabled());
      assert.deepEqual(await order(p),['a','b']);
    });

    it('only duplicate names get a suffix and restoring a tab keeps its position',async t=>{
      const p=await launch(t,browser,theme);
      await tree(p,'a').click();await active(p,'a');
      await p.locator('.ve-connections .ve-note-link').click();await active(p,'b');
      assert.equal(await p.locator('.note-tab-context').count(),0);
      await p.locator('.ve-connections .ve-note-link').click();await active(p,'c');
      const contexts=()=>p.locator('.note-tab-context').allTextContents();
      assert.deepEqual(await contexts(),[' · Design',' · Finance']);
      await title(p).fill('Budget');
      assert.deepEqual(await contexts(),[]);
      await title(p).fill('Plan');
      assert.deepEqual(await contexts(),[' · Design',' · Finance']);
      await tab(p,'b').locator('.note-tab-close').click();
      await tab(p,'b').waitFor({state:'detached'});
      assert.deepEqual(await contexts(),[]);
      await p.keyboard.press('Control+Shift+t');await active(p,'b');
      assert.deepEqual(await order(p),['a','b','c']);
      assert.deepEqual(await contexts(),[' · Design',' · Finance']);
      await tab(p,'b').locator('.note-tab-close').click();await active(p,'c');
      await control(p,'Reopen closed tab').click();await active(p,'b');
      assert.deepEqual(await order(p),['a','b','c']);
      assert.ok(await control(p,'Reopen closed tab').isHidden());
    });

    it('reopens the last closed tab with the strip hidden and clears stale forward history on a new branch',async t=>{
      const p=await launch(t,browser,theme);
      await tree(p,'a').click();await active(p,'a');
      await tab(p,'a').locator('.note-tab-close').click();await onMap(p);
      assert.equal(await p.locator('.note-tab').count(),0);
      const restore=p.locator('.crumbs').getByRole('button',{name:'Reopen closed tab',exact:true});
      await restore.click();await active(p,'a');
      await tab(p,'a').locator('.note-tab-close').click();await onMap(p);
      await p.keyboard.press('Control+Shift+t');await active(p,'a');
      await p.locator('.ve-connections .ve-note-link').click();await active(p,'b');
      await control(p,'Back').click();await active(p,'a');
      assert.ok(await control(p,'Forward').isEnabled());
      await p.keyboard.press('Escape');await onMap(p);
      await tree(p,'c').click();await active(p,'c');
      assert.ok(await control(p,'Forward').isDisabled());
    });

    it('closed protected titles stay masked and cancelling Back leaves the history cursor intact',async t=>{
      const p=await launch(t,browser,theme,true);
      const prompt=p.locator('.vault-dialog input[type=password]').first();
      async function unlock(){
        await prompt.fill('fixture-only');
        await p.getByRole('button',{name:'Unlock',exact:true}).click();
        await active(p,'safe');
        assert.equal(await title(p).inputValue(),'Protected title');
      }
      const masked=async()=>{
        await tab(p,'safe').locator('.note-title-spoiler').waitFor({state:'attached'});
        assert.doesNotMatch(await p.locator('.note-tabs-bar').innerHTML(),/Protected title/);
        assert.equal(await tab(p,'safe').locator('.note-tab-open').getAttribute('aria-label'),'Encrypted note');
      };
      await tree(p,'safe').click();await unlock();
      await p.keyboard.press('Escape');await onMap(p);await masked();
      await control(p,'Back').click();await prompt.press('Escape');
      await prompt.waitFor({state:'hidden'});await onMap(p);await masked();
      assert.ok(await control(p,'Forward').isDisabled());
      await control(p,'Back').click();await unlock();
      await control(p,'Forward').click();await onMap(p);await masked();
    });
  });
});
