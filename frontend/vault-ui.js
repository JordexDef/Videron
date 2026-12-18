import {icon} from './art.js'
import {tr,getLanguage,getLanguages} from './i18n.js'
import {normalizeIdleMinutes} from './idle-lock.js'
import {getThemeMode,setTheme} from './theme.js'
import {agentClientSettings} from './agent-client-settings.js'
import {mountVoiceSettings} from './voice-settings.js'
import {createPasswordField,concealPasswordField} from './vault-password-field.js'

const openDialogs = new Set()
const noteUnlockDurationKey = 'videron.note-unlock-duration.v1'
let durationHintId = 0

// A lock cannot abandon a password change or unlock already submitted to Go.
// Scrub all fields now, then let the caller wait for those operations to settle.
export async function interruptVaultDialogs() {
  await Promise.all([...openDialogs].map(interrupt => interrupt()))
}

function el(tag, className, text) {
  const node = document.createElement(tag)
  if (className) node.className = className
  if (text !== undefined) node.textContent = text
  return node
}

function button(label, kind, action) {
  const node = el('button', 'button ' + kind, label)
  node.type = 'button'
  node.onclick = action
  return node
}

function vaultError(error) {
  const [code] = String(error?.message || error).split('|')
  switch (code) {
    case 'VD_PASSWORD': return tr('Проверьте пароль. Если он верен, зашифрованные данные могли быть повреждены.', 'Check the password. If it is correct, the encrypted data may be damaged.')
    case 'VD_WEAK_PASSWORD': return tr('Используйте пароль длиной от 8 символов.', 'Use a password with at least 8 characters.')
    case 'VD_CORRUPT': return tr('Данные повреждены. Попробуйте открыть резервную копию проекта.', 'The data is damaged. Try opening a project backup.')
    case 'VD_VERSION': return tr('Для открытия файла нужна более новая версия Videron.', 'This file requires a newer version of Videron.')
    case 'VD_LOCKED':
    case 'VD_NOT_LOADED': return tr('Сначала разблокируйте проект или заметку.', 'Unlock the project or note first.')
    case 'VD_WRITE': return tr('Ошибка записи. Проверьте доступ к файлу и свободное место.', 'Could not save the file. Check write access and free disk space.')
    case 'VD_READ': return tr('Ошибка чтения файла. Проверьте доступ к проекту.', 'Could not read the file. Check access to the project.')
    case 'VD_CHANGED': return tr('Файл проекта изменился на диске. Закройте и откройте проект снова.', 'The project file changed on disk. Close and reopen the project.')
    case 'VD_INVALID': return tr('Не удалось прочитать данные Videron.', 'Could not read the Videron data.')
    default: return tr('Не удалось выполнить действие. Попробуйте ещё раз.', 'The operation failed. Please try again.')
  }
}

// Native modal dialogs keep the map and editors inert, including their keyboard controls.
function dialog(startup = false) {
  const node = el('dialog', startup ? 'vault-dialog vault-startup' : 'vault-dialog')
  const panel = el('div', 'vault-panel')
  node.append(panel)
  let cancel = null, busy = false, interrupted = false, resolve
  const done = new Promise(r => { resolve = r })
  function clearFields() {
    for (const field of panel.querySelectorAll('input')) {
      concealPasswordField(field)
      field.value = ''
    }
  }
  function close(ok = false) {
    clearFields()
    openDialogs.delete(interrupt)
    node.close()
    node.remove()
    resolve(ok)
  }
  function content(title, onCancel) {
    clearFields()
    cancel = onCancel
    panel.replaceChildren()
    node.setAttribute('aria-label', title)
    if (startup) {
      const brand = el('div', 'vault-brand')
      const logo = el('img')
      logo.src = 'icon.svg'
      logo.alt = ''
      brand.append(logo, 'Videron')
      panel.append(brand)
    }
    const head = el('div', 'vault-heading')
    head.append(el('h2', '', title))
    if (onCancel) {
      const closeButton = el('button', 'icon-button')
      closeButton.type = 'button'
      closeButton.setAttribute('aria-label', tr('Закрыть', 'Close'))
      closeButton.innerHTML = icon('x')
      closeButton.onclick = () => { if (!busy) cancel() }
      head.append(closeButton)
    }
    panel.append(head)
  }
  let disabledForOperation=[]
  function setBusy(value) {
    if(value===busy)return
    busy = value
    node.setAttribute('aria-busy', String(value))
    if(value) {
      disabledForOperation=Array.from(panel.querySelectorAll('button:enabled,input:enabled,select:enabled'))
      for (const control of disabledForOperation)control.disabled=true
    }else{
      for (const control of disabledForOperation)control.disabled=false
      disabledForOperation=[]
    }
  }
  function settled(ok) {
    if (interrupted) { close(ok); return false }
    setBusy(false)
    return true
  }
  function interrupt() {
    interrupted = true
    clearFields()
    node.inert = true
    if (!busy) close()
    return done
  }
  node.addEventListener('cancel', event => {
    event.preventDefault()
    if (!busy) cancel?.()
  })
  document.body.append(node)
  node.showModal()
  openDialogs.add(interrupt)
  return {node, panel, content, close, done, setBusy, settled, interrupt}
}

