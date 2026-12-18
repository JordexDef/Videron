import { icon } from './art.js'
import { tr } from './i18n.js'
import { historyDirection, shortcutAria } from './shortcuts.js'
import { attachVerticalReorder, moveListItem, revealMovedRow } from './vertical-reorder.js'

function element(tag, className, text) {
  const node = document.createElement(tag)
  if (className) node.className = className
  if (text) node.textContent = text
  return node
}

function action(label, symbol, run, withText = false) {
  const button = element('button', 've-credential-action')
  button.type = 'button'
  button.title = label
  button.setAttribute('aria-label', label)
  if (symbol) button.innerHTML = icon(symbol)
  if (withText) button.append(document.createTextNode(label))
  button.onclick = run
  return button
}

const grip = '<svg class="ico" viewBox="0 0 24 24" aria-hidden="true"><path d="M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01" stroke-width="3"/></svg>'
let nextCredentialBlock = 0

function reorderButton(label, className) {
  const button = action(label, null, null)
  button.classList.add('ve-credential-grip', className)
  button.innerHTML = grip
  return button
}

export function createCredentialBlock({block, onChange, onRemove}) {
  const fieldPrefix = 've-credential-' + (++nextCredentialBlock)
  let entries = Array.isArray(block.entries) ? block.entries : []
  const row = element('section', 've-credentials')
  row.tabIndex = -1
  const heading = tr('Логины и пароли', 'Logins and passwords')
  row.setAttribute('aria-label', heading)
  const tools = element('div', 've-credential-tools')
  const bar = element('header', 've-credential-bar')
  const title = element('strong', 've-credential-title')
  title.innerHTML = icon('lock')
  title.append(document.createTextNode(heading))
  const searchLabel = tr('Найти ресурс или логин', 'Find a resource or login')
  const searchWrap = element('div', 've-credential-search')
  searchWrap.innerHTML = icon('search')
  const search = element('input')
  search.type = 'search'
  search.placeholder = searchLabel
  search.setAttribute('aria-label', searchLabel)
  search.setAttribute('aria-keyshortcuts',shortcutAria('Control+f'))
  search.autocomplete = 'off'
  search.spellcheck = false
  const matchCount = element('span', 've-credential-match-count')
  matchCount.setAttribute('role', 'status')
  function resetSearch() {
    search.value = ''
    filter()
    const target = searchWrap.hidden ? fields.querySelector('input') || add : search
    target.focus({preventScroll:true})
  }
  const clearSearch = action(tr('Сбросить поиск', 'Clear search'), 'x', resetSearch)
  clearSearch.classList.add('ve-credential-clear-search')
  searchWrap.append(search,matchCount,clearSearch)
  const fields = element('div', 've-credential-entries')
  const empty = element('p', 've-credential-empty')
  const status = element('span', 've-credential-status')
  status.setAttribute('role', 'status')
  const add = action(tr('Добавить учётную запись', 'Add account'), 'plus', () => {
    search.value = ''
    let index = entries.findIndex(entry => !entry.resource && !entry.login && !entry.password)
    if (index < 0) {
      index = entries.length
      update([...entries,{resource:'',login:'',password:''}])
      renderEntries()
    } else {
      filter()
    }
    fields.children[index].querySelector('[data-credential-field="resource"]').focus()
  }, true)
  const footer = element('div', 've-credential-footer')
  footer.append(searchWrap,add)
  bar.append(title,action(tr('Удалить блок учётных данных', 'Remove credentials block'), 'trash', onRemove))
  tools.append(bar)
  row.append(tools,fields,empty,footer,status)

  fields.addEventListener('keydown', event => {
    const key = event.target.dataset.credentialField
    if (!key || event.key !== 'Enter' || event.isComposing || event.keyCode === 229 ||
        event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return
    const group = event.target.closest('.ve-credential-entry')
    let next
    if (key === 'password') {
      let sibling = group.nextElementSibling
      while (sibling?.hidden) sibling = sibling.nextElementSibling
      next = sibling?.querySelector('[data-credential-field="resource"]') || add
    } else {
      next = group.querySelector(key === 'resource' ? '[data-credential-field="login"]' : '[data-credential-field="password"]')
    }
    event.preventDefault()
    event.stopPropagation()
    next.focus()
  })

  function update(next, group) {
    entries = next
    onChange({...block,entries},group)
    status.textContent = ''
  }
  function filter() {
    if (!entries.length) search.value = ''
    const query = search.value.trim().toLowerCase()
    const words = query ? query.split(/\s+/) : []
    searchWrap.hidden = entries.length < 2 && !search.value && document.activeElement !== search
    row.classList.toggle('ve-credential-searchable', !searchWrap.hidden)
    row.classList.toggle('ve-credential-empty-block', !entries.length)
    let matches = 0
    for (let i = 0; i < entries.length; i++) {
      const entry = entries[i]
      const visible = words.every(word => [entry.resource,entry.login].some(value =>
        typeof value === 'string' && value.toLowerCase().includes(word)))
      fields.children[i].hidden = !visible
      fields.children[i].querySelector('.ve-credential-entry-grip').disabled = entries.length < 2 || !!query
      if (visible) matches++
    }
    matchCount.hidden = !query
    matchCount.textContent = query ? tr('{count} из {total}', '{count} of {total}', {count:matches,total:entries.length}) : ''
    clearSearch.hidden = !search.value
    empty.hidden = matches > 0
    empty.textContent = !entries.length ? tr('Пока нет записей', 'No entries yet') : tr('Записи не найдены', 'No matching entries')
  }
  search.oninput = filter
  search.onblur = () => {
    if (entries.length < 2 && !search.value) filter()
  }
  search.onkeydown = event => {
    if (historyDirection(event)) event.stopPropagation()
    if (event.isComposing || event.keyCode === 229) return
    if (event.key === 'Enter' && search.value.trim() && !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey) {
      const first = fields.querySelector('.ve-credential-entry:not([hidden]) input')
      if (first) {
        event.preventDefault()
        event.stopPropagation()
        first.focus()
      }
    }
  }

  // Float the tools outside the entries so hovering a copy button keeps it under the pointer.
  function placeTools() {
    const bounds = row.getBoundingClientRect()
    const scroll = row.closest('.ve-scroll')?.getBoundingClientRect()
    const top = Math.max(0, scroll?.top ?? 0)
    const previous = row.previousElementSibling?.getBoundingClientRect().bottom ?? top
    const bottom = Math.min(window.innerHeight, scroll?.bottom ?? window.innerHeight)
    const height = bar.offsetHeight
    row.style.setProperty('--ve-credential-tools-inset', (height + top - (scroll?.top ?? 0)) + 'px')
    row.dataset.toolsEdge = bounds.top - Math.max(top, previous) < height && bottom - bounds.bottom >= height ? 'below' : 'above'
  }
  row.addEventListener('pointerenter', placeTools)
  row.addEventListener('focusin', placeTools)
  row.addEventListener('pointerdown', () => row.classList.add('ve-credential-pointer'))
  // Do not blur an edited row before a click. Refiltering can move the
  // intended action out from under the pointer. WebKit also blurs inputs
  // on button presses without focusing the button.
  row.addEventListener('mousedown', event => {
    if (event.button === 0 && event.target.closest('button')) event.preventDefault()
  })
  row.addEventListener('keydown', event => {
    if (event.key === 'Tab') row.classList.remove('ve-credential-pointer')
    if (event.key === 'Escape' && search.value && !event.defaultPrevented && !event.isComposing && event.keyCode !== 229) {
      event.preventDefault()
      event.stopPropagation()
      resetSearch()
    }
  })
  row.addEventListener('focusout', event => {
    if (!row.contains(event.relatedTarget)) row.classList.remove('ve-credential-pointer')
  })

  let lastCopy = 0, resetCopyTimer
  row.addEventListener('focusin', event => {
    const previous = status.closest('.ve-credential-entry')
    if (previous && !previous.contains(event.target) && status.classList.contains('is-error')) {
      status.textContent = ''
      status.classList.remove('is-error')
    }
  })
  function copyAction(label, confirmation, readValue) {
    const button = action(label, 'copy', async () => {
      button.focus({preventScroll:true})
      const attempt = ++lastCopy
      clearTimeout(resetCopyTimer)
      fields.querySelector('.ve-credential-copy.is-copied')?.classList.remove('is-copied')
      status.textContent = ''
      const owner = button.closest('.ve-credential-entry')
      if (status.parentElement !== owner) owner.append(status)
      let copied = false
      try {
        const value = readValue()
        if (window.runtime?.ClipboardSetText) {
          copied = await window.runtime.ClipboardSetText(value) !== false
        } else {
          await navigator.clipboard.writeText(value)
          copied = true
        }
      } catch { /* Report clipboard failures in the block. */ }
      if (lastCopy !== attempt || !button.isConnected) return
      button.classList.toggle('is-copied', copied)
      if (copied) resetCopyTimer = setTimeout(() => button.classList.remove('is-copied'), 1400)
      status.classList.toggle('is-error', !copied)
      status.textContent = copied ? confirmation : tr('Не удалось скопировать. Попробуйте ещё раз.', 'Could not copy. Try again.')
    })
    button.classList.add('ve-credential-copy')
    button.insertAdjacentHTML('beforeend', icon('check'))
    return button
  }

  const names = {
    resource:tr('Ресурс', 'Resource'), login:tr('Логин', 'Login'), password:tr('Пароль', 'Password'),
  }
  function renderEntries() {
    fields.replaceChildren()
    entries.forEach((entry, index) => {
      const group = element('div', 've-credential-entry')
      group.setAttribute('role', 'group')
      group.setAttribute('aria-label', tr('Запись {number}', 'Entry {number}', {number:index + 1}))
      const handle = reorderButton(tr('Переместить запись учётных данных', 'Move credential entry'), 've-credential-entry-grip')
      attachVerticalReorder(handle, fields, group, (from,to) => {
        update(moveListItem(entries,from,to))
        renderEntries()
        const moved = fields.children[to]
        revealMovedRow(moved, moved.querySelector('.ve-credential-entry-grip'))
      })
      group.append(handle)
      const pair = copyAction(tr('Скопировать логин:пароль', 'Copy login:password'), tr('Логин и пароль скопированы', 'Login and password copied'), () => {
        const {login,password} = entries[index]
        return login + ':' + password
      })
      pair.classList.add('ve-credential-pair')
      pair.append(document.createTextNode(tr('Логин:пароль', 'Login:password')))
      pair.disabled = !entry.login || !entry.password
      for (const key of Object.keys(names)) {
        const cell = element('div', 've-credential-cell')
        if (key === 'resource') cell.classList.add('ve-credential-resource')
        const label = element('label', 've-credential-field', names[key])
        const input = element('input')
        input.id = fieldPrefix + '-' + index + '-' + key
        label.htmlFor = input.id
        input.type = key === 'password' ? 'password' : 'text'
        input.autocomplete = 'off'
        input.spellcheck = false
        input.setAttribute('autocapitalize','off')
        input.setAttribute('autocorrect','off')
        input.dataset.credentialField = key
        input.value = typeof entry[key] === 'string' ? entry[key] : ''
        cell.append(label,input)
        let copyButton
        if (key !== 'resource') {
          copyButton = copyAction(key === 'login' ? tr('Скопировать логин','Copy login') : tr('Скопировать пароль','Copy password'),
            key === 'login' ? tr('Логин скопирован','Login copied') : tr('Пароль скопирован','Password copied'), () => input.value)
          copyButton.disabled = !input.value
          cell.append(copyButton)
        }
        if (key === 'password') {
          const toggle = element('button', 've-credential-action ve-credential-reveal')
          toggle.type = 'button'
          toggle.disabled = !input.value
          toggle.setAttribute('aria-controls', input.id)
          const eye = () => {
            const visible = input.type === 'text'
            toggle.title = visible ? tr('Скрыть пароль', 'Hide password') : tr('Показать пароль', 'Show password')
            toggle.setAttribute('aria-label', toggle.title)
            toggle.setAttribute('aria-pressed', String(visible))
          }
          toggle.innerHTML = '<svg class="ico" viewBox="0 0 24 24" aria-hidden="true"><path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12Z"/><circle cx="12" cy="12" r="3"/><path class="ve-credential-eye-slash" d="m3 3 18 18"/></svg>'
          toggle.onclick = () => {
            toggle.focus({preventScroll:true})
            input.type = input.type === 'password' ? 'text' : 'password'
            eye()
          }
          const conceal = () => { if (input.type === 'text') { input.type = 'password'; eye() } }
          cell.addEventListener('focusout', event => { if (!cell.contains(event.relatedTarget)) conceal() })
          cell.addEventListener('keydown', event => {
            if (event.key !== 'Escape' || input.type !== 'text' || event.isComposing || event.keyCode === 229) return
            event.preventDefault()
            event.stopPropagation()
            conceal()
          })
          input.addEventListener('input', () => {
            toggle.disabled = !input.value
            if (!input.value) conceal()
          })
          copyButton.addEventListener('click', conceal)
          eye()
          cell.append(toggle)
        }
        input.oninput = () => {
          if (copyButton) copyButton.disabled = !input.value
          const next = entries.slice()
          next[index] = {...next[index],[key]:input.value}
          pair.disabled = !next[index].login || !next[index].password
          update(next,index + ':' + key)
        }
        group.append(cell)
      }
      group.addEventListener('focusout', event => {
        if (group.contains(event.relatedTarget)) return
        if (search.value && group.isConnected && fields.children.length === entries.length) filter()
      })
      const actions = element('div', 've-credential-row-actions')
      actions.append(pair,action(tr('Удалить запись','Remove entry'), 'minus', () => {
        update(entries.filter((_, i) => i !== index))
        renderEntries()
        const rows = [...fields.children]
        const next = rows.find((el,i) => i >= index && !el.hidden) || rows.reverse().find(el => !el.hidden)
        // The search input owns its own undo stack. Keep Ctrl+Z with the
        // editor when removing the last match and offer to clear the filter.
        const focusTarget = next?.querySelector('input') || (search.value ? clearSearch : add)
        focusTarget.focus()
      }))
      group.append(actions)
      fields.append(group)
    })
    filter()
  }
  renderEntries()
  // A drag gesture must never export a password from a revealed field.
  row.ondragstart = event => event.preventDefault()
  return row
}
