import {after,before,describe,it} from 'node:test';
import assert from 'node:assert/strict';
import {chromium,webkit} from 'playwright-core';
import {serveFrontend} from './serve-frontend.mjs';

let host;
before(async()=>{host=await serveFrontend()});
after(()=>host?.close());
const key='videron.library.v1';
const block=text=>({type:'paragraph',runs:[{text}]});
const board={version:2,elements:[
  {id:'sample',type:'rect',x:-100,y:100,w:160,h:90,stroke:'#ce8049',fill:'#92becd',lineWidth:3}
]};
function fixture(){
  const note=(id,title,fields)=>({id,title,areaId:'desk',pinned:false,x:0,y:0,
    created:1,modified:1,links:[],tags:[],body:[],plain:'',...fields});
  return {
    areas:[{id:'desk',mapStyle:'folder',name:'Desk',color:'#7088b8',anchor:{x:90,y:0}}],
    notes:[
      note('visible','Outside',{areaId:null,x:-210,pinned:true,body:[block('On the map')]}),
      note('a','Agenda',{body:[block('Welcome'),block('Tomorrow')]}),
      note('b','Board',{type:'canvas',board}),
      note('c','Clients',{type:'data',dataText:'Name,Price\nTea,12\nCake,15',dataLanguage:'csv'}),
      note('q','Quick',{type:'quick',body:[{...block('Latest'),created:50,id:'e1'},{...block('Earlier'),created:30,id:'e2'}]}),
      note('secret','',{sealed:'fake-encrypted-canary'})
    ]
  };
}
const button=(root,name)=>root.getByRole('button',{name,exact:true});
const card=(p,id)=>p.locator('.folder-note[data-note-id="'+id+'"]');
const look=p=>p.locator('dialog.quick-look[open]');

for(const engine of [chromium,webkit])describe(engine.name(),()=>{
  let browser;
  before(async()=>{browser=await engine.launch()});
  after(()=>browser?.close());
  for(const colorScheme of ['light','dark'])describe(colorScheme,()=>{
    async function start(t,space=fixture()){
      const library={version:1,active:'personal',spaces:{personal:space},plugins:[],view:{manualLayout:true}};
      const p=await browser.newPage({colorScheme,reducedMotion:'reduce',viewport:{width:1360,height:840},
        storageState:{cookies:[],origins:[{origin:host.origin,localStorage:[
          {name:key,value:JSON.stringify(library)}, {name:'videron.interface-language.v1',value:'en'},
          {name:'videron.map-camera.v1.personal',value:JSON.stringify({x:0,y:0,zoom:1})}
        ]}]}});
      const errors=[];
      p.on('pageerror',err=>errors.push(err.message));
      t.after(async()=>{await p.close();assert.deepEqual(errors,[])});
      p.setDefaultTimeout(4500);
      await p.goto(host.origin);
      await p.locator('.map-folder-marker').waitFor();
      return p;
    }

    it('thumbnails, keyboard navigation, privacy, editor and return to the same folder',async t=>{
      const p=await start(t),panel=p.locator('.map-folder-panel');
      await p.locator('.map-folder-marker').click();
      assert.equal(await panel.locator('.tile-preview').count(),0);
      await button(panel,'Increase icon size').click();
      await card(p,'b').locator('canvas.np-board').waitFor();
      assert.match(await card(p,'a').innerText(),/Welcome/);
      assert.match(await card(p,'c').innerText(),/Tea/);
      assert.match(await card(p,'q').innerText(),/Latest/);
      assert.doesNotMatch(await card(p,'q').innerText(),/Earlier/);
      await card(p,'secret').locator('.np-locked').waitFor();
      await card(p,'c').hover();await p.keyboard.press('Space');
      await look(p).locator('.np-table').waitFor();
      await p.keyboard.press('ArrowRight');
      await look(p).locator('.np-locked').waitFor();
      await p.keyboard.press('ArrowRight');
      assert.match(await look(p).innerText(),/Earlier/);
      await p.keyboard.press('ArrowLeft');
      await look(p).locator('.np-locked').waitFor();
      assert.doesNotMatch(await panel.innerHTML()+await look(p).innerHTML(),/fake-encrypted-canary/);
      await p.keyboard.press('Space');
      assert.equal(await look(p).count(),0);
      await card(p,'a').focus();await card(p,'q').hover();await p.keyboard.press('Space');
      assert.match(await look(p).innerText(),/Earlier/);
      await p.keyboard.press('Escape');
      await card(p,'c').focus();
      await card(p,'a').focus();await p.keyboard.press('Space');
      await look(p).getByText('Tomorrow').waitFor();
      await button(look(p),'Open').click();
      await p.locator('.vd-editor').waitFor();
      await p.keyboard.press('Escape');
      await panel.waitFor();
      assert.equal(await look(p).count(),0);
      await button(panel,'Quick Look').click();
      await look(p).waitFor();
      await p.keyboard.press('Escape');
      await button(panel,'Decrease icon size').click();
      assert.equal(await panel.locator('.tile-preview').count(),0);
      await card(p,'a').click();
      await p.locator('.vd-editor').waitFor();
    });

    it('drawing folders default to thumbnails and release off-screen boards',async t=>{
      const data=fixture();
      data.notes=Array.from({length:160},(_,i)=>({...data.notes[2],id:'art'+i,title:'Art '+(i+1),
        type:'text',body:[{type:'drawing',board,presentation:'drawing'}]}));
      const p=await start(t,data);
      await p.locator('.map-folder-marker').click();
      await card(p,'art0').locator('canvas').waitFor();
      assert.ok(await p.locator('.tile-preview canvas').count()<24);
      await p.locator('.folder-tiles').evaluate(el=>{el.scrollTop=el.scrollHeight});
      await card(p,'art159').locator('canvas').waitFor();
      await card(p,'art0').locator('canvas').waitFor({state:'detached'});
      await card(p,'art159').hover();
      await p.keyboard.press('Space');
      await look(p).locator('canvas').waitFor();
      await p.keyboard.press('Escape');
      assert.ok(await p.locator('.folder-tiles').evaluate(el=>el.scrollTop>0));
      await button(p.locator('.map-folder-panel'),'Close folder').click();
      assert.equal(await p.locator('.note-preview').count(),0);
    });

    it('a short Space on the graph previews, dragging still pans, the list follows its own order',async t=>{
      const p=await start(t),graph=p.locator('#graph');
      const b=await graph.boundingBox();
      const x=b.x+b.width/2-210,y=b.y+b.height/2;
      await graph.focus();
      await p.mouse.move(x,y);await p.keyboard.press('Space');
      await look(p).getByText('On the map').waitFor();
      await p.keyboard.press('Escape');
      await graph.focus();await p.mouse.move(x+1,y);
      await p.keyboard.down('Space');await p.mouse.down();
      await p.mouse.move(x+45,y+25,{steps:5});await p.mouse.up();await p.keyboard.up('Space');
      assert.equal(await look(p).count(),0);
      await p.locator('#workspace-view-list').click();
      const row=p.locator('.note-row[data-note-id="b"]');
      await row.focus();await p.keyboard.press('Space');
      await look(p).locator('canvas').waitFor();
      await p.keyboard.press('ArrowRight');
      await look(p).locator('.np-table').waitFor();
      await p.keyboard.press('Escape');
      assert.equal(await look(p).count(),0);
    });
  });
});
