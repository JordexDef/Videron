import {after,before,describe,it} from 'node:test';
import assert from 'node:assert/strict';
import {chromium,webkit} from 'playwright-core';
import {serveFrontend} from './serve-frontend.mjs';

let host;
before(async()=>{host=await serveFrontend()});
after(()=>host?.close());
const rows=p=>p.locator('.vd-editor .ve-content .ve-text[contenteditable=true]');
const tab=(p,id)=>p.locator('.note-tab[data-note-id="'+id+'"] .note-tab-open');
const active=(p,id)=>p.locator('.note-tab.is-active[data-note-id="'+id+'"]').waitFor();
const image=p=>p.locator('.ve-media img[alt="source.png"]');

async function setup(t,browser,colorScheme,kind='text'){
  const p=await browser.newPage({colorScheme,reducedMotion:'reduce',viewport:{width:1280,height:840}});
  const errors=[];
  p.on('pageerror',err=>errors.push(err.message));
  t.after(async()=>{await p.close();assert.deepEqual(errors,[])});
  p.setDefaultTimeout(5000);
  await p.addInitScript(kind=>{
    const canvas=document.createElement('canvas');
    canvas.width=98;canvas.height=56;
    const ctx=canvas.getContext('2d');
    ctx.fillStyle='#219bb0';ctx.fillRect(0,0,98,56);
    const note=(id,title,plain,body)=>({id,title,plain,body,pinned:true,created:1,modified:1,tags:[],links:[],x:id==='src'?-125:125,y:0});
    const notes=[
      note('src','Original','left CODE right',[
        {type:'paragraph',runs:[{text:'left '},{text:'CODE',bold:true},{text:' right'}]},
        {type:'image',src:canvas.toDataURL(),alt:'source.png'}
      ]),
      note('dst','Destination','HEADtail',[{type:'paragraph',id:'old',created:1,runs:[{text:'HEADtail'}]}])
    ];
    notes[1].type=kind;
    if(kind==='data')Object.assign(notes[1],{body:[],dataText:'HEADtail',dataLanguage:'text'});
    if(kind==='canvas')Object.assign(notes[1],{plain:'',body:[],board:{version:2,elements:[]}});
    const library={version:1,active:'personal',spaces:{personal:{notes,areas:[]}},plugins:[],view:{manualLayout:true}};
    localStorage.setItem('videron.library.v1',JSON.stringify(library));
    localStorage.setItem('videron.interface-language.v1','en');
  },kind);
  await p.goto(host.origin);
  const tree=id=>p.locator('.tree-note-link[data-note-id="'+id+'"]');
  await tree('dst').click();await active(p,'dst');
  await p.locator('.vd-editor .ve-head button').first().click();
  await tree('src').click();await active(p,'src');
  await image(p).waitFor();
  return p;
}

async function textPoint(row,offset){
  return row.evaluate((el,at)=>{
    const walker=document.createTreeWalker(el,NodeFilter.SHOW_TEXT);
    for(let node; (node=walker.nextNode());){
      if(at<=node.length){
        const range=document.createRange();
        range.setStart(node,at);range.collapse(true);
        const box=range.getBoundingClientRect();
        return {x:box.x,y:box.y+box.height/2};
      }
      at-=node.length;
    }
    throw Error('Offset outside paragraph');
  },offset);
}
async function center(locator){
  const box=await locator.boundingBox();
  assert.ok(box?.width && box.height,'Drag target is visible');
  return {x:box.x+box.width/2,y:box.y+box.height/2};
}
const move=(p,point,steps=1)=>p.mouse.move(point.x,point.y,{steps});
async function beginTextDrag(p){
  const source=rows(p).first();
  await move(p,await textPoint(source,5));await p.mouse.down();
  await move(p,await textPoint(source,9),10);await p.mouse.up();
  assert.equal(await p.evaluate(()=>String(window.getSelection())),'CODE');
  await move(p,await textPoint(source,7));await p.mouse.down();
}
async function beginImageDrag(p){
  await move(p,await center(image(p)));await p.mouse.down();
}
async function crossTab(p,kind='text'){
  await move(p,await center(tab(p,'dst')),6);
  await active(p,'dst');
  await p.locator('.tab-drop-label').waitFor();
  const targets={quick:'.ve-quick-entry-text',data:'.cm-line',canvas:'.vb-stage'};
  const target=kind==='text'?rows(p).first():p.locator(targets[kind]).first();
  await target.waitFor();
  await move(p,kind==='canvas'?await center(target):await textPoint(target,4),6);
  await p.locator('.tab-drop-marker').waitFor();
  await p.mouse.up();
  assert.equal(await p.locator('.tab-drop-label,.tab-drop-marker,.tab-receiving,html.tab-copying').count(),0);
}
async function undoAndCheckOriginal(p,kind='text'){
  await p.keyboard.press('ControlOrMeta+z');
  if(kind==='canvas'){
    await p.locator('.vb-rich-item,.vb-image').waitFor({state:'detached'});
  }else{
    const selector=kind==='data'?'.cm-line':kind==='quick'?'.ve-quick-entry-text':'.ve-content .ve-text';
    await p.waitForFunction(s=>document.querySelector(s)?.textContent==='HEADtail',selector);
    assert.deepEqual(await p.locator(selector).allTextContents(),['HEADtail']);
    assert.equal(await p.locator('.ve-media').count(),0);
  }
  await tab(p,'src').click();await active(p,'src');
  assert.equal(await rows(p).first().textContent(),'left CODE right');
  assert.equal(await rows(p).first().locator('strong').innerText(),'CODE');
  await image(p).waitFor();
}

