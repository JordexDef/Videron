import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';

const group='20000000-0000-4000-8000-000000000001';
const button=(root,name)=>root.getByRole('button',{name,exact:true});
const region=(page,name)=>page.getByRole('region',{name,exact:true});

export function spatialFolderFixture(){
  const note=(id,title,x,y,extra)=>({id,title,x,y,pinned:true,body:[],plain:'',tags:[],links:[],created:1,modified:1,...extra});
  return {
    areas:[
      {id:'desk',name:'Desk',mapStyle:'folder',anchor:{x:50,y:0},color:'#8295b1'},
      {id:'shelf',name:'Shelf',mapStyle:'folder',parentId:'desk',anchor:{x:300,y:-140},color:'#b09582'}
    ],
    notes:[
      note('memo','Plan',-215,-65,{mapGroupId:group}),
      note('script','Run.py',-135,-55,{type:'data',dataText:'print("done")',dataLanguage:'python',mapGroupId:group}),
      note('loose','Scratch',-140,110,{areaId:'desk'})
    ],
    mapInk:[{id:'frame',type:'rect',x:-255,y:-108,w:160,h:98,lineWidth:3,stroke:'#df6318',mapGroupId:group}]
  };
}

async function box(locator){
  await locator.waitFor({state:'visible'});
  const until=Date.now()+1500;
  for(;;){
    const b=await locator.boundingBox();
    if(b?.width && b.height)return b;
    if(Date.now()>=until)assert.fail('The visible folder item has no rendered bounds: '+locator);
    await delay(32);
  }
}
async function center(locator){
  const b=await box(locator);return {x:b.x+b.width/2,y:b.y+b.height/2};
}
async function framePoint(panel){
  const b=await box(panel.locator('[data-ink-id="frame"]').first());
  return {x:b.x+b.width/2,y:b.y+1};
}
async function move(p,a,b){
  await p.mouse.move(a.x,a.y);await p.mouse.down();
  await p.mouse.move(b.x,b.y,{steps:14});await p.mouse.up();
}

function assertMembers(space,owner){
  const [memo,script]=['memo','script'].map(id=>space.notes.find(n=>n.id===id));
  const frame=space.mapInk.find(i=>i.id==='frame');
  for(const item of [memo,script,frame]){
    assert.equal(item.areaId??null,owner);
    assert.equal(item.mapGroupId,group);
  }
  assert.ok(Math.abs((memo.x-frame.x)-40)<0.01 && Math.abs((memo.y-frame.y)-43)<0.01);
  assert.ok(Math.abs((script.x-frame.x)-120)<0.01 && Math.abs((script.y-frame.y)-53)<0.01);
  assert.equal(script.dataText,'print("done")');
  return frame;
}
async function eventually(read,assertion){
  const until=Date.now()+5500;
  for(;;){
    const space=await read();
    try {assertion(space);return space}
    catch(error){if(Date.now()>=until)throw error;await delay(60)}
  }
}
const near=(a,b,tolerance=1)=>assert.ok(Math.abs(a-b)<=tolerance,`Expected ${a} within ${tolerance} of ${b}`);

