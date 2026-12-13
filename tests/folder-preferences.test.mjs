import test from 'node:test';
import assert from 'node:assert/strict';
import {orderedFolderTiles} from '../frontend/folder-preferences.js';

let version = 0;
const reload = () => import('../frontend/folder-preferences.js?session=' + ++version);

function installStorage(t,initial) {
  const original = Object.getOwnPropertyDescriptor(globalThis,'localStorage');
  const store = {
    data:initial,
    getItem(){return this.data ?? null},
    setItem(key,data){this.data=data},
    removeItem(){this.data=null}
  };
  Object.defineProperty(globalThis,'localStorage',{configurable:true,value:store});
  t.after(() => {
    if (original) Object.defineProperty(globalThis,'localStorage',original);
    else delete globalThis.localStorage;
  });
  return store;
}

test('folder views persist by space and folder ID only, independent of title or note data', async t => {
  const storage = installStorage(t);
  const a = await reload();
  assert.equal(a.getFolderPreferences('a','b:c'),null);
  a.setFolderPreferences('a','b:c',{mode:'map',title:'private',note:{text:'sensitive'}});
  a.setFolderPreferences('a:b','c',{sort:'date',size:0});
  a.setFolderPreferences('a','c',{size:2});
  a.setFolderPreferences('a','c',{sort:'date'});
  assert.doesNotMatch(storage.data,/private|sensitive|note|title/);
  const b = await reload();
  assert.deepEqual(b.getFolderPreferences('a','b:c'),{mode:'map',sort:'name',size:1});
  assert.deepEqual(b.getFolderPreferences('a:b','c'),{mode:'tiles',sort:'date',size:0});
  assert.deepEqual(b.getFolderPreferences('a','c'),{mode:'tiles',sort:'date',size:2});
  b.getFolderPreferences('a','c').size=0;
  assert.equal(b.getFolderPreferences('a','c').size,2);
  b.forgetFolderPreferences('a');
  const c = await reload();
  assert.equal(c.getFolderPreferences('a','c'),null);
  assert.equal(c.getFolderPreferences('a','b:c'),null);
  assert.equal(c.getFolderPreferences('a:b','c').size,0);
  c.forgetFolderPreferences('a:b');
  assert.equal(storage.data,null);
});

test('unreadable preferences or disabled storage do not prevent changing the current view', async t => {
  const storage = installStorage(t,'broken');
  const a = await reload();
  assert.equal(a.getFolderPreferences('s','f'),null);
  storage.data = JSON.stringify([null,[],['s','bad','other','date',1],['s','f','map','date',1]]);
  const b = await reload();
  assert.equal(b.getFolderPreferences('s','bad'),null);
  for (const bad of [{mode:'bad'},{sort:'other'},{size:'1'},{size:-1},{size:3},{size:1.5}]) {
    b.setFolderPreferences('s','f',bad);
  }
  assert.deepEqual(b.getFolderPreferences('s','f'),{mode:'map',sort:'date',size:1});
  Object.defineProperty(globalThis,'localStorage',{configurable:true,get(){throw Error('disabled')}});
  const c = await reload();
  c.setFolderPreferences('s','f',{size:2});
  assert.deepEqual(c.getFolderPreferences('s','f'),{mode:'tiles',sort:'name',size:2});
  c.forgetFolderPreferences('s');
  assert.equal(c.getFolderPreferences('s','f'),null);
});

test('the preference cache bounds deleted or long-forgotten folder entries', async t => {
  const storage = installStorage(t);
  const a = await reload();
  for (let i=0;i<513;i++) a.setFolderPreferences('s',String(i),{mode:'map'});
  assert.equal(JSON.parse(storage.data).length,512);
  assert.equal(a.getFolderPreferences('s','0'),null);
  assert.equal((await reload()).getFolderPreferences('s','512').mode,'map');
});

test('tiles sort by visible names or recent changes, keeping folders first and source order intact', () => {
  const rows = [
    {kind:'note',item:{modified:200},label:'Note 10'},
    {kind:'note',item:{created:300,modified:100},label:'Note 2'},
    {kind:'child',item:{},label:'Z',modified:100},
    {kind:'note',item:{created:300},label:'Note 30'},
    {kind:'child',item:{},label:'B'},
  ];
  const ordered = sort => orderedFolderTiles(rows,sort,'en').map(r => r.label);
  assert.deepEqual(ordered('name'),['B','Z','Note 2','Note 10','Note 30']);
  assert.deepEqual(ordered('date'),['Z','B','Note 30','Note 10','Note 2']);
  assert.deepEqual(rows.map(r => r.label),['Note 10','Note 2','Z','Note 30','B']);
  const locked = [1,2].map(id => ({
    kind:'note',label:'Зашифрованная заметка',item:{id,get title(){throw Error('private')}}
  }));
  assert.deepEqual(orderedFolderTiles(locked,'name','ru').map(r => r.item.id),[1,2]);
});
