import assert from 'node:assert/strict';

export const importMapUXCases = {
  async 'map.import-location-ux'({page,origin}) {
    const cameraKey='videron.map-camera.v1.personal',libraryKey='qa-import-map-library';
    const name='Trail atlas';
    await page.addInitScript(({libraryKey,name})=>{
      window.go={main:{App:{
        Load:()=>localStorage.getItem(libraryKey),
        Save:raw=>localStorage.setItem(libraryKey,raw),
        IsProjectProtected:()=>false, TakeResumeNote:()=>'',
        ReadNoteImport:()=>({name,files:[
          {path:'Index.md',text:'[[Trips/Weekend/River]]'},
          {path:'Trips/Weekend/River.md',text:'River crossing'},
          {path:'Trips/Lake.md',text:'Lake notes'}
        ]})
      }}};
    },{libraryKey,name});
    for (const [language,theme,width] of [['en','light',1050],['ru','dark',360]]) {
      const ru=language==='ru';
      await page.goto(origin+'/__qa_seed');
      await page.evaluate(({cameraKey,libraryKey,language})=>{
        localStorage.setItem(cameraKey,JSON.stringify({x:-1700,y:-800,zoom:.17}));
        localStorage.setItem('videron.interface-language.v1',language);
        localStorage.setItem(libraryKey,JSON.stringify({version:3,active:'personal',spaces:{personal:{
          notes:[{id:'outside',title:'Previous note',x:200,y:700,pinned:true,body:[],plain:'',tags:[],links:[]}],areas:[]
        }},view:{manualLayout:true}}));
      },{cameraKey,libraryKey,language});
      await page.setViewportSize({width,height:760});
      await page.emulateMedia({colorScheme:theme});
      await page.goto(origin);
      async function openSidebar() {
        const toggle=page.locator('#sidebar-toggle');
        if(await toggle.getAttribute('aria-expanded')==='false')await toggle.click();
      }
      await openSidebar();
      await page.locator('[data-page=list]').click();
      await openSidebar();
      await page.locator('#workspace-switch').click();
      await page.getByRole('menuitem',{name:ru?'Импорт из Obsidian и файлов…':'Import from Obsidian or files…',exact:true}).click();
      const panel=page.locator('.note-import-dialog');
      await panel.getByRole('button',{name:ru?/Папка с заметками/:/Notes folder/}).click();
      await panel.getByRole('button',{name:ru?'Добавить на карту':'Add to map',exact:true}).click();
      const imported=(ru?'Импорт':'Import')+' · '+name;
      const toast=page.locator('#toast');
      const folder=toast.getByRole('button',{name:ru?'Открыть папку «'+imported+'»':'Open folder “'+imported+'”',exact:true});
      await folder.waitFor();
      assert.match(await toast.innerText(),/3/);
      assert.ok(await toast.getByRole('button',{name:ru?'Отменить':'Undo',exact:true}).isVisible());
      assert.ok(await page.locator('#graph').isVisible());
      // This camera was deliberately nowhere near either the old note or the new ones.
      // Check the production camera memory and persisted records against the actual canvas.
      await page.waitForFunction(({libraryKey,cameraKey})=>{
        const camera=JSON.parse(localStorage.getItem(cameraKey));
        const notes=JSON.parse(localStorage.getItem(libraryKey)).spaces.personal.notes.filter(n=>n.id!=='outside');
        const {width,height}=document.querySelector('#graph').getBoundingClientRect();
        return notes.length===3 && camera?.zoom>=.84 && notes.some(n=>Math.abs(n.x-camera.x)*camera.zoom<width/2 && Math.abs(n.y-camera.y)*camera.zoom<height/2);
      },{libraryKey,cameraKey});
      await folder.click();
      const list=page.locator('#list-stage');
      const show=list.getByRole('button',{name:ru?'Показать на карте':'Show on map',exact:true});
      assert.equal(await page.locator('#crumb-page').textContent(),imported);
      assert.ok(await show.evaluate(el=>document.activeElement===el),'Opening from the notification gives the folder keyboard focus');
      const actions=await page.locator('.surface-actions').boundingBox(),showBox=await show.boundingBox();
      assert.ok(showBox.y>=actions.y+actions.height,'A wrapped creation toolbar leaves the folder actions visible');
      await list.locator('.child-area').filter({hasText:'Trips'}).click();
      await list.locator('.child-area').filter({hasText:'Weekend'}).click();
      assert.ok(await list.getByText('River',{exact:true}).isVisible());
      await show.click();
      await page.waitForFunction(({libraryKey,cameraKey})=>{
        const camera=JSON.parse(localStorage.getItem(cameraKey));
        const river=JSON.parse(localStorage.getItem(libraryKey)).spaces.personal.notes.find(n=>n.title==='River');
        const zoom=parseInt(document.querySelector('#actual-size').textContent,10);
        return Math.hypot(camera.x-river.x,camera.y-river.y)<8 && Math.abs(zoom-camera.zoom*100)<2;
      },{cameraKey,libraryKey});
      const canvas=await page.locator('#graph').boundingBox();
      await page.mouse.dblclick(canvas.x+canvas.width/2,canvas.y+canvas.height/2);
      await page.locator('.ve-content').getByText('River crossing',{exact:true}).waitFor();
      await page.getByRole('button',{name:ru?'К карте':'Back to map',exact:true}).click();
      await page.reload();
      await openSidebar();
      await page.getByRole('treeitem',{name:imported,exact:true}).click();
      await show.click();
      assert.ok(await page.locator('#graph').evaluate(el=>document.activeElement===el));
    }
  }
};
