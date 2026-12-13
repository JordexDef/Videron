import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const quickMapUXCases = {
  async 'map.quick-capture-ux'({page, seed, openNote, primary}) {
    for (const [theme,language] of [['light','en'],['dark','ru']]) {
      const ru = language==='ru';
      await page.setViewportSize({width:980,height:720});
      await page.emulateMedia({colorScheme:theme});
      await seed({areas:[],notes:[{id:'ideas',title:'Ideas',type:'quick',x:0,y:0,pinned:true,body:[
        {id:'older',type:'paragraph',created:1,runs:[{text:'Existing entry'}]}
      ],plain:'Existing entry',tags:[],links:[]}]});
      await selectLanguage(page,language);
      await page.waitForFunction(mode=>document.documentElement.dataset.theme===mode,theme);
      await page.evaluate(()=>{
        window.micRequests=0;
        localStorage.setItem('videron.voice.v1',JSON.stringify({language:'en',model:'fast'}));
        window.go={main:{App:{VoiceStatus(){window.micRequests++;return {supported:true,ready:false};},
          PrepareVoice(){},TranscribeVoice(){}}}};
      });
      const graph=page.locator('#graph');
      const actions=page.locator('.map-quick-actions');
      const entry=actions.getByRole('button',{name:ru?'Добавить запись':'Add entry',exact:true});
      const mic=actions.getByRole('button',{name:ru?'Надиктовать запись':'Dictate an entry',exact:true});
      const draft=page.getByRole('dialog',{name:ru?'Новая запись':'New entry',exact:true});
      const input=draft.getByRole('textbox');
      const save=draft.getByRole('button',{name:ru?'Сохранить':'Save',exact:true});
      const card=page.locator('.map-reading');
      for (const width of [980,360]) {
        await page.setViewportSize({width,height:720});
        await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
        const bounds=await graph.boundingBox();
        const x=bounds.x+bounds.width/2, y=bounds.y+bounds.height/2;
        await page.mouse.move(x,y,{steps:4});
        if (width===980) await page.mouse.wheel(0,-475);
        await card.waitFor();
        await entry.waitFor();
        assert.ok(await mic.isVisible());
        assert.ok((await entry.innerText()).trim(),'the action is named before hovering over it');
        const preview=await card.boundingBox(), toolbar=await actions.boundingBox();
        assert.ok(preview.x>=toolbar.x+toolbar.width || toolbar.x>=preview.x+preview.width ||
          preview.y>=toolbar.y+toolbar.height || toolbar.y>=preview.y+preview.height,'preview and capture controls must stay separate');
        await page.mouse.move(preview.x+preview.width/2,preview.y+preview.height/2,{steps:10});
        await card.getByText(width===980?'Existing entry':'New entry 980',{exact:true}).waitFor();
        if (width===360) {
          await card.getByRole('button',{name:ru?'Следующий фрагмент':'Next excerpt',exact:true}).click();
          await card.getByText('Existing entry',{exact:true}).waitFor();
        }
        await page.mouse.move(x,y,{steps:6});
        await entry.press('Enter');
        assert.ok(await input.evaluate(n=>n===document.activeElement));
        assert.equal(await page.evaluate(()=>window.micRequests),0,'typing never opens the microphone');
        assert.equal(await save.isDisabled(),true);
        await input.fill('Draft '+width);
        assert.equal((await save.innerText()).trim(),ru?'Сохранить':'Save');
        const panel=await draft.boundingBox(), controls=await save.boundingBox();
        assert.ok(panel.x>=0 && panel.x+panel.width<=width && controls.x>=panel.x && controls.x+controls.width<=width);
        await input.press('Escape');
        await draft.waitFor({state:'hidden'});
        await entry.press('Enter');
        assert.equal(await input.inputValue(),'Draft '+width);
        await draft.getByRole('button',{name:ru?'Отбросить черновик':'Discard draft',exact:true}).click();
        await entry.click();
        assert.equal(await input.inputValue(),'');
        await input.fill('New entry '+width);
        if(width===360)await input.press(primary+'+Enter');
        else await save.click();
        await draft.waitFor({state:'hidden'});
        assert.equal(await page.locator('#toast').innerText(),ru?'Запись добавлена':'Entry added');
        await page.mouse.move(0,0);
      }
      await page.setViewportSize({width:980,height:720});
      await openNote('ideas');
      assert.deepEqual(await page.locator('.ve-quick-entry-text').allTextContents(),['New entry 360','New entry 980','Existing entry']);

      await seed({areas:[],notes:[]});
      await selectLanguage(page,language);
      await page.getByRole('button',{name:ru?'Добавить':'Add',exact:true}).click();
      await page.getByRole('menuitem',{name:ru?'Быстрая заметка':'Quick note',exact:true}).click();
      assert.equal(await input.inputValue(),'');
      await input.press('Escape');
      await draft.waitFor({state:'hidden'});
      const bounds=await graph.boundingBox();
      await page.mouse.move(bounds.x+bounds.width/2,bounds.y+bounds.height/2,{steps:5});
      await page.mouse.wheel(0,-475);
      await entry.waitFor();
      assert.equal(await card.isVisible(),false,'an empty note has no reading preview');
      await entry.click();
      await input.fill('My first entry');
      await save.click();
      await draft.waitFor({state:'hidden'});
      assert.equal(await page.locator('#toast').innerText(),ru?'Запись добавлена':'Entry added');
    }
  }
};
