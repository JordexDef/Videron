import assert from 'node:assert/strict';
import {after, before, describe, it} from 'node:test';
import {chromium, webkit} from 'playwright-core';
import {spatialFolderFixture} from './audit/spatial-folder-ux.mjs';
import {serveFrontend} from './serve-frontend.mjs';

let host;
before(async()=>{host=await serveFrontend()});
after(()=>host?.close());
const key='videron.library.v1';
const button=(root,name)=>root.getByRole('button',{name,exact:true});
const folderNote=(page,id)=>page.locator('.folder-note[data-note-id="'+id+'"]');
const view=(page,mode)=>page.locator('.map-folder-panel [data-folder-view="'+mode+'"]');
const shiftClick=locator=>locator.click({modifiers:['Shift']});
const menuItem=(page,name)=>page.getByRole('menuitem',{name,exact:true});
const press=(p,key)=>p.keyboard.press(key);

async function load(browser,t,colorScheme,space){
  const library={version:1,active:'personal',spaces:{personal:space},plugins:[],view:{manualLayout:true}};
  const p=await browser.newPage({viewport:{width:1280,height:820},reducedMotion:'reduce',colorScheme,
    storageState:{cookies:[],origins:[{origin:host.origin,localStorage:[
      {name:key,value:JSON.stringify(library)}, {name:'videron.interface-language.v1',value:'en'},
      {name:'videron.map-camera.v1.personal',value:JSON.stringify({x:0,y:0,zoom:1})}
    ]}]}});
  const errors=[];
  p.on('pageerror',err=>errors.push(err.message));
  t.after(async()=>{await p.close();assert.deepEqual(errors,[])});
  p.setDefaultTimeout(5000);
  await p.goto(host.origin);
  await p.locator('.map-folder-marker').waitFor();
  return p;
}
async function saved(page,condition){
  const until=Date.now()+4500;
  for(;;){
    const data=await page.evaluate(key=>JSON.parse(localStorage.getItem(key)).spaces.personal,key);
    if(condition(data))return data;
    if(Date.now()>until)assert.fail('Expected persisted state: '+condition);
    await page.waitForTimeout(50);
  }
}
async function moveMenu(p,one,two){
  const item=id=>p.locator('.tree-note-link[data-note-id="'+id+'"]');
  await shiftClick(item(one));await shiftClick(item(two));
  await item(two).click({button:'right'});
  await p.getByText('Move to folder…',{exact:true}).click();
}
function desk(){
  const data=spatialFolderFixture();
  data.areas[0].folderLayoutVersion=1;
  data.notes.push({...data.notes[2],id:'second',title:'Second',pinned:false,x:135,y:-40});
  return data;
}
function spreadDesk(count){
  const space=desk(),base=space.notes[2];
  space.areas[1].anchor={x:7800,y:-5140};
  space.notes=Array.from({length:count},(_,i)=>({
    ...base,id:'n'+i,title:'Plan '+String(i+1).padStart(2,'0'),pinned:false,
    created:i+1,modified:i+1,x:i*2200,y:i*300
  })).reverse();
  for(const id of ['one','two'])space.notes.push({...base,id,title:id,areaId:'shelf'});
  return space;
}

async function dragBy(page,item,dx,dy){
  const box=await item.boundingBox();
  const x=box.x+box.width/2,y=box.y+box.height/2;
  await page.mouse.move(x,y);await page.mouse.down();
  await page.mouse.move(x+dx,y+dy,{steps:10});await page.mouse.up();
}

