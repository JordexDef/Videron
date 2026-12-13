import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const gridUXCases = {
  async 'map.change-stage-ux'({page,seed,primary}) {
    const stages=['Plan','Review','Shipped'];
    const track={id:'road',name:'Release',color:'#8295b1',grid:{cols:3,rows:1,x:-100,y:0,spacing:100,stages}};
    const note=(id,title,slot)=>({id,title,x:-100+slot*100,y:0,slot,pinned:true,areaId:'road',tags:[],links:[],body:[]});
    for (const [theme,locale,width] of [['light','en',1024],['dark','ru',360]]) {
      const ru=locale==='ru';
      await page.setViewportSize({width:1024,height:700});
      await page.emulateMedia({colorScheme:theme});
      await seed({areas:[track],notes:[note('map','Landing page',0),note('report','Report',1)]});
      await selectLanguage(page,locale);
      await page.waitForFunction(t=>document.documentElement.dataset.theme===t,theme);
      const canvas=await page.locator('#graph').boundingBox();
      await page.mouse.click(canvas.x+canvas.width/2-100,canvas.y+canvas.height/2,{button:'right'});
      await page.getByRole('menuitem',{name:ru?'Изменить этап…':'Change stage…',exact:true}).click();
      const choice=name=>page.getByRole('menuitemradio',{name,exact:true});
      const full=ru?'Review · нет мест':'Review · full';
      assert.equal(await choice(full).isDisabled(),true);
      assert.equal(await choice('Plan').getAttribute('aria-checked'),'true');
      await page.keyboard.press('Escape');
      await page.getByRole('treeitem',{name:'Release',exact:true}).click();
      await page.setViewportSize({width,height:700});
      await page.locator('#workspace-view-list').click();
      const control=page.locator('.note-list-entry').filter({has:page.locator('[data-note-id="map"]')}).locator('.note-stage-choice');
      await control.click();
      assert.equal(await choice('Plan').evaluate(el=>el===document.activeElement),true);
      await page.keyboard.press('ArrowDown');
      assert.equal(await choice('Shipped').evaluate(el=>el===document.activeElement),true);
      await page.keyboard.press('Enter');
      const slots=async target=>page.waitForFunction(slot=>{
        const space=JSON.parse(localStorage.getItem('videron.library.v1')).spaces.personal;
        const note=space.notes.find(n=>n.id==='map');
        return note.slot===slot && note.areaId==='road' && space.notes.find(n=>n.id==='report').slot===1;
      },target);
      await slots(2);
      assert.equal(await control.evaluate(el=>el===document.activeElement),true);
      assert.match(await control.innerText(),/Shipped/);
      assert.ok(await page.locator('#list-stage').evaluate(el=>el.scrollWidth<=el.clientWidth+1));
      await page.keyboard.press(primary+'+z');
      await slots(0);
      assert.match(await control.innerText(),/Plan/);
    }
  },
  async 'map.grid-creation-ux'({page, seed, primary}) {
    const track = {id:'old',name:'Release',color:'#8295b1',grid:{cols:2,rows:1,x:-100,y:0,spacing:120,stages:['Plan','Ship']}};
    const note = {id:'work',title:'Work',body:[],plain:'',tags:[],links:[],pinned:true,areaId:'old',slot:1,x:20,y:0};
    const libraryKey = 'videron.library.v1';
    const button = (parent, name) => parent.getByRole('button',{name,exact:true});
    for (const theme of ['light','dark']) {
      await page.emulateMedia({colorScheme:theme});
      await seed({notes:[note],areas:[track]});
      await page.waitForFunction(theme => document.documentElement.dataset.theme === theme, theme);

      await button(page,'Add').click();
      await page.getByRole('menuitem',{name:'Grid…',exact:true}).click();
      const dialog=page.getByRole('dialog',{name:'New grid',exact:true});
      await dialog.waitFor();
      assert.equal(await dialog.getByRole('group',{name:'Create on the map'}).count(),0);
      await page.keyboard.press('Escape');

      await page.locator('#graph').click({button:'right',position:{x:140,y:175}});
      assert.equal(await page.getByRole('menuitem',{name:/stage track/i}).count(),0);
      await page.getByRole('menuitem',{name:'Create grid here…',exact:true}).click();
      await dialog.waitFor();
      assert.equal(await dialog.getByRole('group',{name:'Create on the map'}).count(),0);
      assert.equal(await dialog.getByLabel('Name',{exact:true}).getAttribute('required'),null);
      assert.equal(await dialog.getByRole('slider').count(),0);
      await dialog.getByLabel('Columns',{exact:true}).fill('3');
      await dialog.getByLabel('Rows',{exact:true}).fill('2');
      await button(dialog,'Create grid').click();
      await page.waitForFunction(key=>JSON.parse(localStorage.getItem(key)).spaces.personal.areas.some(a=>a.name==='' && a.grid?.rows===2 && a.grid.cols===3 && !a.grid.stages),libraryKey);

      await page.locator('#new-area').click();
      const chooser=page.getByRole('dialog');
      assert.deepEqual(await chooser.getByRole('group',{name:'Create on the map'}).getByRole('button').allTextContents(),['Folder','Grid']);
      await button(chooser,'Grid').click();
      await chooser.getByLabel('Name',{exact:true}).fill('Contacts');
      const spacing=chooser.locator('summary').filter({hasText:'Grid spacing'});
      await spacing.click();
      await chooser.getByRole('spinbutton',{name:'Horizontal spacing'}).fill('75');
      await button(chooser,'Create grid').click();
      await page.waitForFunction(key=>JSON.parse(localStorage.getItem(key)).spaces.personal.areas.some(a=>a.name==='Contacts' && a.grid?.spacing===75),libraryKey);

      await page.reload();
      await page.getByRole('treeitem',{name:'Release',exact:true}).click({button:'right'});
      await page.getByRole('menuitem',{name:'Stage track settings…',exact:true}).click();
      const settings=page.getByRole('dialog',{name:'Stage track settings',exact:true});
      await settings.getByLabel('Stage name 2',{exact:true}).fill('Sent');
      await button(settings,'Save').click();
      const snapshot=async(label)=>page.waitForFunction(({key,label})=>{
        const space=JSON.parse(localStorage.getItem(key)).spaces.personal;
        const old=space.areas.find(a=>a.id==='old');
        return old?.grid.stages.join(',')==='Plan,'+label && space.notes[0]?.areaId==='old' && space.notes[0].slot===1;
      },{key:libraryKey,label});
      await snapshot('Sent');
      await page.locator('#graph').focus();await page.keyboard.press(primary+'+z');
      await snapshot('Ship');
    }
  }
};
