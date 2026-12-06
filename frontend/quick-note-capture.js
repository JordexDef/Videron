import {icon} from './art.js';
import {tr} from './i18n.js';
import {primaryCommand, shortcutAria, shortcutLabel} from './shortcuts.js';
import {mountQuickNoteVoice} from './quick-note-voice.js';

const gap = 9;
let active = null;
const drafts = new Map();

function node(tag, className, text) {
  const el = document.createElement(tag);
  if (className) el.className = className;
  if (text !== undefined) el.textContent = text;
  return el;
}

function iconButton(label, graphic, type = 'button') {
  const button = node('button', 'icon-button');
  button.type = type;
  button.title = label;
  button.setAttribute('aria-label', label);
  button.innerHTML = graphic;
  return button;
}

function anchorRect(anchor) {
  const value = typeof anchor === 'function' ? anchor() : anchor;
  if (!value) return null;
  if (typeof value.getBoundingClientRect === 'function') {
    return value.isConnected && value.getClientRects().length ? value.getBoundingClientRect() : null;
  }
  const left = value.left ?? value.x, top = value.top ?? value.y;
  const right = value.right ?? left, bottom = value.bottom ?? top;
  return [left, right, top, bottom].every(Number.isFinite) ? {left, right, top, bottom} : null;
}

export function dismissQuickNoteCapture() {
  active?.suspend();
}

export function forgetQuickNoteDrafts(spaceId, matches = () => true) {
  if (active && (spaceId === undefined || active.spaceId === spaceId) && matches(active.noteId, active.rememberDraft)) active.close(false);
  if (spaceId === undefined) { drafts.clear(); return; }
  const space = drafts.get(spaceId);
  if (!space) return;
  for (const id of space.keys()) if (matches(id, true)) space.delete(id);
  if (!space.size) drafts.delete(spaceId);
}

globalThis.addEventListener?.('pagehide', () => forgetQuickNoteDrafts());

export function updateQuickNoteCapturePosition() {
  active?.position();
}

