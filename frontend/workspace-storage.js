import { checkWorkspace, isFolderSpace, spaceNames, validSpaceName } from './data.js';
import { WorkspaceRecords } from './workspace-records.js';
import { deviceUnlocks } from './device-unlock.js';

export function spaceTitle(id,space){
  return space?.name || spaceNames[id];
}

export function localFallback(catalog){
  const key=Object.keys(catalog.spaces).find(id=>!isFolderSpace(catalog.spaces[id]));
  return {...catalog,version:3,active:key??''};
}

// Opening a temporary local space may follow a cancelled unlock or an unavailable drive.
// Keep the last chosen folder in the catalog while still saving edits to the visible space.
export function catalogWithStartupFolder(catalog,folderId){
  return folderId && isFolderSpace(catalog.spaces[folderId]) && catalog.active!==folderId
    ? {...catalog,active:folderId} : catalog;
}

export function folderEntry(spaces,path){
  // Native inspection resolves aliases. Case is also insignificant for a drive or UNC path.
  const key=p=>/^[a-z]:[\\/]|^\\\\/i.test(p)?p.toLowerCase():p;
  return Object.entries(spaces).find(([,s])=>isFolderSpace(s) && key(s.folder)===key(path));
}

async function session(bridge,folder,encrypted,data,raw,opening){
  const result={folder,encrypted,data,link:{folder,encrypted,name:data.name}};
  if(bridge.SaveFolderPatch && bridge.FolderPatchRevision){
    // Track the disk representation before validation repairs legacy grid slots or routes.
    result.records=new WorkspaceRecords(data);
    if(opening){
      checkWorkspace(data);
      result.records.mark();
      const repairs=result.records.prepare(data);
      if(!repairs.patch)repairs.commit();
    }
    result.head=await bridge.FolderPatchRevision(folder);
  }else{
    if(opening)checkWorkspace(data);
    result.raw=opening?JSON.stringify(data):raw;
  }
  return result;
}

// Native open and backup restore both return a payload with its folder already unlocked.
async function openFolderPayload(bridge,info,raw,knownLink){
  try{
    const data=JSON.parse(raw);
    if(isFolderSpace(data) || !validSpaceName(data?.name))throw new Error('VD_INVALID');
    const result=await session(bridge,info.folder,info.encrypted,data,raw,true);
    if(bridge.ServerConnection && knownLink?.name)result.link.name=knownLink.name;
    return result;
  }catch(error){await bridge.CloseFolderSpace(info.folder);throw error}
}

export async function restoreSpaceCopy(bridge,spaces,source,item,name,current){
  if(!current())throw Error('VD_CHANGED');
  const info=await bridge.RestoreServerBackup(source.folder,item.id,name);
  // Never close or repoint an existing space, even on a malformed bridge response.
  if(typeof info?.folder!=='string' || !info.folder.trim() || folderEntry(spaces,info.folder))throw Error('VD_BACKUP_INVALID');
  if(!current() || info.encrypted!==source.encrypted || info.encrypted!==item.encrypted){
    await bridge.CloseFolderSpace(info.folder);
    throw Error(current()?'VD_BACKUP_INVALID':'VD_CHANGED');
  }
  const copy=await openFolderPayload(bridge,info,info.raw).catch(error=>{
    if(error instanceof SyntaxError)throw Error('VD_BACKUP_INVALID');
    throw error;
  });
  if(!current() || copy.link.name!==name){
    await bridge.CloseFolderSpace(info.folder);
    throw Error(current()?'VD_BACKUP_INVALID':'VD_CHANGED');
  }
  return copy;
}

