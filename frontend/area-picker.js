import { areaDisplayName, areaTreeRows } from './areas.js';
import { icon } from './art.js';
import { tr } from './i18n.js';

// One field can find a destination or supply the name for a new folder.
export function areaPicker({anchor, title, areas, allowed = () => true, rootLabel,
  currentId, createIn, choose, create, close, full}) {
  const paths = [], entries = [];
  for (const {area, depth, pathLabel} of areaTreeRows(areas)) {
    if (allowed(area.id)) entries.push({id:area.id, name:areaDisplayName(area),
      parent:depth ? paths[depth-1] : '', color:area.color,
      symbol:area.grid?.stages ? 'track' : area.grid ? 'slots' : 'folder',
      disabled:full?.has(area.id) ? tr('Недостаточно мест','Not enough slots') : '',
      size:!area.name && area.grid ? area.grid.cols+' × '+area.grid.rows : ''});
    paths[depth] = pathLabel;
  }
  if (rootLabel && allowed(null)) entries.unshift({id:null, name:rootLabel, symbol:'layers', parent:''});
  return destinationPicker({anchor,title,entries,currentId,createIn,choose,create,close,
    placeholder:create?tr('Найти или создать папку','Find or create a folder'):tr('Найти папку или сетку','Find a folder or grid'),
    noResults:tr('Нет подходящих папок или сеток','No matching folders or grids')});
}

export function destinationPicker({anchor,title,entries,currentId,createIn,choose,create,close,placeholder,noResults,heading}) {
  const box = document.createElement('section');
  box.className = 'area-picker';
  box.setAttribute('role', 'dialog');
  box.setAttribute('aria-label', title);
  box.anchor = anchor instanceof Element ? anchor : null;
  const input = document.createElement('input'), list = document.createElement('div');
  const origin=box.anchor || document.activeElement;
  if(heading){
    const caption=document.createElement('strong');
    caption.textContent=caption.title=heading;
    caption.className='area-picker-caption';
    box.append(caption);
  }
  input.type = 'text'; input.maxLength = 80; input.autocomplete = 'off';
  list.className = 'area-picker-list';
  box.append(input, list);
  let naming = !!create && !entries.length, active = null, raf = 0;
  function row(symbol, name, detail, action) {
    const b = document.createElement('button'), label = document.createElement('span');
    b.type = 'button'; b.innerHTML = icon(symbol);
    const primary = document.createElement('strong'); primary.textContent = name;
    label.append(primary);
    if (detail) {
      const pathLabel = document.createElement('small'); pathLabel.textContent = detail; label.append(pathLabel);
    }
    b.append(label); b.onclick = action;
    return b;
  }
  function render() {
    const query = input.value.trim(), term = query.toLocaleLowerCase();
    const found = naming ? [] : entries.filter(entry =>
      (entry.parent + ' / ' + entry.name).toLocaleLowerCase().includes(term));
    input.placeholder = naming ? tr('Название новой папки','New folder name') : placeholder;
    input.setAttribute('aria-label', input.placeholder);
    list.replaceChildren();
    list.scrollTop=0;
    const exact=found.findIndex(entry=>entry.name.toLocaleLowerCase()===term);
    if(exact>0)found.unshift(...found.splice(exact,1));
    function page(offset){
      const add=list.querySelector('.area-picker-create');
      for (const entry of found.slice(offset,offset+48)) {
        const detail=[entry.disabled,entry.parent,entry.size].filter(Boolean).join(' · ');
        const b = row(entry.symbol, entry.name, detail, () => choose(entry.id));
        b.title=detail?entry.name+' · '+detail:entry.name;
        b.disabled=!!entry.disabled || entry.id === currentId;
        if (entry.color) b.firstElementChild.style.color = entry.color;
        if (entry.id === currentId) b.insertAdjacentHTML('beforeend',icon('check'));
        list.insertBefore(b,add);
      }
      if(found.length>offset+48){
        const more=row('more',tr('Показать ещё','Show more'),'',()=>{
          const index=Array.from(list.children).indexOf(more);
          more.remove();page(offset+48);
          const buttons=Array.from(list.children).slice(index);
          (buttons.find(b=>!b.disabled) || input).focus();
        });
        list.insertBefore(more,add);
      }
    }
    page(0);
    active = exact>=0 ? list.firstElementChild : list.querySelector('button:enabled');
    if (create) {
      const label = query ? tr('Создать «{name}»','Create “{name}”',{name:query}) : tr('Новая папка…','New folder…');
      const add = row('plus', label, createIn, () => {
        if (query) create(query);
        else { naming = true; render(); input.focus(); }
      });
      add.className = 'area-picker-create';
      add.disabled = naming && !query;
      list.append(add);
      if (!active || naming) active = add;
    } else if (!found.length) {
      const empty = document.createElement('p'); empty.textContent = noResults; list.append(empty);
    }
    active?.classList.add('area-picker-current');
  }
  input.oninput = render;
  box.onkeydown = event => {
    if (event.isComposing) return;
    if (event.key === 'Escape') {
      event.preventDefault(); event.stopPropagation(); close(); origin?.focus({preventScroll:true}); return;
    }
    if (event.key === 'Enter' && event.target === input) {
      event.preventDefault(); active?.click(); return;
    }
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      const targets = [input, ...list.querySelectorAll('button:enabled')];
      const index = targets.indexOf(document.activeElement);
      const next = index + (event.key === 'ArrowDown' ? 1 : -1);
      event.preventDefault(); targets[(next + targets.length) % targets.length].focus();
    }
  };
  box.onfocusout = event => { if (event.relatedTarget && !box.contains(event.relatedTarget)) close(); };
  function place() {
    raf = 0;
    if (!box.isConnected) return;
    if (box.anchor && !box.anchor.isConnected) { close(); return; }
    const rect = box.anchor ? box.anchor.getBoundingClientRect() : anchor;
    const x = rect.left ?? rect.x, y = rect.bottom ?? rect.y, gap = 6;
    const top = y + gap + box.offsetHeight <= innerHeight ? y + gap : (rect.top ?? y) - gap - box.offsetHeight;
    box.style.left = Math.max(gap, Math.min(x, innerWidth - box.offsetWidth - gap)) + 'px';
    box.style.top = Math.max(gap, Math.min(top, innerHeight - box.offsetHeight - gap)) + 'px';
  }
  function schedule() { if (!raf) raf = requestAnimationFrame(place); }
  const events = new AbortController(), size = new ResizeObserver(schedule), movement = new MutationObserver(schedule);
  size.observe(box);
  if (box.anchor) {
    size.observe(box.anchor); movement.observe(box.anchor,{attributes:true,attributeFilter:['style','hidden']});
  }
  window.addEventListener('scroll',schedule,{capture:true,signal:events.signal});
  window.addEventListener('resize',schedule,{signal:events.signal});
  box.dispose = () => { events.abort(); size.disconnect(); movement.disconnect(); cancelAnimationFrame(raf); };
  document.body.append(box); render(); place(); input.focus({preventScroll:true});
  return box;
}
