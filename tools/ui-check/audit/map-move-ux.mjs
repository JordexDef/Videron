import assert from 'node:assert/strict';

export const mapMoveCases = {
  async 'map.drag-destinations'({page, seed, primary}) {
    const note = (id, x, y, areaId, slot=null) => ({
      id, title:id, x, y, areaId, slot, pinned:true, body:[], plain:'', links:[], tags:[]
    });
    const moving = ['One', 'Two'];
    const initial = [
      note('One',-335,-45,null), note('Two',-280,-45,null), note('Home',-285,70,null),
      note('Child resident',-30,-35,'Child'), note('Parent resident',40,50,'Parent'),
      note('Grid resident',190,35,'Grid',0)
    ];
    const areas = [
      {id:'Parent',name:'Parent',mapStyle:'folder',anchor:{x:120,y:-160}},
      {id:'Child',name:'Child',parentId:'Parent',mapStyle:'folder',anchor:{x:20,y:-30}},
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
          return (n.areaId??null)===expected.areaId && (n.slot??null)===expected.slot &&
            Math.abs(n.x-expected.x)<.1 && Math.abs(n.y-expected.y)<.1;
        },{id,x,y,areaId,slot})
      ));
      async function selectPair(){
        await pointer(-335,-45);await page.mouse.down();await page.mouse.up();
        await page.keyboard.down('Shift');
        await pointer(-280,-45);await page.mouse.down();await page.mouse.up();
        await page.keyboard.up('Shift');
        await pointer(-335,-45);await page.mouse.down();
      }
      const pair=initial.filter(n=>moving.includes(n.id));
      await page.getByRole('button',{name:'Open folder “Parent”',exact:true}).click();
      const panel=page.getByRole('region',{name:'Parent',exact:true});
      const child=panel.getByRole('button',{name:'Child',exact:true});
      const marker=await child.boundingBox();
      await selectPair();
      await page.mouse.move(marker.x+marker.width/2,marker.y+marker.height/2,{steps:10});
      await child.and(panel.locator('.area-drop-target')).waitFor();
      await state(pair);
      await page.mouse.up();
      await page.waitForFunction(()=>{
        const {notes}=JSON.parse(localStorage.getItem('videron.library.v1')).spaces.personal;
        return ['One','Two'].every(id=>notes.find(n=>n.id===id)?.areaId==='Child');
      });
      await graph.focus();
      await page.keyboard.press(primary+'+z');
      await state(pair);
      await panel.getByRole('button',{name:'Close folder',exact:true}).click();

      await selectPair();
      await pointer(264,35);
      await hint.filter({hasText:/Grid.*seat 2.*2 selected/i}).waitFor();
      await page.mouse.up();
      const seated=[note('One',264,35,'Grid',1),note('Two',338,35,'Grid',2)];
      await state(seated);
      await pointer(-285,70);await page.mouse.down();await pointer(190,35);
      await hint.filter({hasText:/not enough seats/i}).waitFor();
      await page.mouse.up();
      await hint.waitFor({state:'hidden'});
      await state([initial[2],initial[5],...seated]);
      await page.keyboard.press(primary+'+z');
      await state(pair);

      await selectPair();
      await pointer(264,35);
      await hint.filter({hasText:/Grid.*seat 2.*2 selected/i}).waitFor();
      await page.keyboard.press('Escape');await page.mouse.up();
      await hint.waitFor({state:'hidden'});await state(pair);
    }
  }
};
