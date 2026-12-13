import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const noteImportUXCases={
  async 'workspace.note-import-ux'({page}){
    const example={name:'Field notes',files:[
      {path:'Index.md',text:'[[Trips/Weekend/Checklist]]'},
      {path:'Trips/Weekend/Checklist.md',text:'![[photo.png]]'}
    ],images:[{path:'photo.png',src:'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII='}]};
    await page.addInitScript(bundle=>{
      let saved=JSON.stringify({version:3,active:'personal',spaces:{personal:{name:'Fixture',notes:[],areas:[]}}});
      window.importFixture={next:bundle,kinds:[]};
      window.go={main:{App:{
        Load:()=>saved,Save:raw=>{saved=raw},IsProjectProtected:()=>false,TakeResumeNote:()=>'',
        ReadNoteImport(kind){
          const pick=window.importFixture;
          pick.kinds.push(kind);
          if(pick.next==='pending')return new Promise(resolve=>{pick.finish=resolve});
          if(pick.next==='error')throw Error('VD_IMPORT_EMPTY');
          if(pick.next==='encoding')throw Error('VD_IMPORT_ZIP_NAME_ENCODING');
          return pick.next;
        }
      }}};
    },example);
    for(const [language,theme,width] of [['en','light',1040],['ru','dark',360]]){
      await page.reload();
      await page.setViewportSize({width:1040,height:700});
      await selectLanguage(page,language);
      await page.emulateMedia({colorScheme:theme});
      await page.waitForFunction(t=>document.documentElement.dataset.theme===t,theme);
      await page.setViewportSize({width,height:700});
      const ru=language==='ru',entry=ru?'Импорт из Obsidian и файлов…':'Import from Obsidian or files…';
      const start=page.locator('#empty').getByRole('button',{name:entry,exact:true});
      const box=page.getByRole('dialog',{name:ru?'Импорт заметок':'Import notes',exact:true});
      const pickFolder=box.getByRole('button',{name:ru?'Папка с заметками…':'Notes folder…',exact:true});
      const pickFile=box.getByRole('button',{name:ru?'ZIP или файл…':'ZIP or file…',exact:true});
      const add=box.getByRole('button',{name:ru?'Добавить на карту':'Add to map',exact:true});
      const summary=box.getByRole('status');
      const next=value=>page.evaluate(value=>{window.importFixture.next=value},value);
      await start.click();
      assert.equal(await add.count(),0);
      assert.match(await box.innerText(),/Fixture/);
      assert.match(await pickFolder.innerText(),/Obsidian/);
      assert.match(await pickFile.innerText(),/ZIP/);
      assert.ok(await box.evaluate(n=>n.scrollWidth<=n.clientWidth+1));
      await next('error');
      await pickFolder.click();
      await summary.filter({hasText:ru?'нет подходящих заметок':'no supported notes'}).waitFor();
      assert.ok(await pickFolder.evaluate(n=>n===document.activeElement));
      await next('encoding');
      await pickFile.click();
      await summary.filter({hasText:ru?'Выберите распакованную папку':'Choose the unpacked notes folder'}).waitFor();
      assert.match(await summary.textContent(),/UTF-8/);
      assert.equal(await add.count(),0);
      await next(example);
      await pickFolder.press('Enter');
      await add.waitFor();
      assert.ok(await add.evaluate(n=>n===document.activeElement));
      assert.match(await summary.textContent(),ru?/Заметок: 2 · Папок: 2 · Картинок: 1/:/Notes: 2 · Folders: 2 · Images: 1/);
      const preview=await summary.innerText();
      await next(null);
      await pickFile.click();
      assert.equal(await summary.innerText(),preview);
      assert.ok(await add.isEnabled());
      assert.ok(await pickFile.evaluate(n=>n===document.activeElement));
      await next('pending');
      await pickFile.click();
      await summary.filter({hasText:ru?'Читаем заметки':'Reading notes'}).waitFor();
      assert.ok(await add.isDisabled());
      await page.keyboard.press('Escape');
      await box.waitFor({state:'hidden'});
      await page.evaluate(bundle=>window.importFixture.finish(bundle),example);
      assert.ok(await start.isVisible(),'Cancelling the dialog ignores a late picker result');
      await start.click();
      assert.equal(await add.count(),0);
      await next({...example,name:'Notes.zip'});
      await pickFile.click();
      await summary.filter({hasText:'Notes.zip'}).waitFor();
      await add.click();
      await box.waitFor({state:'hidden'});
      assert.ok(await start.isHidden());
      await page.locator('#map-add').click();
      await page.getByRole('menuitem',{name:entry,exact:true}).click();
      await pickFolder.waitFor();
      assert.deepEqual(await page.evaluate(()=>window.importFixture.kinds),['folder','file','folder','file','file','file']);
      await page.keyboard.press('Escape');
    }
  }
};