function actionTitle(mode, note) {
  switch (mode) {
    case 'set': return note ? tr('Зашифровать заметку', 'Encrypt note') : tr('Зашифровать библиотеку', 'Encrypt library')
    case 'change': return note ? tr('Сменить пароль заметки', 'Change note password') : tr('Сменить пароль библиотеки', 'Change library password')
    case 'remove': return note ? tr('Снять пароль заметки', 'Remove note password') : tr('Снять пароль библиотеки', 'Remove library password')
    default: return note ? tr('Разблокировать заметку', 'Unlock note') : tr('Разблокировать библиотеку', 'Unlock library')
  }
}

function passwordForm(view, {mode, scope, purpose, onSubmit, onSuccess, onCancel, hasPlainHistory=false, allowRemember=false, touchID, savedUnlock, onEnrollmentError, detail, describeError}) {
  const note = scope === 'note'
  const setting = mode === 'set' || mode === 'change'
  const space=scope==='space'
  const title=space ? (setting ? tr('Зашифровать пространство','Encrypt space') : tr('Разблокировать пространство','Unlock space')) : actionTitle(mode,note)
  view.content(title, onCancel)
  const form = el('form', 'vault-form')
  form.autocomplete = 'off'
  form.noValidate = true
  const help = setting
    ? tr('Минимум 8 символов. Сохраните пароль в надёжном месте. В Videron его нельзя восстановить.', 'Use at least 8 characters. Store the password somewhere safe. Videron cannot recover it.')
    : mode === 'remove'
      ? note ? tr('Заметка будет сохраняться без отдельного пароля.', 'This note will be saved without its own password.')
             : tr('Локальная библиотека будет сохраняться в открытом виде. Заметки с отдельным паролем останутся зашифрованными.', 'The local library will be saved in plaintext. Notes with their own password will stay encrypted.')
      : space ? tr('Введите пароль пространства, чтобы открыть карту и заметки.', 'Enter the space password to open its map and notes.')
      : note ? tr('Введите пароль этой заметки.', 'Enter the password for this note.')
             : tr('Введите пароль, чтобы открыть заметки и карту.', 'Enter your password to open your notes and map.')
  const hint = el('p', 'vault-hint', help)
  if (note && mode === 'set' && purpose === 'credentials') {
    const reason = el('p','vault-hint',tr('Чтобы добавить учётную запись, задайте пароль для всей заметки.', 'Set a password for this note to add your first account.'))
    reason.id = 'vault-credentials-reason'
    view.node.setAttribute('aria-describedby',reason.id)
    form.append(reason)
  }
  if(detail)form.append(el('p','vault-hint vault-space-scope',detail))
  if(!(space && detail && mode==='unlock'))form.append(hint)
  if(hasPlainHistory)form.append(el('p','vault-hint',tr('Прежние версии останутся читаемыми в истории папки и её резервных копиях. При синхронизации они попадут на сервер и другие устройства в том же виде.','Earlier versions remain readable in this folder’s history and its backups. Sync also copies those versions to the server and other devices in readable form.')))
  function field(label,name) {
    const control=createPasswordField(label,{name})
    form.append(control.element)
    return control.input
  }
  const current = mode === 'change' || mode === 'remove' ? field(tr('Текущий пароль', 'Current password'),'current-password') : null
  const password = mode !== 'remove' ? field(setting ? tr('Новый пароль', 'New password') : tr('Пароль', 'Password'),setting?'new-password':'password') : null
  const confirm = setting ? field(tr('Повторите новый пароль', 'Confirm new password'),'confirm-password') : null
  const methods = []
  if (mode === 'unlock' && savedUnlock) methods.push({
    access:savedUnlock, glyph:'key',
    enrollLabel:tr('Запомнить доступ на этом Mac', 'Remember access on this Mac'),
    description:tr('Любой с доступом к разблокированной учётной записи macOS сможет открыть эти данные.',
      'Anyone with access to your unlocked macOS account can open this content.'),
    unlockLabel:tr('Открыть сохранённым ключом', 'Open with saved key'),
    forgetLabel:tr('Забыть сохранённый ключ', 'Forget saved key'),
    enrollmentError:tr('Пароль принят. Не удалось сохранить ключ на этом Mac.', 'Password accepted. Could not save the key on this Mac.'),
    forgetError:tr('Не удалось удалить сохранённый ключ. Попробуйте ещё раз.', 'Could not remove the saved key. Try again.'),
    unlockError:tr('Не удалось открыть сохранённым ключом. Введите пароль.', 'Could not unlock with the saved key. Enter your password.'),
    missing:'VD_SAVED_UNLOCK_MISSING', unavailable:'VD_SAVED_UNLOCK_UNAVAILABLE'
  })
  if (mode === 'unlock' && touchID) methods.push({
    access:touchID, glyph:'fingerprint',
    enrollLabel:tr('Использовать Touch ID на этом Mac', 'Use Touch ID on this Mac'),
    unlockLabel:tr('Разблокировать с Touch ID', 'Unlock with Touch ID'),
    forgetLabel:tr('Отключить Touch ID на этом Mac', 'Turn off Touch ID on this Mac'),
    enrollmentError:tr('Пароль принят. Не удалось включить Touch ID на этом Mac.', 'Password accepted. Could not turn on Touch ID on this Mac.'),
    forgetError:tr('Не удалось отключить Touch ID. Попробуйте ещё раз.', 'Could not turn off Touch ID. Try again.'),
    unlockError:tr('Touch ID не разблокировал данные. Введите пароль.', 'Touch ID could not unlock. Enter your password.'),
    missing:'VD_TOUCH_ID_MISSING', unavailable:'VD_TOUCH_ID_UNAVAILABLE'
  })
  for (const method of methods) {
    method.option = el('div','vault-access-option')
    method.option.hidden = true
    const label = el('label')
    method.remember = el('input')
    method.remember.type = 'checkbox'
    label.append(method.remember, method.enrollLabel)
    method.option.append(label)
    if (method.description) {
      const description = el('p','vault-access-description',method.description)
      description.id=password.id+'-saved-key-help'
      method.remember.setAttribute('aria-describedby',description.id)
      method.option.append(description)
    }
    form.append(method.option)
  }
  let duration, durationCaption
  if (note && mode === 'unlock' && allowRemember) {
    const label = el('label', 'vault-field')
    duration = el('select')
    duration.add(new Option(tr('При следующем открытии', 'Next time I open this note'), '0'))
    for (const minutes of [5, 15, 60]) {
      duration.add(new Option(tr('Через {minutes} мин', 'After {minutes} min', {minutes}), String(minutes)))
    }
    duration.add(new Option(tr('При выходе из пространства', 'When I leave this space'), '-1'))
    try {
      const saved = localStorage.getItem(noteUnlockDurationKey)
      if (Array.from(duration.options).some(option => option.value === saved)) duration.value = saved
    } catch {}
    durationCaption = el('span', '', tr('Когда снова запрашивать пароль', 'Ask for the password again'))
    label.append(durationCaption, duration)
    form.append(label,hint)
    hint.id='vault-duration-hint-'+(++durationHintId)
    duration.setAttribute('aria-describedby',hint.id)
    hint.setAttribute('aria-live', 'polite')
    function describeDuration() {
      if (duration.value === '0') {
        hint.textContent = tr('Заметка блокируется, когда вы её закрываете или переходите в другую вкладку.', 'The note locks when you close it or switch to another tab.')
      } else if (duration.value === '-1') {
        hint.textContent = tr('В этом пространстве заметку можно открывать повторно. Блокировка или закрытие Videron завершит доступ.', 'You can reopen the note in this space until you lock or quit Videron.')
      } else {
        hint.textContent = tr('Отсчёт начинается при разблокировке и продолжается во время работы. По истечении срока правки сохранятся.', 'The timer starts when you unlock the note and keeps running as you type. Your edits are saved when it expires.')
      }
    }
    duration.onchange = describeDuration
    describeDuration()
  }
  const errorText = el('div', 'vault-error')
  errorText.setAttribute('role', 'alert')
  const actions = el('div', 'vault-actions')
  if (onCancel) actions.append(button(tr('Отмена', 'Cancel'), 'secondary', onCancel))
  const labels = {
    set: tr('Зашифровать', 'Encrypt'),
    unlock: tr('Разблокировать', 'Unlock'),
    change: tr('Сменить пароль', 'Change password'),
    remove: tr('Снять пароль', 'Remove password'),
  }
  const submit = el('button', 'button primary', labels[mode])
  submit.type = 'submit'
  actions.append(submit)
  const forgetActions = el('div','vault-forget-actions')
  // The preferred action is placed last to match the password-only layout.
  for (const method of methods.slice().reverse()) {
    method.button = button('', 'vault-access-button secondary', () => void run(method))
    method.button.hidden = true
    method.button.innerHTML = icon(method.glyph)
    method.buttonLabel = el('span','',method.unlockLabel)
    method.button.append(method.buttonLabel)
    actions.append(method.button)
    if (method.access.forget) {
      method.forget = button(method.forgetLabel,'vault-access-forget',() => void forgetAccess(method))
      method.forget.hidden = true
      forgetActions.prepend(method.forget)
    }
  }
  form.append(errorText, actions)
  if (forgetActions.childNodes.length) form.append(forgetActions)
  view.panel.append(form)
  const first = current || password
  errorText.id=first.id+'-error'
  if(password && setting){
    hint.id=first.id+'-hint'
    password.setAttribute('aria-describedby',hint.id)
  }
  first.focus()
  let pending = false
  function showDeviceAccess() {
    if (!methods.length) return
    const primary = methods.find(method => method.status?.available && method.status.enrolled)
    submit.classList.toggle('primary',!primary)
    submit.classList.toggle('secondary',!!primary)
    submit.textContent = primary ? tr('Открыть паролем', 'Unlock with password') : labels[mode]
    for (const method of methods) {
      const {available,enrolled} = method.status ?? {}
      method.option.hidden = !available || enrolled
      method.button.hidden = !available || !enrolled
      if (method.forget) method.forget.hidden = !enrolled
      method.button.classList.toggle('primary',primary===method)
      method.button.classList.toggle('secondary',primary!==method)
      if (method.option.hidden) method.remember.checked = false
    }
    if (durationCaption) durationCaption.textContent = methods.some(method => method.status?.available)
      ? tr('Когда снова блокировать заметку', 'When to lock the note again')
      : tr('Когда снова запрашивать пароль', 'Ask for the password again')
    if (!duration) hint.hidden = !!primary
  }
  for (const method of methods) {
    // Keep password entry usable during a platform status check.
    void method.access.status().then(status => {
      method.status = status
      if (view.node.isConnected && !view.node.inert && !pending) showDeviceAccess()
    }).catch(() => {})
  }
  async function forgetAccess(method) {
    if (pending) return
    pending = true
    errorText.textContent = ''
    view.setBusy(true)
    try { await method.access.forget() }
    catch {
      if (view.settled(false)) {
        pending = false
        showDeviceAccess()
        errorText.textContent = method.forgetError
        method.forget.focus()
      }
      return
    }
    pending = false
    // Forgetting a key is never a successful unlock, even when a session
    // lock interrupts the dialog while native credential removal is pending.
    if (!view.settled(false)) return
    method.status.enrolled = false
    showDeviceAccess()
    first.focus()
  }
  function invalid(input, message) {
    errorText.textContent = message
    input.setAttribute('aria-invalid', 'true')
    input.setAttribute('aria-errormessage',errorText.id)
    input.focus()
    input.select()
  }
  form.oninput = () => {
    errorText.textContent = ''
    for (const input of form.querySelectorAll('[aria-invalid]')) {
      input.removeAttribute('aria-invalid')
      input.removeAttribute('aria-errormessage')
    }
  }
  form.onsubmit = event => {
    event.preventDefault()
    void run()
  }
  async function run(method) {
    if (pending) return
    if (!method) {
      for (const input of [current, password, confirm]) {
        if (input && !input.value) return invalid(input, tr('Введите пароль в это поле.', 'Enter a password in this field.'))
      }
      if (setting && Array.from(password.value).length < 8) return invalid(password, vaultError('VD_WEAK_PASSWORD'))
      if (confirm && confirm.value !== password.value) return invalid(confirm, tr('Пароли различаются. Повторите новый пароль.', 'Passwords differ. Enter the new password again.'))
    }
    pending = true
    errorText.textContent = ''
    for(const input of [current,password,confirm])if(input)concealPasswordField(input)
    view.setBusy(true)
    const active = method?.button ?? submit, activeLabel=method?.buttonLabel ?? submit
    const label=activeLabel.textContent
    active.classList.add('is-busy')
    activeLabel.textContent = {
      set: tr('Шифруем…', 'Encrypting…'),
      unlock: tr('Разблокируем…', 'Unlocking…'),
      change: tr('Меняем пароль…', 'Changing password…'),
      remove: tr('Снимаем пароль…', 'Removing password…')
    }[mode]
    const selectedDuration = duration?.value
    try {
      const rememberMinutes = Number(selectedDuration ?? 0)
      if (method) await method.access.unlock(rememberMinutes)
      else {
        const values = {password:password?.value, currentPassword:current?.value}
        if (duration) values.rememberMinutes = rememberMinutes
        const enroll = methods.filter(method => method.remember.checked && !method.option.hidden)
        const showProgress=message=>{
          if(!view.node.isConnected || view.node.inert || !pending)return
          let progress=form.querySelector('.vault-progress')
          if(!progress){
            progress=el('div','vault-hint vault-progress')
            progress.setAttribute('role','status')
            actions.before(progress)
          }
          progress.textContent=message
        }
        if(space && detail)await onSubmit(values,showProgress)
        else await onSubmit(values)
        for (const method of enroll) {
          if (view.node.inert) break
          try { await method.access.enroll(values.password) }
          catch {
            if (!view.node.inert) onEnrollmentError?.(method.enrollmentError)
          }
        }
      }
    } catch (error) {
      pending = false
      if (!view.settled(false)) return
      form.querySelector('.vault-progress')?.remove()
      active.classList.remove('is-busy')
      activeLabel.textContent = label
      const code = String(error?.message || error).split('|')[0]
      if (method) {
        if (code === method.missing || code === 'VD_PASSWORD') method.status.enrolled = false
        if (code === method.unavailable) method.status.available = false
        showDeviceAccess()
        errorText.textContent = code === 'VD_TOUCH_ID_CANCELLED'
          ? tr('Можно снова использовать Touch ID или ввести пароль.', 'Use Touch ID again or enter your password.')
          : method.unlockError
        first.focus()
        return
      }
      showDeviceAccess()
      const message = describeError?.(error) || vaultError(error)
      if (code === 'VD_PASSWORD') {
        first.value = ''
        invalid(first, message)
      } else {
        errorText.textContent = message
        first.focus()
      }
      return
    }
    if (!view.settled(true)) return
    if (duration) {
      try { localStorage.setItem(noteUnlockDurationKey, selectedDuration) } catch {}
    }
    onSuccess()
  }
}

