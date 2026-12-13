// Views belong to this device. Only explicit choices are recorded, keeping
// folder labels, note content and camera positions out of this preference.
const storageKey = 'videron.folder-views.v1';
const maxEntries = 512;
const validId = id => typeof id === 'string' && id.length > 0 && id.length <= 256;
const key = (spaceId,folderId) => JSON.stringify([spaceId,folderId]);
const valid = (mode,sort,size) => (mode === 'tiles' || mode === 'map') &&
  (sort === 'name' || sort === 'date') && Number.isInteger(size) && size >= 0 && size <= 2;

const views = new Map();
try {
  const saved = JSON.parse(localStorage.getItem(storageKey));
  if (Array.isArray(saved)) for (const row of saved.slice(-maxEntries)) {
    if (!Array.isArray(row) || row.length !== 5) continue;
    const [spaceId,folderId,mode,sort,size] = row;
    if (validId(spaceId) && validId(folderId) && valid(mode,sort,size)) {
      views.set(key(spaceId,folderId),row);
    }
  }
} catch { /* Missing or unavailable storage starts with the default view. */ }

function persist() {
  try {
    if (views.size) localStorage.setItem(storageKey,JSON.stringify([...views.values()]));
    else localStorage.removeItem(storageKey);
  } catch { /* Retain the current choices in memory for this session. */ }
}

export function getFolderPreferences(spaceId,folderId) {
  if (!validId(spaceId) || !validId(folderId)) return null;
  const entry = views.get(key(spaceId,folderId));
  if (!entry) return null;
  const [,,mode,sort,size] = entry;
  return {mode,sort,size};
}

export function setFolderPreferences(spaceId,folderId,preferences) {
  if (!validId(spaceId) || !validId(folderId)) return;
  const {mode='tiles',sort='name',size=1} = {...getFolderPreferences(spaceId,folderId),...preferences};
  if (!valid(mode,sort,size)) return;
  const id = key(spaceId,folderId);
  views.delete(id);
  views.set(id,[spaceId,folderId,mode,sort,size]);
  if (views.size > maxEntries) views.delete(views.keys().next().value);
  persist();
}

export function forgetFolderPreferences(spaceId) {
  const before = views.size;
  for (const [id,entry] of views) if (entry[0] === spaceId) views.delete(id);
  if (before !== views.size) persist();
}

function modified(row) {
  if (Number.isFinite(row.modified)) return row.modified;
  if (Number.isFinite(row.item.modified)) return row.item.modified;
  return Number.isFinite(row.item.created) ? row.item.created : 0;
}

// Use only the display label, which already accounts for locked notes.
// Sorting a copy preserves the map's draw order and the workspace records.
export function orderedFolderTiles(rows,sort,language) {
  const compare = new Intl.Collator(language,{numeric:true,sensitivity:'base'}).compare;
  return [...rows].sort((a,b) => Number(b.kind === 'child') - Number(a.kind === 'child') ||
    (sort === 'date' ? modified(b) - modified(a) : 0) || compare(a.label,b.label));
}
