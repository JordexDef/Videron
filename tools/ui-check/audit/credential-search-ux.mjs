import { selectLanguage } from '../interface-settings.mjs';
import assert from 'node:assert/strict';

export const credentialSearchCases = {
  async 'editor.credential-search-ux'({page,primary}) {
    for (const [theme, language, width] of [['light','en',1024], ['dark','ru',360]]) {
      await page.reload();
      await page.setViewportSize({width:1024,height:660});
      await page.emulateMedia({colorScheme:theme});
      await selectLanguage(page,language);
      await page.setViewportSize({width,height:660});
      await page.waitForFunction(t=>document.documentElement.dataset.theme===t,theme);
      // Start the real editor at the boundary immediately after a successful unlock.
      // Native unlock, persistence, and absence from global search are tested in windows-credentials.
      await page.evaluate(async () => {
        const {openEditor} = await import('/editor.js');
        const entries = Array.from({length:36}, (_,i)=>({
          resource:i===17 || i===30 ? 'Garden' : 'Notes '+i,
          login:i===17 ? 'team' : 'reader'+i,
          password:'sample-only-'+i
        }));
        openEditor({note:{id:'credential-search',title:'Accounts',body:[{type:'credentials',entries},
          {type:'paragraph',runs:[{text:'Contact information'}]}]},
          isProtected:()=>true,onChange:()=>{},onClose:()=>{}});
      });
      const block = page.locator('.ve-credentials');
      const visible = block.locator('.ve-credential-entry:visible');
      const search = block.getByRole('searchbox');
      const clear = block.getByRole('button',{name:language==='ru'?'Сбросить поиск':'Clear search',exact:true});
      const count = block.locator('.ve-credential-match-count');
      const hits = n=>language==='ru' ? n+' из 36' : n+' of 36';
      const scroller = page.locator('.ve-scroll');
      await scroller.evaluate(n=>{n.scrollTop=0});
      assert.equal(await visible.count(),36);
      const reachable = el => el.evaluate(n=>{
        const b=n.getBoundingClientRect();
        return n.contains(document.elementFromPoint(b.x+b.width/2,b.y+b.height/2));
      });
      assert.ok(await reachable(search),'Search is visible at the first row of a long block');
      const covered = await visible.locator('[data-credential-field=resource]').evaluateAll(async fields=>{
        for (const field of fields) {
          field.focus();
          await new Promise(resolve=>requestAnimationFrame(resolve));
          const b=field.getBoundingClientRect();
          if (field!==document.elementFromPoint(b.x+b.width/2,b.y+b.height/2)) return true;
        }
        return false;
      });
      assert.equal(covered,false,'The sticky footer keeps focused fields in view throughout the block');
      await visible.first().locator('[data-credential-field=password]').press(primary+'+f');
      assert.ok(await search.evaluate(n=>n===document.activeElement));
      assert.equal(await search.inputValue(),'','Searching from a password must never prefill its value');
      assert.equal(await page.locator('.note-find:visible').count(),0);
      await search.fill('  GARDEN  tEaM  ');
      assert.equal(await visible.count(),1);
      assert.equal(await count.textContent(),hits(1));
      assert.equal(await visible.locator('[data-credential-field=login]').inputValue(),'team');
      await search.press('Enter');
      assert.ok(await visible.locator('[data-credential-field=resource]').evaluate(n=>n===document.activeElement));
      await page.keyboard.press(primary+'+f');
      await search.fill('sample-only-17');
      assert.equal(await visible.count(),0,'A password never matches this filter');
      assert.ok(await block.locator('.ve-credential-empty').isVisible());
      assert.equal(await count.textContent(),hits(0));
      await clear.click();
      assert.ok(await search.evaluate(n=>n===document.activeElement));
      assert.equal(await visible.count(),36);
      await search.fill('garden');
      assert.equal(await count.textContent(),hits(2));
      const login = visible.first().locator('[data-credential-field=login]');
      await login.fill('work');
      await search.fill('work garden');
      assert.equal(await visible.count(),1);
      await search.press('Escape');
      assert.ok(await search.evaluate(n=>n===document.activeElement));
      assert.equal(await visible.count(),36);
      await scroller.evaluate(n=>{n.scrollTop=n.scrollHeight});
      assert.ok(await reachable(visible.last().locator('[data-credential-field=password]')),
        'The toolbar leaves the last row accessible');
      assert.ok(await block.evaluate(n=>n.scrollWidth<=n.clientWidth+1),'The footer fits the available width');
      const paragraph = page.locator('.ve-content .ve-text').last();
      await paragraph.press(primary+'+f');
      const ordinaryFind = page.locator('.note-find:visible');
      await ordinaryFind.waitFor();
      await page.keyboard.press('Escape');
      await visible.last().locator('[data-credential-field=login]').press(primary==='Meta'?'Meta+Alt+f':'Control+h');
      await ordinaryFind.waitFor();
    }
  }
};
