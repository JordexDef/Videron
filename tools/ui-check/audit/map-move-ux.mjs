import assert from 'node:assert/strict';

export const mapMoveCases = {
  async 'map.drag-destinations'({page, seed, primary}) {
    const note = (id, x, y, areaId, slot=null) => ({
      id, title:id, x, y, areaId, slot, pinned:true, body:[], plain:'', links:[], tags:[]
    });
    const moving = ['One', 'Two'];
    const initial = [
      note('One',-270,-45,'Source'), note('Two',-215,-45,'Source'), note('Home',-240,30,'Source'),
      note('Child resident',-30,-35,'Child'), note('Parent resident',40,50,'Parent'),
      note('Grid resident',190,35,'Grid',0)
    ];
    const areas = [
      {id:'Source',name:'Source'}, {id:'Parent',name:'Parent'},
      {id:'Child',name:'Child',parentId:'Parent'},
      {id:'Grid',name:'Grid',grid:{rows:1,cols:3,x:190,y:35,spacing:74}}
    ].map(area=>({...area,color:'#8794be'}));
    for (const scheme of ['light','dark']) {
      await page.emulateMedia({colorScheme:scheme});
      await seed({notes:initial,areas});
      await page.waitForFunction(s=>document.documentElement.dataset.theme === s,scheme);
      const graph=page.locator('#graph'), hint=page.locator('.map-drop-hint');
      const view=await graph.boundingBox();
      const pointer=(x,y)=>page.mouse.move(view.x+view.width/2+x,view.y+view.height/2+y,{steps:5});
      const state=records=>Promise.all(records.map(({id,x,y,areaId,slot})=>
        page.waitForFunction(expected=>{
          const lib=JSON.parse(localStorage.getItem('videron.library.v1'));
          const n=lib.spaces.personal.notes.find(n=>n.id===expected.id);
          return n.areaId===expected.areaId && (n.slot??null)===expected.slot &&
            Math.abs(n.x-expected.x)<.1 && Math.abs(n.y-expected.y)<.1;
        },{id,x,y,areaId,slot})
      ));
      async function selectPair(){
        await pointer(-270,-45);await page.mouse.down();await page.mouse.up();
        await page.keyboard.down('Shift');
        await pointer(-215,-45);await page.mouse.down();await page.mouse.up();
        await page.keyboard.up('Shift');
        await pointer(-270,-45);await page.mouse.down();
      }
      const pair=initial.filter(n=>moving.includes(n.id));
      await selectPair();
      await pointer(-30,-30);
      await hint.filter({hasText:'Child'}).waitFor();
      await state(pair);
      assert.equal(await hint.evaluate(n=>getComputedStyle(n).pointerEvents),'none');
      await page.mouse.up();
      await state([note('One',-30,-30,'Child'),note('Two',25,-30,'Child')]);
      await page.keyboard.press(primary+'+z');
      await state(pair);

      await selectPair();
      await pointer(-30,-30);
      await pointer(264,35);
      await hint.filter({hasText:/Grid.*seat 2.*2 selected/i}).waitFor();
      await page.mouse.up();
      const seated=[note('One',264,35,'Grid',1),note('Two',338,35,'Grid',2)];
      await state(seated);
      await pointer(-240,30);await page.mouse.down();await pointer(190,35);
      await hint.filter({hasText:/not enough seats/i}).waitFor();
      await page.mouse.up();
      await hint.waitFor({state:'hidden'});
      await state([initial[2],initial[5],...seated]);
      await page.keyboard.press(primary+'+z');
      await state(pair);

      // Crossing a folder on the way to the edge of the map must not commit it.
      async function dragOutside(){
        await pointer(-270,-45);await page.mouse.down();await page.mouse.up();
        await page.mouse.down();await pointer(-30,-30);await pointer(view.width/2-5,view.height/2-5);
        await hint.filter({hasText:/top level/i}).waitFor();
        const bounds=await hint.boundingBox();
        assert.ok(bounds.x>=view.x && bounds.x+bounds.width<=view.x+view.width);
        assert.ok(bounds.y>=view.y && bounds.y+bounds.height<=view.y+view.height);
      }
      await dragOutside();
      await page.keyboard.press('Escape');await page.mouse.up();
      await hint.waitFor({state:'hidden'});await state(pair);
      await dragOutside();await page.mouse.up();
      await state([note('One',view.width/2-5,view.height/2-5,null),initial[1]]);
      await page.keyboard.press(primary+'+z');await state(pair);
    }
  }
};