// readSpace is also supplied by the isolated Windows client. That path reads
// the saved catalog from disk instead of browser storage.
export async function exerciseSpatialFolder({page:p,primary,readSpace,reopen}){
  const graph=p.locator('#graph'),marker=button(p,'Open folder “Desk”');
  const desk=region(p,'Desk'), shelf=region(p,'Shelf');
  const graphCenter=await center(graph);
  const from={x:graphCenter.x-175,y:graphCenter.y-108};
  const saved=check=>eventually(readSpace,check);
  const undo=async (target)=>{await target.focus();await p.keyboard.press(primary+'+z')};

  await move(p,from,await center(marker));await saved(s=>assertMembers(s,'desk'));
  await undo(graph);await saved(s=>{
    const f=assertMembers(s,null);assert.equal(f.x,-255);assert.equal(f.y,-108);
  });
  await marker.click();
  await desk.evaluate(el=>Promise.all(el.getAnimations().map(anim=>anim.finished.catch(()=>{}))));
  await desk.locator('[data-folder-view="map"]').click();
  const surface=desk.locator('.map-folder-items'), vb=await box(surface);
  const destination={x:vb.x+vb.width*.49,y:vb.y+vb.height*.48};
  // Use an exposed point on the frame even when the folder covers the right
  // portion of the main map. Keep that grip under the pointer after crossing.
  const grip={x:graphCenter.x-231,y:from.y};
  assert.ok(await p.evaluate(({x,y})=>document.elementFromPoint(x,y)?.id==='graph',grip));
  await move(p,grip,destination);await saved(s=>assertMembers(s,'desk'));
  const script=button(desk,'Run.py'), memo=button(desk,'Plan'), loose=button(desk,'Scratch');
  const separation=async()=>(await center(script)).x-(await center(memo)).x;
  const initialSpan=await separation(),markerPosition=await center(marker),anchor=await center(memo);
  // The SVG hit target extends beyond its visible stroke. Recover the exact
  // geometry from the note centres and their unchanged offsets instead.
  near(anchor.x-16*initialSpan/80,destination.x,1.5);near(anchor.y-43*initialSpan/80,destination.y,1.5);
  await p.mouse.move(anchor.x,anchor.y);await p.mouse.wheel(0,-160);
  await eventually(separation,n=>assert.ok(n>initialSpan*1.08));
  const zoomed=await center(memo);
  near(zoomed.x,anchor.x,2);near(zoomed.y,anchor.y,2);
  await p.mouse.down({button:'middle'});await p.mouse.move(anchor.x+18,anchor.y+12,{steps:5});await p.mouse.up({button:'middle'});
  const panned=await center(memo);
  near(panned.x,zoomed.x+18,2);near(panned.y,zoomed.y+12,2);
  const mainPosition=await center(marker);
  near(mainPosition.x,markerPosition.x,0.1);near(mainPosition.y,markerPosition.y,0.1);
  await button(desk,'Fit folder contents').click();
  const scale=(await separation())/80;
  assert.ok(scale>0);
  const original=await readSpace(), frame=assertMembers(original,'desk');
  const start=await framePoint(desk),delta={x:22,y:16};
  await move(p,start,{x:start.x+delta.x,y:start.y+delta.y});
  await saved(s=>{
    const f=assertMembers(s,'desk');near((f.x-frame.x)*scale,delta.x);near((f.y-frame.y)*scale,delta.y);
    assert.deepEqual(s.notes.find(n=>n.id==='loose'),original.notes.find(n=>n.id==='loose'));
  });
  await undo(desk);await saved(s=>{const f=assertMembers(s,'desk');near(f.x,frame.x,0.01);near(f.y,frame.y,0.01)});

  const l=await center(loose), old=original.notes.find(n=>n.id==='loose');
  await move(p,l,{x:l.x+26,y:l.y-20});
  const moved=await saved(s=>{
    const n=s.notes.find(n=>n.id==='loose');near((n.x-old.x)*scale,26);near((n.y-old.y)*scale,-20);
    assert.equal(n.areaId,'desk');assertMembers(s,'desk');
  });
  const child=button(desk,'Shelf');
  await move(p,await framePoint(desk),await center(child));await saved(s=>assertMembers(s,'shelf'));
  await memo.waitFor({state:'hidden'});await child.click();
  await framePoint(shelf);
  await button(shelf,'Run.py').click();await p.locator('.cm-content').filter({hasText:'print("done")'}).waitFor();
  await button(p,'Back to folder').click();await shelf.waitFor();
  const b=await box(graph), panel=await box(shelf);
  const outside=[{x:b.x+24,y:b.y+b.height*.62},{x:b.x+b.width-24,y:b.y+b.height*.62},
    {x:b.x+b.width/2,y:b.y+b.height-40}].find(pt=>pt.x<panel.x||pt.x>panel.x+panel.width||pt.y<panel.y||pt.y>panel.y+panel.height);
  assert.ok(outside,'The folder leaves a visible drop destination on the main map');
  await move(p,await framePoint(shelf),outside);
  await saved(s=>assertMembers(s,null));
  await undo(shelf);const beforeReopen=await saved(s=>assertMembers(s,'shelf'));
  await reopen();await marker.click();await child.click();
  await framePoint(shelf);await button(shelf,'Run.py').waitFor();
  const restored=await readSpace(), f=assertMembers(restored,'shelf'), oldFrame=assertMembers(beforeReopen,'shelf');
  near(f.x,oldFrame.x,0.01);near(f.y,oldFrame.y,0.01);
  const looseAfter=restored.notes.find(n=>n.id==='loose'),looseBefore=moved.notes.find(n=>n.id==='loose');
  near(looseAfter.x,looseBefore.x,0.01);near(looseAfter.y,looseBefore.y,0.01);
}

