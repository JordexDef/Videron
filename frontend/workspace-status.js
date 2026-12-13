import { icon } from './art.js'
import { getLanguage, tr } from './i18n.js'

function storageLabel({folder, encrypted}) {
  if (!folder) return encrypted ? tr('Зашифрованная библиотека','Encrypted library') : tr('Локальное хранилище', 'Local storage')
  return encrypted ? tr('Папка с шифрованием', 'Encrypted folder') : tr('Хранилище в папке', 'Folder storage')
}

function connectionLabel(state) {
  const labels = {
    local: tr('Сервер не подключён', 'No server connected'),
    checking: tr('Проверка подключения…', 'Checking connection…'),
    connecting: tr('Подключение…', 'Connecting…'),
    paused: tr('Синхронизация на паузе', 'Sync paused'),
    online: tr('Сервер подключён', 'Server connected'),
    syncing: tr('Синхронизация…', 'Syncing…'),
    offline: tr('Сервер недоступен', 'Server unreachable'),
    error: tr('Ошибка синхронизации', 'Sync error'),
  }
  return labels[state] || labels.local
}

// A successful sign-in or a currently open connection is not a write receipt.
function deliveryStatus(model) {
  if (!model.address) return null
  if (model.needsProtection) return {state:'queued',mark:'lock',text:tr('Синхронизация ждёт пароля пространства','Sync is waiting for the space password')}
  if (model.storageState === 'failed' || model.storageState === 'unavailable') {
    return {state:'failed', mark:'x', text:tr('Не сохранено', 'Save failed')}
  }
  if (model.localChanges) return {state:'saving', mark:'more', text:tr('Сохранение на устройстве…', 'Saving on this device…')}
  if (model.uploadState === 'pending') {
    if (model.state === 'syncing') return {state:'sending', mark:'export', text:tr('Отправка на сервер…', 'Sending to server…')}
    const detail = tr('Сохранено на устройстве. Ожидает отправки.', 'Saved on this device. Waiting to send.')
    if (model.state === 'offline') return {state:'queued', mark:'globe', detail,
      text:tr('Офлайн · сохранено локально', 'Offline · saved locally')}
    if (model.state === 'paused') return {state:'queued', mark:'folder', detail,
      text:tr('На паузе · сохранено локально', 'Paused · saved locally')}
    if (model.state === 'error') return {state:'queued', mark:'x', detail,
      text:tr('Сбой отправки · сохранено локально', 'Upload failed · saved locally')}
    return {state:'queued', mark:'more', detail, text:tr('Ожидает отправки', 'Waiting to send')}
  }
  if (model.uploadState === 'confirmed') {
    if(model.conflictPending) return {state:'conflict',mark:'link',text:tr('Версии расходятся', 'Versions differ')}
    return {state:'confirmed', mark:'check', text:tr('Сохранено на сервере', 'Saved to server')}
  }
  return null
}

function lastSyncLabel(value) {
  const time = new Date(value)
  if (!value || !(time.getTime() > 0)) return tr('Нет данных', 'No sync recorded')
  return new Intl.DateTimeFormat(getLanguage(), {dateStyle: 'short', timeStyle: 'medium'}).format(time)
}

function shortAddress(address) {
  if (!address) return ''
  try {
    return new URL(address.includes('://') ? address : 'https://' + address).host || address
  } catch {
    return address
  }
}

