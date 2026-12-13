import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';
import { filterUXCases } from './search-filter-ux.mjs';
import { occurrenceUXCases } from './search-occurrences-ux.mjs';
import { mapSearchUXCases } from './search-map-ux.mjs';

const dialog = (p) => p.getByRole('dialog', { name: 'Search notes', exact: true });
const query = (p) => dialog(p).getByRole('combobox', { name: 'Search query' });
const note = (id, title, text, other = {}) => ({
  id,
  title,
  plain: text,
  body: [{ type: 'paragraph', runs: [{ text }] }],
  tags: [],
  links: [],
  x: 0,
  y: 0,
  created: 1,
  modified: 1,
  ...other
});
const area = (id, parentId) => ({ id, name: id, color: '#8295b1', parentId });
async function found(p, titles) {
  await p.waitForFunction(
    (expected) => {
      const rows = document.querySelector('.vs-results');
      if (
        !rows ||
        rows.getAttribute('aria-busy') === 'true' ||
        document.querySelector('.vs-status')?.dataset.state !== 'ready'
      )
        return false;
      const names = [...rows.querySelectorAll('[role=option] strong')].map((n) => n.textContent).sort();
      return JSON.stringify(names) === JSON.stringify(expected);
    },
    [...titles].sort()
  );
}
async function start(p, primary) {
  await p.locator('#graph').focus();
  await p.keyboard.press(primary + '+k');
  await query(p).waitFor();
}
async function openFilters(dialog) {
  const toggle=dialog.getByRole('button',{name:'Filters',exact:true})
  if(await toggle.getAttribute('aria-expanded')!=='true')await toggle.click()
}
async function back(p) {
  await p.locator('.vd-editor .ve-head button').first().click();
  await query(p).waitFor();
}
async function expectTitle(p, title) {
  await p.waitForFunction((v) => document.querySelector('.vd-editor .ve-title')?.value === v, title);
}

// Compare the actual paint around each bubble at the same camera position.
// This also catches a renderer that applies an overlay to the whole canvas.
async function bubbleTiles(p, notes, camera) {
  await p.mouse.move(2,2);
  return p.locator('#graph').evaluate(async (canvas, {notes,camera}) => {
    await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
    const box=canvas.getBoundingClientRect(), ratio=canvas.width/box.width;
    const tile=document.createElement('canvas');
    tile.width=tile.height=Math.round(100*ratio);
    const ctx=tile.getContext('2d');
    return notes.map(({x,y}) => {
      const left=(box.width/2+(x-camera.x)*camera.zoom)*ratio-tile.width/2;
      const top=(box.height/2+(y-camera.y)*camera.zoom)*ratio-tile.height/2;
      ctx.drawImage(canvas,Math.round(left),Math.round(top),tile.width,tile.height,0,0,tile.width,tile.height);
      return tile.toDataURL();
    });
  }, {notes,camera});
}

