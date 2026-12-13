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
    if (startDictation) active.dictate();
    return active;
  }
  dismissQuickNoteCapture();
  const events = new AbortController(), {signal} = events;
  const panel = node('form', 'quick-capture');
  const label = tr('Новая запись', 'New entry');
  panel.setAttribute('role', 'dialog');
  panel.setAttribute('aria-label', label);

  const closeLabel = tr('Закрыть', 'Close'), discardLabel = tr('Отбросить черновик','Discard draft');
  const cancel = iconButton(closeLabel, icon('x'));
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
  const addLabel = tr('Сохранить', 'Save');
  const finishLabel = tr('Завершить диктовку и сохранить', 'Finish dictation and save');
  const key = shortcutLabel('Ctrl+Enter');
  const save = iconButton(addLabel, icon('check'), 'submit');
  save.append(node('span','',addLabel));
  let busy = false, committing = false, closed = false, width, height, lastPosition = '', voice;
  function refreshSave() {
    const recording = voice?.canFinish();
    const label = recording ? finishLabel : addLabel;
    save.disabled = busy || (!recording && (voice?.busy() || !input.value.trim()));
    save.title = label + ' (' + key + ')';
    save.setAttribute('aria-label', label);
    const discard = !!input.value.trim();
    const cancelLabel = discard ? discardLabel : closeLabel;
    if (cancel.title !== cancelLabel) {
      cancel.setAttribute('aria-label', cancelLabel);
      cancel.title = cancelLabel;
      cancel.innerHTML = icon(discard ? 'trash' : 'x');
    }
    cancel.disabled = busy;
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

  // Protected drafts may only live in this input. Escape must not park them
  // in the workspace cache or silently erase them. Locking still calls close().
  let decision;
  function resumeEditing() {
    if (!decision) return;
    decision.remove();
    decision = null;
    actions.hidden = false;
  }
  function askDiscard() {
    const question = tr('Отбросить черновик?', 'Discard draft?');
    decision = node('div', 'quick-capture-decision');
    decision.setAttribute('role', 'group');
    decision.setAttribute('aria-label', question);
    const resume = node('button', 'button secondary', tr('Продолжить', 'Continue editing'));
    const discard = node('button', 'button quick-capture-discard', tr('Отбросить', 'Discard'));
    resume.type = discard.type = 'button';
    resume.onclick = focus;
    discard.onclick = () => close();
    decision.append(node('span', '', question), resume, discard);
    actions.hidden = true;
    panel.append(decision);
    resume.focus({preventScroll:true});
  }

  const size = new ResizeObserver(measure);
  function focus() { input.focus({preventScroll:true}); }
  function suspend() { close(false, true); }
  function escape() {
    if (busy || closed) return;
    if (voice?.busy()) voice.cancel(true);
    else if (decision) focus();
    else if (!rememberDraft && input.value.trim()) askDiscard();
    else close(true, true);
  }
  function canLeave() {
    if (closed || rememberDraft) return true;
    if (busy || voice?.busy()) { focus(); return false; }
    if (!input.value.trim()) return true;
    if (!decision) askDiscard();
    else decision.querySelector('button').focus({preventScroll:true});
    return false;
  }
  function dictate() {if (!closed && !voice?.busy()) void voice?.start();}
  active = {spaceId, noteId, rememberDraft, close, suspend, escape, canLeave, position, focus, dictate};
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

  input.addEventListener('focus', resumeEditing, {signal});
  input.addEventListener('input', () => {
    resumeEditing();
    error.hidden = true;
    refreshSave();
  }, {signal});
  cancel.addEventListener('click', () => close(), {signal});
  document.addEventListener('pointerdown', event => {
    const path = event.composedPath();
    if (path.includes(panel) || (focusTarget?.tagName === 'BUTTON' && path.includes(focusTarget.closest('.map-quick-actions') || focusTarget)) || busy || voice?.busy()) return;
    if (rememberDraft || !input.value.trim()) suspend();
    else voice?.cancel();
  }, {capture:true, signal});
  window.addEventListener('resize', measure, {signal});
  panel.addEventListener('keydown', event => {
    if (event.isComposing || event.keyCode === 229) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      if (!event.repeat) escape();
    } else if (event.key === 'Enter' && primaryCommand(event) && !event.shiftKey) {
      event.preventDefault();
      event.stopPropagation();
      if (!save.disabled) panel.requestSubmit();
    }
  }, {signal});
  panel.addEventListener('submit', async event => {
    event.preventDefault();
    if (closed || save.disabled) return;
    busy = cancel.disabled = save.disabled = input.readOnly = true;
    panel.setAttribute('aria-busy', 'true');
    error.hidden = true;
    try {
      if (voice?.canFinish() && !await voice.finish()) return;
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
  if (startDictation) dictate();
  return active;
}
