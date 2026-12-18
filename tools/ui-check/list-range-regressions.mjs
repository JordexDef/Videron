import assert from 'node:assert/strict';
import {after,before,describe,it} from 'node:test';
import {chromium,webkit} from 'playwright-core';
import {serveFrontend} from './serve-frontend.mjs';

let host;
before(async()=>{host=await serveFrontend()});
after(()=>host?.close());
for(const engine of [chromium,webkit])describe(engine.name(),()=>{
  let browser;
  before(async()=>{browser=await engine.launch()});
  after(()=>browser?.close());
  for(const colorScheme of ['light','dark']){
    const launch=async t=>{
      const notes=Array.from({length:160},(_,i)=>({id:'n'+i,title:'Entry '+i,body:[],plain:'',
        modified:200-i,created:1,x:i*12,y:0,tags:[],links:[]}));
      const library={active:'personal',version:1,spaces:{personal:{notes,areas:[]}},plugins:[],view:{manualLayout:true}};
      const p=await browser.newPage({colorScheme,viewport:{width:980,height:640},reducedMotion:'reduce',
        storageState:{cookies:[],origins:[{origin:host.origin,localStorage:[
          {name:'videron.library.v1',value:JSON.stringify(library)}, {name:'videron.interface-language.v1',value:'en'}
        ]}]}});
      const errors=[];
      p.on('pageerror',e=>errors.push(e.message));
      t.after(async()=>{await p.close();assert.deepEqual(errors,[])});
      p.setDefaultTimeout(4000);
      await p.goto(host.origin);
      await p.locator('#workspace-view-list').click();
      const row=n=>p.locator('.note-row[data-note-id=n'+n+']');
      const check=n=>p.locator('.note-check[value=n'+n+']');
      const selected=()=>p.locator('.note-check:checked').evaluateAll(nodes=>nodes.map(el=>Number(el.value.slice(1))));
      return {p,row,check,selected};
    };
    it(colorScheme+' · shorten a range and combine it with separate picks',async t=>{
      const {p,row,check,selected}=await launch(t);
      const shift={modifiers:['Shift']},extend={modifiers:['Control','Shift']};
      await check(2).click();
      assert.ok(await p.locator('#list-selection').evaluate(bar=>
        document.querySelector('#list-stage').getBoundingClientRect().bottom<=bar.getBoundingClientRect().top));
      await row(5).click(shift);
      assert.deepEqual(await selected(),[2,3,4,5]);
      await check(3).click(shift);
      assert.deepEqual(await selected(),[2,3]);
      await row(1).click(shift);
      assert.deepEqual(await selected(),[1,2]);
      await row(4).click({modifiers:['Control']});
      await row(6).click(extend);
      assert.deepEqual(await selected(),[1,2,4,5,6]);
      await row(5).click(extend);
      assert.deepEqual(await selected(),[1,2,4,5]);
      await p.keyboard.press('Escape');
      assert.deepEqual(await selected(),[]);
      await check(3).click(shift);
      assert.deepEqual(await selected(),[3]);
    });
    it(colorScheme+' · select across batches, delete, undo and keep the affected row visible',async t=>{
      const {p,row,check,selected}=await launch(t);
      await check(94).click();
      await p.keyboard.press('Shift+ArrowDown');
      await p.keyboard.press('Shift+ArrowDown');
      assert.deepEqual(await selected(),[94,95,96]);
      await p.keyboard.press('Shift+ArrowUp');
      assert.deepEqual(await selected(),[94,95]);
      await p.keyboard.press('Delete');
      await p.getByRole('dialog').getByRole('button',{name:'Delete',exact:true}).click();
      await row(94).waitFor({state:'detached'});
      const focused=el=>{
        const r=el.getBoundingClientRect(),list=el.closest('#list-stage').getBoundingClientRect();
        return document.activeElement===el && r.top>=list.top-1 && r.bottom<=list.bottom+1;
      };
      assert.ok(await row(96).evaluate(focused));
      await p.keyboard.press('Control+z');
      await row(94).waitFor();
      assert.deepEqual(await selected(),[94,95]);
      assert.ok(await row(94).evaluate(focused));
    });
  }
});
