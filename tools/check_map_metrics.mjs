// Compare the native workbook, ranges and resolved values with the previous client.
import { deepStrictEqual } from "node:assert";
import { execFileSync } from "node:child_process";
import {
  metricCatalogue, metricRange, metricSource, readMetric
} from "../../Videron/frontend/map-metric-source.js";

const table = (id,name,cells) => ({type:"table",id,name,rows:5,cols:4,cells});
const drawing = (mapMetricSource,...elements) => ({type:"drawing",mapMetricSource,board:{elements}});
const sheet = table("t","Series",{A1:"0",A3:"=A1+4",A4:"=1/0",A5:"text",B1:"-1,5",C1:"=SUM(A1:B1)"});
const canvas = {id:"source",type:"canvas",board:{elements:[sheet]}};
const cases = [];
function add(note,range,goal,blockId,tableId="t") {
  const binding = {sourceId:"source",tableId,blockId,range,goal};
  cases.push({note,binding,area:goal!==undefined});
}
for(const range of ["A1:A5"," $C$1 : a1 ","A5:A1","A5","A1:C2","Z9","A1:A2:A3","A1:",":A1","D1:D5"]) {
  add(canvas,range);
}
for(const goal of [0,20,-5]) add(canvas,"A3",goal);
add(canvas,"A1:A1",1);
add(canvas,"A4",1);
add(canvas,"B1",1);
add({...canvas,sealed:"private"},"A3",1);
const result = drawing("result",table("t","Amount",{B2:"=SUM('Input'::A1:A2)*2"}));
const other = drawing("copy",table("t","Amount",{B2:"99"}));
for(const a2 of ["8","40","-10"]) {
  const input = drawing("input",table("numbers","Input",{A1:"6",A2:a2}));
  const note = {id:"source", body:[input,other,result]};
  add(note,"B2",50,"result");
  add(note,"B2",50,"copy");
  add(note,"B2",50);
  add({...note,body:[result,input]},"B2",50,"result");
}
add({id:"source",body:[other]},"B2",50,"result");
const same = {id:"source", body:[drawing("b",sheet,sheet,table("s","Series",{A1:"=3"}))]};
add(same,"A1",1,"b","s");
const expected=cases.map(({note,binding,area})=>{
  const catalog=metricCatalogue({notes:[note]});
  const entry=metricSource(catalog,binding);
  if(!entry) return null;
  const kind=area?"area":"note";
  const {group,table}=entry;
  const range=metricRange(binding.range,table,kind)?.text??null;
  const value=readMetric(binding,kind,entry,catalog.workbook(binding.sourceId,group));
  return {range,value,name:table.name};
});
const actual=JSON.parse(execFileSync("cargo",[
  "run","--quiet","--locked","--offline","--no-default-features","--example","check_map_metrics"
],{cwd:new URL("../",import.meta.url),input:JSON.stringify(cases),encoding:"utf8",windowsHide:true}));
deepStrictEqual(actual,expected);
console.log("Map table references, ranges and computed values agree in %d cases.",cases.length);
