import { selectLanguage } from './interface-settings.mjs';
// node tools/ui-check/windows-note-transfer.mjs [evidence-directory] [--obsidian]
// Drives the real Windows pickers in an isolated Videron profile.
import assert from 'node:assert/strict';
import {execFile,execFileSync,spawn} from 'node:child_process';
import {once} from 'node:events';
import {mkdir,mkdtemp,readdir,readFile,realpath,rm,writeFile} from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import net from 'node:net';
import {setTimeout as delay} from 'node:timers/promises';
import {chromium} from 'playwright-core';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {buildDesktop,launchDesktop} from './windows-desktop.mjs';
import {parseImportedNotes} from '../../frontend/note-import-markdown.js';

assert.equal(process.platform,'win32');
const evidence = path.resolve(process.argv.slice(2).find(arg=>arg!=='--obsidian') || 'output/qa/note-transfer');
const temp = await realpath(os.tmpdir());
const dir = await mkdtemp(path.join(temp,'videron-note-transfer-'));
const source = path.join(dir,'Field notebook'), target = path.join(dir,'destination');
const sourceZip = path.join(dir,'Vault backup.zip'), targetZip = path.join(dir,'Portable.zip');
const nested = 'Projects/Черновики/План.md';
const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGOQiKoAAAF4AOv9MfjpAAAAAElFTkSuQmCC','base64');
const seed = new Map([
  ['Home.md','Start with [[Projects/Черновики/План|the plan]].\n\n![[Assets/Diagram 1.png]]'],
  [nested,'Back to [[Home]].'],['Archive/План.md','A different plan.'],
  ['Assets/Diagram 1.png',png],['.obsidian/app.json','{}']
]);
let instance;

async function tree(folder) {
  const files = new Map();
  for (const entry of await readdir(folder,{withFileTypes:true})) {
    const filename = path.join(folder,entry.name);
    if (entry.isDirectory()) {
      for (const [name,data] of await tree(filename)) files.set(entry.name+'/'+name,data);
    } else files.set(entry.name,await readFile(filename));
  }
  return files;
}

async function pick(action,filename) {
  const helper = fileURLToPath(new URL('./windows-folder.ps1',import.meta.url));
  await Promise.all([
    promisify(execFile)('powershell.exe',['-NoProfile','-NonInteractive','-STA','-ExecutionPolicy','Bypass',
      '-File',helper,'-Mode','choose','-Folder',filename,'-OwnerPid',String(instance.pid)],{windowsHide:true,timeout:40000}),
    action.click()
  ]);
}

async function checkInObsidian(vaultFolder) {
  const appData = path.join(dir,'obsidian-roaming'), userData = path.join(appData,'obsidian');
  await mkdir(userData,{recursive:true});
  await writeFile(path.join(userData,'obsidian.json'),JSON.stringify({
    vaults:{'5cb0c43efef70b0e':{path:vaultFolder,ts:Date.now(),open:true}}
  }));
  const server = net.createServer().listen(0,'127.0.0.1');
  await once(server,'listening');
  const port = server.address().port;
  await new Promise(resolve=>server.close(resolve));
  const env = Object.fromEntries(Object.entries(process.env).filter(([key])=>!/^(APPDATA|LOCALAPPDATA|ELECTRON_.+)$/i.test(key)));
  const app = spawn(path.join(process.env.ProgramFiles,'Obsidian','Obsidian.exe'),[
    '--user-data-dir='+userData,'--remote-debugging-address=127.0.0.1','--remote-debugging-port='+port,
    '--disable-background-networking','--disable-component-update'
  ],{cwd:dir,env:{...env,APPDATA:appData,LOCALAPPDATA:path.join(dir,'obsidian-local')},windowsHide:true,stdio:'ignore'});
  const exited=once(app,'exit');
  let browser;
  try {
    for (let i=0;i<50 && !browser;i++) {
      assert.equal(app.exitCode,null);
      try {browser=await chromium.connectOverCDP('http://127.0.0.1:'+port,{timeout:350});}
      catch {await delay(200);}
    }
    assert.ok(browser,'Isolated Obsidian window did not start');
    const context=browser.contexts()[0];
    let page=context.pages().find(p=>p.url().startsWith('app://obsidian.md'));
    for (let i=0;i<60 && !page;i++) {
      await delay(150);
      page=context.pages().find(p=>p.url().startsWith('app://obsidian.md'));
    }
    assert.ok(page,'Obsidian did not open a window for the test vault');
    page.setDefaultTimeout(15000);
    await page.waitForFunction(()=>window.app?.vault?.adapter?.getBasePath?.());
    assert.equal(path.resolve(await page.evaluate(()=>window.app.vault.adapter.getBasePath())),vaultFolder);
    await page.waitForFunction(()=>{
      const {metadataCache,vault}=window.app;
      const home=vault.getAbstractFileByPath('Home.md');
      const cache=home && metadataCache.getFileCache(home);
      return cache?.links?.length && cache?.embeds?.length;
    });
    const resolved=await page.evaluate(async ()=>{
      const {vault,metadataCache,workspace}=window.app, home=vault.getAbstractFileByPath('Home.md');
      const cache=metadataCache.getFileCache(home);
      await workspace.getLeaf(false).openFile(home);
      return [...cache.links,...cache.embeds].map(link=>metadataCache.getFirstLinkpathDest(decodeURIComponent(link.link),home.path)?.path);
    });
    assert.ok(resolved.includes(nested),'Obsidian resolved the wrong same-named note');
    assert.ok(resolved.some(p=>p?.startsWith('_attachments/') && p.endsWith('.png')));
    await page.waitForFunction(()=>Array.from(document.querySelectorAll('.view-content img')).some(img=>img.complete && img.naturalWidth===1));
    await page.screenshot({path:path.join(evidence,'obsidian.png')});
    console.log('Passed: Obsidian opened the exported vault, resolved the nested link and rendered the embedded image.');
  } finally {
    if (app.exitCode===null && app.signalCode===null) app.kill();
    await exited;
    await browser?.close();
  }
}

