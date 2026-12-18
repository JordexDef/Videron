import assert from 'node:assert/strict';
import test from 'node:test';
import {createDelimitedIndex,cellEdit,cellValue} from '../frontend/delimited-engine.js';

const sort = (column, direction='asc', header=false) => ({kind:'sort',column,direction,header,language:'en'});
const unique = (columns, header=false) => ({kind:'unique',columns,header});

test('quoted fields, multiline records, escaped quotes and ragged rows have raw UTF-16 ranges', () => {
  const source='\uFEFFname,details,🧪\r\nalpha,"one, two\r\n""three""",x\nlast,\r';
  const table=createDelimitedIndex(source,',');
  assert.deepEqual([table.rowCount,table.columnCount],[3,3]);
  assert.deepEqual(table.read(0,3,0,3),[['name','details','🧪'],['alpha','one, two\r\n"three"','x'],['last','','']]);
  assert.deepEqual(table.read(1,100,1,1),[['one, two\r\n"three"'],['']]);
  for(const [row,col,raw] of [[0,0,'name'],[0,2,'🧪'],[1,1,'"one, two\r\n""three"""'],[2,1,'']]){
    const {from,to}=table.cellRange(row,col);
    assert.equal(source.slice(from,to),raw);
    for(let offset=from;offset<=to;offset++)assert.deepEqual(table.cellAt(offset),{row,col});
  }
  // An omitted field shares the end of the last real field.
  assert.deepEqual(table.cellRange(2,2),{from:source.length-1,to:source.length-1});
  assert.deepEqual(table.cellAt(0),{row:0,col:0});
  assert.deepEqual(table.cellAt(source.length),{row:2,col:1});
  assert.equal(createDelimitedIndex('',',').cellAt(0),null);
});

test('empty documents, blank records, trailing fields and malformed quotes remain distinct', () => {
  for(const [input,rows,cols] of [['',0,0],['\uFEFF',0,0],['\n',1,1],['\n\n',2,1],[',',1,2],[',\r\n',1,2]]){
    const table=createDelimitedIndex(input,',');
    assert.deepEqual([table.rowCount,table.columnCount],[rows,cols]);
  }
  for(const [source,row,offset] of [['h\n"oops',2,7],['ok\r\n"a"x',2,7],['ab"cd',1,2]]){
    assert.throws(()=>createDelimitedIndex(source,','),error=>error.code==='MALFORMED' && error.row===row && error.offset===offset);
  }
});

test('cell patches materialize only missing delimiters and keep offsets valid for later edits, sort and dedupe',()=>{
  for(const sep of [',','\t']){
    const header=['Name','City','Age'].join(sep)
    let text='\uFEFF'+header+'\r\nАнна\nИван'+sep+'Томск'+sep+'28\rЖеня'+sep
    const index=createDelimitedIndex(text,sep)
    function edit(row,col,value){
      const field=index.read(row,1,col,1,3,true)[0][0]
      const patch=cellEdit(text,field,sep,value)
      assert.ok(patch)
      index.patch(row,patch)
      text=text.slice(0,patch.from)+patch.insert+text.slice(patch.to)
      const reference=createDelimitedIndex(text,sep)
      assert.deepEqual(index.read(0,4,0,3,200,true),reference.read(0,4,0,3,200,true))
    }
    assert.equal(cellEdit(text,index.read(1,1,2,1,0,true)[0][0],sep,''),null)
    edit(1,2,'35')
    assert.equal(index.read(1,1)[0].join(sep),'Анна'+sep+sep+'35')
    edit(1,1,'X'+sep+'"Y"\nZ')
    const field=index.read(1,1,1,1,2,true)[0][0]
    assert.equal(cellValue(text,field),'X'+sep+'"Y"\r\nZ')
    assert.equal(cellEdit(text,field,sep,'X'+sep+'"Y"\nZ'),null)
    edit(3,2,'35')
    assert.equal(index.transform(unique([2],true)).removed,1)
    assert.deepEqual(index.transform(sort(2,'asc',true)),createDelimitedIndex(text,sep).transform(sort(2,'asc',true)))
  }
})

test('clearing the final field keeps a record, and changing a truncated preview reads the complete field',()=>{
  const text='Name\n'+('a'.repeat(10000))
  const index=createDelimitedIndex(text,',')
  const field=index.read(1,1,0,1,2049,true)[0][0]
  assert.equal(field.value.length,2049)
  assert.equal(cellValue(text,field).length,10000)
  const patch=cellEdit(text,field,',','')
  index.patch(1,patch)
  assert.equal(patch.insert,'""')
  assert.deepEqual(index.read(0,2),[['Name'],['']])
})

