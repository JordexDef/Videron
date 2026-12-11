import assert from 'node:assert/strict'

export async function pythonTerminal({page,seed,openNote,primary}) {
  const source = 'print(input())'
  await seed({areas:[],notes:[{id:'script',title:'Greeting.py',type:'data',dataText:source,dataLanguage:'python',
    body:[],tags:[],links:[],plain:source,x:0,y:0}]})
  await openNote('script')
  const panel = page.getByRole('region',{name:'Python terminal',exact:true})
  const button = name=>page.getByRole('button',{name,exact:true})
  const run = button('Run Python')
  assert.equal(await panel.isVisible(),false)
  await run.click()
  await panel.getByText('Open Videron on your desktop to run Python.').waitFor()
  await button('Close terminal').click()
  await page.evaluate(()=>{
    const listeners = new Set()
    const fixture = window.pythonFixture = {runs:[],stops:[],lines:[],emit(event){for (const listener of listeners) listener(event)}}
    window.runtime = {EventsOn(name,callback) {
      if (name!=='videron:python-terminal') throw Error('Wrong event name')
      listeners.add(callback); return ()=>listeners.delete(callback)
    }}
    window.go = {main:{App:{
      async StartPythonScript(id,text) {
        fixture.runs.push({id,text})
        fixture.emit({id,kind:'stdout',text:'Name? '})
      },
      async WritePythonInput(id,line) {
        fixture.lines.push(line)
        fixture.emit({id,kind:'stdout',text:'Hello '+line+'\n'})
        fixture.emit({id,kind:'stderr',text:'<exception>'})
        fixture.emit({id,kind:'exit',code:3})
      },
      async StopPythonScript(id) {fixture.stops.push(id); fixture.emit({id,kind:'stopped'})}
    }}}
  })
  await page.locator('.cm-content').press(primary+'+Enter')
  const input = panel.getByRole('textbox',{name:'Input for the script'})
  await input.fill('Ира'); await input.press('Enter')
  await panel.getByText('Exit code: 3').waitFor()
  assert.equal(await panel.getByLabel('Script output').textContent(),'Name? Ира\nHello Ира\n<exception>')
  assert.equal(await panel.locator('[data-stream=stderr] > *').count(),0)
  await button('Clear output').click()
  assert.equal(await panel.getByLabel('Script output').textContent(),'')
  await run.click()
  await input.waitFor()
  const transcript = await page.evaluate(()=>{
    const fix=window.pythonFixture,id=fix.runs.at(-1).id
    fix.emit({id,kind:'stdout',text:'discard-me'+'📄'.repeat(270000)+' recent end'})
    fix.emit({id,kind:'stderr',text:' final warning'})
    const value=document.querySelector('.vd-terminal-output').textContent
    return {bytes:new TextEncoder().encode(value).length,end:value.endsWith(' recent end final warning'),
      lost:value.includes('discard-me'),broken:value.includes('�')}
  })
  assert(transcript.bytes <= 1048576 && transcript.bytes >= 1048576-65536)
  assert.deepEqual([transcript.end,transcript.lost,transcript.broken],[true,false,false])
  const omitted=panel.getByText('Showing the latest output',{exact:true})
  await omitted.waitFor()
  await button('Clear output').click()
  assert.equal(await omitted.isVisible(),false)
  await page.evaluate(()=>{
    const fix=window.pythonFixture,id=fix.runs.at(-1).id
    fix.emit({id,kind:'stdout',text:'before gap'})
    fix.emit({id,kind:'truncated'})
    fix.emit({id,kind:'stdout',text:'after gap'})
  })
  await omitted.waitFor()
  assert.equal(await panel.getByLabel('Script output').textContent(),'after gap')
  assert(await input.isEnabled())
  await button('Stop').click()
  await panel.getByText('Stopped',{exact:true}).waitFor()
  await page.emulateMedia({colorScheme:'dark'})
  await run.click()
  await input.waitFor()
  await button('Back to map').click()
  await openNote('script')
  assert.equal(await panel.isVisible(),false)
  const result = await page.evaluate(()=>({
    runs:window.pythonFixture.runs,stops:window.pythonFixture.stops,lines:window.pythonFixture.lines
  }))
  assert.deepEqual(result.runs.map(r=>r.text),[source,source,source])
  assert.equal(new Set(result.runs.map(r=>r.id)).size,3)
  assert.deepEqual(result.stops,result.runs.slice(1).map(r=>r.id))
  assert.deepEqual(result.lines,['Ира'])
  await page.getByRole('combobox',{name:'Data format'}).selectOption('json')
  assert.equal(await run.isVisible(),false)
}
