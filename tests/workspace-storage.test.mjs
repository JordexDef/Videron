import test from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { newLibrary, readLibrary, serializeLibrary } from '../frontend/data.js'
import { CatalogRecords } from '../frontend/catalog-records.js'
import { catalogWithStartupFolder, folderEntry, localFallback, readSpaceFolder, saveSpaceFolder, recoverProtectedPatch } from '../frontend/workspace-storage.js'

const link={name:'Studio',folder:'D:/Cloud/Studio',encrypted:true}
const data={name:'Studio',notes:[],areas:[],routes:[]}

for (const accepted of [false,true]) test('cancelled password removal never retries a plaintext patch after '+(accepted?'a lost reply':'a failed write'),async()=>{
  const record={id:'n',title:'',plain:'',tags:[],links:[],body:[],sealed:'original-envelope'}
  const writes=[]
  const bridge={
    OpenFolderSpace:async()=>JSON.stringify({...data,notes:[record]}),
    FolderPatchRevision:async()=>'first',
    SaveFolderPatch:async(_folder,head,raw)=>{
      writes.push([head,raw])
      if(writes.length===1)throw Error('VD_WRITE')
      return 'restored'
    },
    AcceptedPatchRevision:async(folder,head,digest)=>{
      assert.equal(folder,link.folder)
      assert.equal(head,'first')
      assert.equal(digest,createHash('sha256').update(writes[0][1]).digest('hex'))
      return accepted?'second':''
    }
  }
  const session=await readSpaceFolder(bridge,{...link,encrypted:false,exists:true})
  const live=session.data.notes[0]
  delete live.sealed
  live.title='приватно'
  session.records.mark({notes:[live]})
  await assert.rejects(saveSpaceFolder(bridge,session),/VD_WRITE/)
  Object.assign(live,record)
  session.records.mark({notes:[live]})
  assert.equal(await saveSpaceFolder(bridge,session),accepted)
  assert.equal(writes.length,accepted?2:1)
  if(accepted){
    assert.equal(writes[1][0],'second')
    assert.doesNotMatch(writes[1][1],/приватно/)
    assert.equal(JSON.parse(writes[1][1]).notes.edit[0].set.sealed,record.sealed)
  }
  assert.equal(session.pendingPatch,null)
})

test('a failed catalog edit is not replayed after its note becomes protected',async()=>{
  const note={id:'n',title:'original',plain:'',tags:[],links:[],body:[]}
  const catalog={version:1,active:'personal',spaces:{personal:{notes:[note],areas:[]}}}
  const records=new CatalogRecords(catalog,catalog)
  note.title='private draft'
  records.markSpace('personal',{notes:[note]})
  const pending=records.prepare(catalog)
  note.title=''
  note.sealed='ciphertext'
  records.markSpace('personal',{notes:[note]})
  const bridge={AcceptedPatchRevision:async(folder,head,digest)=>{
    assert.equal(folder,'')
    assert.equal(head,'before')
    assert.equal(digest,createHash('sha256').update(JSON.stringify(pending.patch)).digest('hex'))
    return ''
  }}
  assert.equal(await recoverProtectedPatch(bridge,pending,'before',catalog),'before')
  const next=records.prepare(catalog)
  assert.doesNotMatch(JSON.stringify(next.patch),/private draft/)
  assert.equal(next.patch.spaces.personal.notes.edit[0].set.sealed,'ciphertext')
})

test('folder autosave retries the identical request before sending edits made since a lost reply',async()=>{
  const record={id:'note',title:'original',tags:[],links:[],body:[]};
  const calls=[];
  const bridge={OpenFolderSpace:async()=>JSON.stringify({...data,notes:[record]}),FolderPatchRevision:async()=>'first',
    async SaveFolderPatch(_folder,head,raw){
      calls.push([head,raw]);
      if(calls.length===1)throw new Error('lost reply');
      return calls.length===2?'second':'third';
    }};
  const session=await readSpaceFolder(bridge,{...link,encrypted:false,exists:true});
  assert.equal(await saveSpaceFolder(bridge,session),false);
  const live=session.data.notes[0];
  live.title='first edit';session.records.mark({notes:[live]});
  await assert.rejects(saveSpaceFolder(bridge,session),/lost reply/);
  live.title='second edit';session.records.mark({notes:[live]});
  assert.equal(await saveSpaceFolder(bridge,session),true);
  assert.deepEqual(calls[0],calls[1]);
  assert.equal(calls[2][0],'second');assert.equal(JSON.parse(calls[2][1]).notes.edit[0].set.title,'second edit');
  assert.equal(session.head,'third');
});

