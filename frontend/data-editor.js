import {
  EditorState, EditorView, Compartment, StateField, StateEffect, Decoration, Transaction,
  keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter, drawSelection, placeholder,
  defaultKeymap, history, historyKeymap, undo, redo, undoDepth, redoDepth, indentWithTab, isolateHistory,
  search, searchKeymap, openSearchPanel, gotoLine, HighlightStyle, syntaxHighlighting, bracketMatching,
  indentOnInput, StreamLanguage, tags, json, javascript, python, sql, html, css
} from './vendor/codemirror/editor-core.js'
import { tr, getLanguage } from './i18n.js'
import {fieldView,restoreFieldView} from './editor-view.js'
import { isLightTheme } from './theme.js'
import { historyDirection, isMacPlatform, primaryCommand, shortcutAria, shortcutLabel } from './shortcuts.js'
import { editorButton, noteRelations, noteDetails, notePrivacyButton, noteSearchButton,
  finishNoteSession, keepTabInEditor } from './editor.js'
import { createTagNavigator, noteTags } from './note-tags.js'
import { createSearchReveal } from './search-reveal.js'
import { transformDataLines } from './data-transform.js'
import { lineEndingSupport, sourceSlice, insertedEndings, tableTransformEndings, editorOffset, sourceOffset } from './data-line-endings.js'
import { textDocument, buildDataDocument } from './data-document.js'
import { dataExtensions as extensions, dataFileLanguage, readTextFile } from './data-files.js'
import { captureDataHistory, restoreDataHistory, dataTitle, dataTitleSupport, changeDataTitle,
  dataDetailsChange, changeDataDetails } from './data-editor-history.js'
import { mountDelimitedGrid } from './delimited-grid.js'
import { detectDelimitedFormat, delimiterSampleLimit } from './delimited-format.js'
import { mountAgentTaskList } from './agent-task-list.js'
import { createPythonTerminal } from './python-terminal.js'

function element(tag, className, label) {
  const node = document.createElement(tag)
  node.className = className
  if (label) node.textContent = label
  return node
}

function delimited(separator) {
  return StreamLanguage.define({
    startState: () => ({quoted:false}),
    token(stream, state) {
      if (!state.quoted && stream.eat(separator)) return 'separator'
      if (!state.quoted && stream.peek() !== '"') {
        while (!stream.eol() && stream.peek() !== separator) stream.next()
        return null
      }
      if (!state.quoted) { stream.next(); state.quoted = true }
      while (!stream.eol()) {
        if (stream.next() === '"' && !stream.eat('"')) { state.quoted = false; break }
      }
      return 'string'
    }
  })
}

