import assert from 'node:assert/strict'
import {readFile} from 'node:fs/promises'

export async function folderFileBatch({page,primary}) {
  const btn = (parent,name)=>parent.getByRole('button',{name,exact:true})
  const item = name=>page.getByRole('menuitem',{name,exact:true})
  const key = 'videron.library.v1'
  const source = 'print("Привет, мир 🌍")\n'
  const csv = 'id,name\r\n1,Ира\r\n'
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=','base64')
  const bytes = Buffer.from([0,31,255,1,128,0,9])
  const files = [
    {name:'Привет.py',mimeType:'text/plain',buffer:Buffer.from(source)},
    {name:'Guide.md',mimeType:'text/markdown',buffer:Buffer.from('# Guide\n\nSee [[Next]].\n\n![Photo](photo.png)')},
    {name:'Next.md',mimeType:'text/markdown',buffer:Buffer.from('Next step')},
    {name:'photo.png',mimeType:'image/png',buffer:png},
    {name:'rows.csv',mimeType:'text/csv',buffer:Buffer.from(csv)},
    {name:'sample.bin',mimeType:'application/octet-stream',buffer:bytes}
  ]
  await page.locator('#map-add').click(); await item('Folder…').click()
  await page.getByRole('textbox',{name:'Name',exact:true}).fill('Mixed files')
  await btn(page.getByRole('dialog'),'Create folder').click()
  const folder=page.getByRole('region',{name:'Mixed files',exact:true})
  await btn(folder,'Add to folder').click()
  const chooser=page.waitForEvent('filechooser')
  await item('Add files…').click()
  await (await chooser).setFiles(files)
  await btn(folder,'Привет.py').waitFor()
  assert.equal(await folder.locator('.map-folder-card').count(),files.length)
  const folderId=await folder.getAttribute('data-folder-target')
  await page.waitForFunction(([k,id])=>JSON.parse(localStorage.getItem(k)).spaces.personal.notes.some(n=>n.areaId===id),[key,folderId])
  const batch=await page.evaluate(([k,id])=>JSON.parse(localStorage.getItem(k)).spaces.personal.notes.filter(n=>n.areaId===id),[key,folderId])
  const named=Object.fromEntries(batch.map(n=>[n.title,n]))
  assert.equal(batch.length,files.length)
  assert.equal(named['Привет.py'].dataLanguage,'python')
  assert.equal(named['Привет.py'].dataText,source)
  assert.equal(named['rows.csv'].dataLanguage,'csv')
  assert.equal(named['rows.csv'].dataText,csv)
  assert(named.Guide.links.includes(named.Next.id))
  const embedded=named.Guide.body.find(block=>block.type==='image')
  assert.equal(embedded.src,'data:image/png;base64,'+png.toString('base64'))
  await btn(folder,'sample.bin').click()
  const download=page.waitForEvent('download')
  await btn(page,'Save file…').click()
  const saved=await download
  assert.equal(saved.suggestedFilename(),'sample.bin')
  assert.deepEqual(await readFile(await saved.path()),bytes)
  await btn(page,'Back to folder').click()
  await folder.focus()
  await page.keyboard.press(primary+'+z')
  await folder.getByText('Drop notes or files here',{exact:true}).waitFor()
  await page.waitForFunction(k=>{
    const space=JSON.parse(localStorage.getItem(k)).spaces.personal
    return space.notes.length===1 && space.notes[0].id==='sample'
  },key)
  await btn(folder,'Close folder').click()
  await btn(page,'Open folder “Mixed files”').waitFor()
}
