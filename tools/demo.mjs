// Constrain the migration fixture to the in-repository example. No profile or library I/O.
import {writeFileSync} from "node:fs";
import {demoWorkspace} from "../../Videron/frontend/data.js";
import {contentRadius, appearanceOf} from "../../Videron/frontend/icons/node-art.js";
const nodes=demoWorkspace().notes.map(note=>{
 const {id,title,plain,links,tags,areaId,pinned,weight}=note;
 if (note.sealed || !id.startsWith("demo-")) throw Error("Unexpected input");
 return {id,title,plain,links,tags,group:areaId || "loose",pinned:!!pinned,weight,shape:appearanceOf(note).shape,
         expectedRadius:contentRadius(note)};
});
writeFileSync(new URL("../fixtures/demo.json",import.meta.url),JSON.stringify(nodes,null,2)+"\n");
