import assert from 'node:assert/strict';

export const textUXCases = {
  async 'board.canvas-text-ux'({page, seed, openNote, primary}) {
    for (const scheme of ['light','dark']) {
      await page.emulateMedia({colorScheme:scheme});
      await seed({areas:[], notes:[{
        id:'text-board', title:'Text board', type:'canvas', board:{version:2,elements:[]},
        body:[], plain:'', x:0, y:0, tags:[], links:[]
      }]});
      await openNote('text-board');
      await page.waitForFunction(mode=>document.documentElement.dataset.theme===mode,scheme);
      const stage=page.locator('.vb-stage');
      await page.getByRole('button',{name:'Text',exact:true}).click();
      await stage.click({position:{x:180,y:200}});
      const frame=page.locator('.vb-rich-frame');
      const row=frame.locator('.ve-text').first();
      await page.keyboard.insertText('First chapter');
      assert.equal(await row.textContent(),'First chapter');
      await row.press('Home');
      for (let i=0;i<5;i++) await page.keyboard.press('ArrowRight');
      await page.keyboard.press('Escape');
      const placement=()=>frame.evaluate(n=>[n.style.left,n.style.top]);
      const initial=await placement();
      async function drag(x,y,dx,dy) {
        await page.mouse.move(x,y);
        await page.mouse.down();
        await page.mouse.move(x+dx,y+dy,{steps:9});
        await page.mouse.up();
      }
      const box=await frame.boundingBox();
      await drag(box.x+box.width*.6,box.y+box.height*.7,82,38);
      const moved=await placement();
      assert.notDeepEqual(moved,initial,'The blank interior moves the text area');
      assert.ok(await stage.evaluate(n=>n===document.activeElement));
      await page.keyboard.press(primary+'+z');
      assert.deepEqual(await placement(),initial);
      await page.keyboard.press(primary+'+Shift+z');
      assert.deepEqual(await placement(),moved);
      await page.keyboard.press('Enter');
      assert.ok(await row.evaluate(n=>n===document.activeElement),'Enter resumes editing the selected area');
      await page.keyboard.insertText(' draft');
      assert.equal(await row.textContent(),'First draft chapter');
      await page.keyboard.press('Escape');
      const grip=frame.getByRole('button',{name:'Move text area'});
      const g=await grip.boundingBox();
      await drag(g.x+g.width/2,g.y+g.height/2,-44,27);
      assert.notDeepEqual(await placement(),moved,'The grip works even when the field is full');
      await row.click();
      await page.keyboard.press('End');
      await page.keyboard.insertText('.');
      assert.equal(await row.textContent(),'First draft chapter.');
      // A click without movement on the same grab surface still continues the text.
      await page.keyboard.press('Escape');
      const current=await frame.boundingBox();
      await frame.click({position:{x:current.width/2,y:current.height*.7}});
      await page.keyboard.insertText(' Notes');
      assert.equal(await row.textContent(),'First draft chapter. Notes');
      await page.locator('.ve-canvas-editor .ve-head button').first().click();
      await openNote('text-board');
      assert.equal(await row.textContent(),'First draft chapter. Notes');
    }
  }
};
