// Obsidian's Excalidraw plugin wraps LZ-String Base64 across multiple lines.
// Bound both the decoded JSON and its dictionary before importing a scene.
const maxSceneLength = 16 * 1024 * 1024;
const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
export const isDrawingPath = path => /\.excalidraw(?:\.md|\.markdown)?$/i.test(path);
export const isStandaloneDrawing = path => /\.excalidraw$/i.test(path);

function decodeCompressedScene(source, limit) {
  const data = source.replace(/\s/g, '').replace(/={1,3}$/, '');
  if (!data || /[^A-Za-z0-9+/]/.test(data)) throw new Error('Invalid compressed drawing');
  let offset = 0, bit = 0, group = 0;
  const read = size => {
    let value = 0;
    for (let i = 0; i < size; i++) {
      if (!bit) {
        if (offset >= data.length) throw new Error('Truncated compressed drawing');
        group = alphabet.indexOf(data[offset++]);
        bit = 32;
      }
      if (group & bit) value |= 1 << i;
      bit >>= 1;
    }
    return value;
  };
  let width = 2;
  const dictionary = [null, null, null], output = [];
  function add(value) {
    dictionary.push(value);
    if (dictionary.length >= 2 ** width) width++;
  }
  let previous, length = 0;
  while (true) {
    const code = read(width);
    if (code === 2) return output.join('');
    let entry;
    if (code === 0 || code === 1) {
      entry = String.fromCharCode(read(code === 0 ? 8 : 16));
      add(entry);
    } else if (code === dictionary.length && previous) {
      entry = previous + previous[0];
    } else {
      entry = dictionary[code];
    }
    if (!entry) throw new Error('Invalid compressed drawing code');
    length += entry.length;
    if (length > limit || dictionary.length > 1024 * 1024)
      throw new Error('Compressed drawing is too large');
    output.push(entry);
    if (previous) add(previous + entry[0]);
    previous = entry;
  }
}

export function parseDrawingScene(source, encoding = 'json', budget) {
  if (source.length > maxSceneLength) throw new Error('Drawing is too large');
  const limit = Math.min(maxSceneLength, budget?.remaining ?? maxSceneLength);
  const text = encoding === 'compressed-json' ? decodeCompressedScene(source, limit) : source.replace(/^\uFEFF/, '');
  if (text.length > limit) throw new Error('Drawing is too large');
  if (budget) budget.remaining -= text.length;
  return JSON.parse(text);
}

export function drawingMarkdown(source, named = false) {
  const text = source.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n');
  const firstEnd = text.startsWith('---\n') ? text.indexOf('\n---\n', 4) : -1;
  if (!named && (firstEnd < 0 || !/^excalidraw-plugin\s*:/im.test(text.slice(4, firstEnd)))) return null;
  const section = /^(?:%%[ \t]*\n(?:[ \t]*\n)*)?#{1,2} Drawing[ \t]*\n(?:[ \t]*\n)*(`{3,})(json|compressed-json)[ \t]*\n([\s\S]*?)^\1[ \t]*(?:\n|$)(?:%%[ \t]*(?:\n|$))?/im;
  const match = section.exec(text);
  if (!match) return null;
  const before = text.slice(0, match.index);
  const metadata = /^(?:%%[ \t]*\n(?:[ \t]*\n)*)?#{1,2} (?:Excalidraw Data|Text Elements|Embedded Files|Element Links)[ \t]*$/im.exec(before);
  return {
    source: match[3], encoding: match[2].toLowerCase(),
    metadata: metadata ? before.slice(metadata.index) : '',
    before: metadata ? before.slice(0, metadata.index) : before,
    after: text.slice(match.index + match[0].length)
  };
}

export function embeddedDrawingFiles(metadata, resolveImage) {
  const entries = new Map();
  const section = /^#{1,2} Embedded files[ \t]*\n([\s\S]*?)(?=^#{1,2} |(?![\s\S]))/im.exec(metadata)?.[1];
  if (!section) return entries;
  for (const match of section.matchAll(/^([\w-]+):[ \t]*!?\[\[([^\]\n]+)\]\]/gm)) {
    const path = match[2].split('|', 1)[0];
    const src = resolveImage(path);
    if (src) entries.set(match[1], {dataURL:src});
  }
  return entries;
}
