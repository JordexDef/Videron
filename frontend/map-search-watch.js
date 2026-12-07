import {descendantAreaIds} from './areas.js'
import {isProtectedNote} from './note-vault.js'
import {findNotes, searchWorkerSource} from './search-worker.js'

// Keep offsets on the map. Only send changed searchable records to a temporary worker.
export function watchMapMatches({state,hits,workspace,getNote,project,onChange,onError}) {
  const matches=new Map(hits.map(hit=>[hit.id,hit]))
  const pending=new Set()
  let all=false,closed=false,timer,deadline,worker,url
  function stop() {
    clearTimeout(timer);clearTimeout(deadline)
    if(worker){worker.terminate();worker=null}
    if(url){URL.revokeObjectURL(url);url=null}
  }
  function close() {closed=true;stop();matches.clear();pending.clear()}
  function accept(found) {
    stop()
    for(const {id,modified,position,tag} of found){
      const old=matches.get(id),preferred=old?.modified===modified?old.preferred:null
      matches.set(id,{id,modified,position,tag,preferred})
    }
    const kept=new Set(found.map(hit=>hit.id))
    for(const id of all?matches.keys():pending)if(!kept.has(id))matches.delete(id)
    all=false;pending.clear();onChange()
  }
  function failed() {close();onError()}
  function run() {
    const space=workspace(),records=all?space.notes:Array.from(pending,getNote)
    const notes=records.filter(note=>note && !isProtectedNote(note)).map(project)
    const {query,field,type,area,flags}=state
    const options={...flags,query,field,type,area,deferSnippets:true}
    if(area && area!=='_none')options.areaIds=[...descendantAreaIds(space.areas,area)]
    if(!notes.length || !query) {accept(findNotes(notes,options).matches);return}
    // Sandboxed webviews can disable both worker forms. Keep literal searches usable there.
    function fallback(){
      if(options.regex){failed();return}
      const found=[]
      let index=0
      function scan(){
        const until=performance.now()+6
        do {
          found.push(...findNotes(notes.slice(index,index+32),options).matches)
          index+=32
        }while(index<notes.length && performance.now()<until)
        if(index<notes.length)timer=setTimeout(scan,0)
        else accept(found)
      }
      scan()
    }
    // A regular expression always has a deadline outside its execution thread.
    function start(module) {
      try {
        if(!module)url=URL.createObjectURL(new Blob([searchWorkerSource()],{type:'text/javascript'}))
        const job=module?new Worker(new URL('./search-worker.js',import.meta.url),{type:'module'}):new Worker(url)
        worker=job
        job.onmessage=({data})=>{
          if(job!==worker)return
          if(data.matches)accept(data.matches)
          else failed()
        }
        job.onerror=event=>{
          event.preventDefault()
          if(job!==worker)return
          stop()
          if(module)fallback()
          else start(true)
        }
        job.postMessage({notes,options})
        if(options.regex)deadline=setTimeout(failed,1200)
      }catch{stop();if(module)fallback();else start(true)}
    }
    start(false)
  }
  function update(ids) {
    if(closed)return
    if(ids==null)all=true
    else if(!all)for(const id of ids)pending.add(id)
    if(!all && !pending.size)return
    stop();timer=setTimeout(run,100)
  }
  return {matches,update,close}
}
