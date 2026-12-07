export function searchPreview(note, result) {
  const source = result.tag ? note.tags : note.plain
  const offset = result.tag?.[0] ?? (result.position?.field === 'body' ? result.position.start : 0)
  const length = result.tag?.[1] ?? (result.position?.field === 'body' ? result.position.end - offset : 0)
  // Keep the preview on the matching line, including in a very large CSV.
  // Bound both lookarounds; only a multiline match should join adjacent lines.
  const windowStart = Math.max(0, offset - 35)
  const before = source.slice(windowStart,offset)
  const start = windowStart + Math.max(before.lastIndexOf('\n'),before.lastIndexOf('\r')) + 1
  const window = source.slice(start,start+150)
  const after = window.slice(offset-start+length)
  const nextBreak = after.search(/[\r\n]/)
  const end = nextBreak < 0 ? window.length : offset-start+length+nextBreak
  const prefix = start && !/[\r\n]/.test(source[start-1]) ? '…' : ''
  const suffix = nextBreak < 0 && start+end < source.length && !/[\r\n]/.test(source[start+end]) ? '…' : ''
  return {
    snippet:prefix + window.slice(0,end).replace(/\s/g,' ') + suffix,
    start:offset-start+prefix.length, length:Math.min(length,end-(offset-start))
  }
}

export function prepareSearch(query, regex, exactCase) {
  const expression = regex && query ? new RegExp(query, exactCase ? 'gu' : 'giu') : null
  const needle = exactCase || regex ? query : query.toLowerCase()
  // A literal native search can scan the original buffer. Ordinary typing then
  // needs no lowercase copy of every text file, even when there are no hits.
  // Long patterns, contextual Greek sigma and lone UTF-16 surrogates retain
  // literal string semantics through indexOf below.
  let literal
  if (query && !exactCase && !regex && needle.length <= 1024 && !/[ςσ\uD800-\uDFFF]/u.test(needle)) {
    literal = new RegExp(needle.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'giu')
  }
  const mayMatchExpandedI = !exactCase && !regex && /[i\u0307]/.test(needle)
  // Lowercasing can expand a character (İ → i + combining dot). Locate the
  // original UTF-16 boundaries for the editor and the preview in that rare case.
  let previous, folded, expandedI, nextExpansion, lastExpansion, growth
  // Positions on a page advance through the same buffer. Keep the mapping
  // cursor so later hits don't rescan its entire prefix for every boundary.
  function resetOffsets(text) {
    growth=0;lastExpansion=-1;nextExpansion=text.indexOf('İ')
  }
  function advanceOffset(text) {
    growth++;lastExpansion=nextExpansion;nextExpansion=text.indexOf('İ',lastExpansion+1)
  }
  function sourceOffset(text, offset, endBoundary) {
    if(nextExpansion===undefined || offset<=lastExpansion+growth)resetOffsets(text)
    while(nextExpansion>=0 && nextExpansion+growth+1<offset)advanceOffset(text)
    if(nextExpansion>=0 && nextExpansion+growth+1===offset)return endBoundary?nextExpansion+1:nextExpansion
    return offset-growth
  }
  return function match(text, offset=0) {
    if(offset>text.length)return null
    if (expression) {
      expression.lastIndex=offset
      const value = expression.exec(text)
      return value ? [value.index, value[0].length] : null
    }
    if (previous!==text) {
      previous=text
      folded=null
      nextExpansion=undefined
      expandedI=mayMatchExpandedI && text.includes('İ')
    }
    if (literal && !expandedI) {
      literal.lastIndex=offset
      const value = literal.exec(text)
      if (!value) return null
      // Unicode regex folding also equates (for example) ſ and s; verify the
      // candidate to keep literal results consistent with the slower path.
      if (value[0].toLowerCase() === needle) return [value.index, value[0].length]
    }
    if(folded===null)folded=exactCase ? text : text.toLowerCase()
    let foldedOffset=offset
    if(text.length!==folded.length) {
      if(nextExpansion===undefined || offset<=lastExpansion)resetOffsets(text)
      while(nextExpansion>=0 && nextExpansion<offset)advanceOffset(text)
      foldedOffset+=growth
    }
    const start = folded.indexOf(needle,foldedOffset)
    if (start < 0) return null
    if (text.length === folded.length) return [start, needle.length]
    const from = sourceOffset(text, start, false)
    return [from, sourceOffset(text, start + needle.length, true) - from]
  }
}

