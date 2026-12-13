import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict'

export const vaultSpaceUXCases={
  async 'workspace.space-protection'({page}){
    const source='/qa/original',target='/qa/private-copy',single='/qa/separate-space'
    const note={id:'topic',title:'Meeting',plain:'Current revision',body:[{type:'paragraph',runs:[{text:'Current revision'}]}],tags:[],links:[],pinned:true,x:0,y:0}
    let catalog,libraryPassword,files,picked,failCopy
    const bridge={
      Load:()=>JSON.stringify(catalog),Save:raw=>{catalog=JSON.parse(raw)},TakeResumeNote:()=>'',
      IsProjectProtected:()=>!!libraryPassword,
      ProtectProject:(raw,password)=>{catalog=JSON.parse(raw);libraryPassword=password},
      PickFolder:()=>picked,CloseFolderSpace:()=>{},
      InspectSpaceFolder:folder=>({folder,exists:files.has(folder),encrypted:!!files.get(folder)?.password}),
      OpenFolderSpace:(folder,password)=>{
        const file=files.get(folder)
        if(file.password!==password)throw Error('VD_PASSWORD')
        return JSON.stringify(file.data)
      },
      SaveFolderSpace:(folder,raw)=>{files.get(folder).data=JSON.parse(raw)},
      CreateFolderSpace:(folder,raw,password)=>{
        assert.ok(!files.has(folder))
        if(failCopy && folder===target){failCopy=false;throw Error('VD_WRITE')}
        files.set(folder,{data:JSON.parse(raw),password})
      }
    }
    await page.exposeFunction('vaultSpaceNative',(method,args)=>bridge[method](...args))
    await page.addInitScript(methods=>{
      window.go={main:{App:Object.fromEntries(methods.map(m=>[m,(...args)=>window.vaultSpaceNative(m,args)]))}}
    },Object.keys(bridge))
    const sidebar=page.locator('#workspace-switch'),badge=page.locator('#space-protection-label')
    const visibleSidebar=async()=>{if(!await sidebar.isVisible())await page.locator('#sidebar-toggle').click()}
    const button=(panel,label)=>panel.getByRole('button',{name:label,exact:true})
    for(const [lang,theme,width] of [['en','light',1040],['ru','dark',360]]){
      libraryPassword='';picked='';failCopy=true
      catalog={version:3,active:'desk',spaces:{
        desk:{name:'Desk',notes:[structuredClone(note)],areas:[]},original:{name:'Field',folder:source,encrypted:false}
      },view:{manualLayout:true}}
      files=new Map([[source,{data:{name:'Field',notes:[structuredClone(note)],areas:[]},password:''}]])
      await page.reload();await page.locator('#space-name').filter({hasText:'Desk'}).waitFor()
      await page.setViewportSize({width:1040,height:760})
      await selectLanguage(page,lang)
      await page.emulateMedia({colorScheme:theme});await page.setViewportSize({width,height:760})
      await page.waitForFunction(t=>document.documentElement.dataset.theme===t,theme)
      const ru=lang==='ru',settings=page.locator('.vault-dialog'),area=settings.locator('.space-protection')
      const noPassword=ru?'Без пароля пространства':'No space password',unlocked=ru?'Зашифровано · открыто':'Encrypted · unlocked'
      const openSecurity=async()=>{
        await visibleSidebar();await sidebar.click()
        await page.getByRole('menuitem',{name:ru?'Защита пространства…':'Space protection…'}).click()
        await area.waitFor()
      }
      const switchTo=async name=>{
        await visibleSidebar();await sidebar.click()
        await page.getByRole('menuitemradio',{name,exact:true}).click()
        await page.waitForFunction(n=>document.querySelector('#space-name').textContent===n,name)
      }
      await openSecurity()
      await area.getByText('Desk — '+noPassword,{exact:true}).waitFor()
      assert.equal(await area.locator('h3').evaluate(n=>n===document.activeElement),true)
      await button(area,ru?'Задать пароль библиотеки':'Set library password').click()
      for (const field of await settings.locator('input[type=password]').all())await field.fill('library-test-secret')
      await settings.locator('button[type=submit]').click()
      await area.getByText('Desk — '+unlocked,{exact:true}).waitFor()
      assert.equal(libraryPassword,'library-test-secret')
      await page.keyboard.press('Escape')
      assert.equal(await badge.textContent(),unlocked)

      await switchTo('Field')
      assert.notEqual(await badge.textContent(),unlocked,'A library password must not label a plain folder as encrypted')
      await openSecurity();await area.getByText('Field — '+noPassword,{exact:true}).waitFor()
      await button(area,ru?'Создать зашифрованную копию…':'Create encrypted copy…').click()
      const form=page.locator('.space-dialog'),nameField=form.locator('input[name=space-name]')
      await nameField.fill('Field private')
      assert.match(await form.innerText(),ru?/Исходная папка, её история/:/original folder, its history/)
      const submit=button(form,ru?'Создать копию':'Create copy')
      assert.ok(await submit.isDisabled())
      picked=source;await button(form,ru?'Выбрать папку…':'Choose a folder…').click()
      const fillPassword=async value=>{for(const input of await form.locator('.space-passphrase input').all())await input.fill(value)}
      await fillPassword('test-copy-password');await submit.click()
      await form.locator('[role=alert]').filter({hasText:/\S/}).waitFor()
      assert.equal(files.size,1)
      assert.equal(await form.locator('.space-passphrase input').first().inputValue(),'test-copy-password')
      picked=target;await button(form,ru?'Сменить папку…':'Change folder…').click()
      await form.getByText(target,{exact:true}).waitFor()
      assert.equal(await form.locator('.space-passphrase input').first().inputValue(),'')
      await fillPassword('test-copy-password');await submit.click()
      await form.locator('[role=alert]').filter({hasText:/\S/}).waitFor()
      assert.equal(await nameField.inputValue(),'Field private')
      assert.equal(await form.locator('.space-passphrase input').first().inputValue(),'test-copy-password')
      assert.equal(catalog.active,'original');assert.equal(files.size,1)
      await submit.click()
      await form.waitFor({state:'detached'})
      assert.equal(catalog.spaces.original.encrypted,false)
      assert.equal(files.get(source).password,'')
      assert.equal(files.get(target).password,'test-copy-password')
      assert.deepEqual(files.get(target).data.notes,files.get(source).data.notes)
      assert.equal(catalog.spaces[catalog.active].folder,target)
      assert.equal(await badge.textContent(),unlocked)
      await openSecurity();await area.getByText('Field private — '+unlocked,{exact:true}).waitFor()
      assert.ok(await button(area,ru?'Заблокировать сейчас':'Lock now').isVisible())
      assert.equal(await area.getByRole('button',{name:ru?'Создать зашифрованную копию…':'Create encrypted copy…'}).count(),0)
      await page.keyboard.press('Escape')

      await switchTo('Desk');await openSecurity()
      await button(area,ru?'Отдельный пароль пространства…':'Separate space password…').click()
      picked=single;await button(form,ru?'Выбрать папку…':'Choose a folder…').click()
      await fillPassword('individual-password')
      await button(form,ru?'Перенести':'Move').click();await form.waitFor({state:'detached'})
      assert.equal(catalog.spaces.desk.folder,single);assert.equal(catalog.spaces.desk.encrypted,true)
      assert.equal(files.get(single).password,'individual-password')
      assert.equal(files.get(single).data.notes[0].plain,note.plain)
    }
  }
}
