import assert from 'node:assert/strict';
import {after,before,describe,it} from 'node:test';
import {chromium,webkit} from 'playwright-core';
import {serveFrontend} from './serve-frontend.mjs';

let host;
before(async()=>{host=await serveFrontend()});
after(()=>host?.close());

async function openTasks(t,browser,colorScheme,{duplicate=false}={}){
  const body=Array.from({length:96},(_,i)=>({type:'paragraph',listStyle:'task',runs:[{text:'Task '+(i+1)}]}));
  if(duplicate)body[5].runs[0].text='Task 29';
  const notes=[{id:'checks',title:'Release checks',body,plain:body.map(b=>b.runs[0].text).join('\n'),tags:[],links:[],x:0,y:0}];
  const library={version:1,active:'personal',spaces:{personal:{areas:[],notes}},plugins:[],view:{manualLayout:true}};
  const p=await browser.newPage({colorScheme,reducedMotion:'reduce',viewport:{width:1080,height:700},
    storageState:{cookies:[],origins:[{origin:host.origin,localStorage:[
      {name:'videron.library.v1',value:JSON.stringify(library)}, {name:'videron.interface-language.v1',value:'en'}
    ]}]}});
  const errors=[];
  p.on('pageerror',err=>errors.push(err.message));
  t.after(async()=>{await p.close();assert.deepEqual(errors,[])});
  p.setDefaultTimeout(12000);
  await p.goto(host.origin);
  await p.locator('.nav-item[data-page="tasks"]').click();
  await p.locator('.workspace-task-link').first().waitFor();
  return p;
}

async function openItem(p,text){
  const link=p.locator('.workspace-task-link').filter({has:p.getByText(text,{exact:true})});
  await link.press('Enter');
  await p.waitForFunction(label=>document.activeElement?.textContent===label,text);
}

async function backTo(p,label,count){
  await p.locator('.ve-head button').first().click();
  await p.locator('.vd-editor').waitFor({state:'detached'});
  assert.equal(await p.locator('.workspace-task-count').innerText(),String(count));
  assert.equal(await p.evaluate(()=>document.activeElement.querySelector('strong')?.textContent),label);
  await p.waitForFunction(()=>{
    const box=document.activeElement.getBoundingClientRect(),list=document.querySelector('#list-stage').getBoundingClientRect();
    return box.top>=list.top && box.bottom<=list.bottom;
  });
}

for(const engine of [chromium,webkit])describe(engine.name(),()=>{
  let browser;
  before(async()=>{browser=await engine.launch()});
  after(()=>browser?.close());
  for(const theme of ['light','dark'])describe(theme,()=>{
    it('follows a task pushed past Show more by an insertion, then advances on completion',async t=>{
      const p=await openTasks(t,browser,theme);
      assert.equal(await p.locator('.workspace-task-link').count(),80);
      await openItem(p,'Task 80');
      await p.locator('.ve-task-row .ve-text').nth(78).press('End');
      await p.keyboard.press('Enter');
      await p.keyboard.insertText('New item');
      assert.equal(await p.locator('.ve-task-row .ve-text').nth(79).innerText(),'New item');
      await backTo(p,'Task 80',97);
      await p.keyboard.press('Enter');
      await p.waitForFunction(()=>document.activeElement?.textContent==='Task 80');
      await p.keyboard.press('Control+Enter');
      await backTo(p,'Task 81',96);
    });
    it('keeps focus after undo and skips completed tasks even when a label repeats',async t=>{
      const p=await openTasks(t,browser,theme,{duplicate:true});
      const item=p.locator('.workspace-task-link').nth(28);
      await item.press('Enter');
      await p.waitForFunction(()=>document.activeElement?.textContent==='Task 29');
      await p.keyboard.press('Control+Enter');
      await p.keyboard.press('Control+z');
      await backTo(p,'Task 29',96);
      assert.ok(await item.evaluate(el=>document.activeElement===el));
      await p.keyboard.press('Enter');
      await p.waitForFunction(()=>document.activeElement?.textContent==='Task 29');
      await p.keyboard.press('Control+Enter');
      await backTo(p,'Task 30',95);
    });
  });
});