export async function spatialFolderCase({page,seed,primary}){
  for(const theme of ['dark','light']){
    await page.emulateMedia({colorScheme:theme,reducedMotion:'reduce'});await page.setViewportSize({width:1280,height:820});
    await seed(spatialFolderFixture());
    await exerciseSpatialFolder({page,primary,readSpace:()=>page.evaluate(()=>JSON.parse(localStorage.getItem('videron.library.v1')).spaces.personal),reopen:()=>page.reload()});
  }
}

export async function folderTabsCase({page,seed}){
  const marker=button(page,'Open folder “Desk”'),desk=region(page,'Desk');
  const header=desk.getByRole('heading',{name:'Desk'});
  const folderTab=page.locator('.note-tab[data-folder-id="desk"]');
  const noteTab=page.locator('.note-tab[data-note-id="loose"]');
  for(const colorScheme of ['dark','light']){
    await page.emulateMedia({colorScheme,reducedMotion:'reduce'});
    await seed(spatialFolderFixture());
    await marker.click();
    const start=await center(header),initial=await box(desk);
    await move(page,start,{x:start.x-180,y:start.y+44});
    const floating=await box(desk);
    near(floating.x,initial.x-180);near(floating.y,initial.y+44);

    const grip=await center(header);
    await page.mouse.move(grip.x,grip.y);await page.mouse.down();
    await page.mouse.move(grip.x-40,grip.y+36,{steps:4});
    await page.keyboard.press('Escape');await page.mouse.up();
    const canceled=await box(desk);
    near(canceled.x,floating.x);near(canceled.y,floating.y);

    await page.mouse.move(grip.x,grip.y);await page.mouse.down();
    await page.mouse.move(150,16,{steps:14});
    await page.locator('.folder-tab-target.is-over').waitFor();
    await page.mouse.up();
    await page.locator('.map-folder-panel.is-docked').waitFor();
    await folderTab.locator('.note-tab-open[aria-pressed=true]').waitFor();
    await button(desk,'Scratch').click();
    await noteTab.locator('.note-tab-open[aria-pressed=true]').waitFor();
    await folderTab.locator('.note-tab-open').click();
    await desk.waitFor();
    await folderTab.locator('.note-tab-open[aria-pressed=true]').waitFor();
    await button(desk,'Open over the map').click();
    await folderTab.waitFor({state:'detached'});
    await button(desk,'Open in a tab').click();
    await folderTab.locator('.note-tab-open[aria-pressed=true]').waitFor();
    const tabGrip=await center(folderTab.locator('.note-tab-open')),edge=await box(noteTab);
    await move(page,tabGrip,{x:edge.x+2,y:tabGrip.y});
    assert.equal(await page.locator('#note-tabs .note-tab').first().getAttribute('data-folder-id'),'desk');
    await folderTab.locator('.note-tab-close').click();
    await noteTab.locator('.note-tab-open[aria-pressed=true]').waitFor();
    await button(page,'Back to map').click();
    await marker.click();
    await button(desk,'Scratch').waitFor();
  }
}

