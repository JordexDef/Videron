import assert from 'node:assert/strict';

const text = value => ({type:'paragraph',runs:[{text:value}]});

export const editorInsertCases = {
  async 'editor.insert-between-blocks'({page, seed, openNote, primary}) {
    const body = [{type:'code',language:'text',text:'intact'},text('Alpha'),text('Omega'),{type:'divider'}];
    const rows = page.locator('.ve-main > .ve-content > *');
    const plus = page.locator('.ve-insert-rail button');
    const item = name => page.getByRole('menuitem',{name,exact:true});
    async function atGap(index) {
      const before = index ? await rows.nth(index-1).boundingBox() : null;
      const after = index < await rows.count() ? await rows.nth(index).boundingBox() : null;
      const y = before && after ? (before.y + before.height + after.y) / 2
        : after ? after.y - 12 : before.y + before.height + 12;
      await page.mouse.move((before ?? after).x + 80,y);
      await page.locator('.ve-insert-rail.ve-insert-visible button').waitFor();
      const handle = await plus.boundingBox();
      await page.mouse.move(handle.x + handle.width/2,handle.y + handle.height/2,{steps:32});
      assert.ok(await plus.evaluate(b => b===document.elementFromPoint(
        b.getBoundingClientRect().x + b.offsetWidth/2, b.getBoundingClientRect().y + b.offsetHeight/2)));
      await plus.click();
    }
    async function rowValues() {
      return rows.evaluateAll(nodes => nodes.map(n => n.querySelector('.ve-code-source')?.value ??
        (n.tagName==='HR' ? '<hr>' : n.matches('[data-note-embed]') ? '<board>' : n.querySelector('img') ? '<image>' : n.textContent)));
    }
    const undo = () => page.keyboard.press(primary+'+z');
    for (const scheme of ['light','dark']) {
      await page.emulateMedia({colorScheme:scheme});
      await seed({notes:[{id:'ins',title:'Insert test',body,plain:'Alpha Omega',tags:[],links:[],x:0,y:0}],areas:[]});
      await openNote('ins');
      await page.waitForFunction(theme => document.documentElement.dataset.theme===theme,scheme);

      await atGap(2);
      await item('Paragraph').click();
      await page.keyboard.insertText('Middle');
      assert.deepEqual(await rowValues(),['intact','Alpha','Middle','Omega','<hr>']);
      await undo();
      assert.deepEqual(await rowValues(),['intact','Alpha','','Omega','<hr>']);
      await undo();
      assert.deepEqual(await rowValues(),['intact','Alpha','Omega','<hr>']);

      // Enter the boundary selector from the keyboard, choose the final boundary,
      // then return to the first one without moving the caret in the note.
      await page.locator('.ve-head-title').focus();
      for (let i=0;i<45 && !await plus.evaluate(b=>b===document.activeElement);i++) await page.keyboard.press('Tab');
      assert.ok(await plus.evaluate(b=>b===document.activeElement),'Boundary selector is in the tab order');
      await page.keyboard.press('End');
      assert.equal(await plus.getAttribute('aria-label'),'Insert after last block');
      await page.keyboard.press('Home');
      await page.keyboard.press('Enter');
      await item('Paragraph').press('Enter');
      await page.keyboard.insertText('Before code');
      assert.deepEqual(await rowValues(),['Before code','intact','Alpha','Omega','<hr>']);

      await atGap(5);
      await item('Paragraph').click();
      await page.keyboard.insertText('After rule');
      await atGap(3);
      await item('Table').click();
      assert.deepEqual(await rowValues(),['Before code','intact','Alpha','<board>','Omega','<hr>','After rule']);
      await atGap(3);
      await item('Horizontal rule').click();
      assert.deepEqual(await rowValues(),['Before code','intact','Alpha','<hr>','<board>','Omega','<hr>','After rule']);
      await page.locator('.vd-editor .ve-head button').first().click();
      await openNote('ins');
      assert.deepEqual(await rowValues(),['Before code','intact','Alpha','<hr>','<board>','Omega','<hr>','After rule']);
      await atGap(2);
      const chooser = page.waitForEvent('filechooser');
      await item('Image').click();
      await (await chooser).setFiles({
        name:'pixel.png', mimeType:'image/png',
        buffer:Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR42mP8/x8AAwMCAO+a41cAAAAASUVORK5CYII=','base64')
      });
      await rows.nth(2).locator('img').waitFor();
      assert.deepEqual((await rowValues()).slice(0,5),['Before code','intact','<image>','Alpha','<hr>']);
      await undo();
      assert.deepEqual(await rowValues(),['Before code','intact','Alpha','<hr>','<board>','Omega','<hr>','After rule']);
    }
  }
};
