// Only the filename is displayable or searchable. Decode the bytes only when saving.
export function attachmentName(block) {
  const basename = typeof block?.name === 'string' ? block.name.split(/[\\/]/).at(-1) : ''
  return basename.replace(/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/g,'').trim() || 'attachment'
}

export async function saveNoteAttachment(block,dialogTitle) {
  const name = attachmentName(block)
  if (typeof block.data !== 'string') throw Error('Invalid attachment')
  const app = window.go?.main?.App
  if (app) return app.SaveNoteAttachment(name,block.data,dialogTitle)
  const parts = []
  for (let i=0; i<block.data.length; i+=65536) {
    const bytes = atob(block.data.slice(i,i+65536))
    parts.push(Uint8Array.from(bytes,ch=>ch.charCodeAt(0)))
  }
  const url = URL.createObjectURL(new Blob(parts,{type:'application/octet-stream'}))
  const anchor = document.createElement('a')
  anchor.download = name
  anchor.href = url
  document.body.append(anchor)
  try { anchor.click() }
  finally {
    anchor.remove()
    setTimeout(()=>URL.revokeObjectURL(url),1000)
  }
  return true
}
