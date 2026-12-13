import assert from 'node:assert/strict';
import {after,before,describe,it} from 'node:test';
import {chromium,webkit} from 'playwright-core';
import {serveFrontend} from './serve-frontend.mjs';

let host;
before(async()=>{host=await serveFrontend()});
after(()=>host?.close());
const key='videron.library.v1';
const button=(root,name)=>root.getByRole('button',{name,exact:true});
const search=p=>p.locator('.vs-panel .query');
const card=(p,id)=>p.locator('.folder-note[data-note-id="'+id+'"]');
const located=(p,title)=>button(p,'Show in folder · '+title);

function fixture(){
  const areas=[
    {id:'desk',mapStyle:'folder',name:'Desk',color:'#7088b8',anchor:{x:140,y:0}},
    {id:'archive',mapStyle:'folder',name:'Archive',color:'#7088b8',parentId:'desk',anchor:{x:-140,y:0}}
  ];
  const note=(id,title,areaId,x)=>({id,title,areaId,x,y:0,pinned:true,created:1,modified:1,
    body:[{type:'paragraph',runs:[{text:title}]}],plain:title,tags:[],links:[]});
  const notes=[note('root','Home',null,-4200),note('far','Zebra','archive',6500)];
  for(let i=0;i<36;i++)notes.push(note('a'+i,'Archive '+i,'archive',-500+i*100));
  return {areas,notes};
}

async function load(t,browser,colorScheme){
  const library={version:1,active:'personal',spaces:{personal:fixture()},plugins:[],view:{manualLayout:true}};
  const p=await browser.newPage({colorScheme,reducedMotion:colorScheme==='dark'?'reduce':'no-preference',viewport:{width:1250,height:840},
    storageState:{cookies:[],origins:[{origin:host.origin,localStorage:[
      {name:key,value:JSON.stringify(library)}, {name:'videron.interface-language.v1',value:'en'},
      {name:'videron.map-camera.v1.personal',value:JSON.stringify({x:0,y:0,zoom:1})}
    ]}]}});
  const errors=[];
  p.on('pageerror',err=>errors.push(err.message));
  t.after(async()=>{await p.close();assert.deepEqual(errors,[])});
  p.setDefaultTimeout(7500);
  await p.goto(host.origin);
  await p.locator('.map-folder-marker').waitFor();
  return p;
}

async function searchFor(p,title){
  await p.locator('#search').click();
  await search(p).fill(title);
  await p.locator('.vs-results:not([inert])').waitFor({state:'attached'});
}
async function closeEditor(p){
  await p.locator('.vd-editor').waitFor();
  await p.keyboard.press('Escape');
  await p.locator('.vd-editor').waitFor({state:'detached'});
}

