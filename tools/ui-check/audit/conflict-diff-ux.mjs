import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict'
import {scriptedPeer} from './workspace-sync.mjs'

export const conflictDiffCases={
  async 'workspace.compare-differences'({page}){
    const paragraph=text=>({type:'paragraph',runs:[{text}]})
    const common=Array.from({length:18},(_,i)=>paragraph('Site inspection '+(i+1)))
    const changed=paragraph('Meet on Tuesday with the partners to order red folders.')
    const local=[...common,changed,paragraph('Final instructions')]
    const peer=await scriptedPeer(page,{title:'Field review',body:local,plain:'Local plan'})
    const remote=[paragraph('Bring the plans.'),...common,
      {type:'paragraph',runs:[{text:'Meet on '},{text:'Friday',bold:true},{text:' with the partners to order blue folders.'}]},
      paragraph('Final instructions')]
    const dialog=page.locator('.workspace-conflicts')
    for(const [mode,lang,width] of [['light','en',1000],['dark','ru',360]]){
      await page.emulateMedia({colorScheme:mode})
      await selectLanguage(page,lang)
      await page.setViewportSize({width,height:760})
      if(mode==='light')await peer.publishFields('draft','Original plan',{title:'Field review',plain:'Remote plan',body:remote})
      else await page.locator('#sync-review').click()
      await dialog.waitFor()
      const localSide=dialog.getByRole('region').nth(0),remoteSide=dialog.getByRole('region').nth(1)
      assert.deepEqual(await localSide.locator('mark').allTextContents(),['Tuesday','red'])
      assert.deepEqual(await remoteSide.locator('mark').allTextContents(),['Bring the plans.','Friday','blue'])
      assert.ok(await localSide.locator('.conflict-absent').isVisible())
      for(const side of [localSide,remoteSide]){
        const common=side.locator('.conflict-unchanged')
        assert.ok((await common.innerText()).includes('18'))
        await common.locator('summary').click()
        await side.getByText('Site inspection 12',{exact:true}).waitFor()
        assert.equal(await common.locator('mark').count(),0)
        await common.locator('summary').click()
      }
      assert.equal(await dialog.evaluate(el=>el.scrollWidth>el.clientWidth),false)
      await page.keyboard.press('Escape')
      await dialog.waitFor({state:'hidden'})
      await page.setViewportSize({width:1000,height:760})
    }
  }
}
