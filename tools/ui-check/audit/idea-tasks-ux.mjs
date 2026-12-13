import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const ideaTaskCases = {
  async 'editor.idea-task-list'({page, seed, openNote}) {
    for (const [theme,lang,width] of [['light','en',1000],['dark','ru',375]]) {
      const ru = lang==='ru';
      const parentTitle = ru ? 'Подготовить выпуск' : 'Prepare the release';
      const base = {areaId:null,x:0,y:0,tags:[],links:[],body:[]};
      const task = (id,title,status,weight=1) => ({
        ...base,id,title,links:['idea'],agentTask:{rootId:'idea',key:id,status,weight,result:''}
      });
      const next = ru ? 'Опубликовать сборку' : 'Publish the build';
      const blocked = ru ? 'Согласовать текст' : 'Approve release notes';
      const working = ru ? 'Проверить сборку' : 'Verify the build';
      const cancelled = ru ? 'Записать видео' : 'Record a video';
      await page.setViewportSize({width:1000,height:700});
      await page.emulateMedia({colorScheme:theme});
      await seed({areas:[],notes:[
        {...base,id:'idea',title:parentTitle},task('next',next,'pending'),task('cancel',cancelled,'cancelled'),
        task('done',ru?'Собрать версию':'Build the release','done',ru?3:1000),
        task('working',working,'working'),{...task('blocked',blocked,'blocked'),
          agentTask:{rootId:'idea',key:'blocked',status:'blocked',weight:1,result:ru?'Ждём ответ редактора.':'Waiting for editorial review.'}},
        {...base,id:'protected',title:'',plain:'',links:['idea'],sealed:'ciphertext'}
      ]});
      await selectLanguage(page,lang);
      await openNote('idea');
      await page.setViewportSize({width,height:700});
      const panel = page.getByRole('region',{name:ru?'Задачи идеи':'Idea tasks',exact:true});
      const active = panel.locator('.ve-agent-active');
      const planCount = panel.locator('.ve-agent-count');
      const closed = panel.locator('.ve-agent-closed > summary');
      const button = (parent,name) => parent.getByRole('button',{name,exact:true});
      await panel.waitFor();
      assert.deepEqual(await active.getByRole('button').allTextContents(),[blocked,working,next]);
      assert.equal(await planCount.textContent(),ru?'Готово: 1 из 4':'1 of 4 done');
      assert.ok((await panel.locator('.ve-agent-percent').innerText()).includes(ru?'50%':'99%'));
      assert.equal(await panel.locator('details[open] .ve-agent-closed[open]').count(),0);
      assert.equal(await panel.locator('[data-focus-key="open-protected"]').count(),0);
      await panel.scrollIntoViewIfNeeded();
      assert.ok(await panel.evaluate(n=>n.scrollWidth<=n.clientWidth+1));
      const blockedCheck = active.getByRole('checkbox').first();
      await blockedCheck.focus();
      await page.keyboard.press('Space');
      await planCount.filter({hasText:ru?'Готово: 2 из 4':'2 of 4 done'}).waitFor();
      assert.ok(await active.getByRole('checkbox').first().evaluate(n=>n===document.activeElement));
      await closed.click();
      const closedTasks = panel.locator('.ve-agent-closed');
      const restore = button(closedTasks,(ru?'Вернуть в очередь':'Mark as pending')+' · '+cancelled);
      await restore.focus();
      await page.keyboard.press('Enter');
      await button(active,cancelled).waitFor();
      assert.ok(await active.getByRole('checkbox').last().evaluate(n=>n===document.activeElement));
      await button(closedTasks,blocked).click();
      const status = page.getByRole('combobox',{name:ru?'Статус задачи':'Task status',exact:true});
      await status.waitFor();
      assert.equal(await status.inputValue(),'done');
      const result = panel.locator('.ve-agent-result p');
      assert.equal(await result.textContent(),ru?'Ждём ответ редактора.':'Waiting for editorial review.');
      await status.selectOption('working');
      assert.equal(await status.inputValue(),'working');
      await status.selectOption('blocked');
      assert.equal(await status.inputValue(),'blocked');
      await button(panel,parentTitle).click();
      await button(active,blocked).waitFor();
      assert.deepEqual(await active.getByRole('button').allTextContents(),[blocked,working,next,cancelled]);
      await page.locator('.vd-editor .ve-head button').first().click();
      await page.locator('.vd-editor').waitFor({state:'hidden'});
      await page.reload();
      await page.setViewportSize({width:1000,height:700});
      await openNote('idea');
      assert.deepEqual(await active.getByRole('button').allTextContents(),[blocked,working,next,cancelled]);

      const body = Array.from({length:48},(_,index)=>({type:'paragraph',runs:[{text:'Paragraph '+index}]}));
      const children = Array.from({length:8},(_,index)=>task('p'+index,'Step '+index,'pending'));
      const quick = {...base,id:'quick',title:'Quick plan',type:'quick',body:body.slice(0,3)};
      const canvas = {...base,id:'canvas',title:'Canvas plan',type:'canvas',board:{version:1,elements:[]}};
      const withChild = parent => {
        const note = task(parent.id+'-child','One task','pending');
        return {...note,links:[parent.id],agentTask:{...note.agentTask,rootId:parent.id}};
      };
      await seed({areas:[],notes:[{...base,id:'idea',title:'Long plan',body},...children,
        quick,withChild(quick),canvas,withChild(canvas)]});
      await selectLanguage(page,lang);
      await openNote('idea');
      const precedes = (panel,selector)=>panel.evaluate((node,selector)=>{
        const editor = node.closest('.vd-editor');
        const y = node.getBoundingClientRect().top;
        return y >= editor.getBoundingClientRect().top && y < innerHeight &&
          Boolean(node.compareDocumentPosition(editor.querySelector(selector)) & Node.DOCUMENT_POSITION_FOLLOWING);
      },selector);
      assert.ok(await precedes(panel,'.ve-content'));
      const more = panel.locator('.ve-agent-extra > summary');
      const visibleChecks = panel.getByRole('checkbox');
      assert.equal(await visibleChecks.count(),5);
      assert.equal(await more.textContent(),ru?'Показать ещё · 3':'Show more · 3');
      await more.focus();
      await page.keyboard.press('Enter');
      await panel.locator('.ve-agent-extra[open]').waitFor();
      assert.equal(await visibleChecks.count(),8);
      await page.keyboard.press('Tab');
      assert.equal(await page.evaluate(()=>document.activeElement.dataset.focusKey),'task-p5');
      await page.keyboard.press('Space');
      await planCount.filter({hasText:ru?'Готово: 1 из 8':'1 of 8 done'}).waitFor();
      assert.equal(await visibleChecks.count(),7);
      assert.equal(await page.evaluate(()=>document.activeElement.dataset.focusKey),'task-p6');
      for (const [id,content] of [['quick','.ve-quick-list'],['canvas','.ve-board-host']]) {
        await page.locator('.vd-editor .ve-head button').first().click();
        await page.locator('.vd-editor').waitFor({state:'hidden'});
        await openNote(id);
        assert.ok(await precedes(panel,content));
        assert.equal(await panel.getByRole('checkbox').count(),1);
      }
    }
  }
};