for(const engine of [chromium,webkit])describe(engine.name(),()=>{
  let browser;
  before(async()=>{browser=await engine.launch()});
  after(()=>browser?.close());
  for(const theme of ['light','dark'])describe(theme,()=>{
    it('direct map links keep the first circle while the tree can find a target beyond the first page',async t=>{
      const space=spreadDesk(66);
      space.notes.push(...desk().notes.slice(0,2).map(n=>({...n,mapGroupId:undefined})));
      space.mapInk=[];
      const p=await load(browser,t,theme,space);
      const bounds=await p.locator('#graph').boundingBox(),x=bounds.x+bounds.width/2,y=bounds.y+bounds.height/2;
      await p.mouse.click(x-215,y-65,{button:'right'});
      await menuItem(p,'Move to folder…').waitFor();
      await menuItem(p,'Link to another note').click();
      await p.locator('#link-message').waitFor();
      assert.match(await p.locator('#link-hint').innerText(),/Plan/);
      await p.mouse.click(x-135,y-55);
      await saved(p,s=>s.notes.find(n=>n.id==='memo').links.includes('script'));
      const tree=p.locator('.tree-note-link[data-note-id="n65"]');
      await tree.click({button:'right'});
      await menuItem(p,'Link to another note').click();
      const picker=p.getByRole('dialog',{name:'Link to another note'});
      const count=await picker.getByRole('button').count();
      await button(picker,'Show more').click();
      assert.ok(await picker.getByRole('button').count()>count);
      await picker.getByRole('textbox').fill('Shelf');
      assert.equal(await picker.getByRole('button').count(),2);
      await press(p,'Escape');
    });

    it('tile ranges follow display order, preserve explicit Ctrl choices and move together',async t=>{
      const space=spreadDesk(9);
      space.notes.find(n=>n.id==='n2').modified=108;
      const p=await load(browser,t,theme,space);
      await p.locator('.map-folder-marker').click();
      const panel=p.locator('.map-folder-panel');
      const selected=()=>panel.locator('.folder-note.is-selected').evaluateAll(nodes=>nodes.map(el=>el.dataset.noteId));
      const ctrl=id=>folderNote(p,id).click({modifiers:['ControlOrMeta']});
      await ctrl('n1');await shiftClick(folderNote(p,'n4'));
      assert.deepEqual(await selected(),['n1','n2','n3','n4']);
      assert.equal(await panel.locator('.folder-totals').innerText(),'Selected: 4');
      await ctrl('n6');
      await folderNote(p,'n7').click({modifiers:['ControlOrMeta','Shift']});
      assert.deepEqual(await selected(),['n1','n2','n3','n4','n6','n7']);
      await press(p,'Escape');
      await panel.locator('select.folder-sort').selectOption('date');
      await ctrl('n2');await shiftClick(folderNote(p,'n7'));
      assert.deepEqual(await selected(),['n2','n8','n7']);
      await folderNote(p,'n8').click({button:'right'});
      await menuItem(p,'Move to folder…').waitFor();
      await menuItem(p,'To the main map').click();
      await saved(p,s=>s.notes.filter(n=>!n.areaId).length===3);
      await press(p,'ControlOrMeta+z');
      await saved(p,s=>s.notes.filter(n=>n.areaId==='desk').length===9);
      await folderNote(p,'n2').focus();
      await press(p,'Shift+ArrowRight');
      assert.deepEqual(await selected(),['n2','n8']);
    });

    it('note menus keep their source in tiles, tree and list and keep private content out of link search',async t=>{
      const space=desk();
      space.notes.push({...space.notes[2],id:'locked',title:'',areaId:'shelf',sealed:'fake-encrypted-canary'});
      const p=await load(browser,t,theme,space);
      await p.locator('.map-folder-marker').click();
      const panel=p.locator('.map-folder-panel'),right=locator=>locator.click({button:'right'});
      await right(folderNote(p,'loose'));
      const advanced=menuItem(p,'More actions');
      assert.equal(await menuItem(p,'Chart from table…').count(),0);
      await advanced.click();
      await menuItem(p,'Chart from table…').waitFor();
      await menuItem(p,'Back').click();
      await advanced.press('ArrowRight');await press(p,'Escape');
      assert.equal(await advanced.evaluate(el=>document.activeElement===el),true);
      const picker=p.getByRole('dialog',{name:'Link to another note'});
      const link=async query=>{
        await menuItem(p,'Move to folder…').waitFor();
        await menuItem(p,'To the main map').waitFor();
        await menuItem(p,'Link to another note').click();
        await picker.waitFor();
        assert.doesNotMatch(await picker.innerHTML(),/fake-encrypted-canary/);
        const search=picker.getByRole('textbox');
        await search.fill(query);await search.press('Enter');
      };
      await link('Plan');
      await saved(p,s=>s.notes.find(n=>n.id==='loose').links.includes('memo'));
      await panel.waitFor();
      await right(p.locator('.tree-note-link[data-note-id="second"]'));
      await link('Scratch');
      await saved(p,s=>s.notes.find(n=>n.id==='second').links.includes('loose'));
      await panel.waitFor();
      await p.locator('#workspace-view-list').click();
      const row=p.locator('.note-row[data-note-id="loose"]');
      await right(row);await link('Run.py');
      await saved(p,s=>s.notes.find(n=>n.id==='loose').links.includes('script'));
      await right(row);await menuItem(p,'Link to another note').click();
      assert.equal(await picker.getByRole('button',{name:/Already linked/}).count(),3);
      await press(p,'Escape');
      await right(row);await menuItem(p,'Move to folder…').click();
      await p.locator('.area-picker input').fill('Shelf');
      await press(p,'Enter');
      await saved(p,s=>s.notes.find(n=>n.id==='loose').areaId==='shelf');
    });

    it('tiles keep distant items readable and scroll at every size, with a separate view per folder',async t=>{
      const space=spreadDesk(36);
      space.areas.push({...space.areas[1],id:'box',name:'Box',parentId:'shelf'});
      space.notes.push({...space.notes.at(-1),id:'hidden',title:'Hidden',areaId:'box'});
      const p=await load(browser,t,theme,space);
      const panel=p.locator('.map-folder-panel'),tiles=panel.locator('.map-folder-items.is-tiles .folder-tiles');
      const sort=panel.locator('select.folder-sort');
      const child=button(panel,'Shelf');
      const names=()=>tiles.locator('.map-folder-card').evaluateAll(cards=>cards.map(b=>b.getAttribute('aria-label')));
      await p.locator('.map-folder-marker').click();
      await tiles.waitFor();
      assert.equal(await view(p,'tiles').getAttribute('aria-pressed'),'true');
      assert.equal((await child.locator('.folder-badge').innerText()).trim(),'3');
      const titles=space.notes.filter(n=>n.areaId==='desk').map(n=>n.title);
      assert.deepEqual(await names(),['Shelf',...titles.toSorted()]);
      await child.press('ArrowRight');
      assert.equal(await p.locator('.folder-note:focus').getAttribute('data-note-id'),'n0');
      const size=async()=>{
        const bounds=await tiles.evaluate(el=>({
          vertical:el.scrollHeight>el.clientHeight,horizontal:el.scrollWidth>el.clientWidth+1,
          shape:el.querySelector('.folder-note').getBoundingClientRect().width,
          label:el.querySelector('.folder-note>span').getBoundingClientRect().height
        }));
        assert.ok(bounds.vertical && !bounds.horizontal && bounds.shape>=36 && bounds.label>=13,JSON.stringify(bounds));
        return bounds.shape;
      };
      const medium=await size();
      const smaller=button(panel,'Decrease icon size'),larger=button(panel,'Increase icon size');
      await smaller.click();assert.ok(await size()<medium);assert.ok(await smaller.isDisabled());
      await larger.click();await larger.click();
      const large=await size();assert.ok(large>medium);assert.ok(await larger.isDisabled());
      await sort.selectOption('date');
      assert.deepEqual(await names(),['Shelf',...titles]);
      await child.press('ArrowRight');
      assert.equal(await p.locator('.folder-note:focus').getAttribute('data-note-id'),'n35');
      await tiles.hover();await p.mouse.wheel(0,480);
      await p.waitForFunction(()=>document.querySelector('.folder-tiles')?.scrollTop>0);
      await tiles.evaluate(el=>{el.scrollTop=850});
      const topNote=await tiles.evaluate(el=>Array.from(el.querySelectorAll('.folder-note')).find(n=>
        n.getBoundingClientRect().top>=el.getBoundingClientRect().top).dataset.noteId);
      await smaller.click();
      const rect=await folderNote(p,topNote).boundingBox(),body=await tiles.boundingBox();
      assert.ok(rect.y>=body.y && rect.y+rect.height<=body.y+body.height,'resizing keeps the visible row in view');
      await larger.click();
      await child.click();
      await p.getByRole('region',{name:'Shelf',exact:true}).waitFor();
      assert.equal(await sort.inputValue(),'name');
      await view(p,'map').click();
      await button(panel,'Go to parent folder').click();
      await tiles.waitFor();
      assert.equal(await size(),large);assert.equal(await sort.inputValue(),'date');
      await p.reload();await p.locator('.map-folder-marker').click();
      await tiles.waitFor();
      assert.equal(await size(),large);assert.equal(await sort.inputValue(),'date');
      await child.click();
      await p.getByRole('region',{name:'Shelf',exact:true}).waitFor();
      assert.equal(await view(p,'map').getAttribute('aria-pressed'),'true');
    });

    it('one undo restores the old spread, then hand placement survives tile sorting',async t=>{
      const space=spreadDesk(4),p=await load(browser,t,theme,space);
      const panel=p.locator('.map-folder-panel');
      const positions=s=>[...s.notes.map(({id,x,y})=>[id,x,y]),s.areas[1].anchor];
      const original=positions(space);
      await p.locator('.map-folder-marker').click();
      await view(p,'map').click();
      const arrange=panel.locator('.folder-arrange');
      await arrange.click();
      const compact=await saved(p,s=>s.areas[1].anchor.x!==space.areas[1].anchor.x);
      assert.deepEqual(positions(compact).slice(4,6),original.slice(4,6));
      const row=folderNote(p,'n1');
      const box=await row.boundingBox(),surface=await panel.locator('.map-folder-items').boundingBox();
      assert.ok(box.width>=24 && box.x>=surface.x && box.x+box.width<=surface.x+surface.width);
      await press(p,'Control+z');
      await saved(p,s=>JSON.stringify(positions(s))===JSON.stringify(original));
      await arrange.click();
      const next=await saved(p,s=>s.areas[1].anchor.x!==space.areas[1].anchor.x);
      const x=s=>s.notes.find(n=>n.id==='n1').x;
      await dragBy(p,row,22,10);
      const manual=await saved(p,s=>x(s)>x(next));
      await view(p,'tiles').click();
      await panel.locator('select.folder-sort').selectOption('date');
      await view(p,'map').click();
      await button(panel,'Close folder').click();
      await p.locator('.map-folder-marker').click();
      assert.equal(await view(p,'map').getAttribute('aria-pressed'),'true');
      await p.reload();await p.locator('.map-folder-marker').click();
      assert.equal(await view(p,'map').getAttribute('aria-pressed'),'true');
      const reopened=await p.evaluate(k=>JSON.parse(localStorage.getItem(k)).spaces.personal,key);
      assert.deepEqual(positions(reopened),positions(manual));
    });

    it('opening an old folder never silently moves overlapping notes before Arrange and undo',async t=>{
      const space=spreadDesk(3);
      delete space.areas[0].folderLayoutVersion;
      const entries=s=>s.notes.filter(n=>n.areaId==='desk');
      for(const item of entries(space))Object.assign(item,{x:18,y:47});
      const p=await load(browser,t,theme,space);
      await p.locator('.map-folder-marker').click();
      await view(p,'map').click();
      const centers=()=>p.locator('.folder-note').evaluateAll(cards=>cards.map(el=>el.style.transform));
      assert.equal(new Set(await centers()).size,1);
      await p.locator('.folder-arrange').click();
      await saved(p,s=>entries(s).some(n=>n.x!==18));
      assert.equal(new Set(await centers()).size,3);
      await press(p,'Control+z');
      await saved(p,s=>entries(s).every(n=>n.x===18 && n.y===47));
    });

    it('a drawing-only folder opens as a map and stays reachable from explicit tiles',async t=>{
      const space=spatialFolderFixture();
      space.areas.splice(1);
      space.notes=[];
      space.mapInk[0].areaId='desk';
      delete space.mapInk[0].mapGroupId;
      const p=await load(browser,t,theme,space),panel=p.locator('.map-folder-panel');
      await p.locator('.map-folder-marker').click();
      await panel.locator('[data-ink-id="frame"]').first().waitFor();
      await view(p,'tiles').click();
      await button(panel,'Close folder').click();
      await p.locator('.map-folder-marker').click();
      assert.equal(await view(p,'tiles').getAttribute('aria-pressed'),'true');
      assert.match(await panel.locator('.map-folder-empty').innerText(),/only contains drawings/);
      await button(panel,'Drawings on map').click();
      await panel.locator('[data-ink-id="frame"]').first().waitFor();
    });

    it('dragging tiles into a child folder updates its count and undo restores the original map positions',async t=>{
      const space=spreadDesk(3),p=await load(browser,t,theme,space);
      const panel=p.locator('.map-folder-panel');
      await p.locator('.map-folder-marker').click();
      const child=button(panel,'Shelf'),badge=child.locator('.folder-badge');
      const a=folderNote(p,'n0'),b=folderNote(p,'n1');
      await shiftClick(a);await shiftClick(b);
      await a.hover();await p.mouse.down();
      const box=await child.boundingBox();
      await p.mouse.move(box.x+box.width/2,box.y+box.height/2,{steps:10});
      await panel.locator('.folder-child.group-over').waitFor();
      await p.mouse.up();
      await saved(p,s=>s.notes.filter(n=>n.areaId==='shelf').length===4);
      assert.equal(await badge.innerText(),'4');
      assert.equal(await panel.locator('.folder-note').count(),1);
      await press(p,'Control+z');
      const coords=s=>s.notes.map(({id,x,y,areaId})=>[id,x,y,areaId]);
      await saved(p,s=>JSON.stringify(coords(s))===JSON.stringify(coords(space)));
      assert.equal(await badge.innerText(),'2');
    });

    it('new notes in a folder list get individual positions on its map',async t=>{
      const p=await load(browser,t,theme,spatialFolderFixture());
      await p.locator('.map-folder-marker').click();
      await p.locator('#workspace-view-list').click();
      for(const name of ['One','Two','Three']){
        await p.locator('#new-note').click();
        await p.locator('.vd-editor .ve-title').fill(name);
        await press(p,'Escape');
        await p.locator('#list-stage').waitFor();
      }
      const data=await saved(p,s=>s.notes.filter(n=>n.areaId==='desk').length===4);
      assert.equal(new Set(data.notes.filter(n=>n.areaId==='desk').map(n=>n.x+','+n.y)).size,4);
      await p.locator('#workspace-view-map').click();
      await folderNote(p,'loose').waitFor();
      assert.equal(await p.locator('.folder-note').count(),4);
    });

    it('creating a folder via Move includes the grouped frame and Ctrl+Z restores it',async t=>{
      const p=await load(browser,t,theme,spatialFolderFixture());
      await moveMenu(p,'memo','script');
      await p.locator('.area-picker input').fill('Package');await press(p,'Enter');
      const data=await saved(p,s=>s.areas.some(a=>a.name==='Package'));
      const id=data.areas.find(a=>a.name==='Package').id;
      const members=[data.mapInk[0],...data.notes.filter(n=>n.id==='memo'||n.id==='script')];
      assert.ok(members.every(n=>n.areaId===id && n.mapGroupId===members[0].mapGroupId));
      assert.equal(members[1].x-members[0].x,40);
      await press(p,'Control+z');
      await saved(p,s=>!s.mapInk[0].areaId && !s.notes.some(n=>n.areaId===id));
    });

    it('the current destination is disabled and legacy stack repair is undoable',async t=>{
      const space=desk();
      Object.assign(space.notes.at(-1),{x:-140,y:110});
      const p=await load(browser,t,theme,space);
      await moveMenu(p,'loose','second');
      assert.ok(await p.locator('.area-picker button').filter({hasText:/^Desk$/}).isDisabled());
      await press(p,'Escape');
      await p.locator('.map-folder-marker').click({button:'right'});
      await p.getByText('Separate overlapping notes',{exact:true}).click();
      const data=await saved(p,s=>s.notes.at(-1).x!==-140);
      assert.equal(data.notes[2].x,-140);
      await press(p,'Control+z');
      await saved(p,s=>s.notes.at(-1).x===-140 && s.notes.at(-1).y===110);
    });

    it('mixed-source selection leaves the existing member in place',async t=>{
      const p=await load(browser,t,theme,spatialFolderFixture());
      await moveMenu(p,'loose','memo');
      await p.locator('.area-picker button').filter({hasText:/^Desk$/}).click();
      const data=await saved(p,s=>s.notes.every(n=>n.areaId==='desk'));
      assert.equal(data.mapInk[0].areaId,'desk');
      assert.deepEqual([data.notes[2].x,data.notes[2].y],[-140,110]);
    });

    it('a grid seat highlights before a drop from the panel, then accepts it',async t=>{
      const space=spatialFolderFixture();
      space.areas.push({id:'grid',name:'Grid',color:'#8295b1',grid:{cols:2,rows:2,x:-390,y:110,spacing:100}});
      const p=await load(browser,t,theme,space);
      await p.locator('.map-folder-marker').click();
      const b=await folderNote(p,'loose').boundingBox(),canvas=p.locator('#graph'),g=await canvas.boundingBox();
      const x=g.x+g.width/2-390,y=g.y+g.height/2+110;
      const pixel=()=>canvas.evaluate((c,{x,y})=>Array.from(c.getContext('2d').getImageData(x+31,y+16,1,1).data),{x:x-g.x,y:y-g.y});
      const before=await pixel();
      await p.mouse.move(b.x+b.width/2,b.y+b.height/2);await p.mouse.down();
      await p.mouse.move(x,y,{steps:14});
      await p.locator('.map-drop-hint').filter({hasText:'Grid · Row 1 · seat 1'}).waitFor();
      assert.notDeepEqual(await pixel(),before,'destination cell needs a highlight');
      await p.mouse.up();
      await p.locator('.map-drop-hint').waitFor({state:'hidden'});
      await saved(p,s=>s.notes.some(n=>n.id==='loose' && n.areaId==='grid' && n.slot===0));
      await press(p,'Control+z');
      await saved(p,s=>s.notes.some(n=>n.id==='loose' && n.areaId==='desk' && n.slot==null));
    });

    it('links hover between the tree, folder and main map without selecting or navigating',async t=>{
      const space=spatialFolderFixture();
      space.notes.push({...space.notes[2],id:'nested',title:'Nested',areaId:'shelf'});
      const p=await load(browser,t,theme,space);
      const marker=p.locator('.map-folder-marker'),graph=p.locator('#graph');
      const tree=id=>p.locator('.tree-note-link[data-note-id="'+id+'"]');
      const linked=async id=>p.locator('.sidebar-tree-row.is-linked .tree-note-link[data-note-id="'+id+'"]').waitFor();
      const g=await graph.boundingBox(),x=g.x+g.width/2-215,y=g.y+g.height/2-65;
      const original=await marker.evaluate(el=>el.style.transform);
      await p.mouse.move(x,y);await linked('memo');
      await p.mouse.move(10,18);await p.locator('.is-linked').waitFor({state:'detached'});
      const pixels=()=>graph.evaluate(async (canvas,{x,y})=>{
        await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
        const ctx=canvas.getContext('2d'),scale=canvas.width/canvas.clientWidth;
        const patch=ctx.getImageData(x*scale-36,y*scale-36,72,72);
        return patch.data.reduce((sum,n)=>sum+n,0);
      },{x:x-g.x,y:y-g.y});
      const plain=await pixels();
      await tree('memo').hover();await linked('memo');
      assert.notEqual(await pixels(),plain,'tree hover highlights the matching note on the main map');
      assert.equal(await p.locator('.map-reading').isVisible(),false);
      await tree('nested').hover();
      await p.locator('.map-folder-marker.is-linked').waitFor();
      assert.equal(await marker.evaluate(el=>el.style.transform),original);
      await marker.click();
      await tree('nested').hover();
      await p.locator('.folder-child.is-linked[data-drag-area="shelf"]').waitFor();
      await folderNote(p,'loose').hover();await linked('loose');
      await view(p,'map').click();
      await tree('loose').hover();await p.locator('.folder-note.is-linked[data-note-id="loose"]').waitFor();
      assert.equal(await p.locator('.tree-selected,.map-folder-card.is-selected').count(),0);
      await p.locator('.area-tree-row[data-area-id="desk"] .area-disclosure').click();
      await folderNote(p,'loose').hover();
      await p.locator('.area-tree-row.is-linked[data-area-id="desk"]').waitFor();
      await p.mouse.move(10,18);
      assert.equal(await p.locator('.is-linked').count(),0);
    });

    for(const dock of [false,true])it('zoom, group, delete and undo inside a '+(dock?'tab':'floating folder'),async t=>{
      const p=await load(browser,t,theme,desk());
      const panel=p.locator('.map-folder-panel');
      await p.locator('.map-folder-marker').click();
      await view(p,'map').click();
      if(dock)await button(panel,'Open in a tab').click();
      await p.locator(dock?'.map-folder-panel.is-docked':'.map-folder-panel:not(.is-docked)').waitFor();
      const transform=()=>panel.locator('.folder-world').evaluate(el=>el.style.transform);
      const mainZoom=await p.locator('#actual-size').textContent(),original=await transform();
      await press(p,'-');assert.notEqual(await transform(),original);
      await press(p,'0');assert.match(await transform(),/scale\(1\)/);
      await press(p,'f');assert.equal(await transform(),original);
      await shiftClick(folderNote(p,'loose'));await shiftClick(folderNote(p,'second'));
      await press(p,'Control+g');
      await button(panel,'Ungroup').waitFor();
      await saved(p,s=>s.notes[2].mapGroupId && s.notes[2].mapGroupId===s.notes[3].mapGroupId);
      await press(p,'Control+Shift+g');await button(panel,'Group').waitFor();
      await press(p,'Control+z');await button(panel,'Ungroup').waitFor();
      await press(p,'Control+z');await button(panel,'Group').waitFor();
      await shiftClick(folderNote(p,'second'));
      await press(p,'Delete');
      await button(p.locator('[role="dialog"]'),'Delete').click();
      await saved(p,s=>!s.notes.some(n=>n.id==='loose') && s.notes.length===3);
      await press(p,'Control+z');
      await folderNote(p,'loose').waitFor();
      assert.equal(await p.locator('#actual-size').textContent(),mainZoom);
      assert.ok(await panel.evaluate(el=>el.contains(document.activeElement)));
    });
  });
});
