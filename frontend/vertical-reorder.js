export function moveListItem(items, from, to) {
  const next = items.slice()
  const [item] = next.splice(from, 1)
  next.splice(to, 0, item)
  return next
}

// Keep the grip in view for the next keypress. A render that reuses the row
// (e.g. undoing a table move) can dismiss the mark immediately.
export function revealMovedRow(row, handle) {
  handle.focus({preventScroll:true})
  handle.scrollIntoView({block:'nearest', inline:'nearest', behavior:'instant'})
  // The grip can sit halfway down a tall board when the top is offscreen.
  const top = handle.getBoundingClientRect().top - row.getBoundingClientRect().top
  row.style.setProperty('--ve-move-top',top+'px')
  row.classList.add('ve-move-landed')
  const timer = setTimeout(clear, 950)
  function clear() {
    clearTimeout(timer)
    row.classList.remove('ve-move-landed')
    row.style.removeProperty('--ve-move-top')
  }
  return clear
}

// Hit both halves of a row without visiting every block in a long note.
export function blockBoundaryAtY(rows, y) {
  let lo = 0, hi = rows.length
  while (lo < hi) {
    const mid = (lo + hi) >>> 1, row = rows[mid].getBoundingClientRect()
    if (y < (row.top + row.bottom) / 2) hi = mid
    else lo = mid + 1
  }
  return lo
}

// Use pointer capture instead of native drag data. The gesture carries only
// a row index, even when its row contains a currently revealed password.
export function attachVerticalReorder(handle, list, target, onMove, onDrag) {
  let drag = null
  let scrollFrame = 0
  let dragged = false
  const marker = document.createElement('span')
  marker.className = 've-reorder-line'
  marker.setAttribute('aria-hidden', 'true')
  handle.setAttribute('aria-keyshortcuts', 'ArrowUp ArrowDown')

  const currentRow = typeof target === 'function' ? target : () => target
  const index = row => Array.prototype.indexOf.call(list.children, row)

  function finish(commit) {
    if (!drag) return
    const {pointer, to, row} = drag
    drag = null
    cancelAnimationFrame(scrollFrame)
    marker.remove()
    row.classList.remove('ve-reordering')
    if (handle.hasPointerCapture(pointer)) handle.releasePointerCapture(pointer)
    const from = index(row)
    if (commit && from >= 0 && to != null && to !== from) onMove(from, to)
  }

  handle.onpointerdown = event => {
    if (drag || handle.disabled || event.button !== 0 || list.children.length < 2) return
    dragged = false
    event.preventDefault()
    handle.focus({preventScroll:true})
    drag = {pointer:event.pointerId, start:event.clientY, to:null, row:currentRow()}
    handle.setPointerCapture(event.pointerId)
  }
  function showDestination() {
    if (!drag) return
    cancelAnimationFrame(scrollFrame)
    const scroll = list.closest('.ve-scroll'), view = scroll?.getBoundingClientRect()
    const {x,y,row} = drag, {left, right} = list.getBoundingClientRect()
    if (!list.contains(row)) { finish(false);return }
    if (x < Math.min(left - 24, handle.getBoundingClientRect().left) || x > right + 24 ||
        (view && y < view.top && document.elementFromPoint(x,y)?.closest('.note-tabs-bar'))) {
      drag.to = null
      marker.remove()
      row.classList.remove('ve-reordering')
      return
    }
    if (view && (y < view.top + 28 || y > view.bottom - 28)) {
      const before = scroll.scrollTop
      scroll.scrollTop += y < view.top + 28 ? -12 : 12
      if (before !== scroll.scrollTop) scrollFrame = requestAnimationFrame(showDestination)
    }

    const rows = list.children
    const boundary = blockBoundaryAtY(rows, y)
    const from = index(row)
    drag.to = boundary - Number(boundary > from)
    if (drag.to === from) { marker.remove();row.classList.remove('ve-reordering');return }
    const edge = boundary === rows.length ? list.lastElementChild.getBoundingClientRect().bottom : rows[boundary].getBoundingClientRect().top
    row.classList.add('ve-reordering')
    const top = view ? Math.max(view.top + 1, Math.min(edge, view.bottom - 1)) : edge
    Object.assign(marker.style, {left:left + 'px', width:(right - left) + 'px', top:top + 'px'})
    if (!marker.isConnected) list.closest('.vd-editor')?.append(marker)
  }
  handle.onpointermove = event => {
    if (!drag || event.pointerId !== drag.pointer ||
        (!drag.moved && Math.abs(event.clientY - drag.start) < 4)) return
    if (!drag.moved) onDrag?.(event,index(drag.row))
    drag.moved = true
    dragged = true
    drag.x = event.clientX
    drag.y = event.clientY
    showDestination()
  }
  handle.onpointerup = event => { if (event.pointerId === drag?.pointer) finish(true) }
  handle.addEventListener('click', event => {
    if (event.detail && dragged) { event.stopImmediatePropagation();dragged = false }
  }, true)
  handle.onlostpointercapture = handle.onpointercancel = event => {
    if (event.pointerId === drag?.pointer) finish(false)
  }
  handle.onkeydown = event => {
    if (event.key === 'Escape' && drag) { event.preventDefault();event.stopPropagation();finish(false);return }
    if (drag || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || !['ArrowUp', 'ArrowDown'].includes(event.key)) return
    event.preventDefault()
    event.stopPropagation()
    const from = index(currentRow()), to = from + (event.key === 'ArrowUp' ? -1 : 1)
    if (from >= 0 && to >= 0 && to < list.children.length) onMove(from, to)
  }
  return () => finish(false)
}
