import {attachmentName} from './note-attachment.js'

// Equal sections stay implicit. Only save a bounded edit path, even when
// two versions have no words or paragraphs in common.
function gaps(left, right) {
  let start=0, end=left.length, otherEnd=right.length
  while(start<end && start<otherEnd && left[start]===right[start])start++
  while(end>start && otherEnd>start && left[end-1]===right[otherEnd-1]){end--;otherEnd--}
  const width=end-start,height=otherEnd-start
  if(!width && !height)return []
  const fallback=[{from:start,to:end,otherFrom:start,otherTo:otherEnd}]
  const limit=64,zero=limit+1
  if(!width || !height || Math.abs(width-height)>limit)return fallback
  const frontier=new Int32Array(2*limit+3),history=[]
  function insertion(k,d,v){return k===-d || (k!==d && v[zero+k-1]<v[zero+k+1])}
  function backtrack(x,y,d){
    const edits=[]
    while(d>0){
      const k=x-y,previous=history[d],insert=insertion(k,d,previous)
      const before=insert?k+1:k-1
      x=previous[zero+before];y=x-before
      edits.push({from:start+x,to:start+x+(insert?0:1),otherFrom:start+y,otherTo:start+y+(insert?1:0)})
      d--
    }
    const spans=[]
    for(const edit of edits.reverse()){
      const last=spans.at(-1)
      if(last && last.to===edit.from && last.otherTo===edit.otherFrom){last.to=edit.to;last.otherTo=edit.otherTo}
      else spans.push(edit)
    }
    return spans
  }
  for(let d=0;d<=limit;d++){
    history.push(frontier.slice())
    for(let k=-d;k<=d;k+=2){
      let x=insertion(k,d,frontier)?frontier[zero+k+1]:frontier[zero+k-1]+1,y=x-k
      while(x<width && y<height && left[start+x]===right[start+y]){x++;y++}
      if(x>=width && y>=height)return backtrack(x,y,d)
      frontier[zero+k]=x
    }
  }
  return fallback
}

function tokens(text) {
  return text.match(/[\p{L}\p{M}\p{N}_]+|\s+|[^\s]/gu) || []
}

export function textDifferences(text,other){
  if(typeof other!=='string' || text===other)return []
  const result=[]
  function compare(a,b,c,d,depth){
    const leftBoundary=a,rightBoundary=b
    // Clip identical ends before tokenizing. A one-word edit at the end of
    // a large data file requires no token array for the unchanged prefix.
    while(a<b && c<d && text[a]===other[c]){a++;c++}
    while(b>a && d>c && text[b-1]===other[d-1]){b--;d--}
    if(a===b && c===d)return
    if(a>0 && /[\uDC00-\uDFFF]/u.test(text[a]||other[c]||'')){a--;c--}
    if(b<text.length && /[\uDC00-\uDFFF]/u.test(text[b])){b++;d++}
    // Include the complete changed word or number. In "12 May" vs "14 May"
    // the reader should see both dates, not just the second digit.
    const word=/[\p{L}\p{M}\p{N}_]/u
    if(a<b && c<d && word.test(text[a]) && word.test(other[c])){
      const floor=Math.max(leftBoundary,a-256)
      while(a>floor && c>0 && text[a-1]===other[c-1] && word.test(text[a-1])){a--;c--}
    }
    if(a<b && c<d && word.test(text[b-1]) && word.test(other[d-1])){
      const ceiling=Math.min(rightBoundary,b+256)
      while(b<ceiling && d<other.length && text[b]===other[d] && word.test(text[b])){b++;d++}
    }
    const length=b-a,peerLength=d-c
    if(Math.max(length,peerLength)>32768){
      // Distant small edits in a large file often enclose long identical
      // passages. Look near the matching offset before treating it as a rewrite.
      if(depth<6 && Math.min(length,peerLength)>256){
        const mid=a+Math.floor(length/2),expected=c+Math.floor(peerLength/2)
        const anchor=text.slice(mid,mid+64)
        let match=expected
        if(!other.startsWith(anchor,expected)){
          const low=Math.max(c,expected-2048),near=other.slice(low,Math.min(d,expected+2112))
          const pos=near.indexOf(anchor)
          match=pos>=0 && pos===near.lastIndexOf(anchor)?low+pos:-1
        }
        if(match>=c && match+64<=d){
          compare(a,mid,c,match,depth+1)
          compare(mid+64,b,match+64,d,depth+1)
          return
        }
      }
      result.push([a,b]);return
    }
    const words=tokens(text.slice(a,b)),peer=tokens(other.slice(c,d))
    const offsets=[a]
    for(const word of words)offsets.push(offsets.at(-1)+word.length)
    for(const {from,to} of gaps(words,peer))result.push([offsets[from],offsets[to]])
  }
  compare(0,text.length,0,other.length,0)
  return result
}

export function readBlockText(block) {
  if(!block)return ''
  if(block.type==='attachment')return attachmentName(block)
  return typeof block.text==='string'?block.text:Array.isArray(block.runs)?block.runs.map(run=>run?.text || '').join(''):''
}

function blockKey(block) {
  if(block?.id)return block.id // Quick entries have stable identities.
  if(block?.type==='image')return block.src
  return [block?.type,readBlockText(block)].join('\n')
}

export function compareBlocks(blocks,others){
  const edits=gaps(blocks.map(blockKey),others.map(blockKey))
  const pairs=[]
  let i=0,j=0
  for(const {from,to,otherTo} of edits){
    while(i<from)pairs.push([i++,j++])
    while(i<to || j<otherTo)pairs.push([i<to?i++:-1,j<otherTo?j++:-1])
  }
  while(i<blocks.length)pairs.push([i++,j++])
  return pairs
}