const formats = {
  text: {label:() => tr('Текст','Plain text'), extension:() => []},
  csv: {label:'CSV', extension:() => delimited(',')},
  tsv: {label:'TSV', extension:() => delimited('\t')},
  json: {label:'JSON', extension:json},
  jsonl: {label:'JSON Lines', extension:() => StreamLanguage.define({
    token(stream) {
      if (stream.eatSpace()) return null
      if (stream.match(/"(?:[^"\\]|\\.)*(?:"|$)/)) return stream.match(/^\s*:/,false) ? 'propertyName' : 'string'
      if (stream.match(/^-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/)) return 'number'
      if (stream.match(/^(?:true|false|null)\b/)) return 'atom'
      stream.next(); return null
    }
  })},
  javascript: {label:'JavaScript', extension:javascript},
  typescript: {label:'TypeScript', extension:() => javascript({typescript:true})},
  python: {label:'Python', extension:python},
  sql: {label:'SQL', extension:sql},
  html: {label:'HTML', extension:html},
  css: {label:'CSS', extension:css}
}
const operations = [
  ['sort-asc','Сортировать по возрастанию','Sort ascending'],
  ['sort-desc','Сортировать по убыванию','Sort descending'],
  ['unique','Удалить дубликаты строк','Remove duplicate lines'],
  ['remove-empty','Удалить пустые строки','Remove blank lines'],
  ['trim','Обрезать пробелы по краям','Trim surrounding whitespace']
]
const russianPhrases = {
  Find:'Найти', Replace:'Заменить', next:'Далее', previous:'Назад', all:'Все', 'match case':'С учётом регистра',
  regexp:'Рег. выражение', 'by word':'Слово целиком', replace:'Заменить', 'replace all':'Заменить все',
  close:'Закрыть', 'Go to line':'Перейти к строке', go:'Перейти', 'current match':'Совпадение', 'on line':'в строке',
  'replaced match on line $':'Замена в строке $', 'replaced $ matches':'Выполнено замен: $',
  'Selection deleted':'Выделение удалено'
}
const palette = HighlightStyle.define([
  {tag:[tags.keyword,tags.modifier,tags.operatorKeyword], color:'var(--ve-keyword,#c8b1df)'},
  {tag:[tags.string,tags.special(tags.string)], color:'var(--ve-string,#d2bd9b)'},
  {tag:[tags.number,tags.bool,tags.null,tags.atom], color:'var(--ve-number,#d5a9a5)'},
  {tag:[tags.propertyName,tags.attributeName,tags.function(tags.variableName)], color:'var(--ve-key,#a8c6e0)'},
  {tag:[tags.typeName,tags.className,tags.tagName], color:'var(--ve-type,#ccc39f)'},
  {tag:[tags.comment,tags.meta], color:'var(--ve-comment,#989898)', fontStyle:'italic'},
  {tag:[tags.separator,tags.bracket,tags.operator], color:'var(--ve-operator,#b5adb9)'}
])
const darkEditor = EditorView.theme({}, {dark:true})
const lightEditor = EditorView.theme({}, {dark:false})
const currentScheme = () => isLightTheme() ? lightEditor : darkEditor
const flash = StateEffect.define()
const highlights = StateField.define({
  create:() => Decoration.none,
  update(value,tr) {
    for (const effect of tr.effects) if (effect.is(flash)) return effect.value
    return tr.docChanged ? Decoration.none : value
  },
  provide:field => EditorView.decorations.from(field)
})

function lineSpan({doc, selection}) {
  const {from,to,empty} = selection.main
  if (empty) return {from:0,to:doc.length}
  const last = doc.lineAt(to)
  return {from:doc.lineAt(from).from, to:last.from === to ? to : Math.min(doc.length,last.to+1)}
}

export function openDataEditor({note,notes=[],areas=[],onChange,onClose,onOpenNote,onSearch,onReturn,
  beforeClose,manageProtection,isProtected,openPrivacyMenu,saveIndicator,agentButton,agentTaskActions,historySession,backLabel=tr('К карте','Back to map')}) {
  const previousFocus = document.activeElement
  const root = element('section','vd-editor ve-data-editor')
  root.setAttribute('role','region')
  root.setAttribute('aria-label',tr('Редактор данных','Data editor'))
  const header = element('header','ve-head'), workspace = element('div','ve-board-layout')
  const main = element('main','vd-data-main'), bar = element('div','ve-under-head vd-data-bar')
  bar.setAttribute('role','group'); bar.setAttribute('aria-label',tr('Инструменты работы с данными','Data tools'))
  const host = element('div','vd-data-host'), footer = element('footer','vd-data-footer')
  const tableHost = element('div','vd-data-table-host')
  tableHost.hidden = true
  const title = element('input','ve-head-title ve-canvas-title')
  title.value = note.title || ''; title.placeholder = tr('Без названия','Untitled')
  title.setAttribute('aria-label',tr('Название заметки','Note title'))
  const titleReveal = createSearchReveal({root,title})
  const format = element('select','vd-data-format')
  format.setAttribute('aria-label',tr('Формат данных','Data format'))
  for (const [id,{label}] of Object.entries(formats))
    format.add(new Option(typeof label === 'function' ? label() : label,id))
  format.value = Object.hasOwn(formats,note.dataLanguage) ? note.dataLanguage : 'text'
  let source = note.dataText || ''
  let relations = noteRelations(note), finished = false, dirty = false, closePending, running
  let idleTimer, maxTimer, flashTimer, view, sourceDoc, grid, tableState, textScroll
  let hasHeader = note.dataHasHeader !== false, docRevision = 0, lastTableView, gridFormat
  const languageSlot = new Compartment(), themeSlot = new Compartment(), historySlot = new Compartment()
  const tagNav = createTagNavigator({root,notes,noteId:note.id,onOpenNote:onOpenNote && navigateTo})
  const details = noteDetails({root,note,notes,areas,current:() => relations,update(patch,point,replaying) {
    if (!replaying) {
      commitTitle()
      const before=details.snapshot()
      const after={relations:{...relations,...patch},point:point ?? before.point}
      const spec={effects:changeDataDetails(before,after),annotations:isolateHistory.of('full')}
      if (tableState) applyTableTransaction(tableState.update(spec))
      else view.dispatch(spec)
      return
    }
    relations = {...relations,...patch}; onChange?.({...patch,...point}); details.sync()
  },openNote:onOpenNote && navigateTo,openTag:onOpenNote && tagNav.open})
  header.append(editorButton(backLabel,'back',goBack,true),element('span','ve-head-divider'),title,saveIndicator ?? element('span','ve-spacer'))
  if (onSearch) header.append(noteSearchButton(() => {flush(); onSearch()}))
  if (agentButton) header.append(agentButton)
  if (manageProtection) header.append(notePrivacyButton(() => {flush(); return manageProtection()},isProtected,openPrivacyMenu))
  header.append(details.toggle)

  const menuHost = element('div','vd-data-menu-host'), menu = element('div','vd-data-menu')
  menu.hidden = true; menu.setAttribute('role','menu'); menu.id = 'vd-data-operations'
  const menuButton = editorButton(tr('Строки','Lines'),null,() => showMenu(menu.hidden))
  menuButton.removeAttribute('aria-label')
  menuButton.removeAttribute('title')
  menuButton.append(element('span','vd-data-lines-label',tr('Строки','Lines')),element('span','vd-data-more-label',tr('Ещё','More')))
  menuButton.classList.add('vd-data-menu-button')
  menuButton.setAttribute('aria-haspopup','menu'); menuButton.setAttribute('aria-controls',menu.id)
  menuButton.setAttribute('aria-expanded','false')
  const scope = element('div','vd-data-scope')
  menu.append(scope)
  for (const [id,ru,en] of operations) {
    const action = editorButton(tr(ru,en),null,() => runOperation(id),true)
    action.setAttribute('role','menuitem'); action.dataset.operation = id; menu.append(action)
  }
  function showMenu(open) {
    menu.hidden = !open; menuButton.setAttribute('aria-expanded',String(open))
    if (open) {
      scope.textContent = view.state.selection.main.empty ? tr('Весь документ','Entire document') : tr('Выделенные строки','Selected lines')
      menu.querySelector('button').focus()
    }
  }
  menuHost.append(menuButton,menu)
  function navigateMenu(event,close,trigger) {
    const choices = Array.from(event.currentTarget.querySelectorAll('button')).filter(button => button.getClientRects().length), i = choices.indexOf(document.activeElement)
    if (event.key === 'Escape') {event.preventDefault(); event.stopPropagation(); close(); trigger.focus()}
    if (['ArrowDown','ArrowUp','Home','End'].includes(event.key)) {
      event.preventDefault()
      choices[event.key === 'Home' ? 0 : event.key === 'End' ? choices.length-1 :
        (i + (event.key === 'ArrowUp' ? -1 : 1) + choices.length) % choices.length].focus()
    }
  }
  menu.addEventListener('keydown',event => navigateMenu(event,() => showMenu(false),menuButton))
  root.addEventListener('focusin',e => {if (!menu.hidden && !menuHost.contains(e.target)) showMenu(false)})
  root.addEventListener('pointerdown',e => {if (!menu.hidden && !menuHost.contains(e.target)) showMenu(false)})

  const fileInput = element('input',''); fileInput.type = 'file'; fileInput.hidden = true
  fileInput.accept = ['text/*', ...Object.keys(extensions).map(ext => '.'+ext)].join(',')
  const insertFile = editorButton(tr('Вставить файл…','Insert file…'),'folder',() => fileInput.click(),true)
  const compactImport = editorButton(insertFile.title,'folder',() => {showMenu(false); fileInput.click()},true)
  compactImport.classList.add('vd-data-compact-file')
  compactImport.setAttribute('role','menuitem')
  menu.append(compactImport)
  const mode = element('div','vd-data-view-switch')
  mode.setAttribute('role','group'); mode.setAttribute('aria-label',tr('Представление данных','Data view'))
  const textButton = editorButton(tr('Текст','Text'),null,() => {showText(); view.focus()},true)
  const tableButton = editorButton(tr('Таблица','Table'),null,requestTable,true)
  textButton.dataset.dataView = 'text'; tableButton.dataset.dataView = 'table'
  const separators = element('div','vd-data-menu vd-separators')
  separators.hidden = true
  separators.setAttribute('role','menu')
  separators.setAttribute('aria-label',tr('Разделитель столбцов','Column separator'))
  separators.id = 'vd-data-separators'
  separators.append(element('div','vd-data-scope',tr('Разделитель столбцов','Column separator')))
  for (const [value,label] of [['csv',tr('Запятая (CSV)','Comma (CSV)')],['tsv',tr('Табуляция (TSV)','Tab (TSV)')]]) {
    const choice = editorButton(label,null,() => openAsTable(value),true)
    choice.setAttribute('role','menuitem')
    separators.append(choice)
  }
  function closeSeparators() {
    separators.hidden = true
    tableButton.removeAttribute('aria-expanded')
    tableButton.removeAttribute('aria-controls')
  }
  separators.addEventListener('keydown',event => navigateMenu(event,closeSeparators,tableButton))
  root.addEventListener('focusin',event => { if (!mode.contains(event.target)) closeSeparators() })
  root.addEventListener('pointerdown',event => { if (!mode.contains(event.target)) closeSeparators() })
  mode.append(textButton,tableButton,separators)
  const find = editorButton(tr('Найти и заменить','Find and replace'),'findInNote',findInText)
  const undoButton = editorButton(tr('Отменить','Undo'),'undo',() => applyHistory(undo))
  const redoButton = editorButton(tr('Повторить','Redo'),'redo',() => applyHistory(redo))
  insertFile.classList.add('vd-data-file')
  const sourceTools = element('div','vd-data-source-tools')
  const commands = element('div','vd-data-commands')
  const terminal = createPythonTerminal(() => {flush(); return source})
  sourceTools.append(menuHost,insertFile,fileInput)
  commands.append(find,undoButton,redoButton)
  bar.append(mode,format,terminal.run,sourceTools,commands)
  const lines = element('span','vd-data-lines'), message = element('span','vd-data-message')
  message.setAttribute('role','status')
  function cancelTextOperation() {
    if (!running) return false
    running.abort(); return true
  }
  const cancel = editorButton(tr('Отмена','Cancel'),null,cancelTextOperation,true)
  cancel.hidden = true
  const cursor = editorButton(tr('Перейти к строке','Go to line'),'hash',() => gotoLine(view),true)
  for (const [control, chord] of [[find,'Ctrl+F'], [cursor,'Ctrl+G'], [undoButton,'Ctrl+Z'], [redoButton,'Ctrl+Shift+Z'], [cancel,'Escape']]) {
    control.title += ' ('+shortcutLabel(chord)+')'
    control.setAttribute('aria-keyshortcuts',shortcutAria(chord))
  }
  footer.append(lines,element('span','ve-spacer'),message,cancel,cursor)
  const tasks = mountAgentTaskList(note.id, notes, {openNote:navigateTo,...agentTaskActions})
  main.append(tasks.element,host,tableHost,terminal.panel,footer); workspace.append(main,details.panel); root.append(header,bar,workspace); document.body.append(root)
  tagNav.trackTitle(title)
  const numbers = new Intl.NumberFormat(getLanguage())
  function status(state) {
    const pos = state.selection.main.head, line = state.doc.lineAt(pos)
    lines.textContent = tr('Строк: ','Lines: ') + numbers.format(state.doc.lines)
    cursor.lastChild.textContent = tr('Стр ','Ln ') + numbers.format(line.number) + tr(', стлб ',', Col ') + numbers.format(pos-line.from+1)
    undoButton.disabled = !undoDepth(state); redoButton.disabled = !redoDepth(state)
  }
  function flush() {
    clearTimeout(idleTimer); clearTimeout(maxTimer); maxTimer = null
    if (!dirty || finished) return
    const state = tableState ?? view.state
    if (sourceDoc !== state.doc) {
      source = sourceSlice(state)
      sourceDoc = state.doc
    }
    dirty = false
    onChange?.({dataText:source, plain:source.slice(0,240), weight:source.length})
  }
  function scheduleFlush() {
    dirty = true
    clearTimeout(idleTimer); idleTimer = setTimeout(flush,320)
    maxTimer ??= setTimeout(flush,1500)
  }
  function setTitle() {
    const tags = noteTags(title.value,'')
    details.setTags(tags); tagNav.syncTitle(); onChange?.({title:title.value,tags})
  }
  function commitTitle() {
    const current=tableState ?? view?.state
    if (!current || dataTitle(current)===title.value) return
    const spec={effects:changeDataTitle(title.value),annotations:isolateHistory.of('full')}
    if (tableState) applyTableTransaction(tableState.update(spec))
    else view.dispatch(spec)
  }
  function reflectTitle(before,after) {
    const value=dataTitle(after)
    if (value!==dataTitle(before) && title.value!==value) {
      title.value=value
      setTitle()
    }
  }
  function setLanguage() {
    closeSeparators()
    const effects = languageSlot.reconfigure(formats[format.value].extension())
    if (grid && (format.value === 'csv' || format.value === 'tsv')) {
      releaseTable()
      tableState = tableState.update({effects}).state
      mountTable()
    } else {
      showText()
      view.dispatch({effects})
    }
    onChange?.({dataLanguage:format.value})
  }
  format.onchange = () => {setLanguage(); focusContent()}
  const editorExtensions = [
    lineEndingSupport(source), dataTitleSupport(title.value), languageSlot.of(formats[format.value].extension()), syntaxHighlighting(palette), indentOnInput(),
    bracketMatching(), historySlot.of(history()), lineNumbers(), highlightActiveLineGutter(), highlightActiveLine(), drawSelection(),
    search({top:true}), highlights, themeSlot.of(currentScheme()), EditorState.tabSize.of(4),
    keymap.of([{key:'Mod-g',run:gotoLine},
      ...searchKeymap,{key:'Escape',run:cancelTextOperation},...historyKeymap,indentWithTab,...defaultKeymap]),
    EditorState.phrases.of(Object.fromEntries(Object.entries(russianPhrases).map(([en,ru])=>[en,tr(ru,en)]))),
    EditorView.contentAttributes.of({'aria-label':tr('Содержимое заметки данных','Data note contents'), spellcheck:'false'}),
    placeholder(tr('Введите данные или вставьте файл…','Type data or insert a file…')),
    EditorView.updateListener.of(update => {
      const changes=update.transactions.map(dataDetailsChange).filter(Boolean)
      for (const change of changes) details.replay(change)
      reflectTitle(update.startState,update.state)
      if (update.docChanged) {
        docRevision++
        if (!update.transactions.some(transaction =>
          transaction.isUserEvent('input.transform') || transaction.isUserEvent('input.import'))) running?.abort()
        scheduleFlush()
      }
      if (update.docChanged || update.selectionSet || changes.length || dataTitle(update.startState)!==dataTitle(update.state)) status(update.state)
    })
  ]
  const restored = restoreDataHistory(historySession?.take(),source,title.value)
  const state = restored ? restored.update({effects:StateEffect.reconfigure.of(editorExtensions)}).state :
    EditorState.create({doc:textDocument(source),extensions:editorExtensions})
  function applyTheme() {
    const effects = themeSlot.reconfigure(currentScheme())
    if (tableState) tableState = tableState.update({effects}).state
    else view.dispatch({effects})
  }
  view = new EditorView({state,parent:host})
  window.addEventListener('videron:themechange',applyTheme)
  sourceDoc = state.doc
  syncViewButtons()
  status(state); details.sync(); details.setTags(noteTags(title.value,''))
  title.oninput = () => {
    setTitle()
    // A title edit becomes one operation on blur or an explicit Undo.
    const current=tableState ?? view.state
    if (dataTitle(current)===title.value) status(current)
    else { undoButton.disabled=false; redoButton.disabled=true }
  }
  title.onblur = commitTitle
  title.onkeydown = e => {
    if (e.isComposing || e.keyCode===229) return
    const direction=historyDirection(e)
    if (direction) {
      e.preventDefault();e.stopPropagation();commitTitle()
      applyHistory(direction==='redo'?redo:undo,false)
    } else if (e.key === 'Enter') focusContent()
  }

  function syncViewButtons() {
    terminal.setEnabled(format.value === 'python')
    mode.hidden = !['text','csv','tsv'].includes(format.value)
    const tabular = !tableHost.hidden
    textButton.setAttribute('aria-pressed',String(!tabular))
    tableButton.setAttribute('aria-pressed',String(tabular))
    host.hidden = footer.hidden = sourceTools.hidden = tabular
  }
  function focusContent() { if (grid) grid.focus(); else view.focus() }
  function releaseTable() {
    if (grid) {
      grid.finishCell()
      lastTableView = {format:gridFormat, revision:docRevision, head:tableState.selection.main.head, state:grid.snapshot()}
      grid.destroy(); grid = null
    }
  }
  function showText() {
    closeSeparators()
    releaseTable()
    tableHost.hidden = true
    syncViewButtons()
    if (tableState) {
      view = new EditorView({state:tableState,parent:host,scrollTo:textScroll})
      tableState = null; textScroll = undefined
    } else view.requestMeasure()
  }
  function findInText() { showText(); openSearchPanel(view) }
  function openReplacement() {
    findInText()
    const field=host.querySelector('.cm-search input[name="replace"]')
    field?.focus({preventScroll:true})
    field?.select()
  }
  function applyTableTransaction(transaction) {
    const change=dataDetailsChange(transaction)
    if (change) details.replay(change)
    reflectTitle(tableState,transaction.state)
    tableState = transaction.state
    if (transaction.docChanged) { textScroll = undefined; docRevision++; scheduleFlush() }
    status(tableState)
  }
  function applyHistory(command,focus=true) {
    if (grid) {
      const previous=tableState.doc
      if (command({state:tableState,dispatch:applyTableTransaction}) && previous!==tableState.doc) {
        flush()
        grid.refresh(source)
      }
    } else command(view)
    if (focus) focusContent()
  }
  function clearHistory() {
    commitTitle()
    const reconfigure = extension => {
      const effects=historySlot.reconfigure(extension)
      if (tableState) tableState=tableState.update({effects}).state
      else view.dispatch({effects})
    }
    reconfigure([]); reconfigure(history())
    status(tableState ?? view.state)
  }
  function requestTable() {
    if (format.value !== 'text') {showTable(); return}
    if (!separators.hidden) {closeSeparators(); return}
    const doc = view.state.doc
    const inferred = detectDelimitedFormat(doc.sliceString(0, Math.min(doc.length, delimiterSampleLimit+1)))
    if (inferred) {openAsTable(inferred); return}
    separators.hidden = false
    tableButton.setAttribute('aria-expanded','true')
    tableButton.setAttribute('aria-controls',separators.id)
    separators.querySelector('button').focus()
  }
  function openAsTable(value) {
    format.value = value
    setLanguage()
    showTable()
  }
  function showTable() {
    if (grid) { grid.focus(); return }
    if (format.value !== 'csv' && format.value !== 'tsv') return
    running?.abort(); showMenu(false); flush()
    clearTimeout(flashTimer)
    if (view.state.field(highlights).size) view.dispatch({effects:flash.of(Decoration.none)})
    // A display:none editor has no measurable viewport. A full replacement
    // there can lay out every line. Keep the document and undo history only.
    textScroll = view.scrollSnapshot()
    tableState = view.state; view.destroy(); view = null
    tableHost.hidden = false
    syncViewButtons()
    mountTable()
  }
  function mountTable() {
    gridFormat = format.value
    let restore = lastTableView?.format === gridFormat ? lastTableView.state : null
    const head=tableState.selection.main.head
    const followText = restore ? lastTableView.revision!==docRevision || lastTableView.head!==head : head>0
    if (restore && lastTableView.revision !== docRevision) {
      // The source may have new columns. Ask for the keys again while keeping
      // the user's choice of how to identify duplicate rows.
      const {scrollTop,scrollLeft,comparisonScope} = restore
      restore = {scrollTop,scrollLeft,comparisonScope}
    }
    if (followText) restore={...restore,cursor:sourceOffset(tableState,source,head)}
    grid = mountDelimitedGrid(tableHost,{
      source, format:gridFormat, header:hasHeader, restore,
      onHeaderChange(enabled) {
        hasHeader = enabled
        onChange?.({dataHasHeader:enabled})
      },
      onCellChange({from,to,insert}) {
        const start=editorOffset(tableState,source,from), end=editorOffset(tableState,source,to)
        const inserted=textDocument(insert)
        applyTableTransaction(tableState.update({changes:{from:start,to:end,insert:inserted},
          effects:insertedEndings(tableState,start,end,insert,inserted),
          annotations:[Transaction.userEvent.of('input.cell'),isolateHistory.of('full')]}))
        source=source.slice(0,from)+insert+source.slice(to)
        sourceDoc=tableState.doc
        return source
      },
      async onChange(text,signal) {
        const current = grid, original = tableState.doc
        const inserted = await buildDataDocument(text,signal)
        if (signal.aborted || finished || grid !== current || tableState?.doc !== original)
          throw new DOMException('Cancelled','AbortError')
        applyTableTransaction(tableState.update({changes:{from:0,to:original.length,insert:inserted},
          effects:tableTransformEndings(tableState,text),
          selection:{anchor:0}, annotations:[Transaction.userEvent.of('input.transform'),isolateHistory.of('full')]}))
        source = text; sourceDoc = tableState.doc
      },
      onSourceRange(start,end) {
        showText()
        const from = editorOffset(view.state,source,start), to = editorOffset(view.state,source,end)
        view.dispatch({selection:{anchor:from,head:to},effects:EditorView.scrollIntoView(from,{y:'center'})})
        view.focus()
      }
    })
    grid.focus()
  }

  function taskStarted(text) {
    running?.abort()
    running = new AbortController()
    cancel.hidden = false; menuButton.disabled = true; insertFile.disabled = true; message.textContent = text
    return running
  }
  function taskEnded(task,label) {
    if (running !== task) return
    running = null; cancel.hidden = true; menuButton.disabled = false; insertFile.disabled = false; message.textContent = label
  }
  async function runOperation(id) {
    showMenu(false); view.focus()
    const {doc,selection} = view.state, {from,to} = lineSpan(view.state)
    const task = taskStarted(tr('Обработка строк…','Processing lines…'))
    try {
      const wholeDocument = from === 0 && to === doc.length
      const input = wholeDocument && sourceDoc === doc ? source : sourceSlice(view.state,from,to)
      const output = await transformDataLines(input,id,{language:getLanguage(),signal:task.signal})
      if (task.signal.aborted) throw new DOMException('Cancelled','AbortError')
      if (output === input) { taskEnded(task,tr('Без изменений','Already up to date')); return }
      const inserted = await buildDataDocument(output,task.signal), end = from+inserted.length
      if (finished || task.signal.aborted || view?.state.doc !== doc) throw new DOMException('Cancelled','AbortError')
      const caret = Math.min(selection.main.head,end)
      view.dispatch({changes:{from,to,insert:inserted}, effects:insertedEndings(view.state,from,to,output,inserted),
        selection:selection.main.empty ? {anchor:caret} : {anchor:from,head:end},
        annotations:[Transaction.userEvent.of('input.transform'),isolateHistory.of('full')]})
      if (wholeDocument) {source = output; sourceDoc = view.state.doc}
      taskEnded(task,tr('Готово','Done'))
    } catch (error) {
      taskEnded(task,error.name === 'AbortError' ? tr('Операция отменена','Operation cancelled') : tr('Ошибка обработки строк','Line operation failed'))
    }
  }
  fileInput.onchange = async () => {
    const file = fileInput.files?.[0]; fileInput.value = ''
    if (!file || !view) return
    const {doc,selection} = view.state, {from,to} = selection.main
    const task = taskStarted(tr('Чтение файла…','Reading file…'))
    try {
      const content = await readTextFile(file,task.signal)
      const imported = await buildDataDocument(content,task.signal)
      if (finished || task.signal.aborted || view?.state.doc !== doc) throw new DOMException('Cancelled','AbortError')
      if (!doc.length) {
        const inferred = dataFileLanguage(file.name)
        if (inferred && format.value !== inferred) {format.value = inferred; setLanguage()}
        if (!title.value) {title.value = file.name; setTitle(); commitTitle()}
      }
      view.dispatch({changes:{from,to,insert:imported},selection:{anchor:from},effects:insertedEndings(view.state,from,to,content,imported),
        annotations:[Transaction.userEvent.of('input.import'),isolateHistory.of('full')]})
      if (from === 0 && to === doc.length) {source = content; sourceDoc = view.state.doc}
      taskEnded(task,'')
      view.focus()
    } catch (error) {
      const label = error.name === 'AbortError' ? tr('Вставка отменена','Insertion cancelled') :
        error.message === 'encoding' ? tr('Сохраните файл в UTF-8 или UTF-16 с BOM','Use a UTF-8 file or UTF-16 with BOM') :
        tr('Не удалось прочитать файл','Could not read file')
      taskEnded(task,label)
    }
  }
  function receiveDrop({text},x,y,commit) {
    if (finished || running || !text || !view || !view.scrollDOM.contains(document.elementFromPoint(x,y))) return
    const pos=view.posAtCoords({x,y},false)
    if (pos==null) return
    if (!commit) {
      const rect=view.coordsAtPos(pos)
      if (rect) return {left:rect.left,top:rect.top,height:rect.bottom-rect.top}
      return
    }
    const insert=view.state.toText(text)
    view.dispatch({changes:{from:pos,insert},selection:{anchor:pos+insert.length},
      effects:insertedEndings(view.state,pos,pos,text,insert),
      annotations:[Transaction.userEvent.of('input.drop'),isolateHistory.of('full')]})
    view.focus()
    return true
  }
  function focus() {if (!title.value) title.focus(); else focusContent()}
  function captureView() {
    // The CodeMirror snapshot contains a position and pixel offsets, not the
    // document. Keeping EditorState here would retain the entire file.
    const {anchor,head}=(tableState ?? view.state).selection.main
    return {kind:'data',title:fieldView(title),anchor,head,
      scroll:view?.scrollSnapshot() ?? textScroll,
      table:grid && {format:gridFormat,header:hasHeader,position:grid.captureView()}}
  }
  function restoreView(saved) {
    if (finished || saved?.kind!=='data' || !view) return
    const {anchor,head,scroll,table}=saved
    if (anchor<=view.state.doc.length && head<=view.state.doc.length) {
      view.dispatch({selection:{anchor,head},effects:scroll,annotations:Transaction.addToHistory.of(false)})
    }
    if (table && table.format===format.value && table.header===hasHeader) {
      lastTableView={format:table.format,revision:docRevision,head:view.state.selection.main.head,state:table.position}
      showTable()
      // showTable takes its own snapshot before the new editor can lay out.
      // Retain the original for a subsequent switch back to text.
      textScroll=scroll
    }
    restoreFieldView(title,saved.title)
  }
  function commitDraft() {
    grid?.finishCell()
    commitTitle()
    flush()
  }
  window.addEventListener('pagehide',commitDraft,true)
  function close(reason) {
    if (finished) return Promise.resolve(true)
    if (closePending) return closePending
    closePending = (async () => {
      running?.abort(); grid?.cancelOperation(); commitDraft()
      const saved=captureView()
      const remember = historySession && (() =>
        historySession.save(captureDataHistory(tableState ?? view.state,source)))
      if (!await finishNoteSession(root,beforeClose,remember,reason)) return false
      await terminal.reset()
      releaseTable()
      finished = true; clearTimeout(flashTimer)
      window.removeEventListener('videron:themechange',applyTheme)
      window.removeEventListener('pagehide',commitDraft,true)
      titleReveal.clear(); tagNav.destroy(); view?.destroy(); tableState = null; root.remove()
      previousFocus?.focus?.({preventScroll:true}); onClose?.(reason,saved)
      return true
    })().finally(() => {closePending = null})
    return closePending
  }
  async function navigateTo(id) { if (await close()) onOpenNote?.(id) }
  async function goBack() { if (await close('back')) onReturn?.() }
  root.addEventListener('keydown',event => {
    if (event.defaultPrevented || event.isComposing || event.keyCode===229 || root.inert ||
        event.target.closest('dialog,[popover]')) return
    if (format.value === 'python' && !event.shiftKey && primaryCommand(event) && event.key === 'Enter' &&
        event.target.closest('.cm-content')) {
      event.preventDefault(); event.stopPropagation()
      if (!event.repeat) void terminal.start()
      return
    }
    const direction=historyDirection(event)
    if (direction && event.target.closest('.cm-content')) {
      event.preventDefault(); event.stopPropagation()
      applyHistory(direction==='redo' ? redo : undo,false)
      return
    }
    if (event.shiftKey) return
    const replace=primaryCommand(event) && event.code==='KeyH' ||
      isMacPlatform() && event.metaKey && event.altKey && !event.ctrlKey && event.code==='KeyF'
    if (replace) {
      event.preventDefault(); event.stopPropagation()
      if (!event.repeat) openReplacement()
    }
  },true)
  root.addEventListener('keydown',event => {
    if (event.defaultPrevented || event.isComposing || event.keyCode === 229) return
    if (primaryCommand(event)) {
      const direction=historyDirection(event)
      if (direction && !event.target.closest('input:not([type=checkbox]),textarea,[contenteditable=true]')) {
        event.preventDefault(); applyHistory(direction==='redo' ? redo : undo); return
      }
      if (!event.shiftKey && !event.target.closest('.cm-panel')) {
        if (event.code === 'KeyF') {event.preventDefault(); findInText(); return}
        if (event.code === 'KeyG') {event.preventDefault(); showText(); gotoLine(view); return}
      }
    }
    if (event.key === 'Escape' && !event.altKey && !event.shiftKey && !event.metaKey && !event.ctrlKey && !event.target.closest('.cm-panel')) {
      event.preventDefault(); event.stopPropagation()
      if (event.repeat) return
      if (!cancelTextOperation() && !grid?.cancelOperation()) goBack()
      return
    }
    keepTabInEditor(event,root)
  })
  function revealSearchMatch(target) {
    if (target?.kind !== 'data') {titleReveal.reveal(target); return}
    showText()
    details.uncoverNote(); flush()
    const from = editorOffset(view.state,source,target.start), to = Math.max(from,editorOffset(view.state,source,target.end))
    const marks = from < to ? Decoration.set([Decoration.mark({class:'vd-data-search-hit'}).range(from,to)]) : Decoration.none
    view.dispatch({selection:{anchor:from},effects:[flash.of(marks),EditorView.scrollIntoView(from,{y:'center'})]})
    view.focus()
    clearTimeout(flashTimer); flashTimer = setTimeout(() => view.dispatch({effects:flash.of(Decoration.none)}),2200)
  }
  focus()
  return {element:root,focus,close,captureView,restoreView,receiveDrop,prepareClose:close,flush,commitDraft,clearHistory,revealSearchMatch,refreshDetails:details.refresh,refreshAgentTasks:tasks.refresh}
}
