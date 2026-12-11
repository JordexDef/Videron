import {tr} from './i18n.js'
import {editorButton} from './editor.js'
import {shortcutLabel,shortcutAria} from './shortcuts.js'

const transcriptLimit = 1024*1024
const trimReserve = 16*1024
const utf8 = new TextEncoder()
const decode = new TextDecoder('utf-8',{ignoreBOM:true})

function suffix(bytes,skip) {
  while (skip < bytes.length && (bytes[skip] & 0xc0) === 0x80) skip++
  return bytes.subarray(skip)
}

function failure(error) {
  const reason = String(error?.message ?? error)
  switch (reason) {
    case 'python-not-found':
      return tr('Установите Python 3 и добавьте его в PATH, затем повторите запуск.',
        'Install Python 3 and add it to PATH, then run the script again.')
    case 'python-busy':
      return tr('Другой скрипт ещё выполняется.', 'Another script is still running.')
    case 'python-script-too-large':
      return tr('Скрипт превышает 16 МиБ.', 'The script exceeds 16 MiB.')
    case 'python-input-too-large':
      return tr('Строка ввода превышает 64 КиБ.', 'The input line exceeds 64 KiB.')
    case 'python-input-busy':
      return tr('Скрипт ещё читает предыдущие строки. Отправьте строку ещё раз.',
        'The script is still reading earlier input. Send the line again.')
    case 'python-not-running':
      return tr('Скрипт уже завершился.', 'The script has already finished.')
    default: return reason
  }
}

