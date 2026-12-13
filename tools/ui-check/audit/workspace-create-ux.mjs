import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const spaceCreateUXCases={
  async 'workspace.create-ux'({page}){
    let catalog={version:3,active:'',spaces:{},view:{manualLayout:true}};
    let picked='',chosen=0;
    const folders=new Map();
    const bridge={
      Load:()=>JSON.stringify(catalog),Save:raw=>{catalog=JSON.parse(raw)},
      IsProjectProtected:()=>false,TakeResumeNote:()=>'',
      PickFolder:()=>{chosen++;return picked},
      InspectSpaceFolder:folder=>({folder,exists:folders.has(folder),encrypted:false}),
      CreateFolderSpace:(folder,raw,password)=>{folders.set(folder,{data:JSON.parse(raw),protected:!!password})},
      CloseFolderSpace:()=>{},ConnectSpaceServer:()=>{},VerifySyncServer:()=>{},ServerConnection:()=>null
    };
    await page.exposeFunction('spaceCreateCall',(method,args)=>bridge[method](...args));
    await page.addInitScript(methods=>{
      window.go={main:{App:Object.fromEntries(methods.map(m=>[m,(...args)=>window.spaceCreateCall(m,args)]))}};
    },Object.keys(bridge));
    await page.reload();
    const welcome=page.locator('#space-welcome');
    await welcome.waitFor();
    await welcome.getByRole('button',{name:'Connect to server',exact:true}).click();
    await page.getByLabel('Server address',{exact:true}).waitFor();await page.keyboard.press('Escape');
    await welcome.getByRole('button',{name:'Create space',exact:true}).click();
    await page.getByRole('textbox',{name:'Name',exact:true}).press('Escape');
    assert.ok(await welcome.isVisible());

    for(const [language,theme,width] of [['en','light',1000],['ru','dark',360]]){
      await page.setViewportSize({width:1000,height:720});
      await selectLanguage(page,language);
      await page.emulateMedia({colorScheme:theme});await page.setViewportSize({width,height:720});
      const ru=language==='ru',button=(panel,name)=>panel.getByRole('button',{name,exact:true});
      const start=page.locator('#workspace-create'),menu=page.locator('#workspace-switch');
      const panel=page.getByRole('dialog',{name:ru?'Новое пространство':'New space'});
      const input=panel.getByRole('textbox',{name:ru?'Название':'Name',exact:true});
      const openSidebar=async()=>{if(!await start.isVisible())await page.locator('#sidebar-toggle').click()};
      const title=language+' local',path='/spaces/'+language,styled=language+' custom';
      await openSidebar();await start.focus();await page.keyboard.press('Enter');
      await input.waitFor();assert.ok(await input.evaluate(el=>el===document.activeElement));
      assert.match(await panel.innerText(),ru?/Библиотека Videron/:/Videron library/);
      const choose=button(panel,ru?'Выбрать папку…':'Choose a folder…');
      const change=button(panel,ru?'Сменить папку…':'Change folder…');
      await input.fill(title);picked='';await choose.click();
      await panel.locator('.workspace-activity').waitFor({state:'hidden'});
      assert.equal(await input.inputValue(),title);
      await input.press('Escape');await panel.waitFor({state:'hidden'});
      assert.ok(await start.evaluate(el=>document.activeElement===el));
      await start.press('Enter');await input.fill(title);const calls=chosen;await input.press('Enter');
      await panel.waitFor({state:'hidden'});
      assert.equal(await page.locator('#space-name').textContent(),title);
      assert.equal(chosen,calls);assert.equal(catalog.spaces[catalog.active].name,title);
      assert.equal(catalog.spaces[catalog.active].folder,undefined);
      assert.ok(await page.locator('#first-note').evaluate(el=>document.activeElement===el));
      if(width<680)assert.equal(await page.locator('#sidebar-toggle').getAttribute('aria-expanded'),'false');

      await openSidebar();await menu.click();
      await page.getByRole('menuitem',{name:ru?'Подключиться к серверу…':'Connect to server…',exact:true}).waitFor();
      await page.getByRole('menuitem',{name:ru?'Создать пространство…':'Create space…',exact:true}).click();
      picked=path;await choose.click();await change.waitFor();assert.equal(await input.inputValue(),language);
      picked=path+'-moved';await change.click();await panel.getByText(picked,{exact:true}).waitFor();
      assert.equal(await input.inputValue(),language+'-moved');
      await input.fill(styled);picked=path;await change.click();await panel.getByText(path,{exact:true}).waitFor();
      assert.equal(await input.inputValue(),styled);
      await button(panel,ru?'Хранить в библиотеке Videron':'Store in the Videron library').click();
      assert.equal(await panel.getByRole('checkbox').count(),0);
      await choose.click();const encrypt=panel.getByRole('checkbox');await encrypt.check();
      await input.press('Enter');assert.equal(await panel.locator('input[aria-invalid=true]').count(),1);
      for(const field of await panel.locator('input[type=password]').all())await field.fill('sample-test-only');
      await button(panel,ru?'Создать':'Create').click();await panel.waitFor({state:'hidden'});
      assert.equal(catalog.spaces[catalog.active].folder,path);assert.ok(folders.get(path).protected);
      assert.equal(folders.get(path).data.name,styled);
    }
  }
};