test('catalog writes only the folder link and supports a library with no open space',()=>{
  const library={...newLibrary(),active:'s',spaces:{s:{...data,...link,privateText:'must stay off disk'}}}
  const catalog=readLibrary(serializeLibrary(library))
  assert.equal(catalog.version,3)
  assert.deepEqual(catalog.spaces.s,link)
  assert.equal(folderEntry(catalog.spaces,'d:/cloud/studio')[0],'s')
  assert.deepEqual(localFallback(catalog),{...catalog,active:''})
  const empty=readLibrary(serializeLibrary(localFallback({...catalog,spaces:{}})))
  assert.equal(empty.active,'')
  assert.deepEqual(empty.spaces,{})
  assert.throws(()=>readLibrary(JSON.stringify({...catalog,active:'missing'})))
  assert.throws(()=>readLibrary(JSON.stringify({...catalog,spaces:{s:{...link,notes:[]}}})))
})

test('temporary fallback saves local edits and restores the chosen folder on restart',()=>{
  const original={...newLibrary(),version:3,active:'work'}
  original.spaces.work=link
  const visible=localFallback(original), startupFolder=original.active
  assert.equal(visible.active,'personal')
  const records=new CatalogRecords(original,original)
  const persist=()=>records.prepare(catalogWithStartupFolder(visible,startupFolder),visible)
  let update=persist()
  assert.equal(update.patch,null)
  update.commit()
  const note={id:'n',title:'Edited offline',tags:[],links:[],body:[]}
  visible.spaces.personal.notes.push(note)
  records.markSpace('personal',{notes:[note]})
  update=persist()
  assert.ok(update.patch.spaces.personal)
  assert.equal(update.patch.set?.active,undefined)
  update.commit()
  const reopened=readLibrary(serializeLibrary(catalogWithStartupFolder(visible,startupFolder)))
  assert.equal(reopened.active,'work')
  assert.equal(reopened.spaces.personal.notes[0].title,note.title)
  for(const active of ['personal','work']){
    const chosen={...visible,active}
    const stored=catalogWithStartupFolder(chosen,'')
    assert.equal(stored,chosen)
    assert.equal(records.prepare(stored,chosen).patch?.set?.active,active==='personal'?'personal':undefined)
  }
  const removed={...visible,spaces:{personal:visible.spaces.personal}}
  const stored=catalogWithStartupFolder(removed,startupFolder)
  assert.equal(stored,removed)
  assert.equal(records.prepare(stored,removed).patch.set.active,'personal')
})

test('save retries retain the last revision and folder payloads never flow into the catalog',async()=>{
  const info={...link,exists:true},saved=[]
  const bridge={OpenFolderSpace:async()=>JSON.stringify(data),async SaveFolderSpace(folder,raw){
    assert.equal(folder,link.folder)
    saved.push(raw)
    if(saved.length===1)throw Error('VD_WRITE')
  }}
  const session=await readSpaceFolder(bridge,info,async options=>{await options.onSubmit({password:'test passphrase'});return true},link)
  await saveSpaceFolder(bridge,session)
  assert.equal(saved.length,0)
  session.data.routes.push({id:'new route'})
  await assert.rejects(saveSpaceFolder(bridge,session),/VD_WRITE/)
  await saveSpaceFolder(bridge,session)
  assert.equal(saved[1],saved[0])
  await saveSpaceFolder(bridge,session)
  assert.equal(saved.length,2)
  assert.deepEqual(session.link,link)
})

test('a missing or downgraded encrypted folder is not silently reopened',async()=>{
  await assert.rejects(readSpaceFolder({}, {exists:false},null,link),/VD_SPACE_MISSING/)
  await assert.rejects(readSpaceFolder({}, {exists:true,encrypted:false},null,link),/VD_ENCRYPTION_CHANGED/)
})

test('returning to an unlocked folder reads its latest data without asking for a password',async()=>{
  const latest={...data,routes:[{id:'new while away',stops:[]}]}
  const bridge={ResumeFolderSpace:async folder=>{
    assert.equal(folder,link.folder)
    return JSON.stringify(latest)
  }}
  const session=await readSpaceFolder(bridge,{...link,exists:true,canResume:true},()=>assert.fail('unexpected password prompt'),link)
  assert.deepEqual(session.data,latest)
  assert.equal(session.encrypted,true)
})

test('a key invalidated after inspection prompts again, while a failed read reports the error',async()=>{
  const info={...link,exists:true,canResume:true}
  let failure='VD_LOCKED',prompts=0
  const bridge={
    ResumeFolderSpace:async()=>{throw Error(failure)},
    OpenFolderSpace:async(folder,password)=>{
      assert.equal(folder,link.folder)
      assert.equal(password,'new passphrase')
      return JSON.stringify(data)
    }
  }
  const prompt=async options=>{prompts++;await options.onSubmit({password:'new passphrase'});return true}
  assert.deepEqual((await readSpaceFolder(bridge,info,prompt,link)).data,data)
  failure='VD_PASSWORD'
  assert.deepEqual((await readSpaceFolder(bridge,info,prompt,link)).data,data)
  failure='VD_READ'
  await assert.rejects(readSpaceFolder(bridge,info,prompt,link),/VD_READ/)
  assert.equal(prompts,2)
})
