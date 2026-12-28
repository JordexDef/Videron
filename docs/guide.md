# Videron Rust desktop guide

[Документация на русском](guide.ru.md) · [Code guide](desktop-code.md) · [Latest measurements (RU)](performance-10.66.ru.md) · [Linux and Windows checks (RU)](audit/verification-10.66.ru.md) · [Offline behaviour inventory](../review.html) · [Porting notes](port.ru.md) · [Remaining work (RU)](remaining.ru.md) · [Migration plan](plan.ru.md)

<details>
<summary>Earlier reviews and benchmarks</summary>

- [Windows performance vs Go (RU)](performance-10.7.ru.md)
- [Mixed maps and folder transfers (RU)](performance-10.8.ru.md)
- [Performance review 10.9–10.10 (RU)](performance-10.10.ru.md)
- [Navigation and performance 10.11–10.12 (RU)](performance-10.12.ru.md)
- [Tasks and saving 10.13–10.14 (RU)](performance-10.14.ru.md)
- [Working copy performance 10.15–10.16 (RU)](performance-10.16.ru.md)
- [Note creation and performance 10.17–10.18 (RU)](performance-10.18.ru.md)
- [Search, grids and performance 10.19–10.20 (RU)](performance-10.20.ru.md)
- [Earlier frame measurements](frames.ru.md)
- [Performance review 10.29–10.30 (RU)](performance-10.30.ru.md)
- [Selection and sheet transfers 10.31–10.32 (RU)](performance-10.32.ru.md)
- [Sync and performance 10.33–10.34 (RU)](performance-10.34.ru.md)
- [Cell transfers and background search 10.35–10.36 (RU)](performance-10.36.ru.md)
- [Window lifecycle and rendering 10.37–10.38 (RU)](performance-10.38.ru.md)
- [Folder controls and performance 10.39–10.40 (RU)](performance-10.40.ru.md)
- [Move and search on the map 10.41–10.42 (RU)](performance-10.42.ru.md)
- [Credential controls and privacy 10.43–10.44 (RU)](credentials-workflow.ru.md)
- [Grid settings and formulas 10.45–10.46 (RU)](grid-and-formulas.ru.md)
- [Reviewing conflicts 10.47–10.48 (RU)](conflict-review.ru.md)
- [Workspace and editor 10.49–10.50 (RU)](access-and-editing.ru.md)
- [Drawing and canvas 10.51–10.52 (RU)](drawing-review.ru.md)
- [Recovery and editing 10.53–10.54 (RU)](recovery-and-editing.ru.md)

</details>

**[Download for Windows x64](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.1/Videron-0.1.0-preview.1-windows-amd64.zip).** Extract the entire archive. [Windows instructions](windows-arm64.md) · [Linux instructions](linux-arm64.md) · [Desktop tests (RU)](platform-checks.ru.md). Windows ARM64 was checked at the file level only and does not support dictation. Linux ARM64 was tested under QEMU. macOS verification still requires a Mac.

**Find and replace.** Select text or objects, press Ctrl+H and choose *In selection*. Use **AB** to preserve case. Up and Down recall previous entries in the current panel. Formulas and locked objects stay read-only. [Examples and screenshots (RU)](editor-find.ru.md).

The Unix packaging script builds whisper.cpp 1.9.2 with CMake and a C++ compiler. Set `VD_WHISPER_ARCHIVE` to a local source tarball to skip the HTTPS download. Both paths verify the pinned archive checksum before building.

Native Rust desktop client in progress using GPUI 0.3.0. Open `Videron-Map.exe` on Windows. The main window follows the original Videron desktop layout. [Dark map](media/map-dark.png) · [Light map](media/map-light.png).

**Closing a window.** You can close the window immediately after typing or while Ctrl+S is still saving. Videron waits for the latest edits to be written. If saving fails, select Retry after resolving the problem or Cancel to keep editing. Don’t save closes the window and discards unsaved edits.

**Open tasks.** Press Ctrl+Shift+K, pick a source, then press Ctrl+Enter to highlight the notes and folders with open tasks. Other notes stay available. Esc restores the task list where you left it. Task list · Map

**Navigation.** Hover over a note in the tree to locate it on the map, or hover over its map icon to highlight the row. Use Alt+Down or the header ellipsis to jump to any parent folder. Press Ctrl+Shift+E, then Tab, to resize the sidebar with the arrow keys.

**Pick up where you left off.** Each workspace remembers its last folder, sidebar width and visibility on this device. A docked folder has one switch for Map, Tiles and List. Floating folders reopen as windows. If the folder was deleted, Videron opens the root map. [What gets restored](navigation.ru.md)

**Pinned notes.** From the map, use Ctrl+3 for all notes or Ctrl+4 for pinned notes across the workspace. Check rows from different folders and press P to pin or unpin them together. A grid icon marks notes held by a grid. Choose **Remove from grid** in the row menu to release them. Ctrl+Z reverses the batch. List · Row menu

**Focus mode.** Press F8 in an editor or click the four corners in the tab strip. Move the pointer to the top edge to reveal the tools. Press F6 to reach the tabs with the keyboard. F8 or Esc restores the regular view. Light · Dark · Floating controls

**Create in place.** Right-click a blank spot on the map or click **+** beside a folder in the tree. Click **+** on an empty grid cell to choose a text note, canvas, data note, Python script or quick note. Double-click to start writing straight away. Drag the dot to move the grid. If search finds no matches, choose a note type. With a grid filter, check the first free cell or pick a different **+** before pressing Enter. Alt+arrow keys move between free cells.

