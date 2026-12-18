// Session-only navigation. Entries contain identifiers, coordinates and revision
// stamps. Do not retain notes, their titles, editor objects or DOM references.
export function createTabMemory(){
  const pages=[], closed=[], views=new Map();
  let index=-1;
  function record(point){
    const current=pages[index];
    if(current && current.note===point.note && current.page===point.page && current.folder===point.folder){
      pages[index]=point;
      return;
    }
    pages.splice(index+1);
    pages.push(point);
    if(pages.length>100)pages.shift();
    index=pages.length-1;
  }
  function peek(direction,valid){
    for(let i=index+direction; i>=0 && i<pages.length; i+=direction){
      if(valid(pages[i]))return pages[i];
    }
  }
  function forget(key){
    const i=closed.findIndex(item=>item.key===key);
    if(i!==-1)closed.splice(i,1);
  }
  return {
    record,peek,
    get current(){return pages[index]},
    commit(point){
      const i=pages.indexOf(point);
      if(i!==-1)index=i;
    },
    save(id,revision,state){
      if(!state)return;
      const view={revision,state};
      views.set(id,view);
      if(pages[index]?.note===id)pages[index].view=view;
    },
    view(id,revision,point){
      const view=point?.view ?? views.get(id);
      if(view?.revision===revision)return view?.state;
    },
    clearView(id){
      views.delete(id);
      for(const point of pages)if(point.note===id)delete point.view;
    },
    close(key,position){
      forget(key);
      closed.push({key,position});
      if(closed.length>20){
        const oldest=closed.shift();
        if(oldest.key.startsWith('note:'))views.delete(oldest.key.slice(5));
      }
    },
    forget,
    lastClosed(valid){
      while(closed.length && !valid(closed.at(-1).key))closed.pop();
      return closed.at(-1);
    }
  };
}

// Only duplicate visible titles receive context. Prefer the shortest unique
// parent path, keeping a stable number for siblings with the same name.
export function distinguishTabs(records,parents,rootLabel){
  const groups=new Map();
  for(const tab of records){
    if(tab.locked)continue;
    if(!groups.has(tab.title))groups.set(tab.title,[]);
    groups.get(tab.title).push(tab);
  }
  for(const group of groups.values()){
    if(group.length<2)continue;
    // Number siblings by identity, not by their current position in the strip.
    // Only the duplicate group is sorted. The visual order stays untouched.
    group.sort((a,b)=>a.key<b.key?-1:a.key>b.key?1:0);
    const paths=group.map(tab=>[rootLabel,...parents(tab)]);
    const counts=new Map(), locations=new Map();
    const suffixes=paths.map(path=>{
      const location=path.join(' / ');
      if(locations.has(location)){
        const same=locations.get(location);
        same.count++;
        return same;
      }
      const entry={suffixes:[],count:1,index:0};
      for(let i=path.length-1;i>=0;i--){
        const suffix=path.slice(i).join(' / ');
        counts.set(suffix,(counts.get(suffix)||0)+1);
        entry.suffixes.push(suffix);
      }
      locations.set(location,entry);
      return entry;
    });
    for(let i=0;i<group.length;i++){
      const entry=suffixes[i];
      const suffix=entry.suffixes.find(key=>counts.get(key)===1) ?? entry.suffixes.at(-1);
      group[i].context=suffix;
      if(entry.count>1)group[i].ordinal=++entry.index;
    }
  }
  return records;
}