// Keep the last acknowledgement visible during ordinary typing. Only a slow
// write or failure changes the glyph or triggers another live announcement.
export function createEditorSaveStatus() {
  const element = document.createElement('span'), badge = document.createElement('span')
  const glyph = document.createElement('i'), caption = document.createElement('span')
  element.className = 've-spacer ve-save-status'
  badge.setAttribute('role', 'status')
  glyph.setAttribute('aria-hidden', 'true')
  badge.append(glyph, caption)
  element.append(badge)
  const clock = new Intl.DateTimeFormat(getLanguage(), {hour: 'numeric', minute: '2-digit'})
  let edited = false, slowTimer, serverReceipt = false, announcedLabel

  function show(state, mark, label) {
    if (badge.dataset.state !== state) badge.dataset.state = state
    if (glyph.dataset.mark !== mark) {
      glyph.dataset.mark = mark
      glyph.innerHTML = icon(mark)
    }
    if (announcedLabel !== label) {
      announcedLabel = label
      caption.textContent = label
      badge.title = label
    }
  }

  return {
    element,
    edited() { edited = true },
    connection(model) {
      if (!model.address && !serverReceipt) return
      serverReceipt = !!model.address
      element.toggleAttribute('data-server',serverReceipt)
      const delivery = deliveryStatus(model)
      if (delivery) {
        clearTimeout(slowTimer); slowTimer = null
        show(delivery.state, delivery.mark, delivery.text)
        badge.title = delivery.state === 'confirmed' && model.lastSync ?
          delivery.text + ' · ' + lastSyncLabel(model.lastSync) : delivery.detail || delivery.text
      } else if (model.address) {
        show('connection-' + model.state, 'globe', connectionLabel(model.state))
      } else if (badge.dataset.state !== 'failed') {
        show('local', 'folder', tr('На этом устройстве', 'On this device'))
      }
    },
    writing() {
      if (serverReceipt || !edited || slowTimer || badge.dataset.state === 'failed') return
      slowTimer = setTimeout(() => show('writing', 'more', tr('Сохранение…', 'Saving…')), 650)
    },
    saved() {
      clearTimeout(slowTimer); slowTimer = null
      if (!edited && badge.dataset.state !== 'failed') return
      edited = false
      if (serverReceipt) return
      show('saved', 'check', tr('Сохранено на устройстве', 'Saved on this device'))
      const lastSave = tr('Последнее сохранение на устройстве в ', 'Last saved on this device at ') + clock.format(new Date())
      if (badge.title !== lastSave) badge.title = lastSave
    },
    failed() {
      clearTimeout(slowTimer); slowTimer = null
      show('failed', 'x', tr('Не сохранено', 'Save failed'))
    },
    close() { clearTimeout(slowTimer) }
  }
}

