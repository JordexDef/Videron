import assert from 'node:assert/strict'

export const privateConflictCases = {
  async 'workspace.private-version-preview'({page}) {
    const secret='qa-private-password-cell', privateTitle='Internal supplier quote'
    const preview=side=>({
      id:'quote',title:privateTitle,links:[],tags:[],body:[
        {type:'paragraph',runs:[{text:'Delivery on '+(side==='local'?'Monday':'Friday')+'.'}]},
        {type:'credentials',entries:[{resource:'QA only',login:'qa-private-login',password:secret+side}]}
      ]
    })
    let reads=0
    await page.exposeFunction('qaConflictPreview',(id,side,password)=>{
      assert.equal(id,'quote')
      if(password!=='qa-preview')throw Error('VD_PASSWORD')
      reads++
      return JSON.stringify(preview(side))
    })
    async function openConflict(){
      await page.evaluate(async()=>{
        const {openWorkspaceConflicts}=await import('./workspace-conflicts.js')
        const sealed=side=>({id:'quote',title:'',body:[],plain:'',tags:[],links:[],sealed:side})
        void openWorkspaceConflicts({spaceName:'Suppliers',conflicts:[{kind:'note',key:'note:quote',id:'quote',local:sealed('local'),remote:sealed('remote')}],previewSealed:window.qaConflictPreview})
      })
    }
    const dialog=page.locator('dialog.workspace-conflicts')
    for(const mode of ['light','dark']){
      await page.emulateMedia({colorScheme:mode})
      await openConflict()
      assert.equal(await dialog.getByText(privateTitle,{exact:true}).count(),0)
      const local=dialog.getByRole('region',{name:'This computer',exact:true})
      const remote=dialog.getByRole('region',{name:'From the shared space',exact:true})
      for(const side of [local,remote]){
        await side.getByRole('button',{name:'Show contents'}).click()
        const prompt=page.locator('dialog.vault-dialog')
        const password=prompt.getByLabel('Password',{exact:true})
        await password.fill('qa-preview');await password.press('Enter')
        await side.getByRole('heading',{name:privateTitle}).waitFor()
        if(side===local)assert.equal(await remote.getByRole('heading',{name:privateTitle}).count(),0)
      }
      assert.match(await local.locator('mark').allTextContents().then(m=>m.join(' ')),/Mon/i)
      assert.match(await remote.locator('mark').allTextContents().then(m=>m.join(' ')),/Fri/i)
      assert.ok(!(await dialog.innerText()).includes(secret))
      assert.ok(!(await dialog.innerText()).includes('qa-private-login'))
      await page.keyboard.press('Escape')
      await dialog.waitFor({state:'detached'})
      assert.equal(await page.getByText(privateTitle,{exact:true}).count(),0)
    }
    assert.equal(reads,4)
    await page.evaluate(async({secret,privateTitle})=>{
      const {openWorkspaceConflicts}=await import('./workspace-conflicts.js')
      const list=[{id:'quote',sealed:'qa-sealed-envelope',title:privateTitle},
        {id:'old',title:'Office logins',body:[{type:'credentials',entries:[{password:secret}]}]}]
      void openWorkspaceConflicts({spaceName:'Suppliers',conflicts:[
        {kind:'setting',id:'notes',key:'setting:notes',local:list,remote:[]}
      ]})
    },{secret,privateTitle})
    await dialog.getByText('Office logins').waitFor()
    const contents=await dialog.innerText()
    for(const hidden of [privateTitle,secret,'qa-sealed-envelope'])assert.ok(!contents.includes(hidden))
    await page.keyboard.press('Escape')
  }
}
