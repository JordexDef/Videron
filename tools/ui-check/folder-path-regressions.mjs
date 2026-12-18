import assert from 'node:assert/strict';
import {after, before, test} from 'node:test';
import {chromium, webkit} from 'playwright-core';
import {serveFrontend} from './serve-frontend.mjs';
import {spatialFolderFixture} from './audit/spatial-folder-ux.mjs';

let host;
before(async()=>{host=await serveFrontend()});
after(()=>host?.close());

for(const engine of [chromium,webkit])test(engine.name()+' · folder path',async t=>{
  const browser=await engine.launch();
  t.after(()=>browser.close());
  for(const colorScheme of ['light','dark'])await t.test(colorScheme+' · navigate a nested map, open the list, and return to the root',async t=>{
    const space=spatialFolderFixture();
    for(let i=2;i<6;i++)space.areas.push({...space.areas[1],id:'f'+i,parentId:i===2?'shelf':'f'+(i-1),
      name:'A very long folder name with no room in the header '+i});
    for(const areaId of ['f4','f5'])for(let i=0;i<50;i++){
      space.notes.push({...space.notes[2],id:areaId+'-n'+i,areaId,title:'Entry '+i});
    }
    const library={version:1,active:'personal',spaces:{personal:space},plugins:[],view:{manualLayout:true}};
    const page=await browser.newPage({colorScheme,reducedMotion:'reduce',viewport:{width:1280,height:840},
      storageState:{cookies:[],origins:[{origin:host.origin,localStorage:[
        {name:'videron.library.v1',value:JSON.stringify(library)}, {name:'videron.interface-language.v1',value:'en'}
      ]}]}});
    const errors=[];
    page.on('pageerror',err=>errors.push(err.message));
    t.after(async()=>{await page.close();assert.deepEqual(errors,[])});
    page.setDefaultTimeout(5000);
    await page.goto(host.origin);
    const nav=page.locator('.folder-path');
    const opened=id=>page.locator('.map-folder-panel[data-folder-target="'+id+'"]').waitFor();
    const open=async id=>{
      await page.locator('.area-tree-row[data-area-id="'+id+'"] .area-tree-link').click();
      await opened(id);
    };
    await open('shelf');
    assert.equal(await nav.locator('#crumb-page').innerText(),'Shelf');
    await nav.getByRole('button',{name:'Desk',exact:true}).click();
    await opened('desk');
    await nav.locator('.folder-home button').click();
    assert.equal(await nav.count(),0);
    await open('f5');
    assert.equal(await nav.locator('option').count(),7);
    await page.setViewportSize({width:980,height:740});
    assert.ok(await nav.evaluate(el=>el.scrollWidth<=el.clientWidth+1));
    await page.locator('#workspace-view-list').click();
    const crumbs=page.locator('.area-breadcrumbs'),list=page.locator('#list-stage');
    assert.equal(await crumbs.locator('option').count(),7);
    assert.ok(await crumbs.evaluate(el=>el.scrollWidth<=el.clientWidth+1 && el.clientHeight<=40));
    await list.evaluate(el=>el.scrollTop=850);
    assert.ok(await list.evaluate(el=>el.scrollTop>=800));
    assert.ok(Math.abs((await crumbs.boundingBox()).y-(await list.boundingBox()).y)<2);
    await crumbs.getByRole('combobox').selectOption({value:'f4'});
    assert.match(await crumbs.locator('strong').innerText(),/header 4$/);
    assert.equal(await list.evaluate(el=>el.scrollTop),0,'opening a parent starts at the top of its own list');
    await page.locator('#workspace-view-map').click();
    await opened('f4');
    await nav.getByRole('combobox').selectOption({value:'shelf'});
    await opened('shelf');
    await page.locator('#workspace-view-list').click();
    assert.equal(await nav.count(),0);
    assert.equal(await page.locator('.area-breadcrumbs strong').innerText(),'Shelf');
    await page.locator('#workspace-view-map').click();
    await opened('shelf');
    await nav.getByRole('combobox').selectOption({value:''});
    assert.equal(await nav.count(),0);
    assert.equal(await page.locator('#crumb-page').innerText(),'Map');
    assert.equal(await page.locator('#crumb-space').count(),1);
  });
});
