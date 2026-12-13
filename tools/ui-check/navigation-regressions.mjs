import {before,after,describe,it} from 'node:test';
import assert from 'node:assert/strict';
import {chromium,webkit} from 'playwright-core';
import {serveFrontend} from './serve-frontend.mjs';
import {spatialFolderFixture} from './audit/spatial-folder-ux.mjs';

const key='videron.library.v1';
let host;
before(async()=>{host=await serveFrontend()});
after(()=>host?.close());

function sample(){
  const data=spatialFolderFixture();
  data.mapInk=[];
  const text=Array.from({length:72},(_,i)=>'Step '+(i+1)+(i===58?' agreement':''));
  data.notes=[null,'desk','shelf'].map((areaId,i)=>({
    id:'n'+i,areaId,title:'Plan '+i,pinned:true,created:1,modified:1,tags:[],links:[],
    x:-150,y:0,plain:text.join('\n'),body:text.map(text=>({type:'paragraph',runs:[{text}]}))
  }));
  return data;
}

for(const [name,engine] of Object.entries({chromium,webkit}))describe(name,()=>{
  let browser;
  before(async()=>{browser=await engine.launch()});
  after(()=>browser?.close());
  for(const colorScheme of ['light','dark']){
    async function launch(t,space,unlocked){
      const library={version:1,active:'personal',spaces:{personal:space},plugins:[],view:{manualLayout:true}};
      const page=await browser.newPage({colorScheme,reducedMotion:'reduce',storageState:{cookies:[],origins:[
        {origin:host.origin,localStorage:[{name:key,value:JSON.stringify(library)},
          {name:'videron.interface-language.v1',value:'en'}]}
      ]}});
      const errors=[];
      page.on('pageerror',e=>errors.push(e.message));
      t.after(async()=>{await page.close();assert.deepEqual(errors,[])});
      page.setDefaultTimeout(5000);
      if(unlocked)await page.addInitScript(({key,unlocked})=>{
        window.go={main:{App:{
          Load:()=>localStorage.getItem(key),Save:raw=>localStorage.setItem(key,raw),
          EnableCloseGuard(){},TakeResumeNote:()=>'',IsProjectProtected:()=>false,ConsumeSessionLock:()=>false,
          UnlockNote:()=>JSON.stringify(unlocked),LockNote(){}
        }}};
      },{key,unlocked});
      await page.goto(host.origin);
      await page.locator('#space-name:not(:empty)').waitFor();
      assert.equal(await page.locator('html').getAttribute('data-theme'),colorScheme);
      return page;
    }
    const note=(page,id)=>page.locator('.tree-note-link[data-note-id="'+id+'"]');
    const text=page=>page.locator('.vd-editor .ve-text[contenteditable=true]');
    const back=page=>page.locator('.vd-editor .ve-head button').first().click();
    async function highlight(page){
      await page.locator('#search').click();
      await page.locator('.vs-panel input.query').fill('agreement');
      await page.getByRole('button',{name:'Highlight on map',exact:true}).click();
      await page.locator('.map-folder-marker.is-match').click();
    }
    it(colorScheme+' · follow a nested result from map and tree, then clear highlights',async t=>{
      const page=await launch(t,sample());
      await highlight(page);
      const count=page.locator('.map-folder-count');
      assert.equal(await count.textContent(),'2 of 3 here');
      assert.equal(await page.locator('.is-search-match .tree-note-link').count(),3);
      await page.locator('.folder-child.is-match').click();
      await page.getByRole('region',{name:'Shelf'}).waitFor();
      assert.equal(await count.textContent(),'1 of 3 here');
      for(const row of [page.locator('.folder-note.is-match'),note(page,'n1')]){
        await row.click();
        await page.locator('.ve-search-flash i').first().waitFor();
        await page.waitForFunction(()=>{
          const r=document.querySelectorAll('.vd-editor .ve-text')[58].getBoundingClientRect();
          return r.top>0 && r.bottom<innerHeight;
        });
        await back(page);
      }
      await page.locator('#clear-map-search').click();
      assert.equal(await page.locator('.is-search-match,.map-folder-marker.is-match,.folder-note.is-match').count(),0);
    });
    it(colorScheme+' · cancel protected tab, preserve selection and undo, then unlock',async t=>{
      const data=sample(),secret={...data.notes[1],areaId:null,title:'Hidden title'};
      data.notes=[{...secret,title:'',body:[],plain:'',sealed:'opaque'},data.notes[0]];
      data.areas=[];
      const page=await launch(t,data,secret);
      const prompt=page.locator('.vault-dialog input[type=password]').first();
      const unlock=async()=>{
        await prompt.fill('fixture-only');
        await page.getByRole('button',{name:'Unlock',exact:true}).click();
        await page.locator('.note-tab.is-active[data-note-id=n1]').waitFor();
      };
      await note(page,'n1').click();await unlock();await back(page);
      await note(page,'n0').click();
      const first=text(page).first();
      await first.click();
      await page.keyboard.press('End');
      await page.keyboard.insertText(' updated');
      await page.keyboard.press('Shift+ArrowLeft');
      const tab=page.locator('.note-tab[data-note-id=n1] .note-tab-open');
      await tab.click();await prompt.press('Escape');
      await page.locator('.vault-dialog').waitFor({state:'hidden'});
      assert.equal(await page.locator('.note-tab.is-active').getAttribute('data-note-id'),'n0');
      assert.equal(await first.innerText(),'Step 1 updated');
      assert.equal(await first.evaluate(el=>el===document.activeElement),true);
      assert.equal(await page.evaluate(()=>String(getSelection())),'d');
      await page.keyboard.press('ControlOrMeta+z');
      await page.waitForFunction(()=>document.querySelector('.ve-text').innerText==='Step 1');
      await tab.click();await unlock();
    });
    it(colorScheme+' · split creation and folder actions both target the open folder',async t=>{
      const page=await launch(t,sample());
      const marker=page.locator('.map-folder-marker'),folder=page.locator('.map-folder-panel');
      await marker.click();
      await folder.getByRole('button',{name:'Add to folder'}).click();
      await page.getByRole('menuitem',{name:'Text note',exact:true}).click();
      const title=page.getByRole('textbox',{name:'Note title',exact:true});
      await title.fill('Folder text');await back(page);
      await folder.getByRole('button',{name:'Folder text',exact:true}).waitFor();
      await page.locator('#new-note').click();
      await title.fill('Toolbar text');await back(page);
      await folder.getByRole('button',{name:'Toolbar text',exact:true}).waitFor();
      await page.locator('#map-add').click();
      await page.getByRole('menuitem',{name:'Canvas note',exact:true}).click();
      await page.locator('.ve-canvas-editor').waitFor();
      await title.fill('Toolbar canvas');await back(page);
      await page.waitForFunction(key=>{
        const notes=JSON.parse(localStorage.getItem(key)).spaces.personal.notes;
        const find=title=>notes.find(n=>n.title===title);
        return find('Folder text')?.areaId==='desk' && find('Toolbar text')?.areaId==='desk' &&
          find('Toolbar canvas')?.type==='canvas' && find('Toolbar canvas').areaId==='desk';
      },key);
    });
    it(colorScheme+' · resize sidebar across breakpoints and keep folder contents visible',async t=>{
      const page=await launch(t,sample());
      await highlight(page);
      const handle=page.locator('#sidebar-resize');
      await handle.press('End');
      for(const width of [1200,951,950,940,720,960]){
        await page.setViewportSize({width,height:640});
        await page.waitForFunction(()=>{
          const box=sel=>document.querySelector(sel).getBoundingClientRect();
          const grip=box('#sidebar-resize'),side=box('#sidebar'),view=box('.map-folder-items');
          return Math.abs(grip.left+grip.width/2-side.right)<1 && side.width<=innerWidth*.46 &&
            [...document.querySelectorAll('.map-folder-card')].every(el=>{
              const r=el.getBoundingClientRect();
              return r.left>=view.left && r.right<=view.right;
            });
        });
        assert.ok((await page.locator('#map-search-query').boundingBox()).width>14);
        const header=page.locator('.map-folder-head');
        const clipped=await header.locator('[data-folder-view],select.folder-sort,[aria-label="Close folder"]').evaluateAll(controls=>controls.filter(el=>{
          const box=el.getBoundingClientRect();
          return !box.width || !el.contains(document.elementFromPoint(box.x+box.width/2,box.y+box.height/2));
        }).map(el=>el.getAttribute('aria-label')));
        assert.deepEqual(clipped,[],'Unreachable folder controls at '+width+'px');
      }
      await page.locator('[data-page=tasks]').click();
      await page.locator('#workspace-view-map').click();
      await page.locator('#graph').waitFor();
      await page.locator('[data-page=pinned]').click();
      await page.locator('#workspace-view-list').click();
      assert.equal(await page.locator('[data-page=list]').getAttribute('aria-current'),'page');
    });
  }
});
