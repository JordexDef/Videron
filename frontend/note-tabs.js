import { icon } from './art.js';
import { iconSvg } from './icons/node-art.js';
import { tr } from './i18n.js';
import { animateTitleSpoiler } from './note-title-particles.js';
import { shortcutLabel,shortcutAria,isMacPlatform } from './shortcuts.js';

const kindIcon = { text: 'newTextNote', canvas: 'newCanvas', data: 'newData', quick: 'newQuick', folder: 'folder' };

export function mountNoteTabs(root, { onOpen, onClose, onMove, onTravel, onReopen, onFocusMode }) {
  const doc = root.ownerDocument;
  const bar = root.parentElement;
  const picker = bar.querySelector('.note-tab-picker');
  function control(name,run){
    const b=doc.createElement('button');
    b.className='icon-button note-tab-control';
    b.type='button';
    b.innerHTML=icon(name);
    b.onmousedown=e=>{if(!e.button)e.preventDefault()};
    b.onclick=run;
    return b;
  }
  function label(button,text,hint){
    button.title=shortcutLabel(text+' ('+hint+')');
    button.setAttribute('aria-label',text);
    button.setAttribute('aria-keyshortcuts',shortcutAria(hint));
  }
  const prev=control('back',()=>onTravel(-1)), next=control('back',()=>onTravel(1));
  next.classList.add('tab-next');
  const reopen=control('restoreTab',onReopen), focusButton=control('fit',onFocusMode);
  const sidebarToggle=doc.getElementById('sidebar-toggle');
  focusButton.classList.add('tab-reading-mode');
  bar.prepend(prev,next);
  bar.append(reopen,focusButton);
  function navigation(back,forward,editing,closed){
    prev.disabled=!back;next.disabled=!forward;
    reopen.hidden=!closed;
    if(bar.hidden && closed && sidebarToggle){
      if(sidebarToggle.nextElementSibling!==reopen)sidebarToggle.after(reopen);
    }else if(reopen.parentNode!==bar)focusButton.before(reopen);
    focusButton.hidden=!editing;
    label(prev,tr('Назад','Back'),isMacPlatform()?'Meta+[':'Alt+ArrowLeft');
    label(next,tr('Вперёд','Forward'),isMacPlatform()?'Meta+]':'Alt+ArrowRight');
    label(reopen,tr('Вернуть закрытую вкладку','Reopen closed tab'),'Ctrl+Shift+T');
    label(focusButton,tr('Режим сосредоточения','Focus mode'),'F8');
    updateOverflow();
  }
  const list = picker.querySelector('select');
  const folderTarget = doc.createElement('div');
  folderTarget.className = 'folder-tab-target';
  folderTarget.setAttribute('aria-hidden', 'true');
  folderTarget.hidden = true;
  doc.body.append(folderTarget);
  const tabs = new Map();
  let order = [];
  let selected = null;
  let roving = null;
  let stripWidth = 0;
  let drag = null;
  let drop = null;
  let frame = 0;
  let ignoreClick = false;

  function makeTab({ key, id, type }) {
    const item = doc.createElement('div');
    item.className = 'note-tab';
    item.dataset.tabKey = key;
    if (type === 'folder') item.dataset.folderId = id;
    else item.dataset.noteId = id;
    const open = doc.createElement('button');
    open.type = 'button';
    open.className = 'note-tab-open';
    open.tabIndex = -1;
    const symbol = doc.createElement('span');
    symbol.className = 'note-tab-icon';
    symbol.setAttribute('aria-hidden', 'true');
    const title = doc.createElement('span');
    title.className = 'note-tab-title';
    const close = doc.createElement('button');
    close.type = 'button';
    close.className = 'note-tab-close';
    close.tabIndex = -1;
    close.innerHTML = icon('x');
    open.append(symbol, title);
    item.append(open, close);
    open.addEventListener('click', event => {
      if (!ignoreClick || event.detail === 0) onOpen(key);
      ignoreClick = false;
    });
    close.addEventListener('click', event => onClose(key, event.detail === 0));
    close.addEventListener('pointerdown',event=>{
      if(event.button===0 && doc.activeElement?.closest('.vd-editor'))event.preventDefault();
    });
    open.addEventListener('pointerdown', event => {
      if (!event.isPrimary || event.button !== 0 || drag) return;
      // Let the unlock dialog restore focus to the editor on cancellation.
      if(doc.activeElement?.closest('.vd-editor'))event.preventDefault();
      ignoreClick = false;
      drag = { id: key, pointer: event.pointerId, x: event.clientX, y: event.clientY, active: false };
      open.setPointerCapture(event.pointerId);
    });
    const option = doc.createElement('option');
    option.value = key;
    return { item, open, close, option, symbol, title, label: null, locked: null, art: null, color: null };
  }

  function paintTab(view, tab, active) {
    const locked = !!tab.locked;
    const title = locked ? tr('Зашифрованная заметка', 'Encrypted note') : tab.title || tr('Без названия', 'Untitled');
    const number = tab.ordinal ? ' '+tab.ordinal : '';
    const label = !locked && tab.context ? title+' · '+tab.context+number : title;
    const closeLabel = tr('Закрыть вкладку', 'Close tab');
    if (view.label !== label || view.locked !== locked || view.context !== tab.context || view.ordinal !== tab.ordinal) {
      view.label = label;
      view.locked = locked;
      view.context = tab.context;
      view.ordinal = tab.ordinal;
      view.open.title = label;
      view.open.setAttribute('aria-label', label);
      view.option.textContent = label;
      if (locked) {
        const mask = doc.createElement('span');
        mask.className = 'note-title-spoiler';
        mask.setAttribute('aria-hidden', 'true');
        animateTitleSpoiler(mask);
        view.title.replaceChildren(mask);
      } else {
        const name=doc.createElement('span');
        name.className='note-tab-name';
        name.textContent=title;
        view.title.replaceChildren(name);
        if(tab.context){
          const suffix=doc.createElement('span');
          suffix.className='note-tab-context';
          const path=doc.createElement('span');
          path.textContent=' · '+tab.context;
          suffix.append(path,number);
          view.title.append(suffix);
        }
      }
    }
    const action = `${closeLabel}: ${label}`;
    view.close.title = closeLabel;
    view.close.setAttribute('aria-label', action);
    const fallback = locked ? 'lock' : kindIcon[tab.type] || kindIcon.text;
    const art = tab.icon || fallback;
    if (view.art !== art) {
      view.art = art;
      const svg = iconSvg(tab.icon);
      if (svg) view.symbol.replaceChildren(svg);
      else view.symbol.innerHTML = icon(fallback);
    }
    if (view.color !== tab.color) {
      view.color = tab.color;
      view.item.style.setProperty('--note-tab-tint', tab.color || '');
    }
    view.item.classList.toggle('is-active', active);
    view.open.setAttribute('aria-pressed', String(active));
  }

  function focus(id) {
    const view = tabs.get(id);
    if (!view) return false;
    view.open.focus({ preventScroll: true });
    view.item.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    return true;
  }

  function setRoving(id) {
    if (roving === id) return;
    const previous = tabs.get(roving);
    if (previous) previous.open.tabIndex = previous.close.tabIndex = -1;
    roving = id;
    const current = tabs.get(id);
    if (current) current.open.tabIndex = current.close.tabIndex = 0;
  }

  function updateOverflow() {
    if (bar.hidden) return;
    // Measure against the full strip so that the picker can disappear again.
    const width = root.clientWidth + (picker.hidden?0:picker.offsetWidth+9);
    const overflow = root.scrollWidth > width;
    const resized = width !== stripWidth || overflow === picker.hidden;
    stripWidth = width;
    if (!overflow && picker.contains(doc.activeElement)) focus(roving);
    picker.hidden = !overflow;
    if (overflow && resized) {
      const id = doc.activeElement.closest('.note-tab')?.dataset.tabKey ?? selected;
      tabs.get(id)?.item.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    }
  }
  const observer = new ResizeObserver(updateOverflow);
  observer.observe(bar);
  root.addEventListener('focusin', event => {
    const id = event.target.closest('.note-tab')?.dataset.tabKey;
    if (id) setRoving(id);
  });
  list.addEventListener('change', () => {
    const target = list.value;
    list.selectedIndex = order.indexOf(selected);
    if (tabs.has(target)) onOpen(target);
  });

  function update(records, activeId) {
    if (drag && !records.some(tab => tab.key === drag.id)) finishDrag(false);
    const nextOrder = records.map(tab => tab.key);
    const keep = new Set(nextOrder);
    const oldFocus = doc.activeElement;
    for (const [id, view] of tabs) {
      if (keep.has(id)) continue;
      view.item.remove();
      view.option.remove();
      tabs.delete(id);
    }
    let next = root.firstElementChild;
    let nextOption = list.firstElementChild;
    for (const tab of records) {
      let view = tabs.get(tab.key);
      if (!view) tabs.set(tab.key, view = makeTab(tab));
      paintTab(view, tab, tab.key === activeId);
      if (view.item !== next) root.insertBefore(view.item, next);
      if (view.option !== nextOption) list.insertBefore(view.option, nextOption);
      next = view.item.nextElementSibling;
      nextOption = view.option.nextElementSibling;
    }
    order = nextOrder;
    root.setAttribute('aria-label', tr('Открытые вкладки', 'Open tabs'));
    list.title = tr('Все открытые вкладки', 'All open tabs');
    list.setAttribute('aria-label', list.title);
    list.selectedIndex = order.indexOf(activeId);
    bar.hidden = records.length === 0;
    if(bar.hidden && reopen.parentNode!==bar)reopen.hidden=true;
    doc.documentElement.classList.toggle('has-note-tabs', !bar.hidden);
    const focused = oldFocus?.closest('.note-tab')?.dataset.tabKey;
    setRoving(tabs.has(focused) ? focused : activeId ?? (tabs.has(roving) ? roving : order[0]));
    updateOverflow();
    if (root.contains(oldFocus) && doc.activeElement !== oldFocus) oldFocus.focus({ preventScroll: true });
    if (activeId !== selected) {
      selected = activeId;
      tabs.get(selected)?.item.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    }
  }

  function clearDrop() {
    if (drop) delete drop.item.dataset.drop;
    drop = null;
  }

  function markDrop(x, movingId = null) {
    const otherIds = order.filter(id => id !== movingId);
    const before = otherIds.find(id => {
      const rect = tabs.get(id).item.getBoundingClientRect();
      return x < rect.left + rect.width / 2;
    });
    const item = tabs.get(before ?? otherIds.at(-1))?.item;
    if (item === drop?.item && before === drop?.before) return;
    clearDrop();
    if (item) item.dataset.drop = before ? 'before' : 'after';
    drop = item ? { item, before } : null;
  }

  function folderDrop(point, key) {
    if (!point) {
      folderTarget.hidden = true;
      bar.classList.remove('is-folder-drop-target');
      if (!drag) clearDrop();
      return null;
    }
    const showHint = bar.hidden;
    const hint = tr('Перетащите сюда, чтобы открыть папку во вкладке', 'Drop here to open the folder in a tab');
    if (folderTarget.textContent !== hint) folderTarget.textContent = hint;
    folderTarget.hidden = !showHint;
    const { x, y } = point;
    const box = (showHint ? folderTarget : bar).getBoundingClientRect();
    const hovered = x >= box.left && x < box.right && y >= box.top && y < box.bottom;
    folderTarget.classList.toggle('is-over', hovered);
    bar.classList.toggle('is-folder-drop-target', hovered);
    if (!hovered) {
      clearDrop();
      return null;
    }
    markDrop(x, key);
    return { before: drop?.before ?? null };
  }

  function scrollDrag() {
    frame = 0;
    if (!drag?.active) return;
    const rect = root.getBoundingClientRect();
    const left = drag.x - rect.left, right = rect.right - drag.x;
    const speed = left < 28 ? -8 : right < 28 ? 8 : 0;
    const old = root.scrollLeft;
    root.scrollLeft += speed;
    if (root.scrollLeft !== old) {
      markDrop(drag.x, drag.id);
      frame = requestAnimationFrame(scrollDrag);
    }
  }

  function finishDrag(move) {
    const { id, active } = drag;
    if (frame) cancelAnimationFrame(frame);
    frame = 0;
    drag = null;
    root.classList.remove('is-dragging');
    tabs.get(id)?.item.classList.remove('is-dragging');
    const target = drop;
    clearDrop();
    if (!active) return;
    ignoreClick = true;
    if (move && target) {
      const nextId = order[order.indexOf(id) + 1];
      if (nextId !== target.before) onMove(id, target.before ?? null);
    }
  }

  root.addEventListener('pointermove', event => {
    if (drag?.pointer !== event.pointerId) return;
    if (!drag.active) {
      if (order.length < 2 || Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 5) return;
      drag.active = true;
      root.classList.add('is-dragging');
      tabs.get(drag.id).item.classList.add('is-dragging');
    }
    drag.x = event.clientX;
    markDrop(drag.x, drag.id);
    if (!frame) frame = requestAnimationFrame(scrollDrag);
  });
  root.addEventListener('pointerup', event => {
    if (drag?.pointer === event.pointerId) {
      const rect = root.getBoundingClientRect();
      finishDrag(event.clientY >= rect.top && event.clientY <= rect.bottom);
    }
  });
  for (const type of ['pointercancel', 'lostpointercapture']) {
    root.addEventListener(type, event => {
      if (drag?.pointer === event.pointerId) finishDrag(false);
    });
  }
  root.addEventListener('wheel', event => {
    if (event.ctrlKey || !event.deltaY || event.deltaX || root.scrollWidth <= root.clientWidth) return;
    event.preventDefault();
    root.scrollLeft += event.deltaY * (event.deltaMode === 1 ? 16 : 1);
  }, { passive: false });

  root.addEventListener('keydown', event => {
    const id = event.target.closest('.note-tab')?.dataset.tabKey;
    const index = order.indexOf(id);
    if (index < 0 || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const delta = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
    if (event.altKey && !delta) return;
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? order.length - 1 : index + delta;
    if (!delta && event.key !== 'Home' && event.key !== 'End' && event.key !== 'Delete') return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === 'Delete') onClose(id, true);
    else if (event.altKey && order[next]) {
      onMove(id, (delta > 0 ? order[next + 1] : order[next]) ?? null);
      focus(id);
    } else focus(order[Math.max(0, Math.min(order.length - 1, next))]);
  });

  return { update, focus, folderDrop, navigation };
}
