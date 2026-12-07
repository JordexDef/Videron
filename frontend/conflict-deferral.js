// Only the incoming revision ID is persisted. Keep provisional choices in
// memory and only reuse them when both versions still match.
export function conflictDeferrals() {
  const prefix='videron.deferred-conflict.v1.'
  const peers=new Map(), drafts=new Map()
  function peer(space) {
    if(!peers.has(space)) {
      let value=''
      try { value=localStorage.getItem(prefix+space)||'' } catch {}
      peers.set(space,value)
    }
    return peers.get(space)
  }
  function incoming(token) { return token.slice(token.lastIndexOf(':')+1) }
  return {
    matches:(space,token)=>!!token && peer(space)===incoming(token),
    draft(space,token) {
      const saved=drafts.get(space)
      return saved?.token===token ? {index:saved.index,choices:{...saved.choices}} : {}
    },
    remember(space,token,draft) {
      const value=incoming(token)
      peers.set(space,value)
      drafts.set(space,{token,index:draft.index,choices:draft.choices})
      try { localStorage.setItem(prefix+space,value) } catch {}
    },
    forget(space) {
      drafts.delete(space)
      if(!peer(space))return
      peers.set(space,'')
      try { localStorage.removeItem(prefix+space) } catch {}
    },
    clearDrafts:()=>drafts.clear()
  }
}
