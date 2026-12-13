import assert from 'node:assert/strict'

export const touchIDCases = {
  async 'workspace.touch-id-unlock'({page}) {
    const folder = '/fixture/private-folder', password = 'fixture-password-only'
    const note = {id:'private',title:'Private note',plain:'Private body',x:0,y:0,tags:[],links:[],
      body:[{type:'paragraph',runs:[{text:'Private body'}]}]}
    const sealed = {...note,title:'',plain:'',body:[],sealed:'fixture-note-envelope'}
    const desk = {name:'Desk',notes:[sealed],areas:[]}, field = {name:'Field',notes:[],areas:[]}
    let catalog = {version:3,active:'desk',spaces:{desk,field:{name:'Field',folder,encrypted:true}}}
    const identity = (scope,space='',target='') => [scope,space,target].join('|')
    const enrolled = new Set(), savedKeys = new Set(), successfulPasswords = new Set()
    let libraryLocked = true, noteAuthCancelled = false, touchIDSupported = true, enrollmentFailed = false, staleKey = false
    let savedKeySupported = true, savedKeyLocked = false
    const checkedPassword = (id,typed) => {
      if (typed !== password) throw new Error('VD_PASSWORD')
      successfulPasswords.add(id)
    }
    const biometric = id => assert.ok(enrolled.has(id), 'Touch ID used before enrollment')
    const savedKey = id => assert.ok(savedKeys.has(id), 'Saved key used before enrollment')
    const bridge = {
      Load() {
        if (libraryLocked) throw new Error('VD_LOCKED')
        return JSON.stringify(catalog)
      },
      Save: raw => {catalog = JSON.parse(raw)},
      IsProjectProtected: () => true,
      TakeResumeNote: () => '',
      UnlockProject(typed) {
        checkedPassword(identity('project'),typed)
        libraryLocked = false
        return JSON.stringify(catalog)
      },
      UnlockProjectWithTouchID() {
        biometric(identity('project'))
        libraryLocked = false
        return JSON.stringify(catalog)
      },
      UnlockProjectWithSavedKey() {
        savedKey(identity('project'))
        libraryLocked = false
        return JSON.stringify(catalog)
      },
      InspectSpaceFolder: path => ({folder:path,exists:path===folder,encrypted:true}),
      OpenFolderSpace(path,typed) {
        checkedPassword(identity('folder','',path),typed)
        return JSON.stringify(field)
      },
      OpenFolderSpaceWithTouchID(path) {
        biometric(identity('folder','',path))
        return JSON.stringify(field)
      },
      OpenFolderSpaceWithSavedKey(path) {
        savedKey(identity('folder','',path))
        return JSON.stringify(field)
      },
      CloseFolderSpace() {},
      UnlockNoteFor(space,id,source,typed,minutes) {
        assert.equal(source,sealed.sealed)
        checkedPassword(identity('note',space,id),typed)
        return {plain:JSON.stringify(note),remembered:minutes===-1}
      },
      UnlockNoteForWithTouchID(space,id,source,minutes) {
        assert.equal(source,sealed.sealed)
        assert.equal(minutes,15)
        biometric(identity('note',space,id))
        if (noteAuthCancelled) throw new Error('VD_TOUCH_ID_CANCELLED')
        return {plain:JSON.stringify(note)}
      },
      UnlockNoteForWithSavedKey(space,id,source,minutes) {
        assert.equal(source,sealed.sealed)
        const key=identity('note',space,id)
        savedKey(key)
        assert.equal(minutes,5)
        if (savedKeyLocked) throw new Error('VD_SAVED_UNLOCK_UNAVAILABLE')
        if (staleKey) {
          savedKeys.delete(key)
          throw new Error('VD_PASSWORD')
        }
        return {plain:JSON.stringify(note)}
      },
      ResumeNote() {throw new Error('VD_LOCKED')},
      CloseNoteEditor() {},
      LockNote() {},
      TouchIDStatus(scope,space,id) {
        return {available:touchIDSupported,enrolled:enrolled.has(identity(scope,space,id))}
      },
      EnrollTouchID(scope,space,id,typed) {
        const key=identity(scope,space,id)
        assert.equal(typed,password)
        assert.ok(successfulPasswords.has(key),'Enrollment must follow password verification')
        if (enrollmentFailed) throw new Error('VD_TOUCH_ID_FAILED')
        enrolled.add(key)
      },
      ForgetTouchID(scope,space,id) {enrolled.delete(identity(scope,space,id))},
      SavedUnlockStatus(scope,space,id) {
        return {available:savedKeySupported,enrolled:savedKeys.has(identity(scope,space,id))}
      },
      EnrollSavedUnlock(scope,space,id,typed) {
        const key=identity(scope,space,id)
        assert.equal(typed,password)
        assert.ok(successfulPasswords.has(key),'Saved key enrollment must follow password verification')
        savedKeys.add(key)
      },
      ForgetSavedUnlock(scope,space,id) {savedKeys.delete(identity(scope,space,id))}
    }
    await page.exposeFunction('testTouchID',(method,args)=>bridge[method](...args))
    await page.addInitScript(methods=>{
      window.go={main:{App:Object.fromEntries(methods.map(method=>[method,(...args)=>window.testTouchID(method,args)]))}}
    },Object.keys(bridge))
    const dialog=page.locator('dialog.vault-dialog')
    const unlock=dialog.locator('button[type=submit]')
    const fieldInput=dialog.getByLabel('Password',{exact:true})
    const option=dialog.getByRole('checkbox',{name:'Use Touch ID on this Mac'})
    const touch=dialog.getByRole('button',{name:'Unlock with Touch ID',exact:true})
    const erase=dialog.getByRole('button',{name:'Turn off Touch ID on this Mac',exact:true})
    const saveKey=dialog.getByRole('checkbox',{name:'Remember access on this Mac',exact:true})
    const useSaved=dialog.getByRole('button',{name:'Open with saved key',exact:true})
    const forgetSaved=dialog.getByRole('button',{name:'Forget saved key',exact:true})
    const editor=page.locator('.vd-editor:not(.ve-embedded-editor)')
    const openPrivate=()=>page.locator('.tree-note-link[data-note-id="private"]').click()
    async function checkPassword({enable=false,save=false}={}){
      await fieldInput.fill(password)
      if (enable) await option.check()
      if (save) await saveKey.check()
      await unlock.click()
      await dialog.waitFor({state:'detached'})
    }
    async function switchTo(name){
      await page.locator('#workspace-switch').click()
      await page.getByRole('menuitemradio',{name,exact:true}).click()
    }
    await page.reload()
    await option.waitFor()
    assert.equal(await option.isChecked(),false)
    assert.equal(await saveKey.isChecked(),false)
    await dialog.getByText('Anyone with access to your unlocked macOS account can open this content.',{exact:true}).waitFor()
    assert.equal(await touch.count(),0)
    assert.equal(await useSaved.count(),0)
    await checkPassword({enable:true,save:true})
    libraryLocked = true
    await page.reload()
    await touch.click()
    await dialog.waitFor({state:'detached'})
    assert.ok(enrolled.has(identity('project')))
    libraryLocked = true
    await page.reload()
    await useSaved.waitFor()
    assert.equal(await fieldInput.inputValue(),'')
    await useSaved.click()
    await dialog.waitFor({state:'detached'})

    await openPrivate()
    await option.waitFor()
    assert.equal(await option.isChecked(),false)
    await checkPassword({enable:true})
    await editor.getByRole('button',{name:'Back to map',exact:true}).click()
    await openPrivate()
    await dialog.locator('select').selectOption('15')
    noteAuthCancelled = true
    await touch.click()
    await dialog.getByRole('alert').getByText(/Use Touch ID again/).waitFor()
    assert.equal(await fieldInput.evaluate(input=>document.activeElement===input),true)
    noteAuthCancelled = false
    await touch.click()
    await editor.waitFor()
    assert.match(await editor.locator('.ve-content').innerText(),/Private body/)
    await editor.getByRole('button',{name:'Back to map',exact:true}).click()
    await openPrivate()
    await checkPassword({save:true})
    await editor.getByRole('button',{name:'Back to map',exact:true}).click()
    await openPrivate()
    await dialog.locator('select').selectOption('5')
    assert.equal(await fieldInput.inputValue(),'')
    await useSaved.click()
    await editor.waitFor()
    await editor.getByRole('button',{name:'Back to map',exact:true}).click()
    await openPrivate()
    staleKey = true
    await useSaved.click()
    await dialog.getByRole('alert').getByText(/Could not unlock with the saved key/).waitFor()
    assert.equal(await useSaved.count(),0)
    await touch.waitFor()
    assert.equal(await saveKey.isChecked(),false)
    staleKey = false
    await checkPassword({save:true})
    await editor.getByRole('button',{name:'Back to map',exact:true}).click()
    await openPrivate()
    savedKeyLocked = true
    await useSaved.click()
    await dialog.getByRole('alert').getByText(/Could not unlock with the saved key/).waitFor()
    assert.equal(await useSaved.count(),0)
    await forgetSaved.waitFor()
    await dialog.getByRole('button',{name:'Cancel',exact:true}).click()
    await dialog.waitFor({state:'detached'})
    savedKeySupported = false
    await openPrivate()
    await forgetSaved.click()
    await forgetSaved.waitFor({state:'hidden'})
    assert.equal(await saveKey.count(),0)
    assert.equal(await useSaved.count(),0)
    await touch.waitFor()
    await erase.click()
    await option.waitFor()
    assert.equal(await touch.count(),0)
    assert.equal(await option.isChecked(),false)
    await checkPassword()
    await editor.getByRole('button',{name:'Back to map',exact:true}).click()
    savedKeySupported = true

    await page.emulateMedia({colorScheme:'dark'})
    await switchTo('Field')
    await checkPassword({enable:true,save:true})
    await page.locator('#space-name').filter({hasText:'Field'}).waitFor()
    await switchTo('Desk')
    await page.locator('#space-name').filter({hasText:'Desk'}).waitFor()
    await switchTo('Field')
    await useSaved.click()
    await dialog.waitFor({state:'detached'})
    assert.ok(enrolled.has(identity('folder','',folder)))
    assert.ok(savedKeys.has(identity('folder','',folder)))
    assert.ok(!enrolled.has(identity('note','desk','private')))

    await switchTo('Desk')
    await page.locator('#space-name').filter({hasText:'Desk'}).waitFor()
    touchIDSupported = savedKeySupported = false
    await openPrivate()
    await fieldInput.waitFor()
    assert.equal(await option.count(),0)
    assert.equal(await touch.count(),0)
    assert.equal(await saveKey.count(),0)
    assert.equal(await useSaved.count(),0)
    await checkPassword()
    await editor.getByRole('button',{name:'Back to map',exact:true}).click()
    touchIDSupported = enrollmentFailed = true
    await openPrivate()
    await checkPassword({enable:true})
    await editor.waitFor()
    await page.locator('#toast').getByText(/Could not turn on Touch ID/).waitFor()
    assert.ok(!enrolled.has(identity('note','desk','private')))

    // Completing a pending opt-out after a lock must close the prompt as
    // cancelled. No password was submitted and no key was used to open it.
    const interrupted=await page.evaluate(async()=>{
      const {openVaultPassword,interruptVaultDialogs}=await import('./vault-ui.js')
      let finish
      const pending=new Promise(resolve=>{finish=resolve})
      const result=openVaultPassword({mode:'unlock',scope:'note',savedUnlock:{
        status:async()=>({available:true,enrolled:true}),
        forget:()=>pending
      }})
      await Promise.resolve()
      document.querySelector('.vault-access-forget:not([hidden])').click()
      const locking=interruptVaultDialogs()
      finish()
      await locking
      return result
    })
    assert.equal(interrupted,false)
  }
}
