import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict'
import {scriptedPeer} from './workspace-sync.mjs'

export const workspaceConnectUXCases={
  async 'workspace.connect-ux'({page}){
    const address='https://sync.example.invalid:443',ticket='verified:local-test'
    const calls=[], hostFolder='/qa/shared'
    let activeProject='',created=false,acceptUpload=false
    const profile=()=>({ticket,address,projectId:activeProject,projectName:activeProject==='new'?'Shared':'Archive',hasSpace:activeProject!=='new'})
    const peer=await scriptedPeer(page,{},{
      VerifySyncServer:()=>{activeProject='';return profile()},
      ListServerProjects:()=>({supported:true,canManage:true,projects:[{id:'',name:'Archive'}]}),
      CreateServerProject:(_,title)=>{
        assert.equal(title,'Shared');assert.ok(!created,'Retry must reuse the newly created project')
        created=true;activeProject='new';calls.push('create');return profile()
      },
      DiscardSyncServerTicket:()=>{},
      ManagedServerFolder:()=>'/qa/remote',
      InspectSpaceFolder:folder=>({folder,exists:folder===hostFolder,encrypted:false}),
      PickFolder:()=>{calls.push('pick');return ''},
      JoinSpaceServer:(_,folder)=>{
        assert.equal(activeProject,'');assert.equal(folder,'/qa/remote')
        calls.push('open');throw Error('VD_SERVER_OFFLINE')
      },
      ConnectSpaceServer:(folder,credential)=>{
        assert.equal(activeProject,'new');assert.equal(folder,hostFolder);assert.equal(credential,ticket)
        calls.push('upload');if(!acceptUpload)throw Error('VD_SERVER_OFFLINE')
      }
    })
    for(const [theme,lang,width] of [['light','en',1000],['dark','ru',360]]){
      created=false;acceptUpload=false;calls.length=0
      await page.setViewportSize({width:1000,height:740})
      await selectLanguage(page,lang)
      await page.emulateMedia({colorScheme:theme})
      const ru=lang==='ru',panel=page.locator('.space-server-dialog')
      const button=name=>panel.getByRole('button',{name,exact:true})
      const open=button(ru?'Открыть проект':'Open project')
      const publish=button(ru?'Подключить это пространство…':'Connect this space…')
      const name=panel.getByRole('textbox',{name:ru?'Название нового проекта':'New project name'})
      const confirm=button(ru?'Создать и подключить':'Create and connect')
      const error=panel.getByRole('alert').filter({hasText:ru?'Сервер недоступен':'Server unavailable'})
      const settings=panel.locator('.server-project-options')
      const signIn=async()=>{
        await page.locator('#workspace-switch').click()
        await page.getByRole('menuitem',{name:ru?'Подключиться к серверу…':'Connect to server…',exact:true}).click()
        await panel.getByLabel(ru?'Адрес сервера':'Server address').fill('sync.example.invalid')
        await panel.getByLabel(ru?'Пароль сервера':'Server password').fill('sample-password')
        await panel.getByLabel(ru?'Пароль сервера':'Server password').press('Enter')
        await open.waitFor()
      }
      await signIn()
      await page.setViewportSize({width,height:740})
      assert.ok(await publish.isVisible());assert.ok(await settings.locator('select').first().isHidden())
      assert.equal(await panel.evaluate(el=>el.scrollWidth>el.clientWidth),false)
      const manage=button(ru?'Действия с проектом на сервере':'Server project actions')
      const remove=button(ru?'Удалить с сервера…':'Delete from server…')
      await manage.press('Enter');assert.ok(await remove.isVisible());assert.ok(await settings.locator('select').first().isHidden())
      await remove.press('Enter')
      const cancel=button(ru?'Отмена':'Cancel')
      assert.ok(await cancel.evaluate(el=>document.activeElement===el))
      await cancel.press('Escape');assert.ok(await remove.evaluate(el=>el===document.activeElement))
      await remove.press('Escape');assert.ok(await manage.evaluate(el=>el===document.activeElement))
      await publish.press('Enter');assert.equal(await name.inputValue(),'Shared')
      const notice=panel.getByText(ru?/Сервер сможет читать/:/The server will be able to read/).filter({visible:true})
      assert.ok(await notice.isVisible(),'An unencrypted upload must explain what the server can read')
      await button(ru?'Назад':'Back').press('Enter');assert.ok(await open.isVisible());assert.ok(await name.isHidden())
      assert.ok(await notice.isHidden(),'Opening an existing server project must not suggest a local upload')
      await panel.getByLabel(ru?'Проект на сервере':'Server project',{exact:true}).selectOption('new-project')
      const encrypt=panel.getByRole('checkbox',{name:ru?'Зашифровать пространство':'Encrypt space'})
      assert.ok(await notice.isVisible())
      await encrypt.check()
      assert.ok(await notice.isHidden())
      const secret=panel.locator('[name=space-password]:visible')
      await secret.fill('sample password')
      await encrypt.uncheck()
      assert.ok(await notice.isVisible())
      await encrypt.check()
      assert.equal(await secret.inputValue(),'','Disabling space encryption must clear the password')
      await name.press('Escape');await panel.waitFor({state:'hidden'})
      assert.deepEqual(calls,[],'Closing the preview must leave the server and local files untouched')
      await page.setViewportSize({width:1000,height:740})
      await signIn();await page.setViewportSize({width,height:740})
      await settings.locator('summary').press('Enter')
      const folder=settings.getByLabel(ru?'Рабочая папка на этом компьютере':'Working folder on this computer')
      await folder.selectOption('browse')
      await page.waitForFunction(()=>!document.querySelector('.space-server-dialog')?.hasAttribute('data-working'))
      assert.equal(await folder.inputValue(),'')
      await settings.locator('summary').press('Enter')
      await open.press('Enter');await error.waitFor()
      assert.deepEqual(calls,['pick','open'],'Opening a remote project must never publish local notes')
      await publish.click();assert.equal(await name.inputValue(),'Shared')
      await name.press('Enter');await error.waitFor()
      await page.waitForFunction(()=>document.querySelector('.server-projects input[readonly]'))
      assert.deepEqual(calls,['pick','open','create','upload'])
      acceptUpload=true;await confirm.click();await panel.waitFor({state:'hidden'})
      assert.deepEqual(calls,['pick','open','create','upload','upload'])
      assert.equal(peer.text('draft'),'Base')
    }
  }
}