try {
  await mkdir(evidence,{recursive:true});
  await mkdir(target);
  for (const [relative,data] of seed) {
    const name=path.join(source,relative);
    await mkdir(path.dirname(name),{recursive:true});
    await writeFile(name,data);
  }
  const zipEnv = { ...process.env, VIDERON_QA_EXPORT_ZIP:targetZip };
  function zipCommand(command) {
    execFileSync('powershell.exe',['-NoProfile','-NonInteractive','-Command',
      "$ErrorActionPreference='Stop'\nAdd-Type -AssemblyName System.IO.Compression.FileSystem\n"+command],
    {env:zipEnv,windowsHide:true});
  }
  execFileSync('tar.exe',['-a','-cf',sourceZip,'--options','zip:hdrcharset=UTF-8','-C',dir,path.basename(source)],{windowsHide:true});
  const errors = [];
  instance = await launchDesktop(await buildDesktop(dir),dir,errors);
  const {page} = instance;
  await selectLanguage(page,'en');
  const button = (parent,name) => parent.getByRole('button',{name,exact:true});
  const switcher = page.locator('#workspace-switch');
  async function fromMenu(name) {
    await switcher.click();
    await page.getByRole('menuitem',{name,exact:true}).click();
  }
  for (const [sourceKind,sourceFile,sourceName] of [
    ['ZIP or file…',sourceZip,'Vault backup'],['Notes folder…',source,'Field notebook']
  ]) {
    await fromMenu('Import from Obsidian or files…');
    const dialog = page.getByRole('dialog',{name:'Import notes',exact:true});
    await pick(button(dialog,sourceKind),sourceFile);
    const preview=dialog.getByRole('status');
    await page.waitForFunction(()=>document.querySelector('.note-import-summary')?.textContent?.trim() &&
      !document.querySelector('.note-transfer-choice:disabled'),undefined,{timeout:13000});
    assert.match(await preview.innerText(),/Notes: 3 · Folders: 3 · Images: 1/);
    if (sourceFile===source) await dialog.screenshot({path:path.join(evidence,'desktop-import.png')});
    await button(dialog,'Add to map').click();
    const batch = button(page.locator('#toast'),'Open folder “Import · '+sourceName+'”');
    await batch.waitFor();
    if (sourceFile===sourceZip) {
      await page.locator('#graph').press('Control+z');
      await batch.waitFor({state:'hidden'});
    } else {
      await page.screenshot({path:path.join(evidence,'desktop-map.png')});
      await batch.click();
    }
  }
  for (const [action,destination] of [['Folder for Obsidian…',target],['Save ZIP…',targetZip]]) {
    await fromMenu('Export to Markdown or ZIP…');
    const dialog=page.getByRole('dialog',{name:'Export notes',exact:true});
    const scope=dialog.getByRole('combobox',{name:'What to export',exact:true});
    assert.match(await scope.locator('option:checked').innerText(),/Field notebook/);
    if (destination===target) await dialog.screenshot({path:path.join(evidence,'desktop-export.png')});
    await pick(button(dialog,action),destination);
    await dialog.waitFor({state:'hidden'});
  }
  const [exportName] = await readdir(target);
  const files = await tree(path.join(target,exportName));
  assert.deepEqual([...files.keys()].filter(name=>name.endsWith('.md')).sort(),['Archive/План.md','Home.md',nested]);
  const images = [...files].filter(([name])=>name.endsWith('.png'));
  assert.equal(images.length,1);
  assert.deepEqual(images[0][1],png);
  const restored = parseImportedNotes({
    files:[...files].filter(([name])=>name.endsWith('.md')).map(([path,data])=>({path,text:data.toString('utf8')})),
    images:images.map(([path,data])=>({path,src:'data:image/png;base64,'+data.toString('base64')}))
  });
  const home=restored.find(note=>note.path==='Home.md');
  assert.deepEqual(home.links,[nested]);
  assert.deepEqual(restored.find(note=>note.path===nested).links,['Home.md']);
  assert.ok(home.body.some(block=>block.type==='image' && block.src.endsWith(png.toString('base64'))));
  const unpacked=path.join(dir,'unzipped');
  zipEnv.VIDERON_QA_UNPACKED=unpacked;
  zipCommand('[IO.Compression.ZipFile]::ExtractToDirectory($env:VIDERON_QA_EXPORT_ZIP,$env:VIDERON_QA_UNPACKED)');
  assert.deepEqual(await tree(unpacked),files);
  for (const [name,data] of seed)
    assert.deepEqual(await readFile(path.join(source,name)),Buffer.from(data));
  assert.deepEqual(errors,[]);
  console.log('Passed: wrapped vault ZIP and folder import, map discovery, scoped Markdown and ZIP export, duplicate titles, linked notes and exact PNG bytes.');
  if (process.argv.includes('--obsidian')) await checkInObsidian(path.join(target,exportName));
} catch (error) {
  if (instance) {
    console.error('Isolated transfer dialog:',await instance.page.getByRole('dialog').allTextContents());
    await instance.page.screenshot({path:path.join(evidence,'desktop-error.png')}).catch(()=>{});
  }
  throw error;
} finally {
  await instance?.stop();
  const resolved=await realpath(dir);
  assert.equal(path.dirname(resolved),temp);
  assert.ok(path.basename(resolved).startsWith('videron-note-transfer-'));
  await rm(resolved,{recursive:true,force:true,maxRetries:20,retryDelay:300});
}
