import test from 'node:test'
import assert from 'node:assert/strict'
import {availableBackupName,suggestedBackupName,splitBackups} from '../frontend/workspace-backups.js'
import {restoreSpaceCopy,saveSpaceFolder} from '../frontend/workspace-storage.js'

const created=Date.UTC(2026,1,1)
const revision='1a'.repeat(32)
const item={id:'manual-id',created,size:1200,kind:'manual',encrypted:true}
const source={name:'Source',folder:'D:/Cloud/Source',encrypted:true}
const folder='D:/Local/Copy'
const spaces={source}
const data={name:'Copy',notes:[],areas:[],routes:[]}
const restored={folder,encrypted:true,raw:JSON.stringify(data)}

test('a suggested local copy name is unique even for long, non-ASCII names',()=>{
  const many='🫐'.repeat(80)
  const first=suggestedBackupName(many,created,[])
  const second=suggestedBackupName(many,created,[first])
  const third=suggestedBackupName(many,created,[first,second])
  assert.equal([...third].length,80)
  assert.ok(third.endsWith(' (3)'))
  assert.ok(availableBackupName(third,[first,second]))
  assert.ok(!availableBackupName('  élève ',['E\u0301LÈVE']))
  assert.ok(!availableBackupName('Слово',['слово']))
  for(const name of [' ',many+'X','Line\n2'])assert.ok(!availableBackupName(name,[]))
})

test('maintenance archives have no effect on the rolling count and both sections show the newest first',()=>{
  const newer={...item,id:'auto-id',kind:'auto',created:created+1}
  const archived={...item,id:'archive-id',kind:'maintenance',created:created-1}
  const recent={...archived,id:'newer',created}
  const items=[item,archived,newer,recent]
  assert.deepEqual(splitBackups({revision,limit:3,items}),{revision,limit:3,rolling:[newer,item],archives:[recent,archived]})
  assert.deepEqual(splitBackups({revision,limit:1,items:[]}),{revision,limit:1,rolling:[],archives:[]})
  for(const limit of [0,31,2.1])assert.throws(()=>splitBackups({revision,limit,items}),/VD_BACKUP_INVALID/)
  for(const revision of [undefined,3,'f'.repeat(63),'z'.repeat(64)])assert.throws(()=>splitBackups({revision,limit:3,items}),/VD_BACKUP_INVALID/)
  for(const bad of [{kind:'unexpected'},{size:-1},{created:Infinity},{encrypted:undefined}]){
    assert.throws(()=>splitBackups({revision,limit:3,items:[{...item,...bad}]}),/VD_BACKUP_INVALID/)
  }
})

test('restored folder reuses native session, writes to the copy and carries no server connection',async()=>{
  const writes=[]
  const bridge={
    RestoreServerBackup:async(...args)=>{assert.deepEqual(args,[source.folder,item.id,'Copy']);return restored},
    FolderPatchRevision:async path=>{assert.equal(path,folder);return 'copy-head'},
    SaveFolderPatch:async(path,head,raw)=>{writes.push({path,head,raw});return 'next-head'}
  }
  const result=await restoreSpaceCopy(bridge,spaces,source,item,'Copy',()=>true)
  assert.deepEqual(result.link,{folder,encrypted:true,name:'Copy'})
  assert.equal(result.connection,undefined)
  result.data.name='Changed'
  result.records.mark()
  await saveSpaceFolder(bridge,result)
  assert.equal(writes.length,1)
  assert.equal(writes[0].path,folder)
  assert.equal(writes[0].head,'copy-head')
  assert.match(writes[0].raw,/Changed/)
  assert.equal(source.name,'Source')
})

test('a restore interrupted by locking or by a project switch closes only the new session',async()=>{
  for(const phase of ['before','received','opening']){
    const closed=[]
    let active=phase!=='before'
    const bridge={
      RestoreServerBackup:async()=>{if(phase==='received')active=false;return restored},
      FolderPatchRevision:async()=>{active=false;return 'copy-head'},
      SaveFolderPatch:async()=>{},
      CloseFolderSpace:async path=>closed.push(path)
    }
    await assert.rejects(restoreSpaceCopy(bridge,spaces,source,item,'Copy',()=>active),/VD_CHANGED/)
    assert.deepEqual(closed,phase==='before'?[]:[folder])
  }
})

test('existing folders, wrong names, damaged payloads and encryption downgrades never become an active copy',async()=>{
  for(const bad of [{folder:source.folder.toLowerCase()},{raw:'{'},{raw:JSON.stringify({...data,name:'Other'})},{encrypted:false}]){
    const closed=[]
    const bridge={RestoreServerBackup:async()=>({...restored,...bad}),CloseFolderSpace:async path=>closed.push(path)}
    await assert.rejects(restoreSpaceCopy(bridge,spaces,source,item,'Copy',()=>true),/VD_BACKUP_INVALID/)
    assert.deepEqual(closed,bad.folder?[]:[folder])
  }
})