async function externalDrop(p,file){
  const transfer=await p.evaluateHandle(isFile=>{
    const data=new DataTransfer();
    if(isFile)data.items.add(new File(['hello'],'outside.txt',{type:'text/plain'}));
    else data.setData('text/plain','EXTERNAL');
    return data;
  },file);
  const send=async(type,point)=>p.evaluate(({type,x,y,transfer})=>{
    const event=new DragEvent(type,{bubbles:true,cancelable:true,clientX:x,clientY:y,dataTransfer:transfer});
    document.elementFromPoint(x,y).dispatchEvent(event);
    return event.defaultPrevented;
  },{type,...point,transfer});
  try{
    assert.ok(await send('dragover',await center(tab(p,'dst'))));
    await active(p,'dst');
    const point=await textPoint(rows(p).first(),4);
    assert.ok(await send('dragover',point));
    assert.ok(await send('drop',point));
  }finally{await transfer.dispose()}
}

for(const engine of [chromium,webkit])describe(engine.name(),()=>{
  let browser;
  before(async()=>{browser=await engine.launch()});
  after(()=>browser?.close());
  for(const theme of ['light','dark'])describe(theme,()=>{
    it('dropping a rich selection between letters copies only that span and undoes in the destination',async t=>{
      const p=await setup(t,browser,theme);
      await beginTextDrag(p);await crossTab(p);
      assert.equal(await rows(p).first().textContent(),'HEADCODEtail');
      assert.equal(await rows(p).first().locator('strong').innerText(),'CODE');
      await undoAndCheckOriginal(p);
    });
    it('dragging the image itself copies the original into a split paragraph and undoes as one edit',async t=>{
      const p=await setup(t,browser,theme);
      const src=await image(p).getAttribute('src');
      await beginImageDrag(p);
      await crossTab(p);
      assert.equal(await image(p).getAttribute('src'),src);
      assert.deepEqual(await rows(p).allTextContents(),['HEAD','tail']);
      await undoAndCheckOriginal(p);
      assert.equal(await image(p).getAttribute('src'),src);
    });
    it('passing over a tab briefly never opens it or moves text out of the source',async t=>{
      const p=await setup(t,browser,theme);
      await beginTextDrag(p);
      await move(p,await center(tab(p,'dst')),5);
      assert.equal(await p.locator('.note-tab.tab-receiving').count(),1);
      await move(p,{x:860,y:55});
      await p.waitForTimeout(620); // Deliberately hold outside for longer than the activation delay.
      await p.mouse.up();
      assert.equal(await p.locator('.note-tab.is-active').getAttribute('data-note-id'),'src');
      assert.equal(await rows(p).first().textContent(),'left CODE right');
      assert.equal(await p.locator('.tab-receiving,.tab-drop-label,.tab-drop-marker').count(),0);
      await tab(p,'dst').click();await active(p,'dst');
      assert.deepEqual(await rows(p).allTextContents(),['HEADtail']);
    });
    for(const file of [false,true])it('external '+(file?'file':'plain text')+' opens the tab and drops at the exact caret',async t=>{
      const p=await setup(t,browser,theme);
      await externalDrop(p,file);
      if(file){
        await p.locator('.ve-attachment-name').waitFor();
        assert.equal(await p.locator('.ve-attachment-name').innerText(),'outside.txt');
        assert.deepEqual(await rows(p).allTextContents(),['HEAD','tail']);
      }else assert.deepEqual(await rows(p).allTextContents(),['HEADEXTERNALtail']);
      await undoAndCheckOriginal(p);
    });
    for(const [kind,media] of [['quick'],['data'],['canvas'],['canvas',true]]){
      it('destination '+kind+' accepts '+(media?'an image':'selected text')+' and undoes the transfer',async t=>{
        const p=await setup(t,browser,theme,kind);
        const src=await image(p).getAttribute('src');
        if(media)await beginImageDrag(p);
        else await beginTextDrag(p);
        await crossTab(p,kind);
        if(kind==='quick'){
          assert.deepEqual(await p.locator('.ve-quick-entry-text').allTextContents(),['CODE','HEADtail']);
          // Quick notes focus the new entry on the next animation frame.
          await p.waitForFunction(()=>document.activeElement===document.querySelector('.ve-quick-entry-text'));
        }else if(kind==='data')assert.equal(await p.locator('.cm-line').textContent(),'HEADCODEtail');
        else if(media)assert.equal(await p.locator('.vb-image').getAttribute('src'),src);
        else assert.equal(await p.locator('.vb-rich-item .ve-text').textContent(),'CODE');
        await undoAndCheckOriginal(p,kind);
      });
    }
  });
});
