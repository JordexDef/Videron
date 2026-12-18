import { areaDisplayName, areaPath } from './areas.js';
import { icon } from './art.js';
import { tr } from './i18n.js';

// Keep the original space and page nodes live. The server may rename the
// workspace, and the rest of the app still owns both of these labels.
const paths = new WeakMap();

function step(state, id, label, kind) {
  const part = document.createElement('span');
  part.className = 'folder-step ' + kind;
  const button = document.createElement('button');
  button.type = 'button';
  button.append(label);
  if (typeof label === 'string') button.title = label;
  button.onclick = () => state.open(id);
  part.append(button, state.separator.cloneNode(true));
  return part;
}

function overflow(state, ancestors, title) {
  const part = document.createElement('span');
  part.className = 'folder-step folder-overflow';
  const label = document.createElement('label');
  label.innerHTML = icon('more');
  label.title = title;
  const picker = document.createElement('select');
  picker.setAttribute('aria-label', tr('Перейти к папке', 'Go to folder'));
  const placeholder = new Option('…');
  placeholder.disabled = true;
  picker.append(placeholder, new Option(state.space.textContent, ''));
  for (const { id, name } of ancestors) picker.append(new Option(name, id));
  picker.selectedIndex = 0;
  picker.onchange = () => {
    const id = picker.value || null;
    picker.selectedIndex = 0;
    state.open(id);
  };
  label.append(picker);
  part.append(label, state.separator.cloneNode(true));
  return part;
}

export function updateFolderPath(page, areas, folderId, open) {
  let state = paths.get(page);
  const path = folderId == null ? [] : areaPath(areas, folderId);
  if (!path.length) {
    if (state) {
      state.nav.replaceWith(state.space, state.separator, page);
      page.removeAttribute('aria-current');
      page.removeAttribute('title');
      paths.delete(page);
    }
    return;
  }
  if (!state) {
    const space = page.parentElement.querySelector('#crumb-space');
    const nav = document.createElement('nav');
    nav.className = 'folder-path';
    state = { nav, space, separator:space.nextElementSibling };
    paths.set(page, state);
    page.before(nav);
    state.separator.remove();
    page.setAttribute('aria-current', 'page');
  }
  const entries = path.map(area => ({id:area.id, name:areaDisplayName(area)}));
  const navLabel = tr('Путь к папке', 'Folder path');
  const key = JSON.stringify([state.space.textContent, navLabel, entries]);
  state.open = open;
  if (state.key === key) return;
  state.key = key;
  renderPath(state, entries, page, navLabel);
}

// Lists can be several screens long. Keep the current folder and the closest
// parents in view, with the same ancestor picker as the map.
export function listFolderPath(areas, folderId, open) {
  const nav = document.createElement('nav');
  nav.className = 'area-breadcrumbs';
  const space = document.createElement('span');
  space.textContent = tr('Все заметки', 'All notes');
  const separator = document.createElement('i');
  separator.innerHTML = icon('chevron');
  const page = document.createElement('strong');
  const entries = areaPath(areas, folderId).map(area => ({id:area.id, name:areaDisplayName(area)}));
  page.textContent = entries.at(-1).name;
  page.setAttribute('aria-current', 'page');
  renderPath({nav, space, separator, open}, entries, page, tr('Путь к папке', 'Folder path'));
  return nav;
}

function renderPath(state, entries, page, navLabel) {
  const { nav, space } = state;
  nav.setAttribute('aria-label', navLabel);
  page.title = [space.textContent, ...entries.map(item => item.name)].join(' › ');
  const ancestors = entries.slice(0, -1);
  nav.classList.toggle('has-parent', ancestors.length > 0);
  nav.classList.toggle('has-grandparent', ancestors.length > 1);
  nav.classList.toggle('is-deep', ancestors.length > 2);
  nav.replaceChildren(step(state, null, space, 'folder-home'), overflow(state, ancestors, page.title));
  // Keep the header bounded even for very deep imports. The native picker
  // always contains the entire path, including the workspace root.
  for (const { id, name } of ancestors.slice(-2)) {
    nav.append(step(state, id, name, id === ancestors.at(-1).id ? 'folder-parent' : 'folder-grandparent'));
  }
  nav.append(page);
}
