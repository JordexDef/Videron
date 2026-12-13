import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict'

export const vaultFormCases={
  async 'workspace.password-form'({page}) {
    for (const [theme,language] of [['light','en'],['dark','ru']]) {
      await page.emulateMedia({colorScheme:theme})
      await selectLanguage(page,language)
      const sample='form-fixture-'+theme
      await page.evaluate(async()=>{
        const {openVaultPassword}=await import('./vault-ui.js')
        window.formWrites=0
        void openVaultPassword({mode:'set',scope:'note',onSubmit:async()=>{window.formWrites++}})
      })
      const dialog=page.locator('dialog.vault-dialog')
      const fields=dialog.locator('[data-vault-secret]')
      const first=fields.first(), second=fields.nth(1)
      const toggle=dialog.locator('button[aria-controls]').first()
      await first.fill(sample)
      await toggle.focus();await toggle.press('Space')
      assert.equal(await first.getAttribute('type'),'text')
      assert.equal(await second.getAttribute('type'),'password')
      await second.fill('mismatch')
      assert.equal(await first.getAttribute('type'),'password')
      await second.press('Enter')
      assert.equal(await page.evaluate(()=>window.formWrites),0)
      assert.equal(await second.getAttribute('aria-invalid'),'true')
      assert.equal(await second.getAttribute('aria-errormessage'),await dialog.getByRole('alert').getAttribute('id'))
      assert.equal(await second.evaluate(node=>document.activeElement===node),true)
      await second.fill(sample)
      await second.press('Enter')
      await dialog.waitFor({state:'detached'})
      assert.equal(await page.evaluate(()=>window.formWrites),1)
      await page.evaluate(async()=>{
        const {openVaultPassword}=await import('./vault-ui.js')
        void openVaultPassword({scope:'space',mode:'unlock',onSubmit:()=>new Promise(resolve=>{window.finishFormUnlock=resolve})})
      })
      await first.fill(sample)
      await toggle.click()
      assert.equal(await first.getAttribute('type'),'text')
      await dialog.locator('[type="submit"]').click()
      assert.equal(await first.getAttribute('type'),'password')
      await page.evaluate(async()=>{
        const {interruptVaultDialogs}=await import('./vault-ui.js')
        void interruptVaultDialogs()
      })
      assert.equal(await first.inputValue(),'')
      assert.equal(await dialog.evaluate(node=>node.inert),true)
      await page.evaluate(()=>{window.finishFormUnlock();delete window.finishFormUnlock})
      await dialog.waitFor({state:'detached'})
    }
  }
}
