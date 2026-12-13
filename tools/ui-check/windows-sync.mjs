import { selectLanguage } from './interface-settings.mjs';
// Two desktop clients, two private profiles and a real loopback Videron Sync server.
import assert from 'node:assert/strict';
import {execFileSync,spawn} from 'node:child_process';
import {randomUUID} from 'node:crypto';
import {once} from 'node:events';
import {cp,mkdir,mkdtemp,readdir,readFile,realpath,rename,rm,writeFile} from 'node:fs/promises';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {setTimeout as delay} from 'node:timers/promises';
import {buildDesktop,launchDesktop} from './windows-desktop.mjs';

if(process.platform!=='win32')throw Error('Windows and WebView2 are required.');
const repo=fileURLToPath(new URL('../../',import.meta.url));
const temp=await realpath(os.tmpdir()), dir=await mkdtemp(path.join(temp,'videron-sync-audit-'));
const backupRoot=path.join(dir,'backups'),managed=process.env.VIDERON_AUDIT_BACKUPS!=='none';
const serverEnv={...process.env,VIDERON_BACKUP_ROOT:managed?backupRoot:''};
const started=new Date().toISOString(),report=process.argv[2];
const result={id:'workspace.live-sync-undo',area:'workspace',engine:'webview2',status:'fail'};
const conflict={id:'workspace.live-conflict-undo',area:'workspace',engine:'webview2',status:'not-run'};
const paragraphHistory={id:'workspace.live-peer-paragraph-undo',area:'workspace',engine:'webview2',status:'not-run'};
const offlineMerge={id:'workspace.offline-independent-notes',area:'workspace',engine:'webview2',status:'not-run'};
const publishSpace={id:'workspace.publish-and-open',area:'workspace',engine:'webview2',status:'not-run'};
const deletionConflict={id:'workspace.live-edit-vs-delete',area:'workspace',engine:'webview2',status:'not-run'};
const protection={id:'workspace.live-space-protection',area:'workspace',engine:'webview2',status:'not-run'};
const backups={id:'workspace.live-backups',area:'workspace',engine:'webview2',status:'not-run'};
const clients=[],errors=[],password=randomUUID();
let server,resumeServer;
const button=(p,name)=>p.getByRole('button',{name,exact:true});
const field=p=>p.locator('.ve-content .ve-text').first();
const note=(id,title,text)=>({id,title,plain:text,body:[{type:'paragraph',runs:[{text}]}],x:id==='draft'?0:240,y:0,links:[],tags:[],pinned:true});

async function startServer(){
  const reservation=net.createServer();
  reservation.listen(0,'127.0.0.1');await once(reservation,'listening');
  const port=reservation.address().port;
  await new Promise(resolve=>reservation.close(resolve));
  const exe=path.join(dir,'Sync.exe'),store=path.join(dir,'server'),address='127.0.0.1:'+port;
  await mkdir(backupRoot);
  execFileSync('go',['build','-o',exe,'./cmd/videron-sync'],{cwd:repo,windowsHide:true});
  execFileSync(exe,['-set-password','-data',store],{env:serverEnv,input:password+'\n',stdio:['pipe','ignore','pipe'],windowsHide:true});
  resumeServer=async()=>{
    server=spawn(exe,['-listen',address,'-data',store],{env:serverEnv,windowsHide:true,stdio:'ignore'});
    for(let i=0;i<100;i++){
      assert.equal(server.exitCode,null,'Loopback server exited during startup');
      const socket=net.connect(port,'127.0.0.1');
      try{await once(socket,'connect');return}
      catch{await delay(50)}finally{socket.destroy()}
    }
    throw Error('Loopback server did not start');
  };
  await resumeServer();return address;
}
async function stopServer(){
  if(!server || server.exitCode!==null || server.signalCode!==null)return;
  const exit=once(server,'exit');server.kill();await exit;
}