export const cases = {
  async 'search.result-context'({page:p, seed}) {
    const dataText='Account,State\r\nNorth,ready\r\nSouth,archived';
    for (const [theme,lang,width] of [['light','en',1024],['dark','ru',360]]) {
      await p.setViewportSize({width:1024,height:720});
      await p.emulateMedia({colorScheme:theme});
      await seed({areas:[area('Work'),area('North','Work')],notes:[
        note('data','Customer ledger','',{dataText,dataLanguage:'csv',type:'data',areaId:'North',body:[]}),
        note('text','Team update','The client is ready.',{areaId:'Work'})
      ]});
      await selectLanguage(p,lang);
      await p.setViewportSize({width,height:720});
      await p.locator('#search').click();
      const panel=p.locator('.vs-panel'),input=panel.locator('.query');
      await input.fill('ready');
      const row=panel.getByRole('option').filter({hasText:'Customer ledger'});
      await row.locator('mark').waitFor();
      assert.equal(await panel.locator('.vs-space-name').textContent(),await p.locator('#space-name').textContent());
      assert.equal(await row.locator('.vs-location').textContent(),'Work / North');
      assert.match(await row.locator('.vs-result-type').textContent(),/CSV/);
      assert.equal(await row.locator('.note-summary small').textContent(),'North,ready');
      assert.equal(await row.locator('mark').textContent(),'ready');
      assert.ok(await panel.evaluate(n=>n.scrollWidth<=n.clientWidth));
      await row.click();
      await p.locator('.vd-data-search-hit').first().waitFor();
      assert.equal(await p.locator('.vd-data-search-hit').first().innerText(),'ready');
    }
  },
  ...filterUXCases,
  ...occurrenceUXCases,
  ...mapSearchUXCases,
  async 'search.quick-entry-location'({page:p, seed}) {
    const instant = Date.UTC(2026, 8, 15, 8, 30);
    for (const [theme,lang] of [['light','en'],['dark','ru']]) {
      const entries=['Newer unrelated entry', 'Reminder: check the valve tomorrow.', 'Older unrelated entry'];
      const body=entries.map((text,i)=>({type:'paragraph',id:'entry-'+i,created:instant-i*86400000,runs:[{text}]}));
      body[1].runs=[{text:'Reminder: check the '},{text:'valve',bold:true},{text:' tomorrow.'}];
      await p.emulateMedia({colorScheme:theme});
      await seed({areas:[],notes:[note('log','Workshop',entries.join('\n'),{type:'quick',body})]});
      await selectLanguage(p,lang);
      await p.locator('#search').click();
      const search=p.locator('.vs-panel'),input=search.getByRole('combobox').first();
      await input.fill('valve');
      const result=search.getByRole('option');
      await result.locator('mark').waitFor();
      assert.equal(await result.locator('.note-summary small.vs-hit').textContent(),entries[1]);
      assert.equal(await result.locator('time').getAttribute('datetime'),new Date(body[1].created).toISOString());
      await input.press('Enter');
      const hit=p.locator('.ve-quick-entry-text[data-entry-id="entry-1"]');
      await p.locator('.ve-quick-editor .ve-search-flash i').first().waitFor();
      assert.ok(await hit.evaluate(el=>el===document.activeElement));
      await p.locator('.ve-quick-editor .ve-head button').first().click();
      await input.waitFor();
      assert.equal(await input.inputValue(),'valve');
    }
  },
  async 'search.highlight-map'({ page:p, primary, seed }) {
    const notes=[
      note('one','Signed','Contract', {x:-150,y:-70,areaId:'Work'}),
      note('two','Draft','Contract', {x:150,y:-70,areaId:'Child'}),
      note('three','Calendar','Lunch', {x:-150,y:100,areaId:'Work'}),
      note('four','Personal agreement','Contract', {x:150,y:100}),
      note('locked','','', {x:0,y:15,areaId:'Work',sealed:'Contract',body:[]})
    ];
    const distant=note('far','Archive','Contract',{x:3400,y:1000});
    await seed({areas:[{...area('Work'),mapStyle:'folder',anchor:{x:50,y:-40}},area('Child','Work')],notes:[...notes,distant]});
    const canvas=p.locator('#graph'), box=await canvas.boundingBox();
    await canvas.focus();
    await p.keyboard.press('h');
    await p.mouse.move(box.x+80,box.y+100);
    await p.mouse.down();
    await p.mouse.move(box.x+120,box.y+125,{steps:4});
    await p.mouse.up();
    await p.keyboard.press('v');
    await p.getByRole('button',{name:'Zoom in',exact:true}).click();
    const key='videron.map-camera.v1.personal';
    const origin=await (await p.waitForFunction(key=>{
      const camera=JSON.parse(localStorage.getItem(key));
      return camera?.zoom>1 && camera.x<0 && camera.y<0 && camera;
    },key)).jsonValue();
    const other=notes[3],before=await bubbleTiles(p,[other],origin);
    await start(p,primary);
    const d=dialog(p),q=query(p),show=d.getByRole('button',{name:'Highlight on map',exact:true});
    await q.fill('nothing matches');
    await found(p,[]);
    assert.ok(await show.isDisabled());
    await q.fill('Contract');
    await openFilters(d);
    await d.getByRole('combobox',{name:'Folder or grid'}).selectOption('Work');
    await found(p,['Signed','Draft']);
    await show.click();
    await d.waitFor({state:'hidden'});
    await p.locator('#clear-map-search').waitFor();
    assert.match(await p.locator('#map-search-count').innerText(),/\b2\b/);
    const match=p.locator('.is-match');
    const marker=p.getByRole('button',{name:'Open folder “Work”',exact:true});
    await marker.and(match).waitFor();
    assert.deepEqual(await bubbleTiles(p,[other],origin),before,'An unrelated note is not repainted');
    await marker.click();
    const folder=p.getByRole('region',{name:'Work',exact:true});
    await folder.getByRole('button',{name:'Signed',exact:true}).and(match).waitFor();
    await folder.getByRole('button',{name:'Child',exact:true}).and(match).waitFor();
    assert.equal(await folder.getByRole('button',{name:'Calendar',exact:true}).and(match).count(),0);
    await folder.getByRole('button',{name:'Close folder',exact:true}).click();
    await p.mouse.click(box.x+box.width/2+(other.x-origin.x)*origin.zoom,box.y+box.height/2+(other.y-origin.y)*origin.zoom);
    await p.locator('#selection').getByText(other.title,{exact:true}).waitFor();
    await p.getByRole('button',{name:'Zoom in',exact:true}).click();
    assert.notEqual(await p.locator('#actual-size').innerText(),Math.round(origin.zoom*100)+'%');
    await p.keyboard.press('Escape');
    await p.locator('#clear-map-search').waitFor({state:'hidden'});
    assert.equal(await p.locator('#actual-size').innerText(),Math.round(origin.zoom*100)+'%');
    assert.equal(await marker.and(match).count(),0);
    await canvas.focus();
    await p.keyboard.press('Escape');
    const restored=await bubbleTiles(p,[other],origin);
    assert.deepEqual(restored,before,'Esc restores the original camera and unmarked bubbles');

    await start(p,primary);
    await q.fill('Signed');
    await found(p,['Signed']);
    await q.fill('Archive');
    await q.press(primary+'+Enter');
    await p.locator('#clear-map-search').waitFor();
    await p.mouse.click(box.x+box.width/2,box.y+box.height/2);
    await p.locator('#selection').getByText(distant.title,{exact:true}).waitFor();
    await p.locator('#clear-map-search').click();
    assert.deepEqual(await bubbleTiles(p,[other],origin),restored,'Closing a distant result restores the same view');
  },
  async 'search.highlight-editor'({ page:p, primary, seed, openNote }) {
    const matches=Array.from({length:80},(_,i)=>note('n'+i,'Reference '+i,'Archive',{x:i*80}));
    await seed({areas:[],notes:[note('draft','Working draft','Field'),...matches]});
    await openNote('draft');
    const paragraph=p.locator('.ve-text').first();
    await paragraph.click();
    await paragraph.press(primary==='Meta'?'Meta+ArrowRight':'End');
    await p.keyboard.insertText(' notes');
    await p.keyboard.press(primary+'+Shift+f');
    const d=dialog(p),q=query(p);
    await q.fill('Archive');
    await p.waitForFunction(()=>document.querySelector('.vs-status[data-state=ready]')?.textContent.includes('80'));
    assert.ok(await d.getByRole('option').count()<matches.length,'Only visible rows should be mounted');
    await d.getByRole('button',{name:'Highlight on map',exact:true}).click();
    await p.locator('#clear-map-search').waitFor();
    assert.match(await p.locator('#map-search-count').innerText(),/\b80\b/);
    await p.locator('#search').click();
    await q.waitFor();
    assert.equal(await q.inputValue(),'Archive');
    await q.press('Escape');
    await p.locator('#clear-map-search').waitFor();
    await p.keyboard.press('Escape');
    await expectTitle(p,'Working draft');
    assert.equal(await paragraph.innerText(),'Field notes');
  },
  async 'search.draft-return'({ page: p, primary, openNote, seed }) {
    await seed({
      areas: [],
      notes: [
        note('draft', 'Field log', 'Copper'),
        note('a', 'Harbor', 'zebra', { modified: 30 }),
        note('b', 'Meadow', 'zebra', { modified: 20 })
      ]
    });
    await openNote('draft');
    const paragraph = p.locator('.ve-text').first();
    await paragraph.click();
    await paragraph.press(primary === 'Meta' ? 'Meta+ArrowRight' : 'End');
    await p.keyboard.insertText('Ω');
    await p.keyboard.press(primary + '+Shift+f');
    const q = query(p);
    await q.fill('CopperΩ');
    await found(p, ['Field log']);
    await q.fill('zebra');
    await found(p, ['Harbor', 'Meadow']);
    assert.deepEqual(await dialog(p).locator('[role=option] strong').allTextContents(), ['Harbor', 'Meadow']);
    await q.press('ArrowDown');
    await q.press('Enter');
    await expectTitle(p, 'Meadow');
    await back(p);
    await found(p, ['Harbor', 'Meadow']);
    assert.equal(await q.inputValue(), 'zebra');
    assert.equal(await dialog(p).locator('[role=option][aria-selected=true] strong').innerText(), 'Meadow');
    assert.deepEqual(await dialog(p).locator('[role=option] strong').allTextContents(), ['Harbor', 'Meadow']);
    await q.press('Escape');
    await expectTitle(p, 'Field log');
    assert.equal(await paragraph.innerText(), 'CopperΩ');
    await p.reload();
    await openNote('draft');
    assert.equal(await paragraph.innerText(), 'CopperΩ');
  },
  async 'search.area-filters'({ page: p, primary, seed }) {
    const notes = [
      note('parent', 'Parent pin', 'Fox', { areaId: 'Parent', pinned: true }),
      note('child', 'Child pin', 'Fox', { areaId: 'Child', pinned: true }),
      note('lo', 'Lowercase', 'fox', { areaId: 'Child', pinned: true }),
      note('loose', 'Unpinned', 'Fox', { areaId: 'Parent' }),
      note('other', 'Other area', 'Fox', { areaId: 'Other', pinned: true }),
      note('root', 'Outside', 'Fox', { pinned: true })
    ];
    await seed({ areas: [area('Parent'), area('Child', 'Parent'), area('Other')], notes });
    await start(p, primary);
    await query(p).fill('Fox');
    await found(
      p,
      notes.map((n) => n.title)
    );
    const d = dialog(p),
      scope = d.getByRole('combobox', { name: 'Folder or grid' });
    await openFilters(d);
    await scope.selectOption('Parent');
    await found(p, ['Parent pin', 'Child pin', 'Unpinned', 'Lowercase']);
    await d.getByRole('button', { name: 'Match case' }).click();
    await found(p, ['Parent pin', 'Child pin', 'Unpinned']);
    await d.getByRole('button', { name: 'Pinned only' }).click();
    await found(p, ['Parent pin', 'Child pin']);
    await scope.selectOption('Child');
    await found(p, ['Child pin']);
    await scope.selectOption('_none');
    await found(p, ['Outside']);
    await query(p).fill('fox');
    await found(p, []);
    await d.getByRole('button', { name: 'Clear filters' }).click();
    await found(p, notes.map(n=>n.title));
    assert.equal(await query(p).inputValue(), 'fox');
    assert.equal(await query(p).evaluate(el=>el===document.activeElement),true);
    assert.equal(await scope.inputValue(), '');
    assert.equal(await d.getByRole('button', {name:'Pinned only'}).getAttribute('aria-pressed'),'false');
    await query(p).press('Escape');
  },
  async 'search.regex-code'({ page: p, primary, seed }) {
    const text = Array.from({ length: 120 }, (_, i) =>
      i === 108 ? 'Message(ERR-42);' : 'log(' + i + ');'
    ).join('\n');
    await seed({
      areas: [],
      notes: [note('code', 'Trace', text, { body: [{ type: 'code', language: 'javascript', text }] })]
    });
    await start(p, primary);
    const d = dialog(p),
      q = query(p);
    await openFilters(d);
    await d.getByRole('button', { name: 'Regular expression' }).click();
    await q.fill('(');
    await p.locator('.vs-status[data-state=error]').waitFor();
    assert.match(await p.locator('.vs-status').innerText(), /invalid regular expression/i);
    await q.press('Enter');
    assert.equal(await d.isVisible(), true);
    assert.equal(await q.getAttribute('aria-invalid'), 'true');
    await d.getByRole('button',{name:'Search as text'}).click();
    await found(p,['Trace']);
    assert.equal(await q.inputValue(),'(');
    assert.equal(await q.getAttribute('aria-invalid'),null);
    assert.equal(await q.evaluate(el=>el===document.activeElement),true);
    await d.getByRole('button', { name: 'Regular expression' }).click();
    const pattern = 'ERR-\\d{2}';
    await q.fill(pattern);
    await found(p, ['Trace']);
    assert.equal(await d.getByRole('option').locator('mark').innerText(), 'ERR-42');
    await q.press('Enter');
    await expectTitle(p, 'Trace');
    const field = p.locator('.ve-code-source');
    await p.locator('.ve-search-flash i').first().waitFor();
    assert.equal(await field.evaluate((f) => f.selectionStart), text.indexOf('ERR-42'));
    assert.deepEqual(await field.evaluate((f) => [f === document.activeElement, f.scrollTop > 0]), [
      true,
      true
    ]);
    const hit = await p.locator('.ve-search-flash i').first().boundingBox();
    const box = await field.boundingBox();
    assert.ok(hit.y >= box.y && hit.y + hit.height <= box.y + box.height + 1);
    await back(p);
    await found(p, ['Trace']);
    assert.equal(await q.inputValue(), pattern);
    assert.equal(
      await d.getByRole('button', { name: 'Regular expression' }).getAttribute('aria-pressed'),
      'true'
    );
    await q.press('Escape');
  },
  async 'search.space-isolation'({ page: p, primary, origin }) {
    await p.goto(origin + '/__qa_seed');
    const spaces = {
      personal: { name: 'North', areas: [], notes: [note('part', 'North journal', 'shared NorthOnly')] },
      south: { name: 'South', areas: [], notes: [note('part', 'South journal', 'shared SouthOnly')] }
    };
    await p.evaluate((spaces) => {
      localStorage.setItem(
        'videron.library.v1',
        JSON.stringify({ version: 3, active: 'personal', spaces, plugins: [], view: { manualLayout: true } })
      );
    }, spaces);
    await p.goto(origin);
    await start(p, primary);
    const q = query(p);
    await q.fill('shared');
    await found(p, ['North journal']);
    await q.press('Enter');
    await expectTitle(p, 'North journal');
    await back(p);
    await found(p, ['North journal']);
    await q.press('Escape');
    await p.locator('#workspace-switch').click();
    await p.getByRole('menuitemradio', { name: 'South', exact: true }).click();
    await p.waitForFunction(() => document.querySelector('#space-name').textContent === 'South');
    await start(p, primary);
    assert.equal(await q.inputValue(), '');
    await q.fill('shared');
    await found(p, ['South journal']);
    await q.fill('NorthOnly');
    await found(p, []);
    await q.press('Escape');
  },
  async 'search.latest-enter'({ page: p, primary, seed }) {
    await seed({ areas: [], notes: [note('left', 'Plateau', 'granite'), note('right', 'Marsh', 'willow')] });
    await start(p, primary);
    const q = query(p);
    await q.fill('granite');
    await found(p, ['Plateau']);
    await q.fill('willow');
    await q.press('Enter');
    await expectTitle(p, 'Marsh');
    await back(p);
    await found(p, ['Marsh']);
    await q.fill('not-in-any-note');
    await q.press('Enter');
    await found(p, []);
    assert.equal(await dialog(p).isVisible(), true);
    await q.press('Escape');
  }
};