export function createPythonTerminal(readSource) {
  const panel = document.createElement('section')
  panel.className = 'vd-python-terminal'
  panel.hidden = true
  panel.setAttribute('aria-label', tr('Терминал Python', 'Python terminal'))
  const header = document.createElement('header'), title = document.createElement('strong')
  title.textContent = tr('Терминал', 'Terminal')
  const status = document.createElement('span')
  status.className = 'vd-terminal-status'
  status.setAttribute('role','status')
  const output = document.createElement('pre')
  const omitted = document.createElement('small')
  omitted.className = 'vd-terminal-omitted'
  omitted.textContent = tr('Показан конец вывода', 'Showing the latest output')
  output.className = 'vd-terminal-output'
  output.tabIndex = 0
  output.setAttribute('aria-label', tr('Вывод скрипта', 'Script output'))
  const form = document.createElement('form'), input = document.createElement('input')
  input.type = 'text'
  input.placeholder = tr('Ввод для скрипта', 'Input for the script')
  input.setAttribute('aria-label',input.placeholder)
  input.autocomplete = 'off'
  input.spellcheck = false
  const send = editorButton(tr('Отправить строку', 'Send line'),'continue',()=>{})
  send.type = 'submit'
  form.append(input,send)
  form.hidden = true
  form.addEventListener('submit',sendLine)

  const run = editorButton(tr('Запустить Python', 'Run Python'),null,start,true)
  run.classList.add('vd-python-run')
  run.title = tr('Запустить на этом компьютере с правами вашего пользователя',
    'Run on this computer with your user permissions') + ' (' + shortcutLabel('Ctrl+Enter') + ')'
  run.setAttribute('aria-keyshortcuts',shortcutAria('Ctrl+Enter'))
  const stop = editorButton(tr('Остановить', 'Stop'),null,stopRun,true)
  stop.classList.add('vd-python-stop')
  const clear = editorButton(tr('Очистить вывод', 'Clear output'),'trash',clearOutput)
  const close = editorButton(tr('Закрыть терминал', 'Close terminal'),'close',()=>{
    clearOutput(); panel.hidden = true; run.focus()
  })
  header.append(title,status,stop,clear,close)
  panel.append(header,omitted,output,form)

  let session = null, stopping = Promise.resolve(), enabled = false
  let retained = 0, scrollFrame = 0, follow = true
  const sizes = new WeakMap()
  output.addEventListener('scroll',()=>{
    follow = output.scrollHeight - output.clientHeight - output.scrollTop < 8
  })
  function setStatus(label,failed = false) {
    status.textContent = label
    status.classList.toggle('is-error',failed)
  }
  function clearOutput() {
    cancelAnimationFrame(scrollFrame)
    scrollFrame = 0; follow = true
    output.replaceChildren()
    retained = 0
    omitted.hidden = true
    clear.disabled = true
  }
  function trimOldest(excess) {
    // Trim a small reserve so a long line does not get re-encoded for every character.
    let remaining = Math.min(retained,Math.max(trimReserve,excess))
    while (remaining > 0) {
      const first = output.firstElementChild, size = sizes.get(first)
      if (size <= remaining) {
        first.remove()
        retained -= size
        remaining -= size
      } else {
        const keep = suffix(utf8.encode(first.textContent),remaining)
        first.textContent = decode.decode(keep)
        retained -= size - keep.length
        sizes.set(first,keep.length)
        break
      }
    }
    omitted.hidden = false
  }
  function append(kind,text) {
    if (!text) return
    let bytes = utf8.encode(text)
    if (bytes.length > transcriptLimit) {
      bytes = suffix(bytes,bytes.length-transcriptLimit)
      text = decode.decode(bytes)
      omitted.hidden = false
    }
    const excess = retained + bytes.length - transcriptLimit
    if (excess > 0) trimOldest(excess)
    let node = output.lastElementChild
    if (node?.dataset.stream !== kind || sizes.get(node) >= trimReserve) {
      node = document.createElement('span')
      node.dataset.stream = kind
      sizes.set(node,0)
      output.append(node)
      // Alternating small writes must not create one DOM node per byte.
      if (output.childElementCount > 512) {
        const range = document.createRange()
        range.setStart(output,0); range.setEnd(output,256)
        const earlier = range.extractContents().textContent
        const first = document.createElement('span')
        first.textContent = earlier
        sizes.set(first,utf8.encode(earlier).length)
        output.prepend(first)
      }
    }
    if (!node.firstChild) node.append(document.createTextNode(text))
    else node.firstChild.appendData(text)
    sizes.set(node,sizes.get(node)+bytes.length)
    retained += bytes.length
    if (follow && !scrollFrame) scrollFrame = requestAnimationFrame(()=>{
      scrollFrame = 0
      if (follow) output.scrollTop = output.scrollHeight
    })
    clear.disabled = false
  }
  function controls() {
    run.hidden = !enabled
    run.disabled = !!session
    stop.hidden = !session
    stop.disabled = !!session?.stopRequested
    close.hidden = !!session
    form.hidden = !session?.ready || !!session.stopRequested
  }
  function finish(current,label,failed) {
    if (session !== current) return
    current.unsubscribe?.()
    session = null
    input.value = ''
    setStatus(label,failed)
    controls()
  }
  function receive(current,event) {
    if (session !== current || event?.id !== current.id) return
    switch (event.kind) {
      case 'stdout': case 'stderr': append(event.kind,event.text); break
      case 'stopped': finish(current,tr('Остановлен', 'Stopped')); break
      case 'truncated':
        clearOutput(); omitted.hidden = false; clear.disabled = false; break
      case 'exit':
        finish(current,tr('Код выхода: {code}', 'Exit code: {code}',{code:event.code}),event.code !== 0); break
    }
  }
  async function start() {
    if (!enabled || session) return
    clearOutput()
    panel.hidden = false
    const api = window.go?.main?.App, runtime = window.runtime
    if (!api?.StartPythonScript || !runtime?.EventsOn) {
      setStatus(tr('Запуск Python доступен в настольном Videron.',
        'Open Videron on your desktop to run Python.'),true)
      return
    }
    const current = {id:crypto.randomUUID(),api}
    session = current
    setStatus(tr('Запуск…', 'Starting…'))
    controls()
    try {
      const source = readSource()
      current.unsubscribe = runtime.EventsOn('videron:python-terminal',event=>receive(current,event))
      current.started = stopping.then(()=>{
        if (session === current && !current.stopRequested) return api.StartPythonScript(current.id,source)
      })
      await current.started
      if (session !== current || current.stopRequested) return
      current.ready = true
      setStatus(tr('Выполняется', 'Running'))
      controls()
    } catch (error) {
      finish(current,failure(error),true)
    }
  }
  async function sendLine(event) {
    event.preventDefault()
    const current = session
    if (!current?.ready || current.stopRequested) return
    const line = input.value
    if (utf8.encode(line).length > 64*1024) {
      setStatus(failure('python-input-too-large'),true)
      return
    }
    input.value = ''
    append('stdin',line+'\n')
    try { await current.api.WritePythonInput(current.id,line) }
    catch (error) {
      if (current === session) {
        if (!input.value) input.value = line
        setStatus(failure(error),true)
      }
    }
  }
  function stopRun() {
    const current = session
    if (!current || current.stopRequested) return stopping
    current.stopRequested = true
    setStatus(tr('Остановка…', 'Stopping…'))
    controls()
    stopping = (async()=>{
      try {
        await current.started
        await current.api.StopPythonScript(current.id)
        finish(current,tr('Остановлен', 'Stopped'))
      } catch (error) {
        if (session === current) {
          current.stopRequested = false
          setStatus(failure(error),true)
          controls()
        }
      }
    })()
    return stopping
  }
  function reset() {
    const current = session
    const stopped = stopRun()
    current?.unsubscribe?.()
    session = null
    input.value = ''
    clearOutput(); setStatus('')
    panel.hidden = true
    controls()
    return stopped
  }
  function setEnabled(value) {
    if (value !== enabled && !value) reset()
    enabled = value
    controls()
  }
  clearOutput(); controls()
  return {run,panel,start,setEnabled,reset}
}