async function client(exe,name){
  const root=path.join(dir,name),folder=path.join(root,'working');
  const config=path.join(root,'roaming','Videron');
  await mkdir(config,{recursive:true});await mkdir(folder);
  const catalog={version:3,active:'personal',spaces:{
    personal:{areas:[],notes:[note('draft','Private control','Only in Personal')]},
    shared:{name:'Shared QA',folder,encrypted:false}
  },plugins:[],view:{manualLayout:true}};
  await writeFile(path.join(config,'workspace.json'),JSON.stringify(catalog));
  const instance=await launchDesktop(exe,root,errors);
  clients.push(instance);
  await selectLanguage(instance.page,'en');
  await instance.page.getByRole('treeitem',{name:'Private control',exact:true}).waitFor();
  return {...instance,root,folder};
}
async function toggleProject(page,shared){
  await page.locator('#workspace-switch').click();
  const menu=page.getByRole('menuitemradio');
  const target=shared?menu.filter({hasNotText:/Personal|Demo map/}):page.getByRole('menuitemradio',{name:'Personal',exact:true});
  await target.click();
  await page.locator('.tree-note-link[data-note-id="draft"]').filter({hasText:shared?'Draft':'Private control'}).waitFor();
}
async function open(page,title){
  await page.getByRole('treeitem',{name:title,exact:true}).click();
  await field(page).waitFor();
}
async function back(page){
  await button(page,'Back to map').click();
  await field(page).waitFor({state:'hidden'});
}
async function expectText(page,text){
  await page.waitForFunction(wanted=>document.querySelector('.ve-content .ve-text')?.innerText===wanted,text,{timeout:10000});
}
async function findOnPeer(page,word,expected='Notes found · 1'){
  await page.locator('#search').click();
  const query=page.getByPlaceholder('Title, text, or #tag');
  await query.fill(word);
  try {
    await page.waitForFunction(wanted=>document.querySelector('.vs-status[data-state="ready"]')?.textContent===wanted &&
      !document.querySelector('.vs-results')?.inert,expected,{timeout:40000});
  } catch (error) {
    const observed=await page.evaluate(()=>({
      project:document.querySelector('#space-name')?.textContent,
      query:document.querySelector('.vs-shade input')?.value,
      result:document.querySelector('.vs-status')?.textContent,
      status:document.querySelector('#status')?.innerText,
      review:document.querySelector('#sync-review:not([hidden])')?.textContent
    }));
    throw new Error('Peer search did not settle: '+JSON.stringify(observed),{cause:error});
  }
  await query.press('Escape');
}
async function join({page,folder},address){
  await page.evaluate(async({folder,address,password})=>{
    const api=window.go.main.App;
    const {ticket}=await api.VerifySyncServer(address,password);
    await api.JoinSpaceServer(ticket,folder);
  },{folder,address,password});
}
async function checkPostQuantumDetails(page,{requireNow=false,alreadyRequired=false}={}){
  await page.locator('#workspace-status-toggle').click();
  const panel=page.locator('#workspace-status-details');
  const live=panel.locator('#workspace-status-kex').filter({hasText:/^In use · .*MLKEM.* · TLS 1\.3$/i});
  await live.waitFor({timeout:20000});
  const policy=panel.getByRole('checkbox',{name:/Require for this server/i});
  assert.equal(await policy.isChecked(),alreadyRequired);
  if(requireNow){
    await policy.check();
    await live.waitFor({timeout:20000});
    assert.equal(await policy.isChecked(),true);
  }
  await panel.locator('#workspace-status-close').click();
}
const suffix=' — written on A',remoteName='Neighbour edited on B';
async function exercise(){
  const exe=await buildDesktop(dir),address=await startServer();
  const a=await client(exe,'A'),b=await client(exe,'B');
  const log=note('log','Shared log','Alpha\nBeta');
  log.body=['Alpha','Beta'].map(text=>({type:'paragraph',runs:[{text}]}));log.y=240;
  const space={name:'Shared QA',areas:[],notes:[note('draft','Draft','Starting line'),note('other','Neighbour','Original neighbour'),log]};
  await a.page.evaluate(async({folder,address,password,space})=>{
    const api=window.go.main.App;
    await api.CreateFolderSpace(folder,JSON.stringify(space),'');
    const {ticket}=await api.VerifySyncServer(address,password);
    await api.ConnectSpaceServer(folder,ticket);
    await api.CloseFolderSpace(folder);
  },{folder:a.folder,address,password,space});
  await join(b,address);
  await toggleProject(a.page,true);await toggleProject(b.page,true);
  await checkPostQuantumDetails(a.page,{requireNow:true});
  await checkPostQuantumDetails(b.page);
  await open(a.page,'Draft');await open(b.page,'Neighbour');
  await field(a.page).press('End');await a.page.keyboard.insertText(suffix);
  await expectText(a.page,'Starting line'+suffix);
  await b.page.locator('.ve-title').fill(remoteName);
  await back(b.page);
  // The sidebar remains mounted behind the editor. Wait for the real server watch
  // and merge to update it, without injecting a sync event or closing the draft.
  await a.page.waitForFunction(name=>document.querySelector('.tree-note-link[data-note-id="other"]')?.textContent.includes(name),remoteName,{timeout:40000});
  assert.equal(await a.page.locator('dialog[open]').count(),0);
  await field(a.page).press('Control+z');await expectText(a.page,'Starting line');
  await field(a.page).press('Control+Shift+z');await expectText(a.page,'Starting line'+suffix);
  await back(a.page);
  // Both redos produce identical text. Observe the first one and the undo
  // on the peer so stale search results cannot satisfy the final assertion.
  await findOnPeer(b.page,'written on A');
  await toggleProject(a.page,false);await open(a.page,'Private control');
  await field(a.page).press('Control+z');await expectText(a.page,'Only in Personal');await back(a.page);
  await toggleProject(a.page,true);await open(a.page,'Draft');
  await field(a.page).press('Control+z');await expectText(a.page,'Starting line');
  await back(a.page);
  await findOnPeer(b.page,'written on A','No matches');
  await open(a.page,'Draft');
  await field(a.page).press('Control+Shift+z');await expectText(a.page,'Starting line'+suffix);
  await back(a.page);
  await findOnPeer(b.page,'written on A');
  await open(b.page,'Draft');await expectText(b.page,'Starting line'+suffix);
  await back(b.page);
  // Joining starts with the published base. Wait for the GUI to apply subsequent heads.
  const cold=await client(exe,'clean-download');
  await join(cold,address);await toggleProject(cold.page,true);
  await cold.page.getByRole('treeitem',{name:remoteName,exact:true}).waitFor({timeout:40000});
  await findOnPeer(cold.page,'written on A');
  await open(cold.page,'Draft');await expectText(cold.page,'Starting line'+suffix);
  await cold.stop();
  await a.stop();
  const restarted=await launchDesktop(exe,a.root,errors);clients.push(restarted);
  await restarted.page.getByRole('treeitem',{name:remoteName,exact:true}).waitFor();
  await checkPostQuantumDetails(restarted.page,{alreadyRequired:true});
  await open(restarted.page,'Draft');
  await field(restarted.page).press('Control+z');
  await expectText(restarted.page,'Starting line'+suffix);
  assert.deepEqual(errors,[]);
  return {a:restarted.page,b:b.page,address};
}
async function exerciseConflict({a,b}){
  const base='Starting line'+suffix,local=' | offline A',remote=' | offline B',last=' | before closing';
  await stopServer();
  await open(b,'Draft');
  await field(a).press('End');await a.keyboard.insertText(local);
  await field(b).press('End');await b.keyboard.insertText(remote);
  await back(b);
  await expectText(a,base+local);
  await resumeServer();
  await a.waitForFunction(()=>{const b=document.querySelector('#sync-review');return b&&!b.hidden&&b.textContent==='Compare versions'},null,{timeout:65000});
  await field(a).press('Control+z');await expectText(a,base);
  await field(a).press('Control+Shift+z');await expectText(a,base+local);
  await field(a).press('End');await a.keyboard.insertText(last);await back(a);
  const dialog=a.locator('dialog[open]').filter({has:a.getByRole('region',{name:'This computer'})});
  async function checkVersions(){
    await dialog.waitFor({timeout:40000});
    assert((await dialog.getByRole('region',{name:'This computer'}).innerText()).includes(base+local+last));
    assert((await dialog.getByRole('region',{name:'From the shared space'}).innerText()).includes(base+remote));
  }
  await checkVersions();await button(dialog,'Decide later').click();
  await toggleProject(a,false);await toggleProject(a,true);
  await a.locator('#workspace-status-toggle').click();
  await a.locator('#workspace-status-review').click();
  await checkVersions();
  await dialog.locator('input[value=local]').check();await button(dialog,'Keep local version').click();
  await dialog.waitFor({state:'hidden'});
  await a.locator('#toast').filter({hasText:'Version choices applied'}).waitFor();
  await open(a,'Draft');
  await field(a).press('Control+z');await expectText(a,base+local);
  await field(a).press('Control+Shift+z');await expectText(a,base+local+last);
  await back(a);
  // B can already be reviewing the competing version. An accepted descendant
  // supersedes that dialog; B must retain the decision without a second choice.
  await b.locator('dialog[open]').waitFor({state:'hidden',timeout:45000});
  await findOnPeer(b,'before closing');
  await open(b,'Draft');await expectText(b,base+local+last);
  assert.deepEqual(errors,[]);
}
async function exercisePeerParagraph({a,b}){
  const rows=p=>p.locator('.ve-content .ve-text');
  const first='Alpha — edit by A',second='Beta — edit by B',overlap='First line replaced by B';
  await back(b);
  await open(a,'Shared log');await rows(a).first().press('End');await a.keyboard.insertText(' — edit by A');
  await back(a);await toggleProject(a,false);
  await findOnPeer(b,'edit by A');
  await open(b,'Shared log');await rows(b).nth(1).press('End');await b.keyboard.insertText(' — edit by B');
  await back(b);await toggleProject(a,true);await findOnPeer(a,'edit by B');
  await open(a,'Shared log');
  assert.deepEqual(await rows(a).allTextContents(),[first,second]);
  await rows(a).first().press('Control+z');
  assert.deepEqual(await rows(a).allTextContents(),['Alpha',second]);
  await back(a);
  await findOnPeer(b,'edit by A','No matches');
  await open(b,'Shared log');assert.deepEqual(await rows(b).allTextContents(),['Alpha',second]);await back(b);
  await open(a,'Shared log');await rows(a).first().press('Control+Shift+z');
  assert.deepEqual(await rows(a).allTextContents(),[first,second]);await back(a);await toggleProject(a,false);
  await findOnPeer(b,'edit by A');
  await open(b,'Shared log');await rows(b).first().fill(overlap);await back(b);
  await toggleProject(a,true);await findOnPeer(a,overlap);await open(a,'Shared log');
  for(const command of ['Control+z','Control+Shift+z']){
    await rows(a).first().press(command);
    assert.deepEqual(await rows(a).allTextContents(),[overlap,second]);
  }
  await back(a);await open(b,'Shared log');assert.deepEqual(await rows(b).allTextContents(),[overlap,second]);
  assert.deepEqual(errors,[]);
}