**Move an open note.** Under **Folder and links**, select **Move…**. Pick a folder or a free grid cell, then select **Move**. The tab stays open. Ctrl+Z undoes typing and moves in reverse order. A grouped note moves with its frame to another folder. [Guide in Russian](editor-location.ru.md).

**Map gestures.** On the main map or inside a folder, slide two fingers on the trackpad to pan in any direction. Pinch to zoom around the pointer. You can also hold ⌘ on Mac or Ctrl on Windows and Linux while scrolling on the trackpad. A mouse wheel zooms by default. Hold Shift to pan horizontally.

**Quick Look.** Hover over a note or select one on the map and tap Space. Browse with the arrow keys, press Enter to open or Esc to close. Hold Space to pan. When a search has no matches, check the destination and press Enter to create a note. Preview · Create from search

**Keyboard navigation.** Press `F1` for context-sensitive help. Type an action or a shortcut in English or Russian. Use `Ctrl+Shift+E` for the tree, `F6` for tabs and `F10` for the Create menu on the map. Light · Dark · [Keyboard guide in Russian](keyboard.ru.md)

**Settings.** Press `Ctrl+,` on the map or in a note. Choose your theme under General. Use `Ctrl+Tab` to change sections and `Esc` to go back. Your theme applies to all workspaces on this computer. [Settings guide in Russian](settings.ru.md)

**Track subtasks.** Open the idea to see its task panel. Select a task to inspect its result, change its status or go back to the idea. On the map, a pulsing blue ring marks work in an active session and a green check marks completion. The idea ring shows the share of completed effort, excluding cancelled tasks. [Guide in Russian](idea-tasks.ru.md).

**Run an ACP agent.** Select a note and choose **AI agent → Run agent…**. Pick a trusted, installed adapter or enter a custom executable. Start with read-only access. The adapter runs with your OS permissions and may send content to its provider. Videron can grant one-time requests, stop the process and revoke access on lock. Launch panel · Permission prompt · [Guide in Russian](acp.ru.md).

**MCP access.** Open **Settings → AI agents**, add an agent and paste the copied JSON into your MCP client settings. Keep the key out of chat. Choose a note and select **AI agent → Share note**. Read-only access covers this note and its direct subtasks. To let the agent create linked notes and update their status, weight and result, choose **Manage tasks → Allow task changes**. The original text stays intact. Notes with individual passwords or credential blocks are excluded. Use the MCP indicator to change or revoke access. Locking, switching workspaces or quitting ends the grant. [Setup and access rules in Russian](mcp.ru.md).

**Window placement.** Close Videron on the display where you want it to reopen. Windows restores the main window's position, size and maximized state. If that display is disconnected, Videron uses the primary display. The setting stays on this device. Light · Dark

**Appearance.** Open **Settings → General** to follow the system theme, select a fixed theme, scale the interface from 80% to 150%, or reduce motion. Click the percentage to reset it to 100%. Small windows temporarily limit the displayed scale. Map zoom stays independent.

