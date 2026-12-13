import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict'

export const vaultIdleCases={
  async 'workspace.auto-lock'({page,seed}){
    const note={id:'timed',title:'Private review',body:[{type:'paragraph',runs:[{text:'Draft'}]}],
      plain:'Draft',tags:[],links:[],x:0,y:0}
    let plain=JSON.stringify(note),lockCount=0
    await seed({notes:[{...note,title:'',body:[],plain:'',sealed:'opaque'}],areas:[]})
    await page.exposeFunction('qaIdleRead',()=>plain)
    await page.exposeFunction('qaIdleWrite',value=>{plain=value;return 'opaque'})
    await page.exposeFunction('qaIdleLocked',()=>{lockCount++})
    await page.addInitScript(()=>{
      const store='videron.library.v1',remembered=new Map()
      window.runtime={EventsOn(){}}
      window.go={main:{App:{
        Load:()=>localStorage.getItem(store),Save:raw=>localStorage.setItem(store,raw),
        IsProjectProtected:()=>false,TakeResumeNote:()=>'',EnableCloseGuard(){},ConsumeSessionLock:()=>false,
        async UnlockNoteFor(space,id,sealed,password,minutes){
          if(password!=='fixture-passphrase')throw Error('VD_PASSWORD')
          const expiresAt=minutes>0?Date.now()+minutes*60000:0
          if(minutes!==0)remembered.set(id,expiresAt)
          return {plain:await window.qaIdleRead(),remembered:minutes!==0,expiresAt}
        },
        async ResumeNote(space,id){
          const deadline=remembered.get(id)
          if(deadline===undefined || (deadline && Date.now()>=deadline))throw Error('VD_LOCKED')
          return {plain:await window.qaIdleRead(),remembered:true,expiresAt:deadline}
        },
        CloseNoteEditor(){},LockNote:id=>remembered.delete(id),ForgetRememberedNotes:()=>remembered.clear(),
        SealNote:(_,raw)=>window.qaIdleWrite(raw),LockSession:()=>window.qaIdleLocked()
      }}}
    })
    await page.clock.install()
    await page.reload()
    const settings=page.locator('#settings'),select=page.locator('#auto-lock-delay')
    const pane=page.locator('dialog.vault-dialog'),duration=pane.getByRole('combobox')
    const editor=page.locator('.vd-editor:not(.ve-embedded-editor)').first()
    const text=editor.locator('.ve-content .ve-text').first()
    const tree=page.locator('.tree-note-link[data-note-id="timed"]')
    async function closeDialog(){await page.keyboard.press('Escape');await pane.waitFor({state:'detached'})}
    async function unlock(value){
      await duration.selectOption(value)
      assert.ok(await duration.evaluate(node=>document.getElementById(node.getAttribute('aria-describedby'))?.textContent.trim()),
        'The current interval has a readable description')
      await pane.locator('input[type=password]').fill('fixture-passphrase')
      await pane.locator('button[type=submit]').click()
      await text.waitFor()
    }
    for (const [mode,language] of [['light','en'],['dark','ru']]){
      await page.emulateMedia({colorScheme:mode})
      await selectLanguage(page,language)
      await settings.click()
      assert.equal(await select.inputValue(),'0')
      await select.selectOption('custom')
      const number=pane.getByRole('spinbutton')
      await number.fill('0');await number.press('Enter')
      await pane.getByRole('alert').filter({hasText:language==='en'?'positive':'больше нуля'}).waitFor()
      await number.fill('7');await number.press('Enter')
      await page.waitForFunction(()=>document.querySelector('#auto-lock-delay')?.value==='7')
      assert.ok(await number.isHidden())
      await closeDialog();await settings.click()
      assert.equal(await select.inputValue(),'7')
      await select.selectOption('1');await closeDialog()
      await tree.click();await unlock('-1')
      const count=lockCount
      await text.fill('Edits saved at idle lock '+mode)
      await page.clock.fastForward(40000)
      await text.press('End')
      await page.clock.fastForward(35000)
      assert.ok(await text.isVisible(),'Typing extends the inactivity deadline')
      await page.clock.fastForward(32000)
      await editor.waitFor({state:'detached'});await settings.waitFor()
      assert.equal(lockCount,count+1)
      assert.equal(JSON.parse(plain).plain,'Edits saved at idle lock '+mode)
      await settings.click();await select.selectOption('0');await closeDialog()
      await tree.click()
      assert.equal(await duration.inputValue(),'-1')
      await duration.selectOption('15')
      await pane.locator('input[type=password]').fill('incorrect')
      await pane.locator('button[type=submit]').click()
      await pane.locator('[aria-invalid=true]').waitFor()
      await closeDialog()
      await tree.click()
      assert.equal(await duration.inputValue(),'-1','An unsuccessful unlock must not save a new default')
      await unlock('5')
      await editor.locator('.ve-head button').first().click();await tree.click()
      await text.waitFor()
      assert.ok(await pane.isHidden(),'The note can reopen during its access interval')
      await page.clock.fastForward(270000)
      await text.fill('Edits saved at note expiry '+mode)
      await page.clock.fastForward(35000)
      await editor.waitFor({state:'detached'})
      assert.equal(lockCount,count+1,'A note deadline should not lock the entire library')
      assert.equal(JSON.parse(plain).plain,'Edits saved at note expiry '+mode)
      await tree.click()
      assert.equal(await duration.inputValue(),'5')
      await closeDialog()
    }
  }
}
