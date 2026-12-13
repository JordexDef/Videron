import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict'
import {scriptedPeer} from './workspace-sync.mjs'
import path from 'node:path'

export const deliveryStatusCases = {
  async 'workspace.backup-requests'({page}){
    const calls=[],r1='a'.repeat(64),r2='b'.repeat(64),r3='c'.repeat(64)
    let offline=false
    await scriptedPeer(page,{},{
      ServerConnection:()=>({address:'https://sync.example.invalid',autoConnect:true}),
      SyncSpaceServer:()=>{if(offline)throw Error('VD_SERVER_OFFLINE');return 'version'},
      ServerBackups:()=>({limit:3,revision:r1,items:[]}),
      CreateServerBackup:(...args)=>{calls.push(args);return {limit:3,revision:r2,items:[]}},
      SetServerBackupLimit:(...args)=>{calls.push(args);return {limit:5,revision:r3,items:[]}}
    })
    await page.locator('#status[data-delivery=confirmed]').waitFor()
    const panel=page.locator('.server-backups')
    const click=name=>page.getByRole('button',{name,exact:true}).click()
    await page.locator('#settings').click()
    await click('Server backups…')
    await panel.locator('select').waitFor()
    offline=true
    await click('Create backup')
    await panel.locator('.vault-error').filter({hasText:'Server unavailable'}).waitFor()
    assert.deepEqual(calls,[],'must not capture stale server state after a failed sync')
    offline=false
    await click('Create backup')
    await panel.locator('.backup-notice').filter({hasText:'Backup created.'}).waitFor()
    await panel.locator('select').selectOption('5')
    await click('Save')
    await panel.locator('.backup-notice').filter({hasText:'Limit saved.'}).waitFor()
    await click('Create backup')
    await panel.locator('.backup-notice').filter({hasText:'Backup created.'}).waitFor()
    assert.deepEqual(calls,[['/qa/shared',r1],['/qa/shared',5,r2],['/qa/shared',r3]])
  },
  async 'workspace.backup-dialog'({page}){
    const source='/qa/shared',catalog={revision:'a'.repeat(64),limit:3,items:[
      {kind:'auto',encrypted:false,id:'one',created:Date.UTC(2026,1,1),size:3487},
      {kind:'maintenance',encrypted:false,id:'two',created:Date.UTC(2026,0,1),size:90000}
    ]}
    let unavailable=true,missing=true,uploads=0
    await scriptedPeer(page,{},{
      ServerConnection:folder=>folder===source?{address:'https://sync.example.invalid',autoConnect:false}:null,
      SyncSpaceServer:()=>{uploads++;return 'version'},
      ServerBackups:()=>{if(unavailable)throw Error('VD_BACKUPS_UNSUPPORTED');return catalog},
      RestoreServerBackup:(folder,id,name)=>{
        assert.equal(folder,source);assert.equal(id,'one')
        if(missing)throw Error('VD_BACKUP_MISSING')
        return {folder:'/qa/restored',encrypted:false,raw:JSON.stringify({name,areas:[],notes:[]})}
      }
    })
    await page.locator('#status').filter({hasText:'Sync paused'}).waitFor()
    const panel=page.locator('.server-backups')
    for(const [theme,lang] of [['dark','ru'],['light','en']]){
      await page.emulateMedia({colorScheme:theme})
      await selectLanguage(page,lang)
      const ru=lang==='ru'
      const click=name=>page.getByRole('button',{name,exact:true}).click()
      const refresh=()=>click(ru?'Обновить':'Refresh')
      await page.locator('#settings').click()
      await click(ru?'Резервные копии…':'Server backups…')
      await panel.locator('.vault-error').filter({hasText:ru?'Обновите сервер':'Update your Videron server'}).waitFor()
      unavailable=false
      await refresh()
      await panel.locator('select').waitFor()
      assert.equal(await panel.locator('.backup-row').count(),2)
      assert.ok(await panel.locator('.backup-toolbar .button:visible').isDisabled())
      if(process.env.VIDERON_SYNC_SCREENSHOTS)await panel.screenshot({path:path.join(process.env.VIDERON_SYNC_SCREENSHOTS,'backups-'+lang+'.png')})
      await page.setViewportSize({width:360,height:720})
      assert.ok(await panel.evaluate(el=>el.clientWidth>=el.scrollWidth))
      await panel.locator('[data-kind=auto] button').click()
      const input=panel.getByRole('textbox')
      await input.fill('OTHER')
      const submit=panel.locator('[type=submit]')
      assert.ok(await submit.isDisabled())
      await input.fill('Copy')
      assert.ok(await panel.evaluate(el=>el.clientWidth>=el.scrollWidth))
      await submit.click()
      await panel.locator('.vault-error').filter({hasText:ru?'больше нет':'no longer available'}).waitFor()
      await refresh()
      await page.setViewportSize({width:1080,height:720})
      if(ru){
        await click('Готово');unavailable=true
      }else{
        missing=false
        await panel.locator('[data-kind=auto] button').click()
        await input.fill('Copy');await submit.click()
        await page.locator('#space-name').filter({hasText:'Copy'}).waitFor()
        await page.locator('#workspace-switch').click()
        await page.getByRole('menuitemradio',{name:'Shared',exact:true}).waitFor()
      }
    }
    assert.equal(uploads,0)
  },
  async 'workspace.delivery-status'({page,openNote,primary}) {
    let peer,serverError='',nextUpload,attempts=0
    // Older profiles only have a previous time. It cannot confirm this working copy's contents.
    const info={address:'https://sync.example.invalid',autoConnect:false,lastSync:Date.now()-86400000}
    peer=await scriptedPeer(page,{},{
      ServerConnection:()=>info,
      SyncSpaceServer:async()=>{
        attempts++
        if(serverError) throw Error(serverError)
        const request=nextUpload
        if(request && request.text===peer?.text('draft')) {
          nextUpload=null
          await request.response.promise
        }
        info.lastSync=Date.now()
        return 'revision'
      }
    })
    function holdUpload(text) {
      return nextUpload={text,response:Promise.withResolvers()}
    }
    async function expectUpload(request) {
      const deadline=Date.now()+6000
      while(nextUpload===request && Date.now()<deadline)await new Promise(resolve=>setTimeout(resolve,20))
      assert.notEqual(nextUpload,request,'each version must trigger its own exchange')
    }
    const state=page.locator('#status'),editor=page.locator('.ve-save-status [role=status]')
    const text=page.locator('.ve-content .ve-text').first()
    async function shows(target,attribute,value) {
      await page.waitForFunction(([selector,attribute,value])=>document.querySelector(selector)?.getAttribute(attribute)===value,
        [target===state?'#status':'.ve-save-status [role=status]',attribute,value])
    }
    const details=page.locator('#workspace-status-details')
    // The title is populated before boot schedules the initial connection lookup.
    // Wait for that lookup to finish before exercising a saved manual connection.
    await state.filter({hasText:'Sync paused'}).waitFor()
    await page.locator('#workspace-status-toggle').click()
    await details.getByRole('button',{name:'Connect',exact:true}).waitFor()
    assert.equal(await state.getAttribute('data-delivery'),'')
    await page.keyboard.press('Escape')
    await openNote('draft')
    await text.fill('Written while sync is paused')
    await editor.filter({hasText:'Paused · saved locally'}).waitFor()
    assert.equal(peer.text('draft'),'Written while sync is paused')
    await page.locator('.ve-head button').first().click()
    await page.locator('#workspace-status-toggle').click()
    await details.getByRole('button',{name:'Connect',exact:true}).click()
    info.autoConnect=true
    await shows(state,'data-delivery','confirmed')
    await page.keyboard.press('Escape')
    for (const [theme,lang] of [['light','en'],['dark','ru']]) {
      await page.emulateMedia({colorScheme:theme})
      await selectLanguage(page,lang)
      const ru=lang==='ru',first=theme+' first',second=theme+' second'
      await openNote('draft')
      await shows(editor,'data-state','confirmed')
      const disk=peer.hold('save'),upload=holdUpload(first)
      let next
      try {
        await text.fill(first)
        await disk.wait()
        await shows(editor,'data-state','saving')
        disk.release()
        await shows(editor,'data-state','sending')
        await expectUpload(upload)
        const arrow=editor.locator('.ico')
        for (const motion of ['no-preference','reduce']) {
          await page.emulateMedia({reducedMotion:motion})
          assert.equal(await arrow.evaluate(el=>getComputedStyle(el).animationName),motion==='reduce'?'none':'ve-send-arrow')
        }
        next=holdUpload(second)
        await text.fill(second)
        await shows(editor,'data-state','sending')
        upload.response.resolve()
        await expectUpload(next)
        assert.equal(await editor.getAttribute('data-state'),'sending','first upload must not acknowledge the second edit')
      } finally {
        disk.release();upload.response.resolve();next?.response.resolve()
      }
      await shows(editor,'data-state','confirmed')
      assert.equal((await editor.innerText()).trim(),ru?'Сохранено на сервере':'Saved to server')
      await page.setViewportSize({width:360,height:720})
      assert.ok(await editor.locator('span').evaluate(el=>el.offsetWidth>50 && getComputedStyle(el).clipPath==='none'))
      await page.setViewportSize({width:1080,height:720})
      serverError='VD_SERVER_OFFLINE'
      await text.fill(theme+' offline')
      await editor.filter({hasText:ru?'Офлайн · сохранено локально':'Offline · saved locally'}).waitFor()
      assert.equal(await editor.getAttribute('data-state'),'queued')
      assert.match(await editor.getAttribute('title'),ru?/на устройстве/:/on this device/)
      await page.setViewportSize({width:621,height:720})
      assert.ok(await editor.evaluate(el=>{
        const status=el.getBoundingClientRect(), title=el.closest('.ve-head').querySelector('.ve-head-title').getBoundingClientRect()
        return status.top>=title.bottom || status.left>=title.right
      }),'the longer offline status must leave the note title unobscured')
      await page.setViewportSize({width:1080,height:720})
      const attemptsOffline=attempts
      await text.fill(theme+' another offline edit')
      await text.press(primary+'+s')
      await shows(editor,'data-state','queued')
      assert.equal(peer.text('draft'),theme+' another offline edit')
      assert.equal(attempts,attemptsOffline,'typing offline should respect the reconnect delay')
      await page.locator('.ve-head button').first().click()
      await shows(state,'data-delivery','queued')
      assert.match(await state.innerText(),ru?/Офлайн/:/Offline/)
      await page.locator('#workspace-status-toggle').click()
      const panel=page.locator('#workspace-status-details')
      assert.match(await panel.innerText(),ru?/Сохранено на устройстве/:/Saved on this device/)
      serverError='VD_SERVER_AUTH'
      await panel.locator('#workspace-status-retry').click()
      await state.filter({hasText:ru?'Сбой отправки · сохранено локально':'Upload failed · saved locally'}).waitFor()
      assert.equal(await state.getAttribute('data-delivery'),'queued')
      assert.equal(await state.getAttribute('data-connected'),null)
      serverError=''
      await panel.locator('#workspace-status-retry').click()
      await shows(state,'data-delivery','confirmed')
      assert.equal(await state.innerText(),ru?'Сохранено на сервере':'Saved to server')
      await page.keyboard.press('Escape')
      assert.ok(await page.locator('#workspace-status-toggle').evaluate(el=>el===document.activeElement))
      await page.locator('#workspace-switch').click()
      await page.getByRole('menuitemradio',{name:'Other',exact:true}).click()
      await page.waitForFunction(()=>document.querySelector('#space-name').textContent==='Other')
      assert.equal(await state.getAttribute('data-delivery'),'','A local space cannot inherit the server receipt')
      await page.locator('#workspace-switch').click()
      await page.getByRole('menuitemradio',{name:'Shared',exact:true}).click()
    }
  }
}