for(const engine of [chromium,webkit])describe(engine.name(),()=>{
  let browser;
  before(async()=>{browser=await engine.launch()});
  after(()=>browser?.close());
  for(const theme of ['light','dark'])describe(theme,()=>{
    it('reveals one match in a nested tile view and on both maps without opening its editor',async t=>{
      const p=await load(t,browser,theme);
      await searchFor(p,'Zebra');
      const result=p.locator('.vs-results .result');
      await result.focus();await p.keyboard.press('Tab');
      assert.ok(await located(p,'Zebra').evaluate(el=>el===document.activeElement));
      await p.keyboard.press('Enter');
      const tile=card(p,'far');
      await tile.waitFor();
      assert.ok(await tile.evaluate(el=>el===document.activeElement && el.classList.contains('is-located')));
      assert.ok(await p.locator('.folder-tiles').evaluate(el=>el.scrollTop>0));
      assert.equal(await p.locator('.vd-editor').count(),0);
      // The locate button can sit over an unrelated tile. Closing the dialog
      // must not transfer the highlight to that tile under the idle pointer.
      await searchFor(p,'Zebra');
      await located(p,'Zebra').click();
      await tile.waitFor();
      await p.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
      assert.ok(await tile.evaluate(el=>el===document.activeElement && el.classList.contains('is-located')));
      assert.equal(await p.locator('.map-folder-panel .is-linked:not(.is-located)').count(),0);
      await p.locator('[data-folder-view="map"]').click();
      await searchFor(p,'Zebra');
      await located(p,'Zebra').click();
      assert.ok(await tile.evaluate(el=>{
        const box=el.getBoundingClientRect(), panel=el.closest('.map-folder-items').getBoundingClientRect();
        return el===document.activeElement && box.left>=panel.left && box.right<=panel.right;
      }));
      await searchFor(p,'Home');
      await button(p,'Show on map · Home').click();
      await p.locator('.map-return-cue').waitFor();
      assert.equal(await p.locator('.map-folder-panel').isVisible(),false);
      assert.ok(await p.locator('#graph').evaluate(el=>el===document.activeElement));
    });

    it('offers creation only for ordinary queries, uses the folder filter and preserves the title',async t=>{
      const p=await load(t,browser,theme);
      await p.locator('.map-folder-marker').click();
      await searchFor(p,'New project');
      const create=p.locator('.vs-create');
      await create.waitFor();
      assert.equal(await create.locator('small').innerText(),'Desk');
      await search(p).press('Enter');
      assert.ok(await create.isVisible());
      await p.locator('.vs-filter-toggle').click();
      const regex=button(p.locator('.vs-panel'),'Regular expression');
      await regex.click();
      assert.equal(await create.isVisible(),false);
      await regex.click();
      await search(p).fill('#NewTag');
      await p.locator('.vs-results:not([inert])').waitFor({state:'attached'});
      assert.equal(await create.isVisible(),false);
      await search(p).fill('New project #design');
      await p.locator('.vs-area').selectOption('archive');
      await create.waitFor();
      assert.match(await create.locator('small').innerText(),/Desk.*Archive/);
      await create.click();
      await p.locator('.vd-editor').waitFor();
      assert.equal(await p.locator('.ve-title').inputValue(),'New project #design');
      await closeEditor(p);
      await p.waitForFunction(key=>JSON.parse(localStorage.getItem(key)).spaces.personal.notes.some(n=>
        n.title==='New project #design' && n.areaId==='archive' && n.tags.includes('design')),key);
    });

    it('New note, Ctrl+N, and the type menu use the same open folder',async t=>{
      const p=await load(t,browser,theme);
      await p.locator('.map-folder-marker').click();
      await p.locator('#new-note').click();
      await closeEditor(p);
      await p.locator('.map-folder-panel').waitFor();
      await p.keyboard.press('Control+n');
      await closeEditor(p);
      await p.locator('#map-add').click();
      await p.getByText('Canvas note',{exact:true}).click();
      await closeEditor(p);
      await p.waitForFunction(key=>{
        const added=JSON.parse(localStorage.getItem(key)).spaces.personal.notes.filter(n=>n.areaId==='desk');
        return added.length===3 && added.some(n=>n.type==='canvas');
      },key);
    });

    it('creation from an editor respects an explicit top-level destination and keeps the open draft',async t=>{
      const p=await load(t,browser,theme);
      await searchFor(p,'Zebra');
      await search(p).press('Enter');
      await p.locator('.ve-title').fill('Edited Zebra');
      await p.keyboard.press('Control+Shift+f');
      await search(p).fill('Another idea');
      const create=p.locator('.vs-create');
      await create.waitFor();
      assert.match(await create.locator('small').innerText(),/Archive/);
      await p.locator('.vs-filter-toggle').click();
      await p.locator('.vs-area').selectOption('_none');
      await create.waitFor();
      assert.equal(await create.locator('small').innerText(),'Main map');
      await create.click();
      await p.waitForFunction(()=>document.querySelector('.ve-title')?.value==='Another idea');
      await closeEditor(p);
      await p.waitForFunction(key=>{
        const {notes}=JSON.parse(localStorage.getItem(key)).spaces.personal;
        return notes.some(n=>n.id==='far' && n.title==='Edited Zebra' && n.areaId==='archive')
          && notes.some(n=>n.title==='Another idea' && !n.areaId);
      },key);
    });
  });
});
