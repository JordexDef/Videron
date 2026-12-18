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

// Exercise the live search update that the desktop invokes after a folder merge,
// without attaching these synthetic records to a user's sync server.
async function openLiveSearch(p){
  await p.evaluate(async space=>{
    const {openSearch}=await import('/search.js');
    const search=openSearch({...space,initialState:{query:'orbit',area:'archive',field:'body'},
      onCreate(){},onShowOnMap(){},onOpen(id,state,target){window.target={id,target}}});
    window.refreshSearch=patch=>search.refresh({...space,...patch});
  },{
    areas:fixture().areas,notes:fixture().notes.map(note=>{
      const plain='orbit one\norbit two\norbit three';
      return {...note,plain,body:plain.split('\n').map(text=>({type:'paragraph',runs:[{text}]}))};
    })
  });
  await p.locator('.vs-results:not([inert]) .vs-active').waitFor();
}

for(const engine of [chromium,webkit])describe(engine.name(),()=>{
  let browser;
  before(async()=>{browser=await engine.launch()});
  after(()=>browser?.close());
  for(const theme of ['light','dark'])describe(theme,()=>{
    it('keeps the selected occurrence and scroll position when an unrelated folder changes',async t=>{
      const p=await load(t,browser,theme);
      await openLiveSearch(p);
      const q=search(p),results=p.locator('.vs-results');
      await q.press('PageDown');
      await q.press('PageDown');
      await q.press('Alt+ArrowRight');
      const hit=p.locator('.vs-active');
      await hit.filter({hasText:'orbit two'}).waitFor();
      const top=await results.evaluate(el=>el.scrollTop);
      assert.ok(top>0);
      const title=await hit.locator('strong').innerText();
      await p.evaluate(areas=>window.refreshSearch({areas}),[...fixture().areas,{id:'new',name:'New folder',mapStyle:'folder'}]);
      await p.locator('.vs-results:not([inert]) .vs-active').waitFor();
      assert.equal(await hit.locator('strong').innerText(),title);
      assert.match(await hit.textContent(),/orbit two/);
      assert.equal(await results.evaluate(el=>el.scrollTop),top);
      await q.press('Enter');
      assert.equal(await p.evaluate(()=>window.target.target.ranges[0].index),1);
    });

    it('keeps a removed folder scoped until an explicit switch to the entire workspace',async t=>{
      const p=await load(t,browser,theme);
      await openLiveSearch(p);
      if(theme==='dark')await p.setViewportSize({width:360,height:620});
      await p.evaluate(()=>window.refreshSearch({areas:[]}));
      await p.locator('.vs-results:not([inert])').waitFor({state:'attached'});
      assert.equal(await p.locator('.vs-results .result').count(),0);
      assert.ok(await p.locator('.vs-map-action').isDisabled());
      assert.equal(await p.locator('.vs-create').isVisible(),false);
      assert.match(await p.locator('.vs-filter-description').innerText(),/Desk.*Archive/);
      assert.equal(await p.locator('.vs-status').innerText(),'Folder unavailable');
      const recovery=button(p,'Search entire space');
      const bounds=await recovery.boundingBox();
      assert.ok(bounds && bounds.x>=0 && bounds.x+bounds.width<=p.viewportSize().width);
      await search(p).press('Enter');
      assert.ok(await search(p).isVisible());
      await recovery.click();
      await p.locator('.vs-results:not([inert]) .vs-active').waitFor();
      assert.equal(await search(p).inputValue(),'orbit');
      assert.equal(await p.locator('.vs-field').inputValue(),'body');
      assert.equal(await p.locator('.vs-area').inputValue(),'');
      assert.ok(await search(p).evaluate(el=>el===document.activeElement));
    });

    it('resumes only the original scope when the folder returns and drops obsolete match offsets',async t=>{
      const p=await load(t,browser,theme);
      await openLiveSearch(p);
      await search(p).press('Alt+ArrowRight');
      await p.locator('.vs-active').filter({hasText:'orbit two'}).waitFor();
      await p.evaluate(()=>window.refreshSearch({areas:[]}));
      await button(p,'Search entire space').waitFor();
      const {areas,notes}=fixture();
      areas[1].name='Restored';
      for(const note of notes){
        note.plain=note.areaId?'Intro\nUpdated\norbit revised':'orbit outside';
        note.body=note.plain.split('\n').map(text=>({type:'paragraph',runs:[{text}]}));
        note.modified++;
      }
      await p.evaluate(space=>window.refreshSearch(space),{areas,notes});
      await p.locator('.vs-results:not([inert]) .vs-active').filter({hasText:'orbit revised'}).waitFor();
      assert.equal(await button(p,'Search entire space').isVisible(),false);
      assert.equal(await p.locator('.vs-area').inputValue(),'archive');
      assert.match(await p.locator('.vs-filter-description').innerText(),/Desk.*Restored/);
      assert.doesNotMatch(await p.locator('.vs-results').innerText(),/outside|orbit two/);
      await search(p).press('Enter');
      assert.equal(await p.evaluate(()=>window.target.target.ranges[0].index),2);
    });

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