test('sort keeps header, original quoting, ties and trailing newline while using numeric column values',()=>{
  const source='\uFEFFlabel\tvalue\r\n"second"\t02\rfirst\t-1.5\nthird\t2\r\nsmall\t0.01\n';
  const table=createDelimitedIndex(source,'\t');
  assert.deepEqual(table.transform(sort(1,'asc',true)),{
    text:'\uFEFFlabel\tvalue\r\nfirst\t-1.5\rsmall\t0.01\n"second"\t02\r\nthird\t2\n',rowCount:5,removed:0
  });
  assert.equal(table.transform(sort(1,'desc',true)).text,'\uFEFFlabel\tvalue\r\n"second"\t02\rthird\t2\nsmall\t0.01\r\nfirst\t-1.5\n');
  assert.equal(createDelimitedIndex('x1\nx2\nx02\nx10',',').transform(sort(0)).text,null);
});

test('deduplication compares exact decoded tuples, keeps first occurrence and ignores header',()=>{
  const source='a,b,c\r\n"ab",c,first\na,bc,second\rab,"c",removed\na,c,third\na,bc,removed\n"a\nb",c,fourth';
  const table=createDelimitedIndex(source,',');
  assert.deepEqual(table.transform(unique([1,0,1],true)),{
    text:'a,b,c\r\n"ab",c,first\na,bc,second\ra,c,third\n"a\nb",c,fourth',rowCount:5,removed:2
  });
  assert.deepEqual(createDelimitedIndex('x,x\nx,x\nx,"x"',',').transform(unique([0,1],true)),
    {text:'x,x\nx,x',rowCount:2,removed:1});
  assert.deepEqual(createDelimitedIndex('x,\nx',',').transform(unique([1])),{text:'x,',rowCount:1,removed:1});
  assert.throws(()=>table.transform(unique([])),RangeError);
  assert.throws(()=>table.transform(sort(3)),RangeError);
});

test('signed, decimal and exponent numbers sort exactly, with empty or missing values last',()=>{
  const source='h,k\nA,-3\nB,-10000000000000001\nC,9007199254740993\nD,-2\nE,9007199254740992\nF,""\nG\nH,9e-10000\nI,-1e-9999\nJ,0\nK,100e600\nL,1e603\nM,90.07199254740993e14\nN,.03';
  const result=createDelimitedIndex(source,',').transform(sort(1,'asc',true));
  const table=createDelimitedIndex(result.text,',');
  const ids=table.read(1,20,0,1).map(row=>row[0]);
  assert.deepEqual(ids,['B','A','D','I','J','H','N','E','C','M','K','L','F','G']);
  const down=table.transform(sort(1,'desc',true));
  assert.deepEqual(createDelimitedIndex(down.text,',').read(1,20,0,1).map(row=>row[0]),
    ['L','K','C','M','E','N','H','J','I','D','A','B','F','G']);
});

test('whole-row comparison decodes quoting and treats absent cells like trailing empty cells',()=>{
  const csv='id,value,note\n1,"a,b",\n"1","a,b"\n1,,b\n1,b\n1,0:1:a\n1,0:1:a,\n2,"a\nb"';
  const index=createDelimitedIndex(csv,',');
  const whole=index.transform({kind:'unique',allColumns:true,header:true});
  assert.equal(whole.removed,2);
  assert.equal(whole.text,'id,value,note\n1,"a,b",\n1,,b\n1,b\n1,0:1:a\n2,"a\nb"');
  assert.deepEqual(whole,index.transform(unique([0,1,2],true)));
});

test('cell previews are bounded after decoding escaped quotes even inside a large field',()=>{
  const text='"'+'a""b'.repeat(200000)+'",two';
  const table=createDelimitedIndex(text,',');
  assert.deepEqual(table.read(0,1,0,2,4),[['a"ba','two']]);
  assert.deepEqual(table.cellRange(0,0),{from:0,to:text.length-4});
});

test('a blank final row and a CR/LF pair cannot silently disappear during serialization',()=>{
  const table=createDelimitedIndex('\nx',',');
  const sorted=table.transform(sort(0,'desc')).text;
  assert.equal(sorted,'x\n""');
  assert.deepEqual(createDelimitedIndex(sorted,',').read(0,2),[['x'],['']]);
  const filtered=createDelimitedIndex('b\rb\r\n\nc',',').transform(unique([0])).text;
  assert.equal(filtered,'b\r""\nc');
  assert.deepEqual(createDelimitedIndex(filtered,',').read(0,3),[['b'],[''],['c']]);
});

test('natural order uses stable locale ranks for category columns and exact distinct text keys',()=>{
  const keys=['I10','I2','i2','4','Пример','項目2','é','e\u0301','ß'];
  const data=Array.from({length:550},(_,i)=>[keys[(i*17)%keys.length],String(i)]);
  const source=data.map(row=>row.join(',')).join('\n');
  const table=createDelimitedIndex(source,',');
  const collate=new Intl.Collator('en',{numeric:true}).compare;
  const expected=[...data].sort((a,b)=>collate(a[0],b[0]));
  assert.deepEqual(createDelimitedIndex(table.transform(sort(0)).text,',').read(0,550),expected);
  assert.equal(table.transform(unique([0])).rowCount,keys.length);
});
