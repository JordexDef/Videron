import assert from 'node:assert/strict';

const notes = ['Meeting agenda', 'Design sketch', 'Budget'].map((title, i) => ({
  id: 'selection-' + i, title, plain: '', body: [], x: (i - 1) * 140, y: 0,
  created: 1, modified: 1, tags: [], links: [], pinned: true
}));

export const selectionCases = {
  async 'map.marquee-feedback'({page, seed, primary}) {
    const tray={id:'tray',name:'Reference',color:'#8295b1',grid:{cols:2,rows:1,x:50,y:0,spacing:90}};
    const items=notes.map((n,i)=>({...n,x:[-130,-60,50][i],...(i===2?{areaId:'tray',slot:0}:{})}));
    const hint=page.locator('.map-drop-hint');
    for (const theme of ['light','dark']) for (const reducedMotion of ['reduce','no-preference']) {
      await page.emulateMedia({colorScheme:theme,reducedMotion});
      await seed({notes:items,areas:[tray]});
      await page.waitForFunction(t=>document.documentElement.dataset.theme===t,theme);
      const box=await page.locator('#graph').boundingBox();
      const move=(x,y)=>page.mouse.move(box.x+box.width/2+x,box.y+box.height/2+y,{steps:4});
      await move(-195,-60);await page.mouse.down();
      await move(-180,-40);await hint.getByText('Nothing selected',{exact:true}).waitFor();
      await move(-25,40);await hint.getByText('Notes: 2',{exact:true}).waitFor();
      await move(175,50);await hint.getByText('Entire grid “Reference”',{exact:true}).waitFor();
      await page.mouse.up();await hint.waitFor({state:'hidden'});
      await page.keyboard.press('Delete');
      await page.waitForFunction(()=>{
        const space=JSON.parse(localStorage.getItem('videron.library.v1')).spaces.personal;
        return space.areas.length===0 && space.notes.length===3;
      });
      await page.keyboard.press(primary+'+z');
      await page.getByRole('treeitem',{name:'Reference',exact:true}).waitFor();
      await move(-195,-60);await page.mouse.down();await move(-25,40);
      await hint.getByText('Notes: 2',{exact:true}).waitFor();
      await page.keyboard.press('Escape');await page.mouse.up();await hint.waitFor({state:'hidden'});
    }
  },
  async 'map.selection-by-caption'({ page, seed, primary }) {
    // Click the title that the canvas actually painted, independently of its hit test.
    await page.addInitScript(() => {
      const captions = new Map(), draw = CanvasRenderingContext2D.prototype.fillText;
      window.mapTestCaptions = captions;
      CanvasRenderingContext2D.prototype.fillText = function (text, x, y, ...rest) {
        if (this.canvas.id === 'graph') captions.set(text, { x, y });
        return draw.call(this, text, x, y, ...rest);
      };
    });
    const graph = page.locator('#graph'), bar = page.locator('.map-area-action');
    const summary = page.locator('#selection strong');
    async function point(title) {
      await page.waitForFunction(title => window.mapTestCaptions?.has(title), title);
      return graph.evaluate((canvas, title) => {
        const {x, y} = window.mapTestCaptions.get(title), box = canvas.getBoundingClientRect();
        return {x: box.x + x, y: box.y + y};
      }, title);
    }

    for (const theme of ['light', 'dark']) {
      await page.emulateMedia({colorScheme: theme});
      await seed({notes, areas: []});
      await page.waitForFunction(theme => document.documentElement.dataset.theme === theme, theme);
      const first = await point(notes[0].title), second = await point(notes[1].title);
      await page.mouse.click(first.x, first.y);
      await summary.filter({hasText: notes[0].title}).waitFor();
      await page.keyboard.down('Shift');
      try { await page.mouse.click(second.x, second.y); }
      finally { await page.keyboard.up('Shift'); }
      await bar.getByRole('button', {name:'Group', exact:true}).waitFor();
      assert.equal(await bar.getByRole('status').innerText(), '2 selected');
      assert.equal(await bar.getByRole('button', {name:'Move to folder…', exact:true}).count(), 1);
      // The title can also be the handle for the entire selection.
      const handle = await point(notes[1].title);
      await page.mouse.move(handle.x, handle.y);await page.mouse.down();
      await page.mouse.move(handle.x + 42, handle.y - 36, {steps: 6});await page.mouse.up();
      await page.waitForFunction(() => {
        const [a,b,c] = JSON.parse(localStorage.getItem('videron.library.v1')).spaces.personal.notes;
        return a.x === -98 && b.x === 42 && c.x === 140;
      });
      await page.keyboard.press(primary + '+z');
      await page.waitForFunction(() => JSON.parse(localStorage.getItem('videron.library.v1')).spaces.personal.notes[1].x === 0);
      await page.keyboard.press('Escape');
      await bar.waitFor({state:'hidden'});

      const box = await graph.boundingBox();
      const centre = {x: box.x + box.width/2, y: box.y + box.height/2};
      await page.mouse.move(centre.x - 195, centre.y - 62);await page.mouse.down();
      await page.mouse.move(centre.x + 45, centre.y + 48, {steps: 6});await page.mouse.up();
      await bar.getByRole('status').filter({hasText:'2 selected'}).waitFor();
      await page.keyboard.press('Escape');await bar.waitFor({state:'hidden'});

      const toggleTitles = async () => {
        await page.locator('#view').click();
        await page.getByRole('menuitemcheckbox', {name:'Note titles', exact:true}).click();
      };
      await toggleTitles();
      await page.mouse.click(first.x, first.y);
      assert.equal(await summary.isVisible(), false, 'A hidden title must leave the map available for selection');
      await page.evaluate(() => window.mapTestCaptions.clear());
      await toggleTitles();
      const again = await point(notes[0].title);
      await page.mouse.dblclick(again.x, again.y);
      await page.locator('.vd-editor:not(.ve-embedded-editor)').waitFor();
    }
  }
};
