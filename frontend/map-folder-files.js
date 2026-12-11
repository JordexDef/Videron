import { createNote } from './data.js'
import { dataFileLanguage, readTextFile } from './data-files.js'
import { tr } from './i18n.js'
import { parseImportedNotes } from './note-import-markdown.js'
import { isStandaloneDrawing } from './excalidraw-source.js'

const imageTypes = {png:'png', jpg:'jpeg', jpeg:'jpeg', webp:'webp', gif:'gif', bmp:'bmp', avif:'avif'}
const mib = 1024 * 1024

function readDataURL(file,mime) {
  const reader = new FileReader()
  return new Promise((resolve,reject) => {
    reader.onload = () => resolve(reader.result)
    reader.onerror = () => reject(reader.error)
    reader.readAsDataURL(file.slice(0,file.size,mime))
  })
}

async function attachment(file) {
  const src = file.size ? await readDataURL(file,'application/octet-stream') : ''
  const block = {type:'attachment',name:file.name,data:src.slice(src.indexOf(',')+1)}
  return {body:[block],plain:file.name,weight:300}
}

// Prepare the batch before touching the workspace. Closing the folder or locking
// the app during a file read must never redirect the next file to another space.
export async function readMapFolderFiles(files,area,current,point) {
  if (files.length>5000)
    throw new Error(tr('Выберите до 5000 файлов за раз.','Select up to 5,000 files at a time.'))
  if (files.reduce((sum,file)=>sum+file.size,0)>32*mib)
    throw new Error(tr('Добавьте файлы частями, до 32 МиБ за раз.','Add the files in batches of up to 32 MiB.'))
  const entries = [], documents = [], images = []
  for (const file of files) {
    if (!current()) return []
    const name = file.name
    if (file.size>16*mib)
      throw new Error(tr('Файл «{name}» превышает 16 МиБ.','“{name}” exceeds 16 MiB.',{name}))
    const ext = /\.([^.]+)$/.exec(name)?.[1].toLowerCase()
    if (Object.hasOwn(imageTypes,ext)) {
      const src=await readDataURL(file,'image/'+imageTypes[ext])
      images.push({path:name,src})
      entries.push({name,content:{body:[{type:'image',src,alt:name}],weight:300}})
      continue
    }
    const formatted=ext==='md' || ext==='markdown' || isStandaloneDrawing(name)
    const language=dataFileLanguage(name) || (file.type.startsWith('text/')?'text':null)
    if (!formatted && !language) {
      entries.push({name,content:await attachment(file)})
      continue
    }
    let text
    try { text=await readTextFile(file) }
    catch(error) {
      if(error.message!=='encoding')throw error
      entries.push({name,content:await attachment(file)})
      continue
    }
    if (formatted) {
      entries.push({name,documentIndex:documents.length})
      documents.push({path:name,text})
    } else {
      entries.push({name,content:{type:'data',dataText:text,dataLanguage:language,plain:text.slice(0,240),weight:text.length}})
    }
  }
  if (!current()) return []
  const formatted = parseImportedNotes({files:documents,images}).map(({path,omittedImages,...note})=>note)
  const ids = new Map(), links = []
  const notes = entries.map(({name,content,documentIndex},index)=>{
    const doc = content || formatted[documentIndex]
    const origin=point || area.anchor || {x:0,y:0}
    const x = origin.x+(index%5)*110
    const y = origin.y+Math.floor(index/5)*110
    const kind = doc.dataLanguage==='python' ? 'python' : doc.type
    const note = Object.assign(createNote(x,y,area.id,kind),{title:name},doc)
    if (!content) links.push([note,doc.links])
    ids.set(name,ids.has(name)?null:note.id)
    return note
  })
  for (const [note,paths] of links) note.links=[...new Set(paths.map(path=>ids.get(path)))].filter(id=>id && id!==note.id)
  return notes
}
