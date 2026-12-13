// Only retain coordinates. Holding the field or a DOM Range here would keep
// the closed editor, its undo stack and potentially sensitive values alive.
export function fieldView(field) {
  if (!field || field !== document.activeElement) return null
  const {selectionStart:start,selectionEnd:end,selectionDirection:direction,scrollTop,scrollLeft}=field
  return {start,end,direction,scrollTop,scrollLeft}
}

export function restoreFieldView(field,saved) {
  if (!field || !saved) return
  field.focus({preventScroll:true})
  field.setSelectionRange(saved.start,saved.end,saved.direction)
  field.scrollTop=saved.scrollTop
  field.scrollLeft=saved.scrollLeft
}
