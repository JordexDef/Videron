import assert from 'node:assert/strict';
import test from 'node:test';
import { mountNotePreview, notePreviewParts } from '../frontend/note-preview.js';
import { normalizeBoard } from '../frontend/board.js';

const paragraph = text => ({type:'paragraph',runs:[{text}]});

test('previews never inspect a sealed payload or expose credential blocks and their text mirrors',()=>{
  const credentials={type:'credentials',entries:[{resource:'private',login:'admin',password:'hidden'}]};
  for(const large of [false,true]){
    for(const note of [
      {sealed:'envelope',get body(){throw Error('must not read the body')}},
      {sealed:null,type:'data',dataText:'hidden'},
      {body:[credentials],plain:'hidden'},
      {type:'canvas',board:{elements:[{type:'text',text:'hidden',body:[credentials]}]}},
      {body:[{type:'drawing',board:{elements:[{type:'text',text:'hidden',body:[credentials]}]}}]}
    ])assert.deepEqual(notePreviewParts(note,large),[{kind:'locked'}]);
    assert.deepEqual(notePreviewParts({body:[{type:'unknown'}],plain:'hidden'},large),[]);
    assert.deepEqual(notePreviewParts({body:[{type:'image',src:'https://example.test/a.jpg'}]},large),[]);
  }
});

test('board previews only load embedded raster images, including in rich text frames',()=>{
  const src='data:image/png;base64,AAAA';
  const images=[src,'https://example.invalid/a.png','file:///folder/a.png','data:image/svg+xml;base64,AAAA']
    .map((url,i)=>({id:'i'+i,type:'image',src:url}));
  const [part]=notePreviewParts({type:'canvas',board:{elements:[...images,{type:'text',id:'frame',body:images}]}});
  const {elements}=normalizeBoard(part.board);
  assert.deepEqual(elements.filter(e=>e.type==='image').map(e=>e.src),[src]);
  assert.deepEqual(elements.find(e=>e.id==='frame').body.map(e=>e.src),[src]);
});

test('a malformed record yields a disposable placeholder without leaking error text',t=>{
  const previous=Object.getOwnPropertyDescriptor(globalThis,'document');
  t.after(()=>{if(previous)Object.defineProperty(globalThis,'document',previous);else delete globalThis.document});
  const host={append(el){this.child=el}};
  globalThis.document={createElement:()=>({
    replaceChildren(child){this.child=child},
    remove(){delete host.child}
  })};
  const dispose=mountNotePreview(host,{get body(){throw Error('private data')}});
  assert.equal(host.child.child.className,'np-empty');
  assert.doesNotMatch(host.child.child.textContent,/private data/);
  dispose();
  assert.equal(host.child,undefined);
});

test('the first quick entry is a thumbnail, while Quick Look retains the note order',()=>{
  const body=[{...paragraph('Newest\nentry'),created:47},paragraph('Earlier')];
  const note={type:'quick',body,plain:'stale'};
  assert.deepEqual(notePreviewParts(note).map(p=>p.text),['Newest\nentry']);
  const parts=notePreviewParts(note,true);
  assert.deepEqual(parts.map(p=>p.text),['Newest\nentry','Earlier']);
  assert.equal(parts[0].created,47);
});

test('Excalidraw thumbnails and Quick Look show the scene before metadata without editing a legacy note',()=>{
  const text=JSON.stringify({type:'excalidraw',version:2,elements:[
    {id:'sample',type:'text',x:10,y:15,width:120,height:32,text:'Scene'}
  ]});
  const sources=[
    {type:'code',language:'json',text},
    {type:'attachment',name:'Wireframe.excalidraw',data:Buffer.from(text).toString('base64')},
    {type:'drawing',board:{version:2,elements:[{id:'sample',type:'text',text:'Scene'}]}}
  ];
  for(const block of sources){
    const note={title:'Wireframe.excalidraw',body:[paragraph('Metadata'),block]};
    const before=structuredClone(note);
    for(const large of [false,true]){
      const parts=notePreviewParts(note,large);
      assert.equal(parts[0].kind,'drawing');
      assert.equal(parts[0].board.elements[0].text,'Scene');
      assert.equal(parts.length,large?2:1);
      if(large)assert.equal(parts[1].text,'Metadata');
    }
    assert.deepEqual(note,before);
  }
  assert.equal(notePreviewParts({title:'Ordinary',body:[sources[0]]})[0].kind,'code');
  const imported={title:'Wireframe',body:[paragraph('Metadata'),{...sources[2],presentation:'drawing'}]};
  assert.equal(notePreviewParts(imported)[0].kind,'drawing');
  assert.equal(notePreviewParts(imported,true)[0].text,'Metadata');
});

test('text previews keep task status, safe images, headings, and the original board composition',()=>{
  const board={version:2,elements:[{type:'rect',x:-12,y:15},{type:'text',body:[paragraph('Inside')]}]};
  const image={type:'image',src:'data:image/png;base64,AAAA'};
  const parts=notePreviewParts({body:[
    {type:'heading',runs:[{text:'A'},{text:' title'}]},
    {...paragraph('Done'),listStyle:'task',taskState:'done'},
    {type:'drawing',board},image,{type:'code',language:'python',text:'print(1)'}
  ]},true);
  assert.deepEqual(parts.map(p=>p.kind),['text','text','drawing','image','code']);
  assert.equal(parts[0].style,'heading');
  assert.equal(parts[0].text,'A title');
  assert.equal(parts[1].task,'done');
  assert.equal(parts[2].board,board);
  assert.equal(parts[3].src,image.src);
  assert.equal(parts[4].language,'python');
  assert.equal(notePreviewParts({type:'canvas',board})[0].board,board);
  assert.deepEqual(notePreviewParts({type:'canvas',board:{elements:[]}}),[]);
});

test('CSV previews decode quoted records and escaped quotes even at a partially read tail',()=>{
  const sample='ID,Title\n42,"Line 1\nLine ""2"""\n43,"'+('more,\n'.repeat(15000))+'"';
  const note={type:'data',dataLanguage:'csv',dataText:sample};
  for(const large of [false,true]){
    const [part]=notePreviewParts(note,large);
    assert.equal(part.kind,'table');
    assert.equal(part.header,true);
    assert.deepEqual(part.rows,[['ID','Title'],['42','Line 1\nLine "2"']]);
    if(large)assert.equal(part.truncated,true);
  }
  const [tsv]=notePreviewParts({type:'data',dataLanguage:'text',dataText:'a\tb\nc\td',dataHasHeader:false});
  assert.deepEqual(tsv.rows,[['a','b'],['c','d']]);
  assert.equal(tsv.header,false);
  assert.equal(notePreviewParts({...note,dataText:'a,"pending'})[0].kind,'code');
});

test('previews of large tables, code and paragraphs are bounded',()=>{
  const note={type:'data',dataText:'x,y\n'.repeat(1_000_000),dataLanguage:'csv'};
  assert.equal(notePreviewParts(note)[0].rows.length,8);
  assert.equal(notePreviewParts(note,true)[0].rows.length,80);
  note.dataLanguage='python';
  assert.ok(notePreviewParts(note)[0].text.length<1000);
  assert.ok(notePreviewParts(note,true)[0].text.length<=16384);
  assert.ok(notePreviewParts({body:[paragraph(note.dataText)]})[0].text.length<1000);
});