export function openVaultPassword({mode, scope = 'note', purpose, onSubmit, signal, hasPlainHistory=false, allowRemember=false, touchID, savedUnlock, onEnrollmentError, detail, describeError}) {
  if (signal?.aborted) return Promise.resolve(false)
  const view = dialog()
  passwordForm(view, {mode, scope, purpose, onSubmit, hasPlainHistory, allowRemember, touchID, savedUnlock, onEnrollmentError, detail, describeError,
    onSuccess:() => view.close(true), onCancel:() => view.close()})
  if (!signal) return view.done
  signal.addEventListener('abort',view.interrupt,{once:true})
  return view.done.finally(()=>signal.removeEventListener('abort',view.interrupt))
}

export function showVaultUnlock({onUnlock,touchID,savedUnlock,onEnrollmentError}) {
  const view = dialog(true)
  passwordForm(view, {mode:'unlock', scope:'project', touchID, savedUnlock, onEnrollmentError,
    onSubmit:({password}) => onUnlock(password), onSuccess:() => view.close(true)})
  return view.done
}

function idleSettings(view, initialMinutes, commit) {
  const presets = [1, 5, 15, 30, 60]
  const section = el('section', 'vault-settings-section')
  const label = el('label', 'vault-field')
  label.append(el('span', '', tr('Блокировать после бездействия', 'Lock after inactivity')))
  const select = el('select')
  select.id = 'auto-lock-delay'
  label.append(select)
  section.append(el('h3', '', tr('Автоблокировка', 'Auto-lock')),label)
  const custom = el('form', 'vault-custom-delay'), field = el('label', 'vault-field')
  const input = el('input')
  input.type = 'number'; input.min = '1'; input.step = '1'; input.required = true
  custom.noValidate = true
  field.append(el('span', '', tr('Минуты', 'Minutes')), input)
  const apply = el('button', 'button secondary', tr('Применить', 'Apply'))
  apply.type = 'submit'
  custom.append(field, apply)
  section.append(custom)
  const errorText = el('div', 'vault-error')
  errorText.setAttribute('role', 'alert')
  section.append(errorText)
  const windows=/Windows|Win32|Win64/i.test(navigator.userAgentData?.platform || navigator.platform)
  const hint=el('p','vault-hint',windows
    ? tr('Videron сохраняет правки и блокирует пространства и заметки под паролем. При блокировке Windows это происходит сразу, даже без таймера.', 'Videron saves your edits and locks protected spaces and notes. Locking Windows does this immediately, even with the timer off.')
    : tr('Videron сохраняет правки и блокирует пространства и заметки под паролем. У отдельной заметки срок доступа может закончиться раньше.', 'Videron saves your edits and locks protected spaces and notes. An individual note’s access timer can expire sooner.'))
  hint.id='auto-lock-description'
  select.setAttribute('aria-describedby',hint.id)
  section.append(hint)
  let saved = normalizeIdleMinutes(initialMinutes)
  function showValue() {
    select.replaceChildren(new Option(tr('Без таймера','No idle timer'),'0'))
    const minutesList=saved && !presets.includes(saved)?[...presets,saved].sort((a,b)=>a-b):presets
    for (const minutes of minutesList) select.add(new Option(tr('{minutes} мин','{minutes} min',{minutes}),String(minutes)))
    select.add(new Option(tr('Другой интервал…','Custom interval…'),'custom'))
    select.value=String(saved)
    custom.hidden=true
    input.value = String(saved || 10)
  }
  async function save(minutes) {
    errorText.textContent = ''
    if (saved === minutes) { showValue(); select.focus(); return }
    view.setBusy(true)
    try {
      await commit(minutes)
      saved = minutes
    } catch (error) {
      if (!view.settled(false)) return
      showValue(); errorText.textContent = vaultError(error); select.focus()
      return
    }
    if (view.settled(true)) { showValue(); select.focus() }
  }
  select.onchange = () => {
    errorText.textContent = ''
    input.removeAttribute('aria-invalid')
    if (select.value === 'custom') {
      custom.hidden = false; input.focus(); input.select()
    } else {
      custom.hidden = true
      save(Number(select.value))
    }
  }
  custom.onsubmit = event => {
    event.preventDefault()
    const minutes = normalizeIdleMinutes(input.valueAsNumber)
    if (minutes) save(minutes)
    else {
      errorText.textContent = tr('Введите целое число минут больше нуля.', 'Enter a positive whole number of minutes.')
      input.setAttribute('aria-invalid','true')
      input.focus()
    }
  }
  input.oninput=()=>{input.removeAttribute('aria-invalid');errorText.textContent=''}
  showValue()
  return section
}