export function mountWorkspaceStatus({onManage, onReview, onRetry, onRetrySave, onRequirePostQuantum}) {
  const get = id => document.getElementById(id)
  const toggle = get('workspace-status-toggle'), panel = get('workspace-status-details')
  const glyph = get('workspace-status-icon'), host = get('workspace-status-host'), status = get('status')
  const closeButton = get('workspace-status-close'), facts = get('workspace-status-facts'), error = get('workspace-status-error')
  const manage = get('workspace-status-manage'), retry = get('workspace-status-retry'), retrySave = get('workspace-status-save')
  const review = get('workspace-status-review')
  const security = get('workspace-status-pq'), exchange = get('workspace-status-kex')
  const policy = get('workspace-status-policy'), requirePQ = get('workspace-status-require-pq')
  let current = {}
  let pendingPolicy = null

  function renderDetails() {
    const {state = 'local', folder, encrypted, spaceName, address, transport, lastSync, storageState} = current
    const rows = []
    function fact(label, value) {
      if (!value) return
      const term = document.createElement('dt'), description = document.createElement('dd')
      term.textContent = label
      description.textContent = value
      rows.push(term, description)
    }
    fact(tr('Состояние', 'Status'), connectionLabel(state))
    if(current.conflictPending)fact(tr('Версии', 'Versions'),tr('Требуется выбор','Choice needed'))
    if(current.serverProjectDeleted)fact(tr('Проект на сервере','Server project'),tr('Удалён. На этом компьютере доступна рабочая копия.','Deleted. The working copy is available on this computer.'))
    if (address) {
      const delivery = deliveryStatus(current)
      if (delivery && delivery.state!=='conflict') fact(tr('Правки', 'Changes'), delivery.detail || delivery.text)
      fact(tr('Адрес сервера', 'Server address'), address)
      if (transport === 'direct') fact(tr('Тип подключения', 'Connection type'), tr('Прямое соединение', 'Direct connection'))
      if (transport === 'cloudflare') fact(tr('Тип подключения', 'Connection type'), 'Cloudflare Tunnel')
      fact(tr('Последняя синхронизация', 'Last sync'), lastSyncLabel(lastSync))
    }
    fact(tr('Пространство', 'Space'), spaceName)
    if (address && folder && !current.serverProjectDeleted) {
      fact(tr('Данные на сервере','Server data'),current.needsProtection
        ? tr('На сервере зашифровано. Локальная копия пока без общего пароля.','Encrypted on the server. This copy still needs a space password.')
        : encrypted
        ? tr('Заметки и история зашифрованы','Notes and history are encrypted')
        : tr('Без общего шифрования. Сервер может читать обычные заметки и их историю.',
          'No space encryption. The server can read unprotected notes and their history.'))
    } else if(spaceName)fact(tr('Защита пространства','Space protection'),encrypted?tr('Зашифровано · открыто','Encrypted · unlocked'):tr('Без пароля пространства','No space password'))
    if (folder) fact(encrypted ? tr('Папка с шифрованием', 'Encrypted folder') : tr('Папка', 'Folder'), folder)
    else fact(tr('Хранилище', 'Storage'), tr('Локальная библиотека', 'Local library'))
    facts.replaceChildren(...rows)
    security.hidden = !address
    policy.hidden = !address || !current.canSetPolicy
    if (address) {
      const online = state === 'online' || state === 'syncing'
      if (current.pqBlocked) exchange.textContent = tr('Соединение отклонено', 'Connection rejected')
      else if (current.keyExchange) {
        let label
        if (online) label = current.postQuantum ? tr('Используется', 'In use') : tr('Классический обмен', 'Classical exchange')
        else label = current.postQuantum ? tr('При последнем подключении использовался', 'In use on last connection') :
          tr('При последнем подключении был классический обмен', 'Classical exchange on last connection')
        exchange.textContent = [label, current.keyExchange, current.tlsVersion].filter(Boolean).join(' · ')
      } else exchange.textContent = tr('Пока нет подтверждённого соединения', 'No confirmed connection yet')
      const saving = pendingPolicy && pendingPolicy.folder === folder && pendingPolicy.address === address
      requirePQ.checked = saving ? pendingPolicy.enabled : !!current.requirePostQuantum
      requirePQ.disabled = !!saving
    }
    const issues = []
    if (storageState === 'failed') issues.push(tr('Не удалось сохранить изменения.', 'Could not save your changes.'))
    if (storageState === 'unavailable') issues.push(tr('Хранилище недоступно.', 'Storage unavailable.'))
    if (current.error) issues.push(current.error)
    error.textContent = issues.join(' ')
    error.hidden = !issues.length

    const focused = document.activeElement
    review.hidden = !current.conflictPending
    retrySave.hidden = storageState !== 'failed'
    retry.hidden = !['offline','error','paused','online','syncing'].includes(state)
    retry.disabled = state === 'syncing'
    retry.textContent = current.needsProtection ? tr('Ввести пароль пространства…','Enter space password…') :
      state === 'paused' ? tr('Подключиться', 'Connect') :
      state === 'online' ? tr('Синхронизировать сейчас', 'Sync now') :
      state === 'syncing' ? connectionLabel(state) : tr('Повторить подключение', 'Retry connection')
    manage.hidden = !current.canManage
    manage.disabled = state === 'checking'
    manage.textContent = address ? tr('Настройки сервера', 'Server settings') : tr('Подключить сервер', 'Connect a server')
    if ((focused === review || focused === retrySave || focused === retry || focused === manage) && (focused.hidden || focused.disabled)) {
      closeButton.focus({preventScroll: true})
    }
  }

  function position() {
    if (!panel.open) return
    const box = toggle.getBoundingClientRect()
    const side = toggle.closest('aside').getBoundingClientRect().right + 6
    const beside = side + panel.offsetWidth + 8 <= window.innerWidth
    const left = beside ? side : Math.max(8, Math.min(box.left, window.innerWidth - panel.offsetWidth - 8))
    panel.style.left = left + 'px'
    const bottom = beside ? window.innerHeight - box.bottom : window.innerHeight - box.top + 5
    panel.style.setProperty('--status-bottom', Math.max(8, bottom) + 'px')
  }

  function close() {
    if (!panel.open) return
    panel.close()
    toggle.setAttribute('aria-expanded', 'false')
  }

  function outside(event) {
    if (panel.open && !panel.contains(event.target) && !toggle.contains(event.target)) close()
  }
  toggle.addEventListener('click', () => {
    if (panel.open) { close(); return }
    renderDetails()
    toggle.setAttribute('aria-expanded', 'true')
    panel.show()
    position()
  })
  closeButton.addEventListener('click', close)
  document.addEventListener('keydown', event => {
    if (!panel.open || event.key !== 'Escape') return
    event.preventDefault()
    event.stopPropagation()
    close()
    toggle.focus({preventScroll: true})
  }, true)
  document.addEventListener('pointerdown', outside, true)
  document.addEventListener('focusin', outside)
  window.addEventListener('resize', () => {
    if (panel.open && getComputedStyle(toggle).visibility === 'hidden') close()
    else position()
  })
  retrySave.addEventListener('click', () => onRetrySave())
  review.addEventListener('click', () => { close(); onReview() })
  retry.addEventListener('click', () => onRetry())
  requirePQ.addEventListener('change', async () => {
    const change = {folder: current.folder, address: current.address, enabled: requirePQ.checked}
    pendingPolicy = change
    renderDetails()
    try { await onRequirePostQuantum(change) }
    finally {
      if (pendingPolicy === change) pendingPolicy = null
      if (panel.open) renderDetails()
    }
  })
  manage.addEventListener('click', () => { close(); onManage() })

  function update(model) {
    current = model
    const {state = 'local', storageState, folder, encrypted, address} = model
    const delivery = deliveryStatus(model)
    const busy = state === 'checking' || state === 'connecting' || (state === 'syncing' && delivery?.state !== 'confirmed')
    const storageProblem = storageState === 'failed' || storageState === 'unavailable'
    let label = state === 'local' ? storageLabel(model) : connectionLabel(state)
    let mark = state === 'local' ? (encrypted ? 'lock' : folder ? 'folder' : 'layers') : 'link'
    if (delivery && (delivery.state === 'queued' || ['online','syncing','connecting'].includes(state))) {
      label = delivery.text
      mark = delivery.mark
    }
    if (busy) mark = 'busy'
    if (state === 'offline') mark = 'globe'
    if (state === 'error') mark = 'x'
    if (model.needsProtection) {
      label = tr('Нужен пароль пространства', 'Space password required')
      mark = 'lock'
    }
    if (model.conflictPending) {
      label = tr('Версии расходятся', 'Versions differ')
      mark = 'link'
    }
    if (storageProblem) {
      label = storageState === 'failed' ? tr('Ошибка сохранения', 'Save failed') : tr('Хранилище недоступно', 'Storage unavailable')
      mark = 'x'
    }
    if (glyph.dataset.mark !== mark) {
      glyph.dataset.mark = mark
      glyph.innerHTML = mark === 'busy' ? '' : icon(mark)
    }
    host.textContent = shortAddress(address)
    host.hidden = !address
    status.dataset.delivery = delivery?.state || ''
    status.toggleAttribute('data-conflict', !!model.conflictPending && !storageProblem)
    status.toggleAttribute('data-connected', !model.conflictPending && delivery?.state === 'confirmed' && (state === 'online' || state === 'syncing'))
    status.textContent = label
    toggle.title = tr('Сведения о подключении', 'Connection details')
    if (panel.open) { renderDetails(); position() }
  }

  update({})
  return {update, close}
}
