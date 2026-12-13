import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const toolbarUXCases = {
  async 'editor.checklist-ux'({page,seed,openNote,primary}) {
    for (const [theme,language,width] of [['light','en',1000],['dark','ru',360]]) {
      const ru=language==='ru', dock=page.locator('.ve-toolbar.ve-under-head');
      await page.emulateMedia({colorScheme:theme});
      await page.setViewportSize({width:1000,height:670});
      await seed({areas:[],notes:[{id:'tasks',title:'Field notes',x:0,y:0,tags:[],links:[],
        body:[{type:'paragraph',runs:[{text:'Pack notebook'}]}]},
        {id:'canvas-tasks',title:'Trip canvas',type:'canvas',board:{version:2,elements:[]},body:[],plain:'',tags:[],links:[],x:120,y:0}]});
      await selectLanguage(page,language);
      await openNote('tasks');
      await page.setViewportSize({width,height:670});
      const checklist=dock.getByRole('button',{name:ru?'Чек-лист':'Checklist',exact:true});
      const rows=page.locator('.ve-content .ve-text[contenteditable=true]');
      const items=page.locator('.ve-content .ve-task-row');
      const states=()=>items.evaluateAll(nodes=>nodes.map(el=>el.dataset.taskState));
      await rows.first().click();
      await rows.first().press(primary==='Meta'?'Meta+ArrowRight':'End');
      if(width>600)assert.ok(await checklist.evaluate(el=>parseFloat(getComputedStyle(el).fontSize)>0),'Checklist label is visible when starting a list');
      await checklist.click();
      assert.equal(await checklist.getAttribute('aria-pressed'),'true');
      assert.equal(await checklist.evaluate(el=>getComputedStyle(el).fontSize),'0px','Active style is named once in the paragraph selector');
      await page.keyboard.press('Enter');await page.keyboard.type('Send route');
      await page.keyboard.press('Enter');await page.keyboard.press('Enter');
      await page.keyboard.type('Weather notes');
      assert.deepEqual(await rows.allTextContents(),['Pack notebook','Send route','Weather notes']);
      assert.deepEqual(await states(),['pending','pending']);
      await rows.first().press(primary+'+Enter');
      await rows.nth(1).click();await dock.getByRole('combobox').selectOption('task-choice');
      const cancel=items.nth(1).locator('[data-outcome=cancelled]');
      assert.equal(await cancel.textContent(),ru?'Отменить':'Cancel');
      await cancel.focus();await page.keyboard.press('Space');
      assert.equal(await cancel.textContent(),ru?'Отменено':'Cancelled');
      assert.deepEqual(await states(),['done','cancelled']);
      await cancel.press('Space');assert.deepEqual(await states(),['done','pending']);
      await page.keyboard.press(primary+'+z');assert.deepEqual(await states(),['done','cancelled']);
      // Extend the selection backwards across a pending paragraph and a previously cancelled item.
      await rows.last().click();await rows.last().press(primary==='Meta'?'Meta+ArrowRight':'End');
      await page.keyboard.press('Shift+ArrowUp');await page.keyboard.press('Shift+ArrowUp');
      await checklist.click();
      assert.deepEqual(await states(),['done','cancelled','pending']);
      await checklist.click();assert.deepEqual(await states(),[]);
      await page.keyboard.press(primary+'+z');assert.deepEqual(await states(),['done','cancelled','pending']);
      await page.keyboard.press(primary+'+z');assert.deepEqual(await states(),['done','cancelled']);
      assert.ok(await dock.evaluate(el=>el.clientWidth===el.scrollWidth && el.offsetHeight<=48));
      assert.ok(await dock.locator('.ve-insert-trigger').evaluate(el=>el.scrollWidth<=el.clientWidth),'Insert label stays inside its button');
      await page.locator('.ve-head button').first().click();
      await page.setViewportSize({width:1000,height:670});
      await openNote('tasks');
      assert.deepEqual(await states(),['done','cancelled']);
      assert.deepEqual(await rows.allTextContents(),['Pack notebook','Send route','Weather notes']);
      await page.locator('.ve-head button').first().click();
      await openNote('canvas-tasks');
      await page.getByRole('button',{name:ru?'Текст':'Text',exact:true}).click();
      await page.locator('.vb-stage').click({position:{x:180,y:200}});
      await page.keyboard.insertText('Canvas checklist');
      const bubble=page.locator('.ve-canvas-toolbar:visible');
      await bubble.getByRole('button',{name:ru?'Чек-лист':'Checklist',exact:true}).click();
      await bubble.getByRole('combobox').selectOption('task-choice');
      const canvasItem=page.locator('.vb-rich-frame .ve-task-row');
      await canvasItem.locator('[data-outcome=cancelled]').click();
      assert.equal(await canvasItem.getAttribute('data-task-state'),'cancelled');
      await page.locator('.ve-canvas-editor .ve-head button').first().click();
      await openNote('canvas-tasks');
      assert.equal(await canvasItem.getAttribute('data-task-state'),'cancelled');
      assert.equal(await canvasItem.locator('.ve-text').textContent(),'Canvas checklist');
    }
  },
  'editor.insert-menu-ux': async ({page, seed, openNote, primary}) => {
    const text='First middle last';
    await seed({areas:[],notes:[{id:'draft',title:'Toolbar draft',x:0,y:0,tags:[],links:[],
      body:[{type:'paragraph',runs:[{text}]}],plain:text}]});
    await openNote('draft');
    const toolbar=page.locator('.ve-toolbar.ve-under-head');
    const insert=toolbar.getByRole('button',{name:'Insert',exact:true});
    const menu=page.getByRole('menu',{name:'Insert',exact:true});
    const rows=page.locator('.ve-content .ve-text[contenteditable=true]');
    const item=name=>menu.getByRole('menuitem',{name,exact:true});
    for(const theme of ['dark','light']){
      await page.emulateMedia({colorScheme:theme});
      await page.waitForFunction(mode=>document.documentElement.dataset.theme===mode,theme);
      for(const width of [640,390,360]){
        await page.setViewportSize({width,height:520});
        assert.ok(await toolbar.evaluate(el=>el.offsetHeight<=48 && el.scrollWidth===el.clientWidth),'Toolbar fits one line');
        await insert.focus();await page.keyboard.press('ArrowDown');
        assert.deepEqual(await menu.getByRole('menuitem').allTextContents(),
          ['Paragraph','Checklist item','Cancellable checklist item','Image','Drawing','Table','Code block','Horizontal rule','Link to folder']);
        assert.ok(await item('Paragraph').evaluate(el=>el===document.activeElement));
        await page.keyboard.press('End');
        assert.ok(await item('Link to folder').evaluate(el=>el===document.activeElement));
        await page.keyboard.press('Home');await page.keyboard.press('ArrowDown');
        assert.ok(await item('Checklist item').evaluate(el=>el===document.activeElement));
        const bounds=await menu.boundingBox();
        assert.ok(bounds.width<=224 && bounds.x>=0 && bounds.y>=0 && bounds.x+bounds.width<=width && bounds.y+bounds.height<=520);
        await page.keyboard.press('Escape');
        assert.equal(await menu.count(),0);
        assert.ok(await insert.evaluate(el=>el===document.activeElement));
      }

      // Capture a non-terminal selection before opening the menu by keyboard.
      // Last-word fallback would append an empty code block and lose this selection.
      await rows.first().focus();
      await page.keyboard.press(primary==='Meta'?'Meta+ArrowLeft':'Home');
      for(let i=0;i<6;i++)await page.keyboard.press('ArrowRight');
      for(let i=0;i<6;i++)await page.keyboard.press('Shift+ArrowRight');
      await insert.focus();await page.keyboard.press('Enter');
      await item('Code block').focus();await page.keyboard.press('Enter');
      assert.equal(await page.locator('.ve-code-source').inputValue(),'middle');
      assert.deepEqual(await rows.allTextContents(),['First ',' last']);
      await page.keyboard.press(primary+'+z');
      assert.deepEqual(await rows.allTextContents(),[text]);
      assert.equal(await page.locator('.ve-code-source').count(),0);
      assert.equal(await page.evaluate(()=>getSelection().toString()),'middle');

      await rows.first().focus();
      await page.keyboard.press(primary==='Meta'?'Meta+ArrowRight':'End');
      await insert.click();await item('Cancellable checklist item').click();
      assert.equal(await page.getByRole('checkbox',{name:'Task cancelled'}).count(),1);
      await page.keyboard.type('Next');
      assert.deepEqual(await rows.allTextContents(),[text,'Next']);
      await page.keyboard.press(primary+'+z');await page.keyboard.press(primary+'+z');
      assert.deepEqual(await rows.allTextContents(),[text]);
    }
    for(const [language,moreLabel,increase,undo,redo,find] of [
      ['en','More actions','Increase indent','Undo','Redo','Find in note'],
      ['ru','Ещё','Увеличить отступ','Отменить','Повторить','Найти в заметке']
    ]){
      if(language==='ru'){
        await page.locator('.ve-head button').first().click();
        await selectLanguage(page,language);await openNote('draft');
      }
      const more=toolbar.getByRole('button',{name:moreLabel,exact:true});
      const commands=page.getByRole('menu',{name:moreLabel,exact:true});
      for(const theme of ['dark','light']){
        await page.emulateMedia({colorScheme:theme});
        await page.waitForFunction(mode=>document.documentElement.dataset.theme===mode,theme);
        await page.setViewportSize({width:360,height:520});
        assert.ok(await toolbar.evaluate(el=>el.offsetHeight<=48 && el.scrollWidth===el.clientWidth));
        await rows.first().focus();
        await page.keyboard.press(primary==='Meta'?'Meta+ArrowLeft':'Home');await page.keyboard.press('ArrowRight');
        await more.focus();await page.keyboard.press('ArrowDown');
        const command=name=>commands.getByRole('menuitem',{name:new RegExp('^'+name)});
        await command(increase).focus();await page.keyboard.press('Enter');
        assert.ok(await rows.first().evaluate(el=>el===document.activeElement && getSelection().focusOffset===1));
        assert.equal(await rows.first().evaluate(el=>parseFloat(el.style.marginInlineStart)),20);
        await more.click();await command(undo).click();
        assert.ok(await rows.first().evaluate(el=>!parseFloat(el.style.marginInlineStart)));
        await more.click();await command(redo).click();
        assert.equal(await rows.first().evaluate(el=>parseFloat(el.style.marginInlineStart)),20);
        await more.click();await command(undo).click();
        await more.click();await command(find).click();await page.locator('.note-find:visible').waitFor();
        await page.keyboard.press('Escape');
        await more.click();
        await page.setViewportSize({width:960,height:520});await commands.waitFor({state:'hidden'});
        assert.ok(!await more.isVisible());
        assert.ok(await toolbar.getByRole('button',{name:increase,exact:true}).isVisible());
      }
    }
  }
};
