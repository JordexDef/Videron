import { tr } from './i18n.js'
import {blockBoundaryAtY} from './vertical-reorder.js'

// Keep the control outside .ve-content: each child in the editing surface is a saved block.
export function mountBlockInsert(main, content, openMenu) {
  const rail = document.createElement('div')
  rail.className = 've-insert-rail'
  const add = document.createElement('button')
  add.type = 'button'
  add.textContent = '+'
  add.setAttribute('aria-haspopup', 'menu')
  add.setAttribute('aria-expanded', 'false')
  add.setAttribute('aria-keyshortcuts', 'ArrowUp ArrowDown Home End')
  rail.append(add)
  main.prepend(rail)
  let boundary = 0
  const moveGrip = main.querySelector('.ve-block-grip')

  function boundaryY(index) {
    const rows = content.children
    const before = rows[index - 1]?.getBoundingClientRect()
    const after = rows[index]?.getBoundingClientRect()
    if (before && after) return (before.bottom + after.top) / 2
    if (before) return before.bottom + 12
    return after ? after.top - 12 : content.getBoundingClientRect().top
  }
  function refresh() {
    boundary = Math.min(boundary, content.childElementCount)
    const top = boundaryY(boundary) - main.getBoundingClientRect().top
    rail.style.top = top + 'px'
    const label = boundary === 0 ? tr('Вставить перед первым блоком', 'Insert before first block')
      : boundary === content.childElementCount ? tr('Вставить после последнего блока', 'Insert after last block')
      : tr('Вставить после блока {number}', 'Insert after block {number}', {number:boundary})
    add.setAttribute('aria-label', label)
    add.title = label
  }
  function show(index) {
    boundary = index
    refresh()
    rail.classList.add('ve-insert-visible')
  }
  function hide() {
    rail.classList.remove('ve-insert-visible')
  }
  function follow(event) {
    if (event.buttons || event.pointerType === 'touch' || add.getAttribute('aria-expanded') === 'true') return
    if (rail.contains(event.target)) return
    if (event.target.closest('.ve-block-grip,.ve-move-choices') || moveGrip?.getAttribute('aria-expanded') === 'true') {
      hide()
      return
    }
    const rect = content.getBoundingClientRect(), y = event.clientY
    if (event.clientX < rect.left - 28 || event.clientX > rect.right || y < rect.top - 24 || y > rect.bottom + 24) {
      hide()
      return
    }
    const candidate = blockBoundaryAtY(content.children, y)
    if (Math.abs(boundaryY(candidate) - y) > 11) hide()
    else if (candidate !== boundary || !rail.classList.contains('ve-insert-visible')) show(candidate)
  }
  add.onfocus = refresh
  add.onclick = () => openMenu(add, boundary)
  add.onkeydown = event => {
    let index
    if (event.key === 'ArrowUp') index = Math.max(0, boundary - 1)
    else if (event.key === 'ArrowDown') index = Math.min(content.childElementCount, boundary + 1)
    else if (event.key === 'Home') index = 0
    else if (event.key === 'End') index = content.childElementCount
    else return
    event.preventDefault()
    event.stopPropagation()
    show(index)
    add.scrollIntoView({block:'nearest'})
  }
  // Capture the space immediately above the first block as well as interior gaps.
  const viewport = main.closest('.ve-scroll') || main
  viewport.addEventListener('pointermove', follow)
  viewport.addEventListener('pointerleave', hide)
  const observer = new ResizeObserver(refresh)
  observer.observe(content)
  return { refresh, destroy() {
    observer.disconnect()
    viewport.removeEventListener('pointermove', follow)
    viewport.removeEventListener('pointerleave', hide)
  } }
}
