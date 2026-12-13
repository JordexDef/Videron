import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict'

export const noteProtectionCases={
  async 'workspace.note-protection'({page}){
    const records=['text','quick','canvas','data'].map((type,i)=>({
      id:'private-'+type,type,title:'Review '+type,body:[{type:'paragraph',runs:[{text:'Private draft '+i}]}],
      plain:'Private draft '+i,links:[],tags:[],x:i*150,y:0,
      ...(type==='data'?{dataText:'data',dataLanguage:'text'}:{}),
      ...(type==='canvas'?{board:{version:1,elements:[]}}:{})
    }))
    let catalog={version:3,active:'personal',spaces:{personal:{name:'Library',notes:records,areas:[]}}}
    const keys=new Map(),envelopes=new Map(), remembered=new Set(),locked=[]
    function seal(id,raw){
      assert.ok(keys.has(id));const token='envelope-'+envelopes.size
      envelopes.set(token,raw);return token
    }
    const bridge={
      Load:()=>JSON.stringify(catalog), Save:raw=>{catalog=JSON.parse(raw)},
      IsProjectProtected:()=>false,TakeResumeNote:()=>'',
      ProtectNote(id,raw,password){keys.set(id,password);return seal(id,raw)},
      SealNote:seal,
      UnlockNoteFor(space,id,sealed,password,minutes){
        if(password!=='sample-password')throw Error('VD_PASSWORD')
        keys.set(id,password);if(minutes===-1)remembered.add(id)
        return {plain:envelopes.get(sealed),remembered:minutes===-1}
      },
      ResumeNote(space,id,sealed){
        if(!remembered.has(id))throw Error('VD_LOCKED')
        return {plain:envelopes.get(sealed),remembered:true}
      },
      CloseNoteEditor(){},LockNote(id){locked.push(id);keys.delete(id);remembered.delete(id)},
      UnlockNote:(id,sealed,password)=>{assert.equal(password,'sample-password');return envelopes.get(sealed)}
    }
    await page.exposeFunction('notePrivacyBridge',(method,args)=>bridge[method](...args))
    await page.addInitScript(methods=>{
      window.go={main:{App:Object.fromEntries(methods.map(m=>[m,(...args)=>window.notePrivacyBridge(m,args)]))}}
    },Object.keys(bridge))
    await page.reload()
    const editor=page.locator('.vd-editor:not(.ve-embedded-editor)'),footer=page.locator('dialog.vault-dialog')
    async function configure(ru){
      await page.setViewportSize({width:1060,height:750})
      await selectLanguage(page,ru?'ru':'en')
      await page.emulateMedia({colorScheme:ru?'dark':'light'})
      await page.waitForFunction(t=>document.documentElement.dataset.theme===t,ru?'dark':'light')
    }
    async function noteMenu(id,name){
      const item=page.locator('.tree-note-link[data-note-id="'+id+'"]')
      await item.click({button:'right'})
      await page.getByRole('menuitem',{name,exact:true}).click()
    }
    for (const [i,type] of ['text','quick','canvas','data'].entries()){
      const ru=i%2===1,id='private-'+type
      await configure(ru)
      const setPassword=editor.getByRole('button',{name:ru?'Задать пароль':'Set password',exact:true})
      const privacy=editor.getByRole('button',{name:ru?'Разблокирована · защита заметки':'Unlocked · note protection',exact:true})
      const lock=ru?'Заблокировать заметку':'Lock note now'
      const back=editor.getByRole('button',{name:ru?'К карте':'Back to map',exact:true})
      if(i===0)await noteMenu(id,'Set note password…')
      else{
        await page.locator('.tree-note-link[data-note-id="'+id+'"]').click()
        await setPassword.waitFor();assert.match(await setPassword.innerText(),ru?/пароль/:/password/)
        await setPassword.click()
      }
      await footer.locator('input[name="new-password"]').fill('sample-password')
      await footer.locator('input[name="confirm-password"]').fill('sample-password')
      await footer.locator('button[type="submit"]').click()
      await privacy.waitFor()
      assert.ok(catalog.spaces.personal.notes.find(n=>n.id===id).sealed)
      await back.click()
      assert.ok(!await page.locator('.tree-note-link[data-note-id="'+id+'"]').innerText().then(s=>s.includes('Review')))
      await noteMenu(id,ru?'Разблокировать заметку…':'Unlock note…')
      await footer.locator('select').selectOption('-1')
      await footer.locator('input[name="password"]').fill('sample-password')
      await footer.locator('button[type="submit"]').click()
      await privacy.waitFor()
      await back.click()
      if(type==='text'){
        await page.locator('[data-page=list]').click()
        const row=page.locator('.note-row[data-note-id="'+id+'"]')
        await row.getByText('Unlocked',{exact:true}).waitFor()
        assert.ok(!await row.innerText().then(s=>s.includes('Private draft')))
        await row.click({button:'right'})
        await page.getByRole('menuitem',{name:lock,exact:true}).click()
        await row.getByText('Note password required',{exact:true}).waitFor()
        assert.ok(!await row.innerText().then(s=>s.includes('Review text')))
        await page.locator('#workspace-view-map').click()
        await noteMenu(id,'Unlock note…')
        await footer.locator('select').selectOption('-1')
        await footer.locator('input[name="password"]').fill('sample-password')
        await footer.locator('button[type="submit"]').click();await privacy.waitFor();await back.click()
      }
      await page.locator('.tree-note-link[data-note-id="'+id+'"]').click()
      await privacy.waitFor()
      if(type==='text'){
        const field=editor.locator('.ve-content .ve-text').first()
        await field.fill('Edited before locking')
      }
      if(ru)await page.setViewportSize({width:360,height:720})
      const bounds=await privacy.boundingBox()
      assert.ok(bounds && bounds.x>=0 && bounds.x+bounds.width<=(ru?360:1060),'The password control must fit the note header')
      await privacy.click()
      await page.getByRole('menuitem',{name:lock,exact:true}).click()
      await editor.waitFor({state:'hidden'})
      if(ru)await page.setViewportSize({width:1060,height:750})
      assert.ok(locked.includes(id));assert.equal(remembered.has(id),false)
      assert.ok(!await page.locator('.tree-note-link[data-note-id="'+id+'"]').innerText().then(s=>s.includes('Review')))
      await page.locator('.tree-note-link[data-note-id="'+id+'"]').click()
      await footer.locator('input[name="password"]').fill('sample-password')
      await footer.locator('button[type="submit"]').click()
      await privacy.waitFor()
      if(type==='text')assert.equal(await editor.locator('.ve-content .ve-text').first().innerText(),'Edited before locking')
      await privacy.click()
      await page.getByRole('menuitem',{name:ru?'Снять пароль заметки…':'Remove note password…',exact:true}).click()
      await footer.locator('input[name="current-password"]').fill('sample-password')
      await footer.locator('button[type="submit"]').click()
      await setPassword.waitFor();await back.click()
      assert.equal(catalog.spaces.personal.notes.find(n=>n.id===id).sealed,undefined)
    }
  }
}
