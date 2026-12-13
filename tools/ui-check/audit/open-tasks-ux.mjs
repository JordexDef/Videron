import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';
import {mkdir} from 'node:fs/promises';

const paragraph = text => ({type:'paragraph',runs:[{text}]});
const item = (text,state) => ({...paragraph(text),listStyle:state==='cancelled'?'task-choice':'task',taskState:state});
const note = (id,title,body,extra={}) => ({id,title,body,links:[],tags:[],x:0,y:0,...extra});

export const openTaskCases = {
  async 'workspace.open-tasks-ux'({page,seed,primary}) {
    const show = page.locator('.nav-item[data-page="tasks"]');
    const rows = page.locator('.workspace-task-link');
    const row = text => rows.filter({has:page.getByText(text,{exact:true})});
    const back = () => page.locator('.ve-head button').first().click();
    for (const [theme,language,width] of [['light','en',1024],['dark','ru',375]]) {
      await page.emulateMedia({colorScheme:theme});
      await page.setViewportSize({width:1024,height:690});
      const body=Array.from({length:36},(_,i)=>paragraph('Field observation '+(i+1)));
      const board={version:2,elements:[{id:'text-area',type:'text',x:10,y:15,w:340,h:100,text:'',body:[item('Check the bearings')]}]};
      const drawing={version:2,elements:[{...board.elements[0],body:[item('Visit the lookout')]}]};
      await seed({areas:[],notes:[
        note('field','Field notes',[...body,item('Call the studio'),item('Book tickets','done'),item('Old plan','cancelled')]),
        note('board','Sketchbook',[],{type:'canvas',board}),
        note('log','Travel log',[{type:'drawing',board:drawing}]),
        note('idea','Trip idea',[paragraph('[ ] A literal example')]),
        note('child','Review the route',[],{agentTask:{rootId:'idea',key:'route',weight:2,status:'working',result:''}}),
        note('locked','',[],{plain:'',sealed:'opaque'})
      ]});
      await selectLanguage(page,language);
      await page.setViewportSize({width,height:690});
      if (!await show.isVisible()) await page.locator('#sidebar-toggle').click();
      await show.click();
      await rows.first().waitFor();
      assert.deepEqual(await rows.locator('strong').allTextContents(),['Call the studio','Check the bearings','Visit the lookout','Review the route']);
      assert.deepEqual(await rows.locator('small').allTextContents(),['Field notes','Sketchbook','Travel log',language==='en'?'Idea “Trip idea”':'Идея «Trip idea»']);
      assert.equal(await page.locator('.workspace-task-count').innerText(),'4');
      assert.ok(await rows.first().evaluate(el=>el.getBoundingClientRect().right<=innerWidth));
      if (page.context().browser()?.browserType().name()==='chromium') {
        await mkdir('output/qa/task-management',{recursive:true});
        await page.screenshot({path:'output/qa/task-management/open-tasks-'+theme+'.png'});
      }
      await row('Call the studio').focus();
      await page.keyboard.press('Delete');
      assert.equal(await rows.count(),4);
      await row('Call the studio').press('Enter');
      await page.waitForFunction(()=>document.activeElement?.textContent==='Call the studio');
      await page.keyboard.press(primary+'+Enter');
      await back();
      assert.equal(await row('Call the studio').count(),0);
      await row('Check the bearings').click();
      await page.waitForFunction(()=>document.activeElement?.textContent==='Check the bearings');
      await back();
      await row('Visit the lookout').click();
      await page.waitForFunction(()=>document.activeElement?.textContent==='Visit the lookout');
      await page.keyboard.press(primary+'+Enter');
      const embeddedItem=page.locator('.ve-inline-board .ve-task-row');
      assert.equal(await embeddedItem.getAttribute('data-task-state'),'done');
      await page.keyboard.press(primary+'+z');
      assert.equal(await embeddedItem.getAttribute('data-task-state'),'pending');
      await embeddedItem.getByRole('checkbox').first().click();
      await back();
      await row('Review the route').click();
      const status=page.locator('.ve-agent-state');
      assert.equal(await status.inputValue(),'working');
      assert.ok(await status.evaluate(el=>el===document.activeElement));
      await status.selectOption('done');
      await back();
      assert.deepEqual(await rows.locator('strong').allTextContents(),['Check the bearings']);
      await page.locator('.workspace-task-create').click();
      await page.waitForFunction(()=>document.activeElement?.matches('.ve-task-row [contenteditable=true]'));
      await page.keyboard.insertText('Bring the notebook');
      await page.keyboard.press('Enter');
      await page.keyboard.insertText('Send the itinerary');
      await page.keyboard.press(primary+'+Enter');
      await back();
      assert.deepEqual(await rows.locator('strong').allTextContents(),['Check the bearings','Bring the notebook']);
      await page.reload();
      if (!await show.isVisible()) await page.locator('#sidebar-toggle').click();
      await show.click();
      await row('Bring the notebook').waitFor();
      assert.deepEqual(await rows.locator('strong').allTextContents(),['Check the bearings','Bring the notebook']);
      await page.setViewportSize({width:1024,height:690});
      const currentSpace=await page.locator('#space-name').innerText();
      const switchTo=async name=>{
        await page.locator('#workspace-switch').click();
        await page.getByRole('menuitemradio',{name,exact:true}).click();
        await page.waitForFunction(value=>document.querySelector('#space-name').textContent===value,name);
        await show.click();
      };
      await switchTo(language==='ru'?'Пример карты':'Demo map');
      assert.equal(await row('Bring the notebook').count(),0);
      await switchTo(currentSpace);
      assert.deepEqual(await rows.locator('strong').allTextContents(),['Check the bearings','Bring the notebook']);
    }
  }
};
