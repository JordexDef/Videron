import { selectLanguage } from './interface-settings.mjs';
// Exercise the real WebView2 bridge and the system Python 3 interpreter.
import assert from 'node:assert/strict'
import {mkdir,mkdtemp,realpath,rm,writeFile} from 'node:fs/promises'
import path from 'node:path'
import os from 'node:os'
import {buildDesktop,launchDesktop} from './windows-desktop.mjs'

if (process.platform !== 'win32') throw Error('Windows, WebView2 and Python 3 are required.')
const started = new Date().toISOString(), temp = await realpath(os.tmpdir())
const dir = await mkdtemp(path.join(temp,'videron-python-ui-'))
const result = {id:'editor.python-terminal',area:'editor',engine:'webview2',status:'fail'}
const profile = path.join(dir,'profile')
const source = 'import sys\nname = input("Name? ")\nif name == "verbose":\n    for i in range(2048):\n        print("x" * 1024)\nprint("Привет, " + name)\nprint("diagnostic", file=sys.stderr)\nsys.exit(7)'
const title = 'Greeting.py'
let app
try {
  const exe = await buildDesktop(dir)
  const errors = []
  app = await launchDesktop(exe,profile,errors)
  const page = app.page, button = name=>page.getByRole('button',{name,exact:true})
  await selectLanguage(page,'en')
  await page.locator('#map-add').click()
  await page.getByText('Python script',{exact:true}).click()
  await page.getByRole('textbox',{name:'Note title',exact:true}).fill(title)
  await page.locator('.cm-content').fill(source)
  await button('Back to map').click()
  const open = ()=>page.getByRole('treeitem',{name:title,exact:true}).click()
  await open()
  const panel = page.getByRole('region',{name:'Python terminal',exact:true})
  assert.equal(await panel.isVisible(),false)
  const run = button('Run Python')
  const output = panel.getByLabel('Script output')
  await run.click()
  await output.filter({hasText:'Name?'}).waitFor()
  const input = panel.getByRole('textbox',{name:'Input for the script'})
  await input.fill('Ира'); await input.press('Enter')
  await panel.getByText('Exit code: 7').waitFor()
  assert((await output.textContent()).includes('Привет, Ира'))
  const diagnostics = await output.locator('[data-stream=stderr]').allTextContents()
  assert.match(diagnostics.join(''),/diagnostic/)
  await run.click(); await output.filter({hasText:'Name?'}).waitFor()
  await button('Stop').click(); await panel.getByText('Stopped',{exact:true}).waitFor()
  await run.click(); await output.filter({hasText:'Name?'}).waitFor()
  await button('Back to map').click(); await open()
  assert.equal(await panel.isVisible(),false)
  await run.click(); await output.filter({hasText:'Name?'}).waitFor()
  await input.fill('verbose'); await input.press('Enter')
  await panel.getByText('Exit code: 7').waitFor()
  await panel.getByText('Showing the latest output',{exact:true}).waitFor()
  const tail=await output.textContent()
  assert(tail.includes('Привет, verbose'))
  assert(Buffer.byteLength(tail,'utf8') <= 1048576)
  assert.deepEqual(errors,[])
  result.status='pass'
} catch (error) {
  result.reason=error.stack
  process.exitCode=1
} finally {
  await app?.stop()
  if (process.argv[2]) {
    await mkdir(path.dirname(path.resolve(process.argv[2])),{recursive:true})
    await writeFile(process.argv[2],JSON.stringify({started,catalog:[],results:[result]},null,2))
  }
  console.log(result.status,result.reason || result.id)
  if (path.dirname(dir)===temp && path.basename(dir).startsWith('videron-python-ui-'))
    await rm(dir,{recursive:true,force:true,maxRetries:5,retryDelay:200})
}
