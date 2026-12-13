import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict'
import {scriptedPeer} from './workspace-sync.mjs'

export const conflictLaterCases={
  async 'workspace.resume-conflict'({page,openNote,primary}) {
    const peer=await scriptedPeer(page,{},{
      ServerConnection:()=>({address:'https://sync.example.invalid',autoConnect:true}),
      SyncSpaceServer:()=>'revision'
    })
    const chip=page.locator('#sync-review'), status=page.locator('#status')
    const dialog=page.locator('.workspace-conflicts')
    const remoteChoice=dialog.locator('input[value=remote]')
    const field=page.locator('.ve-content .ve-text').first()
    async function switchTo(name) {
      await page.locator('#workspace-switch').click()
      await page.getByRole('menuitemradio',{name,exact:true}).click()
      await page.waitForFunction(value=>document.querySelector('#space-name').textContent===value,name)
    }
    for (const theme of ['light','dark']) {
      const english=theme==='light', base=peer.text('draft')
      const local='My edits '+theme, remote='Changes from the other computer '+theme
      await page.emulateMedia({colorScheme:theme})
      await page.waitForFunction(value=>document.documentElement.dataset.theme===value,theme)
      await selectLanguage(page,english?'en':'ru')
      await openNote('draft')
      await field.fill(local)
      await page.keyboard.press(primary+'+s')
      await peer.publish('draft',base,remote)
      await chip.filter({hasText:english?'Compare versions':'Сравнить версии'}).waitFor()
      assert.equal(await dialog.count(),0,'The conflict must not interrupt typing')
      assert.equal(await field.innerText(),local)
      await chip.click()
      await remoteChoice.check()
      const later=dialog.getByRole('button',{name:english?'Decide later':'Решить позже',exact:true})
      if (english) await page.keyboard.press('Escape')
      else await later.click()
      await chip.waitFor()
      await page.waitForFunction(()=>document.activeElement===document.querySelector('#sync-review'))
      assert.equal(peer.text('draft'),local)
      assert.equal(await status.textContent(),english?'Versions differ':'Версии расходятся')
      await switchTo('Other')
      assert.equal(await chip.isVisible(),false,'A pending decision belongs to its own space')
      assert.equal(await status.getAttribute('data-conflict'),null)
      await switchTo('Shared')
      await chip.waitFor()
      assert.equal(await dialog.count(),0)
      await page.locator('#workspace-status-toggle').click()
      assert.equal(await page.locator('#workspace-status-details').getByText(english?'Saved to server':'Сохранено на сервере',{exact:true}).count(),0)
      await page.locator('#workspace-status-review').click()
      assert.ok(await remoteChoice.isChecked(),'Switching spaces should preserve unfinished choices')
      await later.click()
      await chip.waitFor()
      if (english) {
        await page.reload()
        await chip.waitFor()
        assert.equal(await dialog.count(),0,'Restart should respect the deferred decision')
      } else {
        await openNote('draft')
        await field.fill(local+' after deferral')
        await page.locator('.ve-head button').first().click()
        await chip.waitFor()
      }
      await chip.click()
      await dialog.waitFor()
      assert.equal(await remoteChoice.isChecked(),false,'A fresh session or a changed local version needs a fresh choice')
      assert.equal(peer.text('draft'),english?local:local+' after deferral')
      await remoteChoice.check()
      await dialog.locator('footer .primary').click()
      await page.locator('#toast').filter({hasText:english?'Version choices applied':'Выбор версий применён'}).waitFor()
      assert.equal(peer.text('draft'),remote)
      assert.equal(await chip.isVisible(),false)
    }
  }
}
