import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const noteExportUXCases={
  async 'workspace.export-obsidian-ux'({page}) {
    const area=(id,name,parentId=null)=>({id,name,parentId,color:'#a7b9cf'});
    const note=(id,title,areaId,extra={})=>({id,title,areaId,body:[],plain:'',tags:[],links:[],x:0,y:0,...extra});
    const fixture={version:3,active:'vault',spaces:{vault:{name:'Research',areas:[
      area('import','Import · Sketches'),area('field','Field','import'),area('private','Private','import')
    ],notes:[
      note('root','Home','import',{links:['nested','other','secret']}),
      note('nested','Findings','field',{body:[{type:'image',alt:'pixel',src:'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAusB9Y9lttkAAAAASUVORK5CYII='}]}),
      note('other','Elsewhere',null),note('secret','','private',{sealed:'fake-encrypted-fixture'})
    ]}}};
    let protectedSpace=false, cancel=false;
    const saved=[],open=[];
    const bridge={
      Load:()=>JSON.stringify(fixture),Save:()=>{},IsProjectProtected:()=>protectedSpace,TakeResumeNote:()=>'',
      WriteNoteExport(kind,title,workspaceFolder,allowed,bundle){
        if(cancel)return null;
        saved.push({kind,allowed,bundle});
        return {folder:'/synthetic/export/'+kind};
      },
      OpenFolder(folder){open.push(folder);}
    };
    await page.exposeFunction('noteExportAudit',(method,args)=>bridge[method](...args));
    await page.addInitScript(methods=>{
      window.go={main:{App:Object.fromEntries(methods.map(m=>[m,(...args)=>window.noteExportAudit(m,args)]))}};
    },Object.keys(bridge));
    for (const [language,theme,width] of [['en','light',1000],['ru','dark',360]]) {
      const ru=language==='ru';
      protectedSpace=ru;
      await page.reload();
      await page.setViewportSize({width:1000,height:760});
      await page.emulateMedia({colorScheme:theme});await selectLanguage(page,language);
      await page.setViewportSize({width,height:760});
      const showSidebar=async()=>{
        if(!await page.locator('#workspace-switch').isVisible())await page.locator('#sidebar-toggle').click();
      };
      await showSidebar();
      await page.getByRole('treeitem',{name:'Import · Sketches',exact:true}).click();
      const begin=async()=>{
        await showSidebar();
        await page.locator('#workspace-switch').click();
        await page.getByRole('menuitem',{name:ru?'Экспорт в Markdown или ZIP…':'Export to Markdown or ZIP…',exact:true}).click();
      };
      await begin();
      const panel=page.getByRole('dialog',{name:ru?'Экспорт заметок':'Export notes',exact:true});
      const scope=panel.getByRole('combobox',{name:ru?'Что экспортировать':'What to export',exact:true});
      const folder=panel.getByRole('button',{name:ru?'Папка для Obsidian…':'Folder for Obsidian…',exact:true});
      const zip=panel.getByRole('button',{name:ru?'Сохранить ZIP…':'Save ZIP…',exact:true});
      await scope.waitFor();
      assert.equal(await scope.inputValue(),'import');
      assert.equal(await scope.evaluate(el=>el===document.activeElement),true);
      await scope.selectOption('private');
      assert.ok(await folder.isDisabled() && await zip.isDisabled());
      assert.match(await panel.innerText(),ru?/Пропущено заметок под паролем ·\s1/:/Password-protected notes skipped ·\s1/);
      await scope.selectOption('');
      assert.match(await panel.innerText(),ru?/экспорта: 3/:/to export: 3/);
      await scope.selectOption('import');
      if(protectedSpace){
        assert.ok(await zip.isDisabled());
        await panel.getByRole('checkbox').check();
      }
      assert.equal(await panel.evaluate(n=>n.scrollWidth<=n.clientWidth+1),true);
      const first=ru?zip:folder;
      const before=saved.length;
      cancel=true;await first.click();await page.locator('.space-dialog[data-working]').waitFor({state:'hidden'});
      assert.equal(await scope.inputValue(),'import');assert.equal(saved.length,before);
      cancel=false;await first.click();await panel.waitFor({state:'hidden'});
      const {bundle,kind,allowed}=saved.at(-1);
      assert.equal(kind,ru?'zip':'folder');assert.equal(allowed,protectedSpace);
      assert.equal(bundle.name,'Import · Sketches');
      assert.deepEqual(bundle.files.filter(f=>f.path.endsWith('.md')).map(f=>f.path),['Home.md','Field/Findings.md']);
      assert.ok(bundle.files.some(f=>f.path.startsWith('_attachments/') && f.src?.startsWith('data:image/png;base64,')));
      assert.match(bundle.files[0].text,/\.\/Field\/Findings\.md/);
      assert.doesNotMatch(JSON.stringify(bundle),/Elsewhere|fake-encrypted-fixture/);
      const show=page.locator('#toast').getByRole('button',{name:ru?'Показать папку архива':'Open export folder',exact:true});
      assert.doesNotMatch(await show.getAttribute('title'),/Ctrl|⌘/);
      await show.click();
      assert.equal(open.at(-1),'/synthetic/export/'+kind);
    }
  }
};
