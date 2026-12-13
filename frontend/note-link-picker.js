import { areaTreeRows } from './areas.js';
import { destinationPicker } from './area-picker.js';
import { tr } from './i18n.js';
import { isProtectedNote, protectedNoteTitle } from './note-vault.js';

// Links are map metadata. Only use map-safe labels and folder paths for
// matching, even if a separate note's editor key is still in memory.
export function noteLinkPicker({space,source,noteTitle,anchor,choose,close}){
  const label=note=>isProtectedNote(note)?protectedNoteTitle():noteTitle(note);
  const paths=new Map(areaTreeRows(space.areas).map(row=>[row.area.id,row.pathLabel]));
  const root=tr('Основная карта','Main map');
  const links=new Set(source.links);
  const entries=[];
  for(const note of space.notes){
    if(note.id===source.id)continue;
    const linked=links.has(note.id) || note.links?.includes(source.id);
    entries.push({id:note.id,name:label(note),parent:paths.get(note.areaId) || root,
      symbol:isProtectedNote(note)?'lock':({canvas:'board',quick:'newQuick',data:'newData'}[note.type] || 'newTextNote'),
      disabled:linked?tr('Уже связаны','Already linked'):'',
      nearby:(source.areaId??null)===(note.areaId??null),modified:note.modified||0});
  }
  entries.sort((a,b)=>Number(!!a.disabled)-Number(!!b.disabled) || Number(b.nearby)-Number(a.nearby) || b.modified-a.modified);
  return destinationPicker({anchor,entries,choose,close,
    title:tr('Связать с заметкой','Link to another note'),
    heading:tr('Связать «{name}» с…','Link “{name}” to…',{name:label(source)}),
    placeholder:tr('Название заметки или папки','Note or folder name'),
    noResults:tr('Нет подходящих заметок','No matching notes')});
}
