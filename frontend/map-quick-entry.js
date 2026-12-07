import {icon} from './art.js';
import {tr} from './i18n.js';
import {voiceBackend} from './voice-capture.js';

export function mountMapQuickEntry(canvas, canCapture, onCapture, requestFrame) {
  const group = document.createElement('div'), button = document.createElement('button');
  group.className = 'map-quick-actions';
  button.type = 'button';
  button.className = 'map-quick-entry';
  button.setAttribute('aria-haspopup', 'dialog');
  button.innerHTML = icon('plus');
  const caption = document.createElement('span');
  button.append(caption);
  const mic = document.createElement('button');
  mic.type = 'button';
  mic.className = 'map-quick-dictate';
  mic.setAttribute('aria-haspopup','dialog');
  mic.innerHTML = icon('microphone');
  group.append(button,mic);
  group.hidden = true;
  canvas.after(group);
  let id = null, hovered = false, position = '';
  button.onclick = () => { if (id) onCapture(id, button, false); };
  mic.onclick = () => { if (id) onCapture(id, mic, true); };
  group.onpointerenter = () => { hovered = true; };
  group.onpointerleave = () => { hovered = false; requestFrame(); };
  group.onfocusout = requestFrame;

  function hide() {
    id = null;
    hovered = false;
    group.hidden = true;
  }

  function sync(graph, activeId) {
    if (graph.drag || graph.pinch || graph.spacePan) { hide(); return; }
    const onlySelected = graph.selectedIds.size === 1 && !graph.selectedInkIds.size ? graph.selectedIds.values().next().value : null;
    const retained = hovered || group.contains(document.activeElement) ? id : null;
    const target = [activeId, retained, graph.hover, onlySelected].find(candidate => graph.nodes.get(candidate)?.quickEntry && canCapture(candidate));
    const bounds = target && graph.noteBounds(target, graph.width, graph.height);
    if (!bounds) { hide(); return; }
    id = target;
    const title = tr('Добавить запись','Add entry');
    if (button.title !== title) {
      button.title = title; button.setAttribute('aria-label', title);
      caption.textContent = tr('Запись','Entry');
      mic.title = tr('Надиктовать запись', 'Dictate an entry');
      mic.setAttribute('aria-label', mic.title);
    }
    const available = !!voiceBackend();
    if (mic.hidden === available) mic.hidden = !available;
    // Touch the top edge of the bubble so a pointer can cross to either action
    // without covering the reading card, which opens to the side.
    const x = bounds.left + bounds.width / 2;
    const y = Math.min(graph.height - 32, bounds.top >= 30 ? bounds.top - 28 : bounds.top + bounds.height - 2);
    const transform = `translate(clamp(4px, calc(${Math.round(x)}px - 50%), calc(${graph.width}px - 100% - 4px)), ${Math.round(y)}px)`;
    if (position !== transform) group.style.transform = position = transform;
    const expanded = String(target === activeId);
    if (button.getAttribute('aria-expanded') !== expanded) {
      button.setAttribute('aria-expanded', expanded);
      mic.setAttribute('aria-expanded', expanded);
    }
    if (group.hidden) group.hidden = false;
  }

  return {button, hide, sync};
}