async function exerciseIndependentOfflineEdits({a,b}){
  await back(b);
  await stopServer();
  const edits=[
    {page:a,original:'Draft',title:'Revised draft',text:'Offline draft saved on A'},
    {page:b,original:remoteName,title:'Revised neighbour',text:'Offline neighbour saved on B'}
  ];
  for(const {page,original,title,text} of edits){
    await open(page,original);
    await page.locator('.ve-title').fill(title);
    await field(page).fill(text);
    await back(page);
    await page.getByRole('treeitem',{name:title,exact:true}).waitFor();
    await page.locator('#status[data-delivery="queued"]').filter({hasText:'Offline · saved locally'}).waitFor({timeout:40000});
  }
  assert.equal(await a.getByRole('treeitem',{name:edits[1].title,exact:true}).count(),0);
  assert.equal(await b.getByRole('treeitem',{name:edits[0].title,exact:true}).count(),0);
  await resumeServer();
  for(const page of [a,b]){
    for(const {title,text} of edits){
      await page.getByRole('treeitem',{name:title,exact:true}).waitFor({timeout:65000});
      await open(page,title);
      await expectText(page,text);
      await back(page);
    }
    assert.equal(await page.locator('dialog[open]').count(),0);
    await page.locator('#status[data-delivery="confirmed"]').waitFor({timeout:40000});
  }
  assert.deepEqual(errors,[]);
}
async function exercisePublishAndOpen({a,b,address}){
  const spaceName='Field notebook',noteTitle='Inspection',initial='Written before connecting',edit='Valve inspected on site';
  await a.emulateMedia({colorScheme:'dark'});await b.emulateMedia({colorScheme:'light'});
  const artifacts=process.env.VIDERON_SYNC_SCREENSHOTS;
  async function capture(locator,name){
    if(!artifacts)return;
    await mkdir(artifacts,{recursive:true});
    await locator.screenshot({path:path.join(artifacts,name+'.png')});
  }
  const spaceMenu=page=>page.locator('#workspace-switch').click();
  const serverDialog=page=>page.locator('.space-server-dialog');
  async function signIn(page){
    await spaceMenu(page);
    await page.getByRole('menuitem',{name:'Connect to server…',exact:true}).click();
    const form=serverDialog(page);
    await form.getByLabel('Server address',{exact:true}).fill(address);
    await form.getByLabel('Server password',{exact:true}).fill(password);
    await form.getByLabel('Server password',{exact:true}).press('Enter');
    await form.getByRole('combobox',{name:'Server project',exact:true}).waitFor();
    return form;
  }
  await spaceMenu(a);
  await a.getByRole('menuitem',{name:'Create space…',exact:true}).click();
  await a.getByRole('textbox',{name:'Name',exact:true}).fill(spaceName);
  await capture(a.locator('.space-dialog'),'create-dark');
  await button(a,'Create').click();
  await a.waitForFunction(name=>document.querySelector('#space-name')?.textContent===name,spaceName);
  await a.locator('#new-note').click();
  await a.locator('.ve-title').fill(noteTitle);await field(a).fill(initial);await back(a);

  const publish=await signIn(a);
  await capture(publish,'choose-project-dark');
  await button(publish,'Connect this space…').click();
  await capture(publish,'publish-dark');
  await button(publish,'Create and connect').click();
  await publish.waitFor({state:'hidden',timeout:30000});
  await a.getByRole('treeitem',{name:noteTitle,exact:true}).waitFor();
  await toggleProject(b,false);
  const download=await signIn(b);
  await download.getByRole('combobox',{name:'Server project',exact:true}).selectOption({label:spaceName});
  await capture(download,'open-project-light');
  await button(download,'Open project').click();
  await download.waitFor({state:'hidden',timeout:30000});
  await open(b,noteTitle);await expectText(b,initial);await back(b);
  await open(a,noteTitle);await field(a).fill(edit);await back(a);
  await a.locator('#status[data-delivery="confirmed"]').waitFor({timeout:40000});
  assert.equal(await a.locator('#status').textContent(),'Saved to server');
  await a.locator('#workspace-status-toggle').click();
  await capture(a.locator('#workspace-status-details'),'confirmed-dark');
  await a.locator('#workspace-status-close').click();
  await findOnPeer(b,edit);await open(b,noteTitle);await expectText(b,edit);await back(b);
  assert.equal(await b.getByRole('treeitem',{name:'Private control',exact:true}).count(),0);
  assert.deepEqual(errors,[]);
}
async function exerciseEditVsDelete({a,b}){
  const title='Inspection', revised='Edited offline on B while A deleted the note';
  await stopServer();
  await a.getByRole('treeitem',{name:title,exact:true}).click({button:'right'});
  await a.getByRole('menuitem',{name:'Delete note',exact:true}).click();
  await button(a.getByRole('dialog',{name:'Delete note?',exact:true}),'Delete').click();
  await open(b,title);await field(b).fill(revised);await back(b);
  for(const p of [a,b])await p.locator('#status[data-delivery="queued"]').waitFor({timeout:40000});
  await resumeServer();
  const dialog=a.locator('dialog.workspace-conflicts');
  await dialog.getByText('Note deleted',{exact:true}).waitFor({timeout:65000});
  assert.ok(await dialog.getByRole('region',{name:'From the shared space'}).getByText(revised,{exact:true}).isVisible());
  assert.equal(await dialog.locator('input:checked').count(),0);
  await dialog.locator('input[value=local]').check();
  await button(dialog,'Delete note').waitFor();
  await dialog.locator('input[value=remote]').check();
  await button(dialog,'Keep shared version').click();
  await dialog.waitFor({state:'hidden'});
  await b.locator('dialog.workspace-conflicts').waitFor({state:'hidden',timeout:45000});
  for(const p of [a,b]){await open(p,title);await expectText(p,revised);await back(p)}
  assert.deepEqual(errors,[]);
}
async function exerciseProtection({a,b}){
  const secret=randomUUID();
  const settings=async p=>{
    await p.locator('#settings').click();
    return p.locator('.vault-dialog');
  };
  const enter=async(p,value)=>{
    const form=p.locator('.vault-dialog .vault-form');
    await form.waitFor();
    for(const input of await form.locator('[data-vault-secret]').all())await input.fill(value);
    await form.locator('button[type=submit]').click();
  };
  const capture=async (node,name)=>{
    if(process.env.VIDERON_SYNC_SCREENSHOTS)await node.screenshot({path:path.join(process.env.VIDERON_SYNC_SCREENSHOTS,name+'.png')});
  };
  for(const p of [a,b])await p.locator('#status[data-delivery="confirmed"]').waitFor({timeout:40000});
  await stopServer();
  await button(await settings(a),'Encrypt space…').click();
  await a.locator('#toast').filter({hasText:'Server unavailable'}).waitFor({timeout:40000});
  assert.equal(await a.locator('.vault-dialog').count(),0);
  assert.equal(await a.locator('#shell').evaluate(el=>el.inert),false);
  // An old snapshot must restore exactly, even if the live project changes.
  const projects=path.join(dir,'server','projects');
  const ids=(await readdir(projects)).filter(name=>/^[a-f0-9]{64}$/.test(name));
  assert.equal(ids.length,1);
  const staged=path.join(dir,'staged-snapshot'),snapshot=path.join(backupRoot,'older'),source=path.join(projects,ids[0]);
  const backup=path.join(snapshot,'state','projects',ids[0]);
  await cp(source,path.join(staged,'state','projects',ids[0]),{recursive:true});
  const readProject=async root=>Promise.all((await readdir(root)).sort().map(async file=>[file,await readFile(path.join(root,file))]));
  const original=await readProject(source);
  await resumeServer();
  if(managed){
    await button(await settings(b),'Encrypt space…').click();
    await b.locator('.vault-space-scope').filter({hasText:'no managed backups'}).waitFor();
    await capture(b.locator('.vault-dialog'),'protect-empty-light');
    await rename(staged,snapshot);
    await enter(b,secret);
    await b.locator('.vault-error').filter({hasText:'backup list'}).waitFor();
    assert.deepEqual(await readProject(backup),original);
    await button(b.locator('.vault-dialog'),'Cancel').click();
  }else await rename(staged,snapshot);
  await button(await settings(a),'Encrypt space…').click();
  const scope=a.locator('.vault-dialog .vault-space-scope');
  await scope.filter({hasText:managed?'in 1 managed backup.':'External copies may remain unencrypted.'}).waitFor();
  await capture(a.locator('.vault-dialog'),'protect-server-dark');
  await enter(a,secret);
  await a.locator('#space-protection-label').waitFor();
  if(managed){
    assert.deepEqual(await readdir(backup),['project.vdb']);
    const restored=path.join(dir,'restored');
    execFileSync(path.join(dir,'Sync.exe'),['-restore-backup',path.join(backup,'project.vdb'),'-out',restored],
      {env:{...serverEnv,VIDERON_BACKUP_ROOT:''},input:secret+'\n',stdio:['pipe','ignore','pipe'],windowsHide:true});
    assert.deepEqual(await readProject(restored),original);
    protection.note='An existing server snapshot was encrypted, then restored byte for byte with the space password.';
  }else{
    assert.deepEqual(await readProject(backup),original);
    protection.note='The password prompt warned about unencrypted external backups, and an external copy remained unchanged.';
  }
  await b.locator('#status').filter({hasText:'Space password required'}).waitFor({timeout:45000});
  await b.locator('#workspace-status-toggle').click();
  await b.locator('#workspace-status-retry').click();
  await capture(b.locator('.vault-dialog'),'adopt-server-light');
  await enter(b,'incorrect');
  await b.locator('.vault-error').filter({hasText:/check the password/i}).waitFor();
  await enter(b,secret);
  await b.locator('#space-protection-label').waitFor();
  await open(b,'Inspection');await field(b).fill('Encrypted peer edit');await back(b);
  await findOnPeer(a,'Encrypted peer edit');
  const devices=async(p,theme)=>{
    await button(await settings(p),'Server devices…').click();
    const list=p.locator('.server-devices');
    await list.locator('.device-current').waitFor();
    await capture(list,'devices-'+theme);
    return list;
  };
  const other=await devices(b,'light');
  const label=await other.locator('.device-row:has(.device-current) strong').innerText();
  await button(other,'Done').click();
  const panel=await devices(a,'dark');
  const row=panel.locator('.device-row').filter({hasText:label});
  await row.getByRole('button',{name:/Revoke access/}).click();
  await button(row,'Cancel').click();
  await row.getByRole('button',{name:/Revoke access/}).click();
  await button(row,'Revoke access').click();
  await row.waitFor({state:'detached'});
  await button(panel,'Done').click();
  await button(await settings(b),'Server devices…').click();
  const login=b.locator('.server-devices');
  await login.getByLabel('Server password',{exact:true}).fill(password);
  await button(login,'Sign in').click();
  await login.locator('.device-current').waitFor();
  await button(login,'Done').click();
  await open(b,'Inspection');await expectText(b,'Encrypted peer edit');await back(b);
  assert.deepEqual(errors,[]);
}
async function exerciseBackups({a,b}){
  const live='Field notebook',title='Inspection',revision='New encrypted revision';
  const capture=async (node,name)=>{
    if(process.env.VIDERON_SYNC_SCREENSHOTS)await node.screenshot({path:path.join(process.env.VIDERON_SYNC_SCREENSHOTS,name+'.png')});
  };
  async function show(page){
    if(page===a)await page.locator('#settings').click();
    else{
      await page.locator('#workspace-status-toggle').click();
      await page.locator('#workspace-status-manage').click();
    }
    await button(page,'Server backups…').click();
    const panel=page.locator('.server-backups');
    await panel.locator('.backup-count select').waitFor();
    return panel;
  }
  async function create(panel){
    await button(panel,'Create backup').click();
    await panel.locator('.backup-notice').filter({hasText:'Backup created.'}).waitFor();
    await panel.locator('.backup-row[data-kind=manual]').first().filter({hasText:'Encrypted'}).waitFor();
  }
  const panel=await show(a);
  assert.equal(await panel.locator('select').inputValue(),'3');
  assert.equal(await panel.locator('[data-kind=maintenance]').count(),Number(managed));
  await stopServer();
  await button(panel,'Create backup').click();
  await panel.locator('.vault-error').filter({hasText:'Server unavailable'}).waitFor({timeout:40000});
  assert.equal(await panel.locator('[data-kind=manual]').count(),0);
  await resumeServer();
  await button(panel,'Refresh').click();
  await create(panel);
  const peer=await show(b);
  assert.equal(await peer.locator('[data-kind=manual]').count(),1);
  await button(panel,'Done').click();
  await open(a,title);await field(a).fill(revision);await back(a);
  await create(await show(a));
  // The number of backups changed, even though the configured limit stayed at three.
  await button(peer,'Create backup').click();
  await peer.locator('.vault-error').filter({hasText:'Refresh the list'}).waitFor();
  await peer.locator('select').selectOption('4');
  await button(peer,'Save').click();
  await peer.locator('.vault-error').filter({hasText:'Refresh the list'}).waitFor();
  await button(peer,'Done').click();
  await findOnPeer(b,revision);
  await show(b);
  await capture(panel,'backups-dark');await capture(peer,'backups-light');
  assert.equal(await peer.locator('[data-kind=manual]').count(),2);
  for(const confirm of [false,true]){
    await panel.locator('select').selectOption('1');
    await button(panel,'Save').click();
    await panel.getByText(/cannot be undone/).waitFor();
    if(!confirm){
      await button(panel,'Back').click();
      assert.equal(await panel.locator('[data-kind=manual]').count(),2);
      assert.equal(await panel.locator('select').inputValue(),'3');
    }else{
      await button(panel,'Reduce limit').click();
      await panel.locator('.backup-notice').filter({hasText:'Limit saved.'}).waitFor();
    }
  }
  assert.equal(await panel.locator('[data-kind=manual]').count(),1);
  await button(panel,'Create backup').click();
  await panel.getByText(/cannot be undone/).waitFor();
  await button(panel,'Back').click();
  await peer.locator('select').selectOption('4');
  await button(peer,'Save').click();
  await peer.locator('.vault-error').filter({hasText:'Refresh the list'}).waitFor();
  await button(peer,'Refresh').click();
  await peer.locator('select:has(option:checked[value="1"])').waitFor();
  assert.equal(await peer.locator('[data-kind=maintenance]').count(),Number(managed));
  async function restore(page,kind,name,text){
    const panel=page.locator('.server-backups');
    await panel.locator('[data-kind='+kind+'] button').first().click();
    const input=panel.getByRole('textbox',{name:'New space name'});
    assert.match(await input.inputValue(),/Field notebook/);
    await input.fill(live);
    assert.ok(await button(panel,'Create and open').isDisabled());
    await input.fill(name);
    await capture(panel,'restore-'+kind);
    await button(panel,'Create and open').click();
    await panel.waitFor({state:'hidden',timeout:45000});
    await page.waitForFunction(value=>document.querySelector('#space-name')?.textContent===value,name);
    await page.locator('#space-protection-label').waitFor();
    await page.locator('#workspace-status-toggle').click();
    await page.locator('#workspace-status-details').getByText('No server connected',{exact:true}).waitFor();
    await page.locator('#workspace-status-close').click();
    await open(page,title);await expectText(page,text);await field(page).fill('Local changes to '+name);await back(page);
    await page.locator('#workspace-switch').click();
    await page.getByRole('menuitemradio',{name:live,exact:true}).click();
    await page.locator('#status[data-delivery="confirmed"]').waitFor({timeout:40000});
    await open(page,title);await expectText(page,revision);await back(page);
  }
  await restore(a,'manual','Restored manual',revision);
  if(managed)await restore(b,'maintenance','Restored archive','Edited offline on B while A deleted the note');
  else await button(peer,'Done').click();
  await open(b,title);await expectText(b,revision);await back(b);
  assert.deepEqual(errors,[]);
  backups.note='Both clients shared the three-copy default and revised limit. Offline attempts failed visibly. Pruning required confirmation and stale creates and limits were rejected. '+
    (managed?'Manual and older maintenance backups opened as separate encrypted local spaces.':'Manual backup opened as a separate encrypted local space.')+
    ' Editing restored notes left the synchronized project unchanged.';
}
let running=result;
try{
  const peers=await exercise();
  result.status='pass';
  result.note='Both Windows clients showed a live hybrid TLS 1.3 exchange. Requiring it on A survived restart and left B optional. Undo survived a project switch and redo survived reopening. A fresh process started with empty history and the saved text. A clean download received both edits.';
  running=conflict;conflict.status='fail';
  await exerciseConflict(peers);
  conflict.status='pass';
  conflict.note='The clients edited the same paragraph offline. Both versions survived deferral and a project switch. Open-editor undo/redo affected local input. The peer received the chosen version including the final words typed before closing.';
  running=paragraphHistory;paragraphHistory.status='fail';
  await exercisePeerParagraph(peers);
  paragraphHistory.status='pass';
  paragraphHistory.note='B changed another paragraph in the same note while A was in another project. Undo on A removed its earlier edit while preserving B’s paragraph, and the result reached B. A later replacement of A’s text by B survived both undo and redo.';
  running=offlineMerge;offlineMerge.status='fail';
  await exerciseIndependentOfflineEdits(peers);
  offlineMerge.status='pass';
  offlineMerge.note='Both clients changed different note titles and bodies while the server was stopped. After reconnecting each client showed both saved versions without a conflict dialog.';
  running=publishSpace;publishSpace.status='fail';
  await exercisePublishAndOpen(peers);
  publishSpace.status='pass';
  publishSpace.note='Created a local space through the UI, published its existing note as a separate server project, opened it on a second computer, then matched a server acknowledgement with the edit read on the peer.';
  running=deletionConflict;deletionConflict.status='fail';
  await exerciseEditVsDelete(peers);
  deletionConflict.status='pass';
  running=protection;protection.status='fail';
  await exerciseProtection(peers);
  protection.status='pass';
  deletionConflict.note='One desktop deleted the note offline and the other edited it. The comparison initially had no choice. Selecting deletion showed an explicit Delete note action, and changing the selection restored the edited shared note on both clients.';
  running=backups;backups.status='fail';
  await exerciseBackups(peers);
  backups.status='pass';
}catch(e){running.reason=String(e.stack||e).replaceAll(dir,'[private test profile]').replaceAll(password,'[test password]');process.exitCode=1}
finally{
  for(const app of clients.reverse())await app.stop();
  await stopServer();
  const resolved=await realpath(dir);
  assert.equal(path.dirname(resolved),temp);assert(path.basename(resolved).startsWith('videron-sync-audit-'));
  await rm(resolved,{recursive:true,force:true,maxRetries:25,retryDelay:400});
}
if(report){
  await mkdir(path.dirname(path.resolve(report)),{recursive:true});
  await writeFile(report,JSON.stringify({started,catalog:[],results:[result,conflict,paragraphHistory,offlineMerge,publishSpace,deletionConflict,protection,backups]},null,2)+'\n');
}
for(const row of [result,conflict,paragraphHistory,offlineMerge,publishSpace,deletionConflict,protection,backups])console.log(row.status,row.id,row.reason??row.note??'');
