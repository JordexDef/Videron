// Compare original and native destinations, independent of result page size.
// Run against synthetic data only. Go frontend modules live in the sibling checkout.
import { deepStrictEqual, ok } from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { findOccurrencePage } from "../../Videron/frontend/search-worker.js";
import { blockText, searchTarget } from "../../Videron/frontend/search-location.js";
import { boardElementText } from "../../Videron/frontend/board-summary.js";

const paragraph = (...parts) => ({type:"paragraph", runs:parts.map((text,i)=>({text,bold:!!i}))});
const board = {elements:[
  {type:"rect",id:"shape",label:"⚓ Маяк на острове"},
  {type:"text",id:"rich",text:"📍 маЯК\nprint('маяк')",
   body:[paragraph("📍 ма","ЯК"),{type:"code",text:"print('маяк')"}]},
  {type:"table",id:"sheet",name:"Посты",rows:5,cols:5,cells:{B2:"Маяк"}},
]};
const text = board.elements.map(boardElementText).join("\n");
const body = [paragraph("🪶 ма","як"),{type:"divider"},{type:"code",text:"let x = 'Маяк'\n// маяк"},
  {type:"drawing",board},paragraph("Маяк")];
const rich = {title:"Маяк и 🛶 маяк",body,plain:body.map(b=>b.board?text:blockText(b)).join("\n")};
const cases = [];
for (const note of [rich, {type:"canvas",board,plain:text}, {...rich,sealed:"dummy"}]) {
  for (const flags of [{query:"маяк"},{query:"Маяк",exactCase:true},{query:"ма[я]к",regex:true},{query:"нет"}])
    cases.push({note,field:"body",...flags});
}
cases.push({note:rich,query:"маяк",field:"title"});
for(const count of [1,31,32,33,255,256,257,513]) {
  const dataText = "1,⚓ маяк\r\n".repeat(count);
  cases.push({note:{type:"data",dataText,plain:dataText},field:"body",query:"маяк"});
}

function address(note, pos) {
  const hit = searchTarget(note, pos);
  ok(hit);
  // JS uses UTF-16. The Rust editor needs original UTF-8 byte positions.
  const range = (key, source, {start,end}) =>
    [key,Buffer.byteLength(source.slice(0,start)),Buffer.byteLength(source.slice(0,end))];
  if (hit.kind==="title") return range(["title"],note.title,hit);
  if (hit.kind==="data") return range(["data"],note.dataText,hit);
  if (hit.kind==="body") {
    const r=hit.ranges[0];
    return range(["block",r.index],blockText(note.body[r.index]),r);
  }
  const elements = (hit.index==null?note.board:note.body[hit.index].board).elements;
  const i = elements.findIndex(e=>e.id===hit.id);
  const el=elements[i], key=["canvas",hit.index??null,i];
  if (hit.kind==="canvasLabel") return range([...key,null,null],el.label,hit);
  if (hit.kind==="canvasText") {
    const r=hit.match.ranges[0];
    return range([...key,r.index,null],blockText(el.body[r.index]),r);
  }
  // The fixture uses exactly one cell, with a match spanning its entire value.
  deepStrictEqual([hit.kind,hit.address],["tableCell","B2"]);
  return [[...key,null,[1,1]],0,Buffer.byteLength(el.cells.B2)];
}

const expected=cases.map(({note,...options})=>{
  const result=[];
  let cursor;
  do {
    const page=findOccurrencePage(note,options,cursor);
    for(const pos of page.positions) result.push(address(note,pos));
    cursor=page.next;
  } while(cursor);
  return result;
});
deepStrictEqual(expected.flat().length,1410);
const actual=JSON.parse(execFileSync("cargo",[
  "run","--quiet","--locked","--offline","--no-default-features","--example","check_search_locations"
],{cwd:new URL("../",import.meta.url),input:JSON.stringify(cases),encoding:"utf8",windowsHide:true}));
deepStrictEqual(actual,expected);
console.log("Search destinations agree for %d addresses in %d cases.",expected.flat().length,cases.length);