function afterMatch(text, start, end) {
  return end>start ? end : end+(text.codePointAt(end)>0xffff ? 2 : 1)
}

export function findOccurrencePage(note, options, cursor) {
  if(!note || Object.hasOwn(note,'sealed') || !options.query || options.field==='tags')return {positions:[]}
  const match=prepareSearch(options.query,options.regex,options.exactCase)
  const fields=options.field ? [options.field] : ['body','title']
  const positions=[]
  for(const field of fields){
    if(cursor && cursor.field!==field)continue
    const text=field==='body' ? note.plain : note.title
    let offset=cursor?.start ?? 0
    cursor=null
    let hit
    while((hit=match(text,offset))){
      const start=hit[0],end=start+hit[1],point={field,start,end}
      if(positions.length===32)return {positions,next:point}
      positions.push(point)
      offset=afterMatch(text,start,end)
    }
  }
  return {positions}
}

export function findNotes(notes, options, preview = searchPreview) {
  const { query, regex, exactCase, pinned, area } = options
  let match
  try {match=prepareSearch(query,regex,exactCase)}
  catch {return {regexError:'syntax'}}
  const matches = [], areaIds = area ? new Set(options.areaIds || [area]) : null
  for (const n of notes) {
    if (Object.hasOwn(n, 'sealed')) continue
    if ((pinned && !n.pinned) || (areaIds && !areaIds.has(n.areaId || '_none')) ||
      (options.type && (n.type || 'text') !== options.type)) continue
    if (!query) {
      const result = {id:n.id, rank:0, modified:n.modified}
      if (!options.deferSnippets) Object.assign(result, {title:[0,0], position:null}, preview(n, result))
      matches.push(result)
      continue
    }
    const field = options.field
    const title = !field || field === 'title' ? match(n.title) : null
    const body = !field || field === 'body' ? match(n.plain) : null
    const tag = field === 'tags' || (!body && !field) ? match(n.tags) : null
    if (!title && !body && !tag) continue
    let position = null
    if (body || title) {
      const [from, size] = body || title
      position = {field:body ? 'body' : 'title', start:from, end:from + size}
    }
    let rank = 0
    if (title) {
      rank = 1
      if (!regex && title[0] === 0) rank = title[1] === n.title.length ? 3 : 2
    }
    const result = {id:n.id, title, position, rank, modified:n.modified}
    if (tag) result.tag = tag
    if(options.includeOccurrences && position && options.field!=='tags'){
      const text=position.field==='body'?n.plain:n.title
      result.multiple=!!((body && title) || match(text,afterMatch(text,position.start,position.end)))
    }
    if (!options.deferSnippets) Object.assign(result, preview(n, result))
    matches.push(result)
  }
  matches.sort((a,b) => b.rank-a.rank || b.modified-a.modified)
  return {matches}
}
export function installSearchWorker(find, preview) {
  let notes = new Map()
  self.onmessage = ({data}) => {
    if (data.notes) notes = new Map(data.notes.map(note=>[note.id,note]))
    for (const id of data.remove || []) notes.delete(id)
    for (const note of data.upsert || []) notes.set(note.id,note)
    if (data.order) notes = new Map(data.order.map(id=>[id,notes.get(id)]))
    if (data.occurrences) {
      const {id,token,options,cursor}=data.occurrences
      try { self.postMessage({occurrences:{token,...findOccurrencePage(notes.get(id),options,cursor)}}) }
      catch { self.postMessage({occurrences:{token,positions:[]}}) }
      return
    }
    if (!data.options) return
    let response
    try {
      response = find(notes.values(),data.options,preview)
    } catch (error) {
      // Some engines compile on the first match, after new RegExp succeeded.
      // A rejected pattern should leave the loaded workspace available for retry.
      if (!data.options.regex || !(error instanceof SyntaxError || error instanceof RangeError)) throw error
      response = {regexError:'complexity'}
    }
    self.postMessage(response)
  }
}
export function searchWorkerSource() {
  return [prepareSearch,afterMatch,findOccurrencePage,findNotes,searchPreview,installSearchWorker].map(fn=>fn.toString()).join('\n')+
    '\ninstallSearchWorker(findNotes, searchPreview)'
}

if (typeof WorkerGlobalScope !== 'undefined' && self instanceof WorkerGlobalScope) installSearchWorker(findNotes,searchPreview)
