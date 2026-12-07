import { tr } from './i18n.js';
import { areaDisplayName, areaTreeRows, descendantAreaIds } from './areas.js';
import { markdownExportCounts, buildMarkdownExport } from './note-export-markdown.js';
import { checkLabel, noteTransferChoice, spaceDialog } from './workspace-ui.js';

let dismissCurrent = null;

export function dismissWorkspaceNoteExport() {
  dismissCurrent?.();
}

function exportError(error, fallback) {
  switch (String(error?.message || error).split('|')[0]) {
    case 'VD_EXPORT_EMPTY': return tr('В пространстве нет заметок для экспорта.', 'This workspace has no notes to export.');
    case 'VD_EXPORT_LIMIT': return tr('Экспорт превышает допустимый размер.', 'This export exceeds the size limit.');
    case 'VD_EXPORT_FORMAT': return tr('Не удалось подготовить файлы для экспорта.', 'Could not prepare files for export.');
    case 'VD_EXPORT_EXISTS': return tr('Архив с таким именем уже есть. Выберите другое имя.', 'An archive with this name already exists. Choose a different name.');
    case 'VD_EXPORT_WRITE': return tr('Не удалось записать экспорт. Проверьте доступ к папке и свободное место.', 'Could not write the export. Check folder access and available space.');
    case 'VD_EXPORT_CANCELLED': return tr('Экспорт прерван.', 'The export was interrupted.');
    default: return fallback(error);
  }
}

function exportSelection(space, id, name) {
  if (!id) return {space, name};
  const root = space.areas.find(area => area.id === id);
  if (!root) return null;
  const ids = descendantAreaIds(space.areas,id);
  return {
    name:areaDisplayName(root),
    space:{
      areas:space.areas.filter(area => area.id !== id && ids.has(area.id)),
      notes:space.notes.filter(note => ids.has(note.areaId))
    }
  };
}

export function openWorkspaceNoteExport({dialog, native, workspace, folder, name, initialArea, encrypted, isCurrent, onError, onExported}) {
  dismissWorkspaceNoteExport();
  const shell = title => dialog(title, true, () => { dismissCurrent = null; });
  const {box, close, error, run} = spaceDialog(shell, tr('Экспорт заметок', 'Export notes'), err => exportError(err, onError));
  dismissCurrent = close;

  const label = document.createElement('label');
  label.className = 'field note-export-scope';
  label.append(tr('Что экспортировать','What to export'));
  const scope = document.createElement('select');
  const wholeSpace = tr('Всё пространство «{name}»','Entire workspace “{name}”',{name});
  scope.add(new Option(wholeSpace,''));
  for (const {area,pathLabel} of areaTreeRows(workspace().areas)) scope.add(new Option(pathLabel,area.id));
  if (initialArea && [...scope.options].some(option=>option.value===initialArea)) scope.value=initialArea;
  label.append(scope);
  if (scope.options.length > 1) box.append(label);
  const summary = document.createElement('p');
  summary.className = 'note-export-summary';
  summary.setAttribute('role','status');
  const consent = checkLabel(tr('Сохранить копию без пароля', 'Save an unencrypted copy'));
  const actions = document.createElement('div');
  actions.className = 'note-transfer-choices';
  const folderButton = action('folder', 'folder', tr('Папка для Obsidian…', 'Folder for Obsidian…'),
    tr('Создаст папку Markdown с вложенными папками и картинками. Откройте её как хранилище в Obsidian.',
      'Create a Markdown folder with subfolders and images. Open it as a vault in Obsidian.'));
  const zipButton = action('zip', 'export', tr('Сохранить ZIP…', 'Save ZIP…'),
    tr('Те же файлы в одном архиве. Распакуйте его перед открытием в Obsidian.',
      'Save the same files in one archive. Unzip it before opening in Obsidian.'));
  actions.append(folderButton, zipButton);
  box.append(summary);
  if (encrypted) box.append(consent.row);
  box.append(actions, error);
  scope.onchange = () => { consent.input.checked=false; error.textContent=''; update(); };
  consent.input.onchange = update;
  update();
  (label.isConnected ? scope : encrypted && !consent.row.hidden ? consent.input : !folderButton.disabled ? folderButton : box.querySelector('button'))?.focus();

  function update() {
    const selection = exportSelection(workspace(),scope.value,name);
    const counts = selection && markdownExportCounts(selection.space);
    const lines = [];
    if (!label.isConnected) lines.push(wholeSpace);
    lines.push(counts?.notes ? tr('Заметок для экспорта: {count}', 'Notes to export: {count}', {count:counts.notes}) :
      tr('Здесь нет заметок, доступных для экспорта.','There are no exportable notes here.'));
    if (counts?.skippedProtected) lines.push(tr('Пропущено заметок под паролем · {count}', 'Password-protected notes skipped · {count}', {count:counts.skippedProtected}));
    if (counts?.redactedCredentials) lines.push(tr('Исключены блоки с логинами и паролями: {count}', 'Login and password blocks excluded: {count}', {count:counts.redactedCredentials}));
    summary.textContent = lines.join('\n');
    consent.row.hidden = !counts?.notes;
    folderButton.disabled = zipButton.disabled = !counts?.notes || (encrypted && !consent.input.checked);
  }

  function action(kind, symbol, label, description) {
    return noteTransferChoice({label,description,symbol,run:() => run(async report => {
      await new Promise(resolve => requestAnimationFrame(() => setTimeout(resolve, 0)));
      if (!box.isConnected || !isCurrent() || (encrypted && !consent.input.checked)) return;
      const selection = exportSelection(workspace(),scope.value,name);
      if (!selection) throw new Error('VD_CHANGED');
      const {directories, files, summary: result} = buildMarkdownExport(selection.space);
      if (!box.isConnected || !isCurrent()) return;
      if (!result.notes) throw new Error('VD_EXPORT_EMPTY');
      report(tr('Сохраняем экспорт…', 'Saving the export…'));
      const title = kind === 'folder' ? tr('Где создать папку с заметками?', 'Where should the notes folder be created?')
        : tr('Сохранить ZIP-архив', 'Save the ZIP archive');
      const saved = await native.WriteNoteExport(kind, title, folder, consent.input.checked, {name:selection.name, directories, files});
      if (!saved || !box.isConnected || !isCurrent()) return;
      close();
      onExported(saved.folder, result,kind);
    }, tr('Подготавливаем заметки…', 'Preparing notes…'))});
  }
}
