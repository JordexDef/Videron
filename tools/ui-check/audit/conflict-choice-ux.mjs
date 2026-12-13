import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict'

// Exercise the real chooser with a batch containing both edits and a deletion.
// The two-client audit covers the subsequent write and delivery to the peer.
export const conflictChoiceUXCases={
  async 'workspace.conflict-choice-ux'({page}) {
    const note=(id,title,text)=>({id,title,plain:text,body:[{type:'paragraph',runs:[{text}]}],modified:1736502000000})
    const first={key:'note:one',kind:'note',id:'one',local:note('one','Shipment','Friday'),remote:note('one','Shipment','Monday')}
    const second={key:'note:two',kind:'note',id:'two',local:note('two','Estimate','New amount'),remote:null}
    for (const [theme,language,width] of [['light','en',1050],['dark','ru',360]]) {
      await page.setViewportSize({width:1050,height:740})
      await selectLanguage(page,language)
      await page.emulateMedia({colorScheme:theme})
      await page.setViewportSize({width,height:700})
      const ru=language==='ru'
      await page.evaluate(()=>{window.qaConflictDraft={}})
      async function show(conflicts) {
        await page.evaluate(async conflicts=>{
          const {openWorkspaceConflicts}=await import('/workspace-conflicts.js')
          const roots={idea:{id:'idea',title:'Release'},locked:{id:'locked',sealed:'envelope'}}
          window.qaConflictAnswer=openWorkspaceConflicts({spaceName:'Operations',conflicts,draft:window.qaConflictDraft,getNote:id=>roots[id]})
        },conflicts)
      }
      const dialog=page.locator('.workspace-conflicts')
      const local=dialog.getByRole('radio',{name:ru?'Этот компьютер':'This computer',exact:true})
      const remote=dialog.getByRole('radio',{name:ru?'Из общего пространства':'From the shared space',exact:true})
      const action=dialog.locator('footer .primary')
      const next=dialog.getByRole('button',{name:ru?'Далее':'Next',exact:true})
      const back=dialog.getByRole('button',{name:ru?'Назад':'Back',exact:true})
      const result=()=>page.evaluate(()=>window.qaConflictAnswer)
      await show([first,second])
      assert.equal(await dialog.locator('input:checked').count(),0)
      assert.ok(await next.isDisabled())
      await remote.check();await next.click()
      assert.ok(await local.evaluate(el=>document.activeElement===el))
      assert.ok(await action.isDisabled())
      await local.press('Space');await local.press('ArrowRight')
      assert.ok(await remote.isChecked())
      await back.click();assert.ok(await remote.isChecked())
      await next.click();assert.ok(await remote.isChecked())
      await page.keyboard.press('Escape')
      assert.equal(await result(),null)
      const draft=await page.evaluate(()=>window.qaConflictDraft)
      assert.deepEqual(draft,{deferred:true,index:1,choices:{'note:one':'remote','note:two':'remote'}})
      await show([first,second])
      assert.ok(await remote.isChecked())
      assert.match(await dialog.locator('.conflict-outcome').textContent(),ru?/удалению.*1/:/deletions.*1/)
      await action.click()
      assert.deepEqual(await result(),{'note:one':'remote','note:two':'remote'})
      await page.evaluate(()=>{window.qaConflictDraft={}})
      await show([second])
      assert.ok(await action.isDisabled())
      await remote.check()
      assert.equal(await action.innerText(),ru?'Удалить заметку':'Delete note')
      assert.match(await dialog.locator('.conflict-outcome').innerText(),ru?/удалена на всех устройствах/:/delete this note on all devices/)
      assert.ok(await dialog.evaluate(el=>el.scrollWidth<=el.clientWidth))
      await local.check()
      assert.equal(await action.innerText(),ru?'Оставить локальную версию':'Keep local version')
      await action.click();assert.deepEqual(await result(),{'note:two':'local'})
      const board=(x,value)=>({version:1,elements:[
        {id:'budget',type:'table',name:'Budget',rows:2,cols:2,x:0,y:0,w:200,h:100,cells:{A1:'Unchanged label',B2:value}},
        {id:'shape',type:'rect',x,y:45,w:50,h:30,label:'Stage'},
        {id:'frame',type:'text',x:200,y:90,w:100,h:60,body:[{type:'credentials',entries:[{login:'Secret canary'}]}]}
      ]})
      for (const embedded of [false,true]) {
        const withBoard=(x,value)=>embedded
          ? {id:'canvas',title:'Budget',body:[{type:'drawing',board:board(x,value)}]}
          : {id:'canvas',title:'Budget',type:'canvas',board:board(x,value)}
        await show([{key:'note:canvas',id:'canvas',kind:'note',local:withBoard(35,'=2*5'),remote:withBoard(50,'=3*5')}])
        const panes=dialog.locator('.conflict-body')
        for(const [i,x,formula] of [[0,35,'=2*5'],[1,50,'=3*5']]){
          const pane=panes.nth(i),rows=pane.locator('.conflict-board-differences p')
          assert.equal(await rows.count(),2)
          assert.ok(await rows.filter({hasText:'Budget · B2'}).getByText(formula,{exact:true}).isVisible())
          assert.ok(await rows.filter({hasText:ru?'Положение':'Position'}).getByText(x+', 45',{exact:true}).isVisible())
          assert.doesNotMatch(await pane.innerText(),/Unchanged label|Secret canary/)
          await pane.getByText(ru?'Весь холст':'Full canvas',{exact:true}).click()
          await pane.locator('summary').filter({hasText:'Budget · 2 × 2'}).click()
          await pane.locator('pre').filter({hasText:/A1\s+Unchanged label/}).waitFor({state:'visible'})
          assert.doesNotMatch(await pane.innerText(),/Secret canary/)
        }
        await local.check();await action.click();assert.deepEqual(await result(),{'note:canvas':'local'})
      }
      const base=board(35,'=2*5'),[table,shape,text]=base.elements
      const reordered={...base,elements:[shape,table,text]}
      const asCanvas=board=>({id:'layers',title:'Layers',type:'canvas',board})
      const layerConflict=remote=>({id:'layers',key:'note:layers',kind:'note',local:asCanvas(base),remote:asCanvas(remote)})
      await show([layerConflict(reordered)])
      const rows=dialog.locator('.conflict-board-differences p')
      assert.equal(await rows.count(),2)
      assert.ok(await rows.nth(0).getByText('Budget',{exact:true}).isVisible())
      assert.match(await rows.nth(1).innerText(),/Stage/)
      await page.keyboard.press('Escape');await result()
      const taskVersion=(status,result,weight,rootId)=>({...note('task','Ship release','Same instructions'),
        agentTask:{rootId,key:'ship',status,result,weight}})
      const taskConflict=rootId=>({key:'note:task',kind:'note',id:'task',
        local:taskVersion('working','In review',1,rootId),remote:taskVersion('done','Shipped',3,rootId)})
      await show([taskConflict('idea')])
      for(const [index,status,weight,outcome] of [[0,ru?'В работе':'In progress','1','In review'],[1,ru?'Готово':'Done','3','Shipped']]){
        const changes=dialog.getByRole('region').nth(index).locator('.conflict-task-differences mark')
        assert.deepEqual(await changes.allTextContents(),[status,weight,outcome])
      }
      await remote.check();await action.click();assert.deepEqual(await result(),{'note:task':'remote'})
      for(const hidden of ['locked','missing']){
        await show([taskConflict(hidden)])
        assert.equal(await dialog.locator('.conflict-task-differences').count(),0)
        assert.doesNotMatch(await dialog.innerText(),/In review|Shipped/)
        await page.keyboard.press('Escape');await result()
      }
      const inserted={elements:[{id:'new',type:'ellipse',x:10,y:15},...base.elements]}
      await show([layerConflict(inserted)])
      assert.equal(await rows.count(),2)
      assert.doesNotMatch(await dialog.innerText(),/Layer order|Порядок слоёв/)
      await page.keyboard.press('Escape');await result()
    }
  }
}