**Interface fonts.** Videron loads [Inter 4.1](https://github.com/rsms/inter/releases/tag/v4.1) locally. Keep the licences for [Inter](../assets/inter/LICENSE.txt) and [Excalifont](../assets/excalifont/LICENSE.txt) with the app when distributing a build.

**Interface language.** Press **Ctrl+,** to open settings. English in light mode · English in dark mode. Choose **Настройки → Общие → Язык интерфейса** to switch between Russian, English and installed JSON translations. Import the [partial French example](examples/language-fr.json), review it, then select **Включить язык**. To create a pack, save the [English template](../assets/language-template.json) from Languages, change its ID, locale and name, and translate the values. Keep the keys and named placeholders intact. Missing translations fall back to English. Only the language tag is stored separately from your personal library. [Russian guide](languages.ru.md)

**Extensions.** Open Настройки → Расширения to view tag frequencies, install a JSON manifest or disable and remove a view. Select an ordinary note on the map for note commands. Review the requested access each time. Individually protected notes and notes containing credential blocks stay outside the API. HTML views run in a separate process through WebView2 on Windows or [WebKit](extensions-webkit.ru.md) on Linux and macOS. Keep `WebView2Loader.dll` next to the Windows GNU build. The host starts only after approval. Try [Daily note](examples/daily-note.json) or [Meeting follow-up](examples/meeting-follow-up.json). [Guide in Russian](extensions.ru.md)

The first run creates an empty personal library in `%LOCALAPPDATA%\Videron-Rust`. Click the plus by the workspace name to add a project or choose an empty folder for a standalone workspace with optional encryption. Use the workspace menu to open an existing file, try the optional demo or manage projects. Removing an external file from the list leaves the file and history in place. Deleting a built-in workspace removes its notes after confirmation. The next launch opens the last active workspace. A missing drive falls back to the personal library.

**Move a working copy.** Open a folder workspace and choose Spaces on this computer… → Move…. Choose an empty directory outside the old folder. This works offline and keeps local edits, revision history, encryption and the server binding. The old folder stays on disk as a detached copy. **Show in folder** reveals the active file. [Details in Russian](server.ru.md#перенести-рабочую-копию-без-сети)

**Manage a working copy.** Open a folder workspace and select **Spaces on this computer… → Working copy…**. **Turn off sync** keeps your local files. Delete copy from disk permanently removes the open file and its history. A third-party cloud drive may propagate deletions to other devices. The × in the list only hides the file. To reconnect this folder, select the original project in Videron Sync settings. Only **Delete from server for everyone** removes the server project.

**Videron Sync.** Choose **Connect to server…** in the workspace menu. Enter a domain or IP and the server password, or use a pairing code. The connection panel shows the verified server, TLS details and project list. Startup login is optional and uses the device credential store. Choose a project to open a local working copy. An empty project requires explicit confirmation before publishing. Only the active working copy syncs. It listens for server changes, checks for missed updates after reconnecting and falls back to polling when notifications are unavailable. Choose **New project** to start fresh or publish your current workspace. Project settings let you rename a project, choose a working folder, disconnect just this PC or delete the server project for everyone. Local files survive either action. See the [connection guide (RU)](server.ru.md).

**Sync status.** Click the status at the bottom of the sidebar to see connection settings. **Synced** means the server has confirmed the current saved version. Other devices receive it when they sync. **Not connected** means you can keep working locally. Click the status to check the server address or sign in. **Sync paused** means sync is off for this copy.

**Working copies.** Choose a working folder when several copies match the same project. You can reopen this list in project settings. Signing in at startup and connecting a specific copy are separate preferences. Disable **Connect when opening this copy** to keep it offline on the next visit. Connect starts sync until you leave the workspace and retries if the network drops.

Under **Videron Sync → Devices**, identify each computer by its public ID and last request time. Revoking a grant blocks future requests across all projects on that server. Offline edits and downloaded files stay on the device. Anyone who knows the server password can sign in again. Older shared codes have a separate confirmation.

**Protect an existing workspace.** Open **Settings → Protection → Encrypt space…**. Check the project and managed backup count, then enter the new workspace password twice. The desktop client converts the workspace and its revision history. Videron Sync encrypts registered backups with a public key. The server project name stays visible. On a second device, select **Enter password…** and use the same password to include offline edits. External copies and disconnected devices keep their previous protection until handled separately. [Two-client test](../tests/server_protection.rs) · [Recovery guide in Russian](server.ru.md#защита-пространства)

**Server backups.** In a connected workspace, open Настройки → Синхронизация → Резервные копии or Videron Sync → Резервные копии…. Create a snapshot or set the number of manual and automatic copies to keep (1–30, default 3). The app asks before replacing older copies. Maintenance archives are separate. Восстановить отдельно opens the selected snapshot in a new local workspace with its own history and no server link. Encrypted snapshots retain the workspace password. [Two-client test](../tests/server_backups.rs) · [Guide in Russian](server.ru.md#серверные-резервные-копии)

Building the desktop client with the server feature requires Go 1.26.11 and a C compiler for cgo. The [OPAQUE adapter](../tools/opaque/main.go) links statically to match the existing Go server's password registration settings. The [backup adapter](../tools/opaque/backup.go) also uses Go’s standard HPKE implementation to derive a compatible public key and open legacy backup keys. Users do not need a separate Go installation.

**Shared folders.** Create a workspace in a folder managed by your sync provider. Wait for the entire folder, including the hidden `.videron-sync` directory, to arrive before opening it on the second device. For an older workspace without history, enable **Settings → Sync → Shared folder → Enable sync** on one device first. Videron merges edits to different notes automatically. Click **Choose a version** to resolve a conflict or defer the choice. **Folder checked** means the locally available versions have been checked. Your provider handles delivery to the other device. See the [setup guide (RU)](shared-folder.ru.md).

Choose **Создать → Данные** on the map to open the data editor. Insert a UTF-8 file or a UTF-16 file with a byte order mark. Choose from 11 text and code formats. Use **Ctrl+G** for line and column, **Ctrl+H** for replacements or Строки to sort, remove duplicate or blank lines and trim whitespace. Select text first to limit changes to the lines it touches. **Ctrl+Z** undoes a batch in one step. For CSV and TSV, switch to Таблица. Double-click to edit a cell. For a multiline field the editor selects the quoted source, including its original line breaks. Click a heading to sort, or tick one or more columns for duplicate detection. The first matching record in the current order stays. Text and table views share undo history.

Use **Создать → Python-скрипт** or pick Python as the data format. Press **Ctrl+Enter** to run the current text in the embedded terminal. Send input with Enter and use **Остановить** to stop the script and its child processes. The interpreter is Python 3 from PATH. It runs locally in your home directory with your account permissions. Only run code you trust. Opening a note or importing a file never starts a script.

The Go profile is never imported automatically. Open a copy to experiment because autosave updates the selected file. Ctrl+N opens a new ordinary note in the current folder. Editing an existing note uses the same native editor. Ctrl+K opens workspace search on the map or attaches a link to text inside a note. Ctrl+Shift+F opens workspace search from the editor. The client supports Videron Sync and shared folders. The interface is available in English and Russian. Examples below also cover test scenes exercised by `--smoke`.

### Import Obsidian notes and files

Choose **Создать → Импорт…** on the map or **Импорт заметок…** in the workspace menu. Select a vault folder, a ZIP archive (including a Notion Markdown & CSV export) or individual documents. The preview shows what will be added, skipped or left unresolved. Confirm to open the imported folder. Ctrl+Z on the map can immediately undo the whole import.

Wiki links and relative Markdown links become map connections. Local images and referenced PDFs travel with the notes. For scripts, text and arbitrary attachments, open a folder and use **+ Файлы**. The client never executes imported scripts. See [formats and size limits (RU)](import.ru.md).

### Export to Obsidian

In the workspace menu, choose **Экспорт в Markdown и ZIP…**. Review the selection and choose a folder with its descendants or the entire workspace. Open the exported folder as an Obsidian vault, or unpack the ZIP first. Keep `_attachments` with the notes so relative links still work. Both outputs are unencrypted. Individually locked notes and credential blocks are excluded. [Formats and limitations (RU)](export.ru.md).

### Copy a note for AI

Select one note on the map or open it in the editor, then choose **Для ИИ** or **Копировать для ИИ**. Paste into your preferred app. Videron prepares Markdown and diagram JSON locally, including spreadsheet formulas and their evaluated values. On Windows, Linux/X11 and macOS, apps that accept HTML can also receive embedded images and drawing previews. Structured credential blocks are omitted, including those inside text frames. Check free text, code, cells and images for secrets before sharing. Protected notes and encrypted workspaces require confirmation because the clipboard copy is unencrypted.

### Search across the workspace

Use **Ctrl+K** on the map or **Ctrl+Shift+F** in an editor. The empty field shows recently modified notes. Type a title, phrase, code fragment or #tag to search the current workspace, including nested folders, quick entries, canvas text and populated cells. Arrow keys select a note, Enter opens it and Esc returns to your previous view. Individually protected notes and credential blocks stay outside the results. Light theme · Dark theme.

Open **Фильтры** (Filters) to search titles, contents or tags, restrict the note type or pick a folder or grid. Folders include their descendants. Pinned notes include occupied grid seats. Combine these with case matching or Rust regular expressions. **Сбросить** (Reset) keeps your query. If the pattern is invalid, **Искать буквально** (Search literally) runs the same query as ordinary text. Filters in light mode · Dark mode.

Press **Enter** for the first match or open Совпадения (Matches) and use **Alt+←/→** to choose a different occurrence. Open it to see the highlighted passage, cell or CSV line. Data matches open in the native editor at the selected occurrence. Quick note matches show the entry date when available and open the matching entry. **К результатам** (Back to results) or **Ctrl+Shift+F** restores the query, filters and position. Locking or switching workspaces clears this history.

Choose **Показать** (Show) next to one result or press **Ctrl+Enter** to highlight all matching notes. Rings mark notes and folders with matches. Other notes stay visible. Use the arrows in the header to move between notes, the count for the overview and **Enter** to open the focused match. **Esc** on the map restores the previous view and zoom.

### Quick notes on the map

Open the arrow next to **Создать** (Create) and pick **Быстрая заметка** (Quick note). Type immediately in the capture window. Enter adds a line. **Ctrl+Enter**, **Ctrl+S** or **Сохранить** (Save) puts the new entry first. For the next entry, hover over the lightning icon or select it and click **+ Запись**.

**Esc** or a click outside parks the text in Черновики (Drafts). Resume it from the map, the list or the **Дописать** (Continue) button on that note. Drafts are held in memory only. Locking, quitting, deleting the note or leaving an encrypted workspace clears the corresponding drafts. The trash button discards the current draft. [Details in Russian](quick-capture.ru.md).

Open the quick note editor to resume a draft, format text or insert a link. Drag an entry by its handle, or click the handle and press ↑ or ↓. **Ctrl+F** opens find and replace for the feed or just the current entry. **Ctrl+Z** can restore an older entry without removing later captures from the map. In individually locked notes, save your entry before locking. Unconfirmed text is cleared on lock.

### Local dictation

Click the microphone beside **+ Запись** on the map or inside a quick draft. The first run shows how much to download. Audio stays local. **Вживую** streams Russian or English with Vosk. The two Whisper modes handle punctuation and language detection. Stop to edit the final phrase, or save directly to include it once. Esc cancels pending recognition.

Use **Настройки → Голосовой ввод** to select a microphone, test its level, change models or prepare them before going offline. Windows tests use synthetic speech. macOS and Linux still need packaging and device tests. [Scope and platform notes](voice-input.ru.md).

### Deleting notes

Select notes on the map or inside a folder, press Delete and confirm. Use Undo in the notification or press Ctrl+Z to restore the whole selection with its links, attachments, groups and grid positions. Ctrl+Y repeats the deletion. Deleting a frame or grid keeps its notes. Restored password-protected notes require the password again because deletion also removes their saved device keys. Map undo history belongs to the current workspace session. Confirmation · Restored selection

### Canvas notes

The pen uses the same curves on the map, in drawings and on the canvas. The renderer reads saved pressure samples or estimates the width from the spacing between points. Windows now captures pen pressure and two-finger pan and zoom. [Input checks](contact-input.ru.md) use simulated samples in the application window. Physical devices still need verification. Light comparison · Dark comparison

Use **Создать → Холст** or Ctrl+Shift+N. Draw on the board with P, connect shapes with A, move the view with Space and drag, or press F to fit. Select with V. Drag from left to right to enclose objects, or from right to left to touch them. Ctrl+G groups the selection, Ctrl+Shift+G ungroups it and Alt-drag copies it. Ctrl+Z reverses one gesture, Ctrl+Y redoes it.

Press T for formatted text or B for a checklist. Double-click a shape for its caption. Escape returns to the board. S inserts a spreadsheet. Start a formula with = and pick cells, or select a numerical range to create a linked chart. **Файл** adds images, Excalidraw v2 JSON scenes and Obsidian drawings. Export creates an unencrypted file, including for protected notes. Videron stores table and chart data in custom fields, which other editors may discard.

### Note and folder tabs

Tabs share a single strip. Drag to reorder, use Ctrl+Tab or Ctrl+Shift+Tab to switch, Ctrl+W to close and Ctrl+Shift+T to reopen. Use the arrows on the left or Alt+Left/Right to follow your navigation history. Press F6 to focus the strip and Down to search by title and folder. Open tabs and navigation history are local to the current workspace session.

To copy styled text to another ordinary note, hold the selection over its tab for half a second and drop it into a paragraph. Escape cancels. Ctrl+Z reverses the insertion in the destination. Individually protected notes require manual copying. Ctrl+C and Ctrl+V exchange supported rich text through CF_HTML on Windows, HTML on Linux/X11 or the macOS pasteboard. Native Wayland uses plain text between applications. Ctrl+Shift+V pastes plain text.

### Copy a note or its text

- Select one or more notes on the map or in the tree. Press **Ctrl+C**, open a folder in the same workspace and press **Ctrl+V**. On the map, point to the intended location before pasting. The context menu has the same commands. **Ctrl+D** makes a duplicate immediately. **Ctrl+Z** undoes the last batch before you edit the copies.
- Copies keep their content, drawings, tables and attachments. Links within the selection connect the new notes. The note clipboard stays inside Videron and clears on lock or workspace change. A separately protected note needs an active unlock for both operations. The copy keeps the password.
- To copy readable text from an ordinary note, use **Ctrl+A**, then **Ctrl+C**. In a code block press **Ctrl+A** twice to include the rest of the note. This text includes code and table values and skips credential records.

### Connections, tags and open tasks

- Select a note or point to it in the map or tree to trace its visible links. Direct links stand out more than shared tags. A short line marks the active tab. The focus outline follows keyboard navigation. Reduce motion in Settings to skip the transitions.
- Longer links pull more strongly. A direct link brings notes closer than a shared tag. Large notes and notes with many neighbours move less. Pinned notes stay put. Sharing a folder alone creates no attraction.

- Press **L** on the map or click the chain icon. Pick two notes, or select a note first and click the destination. A dashed preview follows the target. Escape cancels and Ctrl+Z undoes a connection.
- Click the chain in the sidebar, **Связать** in the list or **Добавить связь** in note details to find a note by name or folder path. Use **Убрать** to remove an outgoing link. Shared tags or a reverse link can still connect the two notes.
- Click `#project` in an ordinary note's title or text, or use Ctrl+Enter on the tag. A single match opens directly. For several matches, choose a note with the arrow keys and Enter. Escape returns focus to the editor.
- Open Открытые задачи from the sidebar. Select a pending task to jump to the original block, or press Ctrl+N to start a checklist. **К задачам** returns to the list. Canvas tasks open in the editor. Tag results and the task list exclude individually protected notes.

### Ordinary notes

Long text notes now lay out the visible paragraphs and a small margin around them. Search, selection and undo still cover the whole note. The [Windows test](../tests/library_restart.rs) covers scrolling, editing and reopening 2,000 paragraphs in both themes. Notes with embedded controls keep their existing layout. [Storage benchmark](../examples/measure_save.rs) · [Results and limitations (RU)](editor-performance.ru.md)

Use the toolbar for headings, quotes, lists, tasks, colour and links. Move a block with its six-dot handle. Use the plus to start a paragraph above it. Insert adds images, attachments, spreadsheets, drawings, code, dividers and, in an individually protected note, credentials. Paste JSON into an empty paragraph to get a code block. Ctrl+F or Ctrl+H opens find and replace. Use **Alt+W** for whole words, **Alt+C** to match case and **Alt+R** for regular expressions. Replace `Frame (\d+)` with `Photo $1` to keep each number and its formatting. Ctrl+Alt+Enter replaces all matches in one undo step. Ctrl+Z and Ctrl+Y apply to the current document. Changes autosave. The back arrow returns to the previous map or list.

Select **Развернуть** on an inline drawing to use the full canvas, including shapes, formatted text, images and tables. Changes autosave while you draw. Ctrl+Z undoes individual gestures. Choose **К заметке** to return to the note, where one undo reverses the entire drawing session. Viewing legacy strokes leaves the original record intact.

Select **Развернуть** on a table block to open the note’s tables together. Start a formula with = and drag over cells in a second table to pick a range. Ctrl+Z removes the last picked reference while editing. After Enter it undoes the whole formula. Choose **К заметке** to return to the text.

Drag the dot on a selection to continue a series. Hold Ctrl or ⌘ to repeat the values, including the current results of formulas. The bottom and right plus buttons add rows and columns. Click once or drag for several. Esc cancels the gesture.

The editor reads and writes Go body version 1. Text and canvas notes keep up to 80 undo steps each across tab and workspace switches. Ctrl+Z undoes an edit. Ctrl+Y or Ctrl+Shift+Z redoes it. If a file changed while closed, Videron preserves independent edits and stops at the first ambiguous step in each direction. Protected histories stay encrypted in memory while locked and require access to the note or workspace. Restarting clears the editor history. [Session checks](editor-sessions.ru.md).

[Map routes](map-routes.ru.md) let you present a sequence of notes. In **Вид → Маршруты**, create a route and select notes in order. Each visit can have its own excerpt. Use the arrow keys to step through it and Esc to restore the camera. Locked and missing notes are skipped.

[Map charts and progress](map-metrics.ru.md) link a note to one table row or column. Select a note on the map and click **График**. For a folder or grid, choose **Прогресс**, one cell and a positive target. The map updates when source values change.

[Map transitions](map-transition.ru.md) open a note from its node on double-click or Enter. Press Esc to return to the same zoom level. A brief ring marks the last note. The sidebar and tabs switch directly between editors.

[Read on the map](map-reading.ru.md) by zooming to 175% and pointing at a note. Use the arrows to browse passages, images and table values. Pin one to show it first next time. Click the title to open the note or press Esc to dismiss. Quick notes require a direct hover. Password-protected notes and credential blocks stay hidden.

[Browse a folder as tiles](folder-tiles.ru.md) with **Плитки**. Sort by name or most recent edit. Subfolders stay at the top. Use − and + to change tile size or press 0 to return to medium. Select a range with Shift and drag it onto a subfolder. Choose **Карта** to see the original layout. Folders with groups or drawings on the map open in map view by default. Videron remembers your choice for each folder on this device.

[Arrange a folder on the map](folder-layout.ru.md) by clicking its background and choosing **Упорядочить**. This changes positions on the map. Subfolders appear first, followed by notes in natural name order. Pinned items, frames, drawings and grids stay put. Old folders with stacked notes are repaired once when you open their map. Ctrl+Z restores all previous positions together.

To [customize a note](note-appearance.ru.md), select it and choose **Appearance** at the bottom of the map, or right-click it in the sidebar. The map previews the shape, size, color, center icon and side badges as you adjust them. Choose Done to apply them together or Cancel to restore the previous appearance. Ctrl+Z reverses the entire change. Styling stays visible when an individual note is locked.

[Select notes and folders across branches](tree-selection.ru.md) with Ctrl or Cmd. Shift selects a visible range, and Ctrl+Shift adds a range to the selection. Drag the selection to a folder or choose a destination in the bottom bar. Deleting a folder moves its contents up to the nearest surviving parent. Only explicitly selected notes are deleted. Ctrl+Z restores the whole operation and selection.

Drag a block by the handle on its left to another ordinary note tab. Drop on the tab to append, or hover for half a second and drop at the insertion line. Dragging selected text still copies it. Ctrl+Z in either note reverses the whole move. Tabs with a separate password are excluded. To reorder saved logins inside their own block, clear the filter and drag a row by its handle, or click the handle and use ↑ or ↓.

[Reading position](navigation.ru.md) follows each note across tab and workspace switches during the session. Text notes remember the first visible block and the selection. If another client changed the selected text, reopening clears the selection. Canvas notes remember pan and zoom. The main map and each folder also keep their view across restarts on this device. These local preferences are separate from workspace data. For an encrypted workspace, its saved views are encrypted as well.

The Folders scene includes an editable hierarchy, groups and grids. Drag the sample frame onto a folder, then back to the drop target in the upper left. Each drop has one undo step across both maps. Ctrl+G groups a selection and Ctrl+Shift+G separates it. Select a grid and press Delete to release its notes. The two benchmark scenes remain independent.

Click the pencil in the bottom left to draw on the map. Use B for freehand strokes, R for frames, O for ellipses and T for text. Ctrl+Enter commits a caption. Press V, select the artwork and notes together, then press Ctrl+G. Drag the outline onto a folder and use the upper-left drop target to bring it back. Each transfer can be undone with one Ctrl+Z. See the light and dark views.

**Custom colours.** Select artwork and click HEX in the drawing toolbar. Move the pointer across the palette or type a code such as `#1BA983` to preview it. Press Enter to apply it or Esc to cancel. A single Ctrl+Z restores each selected object's previous colour. See the light and dark previews.

**Floating folders.** Click a folder on the root map. Drag its title to reposition the window or drop it in the header to open a tab. Pull the tab down onto the map to place the window again. The buttons **Во вкладку** and **Поверх карты** perform the same switches. Press Esc to cancel a drag. See the light and dark views.

**Finding tabs.** With at least two folders open, click the number beside the tabs to search by name or path. Press Tab to focus the strip. Use Left and Right to browse, Alt+Left and Alt+Right to reorder, Enter to open, Delete to close and Down to show the tab list. Closing a tab keeps the folder and its contents.

**Folder navigation.** Toggle the sidebar with Ctrl+B. Create a folder with Ctrl+Alt+Shift+N and rename it with F2. Use **Карта** and **Список** to switch between the map and the list without losing your current folder. Select notes and folders across branches, then drag any selected row to a destination in the tree or on the map. Dragging a grouped note also moves the frame and the drawings. Ctrl+Z reverses the transfer. Ctrl+Tab switches tabs, Ctrl+W closes the active folder tab, and Ctrl+Shift+T reopens it.

**Grids and stages.** Choose **Создать → Сетка** or open the demo for a stage grid. Hover over a stage name and drag the six dots to the insertion line. The notes move with their stage and keep their rows. Drag the label to move the entire track. Zoom in if the headings are hidden. The bottom handle changes the row count. The right handle on a regular grid changes the column count. Drag the corner arrow to adjust horizontal and vertical spacing. A resize is rejected if the notes would no longer fit. Esc cancels the gesture, Ctrl+Z undoes one complete edit and Ctrl+Y redoes it.

**Managing stages.** Use the arrow by **Создать** and choose **Этапы**. Enter an optional track title and comma-separated stage names. Each stage starts with four seats. Double-click a heading to rename it. Click the plus sign between headings or at either end to insert a stage. Select a track and use **+ Этап** to append one.

Right-click a heading or open its **⋯** menu to delete a stage. For an occupied stage, choose a destination and confirm. Pick another stage or **На карту** to release the notes onto the map. The picker shows any extra rows needed. A track supports up to 100 rows and 100 stages. Empty stages are removed immediately. Removing the last stage requires removing the track, which keeps its notes. While editing a name, Ctrl+Z undoes typing. After confirmation it restores the entire change.

**Moving notes between stages.** Open **Дерево** (Ctrl+B). Drop notes on a stage in the sidebar or on its map heading. Drop on the track name to add only newcomers to the first stage. Notes already on that track keep their stages. Clicking a stage in the tree focuses it on the map.

In the list, click the stage beside a note or **+ В этап**. Right-click a note on the map or in the tree for the same picker. It shows stages in the note’s folder. To move notes to a different folder’s stage, use the tree. To assign a stage to several notes at once, select notes from the same open folder. If the selection exceeds capacity, the destination is disabled. Esc cancels and Ctrl+Z reverses the complete move.

**Open a local workspace.** Click **Открыть файл…**, press Ctrl+O or drop a local `.json` or `.space` file (up to 32 MiB). Try the [sample workspace](../fixtures/legacy.space) or [one of the three older library formats](../fixtures/legacy.md). Opening from the demo creates a file window with the map, folder tree and grids, groups, map drawings, pinned notes and connections. Double-click a note to open it. The legacy preview is still available in the test scenes. Drag the blue frame into **Мастерская** and use Ctrl+Z to restore the group and links.

**What stays local.** The app reads the active inline workspace of a v1–3 library, a bare workspace or a v1 `videron.space` document. If a catalog entry points to a folder, select the folder’s own `Videron.space` file. The prototype never follows paths in the document. Open a copy of an encrypted workspace or library with its existing password. Double-click a locked note, select **Открыть по паролю**, and enter its own password. Closing the preview locks the note by default. In the password prompt, you can choose 5, 15 or 60 minutes from unlock, or until you switch workspaces. Only a successful unlock changes the default. Credential blocks stay out of previews.

**Switching and locking.** Click the workspace name in the sidebar to switch inline spaces or open a second file in the same window. Pending changes are saved first. On return the app rereads the file and checks it with the temporary key for that path. The note’s own unlock never carries across workspaces. Open settings to lock all file windows or set an inactivity timeout in minutes. The default is no timeout.

A Windows session lock, disconnect or sleep event triggers the lock screen even with the timeout disabled. A wake or unlock notification also protects the window if the earlier event was missed. The app closes history windows, saves pending changes and forgets the workspace and note keys. If saving fails, the screen stays locked and the pending document and key remain in memory for retries every 10 seconds. You can retry immediately. The app checks for external edits before replacing a file. Unlocking a workspace leaves individually protected notes closed. Press **Enter** to continue or enter your password. After authentication the same workspace restores its tabs and editing position. If a note has its own password, press **Enter** on the locked note to open its password field. Unsaved quick captures are cleared on lock. The [automated Windows checks](../src/power_checks.rs) send notifications to a test window. Physical sleep and wake still need a hardware check.

**Remember access on this device.** Select Запомнить на этом устройстве when entering the password. It starts unchecked. The file and each protected note have separate choices. Opening that file or note again, even after restarting the app, uses the saved key automatically. Select **Забыть ключ** in the workspace menu or note preview to require a password next time. Use Lock to hide content already on screen.

Windows Credential Manager holds a derived key and salt. The Rust profile contains an opaque reference and does not import the Go client's saved entries. **Anyone using your unlocked OS account can open remembered items.** A manual lock, inactivity lock or Windows session lock requires a fresh password for affected items in this process. Restarting the app restores automatic access. Keep your original password. If the OS store is unavailable, you can still enter it manually.

The [five-process test](../tests/device_restart.rs) uses a temporary profile, an encrypted Go fixture and disposable Windows credentials. Run `cargo test --locked --features screenshots --test device_restart -- --ignored` on Windows. The macOS login keychain adapter requires a signed app. The Linux adapter requires libsecret and an unlocked Secret Service collection. Four checks passed on Linux with an isolated GNOME Keyring. The macOS adapter still needs a native test.

**Autosave.** The app saves completed map edits and confirmed note titles in the background. Ctrl+S requests an immediate save. A working copy with an existing lineage also gets a local revision when its content changes. History views and demo scenes do not write to the source file.

The new note form survives a session lock in memory. In an encrypted workspace the pending form is encrypted while locked. Press Ctrl+Enter to save. Crash recovery does not cover an unsubmitted form.

**Recovery.** While you edit a note title, “Черновик сохранён” means the draft is on disk. Enter confirms it and Esc cancels it. After a crash, reopen the same file and unlock it as usual. The app checks the original file against the local `.videron-recovery-*.pending` journal before restoring changes. If another program changed the file, the app warns you and keeps the separate journal. A protected note’s title stays encrypted. Encrypted libraries and workspaces also encrypt the entire journal. An edit made just before a crash may not yet be on disk. Keep separate backups. The [crash tests](../tests/crash_recovery.rs) interrupt the writer on disposable copies. The [Windows UI test](../tests/autosave_restart.rs) kills the first process after the draft reaches disk, then starts the app twice to verify recovery, cancellation, confirmation and map undo.

**Personal library.** Open Настройки while using the personal library. **Задать пароль библиотеки…** protects all projects inside the library file. Use **Сменить пароль…** or **Снять пароль…** to change or remove it. Enter the current password even when automatic unlock is enabled. Choose whether to remember the new key on this device. External files and the local list of their paths stay separate.

**Individual notes.** **Защитить** sets a separate password and saves pending file edits. In the unlocked editor, **Пароль…** lets you change or remove it. Adding credentials prompts for individual protection first. Remove all credential blocks before removing this password. Earlier versions and backups retain their previous protection.

**Encrypted copy.** **Зашифровать копию…** or Ctrl+Shift+S creates a separate encrypted file without sync history and leaves the original open. A library copy includes inactive inline spaces and settings. Referenced folders remain separate. To open a workspace copy in Go, save it as `Videron.space` in an empty folder. The [compatibility guide](../fixtures/protected.md) covers synthetic passwords, a Go 0.47.0 sample, and the Rust → Go verification commands.

**History and attachments.** Open [the sample](../fixtures/journal/Videron.space) with its adjacent `.videron-sync` directory. Double-click Полевой журнал, then click История. Up and Down select a version. Enter opens an independent window at the same note ID when it exists. Esc dismisses the list. Both parents of a merge are included. Step counts indicate shortest distance from the saved head. The older manifests do not record timestamps. Differences are based on note record hashes and include position changes. The reader limits history to 1,000 revisions and 32 MiB per reconstructed workspace. Older content of a currently sealed note is hidden in the viewer. This does not rewrite files on disk.

Use **Сохранить…** on an attachment or hover over an inline image to save the original bytes to a new file. [Expected results](../fixtures/journal.md) cover three revisions, PNG and CSV hashes, and both table totals. The canvas viewer handles basic shapes, text, arrows and strokes. Supported raster previews include PNG, JPEG, WebP, BMP and the first GIF frame. AVIF can be saved. Tables support seven functions, header rows and columns, and inter-table references, with a 120,000-cell budget per note. The viewer shows unrecognized formulas as source text.

This prototype uses the Go V1 file format with Argon2id and AES-256-GCM. It uses an independent profile and can open selected Go files. History snapshots open for reading. Data notes support text editing, local search and bulk line operations. Quick notes support map capture and editing rich text entries. Unsupported block formats open for reading. Quick notes can use local dictation after model setup. Editing remains limited for older strokes-only drawings. Typography, hatching and brush outlines may differ. The map uses four theme colours.

Select an image, text frame, table, chart or group and drag the round handle above it to rotate. Hold Shift to snap to 15° increments. Ctrl+Z undoes a whole gesture. On a rotated table, click a cell to edit it or drag the title to move the sheet. Light theme · Dark theme with a selected range.

**Find on the canvas.** Press Ctrl+F on a canvas or in an expanded drawing to search text frames, shape labels and cells. Alt+C matches case, Alt+W matches whole words and Alt+R enables regular expressions. Use Enter or Shift+Enter to jump between results. Press Ctrl+H to replace. For example, find `(Shot) (\d+)` and replace with `$2 · $1` to move the number in front while keeping its formatting. In the replacement field Enter changes one match. Ctrl+Alt+Enter changes all editable matches and Ctrl+Z undoes the batch. Formula sources and locked objects stay read-only. Esc restores the view. Canvas · Drawing · Rotated sheet.

**Edit a drawing in an older note.** Double-click an `.excalidraw` or `.excalidraw.md` note on the map. When Videron can load the entire scene, the note opens directly on the canvas. Move shapes, edit labels or draw. Starting with your first edit, Videron automatically saves the canvas in the same note. Choose **Source text** to see the original blocks and **Drawing** to return to the current canvas. The original file you imported stays untouched. Older drawings that load only partially open as read-only previews.

A folder tile or a reading card can preview an Excalidraw attachment or code block from an older library. **Partial preview** means that some objects or images could not be displayed. Open the note to access the original source.

**Import an Obsidian drawing.** Drag a single [`.excalidraw.md` file](../fixtures/obsidian/Flow.excalidraw.md) onto the canvas or choose **Файл → Рисунок Excalidraw или Obsidian…**. Videron reads the Drawing section in JSON or compressed JSON and inserts the objects in one undoable step. Images must be embedded in the scene. The importer leaves the original file alone and never follows external links. Export writes an ordinary `.excalidraw` file. Example.

On this PC run `.\tools\build-local.ps1 -Screenshots` in PowerShell to test and rebuild. For headless tests use `cargo test --locked --no-default-features`. Desktop builds use `cargo build --locked --release` with the appropriate native platform tools. Build products and the portable toolchain are local and ignored by Git.

## Map and editor controls

**View → Free layout** hides link lines and pauses attraction in the workspace. Notes still snap into grid cells when you drop them there. Switching back restores the previous link visibility. Light theme · Dark theme

In a note, click the six-dot handle or press **Shift+F10** for block actions. **Alt+↑** and **Alt+↓** move a block. Choose **Caption and size** on an image to edit its caption and display width without changing the source file. Undo with **Ctrl+Z**.
