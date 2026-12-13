import {tr} from './i18n.js'
import {attachVerticalReorder, revealMovedRow} from './vertical-reorder.js'

// Keep the control outside the editable rows so selecting or dragging text keeps
// its normal meaning, including inside code, tables and drawings.
export function mountBlockMove(main, content, scroll, onMove, onDrag) {
  const control = document.createElement('div')
  control.className = 've-block-move'
  const grip = document.createElement('button')
  grip.type = 'button'
  grip.className = 've-block-grip'
  grip.setAttribute('aria-label', tr('Переместить блок', 'Move block'))
  grip.title = tr('Перетащите блок или нажмите, чтобы переместить', 'Drag the block or click to move it')
  grip.setAttribute('aria-expanded', 'false')
  const dots = document.createElement('span')
  dots.setAttribute('aria-hidden', 'true')
  grip.append(dots)
  const choices = document.createElement('div')
  choices.className = 've-move-choices'
  choices.hidden = true
  const up = direction(-1, tr('Переместить выше', 'Move up'))
  const down = direction(1, tr('Переместить ниже', 'Move down'))
  choices.append(up, down)
  const live = document.createElement('span')
  live.setAttribute('role','status')
  live.className = 've-move-status'
  control.append(grip, choices, live)
  main.prepend(control)

  let row, clearLanding
  const observer = new ResizeObserver(position)
  observer.observe(content)
  const cancel = attachVerticalReorder(grip, content, () => row, move, onDrag)

  function direction(step, label) {
    const button = document.createElement('button')
    button.type = 'button'
    button.textContent = label
    // WebKit can blur a focused button on mouse down before dispatching click.
    button.onmousedown = event => { if (!event.button) event.preventDefault() }
    button.onclick = () => {
      const index = Array.prototype.indexOf.call(content.children, row)
      move(index, index + step)
    }
    return button
  }
  function move(from, to) {
    close()
    if (!onMove(from, to)) return
    select(content.children[to])
    clearLanding = revealMovedRow(row, grip)
    live.textContent = tr('Блок перемещён на позицию {position} из {total}', 'Block moved to position {position} of {total}',
      {position:to+1, total:content.childElementCount})
  }
  function position() {
    if (!row?.isConnected || control.hidden) return
    const bounds = row.getBoundingClientRect(), viewport = scroll.getBoundingClientRect()
    // Keep the grip reachable while reading the middle of a tall image or table.
    const top = Math.min(bounds.bottom - 24, Math.max(bounds.top + 3, viewport.top + 3))
    control.style.top = top - main.getBoundingClientRect().top + 'px'
    if (!choices.hidden) choices.classList.toggle('ve-move-above', top + choices.offsetHeight > viewport.bottom)
  }
  function select(next) {
    if (row !== next) {
      if (row) observer.unobserve(row)
      row = next
      if (row) observer.observe(row)
      close()
    }
    control.hidden = !row || content.childElementCount < 2
    position()
    up.disabled = !row?.previousElementSibling
    down.disabled = !row?.nextElementSibling
  }
  function track(event) {
    let node = event.target
    if (control.contains(node) || !choices.hidden) return
    if (!content.contains(node) || node === content) {
      control.classList.remove('ve-move-active')
      return
    }
    while (node && node.parentElement !== content) node = node.parentElement
    if (node) {
      select(node)
      control.classList.add('ve-move-active')
    }
  }
  function close() {
    choices.hidden = true
    grip.setAttribute('aria-expanded', 'false')
  }
  grip.onclick = () => {
    if (!choices.hidden) { close();return }
    choices.hidden = false
    grip.setAttribute('aria-expanded', 'true')
    position()
    const first = up.disabled ? down : up
    first.focus({preventScroll:true})
  }
  control.onkeydown = event => {
    if (!choices.hidden && event.key === 'Escape') {
      event.preventDefault()
      event.stopPropagation()
      close()
      grip.focus({preventScroll:true})
    }
  }
  control.onfocusout = event => { if (!control.contains(event.relatedTarget)) close() }
  const events = new AbortController()
  const options = {signal:events.signal}
  document.addEventListener('pointerdown', event => {
    if (!choices.hidden && !control.contains(event.target)) close()
  }, {capture:true, signal:events.signal})
  // Pointerover also fires when a row moves underneath a stationary mouse.
  // Keep the keyboard's grip on the moved block until the pointer really moves.
  main.addEventListener('pointermove', track, options)
  main.addEventListener('focusin', track, options)
  main.addEventListener('pointerleave', () => control.classList.remove('ve-move-active'), options)
  scroll.addEventListener('scroll', position, {signal:events.signal, passive:true})
  return {
    refresh(index) { cancel();clearLanding?.();clearLanding=undefined;select(content.children[index]) },
    destroy() { cancel();clearLanding?.();observer.disconnect();events.abort();control.remove() }
  }
}
