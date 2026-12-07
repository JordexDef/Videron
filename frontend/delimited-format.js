// Inspect complete records only. The caller supplies one extra character so an
// incomplete record at the sample boundary never decides the format.
export const delimiterSampleLimit = 8192

export function detectDelimitedFormat(sample) {
  const end = Math.min(sample.length, delimiterSampleLimit)
  const rows = []
  let quoted = false, start = 0, commas = 0, tabs = 0
  for (let i = 0; i < end && rows.length < 8; i++) {
    const c = sample[i]
    if (c === '"') quoted = !quoted
    if (quoted) continue
    if (c === ',') commas++
    if (c === '\t') tabs++
    if (c !== '\r' && c !== '\n') continue
    if (i > start) rows.push([commas, tabs])
    if (c === '\r' && sample[i+1] === '\n') i++
    start = i+1
    commas = tabs = 0
  }
  if (rows.length < 8 && start < end && end === sample.length && !quoted) rows.push([commas, tabs])
  if (rows.length < 2) return null
  const consistent = column => rows[0][column] > 0 && rows.every(row => row[column] === rows[0][column])
  const csv = consistent(0), tsv = consistent(1)
  if (csv === tsv) return null
  return csv ? 'csv' : 'tsv'
}
