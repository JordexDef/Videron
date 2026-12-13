import assert from 'node:assert/strict';

export async function selectLanguage(page,code) {
  const panel=page.locator('.vault-dialog');
  if (!await panel.isVisible()) await page.locator('#settings').click();
  await panel.locator('#language-select').selectOption(code);
  assert.equal(await panel.locator('#language-select').inputValue(),code);
  await panel.locator('.vault-heading button').click();
  await panel.waitFor({state:'hidden'});
}

export async function openExtensions(page) {
  await page.locator('#settings').click();
  await page.locator('#extensions').click();
}
