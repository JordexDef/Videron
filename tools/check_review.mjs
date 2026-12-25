// Optional check in the developer checkout. Opening review.html requires no dependencies.
import {chromium,webkit} from '../../Videron/tools/ui-check/node_modules/playwright-core/index.mjs';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const url=new URL('../review.html',import.meta.url);
const journal=readFileSync(new URL('../docs/port.ru.md',import.meta.url),'utf8');
const entries=Array.from(journal.matchAll(/^- \x60([A-Z]+-\d+)\x60 (.*)$/gm));
const count=entries.length;
const pendingChecks=entries.filter(([, , text])=>/^(?:\*\*)?Частично(?:[. *]|$)/.test(text))
 .map(([,id])=>id).sort();
for(const engine of [chromium,webkit]){
 const browser=await engine.launch({headless:true});
 try {
  for(const width of [1440,390]){
   const page=await browser.newPage({viewport:{width,height:890},colorScheme:'dark'});
   const errors=[];
   page.on('pageerror',e=>errors.push(String(e)));
   page.on('request',req=>{if(!req.url().startsWith('file:')) errors.push(req.url())});
   await page.goto(url.href);
   const visible=()=>page.locator('article li:visible').count();
   const all=await visible();
   assert.ok(all>1400);
   await page.locator('#partial').click();
   const partial=await visible();
   assert.equal(partial,pendingChecks.length);
   const marked=page.locator('article li:visible:has(.progress[data-partial])');
   assert.deepEqual((await marked.evaluateAll(rows=>rows.map(row=>row.id))).sort(),pendingChecks);
   assert.equal(await page.locator('#partial').textContent(),'Частично · '+partial);
   if(pendingChecks.length){
    await page.locator('#query').fill(pendingChecks[0]);
    assert.equal(await visible(),1);
    assert.ok(await page.locator('#'+pendingChecks[0]).isVisible());
   }
   await page.locator('#query').fill('FX-001');
   assert.equal(await visible(),0);
   await page.locator('#prototype').click();
   assert.equal(await visible(),1);
   assert.equal(await page.locator('#FX-001 .progress a').first().getAttribute('href'),'src/session_panel/motion.rs');
   await page.locator('#query').fill('');
   await page.locator('#pending').click();
   assert.equal(await visible(),all-count);
   assert.equal(await page.locator('article li:visible .progress').count(),0);
   await page.locator('#query').fill('STO-038');
   assert.equal(await visible(),0);
   await page.locator('#all').click();
   assert.equal(await visible(),1);
   await page.locator('#query').fill('');
   await page.locator('#prototype').click();
   assert.equal(await visible(),count);
   await page.locator('#query').fill('MAP-075');
   assert.equal(await visible(),1);
   await page.locator('#theme').click();
   assert.equal(await page.locator('html').getAttribute('data-theme'),'light');
   await page.locator('#query').fill('aaaaaaaaaa');
   assert.equal(await visible(),0);
   await page.evaluate(()=>location.hash='HIS-050');
   await page.locator('#HIS-050').waitFor({state:'visible'});
   assert.equal(await visible(),all);
   await page.locator('#prototype').click();
   await page.locator('#reset').click();
   assert.equal(await visible(),all);
   assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));
   assert.deepEqual(errors,[]);
   console.log(engine.name(),width,all,count,'ok');
   await page.close();
  }
 } finally {await browser.close()}
}