function themeSettings() {
  const group = el('fieldset', 'theme-settings')
  group.append(el('legend', '', tr('Тема оформления', 'Theme')))
  const choices = el('div', 'theme-options')
  const modes = [['system', tr('Как в системе', 'Use system setting')], ['light', tr('Светлая', 'Light')], ['dark', tr('Тёмная', 'Dark')]]
  for (const [value, name] of modes) {
    const label = el('label', 'theme-option')
    const input = el('input')
    input.type = 'radio'; input.name = 'app-theme'; input.value = value
    input.checked = value === getThemeMode()
    input.onchange = () => { if (input.checked) setTheme(value) }
    const swatch = el('span', 'theme-sample ' + value)
    swatch.setAttribute('aria-hidden', 'true')
    label.append(swatch, input, el('span', 'theme-label', name))
    choices.append(label)
  }
  group.append(choices)
  return group
}

export function openAgentClientSettings(native, session) {
  const view = dialog()
  view.content(tr('Внешние агенты', 'External agents'), () => view.close())
  view.panel.append(agentClientSettings(view, native, session, true))
  return view.done
}

export function openVaultSettings({protected:encrypted = false, available = true, canLock = false, onEnable, onChange, onDisable, onLock, idleMinutes = 0, onIdleMinutesChange, native, agentSession, spaceName='', folderProtection=null, focusProtection=false, onSeparate, onProtectSpace, needsProtection, onBackups, onDevices, onLanguage, onExtensions, draftWarning}) {
  const view = dialog()
  let voice
  void view.done.then(() => voice?.dispose())
  function edit(mode) {
    voice?.dispose(); voice = null
    const callbacks = {
      set: ({password}) => onEnable(password),
      change: ({currentPassword, password}) => onChange(currentPassword, password),
      remove: ({currentPassword}) => onDisable(currentPassword),
    }
    passwordForm(view, {
      mode, scope:'project', onSubmit:callbacks[mode], onCancel:()=>show(mode),
      detail:mode==='set'?draftWarning?.():undefined,
      onSuccess:() => { encrypted = mode !== 'remove'; show('protection') },
    })
  }
  function show(focus='') {
    voice?.dispose(); voice = null
    view.content(tr('Настройки', 'Settings'), () => view.close())
    view.panel.append(themeSettings())
    if(onLanguage){
      const row=el('div','interface-settings')
      const language=el('label','language-row',tr('Язык','Language'))
      const select=el('select')
      select.id='language-select'
      select.setAttribute('aria-label',tr('Язык интерфейса','Interface language'))
      for(const {code,name} of getLanguages()){
        const option=new Option(name,code)
        option.lang=code
        select.append(option)
      }
      select.value=getLanguage()
      select.onchange=()=>{onLanguage(select.value);show('language')}
      language.append(select);row.append(language)
      if(onExtensions){
        const extensions=button(tr('Расширения','Extensions'),'secondary',()=>{view.close(true);onExtensions()})
        extensions.id='extensions'
        const glyph=el('i');glyph.innerHTML=icon('extensions');glyph.setAttribute('aria-hidden','true')
        extensions.prepend(glyph);row.append(extensions)
      }
      view.panel.append(row)
    }
    const section = el('section', 'vault-settings-section space-protection')
    const heading=el('h3','',spaceName?tr('Защита пространства','Space protection'):tr('Локальная библиотека','Local library'))
    heading.tabIndex=-1
    section.append(heading)
    view.panel.append(section)
    const folder=folderProtection!==null
    const activeEncrypted=folder?folderProtection:encrypted
    const state=activeEncrypted?tr('Зашифровано · открыто','Encrypted · unlocked'):tr('Без пароля пространства','No space password')
    if(available)section.append(el('p','space-protection-state',[spaceName,state].filter(Boolean).join(' — ')))
    const libraryScope=tr('Пароль библиотеки действует на все пространства, сохранённые в библиотеке Videron на этом устройстве.','The library password covers every space stored in the Videron library on this device.')
    section.append(el('p','vault-hint',!available?tr('Шифрование доступно в настольном приложении Videron.', 'Encryption is available in the Videron desktop app.')
      : !folder?libraryScope:activeEncrypted?tr('Карта, заметки и история этой папки защищены отдельным паролем пространства.','The map, notes and history in this folder are encrypted with the space password.')
      : needsProtection?tr('На другом устройстве включили шифрование. Введите пароль пространства, чтобы защитить эту копию и продолжить синхронизацию.','Encryption was enabled on another device. Enter the space password to protect this copy and resume sync.')
      : onProtectSpace?tr('Пароль защитит карту, заметки и историю в этой папке и на подключённом сервере.','A space password protects the map, notes and history in this folder and on the connected server.')
      : tr('Эта папка хранит карту и заметки без общего пароля. Можно создать зашифрованную копию в другой папке.','This folder stores the map and notes without a space password. You can create an encrypted copy in another folder.')))
    const actions = el('div', 'vault-settings-actions')
    let returnTarget=heading
    function libraryActions(target){
      for(const mode of encrypted?['change','remove']:['set']){
        const label=mode==='set'?tr('Задать пароль библиотеки','Set library password'):mode==='change'?tr('Сменить пароль библиотеки','Change library password'):tr('Снять пароль библиотеки','Remove library password')
        const action=button(label,mode==='set' && !onProtectSpace?'primary':'secondary',()=>edit(mode))
        target.append(action)
        if(focus===mode)returnTarget=action
      }
    }
    if(onProtectSpace)actions.append(button(needsProtection?tr('Ввести пароль пространства…','Enter space password…'):tr('Зашифровать пространство…','Encrypt space…'),'primary',()=>{
      view.close(true);onProtectSpace()
    }))
    if(available && !folder)libraryActions(actions)
    if(onSeparate)actions.append(button(folder?tr('Создать зашифрованную копию…','Create encrypted copy…'):
      tr('Отдельный пароль пространства…','Separate space password…'),folder && !onProtectSpace?'primary':'secondary',()=>{
        view.close(true);onSeparate()
      }))
    if (available && (encrypted || canLock) && onLock) actions.append(button(tr('Заблокировать сейчас','Lock now'),activeEncrypted?'primary':'secondary',()=>{
      view.close(true);onLock()
    }))
    if(onBackups)actions.append(button(tr('Резервные копии…','Server backups…'),'secondary',()=>{view.close(true);onBackups()}))
    if(onDevices)actions.append(button(tr('Устройства сервера…','Server devices…'),'secondary',()=>{view.close(true);onDevices()}))
    section.append(actions)
    if(available && folder){
      const details=el('details','space-library-password')
      details.append(el('summary','',tr('Пароль локальной библиотеки','Local library password')))
      details.append(el('p','vault-hint',libraryScope))
      const controls=el('div','vault-settings-actions')
      libraryActions(controls);details.append(controls);section.append(details)
      if(returnTarget!==heading)details.open=true
    }
    if (available && onIdleMinutesChange) {
      view.panel.append(idleSettings(view, idleMinutes, async minutes => {
        await onIdleMinutesChange(minutes)
        idleMinutes = minutes
      }))
    }
    if (native?.VoiceStatus) {
      voice = mountVoiceSettings(native)
      view.panel.append(voice.element)
    }
    if (native?.ListAgentClients) view.panel.append(agentClientSettings(view, native, agentSession))
    if(focus==='language')view.panel.querySelector('#language-select').focus()
    else if(focus)returnTarget.focus()
    else view.panel.querySelector('.theme-option input:checked').focus()
  }
  show(focusProtection?'protection':'')
  return view.done
}
