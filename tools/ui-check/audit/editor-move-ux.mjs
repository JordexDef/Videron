import assert from 'node:assert/strict';

const paragraph = text => ({type:'paragraph', runs:[{text}]});

export const moveCases = {
  async 'editor.move-block-gutter'({page, primary, seed, openNote}) {
    for (const theme of ['light', 'dark']) {
      await page.setViewportSize({width:1180, height:800});
      await page.emulateMedia({colorScheme:theme});
      await seed({areas:[], notes:[{
        id:'blocks', title:'Move blocks', x:0, y:0, links:[], tags:[], bodyVersion:1,
        body:[paragraph('Alpha'), {type:'code', language:'text', text:'initial value'}, {type:'divider'}, paragraph('Omega')]
      }]});
      await openNote('blocks');
      if (theme === 'dark') await page.setViewportSize({width:420, height:700});
      await page.waitForFunction(t => document.documentElement.dataset.theme === t, theme);
      const content = page.locator('.ve-main > .ve-content');
      const rows = content.locator(':scope > *');
      const grip = page.getByRole('button', {name:'Move block', exact:true});
      const order = () => rows.evaluateAll(items => items.map(el =>
        el.querySelector('textarea')?.value ?? (el.classList.contains('ve-rule') ? 'rule' : el.textContent)));
      const original = ['Alpha', 'inside code', 'rule', 'Omega'];
      const moved = ['Alpha', 'rule', 'Omega', 'inside code'];
      await content.locator('.ve-code-source').fill('inside code');
      assert.deepEqual(await order(), original);
      await rows.first().hover();
      await grip.click();
      assert.equal(await page.getByRole('button', {name:'Move up', exact:true}).isDisabled(), true);
      await page.getByRole('button', {name:'Move down', exact:true}).click();
      assert.deepEqual(await order(), ['inside code', 'Alpha', 'rule', 'Omega']);
      await page.keyboard.press(primary + '+z');
      assert.deepEqual(await order(), original);
      await rows.nth(1).hover();
      await grip.waitFor();
      const start = await grip.boundingBox();
      const last = await rows.last().boundingBox();
      assert.ok(start.x >= 0 && start.x + start.width <= last.x);
      await page.mouse.move(start.x + start.width / 2, start.y + start.height / 2);
      await page.mouse.down();
      await page.mouse.move(last.x + 30, last.y + last.height - 1, {steps:10});
      await page.locator('.ve-reorder-line').waitFor();
      await page.keyboard.press('Escape');
      await page.mouse.up();
      assert.deepEqual(await order(), original);
      assert.equal(await content.locator('.ve-move-landed').count(),0);
      await rows.nth(1).hover();
      await page.mouse.move(start.x + start.width / 2, start.y + start.height / 2);
      await page.mouse.down();
      await page.mouse.move(last.x + 30, last.y + last.height - 1, {steps:10});
      await page.locator('.ve-reorder-line').waitFor();
      await page.mouse.up();
      assert.deepEqual(await order(), moved);
      assert.equal(await content.locator('.ve-move-landed .ve-code-source').inputValue(),'inside code');
      assert.equal(await page.locator('.ve-move-status').textContent(),'Block moved to position 4 of 4');
      assert.equal(await page.getByRole('button', {name:'Move up', exact:true}).count(), 0, 'Dragging leaves the menu closed');
      await page.keyboard.press(primary + '+z');
      assert.deepEqual(await order(), original);
      assert.equal(await content.locator('.ve-move-landed').count(),0);
      await page.keyboard.press(primary + '+Shift+z');
      assert.deepEqual(await order(), moved);
      await page.keyboard.press(primary + '+z');
      await rows.nth(1).hover();
      await grip.focus();
      await page.keyboard.press('ArrowDown');
      // The mouse stays over the original position while the document reflows.
      await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
      const landedBox=await content.locator('.ve-move-landed').boundingBox(), gripBox=await grip.boundingBox();
      assert.ok(gripBox.y+gripBox.height/2>=landedBox.y && gripBox.y+gripBox.height/2<=landedBox.y+landedBox.height);
      await page.keyboard.press('ArrowDown');
      assert.deepEqual(await order(), moved);
      await page.locator('.vd-editor .ve-head button').first().click();
      await page.locator('.vd-editor').waitFor({state:'hidden'});
      await page.setViewportSize({width:1180, height:800});
      await page.reload();
      await openNote('blocks');
      assert.deepEqual(await order(), moved);

      const sheet = {id:'prices', type:'table', name:'Prices', x:0, y:0, w:360, h:180,
        rows:3, cols:2, cells:{A1:'4', A2:'=A1*2', B1:'Tickets'}};
      await seed({areas:[], notes:[{id:'table', title:'Itinerary', x:0, y:0, links:[], tags:[],
        body:[paragraph('Top'), {type:'drawing', board:{version:2, elements:[sheet]}}, paragraph('Tail')]}]});
      await openNote('table');
      const table = page.locator('[data-table-id="prices"]');
      const cell = address => table.locator('[data-vt-addr="' + address + '"]');
      await cell('A1').click();
      await page.keyboard.press('F2');
      await page.locator('.vt-editor:visible').fill('21');
      const source = await grip.boundingBox();
      const tail = await rows.last().boundingBox();
      await page.mouse.move(source.x + 12, source.y + 12);
      await page.mouse.down();
      await page.mouse.move(tail.x + 30, tail.y + tail.height - 1, {steps:12});
      await page.locator('.ve-reorder-line').waitFor();
      await page.mouse.up();
      async function checkTable(index) {
        assert.equal(await rows.nth(index).getAttribute('data-note-embed'), 'tables');
        assert.deepEqual(await Promise.all(['A1','A2','B1'].map(addr => cell(addr).textContent())),
          ['21','42','Tickets']);
      }
      await checkTable(2);
      assert.deepEqual(await rows.nth(2).evaluate(row=>{
        const line=getComputedStyle(row,'::after');
        return [getComputedStyle(row).animationName,line.width,line.height];
      }),['none','2px','32px']);
      await page.keyboard.press(primary + '+z');
      await checkTable(1);
      await page.keyboard.press(primary + '+Shift+z');
      await checkTable(2);
      await page.locator('.vd-editor .ve-head button').first().click();
      await page.locator('.vd-editor').waitFor({state:'hidden'});
      await page.reload();
      await openNote('table');
      await checkTable(2);
    }
    await seed({areas:[], notes:[{
      id:'long', title:'Long note', x:0, y:0, links:[], tags:[], bodyVersion:1,
      body:Array.from({length:100}, (_, i) => paragraph('Paragraph ' + i))
    }]});
    await openNote('long');
    const scroll = page.locator('.ve-scroll');
    const rows = page.locator('.ve-main > .ve-content > *');
    await rows.first().hover();
    const grip = await page.getByRole('button', {name:'Move block', exact:true}).boundingBox();
    const last = await scroll.boundingBox();
    await page.mouse.move(grip.x + 12, grip.y + 12);
    await page.mouse.down();
    await page.mouse.move(last.x + last.width / 2, last.y + last.height - 4, {steps:7});
    await page.waitForFunction(() => document.querySelector('.ve-scroll').scrollTop > 220);
    await page.mouse.up();
    assert.ok((await rows.allTextContents()).indexOf('Paragraph 0') > 15);
  },
  async 'editor.reorder-feedback'({page,seed,openNote}) {
    for (const theme of ['light','dark']) for (const motion of ['no-preference','reduce']) {
      await page.emulateMedia({colorScheme:theme,reducedMotion:motion});
      const body=Array.from({length:14},(_,i)=>({...paragraph('Field log '+i),id:'entry-'+i,created:1700000000000-i*60000}));
      await seed({areas:[],notes:[{id:'log',type:'quick',title:'Field notes',x:0,y:0,tags:[],links:[],body}]});
      await openNote('log');
      await page.setViewportSize({width:980,height:600});
      const grip=page.locator('.ve-quick-grip');
      await grip.first().focus();
      for (let i=0;i<9;i++) await page.keyboard.press('ArrowDown');
      const landed=page.locator('.ve-move-landed');
      assert.equal(await landed.getAttribute('data-entry-id'),'entry-0');
      assert.ok(await landed.locator('.ve-quick-grip').evaluate(el=>{
        const bounds=el.getBoundingClientRect(),scroll=el.closest('.ve-scroll').getBoundingClientRect();
        return document.activeElement===el && bounds.top>=scroll.top-1 && bounds.bottom<=scroll.bottom+1;
      }));
      const style=await landed.evaluate(el=>{
        const row=getComputedStyle(el),line=getComputedStyle(el,'::after');
        return [row.boxShadow,row.animationName,line.width,line.height,line.animationName];
      });
      assert.deepEqual(style,['none','none','2px','32px',motion==='reduce'?'none':'ve-move-landed']);
      await landed.waitFor({state:'detached'});
      assert.equal(await grip.nth(9).evaluate(el=>el===document.activeElement),true);
      await page.locator('.vd-editor .ve-head button').first().click();
      await page.locator('.vd-editor').waitFor({state:'hidden'});

      // Start inside an already unlocked note using the real credentials block.
      await page.evaluate(async ()=>{
        const {openEditor}=await import('/editor.js');
        openEditor({note:{id:'accounts',title:'Accounts',links:[],tags:[],body:[{type:'credentials',
          entries:['Alpha','Beta','Gamma'].map(resource=>({resource,login:'',password:''}))}]},
          isProtected:()=>true,onChange(){}});
      });
      const entries=page.locator('.ve-credential-entry');
      await entries.first().locator('.ve-credential-entry-grip').focus();
      await page.keyboard.press('ArrowDown');
      assert.equal(await landed.locator('[data-credential-field="resource"]').inputValue(),'Alpha');
      assert.equal(await entries.nth(1).locator('.ve-credential-entry-grip').evaluate(el=>el===document.activeElement),true);
    }
  }
};
