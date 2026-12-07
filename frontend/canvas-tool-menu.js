import {tr} from './i18n.js';
import {boardIcon} from './board-icons.js';

// Canvas notes have a header of their own. Keep the compact embedded drawing
// toolbar separate so nothing floats over the surrounding text editor.
export function arrangeCanvasTools(top, tools, image, table, listen) {
  function caption(button, label, compact = false) {
    const text = document.createElement('span');
    text.textContent = label;
    button.append(text);
    button.classList.add('vb-tool-caption');
    if (compact) button.classList.add('vb-compact-icon');
  }
  caption(tools.get('select'), tools.get('select').getAttribute('aria-label'), true);
  caption(tools.get('text'), tools.get('text').getAttribute('aria-label'));
  caption(tools.get('pen'), tools.get('pen').getAttribute('aria-label'));
  const tableLabel = tr('Таблица', 'Table');
  table.dataset.insert = 'table';
  table.setAttribute('aria-label', tableLabel);
  caption(table, tableLabel);

  const group = document.createElement('div');
  group.className = 'vb-draw-tools';
  const toggle = document.createElement('button');
  const label = tr('Инструменты рисования', 'Drawing tools');
  toggle.type = 'button';
  toggle.className = 'vb-button vb-draw-toggle';
  toggle.title = label;
  toggle.setAttribute('aria-label', label);
  toggle.setAttribute('aria-haspopup', 'menu');
  toggle.setAttribute('aria-expanded', 'false');
  toggle.innerHTML = boardIcon('chevronDown');
  const menu = document.createElement('div');
  menu.className = 'vb-draw-menu';
  menu.hidden = true;
  menu.id = 'vb-draw-menu-'+crypto.randomUUID();
  menu.setAttribute('role', 'menu');
  menu.setAttribute('aria-label', label);
  toggle.setAttribute('aria-controls', menu.id);
  const choices = ['rect','diamond','ellipse','arrow','line','erase'].map(key => tools.get(key));
  for (const choice of choices) {
    choice.setAttribute('role', 'menuitemradio');
    choice.tabIndex = -1;
    const name = document.createElement('span');
    name.textContent = choice.getAttribute('aria-label');
    const shortcut = document.createElement('kbd');
    shortcut.setAttribute('aria-hidden', 'true');
    shortcut.textContent = choice.getAttribute('aria-keyshortcuts');
    choice.append(name, shortcut);
    menu.append(choice);
  }
  group.append(tools.get('pen'), toggle, menu);
  const divider = top.querySelector('.vb-divider');
  top.replaceChildren(tools.get('select'), tools.get('hand'), divider, tools.get('text'), group, table, image);

  function place() {
    const r = toggle.getBoundingClientRect();
    menu.style.left = Math.max(4, Math.min(r.left, innerWidth-menu.offsetWidth-4))+'px';
    menu.style.top = r.bottom+4+'px';
    menu.style.maxHeight = Math.max(0, innerHeight-r.bottom-8)+'px';
  }
  function open(last = false) {
    menu.hidden = false;
    toggle.setAttribute('aria-expanded', 'true');
    place();
    const active = choices.find(button => button.getAttribute('aria-checked') === 'true');
    (last ? choices.at(-1) : active || choices[0]).focus({preventScroll:true});
  }
  function close(restore = false) {
    if (menu.hidden) return;
    menu.hidden = true;
    toggle.setAttribute('aria-expanded', 'false');
    if (restore) toggle.focus({preventScroll:true});
  }
  toggle.onclick = () => menu.hidden ? open() : close(true);
  toggle.onkeydown = event => {
    if (!['ArrowDown', 'ArrowUp'].includes(event.key)) return;
    event.preventDefault();
    open(event.key === 'ArrowUp');
  };
  menu.onkeydown = event => {
    // Board shortcuts such as Delete or arrow nudges belong to the canvas.
    event.stopPropagation();
    if (event.key === 'Escape' || event.key === 'Tab') {
      if (event.key === 'Escape') event.preventDefault();
      close(true);
      return;
    }
    const index = choices.indexOf(document.activeElement);
    let next;
    if (event.key === 'ArrowDown') next = (index+1)%choices.length;
    else if (event.key === 'ArrowUp') next = (index+choices.length-1)%choices.length;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = choices.length-1;
    else return;
    event.preventDefault();
    choices[next].focus();
  };
  function dismiss(event) {
    if (!menu.hidden && !menu.contains(event.target) && !toggle.contains(event.target)) close();
  }
  listen(document, 'pointerdown', dismiss, {capture:true});
  listen(document, 'focusin', dismiss, {capture:true});
  listen(window, 'resize', () => {if (!menu.hidden) place()});
  return {
    refresh(tool) {
      const current = choices.find(choice => choice.dataset.tool === tool);
      toggle.classList.toggle('vb-current-tool', !!current);
      if (toggle.dataset.toolIcon === (current?.dataset.tool || '')) return;
      toggle.dataset.toolIcon = current?.dataset.tool || '';
      toggle.innerHTML = current ? current.querySelector('svg').outerHTML : boardIcon('chevronDown');
      toggle.title = current ? label+' · '+current.getAttribute('aria-label') : label;
    },
    close
  };
}
