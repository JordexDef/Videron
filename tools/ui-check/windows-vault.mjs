import { selectLanguage } from './interface-settings.mjs';
// Isolated Windows profile. Only the folder picker is substituted with test directories.
import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {mkdir,mkdtemp,readdir,readFile,realpath,rm,writeFile} from 'node:fs/promises'
import os from 'node:os'
import path from 'node:path'
import {buildDesktop,launchDesktop} from './windows-desktop.mjs'

if(process.platform!=='win32')throw Error('Windows and WebView2 are required.')
const started=new Date().toISOString(),report=process.argv[2]
const result={area:'workspace',id:'workspace.desktop-protection',engine:'webview2',status:'fail'}
const temp=await realpath(os.tmpdir()),dir=await mkdtemp(path.join(temp,'videron-vault-ux-'))
const original=path.join(dir,'source'),copy=path.join(dir,'copy')
const libraryPass=randomUUID(),folderPass=randomUUID(),notePass=randomUUID()
const title='Private heading '+randomUUID(),lastEdit='Latest edit '+randomUUID(),marker='Folder text '+randomUUID()
const errors=[]
const btn=(parent,name)=>parent.getByRole('button',{name,exact:true})
let instance,page
async function openProtection(){
  await page.locator('#workspace-switch').click()
  await page.getByRole('menuitem',{name:'Space protection…',exact:true}).click()
}
async function selectFolder(folder){
  await page.evaluate(value=>{window.go.main.App.PickFolder=async()=>value},folder)
  await btn(page,'Choose a folder…').click()
  await page.getByText(folder,{exact:true}).waitFor()
}
async function enterPassword(dialog,password){
  await dialog.locator('[data-vault-secret]').first().waitFor()
  for(const field of await dialog.locator('[data-vault-secret]').all())await field.fill(password)
  await dialog.locator('button[type=submit]').click()
}
async function verifyEncryptedTree(folder){
  for(const file of await readdir(folder,{withFileTypes:true})){
    const full=path.join(folder,file.name)
    if(file.isDirectory())await verifyEncryptedTree(full)
    else {
      const contents=await readFile(full)
      for(const value of [marker,folderPass])assert.ok(!contents.includes(Buffer.from(value)),'Readable test marker in the encrypted copy')
    }
  }
}
try {
  const exe=await buildDesktop(dir)
  instance=await launchDesktop(exe,dir,errors);page=instance.page
  await selectLanguage(page,'en')
  const dialog=page.locator('dialog.vault-dialog')
  await btn(page,'New note').click()
  await page.locator('.ve-title').fill(title)
  const text=page.locator('.ve-content .ve-text').first()
  await text.fill('First draft')
  await btn(page,'Set password').click()
  await enterPassword(dialog,notePass)
  const protection=btn(page,'Unlocked · note protection')
  await protection.waitFor()
  await text.fill(lastEdit)
  await protection.click()
  await page.getByRole('menuitem',{name:'Lock note now',exact:true}).click()
  const lockedNote=page.getByRole('treeitem',{name:'Encrypted note',exact:true})
  await lockedNote.waitFor()
  const catalog=path.join(dir,'roaming','Videron','workspace.json')
  let saved=await readFile(catalog,'utf8')
  assert.ok(JSON.parse(saved).spaces.personal.notes.some(note=>note.sealed))
  for(const value of [title,lastEdit,notePass])assert.ok(!saved.includes(value),'Readable private note in personal library')
  await openProtection()
  await btn(dialog,'Set library password').click()
  await enterPassword(dialog,libraryPass)
  await btn(dialog,'Lock now').click()
  const startup=page.locator('.vault-startup')
  await startup.waitFor()
  await enterPassword(startup,'incorrect-test-value')
  await startup.locator('[aria-invalid=true]').waitFor()
  await enterPassword(startup,libraryPass)
  await lockedNote.click()
  await enterPassword(dialog,notePass)
  await text.waitFor()
  assert.equal(await text.innerText(),lastEdit)
  await btn(page,'Back to map').click()
  saved=await readFile(catalog,'utf8')
  assert.ok(!saved.includes('"spaces"'))
  for(const value of [title,lastEdit,notePass,libraryPass])assert.ok(!saved.includes(value))
  console.log('PASS: independent note and library passwords, wrong-password recovery, saved edit after lock')

  await mkdir(original);await mkdir(copy)
  await page.locator('#workspace-switch').click()
  await page.getByRole('menuitem',{name:'Create space…',exact:true}).click()
  const form=page.locator('.space-dialog')
  await form.locator('input[name=space-name]').fill('Source space')
  await selectFolder(original)
  await form.getByRole('checkbox').uncheck()
  await btn(form,'Create').click()
  await form.waitFor({state:'detached'})
  await btn(page,'New note').click()
  await page.locator('.ve-title').fill('Folder record')
  await text.fill(marker)
  await btn(page,'Back to map').click()
  await openProtection()
  await btn(dialog,'Create encrypted copy…').click()
  await form.locator('input[name=space-name]').fill('Protected copy')
  await selectFolder(copy)
  for(const input of await form.locator('[data-vault-secret]').all())await input.fill(folderPass)
  await btn(form,'Create copy').click()
  await form.waitFor({state:'detached'})
  assert.equal(await page.locator('#space-name').textContent(),'Protected copy')
  assert.ok((await readFile(path.join(original,'Videron.space'),'utf8')).includes(marker))
  await page.getByRole('treeitem',{name:'Folder record',exact:true}).click()
  assert.equal(await text.innerText(),marker)
  await text.fill(marker+' updated')
  await btn(page,'Back to map').click()
  await page.locator('.ve-title').waitFor({state:'hidden'})
  assert.ok(!(await readFile(path.join(original,'Videron.space'),'utf8')).includes(marker+' updated'))
  await instance.stop();instance=null
  await readdir(path.join(copy,'.videron-sync'))
  await verifyEncryptedTree(copy)
  instance=await launchDesktop(exe,dir,errors);page=instance.page
  await enterPassword(page.locator('.vault-startup'),libraryPass)
  const unlock=page.getByRole('dialog',{name:'Unlock space',exact:true})
  await enterPassword(unlock,folderPass)
  await page.getByRole('treeitem',{name:'Folder record',exact:true}).click()
  assert.equal(await page.locator('.ve-content .ve-text').first().innerText(),marker+' updated')
  await btn(page,'Back to map').click()
  await page.locator('#workspace-switch').click()
  await page.getByRole('menuitemradio',{name:'Source space',exact:true}).click()
  await page.waitForFunction(()=>document.querySelector('#space-name')?.textContent==='Source space')
  await openProtection()
  await btn(page,'Encrypt space…').click()
  await enterPassword(page.locator('.vault-dialog'),folderPass)
  await page.locator('.vault-dialog').waitFor({state:'detached'})
  await page.locator('#space-protection-label').waitFor()
  await verifyEncryptedTree(original)
  await page.locator('#workspace-switch').click()
  await page.getByRole('menuitemradio',{name:'Personal',exact:true}).click()
  await page.waitForFunction(()=>document.querySelector('#space-name')?.textContent==='Personal')
  await openProtection()
  await btn(page,'Encrypt space…').click()
  await enterPassword(page.locator('.vault-dialog'),folderPass)
  await page.locator('.vault-dialog').waitFor({state:'detached'})
  await instance.stop();instance=null
  const locations=path.join(dir,'roaming','Videron','spaces')
  const managed=(await readdir(locations)).filter(name=>name.startsWith('local-'))
  assert.equal(managed.length,1)
  await verifyEncryptedTree(path.join(locations,managed[0]))
  instance=await launchDesktop(exe,dir,errors);page=instance.page
  await enterPassword(page.locator('.vault-startup'),libraryPass)
  await enterPassword(page.getByRole('dialog',{name:'Unlock space',exact:true}),folderPass)
  await page.getByRole('treeitem',{name:'Encrypted note',exact:true}).click()
  await enterPassword(page.locator('.vault-dialog'),notePass)
  assert.equal(await page.locator('.ve-content .ve-text').first().innerText(),lastEdit)
  console.log('PASS: existing folder and Personal space encrypted in place, independent note password survived restart')
  assert.deepEqual(errors,[])
  result.status='pass'
  console.log('PASS: original retained, new folder and history encrypted from creation, content recovered after desktop restart')
} catch(error) {
  result.reason=String(error.stack||error).replaceAll(dir,'[test profile]')
  console.error(result.reason)
  process.exitCode=1
} finally {
  await instance?.stop()
  const resolved=await realpath(dir)
  assert.equal(path.dirname(resolved),temp)
  assert.ok(path.basename(resolved).startsWith('videron-vault-ux-'))
  await rm(resolved,{recursive:true,force:true,maxRetries:25,retryDelay:300})
}
if(report){
  await mkdir(path.dirname(path.resolve(report)),{recursive:true})
  await writeFile(report,JSON.stringify({started,catalog:[],results:[result]},null,2)+'\n')
}