export async function readSpaceFolder(bridge,info,prompt,knownLink){
  if(!info.exists)throw new Error('VD_SPACE_MISSING');
  if(knownLink?.encrypted && !info.encrypted)throw new Error('VD_ENCRYPTION_CHANGED');
  const opened=raw=>openFolderPayload(bridge,info,raw,knownLink);
  if(!info.encrypted)return opened(await bridge.OpenFolderSpace(info.folder,''));
  if(info.canResume && bridge.ResumeFolderSpace){
    let raw;
    try{raw=await bridge.ResumeFolderSpace(info.folder)}
    catch(error){
      // A lock or a new encryption key can invalidate the previous inspection.
      const code=String(error?.message||error).split('|')[0];
      if(code!=='VD_LOCKED' && code!=='VD_PASSWORD')throw error;
    }
    if(raw!==undefined)return opened(raw);
  }
  let result;
  const deviceAccess=deviceUnlocks(bridge,{scope:'folder',target:info.folder},{
    touchID:bridge.OpenFolderSpaceWithTouchID && (async()=>{
      result=await opened(await bridge.OpenFolderSpaceWithTouchID(info.folder));
    }),
    savedUnlock:bridge.OpenFolderSpaceWithSavedKey && (async()=>{
      result=await opened(await bridge.OpenFolderSpaceWithSavedKey(info.folder));
    })
  });
  const ok=await prompt({mode:'unlock',scope:'space',...deviceAccess,onSubmit:async({password})=>{
    result=await opened(await bridge.OpenFolderSpace(info.folder,password));
  }});
  if(!ok){
    if(result)await bridge.CloseFolderSpace(info.folder);
    return null;
  }
  return result;
}

export async function createSpaceFolder(bridge,info,data,password){
  if(info.exists)throw new Error('VD_SPACE_EXISTS');
  const raw=JSON.stringify(data);
  await bridge.CreateFolderSpace(info.folder,raw,password);
  return session(bridge,info.folder,!!password,data,raw,false);
}

// Ordinary retries resend the exact patch. A rejected password removal or a
// newly protected draft can make that same patch unsafe to write. Consult
// only its receipt, then rebuild the next write from the current records.
export async function recoverProtectedPatch(bridge,pending,head,live,folder=''){
  function needsReceipt(patch,space){
    const {edit=[],put=[]}=patch.notes??{};
    if(edit.some(change=>change.unset?.includes('sealed')))return true;
    if(!edit.length && !put.length)return false;
    const protectedIds=new Set(space?.notes?.filter(note=>note.sealed).map(note=>note.id));
    return edit.some(change=>!change.set?.sealed && protectedIds.has(change.id)) ||
      put.some(note=>!note.sealed && protectedIds.has(note.id));
  }
  const check=folder?needsReceipt(pending.patch,live):
    Object.entries(pending.patch.spaces??{}).some(([id,patch])=>needsReceipt(patch,live.spaces[id]));
  if(!check)return null;
  const bytes=new TextEncoder().encode(JSON.stringify(pending.patch));
  let digest;
  try {digest=await crypto.subtle.digest('SHA-256',bytes)}
  finally {bytes.fill(0)}
  const hex=Array.from(new Uint8Array(digest),byte=>byte.toString(16).padStart(2,'0')).join('');
  const accepted=await bridge.AcceptedPatchRevision(folder,head,hex);
  if(accepted)pending.commit();
  return accepted||head;
}

export async function saveSpaceFolder(bridge,session){
  if(!session)return;
  if(session.records){
    let wrote=false;
    // Retry an unacknowledged request before submitting edits made during the write.
    for(;;){
      if(session.pendingPatch){
        const head=await recoverProtectedPatch(bridge,session.pendingPatch,session.head,session.data,session.folder);
        if(head!==null){session.head=head;session.pendingPatch=null}
      }
      const tx=session.pendingPatch??session.records.prepare(session.data);
      if(!tx.patch){tx.commit();return wrote}
      session.pendingPatch=tx;
      session.head=await bridge.SaveFolderPatch(session.folder,session.head,JSON.stringify(tx.patch));
      tx.commit();session.pendingPatch=null;wrote=true;
    }
  }
  const raw=JSON.stringify(session.data);
  if(raw===session.raw)return;
  if(bridge.SaveFolderBranch)await bridge.SaveFolderBranch(session.folder,raw);
  else await bridge.SaveFolderSpace(session.folder,raw);
  session.raw=raw;
  return true;
}
