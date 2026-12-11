import { importScene } from './board-files.js';
import { drawingMarkdown, embeddedDrawingFiles, isDrawingPath, isStandaloneDrawing, parseDrawingScene } from './excalidraw-source.js';
import { tr } from './i18n.js';

function drawingBlock(scene, budget = {remaining:16 * 1024 * 1024}) {
  let omitted = 0;
  const board = importScene(scene, {
    onOmitted:() => omitted++,
    acceptImage(src) {
      if (src.length > budget.remaining) return false;
      budget.remaining -= src.length;
      return true;
    }
  });
  return {block:{type:'drawing', presentation:'drawing', board}, omitted};
}

function sourceAttachment(text, name) {
  const bytes = new TextEncoder().encode(text);
  const chunks = [];
  for (let i = 0; i < bytes.length; i += 8192) chunks.push(String.fromCharCode(...bytes.subarray(i, i + 8192)));
  return {type:'attachment', name, data:btoa(chunks.join(''))};
}

function drawingNotice(message) {
  return {type:'paragraph', runs:[{text:message}]};
}

function partialNotice() {
  return drawingNotice(tr(
    'Часть объектов не удалось отобразить. Исходный рисунок сохранён ниже.',
    'Some objects could not be displayed. The original drawing is preserved below.'
  ));
}

export function readDrawingNote(path, source, resolveImage, {scenes, images}) {
  const standalone = isStandaloneDrawing(path);
  const wrapped = standalone ? null : drawingMarkdown(source, isDrawingPath(path));
  if (!standalone && !wrapped) return null;
  const name = path.split('/').at(-1);
  try {
    const scene = parseDrawingScene(wrapped?.source ?? source, wrapped?.encoding, scenes);
    if (wrapped && Array.isArray(scene?.elements)) {
      // Resolve only files bundled alongside the drawing. No remote or local
      // paths are loaded at view time.
      const files = Object.assign(Object.create(null), scene.files);
      for (const [id, file] of embeddedDrawingFiles(wrapped.metadata, resolveImage))
        if (!Object.hasOwn(files, id)) files[id] = file;
      scene.files = files;
    }
    const {block, omitted} = drawingBlock(scene, images);
    const blocks = block.board.elements.length || !omitted ? [block] : [];
    if (omitted) blocks.push(partialNotice(), sourceAttachment(source, name));
    return {blocks, before:wrapped?.before ?? '', after:wrapped?.after ?? ''};
  } catch {
    // Keep an unreadable drawing recoverable. For Markdown also keep any
    // ordinary note content outside the drawing section.
    return {blocks:[
      drawingNotice(tr('Не удалось открыть рисунок Excalidraw.', 'Could not open the Excalidraw drawing.')),
      sourceAttachment(source, name)
    ], before:wrapped?.before ?? '', after:wrapped?.after ?? ''};
  }
}

function legacyScene(block) {
  if (block?.type === 'code' && typeof block.text === 'string') {
    const encoding = block.language === 'json' || block.text.trimStart().startsWith('{') ? 'json' : 'compressed-json';
    return parseDrawingScene(block.text, encoding);
  }
  if (block?.type === 'attachment' && isStandaloneDrawing(block.name ?? '') && typeof block.data === 'string') {
    if (block.data.length > 24 * 1024 * 1024) return null;
    const text = new TextDecoder('utf-8', {fatal:true}).decode(Uint8Array.from(atob(block.data), char => char.charCodeAt(0)));
    return parseDrawingScene(text);
  }
  return null;
}

// Old imports stored the drawing fence as a code block or a file attachment.
// Convert only a validated scene and keep any source that we cannot represent.
export function displayLegacyDrawing(title, body) {
  if (body.some(block => block?.type === 'drawing')) return body;
  const named = isDrawingPath(title ?? '');
  const marked = named || body.some(block => block?.type === 'code' &&
    block.language === 'yaml' && /^excalidraw-plugin\s*:/im.test(block.text));
  if (!marked && !body.some(block => block?.type === 'attachment' && isStandaloneDrawing(block.name ?? ''))) return body;
  for (const [index, original] of body.entries()) {
    if (!['code', 'attachment'].includes(original?.type)) continue;
    if (original?.type === 'code' && !marked) continue;
    try {
      const {block, omitted} = drawingBlock(legacyScene(original));
      if (omitted && !block.board.elements.length) continue;
      return [...body.slice(0, index), block, ...(omitted ? [partialNotice(), original] : []), ...body.slice(index + 1)];
    } catch { /* Leave existing notes untouched if a scene cannot be read. */ }
  }
  return body;
}
