export const dataExtensions = Object.freeze({
  txt:'text', log:'text', csv:'csv', tsv:'tsv', json:'json', jsonl:'jsonl', ndjson:'jsonl',
  js:'javascript', mjs:'javascript', cjs:'javascript', ts:'typescript', py:'python',
  sql:'sql', html:'html', htm:'html', css:'css'
})

export function dataFileLanguage(name) {
  const suffix = /\.([^.]+)$/.exec(name)?.[1].toLowerCase()
  return Object.hasOwn(dataExtensions,suffix) ? dataExtensions[suffix] : null
}

export function readTextFile(file,signal) {
  const reader = new FileReader()
  return new Promise((resolve,reject) => {
    const abort = () => reader.abort()
    if (signal?.aborted) {reject(new DOMException('Cancelled','AbortError')); return}
    signal?.addEventListener('abort',abort,{once:true})
    reader.onloadend = () => {
      signal?.removeEventListener('abort',abort)
      if (signal?.aborted) {reject(new DOMException('Cancelled','AbortError')); return}
      if (reader.error) {reject(reader.error); return}
      const bytes = new Uint8Array(reader.result)
      const encoding = bytes[0] === 255 && bytes[1] === 254 ? 'utf-16le' :
        bytes[0] === 254 && bytes[1] === 255 ? 'utf-16be' : 'utf-8'
      try {resolve(new TextDecoder(encoding,{fatal:true}).decode(bytes))}
      catch {reject(new Error('encoding'))}
    }
    reader.readAsArrayBuffer(file)
  })
}
