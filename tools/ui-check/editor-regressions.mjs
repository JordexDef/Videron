import assert from 'node:assert/strict'
import {chromium,webkit} from 'playwright-core'
import {serveFrontend} from './serve-frontend.mjs'
import {scriptedPeer} from './audit/workspace-sync.mjs'

// Run with node tools/ui-check/editor-regressions.mjs. Only synthetic notes and
// a simulated offline peer are used. Each case gets its own storage and bridge.
const {origin,close}=await serveFrontend()
const note=(id,title,fields={})=>({id,title,plain:'Base',bodyVersion:1,
  body:[{type:'paragraph',runs:[{text:'Base'}]}],tags:[],links:[],pinned:true,x:id==='draft'?0:220,y:0,...fields})
const sample=type=>({type,...(type==='data'?{dataText:'abc',dataLanguage:'text'}:
  type==='canvas'?{board:{version:1,elements:[]}}:{})})
const open=page=>page.locator('.tree-note-link[data-note-id="draft"]').click()
async function seed(page,fields){
  await page.evaluate(notes=>{
    localStorage.setItem('videron.library.v1',JSON.stringify({version:1,active:'personal',
      spaces:{personal:{notes,areas:[]}},plugins:[],view:{manualLayout:true}}))
  },[note('draft','Draft',fields),note('peer','Neighbour')])
  await page.goto(origin)
  await open(page)
}
async function checkGrid(page,format){
  const sep=format==='tsv'?'\t':','
  const header=['Имя','Город','Возраст'].join(sep)
  const tail=['Иван','Томск','28'].join(sep)
  const source=header+'\r\nАнна\n'+tail
  await seed(page,{type:'data',dataText:source,dataLanguage:format})
  const cell=col=>page.locator('[data-record="1"] [data-column="'+col+'"]')
  const input=page.locator('.vd-grid-input')
  await page.locator('[data-data-view="table"]').click()
  await cell(2).dblclick()
  await input.fill('35')
  await input.press('Enter')
  assert.equal(await cell(0).textContent(),'Анна')
  assert.equal(await cell(1).textContent(),'')
  assert.equal(await cell(2).textContent(),'35')
  await page.keyboard.press('Control+z')
  await page.locator('.vd-grid-root[data-state="ready"]').waitFor()
  assert.equal(await cell(2).textContent(),'')
  await page.keyboard.press('Control+Shift+z')
  await page.locator('.vd-grid-root[data-state="ready"]').waitFor()
  assert.equal(await cell(2).textContent(),'35')
  await cell(1).click()
  await page.keyboard.press('F2')
  const quoted='Край'+sep+' "область"\nлиния'
  await input.fill(quoted)
  await input.press('Tab')
  await page.keyboard.press('Enter')
  await input.fill('cancel')
  await input.press('Escape')
  assert.equal(await cell(2).textContent(),'35')
  await cell(1).dblclick()
  assert.equal(await input.inputValue(),quoted)
  await page.locator('[data-data-view="text"]').click()
  const expected=header+'\r\nАнна'+sep+'"Край'+sep+' ""область""\r\nлиния"'+sep+'35\n'+tail
  await page.getByRole('button',{name:'Back to map',exact:true}).click()
  await page.waitForFunction(()=>JSON.parse(localStorage.getItem('videron.library.v1')).spaces.personal.notes[0].dataText.includes('35'))
  assert.equal(await page.evaluate(()=>JSON.parse(localStorage.getItem('videron.library.v1')).spaces.personal.notes[0].dataText),expected)
}
async function checkUndo(page,type){
  await seed(page,sample(type))
  const title=page.locator('.ve-head-title')
  await title.fill('Changed')
  await page.locator('.ve-details-toggle').click()
  const links=page.getByLabel('Link to a note',{exact:true})
  const rows=page.locator('.ve-connections .ve-connection')
  await links.focus()
  await links.selectOption('peer')
  assert.equal(await rows.count(),1)
  await page.keyboard.press('Control+z')
  assert.equal(await title.inputValue(),'Changed')
  assert.equal(await rows.count(),0)
  await page.keyboard.press('Control+Shift+z')
  assert.equal(await rows.count(),1)
  await rows.locator('button').last().press('Enter')
  assert.equal(await rows.count(),0)
  await page.keyboard.press('Control+z')
  assert.equal(await rows.count(),1)
  if(type==='data'||type==='canvas'){
    await page.getByRole('button',{name:'Back to map',exact:true}).click()
    await open(page)
    await page.locator('.ve-pin').focus()
    await page.keyboard.press('Control+z')
    assert.equal(await rows.count(),0)
    await page.keyboard.press('Control+z')
    assert.equal(await title.inputValue(),'Draft')
  }
}
async function checkPeer(page,type,remove=false) {
  let pending=false
  const peer=await scriptedPeer(page,sample(type),remove ? {
    PrepareFolderMerge:()=>pending?{token:'2:peer',prepared:true,conflicts:[],changedNotes:['peer']}:{token:''},
    CommitFolderMergeChoices:()=>{pending=false;return {head:'2',lists:{notes:{remove:['peer']}}}}
  } : {})
  await open(page)
  // Opening updates the visit counter. A merge will be deferred until this
  // first local revision has actually reached the simulated folder.
  await page.keyboard.press('Control+s')
  const deadline=Date.now()+5000
  while(!peer.record('draft').opens && Date.now()<deadline)await new Promise(resolve=>setTimeout(resolve,20))
  assert.ok(peer.record('draft').opens)
  await page.locator('.ve-details-toggle').click()
  const links=page.getByLabel('Link to a note',{exact:true})
  assert.match(await links.textContent(),/Neighbour/)
  if(remove){
    pending=true
    await page.evaluate(()=>window.dispatchEvent(new Event('online')))
    await page.locator('.tree-note-link[data-note-id="peer"]').waitFor({state:'detached'})
    assert.equal(await links.isDisabled(),true)
    assert.doesNotMatch(await links.textContent(),/Neighbour/)
    await links.evaluate(el=>{
      el.add(new Option('Stale','peer'));el.value='peer';el.dispatchEvent(new Event('change'))
    })
    assert.equal(await page.locator('.ve-connections .ve-connection').count(),0)
    assert.deepEqual(peer.record('draft').links,[])
  }else{
    await peer.publishFields('peer','Peer base',{title:'Renamed remotely'})
    await page.waitForFunction(()=>document.querySelector('.ve-side-links option[value="peer"]')?.textContent==='Renamed remotely')
    assert.doesNotMatch(await links.textContent(),/Neighbour/)
  }
}
try{
  for(const engine of [chromium,webkit])for(const colorScheme of ['light','dark']){
    const browser=await engine.launch()
    try{
      const run=async (name,check)=>{
        const page=await browser.newPage({viewport:{width:1280,height:820},colorScheme,reducedMotion:'reduce'})
        page.setDefaultTimeout(5000)
        const errors=[]
        page.on('pageerror',err=>errors.push(err.message))
        try{
          await page.goto(origin+'/__qa_seed')
          await page.evaluate(()=>localStorage.setItem('videron.interface-language.v1','en'))
          await page.goto(origin)
          await check(page)
          assert.deepEqual(errors,[])
          assert.equal(await page.locator('html').getAttribute('data-theme'),colorScheme)
          console.log(engine.name(),colorScheme,name,'OK')
        }catch(error){
          console.error(engine.name(),colorScheme,name,error,errors)
          process.exitCode=1
        }finally{await page.close()}
      }
      for(const format of ['csv','tsv'])await run(format,p=>checkGrid(p,format))
      for(const type of ['text','data','canvas','quick']){
        await run('undo '+type,p=>checkUndo(p,type))
        await run('remote rename '+type,p=>checkPeer(p,type))
        await run('remote deletion '+type,p=>checkPeer(p,type,true))
      }
    }finally{await browser.close()}
  }
}finally{await close()}