export function openQuickNoteCapture({spaceId, noteId, rememberDraft = false, title, anchor, onSave, onClose, focusTarget, onError, startDictation = false}) {
  if (noteId && active?.noteId === noteId && active.spaceId === spaceId) {
    active.focus();
    if (startDictation) active.dictateIfEmpty();
    return active.suspend;
  }
  dismissQuickNoteCapture();
  const events = new AbortController(), {signal} = events;
  const panel = node('form', 'quick-capture');
  const label = tr('Новая запись', 'New entry');
  panel.setAttribute('role', 'dialog');
  panel.setAttribute('aria-label', label);

  const cancel = iconButton(tr('Закрыть', 'Close'), icon('x'));
  if (title) {
    const top = node('div', 'quick-capture-top');
    top.append(node('h2', 'quick-capture-title', title), cancel);
    panel.append(top);
  }
  const input = node('textarea', 'quick-capture-input');
  const saved = drafts.get(spaceId);
  const resumed = rememberDraft && saved?.has(noteId);
  if (resumed) input.value = saved.get(noteId);
  if (saved?.delete(noteId) && !saved.size) drafts.delete(spaceId);
  input.rows = 7;
  input.setAttribute('aria-label', label);
  input.placeholder = tr('Что нужно записать?', 'What do you want to capture?');
  panel.append(input);

  const actions = node('div', 'quick-capture-actions');
  const error = node('p', 'quick-capture-error');
  error.setAttribute('role', 'alert');
  error.hidden = true;
  const addLabel = tr('Добавить запись', 'Add entry');
  const finishLabel = tr('Завершить диктовку и добавить запись', 'Finish dictation and add entry');
  const key = shortcutLabel('Ctrl+Enter');
  const save = iconButton(addLabel, icon('check'), 'submit');
  let busy = false, committing = false, closed = false, width, height, lastPosition = '', voice;
  function refreshSave() {
    const recording = voice?.recording();
    const label = recording ? finishLabel : addLabel;
    save.disabled = busy || (!recording && (voice?.busy() || !input.value.trim()));
    save.title = label + ' (' + key + ')';
    save.setAttribute('aria-label', label);
  }
  voice = mountQuickNoteVoice({input, actions, signal, onStateChange:refreshSave, canStart:() => !busy});
  if (voice) panel.append(voice.element);
  panel.append(error, actions);

  actions.append(node('kbd', 'quick-capture-shortcut', key));
  if (!title) actions.append(cancel);
  save.classList.add('quick-capture-save');
  save.setAttribute('aria-keyshortcuts', shortcutAria('Control+Enter'));
  refreshSave();
  actions.append(save);

  const size = new ResizeObserver(measure);
  function focus() { input.focus({preventScroll:true}); }
  function suspend() { close(false, true); }
  function dictateIfEmpty() {
    if (!closed && !input.value.trim()) void voice?.start();
  }
  active = {spaceId, noteId, rememberDraft, close, suspend, position, focus, dictateIfEmpty};
  document.body.append(panel);
  size.observe(panel);
  measure();
  if (!closed) {
    focus();
    if (resumed) input.setSelectionRange(input.value.length, input.value.length);
  }

  function measure() {
    width = panel.offsetWidth;
    height = panel.offsetHeight;
    position();
  }
  function position() {
    if (closed) return;
    const rect = anchorRect(anchor);
    const outside = !rect || rect.right < 0 || rect.left > window.innerWidth || rect.bottom < 0 || rect.top > window.innerHeight;
    if (outside && !busy && !voice?.busy() && !input.value.trim()) { close(false); return; }
    if (!rect) return;
    const min = gap;
    const right = rect.right + gap, left = rect.left - width - gap;
    const maxX = window.innerWidth - width - gap;
    const x = Math.max(min, Math.min(maxX, right > maxX && left >= min ? left : right));
    const startsAbove = rect.top - height - gap >= min;
    const y = Math.max(min, Math.min(window.innerHeight - height - gap,
      rect.bottom + height + gap <= window.innerHeight || !startsAbove ? rect.bottom + gap : rect.top - height - gap));
    const transform = `translate(${Math.round(x)}px,${Math.round(y)}px)`;
    if (transform !== lastPosition) {
      panel.style.transform = transform;
      lastPosition = transform;
    }
  }
  function close(restoreFocus = true, keepDraft = false) {
    if (closed) return;
    closed = true;
    if (active?.close === close) active = null;
    events.abort();
    size.disconnect();
    if (keepDraft && rememberDraft && spaceId && noteId && !committing && input.value.trim()) {
      if (!drafts.has(spaceId)) drafts.set(spaceId, new Map());
      drafts.get(spaceId).set(noteId, input.value);
    }
    input.value = '';
    panel.remove();
    onClose?.();
    if (restoreFocus) (focusTarget || (typeof anchor?.focus === 'function' ? anchor : null))?.focus({preventScroll:true});
  }

  input.addEventListener('input', () => {
    error.hidden = true;
    refreshSave();
  }, {signal});
  cancel.addEventListener('click', () => close(), {signal});
  document.addEventListener('pointerdown', event => {
    const path = event.composedPath();
    if (path.includes(panel) || (focusTarget?.tagName === 'BUTTON' && path.includes(focusTarget)) || busy) return;
    if (rememberDraft || !input.value.trim()) suspend();
    else voice?.cancel();
  }, {capture:true, signal});
  window.addEventListener('resize', measure, {signal});
  panel.addEventListener('keydown', event => {
    if (event.isComposing || event.keyCode === 229) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      close();
    } else if (event.key === 'Enter' && primaryCommand(event) && !event.shiftKey) {
      event.preventDefault();
      event.stopPropagation();
      if (!save.disabled) panel.requestSubmit();
    }
  }, {signal});
  panel.addEventListener('submit', async event => {
    event.preventDefault();
    if (closed || save.disabled) return;
    busy = save.disabled = input.readOnly = true;
    panel.setAttribute('aria-busy', 'true');
    error.hidden = true;
    try {
      if (voice?.recording() && !await voice.finish()) return;
      if (closed || !input.value.trim()) return;
      committing = true;
      if (await onSave(input.value) !== false && !closed) close();
    } catch (reason) {
      if (!closed) {
        error.textContent = onError?.(reason) || tr('Не удалось добавить запись. Попробуйте ещё раз.',
          'Could not add the entry. Try again.');
        error.hidden = false;
      }
    } finally {
      if (!closed) {
        committing = busy = input.readOnly = false;
        refreshSave();
        panel.removeAttribute('aria-busy');
        input.focus({preventScroll:true});
      }
    }
  }, {signal});
  if (startDictation && !resumed) dictateIfEmpty();
  return suspend;
}
