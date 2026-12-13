import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const occurrenceUXCases = {
  async 'search.occurrences-ux'({page,seed}) {
    // Let the real worker finish a page, then deliver that one message after
    // the user has entered a different query, like a slow large document.
    await page.addInitScript(()=>{
      window.Worker=class extends Worker {
        set onmessage(handler){
          super.onmessage=event=>{
            if(window.holdOccurrenceReply && event.data?.occurrences)window.sendLateOccurrence=()=>handler(event);
            else handler(event);
          };
        }
      };
    });
    for (const [theme,locale,width] of [['light','en',1000],['dark','ru',360]]) {
      const ru=locale==='ru';
      const code='const note = "orbit three";';
      const body=[{type:'paragraph',runs:[{text:'Orbit one'}]},{type:'paragraph',runs:[{text:'Orbit two'}]},
        {type:'code',language:'javascript',text:code}];
      const base={areaId:null,tags:[],links:[],x:0,y:0,created:1,modified:1};
      const many=Array.from({length:36},(_,i)=>'replay '+String(i+1).padStart(2,'0')).join('\n');
      await page.setViewportSize({width:1000,height:700});
      await page.emulateMedia({colorScheme:theme});
      await seed({areas:[],notes:[
        {...base,id:'a',title:'Orbit title',body:[{type:'paragraph',runs:[{text:'Recent'}]}],plain:'Recent',modified:3},
        {...base,id:'b',title:'Journal',body,plain:'Orbit one\nOrbit two\n'+code},
        {...base,id:'many',title:'Long log',type:'data',dataText:many,dataLanguage:'text',plain:many,body:[]},
      ]});
      await selectLanguage(page,locale);
      await page.setViewportSize({width,height:700});
      await page.locator('#search').click();
      const dialog=page.locator('.vs-panel'),q=dialog.locator('.query');
      await q.fill('orbit');
      const option=dialog.getByRole('option').filter({hasText:'Journal'});
      const browse=dialog.getByRole('button',{name:ru?'Совпадения в «Journal»':'Matches in “Journal”',exact:true});
      await browse.click();
      const bar=dialog.locator('.vs-occurrences');
      await page.waitForFunction(()=>/2\D+3/.test(document.querySelector('.vs-occurrences [role=status]')?.textContent));
      assert.equal(await browse.locator('.vs-hit-count').textContent(),'3');
      assert.match(await option.textContent(),/Orbit two/i);
      await bar.getByRole('button',{name:ru?'Следующее совпадение':'Next match',exact:true}).click();
      await page.waitForFunction(()=>/3\D+3/.test(document.querySelector('.vs-occurrences [role=status]')?.textContent));
      assert.match(await option.textContent(),/orbit three/);
      const open=bar.getByRole('button',{name:ru?'Открыть совпадение':'Open match',exact:true});
      assert.ok(await open.evaluate(n=>n===document.activeElement),'focus stays in the match controls at the last hit');
      await open.click();
      const source=page.locator('.ve-code-source');
      await page.waitForFunction(()=>document.activeElement?.classList.contains('ve-code-source'));
      assert.equal(await source.evaluate(n=>n.selectionStart),code.indexOf('orbit'));
      await page.locator('.ve-search-flash i').first().waitFor();
      await page.locator('.vd-editor .ve-head button').first().click();
      await q.waitFor();
      await page.waitForFunction(()=>/3\D+3/.test(document.querySelector('.vs-occurrences [role=status]')?.textContent));
      await q.press('Alt+ArrowLeft');
      await page.waitForFunction(()=>/2\D+3/.test(document.querySelector('.vs-occurrences [role=status]')?.textContent));
      await q.press('Enter');
      await page.waitForFunction(()=>document.activeElement?.textContent==='Orbit two');
      const selection=await page.evaluate(()=>({text:getSelection().toString(),start:getSelection().anchorOffset}));
      // The note's reveal can select the span or collapse to the opening caret.
      assert.equal(selection.start,0);
      await page.locator('.vd-editor .ve-head button').first().click();
      await q.fill('replay');
      await page.waitForFunction(()=>/1\D+32\+/.test(document.querySelector('.vs-occurrences [role=status]')?.textContent));
      for(let i=1;i<34;i++) {
        await q.press('Alt+ArrowRight');
        if(i===32)await page.waitForFunction(()=>/33\D+36/.test(document.querySelector('.vs-occurrences [role=status]')?.textContent));
      }
      assert.match(await bar.innerText(),/34\D+36/);
      assert.equal(await dialog.getByRole('option').locator('mark').textContent(),'replay');
      await q.fill('replay 01');
      await bar.waitFor({state:'hidden'});
      await page.waitForFunction(()=>document.querySelector('.vs-status')?.dataset.state==='ready' &&
        document.querySelector('.vs-results mark')?.textContent==='replay 01');
      assert.equal(await dialog.locator('.vs-browse-hits').count(),0);
      await page.evaluate(()=>{window.holdOccurrenceReply=true});
      await q.fill('orbit');
      await browse.click();
      await page.waitForFunction(()=>typeof window.sendLateOccurrence==='function');
      await q.fill('replay 34');
      await page.waitForFunction(()=>document.querySelector('.vs-results mark')?.textContent==='replay 34');
      await page.evaluate(()=>window.sendLateOccurrence());
      assert.equal(await bar.isVisible(),false);
      assert.equal(await q.inputValue(),'replay 34');
      assert.equal(await dialog.getByRole('option').locator('mark').textContent(),'replay 34');
    }
  }
};