export async function folderMixedSelectionCase({page,seed,primary}){
  const fixture=spatialFolderFixture(),desk=region(page,'Desk');
  fixture.areas.push({id:'grid',name:'Grid',parentId:'desk',color:'#8295b1',grid:{cols:1,rows:1,x:80,y:125,spacing:100}});
  const note=(id,title,areaId,x,y,extra)=>({id,title,areaId,x,y,body:[],plain:'',tags:[],links:[],...extra});
  fixture.notes.push(note('nested-note','Nested','shelf',35,-24),note('seated-note','Seated','grid',80,125,{slot:0}));
  fixture.mapInk.push({id:'line',areaId:'desk',type:'rect',x:-75,y:-130,w:65,h:44,stroke:'#8295b1',lineWidth:3});
  await seed(fixture);
  await button(page,'Open folder “Desk”').click();
  const surface=desk.locator('.map-folder-items');
  const shelf=button(desk,'Shelf'),loose=button(desk,'Scratch'),grid=button(desk,'Grid');
  const ink=surface.locator('[data-ink-id="line"]');
  const read=()=>page.evaluate(()=>JSON.parse(localStorage.getItem('videron.library.v1')).spaces.personal);
  const area=(data,id)=>data.areas.find(item=>item.id===id);
  const member=(data,id)=>data.notes.find(item=>item.id===id);
  const stroke=data=>data.mapInk.find(item=>item.id==='line');
  const placement=space=>[area(space,'shelf').anchor,area(space,'grid').grid,
    ...['loose','nested-note','seated-note'].map(id=>member(space,id)),stroke(space)]
    .map(p=>({x:p.x,y:p.y,areaId:p.areaId,slot:p.slot}));
  const before=placement(await read());
  const currently=async()=>await surface.locator('.is-selected').count();
  function unchanged(a,b){
    for(let i=0;i<a.length;i++){near(a[i].x,b[i].x,0.01);near(a[i].y,b[i].y,0.01)}
  }
  async function shiftSelected(delta){
    const from=await center(shelf);
    await move(page,from,{x:from.x+delta.x,y:from.y+delta.y});
  }
  async function undo(){
    await page.keyboard.press(primary+'+z');
    await eventually(read,data=>unchanged(placement(data),before));
  }
  await shelf.click({modifiers:['Shift']});
  await loose.click({modifiers:['Shift']});
  assert.equal(await currently(),2);
  await shiftSelected({x:36,y:24});
  await eventually(read,data=>{
    const after=placement(data),dx=after[0].x-before[0].x,dy=after[0].y-before[0].y;
    assert.ok(dx>10 && dy>10);
    near(after[2].x,before[2].x+dx,0.01);near(after[2].y,before[2].y+dy,0.01);
    unchanged([after[1],...after.slice(3)],[before[1],...before.slice(3)]);
  });
  await undo();
  await page.keyboard.press('Escape');
  assert.equal(await currently(),0);

  const centers=await Promise.all([shelf,loose,grid,ink].map(center));
  const left=Math.min(...centers.map(p=>p.x)),top=Math.min(...centers.map(p=>p.y));
  const right=Math.max(...centers.map(p=>p.x)),bottom=Math.max(...centers.map(p=>p.y));
  await page.keyboard.down('Shift');
  await move(page,{x:left-25,y:top-25},{x:right+25,y:bottom+25});
  await page.keyboard.up('Shift');
  assert.equal(await currently(),4);
  await shiftSelected({x:46,y:26});
  await eventually(read,data=>{
    const after=placement(data),dx=after[0].x-before[0].x,dy=after[0].y-before[0].y;
    assert.ok(dx>10 && dy>10);
    for(const index of [1,2,4,5]){
      near(after[index].x,before[index].x+dx,0.01);near(after[index].y,before[index].y+dy,0.01);
      assert.equal(after[index].areaId,before[index].areaId);
      assert.equal(after[index].slot,before[index].slot);
    }
    assert.equal(area(data,'shelf').parentId,'desk');
    unchanged([after[3]],[before[3]]);
  });
  await undo();
}
