const storageKey = 'videron.sidebar-width.v1';
const defaultWidth = 224;
const minWidth = 200;
const maxWidth = 480;

export function mountSidebarWidth(shell, handle, narrow) {
  let preferredWidth = defaultWidth;
  try {
    const stored = Number(localStorage.getItem(storageKey));
    if (Number.isFinite(stored) && stored >= minWidth && stored <= maxWidth) preferredWidth = stored;
  } catch {}

  let width = preferredWidth;
  let drag = null;
  const maximum = () => Math.max(minWidth, Math.min(maxWidth, Math.floor(window.innerWidth * 0.46)));

  function apply(value) {
    width = Math.max(minWidth, Math.min(maximum(), Math.round(value)));
    shell.style.setProperty('--sidebar-width', width + 'px');
    handle.setAttribute('aria-valuenow', String(width));
    handle.setAttribute('aria-valuemax', String(maximum()));
  }
  function remember() {
    preferredWidth = width;
    try { localStorage.setItem(storageKey, String(width)); } catch {}
  }
  function cancel() {
    if (!drag) return;
    drag = null;
    document.documentElement.classList.remove('resizing-sidebar');
    apply(preferredWidth);
  }

  handle.setAttribute('aria-valuemin', String(minWidth));
  handle.addEventListener('pointerdown', event => {
    if (drag || event.button !== 0 || !event.isPrimary) return;
    const direction = getComputedStyle(shell).direction === 'rtl' ? -1 : 1;
    drag = { id: event.pointerId, x: event.clientX, width, direction };
    handle.setPointerCapture(event.pointerId);
    document.documentElement.classList.add('resizing-sidebar');
    event.preventDefault();
  });
  handle.addEventListener('pointermove', event => {
    if (drag?.id === event.pointerId) apply(drag.width + (event.clientX - drag.x) * drag.direction);
  });
  handle.addEventListener('pointerup', event => {
    if (drag?.id !== event.pointerId) return;
    drag = null;
    document.documentElement.classList.remove('resizing-sidebar');
    remember();
  });
  handle.addEventListener('lostpointercapture', cancel);
  handle.addEventListener('dblclick', () => { apply(defaultWidth); remember(); });
  handle.addEventListener('keydown', event => {
    const step = event.shiftKey ? 48 : 16;
    const direction = getComputedStyle(shell).direction === 'rtl' ? -1 : 1;
    switch (event.key) {
      case 'ArrowLeft': apply(width - step * direction); break;
      case 'ArrowRight': apply(width + step * direction); break;
      case 'Home': apply(minWidth); break;
      case 'End': apply(maximum()); break;
      default: return;
    }
    event.preventDefault();
    event.stopPropagation();
    remember();
  });
  window.addEventListener('resize', () => {
    if (!drag) apply(preferredWidth);
  });
  narrow.addEventListener('change', cancel);
  apply(preferredWidth);
}
