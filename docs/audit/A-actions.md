# Действия в эталонном клиенте

309 записей. Формулировки и точки входа дословно из tools/ui-check/catalog. Совпадение ID связывает действие со сценарием в B. Это исходный чек-лист, статус переноса ведётся отдельно.

| ID | Команда | Как вызвать | Источник |
| --- | --- | --- | --- |
| board.select | Select canvas objects | Press V and click an object. | frontend/board.js |
| board.marquee | Select enclosed objects | Drag a selection rectangle from left to right. | frontend/board.js |
| board.crossing | Select touched objects | Drag a selection rectangle from right to left. | frontend/board.js |
| board.extend | Add or remove an object from the selection | Shift-click it. | frontend/board.js |
| board.inside-group | Select one group member | Ctrl-click the member in Select mode. | frontend/board.js |
| board.all | Select editable objects | Press Ctrl+A on the drawing stage. | frontend/board.js |
| board.group | Group selected objects | Select two objects and press Ctrl+G. | frontend/board.js |
| board.ungroup | Remove a group level | Select a group and press Ctrl+Shift+G. | frontend/board.js |
| board.lock | Lock or unlock selected objects | Press Ctrl+Shift+L. | frontend/board.js |
| board.move | Move a selection | Drag an unlocked object. | frontend/board.js |
| board.nudge | Nudge a selection | Use an arrow key on the stage. | frontend/board.js |
| board.resize | Resize a shape or group | Drag a selection corner. | frontend/board.js |
| board.rotate | Rotate a shape or group | Drag the rotation handle; hold Shift to constrain the angle. | frontend/board.js |
| board.duplicate | Duplicate the selection | Press Ctrl+D. | frontend/board.js |
| board.back | Move a selection behind other objects | Click Send to back. | frontend/board.js |
| board.front | Move a selection in front of other objects | Click Bring to front. | frontend/board.js |
| board.delete | Delete selected objects | Press Delete on the stage. | frontend/board.js |
| board.undo | Undo the last canvas operation | Press Ctrl+Z. | frontend/board.js |
| board.redo | Redo a canvas operation | Press Ctrl+Shift+Z. | frontend/board.js |
| board.escape | Leave the current edit or gesture | Press Escape. | frontend/board.js |
| board.rect | Draw a rectangle | Press R and drag on the stage. | frontend/board.js |
| board.diamond | Draw a diamond | Press D and drag. | frontend/board.js |
| board.ellipse | Draw an ellipse | Press O and drag. | frontend/board.js |
| board.line | Draw a straight line | Press L and drag between two points. | frontend/board.js |
| board.arrow | Draw an arrow | Press A and drag between two points. | frontend/board.js |
| board.polyline | Draw a line through multiple points | Choose Line, click successive points and press Enter. | frontend/board.js |
| board.bend | Bend a segment | With Select, drag the midpoint of a line. | frontend/board.js |
| board.unbend | Remove an intermediate point | Alt-click a polyline's intermediate vertex. | frontend/board.js |
| board.bind | Attach an endpoint to a shape | Drag the endpoint to an attachment point on the shape. | frontend/board.js |
| board.draw | Draw a freehand stroke | Press P and drag the pen. | frontend/board.js |
| board.erase | Erase a drawing object | Press E and drag over an object. | frontend/board.js |
| board.label | Edit a shape caption | Double-click the shape, or select it and choose Caption or press Enter. | frontend/board.js |
| board.text-frame | Insert a rich text area | Press T and drag out an area. | frontend/board.js |
| board.text-only | Remove the text area's background and border | Select its frame and choose Object style → Text only. | frontend/board.js |
| board.save-look | Save new text-area appearance | Click Save as default in the text area's Object style panel. | frontend/board.js |
| board.fit | Fit all objects on screen | Press F on the stage. | frontend/board.js |
| board.pan | Pan the viewport | Press H and drag, or hold Space while dragging. | frontend/board.js |
| board.zoom | Zoom the canvas | Click Zoom in or Zoom out in the bottom toolbar. | frontend/board.js |
| board.image | Insert an image file | Click Insert image and choose a local image. | frontend/board.js |
| board.stroke | Set the outline colour | Select a shape and choose Stroke / text in Object style. | frontend/board.js |
| board.fill | Apply or remove the shape fill | Choose Fill or No fill in Object style. | frontend/board.js |
| board.roughness | Set outline roughness | Choose a precise, handwritten or sketchy outline in Object style. | frontend/board.js |
| board.rounded | Round shape or polyline corners | Choose Rounded corners in Object style. | frontend/board.js |
| board.pattern | Change the fill pattern | Choose a solid, hatched or crosshatched fill in Object style. | frontend/board.js |
| board.insert-table | Place a floating table on the canvas | Click Add table in the drawing toolbar. | frontend/board.js |
| board.export | Export a drawing | Open the drawing's File menu and save an Excalidraw file. | frontend/board-files.js |
| board.import | Import a drawing | Open the drawing's File menu and choose an Excalidraw file. | frontend/board-files.js |
| board.inline-focus | Activate an embedded drawing | Click an embedded drawing in a text note. | frontend/inline-board.js |
| board.inline-resize | Resize an embedded drawing area | Drag the area's lower-right handle or focus it and use arrows. | frontend/inline-board.js |
| board.cell | Select one cell | Click a cell in a table. | frontend/table-view.js |
| board.edit | Edit the selected cell | Press F2 or double-click the cell. | frontend/table-view.js |
| board.accept | Commit a cell edit | Press Enter while editing. | frontend/table-view.js |
| board.cancel-cell | Discard the current cell draft | Press Escape in its edit field. | frontend/table-view.js |
| board.tab | Move and wrap across the grid | Press Tab at the last column, or Shift+Tab at the first. | frontend/table-view.js |
| board.jump | Jump to the end of a run | Use Ctrl+Arrow in the active table. | frontend/table-view.js |
| board.range | Select a rectangular cell range | Click the first cell, then use Shift+Arrow or drag. | frontend/table-view.js |
| board.axes | Select multiple discontinuous headers | Click a row number or column letter, then Ctrl-click another. | frontend/table-view.js |
| board.clear | Clear the selected cells | Press Delete with an ordinary cell range selected. | frontend/table-view.js |
| board.delete-axes | Delete selected rows or columns | Select the headers and press Delete. | frontend/table-view.js |
| board.sum | Insert a sum below a range | Select numeric cells and click the Sum statistic. | frontend/table-view.js |
| board.fx | Start typing a formula | Select a cell and type =. | frontend/table-view.js |
| board.reference | Add a reference to a pending formula | When editing a formula, click a cell, or drag across a range. | frontend/table-view.js |
| board.functions | Browse available formula functions | Click All functions or press Shift+F3. | frontend/table-view.js |
| board.suggest | Complete a function name | Type =s and choose SUM from the suggestions. | frontend/table-view.js |
| board.table-paste | Paste a cell block | Paste tab-separated rows from the clipboard into an active cell. | frontend/table-view.js |
| board.chart | Create a chart from a range | Select the range and click Create chart in the footer. | frontend/table-view.js |
| board.grow-row | Append one or more rows | Click or drag the round handle below the table. | frontend/table-controls.js |
| board.grow-col | Append one or more columns | Click or drag the round handle on the right. | frontend/table-controls.js |
| board.insert-row | Insert a row between other rows | Right-click a row number and choose Insert row above or below. | frontend/table-controls.js |
| board.insert-col | Insert a column between other columns | Right-click a column letter and choose Insert column left or right. | frontend/table-controls.js |
| board.rename | Rename a table | Choose Rename in Table actions and enter a unique name. | frontend/table-controls.js |
| board.name | Show or hide the table title | Toggle Table name in Table actions. | frontend/table-controls.js |
| board.numbers | Show or hide row numbers | Toggle Row numbers in Table actions. | frontend/table-controls.js |
| board.letters | Show or hide column letters | Toggle Column letters in Table actions. | frontend/table-controls.js |
| board.header | Mark a row or column as a header | Use Header row or Header column in its context menu. | frontend/table-controls.js |
| board.remove-table | Remove an inline table block | Use Remove table in its Table actions menu. | frontend/table-controls.js |
| board.series | Extend a series | Select seed cells and drag their Autofill handle. | frontend/table-fill-gesture.js |
| board.cycle | Cycle values during autofill | Hold Ctrl while dragging the Autofill handle. | frontend/table-fill-gesture.js |
| board.cancel-fill | Cancel an autofill preview | Press Escape before releasing the fill handle. | frontend/table-fill-gesture.js |
| board.chart-type | Switch chart type | Select the chart and choose Line chart or Column chart. | frontend/table-charts.js |
| board.chart-read | Read a chart value | Hover over a plotted value. | frontend/table-charts.js |
| editor.add-folder-files | Add files to an open map folder | Use Add to folder and choose Add files. | frontend/map-folder-files.js |
| editor.save-attachment | Save an attached file | Use Save file on the file block in a note. | frontend/note-attachment.js |
| editor.python-run | Run a Python note | Select Python in a data note and choose Run Python, or press Ctrl+Enter in the source. | frontend/python-terminal.js |
| editor.idea-tasks | Manage linked idea tasks | Use the idea task list or open a task note and choose its status. | frontend/agent-task-list.js |
| editor.insert-menu | Choose what to insert | Open Insert on the text note toolbar. | frontend/editor.js |
| editor.insert-gap | Insert between blocks | Use the plus at the desired block boundary. | frontend/editor.js |
| editor.move-block | Move an entire block | Drag the grip in the block margin or use its keyboard controls. | frontend/editor.js |
| editor.details | Open note details | Use Folder and links in the editor header. | frontend/editor.js |
| editor.tabs | Navigate and close open notes | Use the tab strip, its keyboard controls or the overflow picker. | frontend/note-tabs.js |
| editor.title | Rename an open note | Edit Note title in the header. | frontend/editor.js |
| editor.save | Flush the current note | Press Ctrl+S in the note. | frontend/editor.js |
| editor.back | Return to the originating view | Click Back to map or the editor back button. | frontend/editor.js |
| editor.undo | Undo an editor action | Press Ctrl+Z or click Undo. | frontend/editor.js |
| editor.redo | Redo an editor action | Press Ctrl+Shift+Z or click Redo. | frontend/editor.js |
| editor.break | Split a paragraph at the caret | Press Enter within a paragraph. | frontend/editor.js |
| editor.heading | Apply a heading style | Select a heading from the paragraph style menu. | frontend/editor.js |
| editor.quote | Apply quotation formatting | Select Quote in the paragraph style menu. | frontend/editor.js |
| editor.bold | Toggle bold on the selection | Select text and press Ctrl+B. | frontend/editor.js |
| editor.italic | Toggle italic on the selection | Select text and press Ctrl+I. | frontend/editor.js |
| editor.color | Change the text color | Select text and open Text color. | frontend/editor.js |
| editor.link | Attach a URL to selected text | Select a label and press Ctrl+K. | frontend/editor.js |
| editor.folder | Insert a folder link | Select a label and choose Insert → Link to folder. | frontend/editor.js |
| editor.rule | Insert a horizontal rule | Choose Insert → Horizontal rule or type --- and press Enter. | frontend/editor.js |
| editor.rule-remove | Remove a separator | Focus a horizontal rule and press Delete. | frontend/editor.js |
| editor.bullets | Recognize a bulleted list | Type a hyphen followed by a space at the beginning of a paragraph. | frontend/editor.js |
| editor.numbering | Recognize a numbered list | Type 1) followed by a space at the beginning of a paragraph. | frontend/editor.js |
| editor.nest | Nest a list item | Press Tab in a list item. | frontend/editor.js |
| editor.outdent | Outdent a list item | Press Shift+Tab in a nested list item. | frontend/editor.js |
| editor.end-list | End a list | Press Enter in an empty top-level item. | frontend/editor.js |
| editor.task | Create or remove a checklist | Click Checklist in the formatting toolbar, or insert a checklist item. | frontend/editor.js |
| editor.cancel-task | Use a cancellable checklist item | Choose Cancellable checklist in Paragraph style, then use Cancel next to the item. | frontend/editor.js |
| editor.complete | Toggle task completion | With the caret in a task press Ctrl+Enter. | frontend/editor.js |
| editor.image | Insert an image inline | Choose Insert → Image and select a file, or drop an image into the note. | frontend/editor.js |
| editor.code | Insert code at the caret | Choose Insert → Code block. | frontend/editor.js |
| editor.credentials | Insert credentials into a note | Choose Insert → Logins and passwords. | frontend/editor.js |
| editor.erase-block | Remove an inserted image | Click Remove block beside the image. | frontend/editor.js |
| editor.span | Select across paragraphs | Drag from inside one paragraph into the next. | frontend/editor-text-selection.js |
| editor.move-span | Move selected rich text | Drag an existing selection to the insertion caret. | frontend/editor-text-selection.js |
| editor.code-language | Change a code block language | Select a language in the code block header. | frontend/code-block-view.js |
| editor.format-json | Indent valid JSON or locate an error | Click Format JSON in a JSON code block. | frontend/code-block-view.js |
| editor.continue | Return from code to prose | Press Ctrl+Enter with the caret inside code. | frontend/code-block-view.js |
| editor.code-indent | Indent selected code lines | Select code spanning multiple lines and press Tab. | frontend/code-block-view.js |
| editor.code-outdent | Outdent selected code lines | Press Shift+Tab with code lines selected. | frontend/code-block-view.js |
| editor.code-copy | Copy a code block | Click Copy code beside the language menu. | frontend/code-block-view.js |
| editor.code-remove | Delete a code block | Click Remove code block in its header. | frontend/code-block-view.js |
| editor.paste | Paste text into a paragraph | Paste clipboard text at the caret. | frontend/clipboard-runs.js |
| editor.paste-rich | Paste formatted text | Paste rich text with paragraphs or inline emphasis into a note. | frontend/clipboard-runs.js |
| editor.find | Open local find | Press Ctrl+F in the note or use Find in note. | frontend/note-find.js |
| editor.replace-panel | Open local replacement | Press Ctrl+H or expand the replace row. | frontend/note-find.js |
| editor.case | Use case-sensitive find | Click Match case in Find. | frontend/note-find.js |
| editor.whole | Find complete words | Click Match whole word in Find. | frontend/note-find.js |
| editor.regex | Interpret a regular expression | Click Regular expression in Find. | frontend/note-find.js |
| editor.keep-case | Preserve the matched capitalization | Click Preserve case beside Replace with. | frontend/note-find.js |
| editor.scope | Limit search to a selection | Select text before opening Find; click Find in selection. | frontend/note-find.js |
| editor.next | Visit the next search match | Press Enter in Find. | frontend/note-find.js |
| editor.prev | Visit the previous search match | Press Shift+Enter in Find. | frontend/note-find.js |
| editor.replace-one | Replace one occurrence | Click Replace match or press Enter in Replace with. | frontend/note-find.js |
| editor.replace-all | Replace every in-scope occurrence | Click Replace all. | frontend/note-find.js |
| editor.history | Recall a preceding local query | Press ArrowUp in the Find field. | frontend/note-find.js |
| editor.dismiss-find | Return to the match in the editor | Press Escape in the find panel. | frontend/note-find.js |
| editor.cred-add | Create a credential row | Click Add account in the logins and passwords block. | frontend/credential-block.js |
| editor.cred-filter | Filter credential rows | Type a resource or login in Find a resource or login. | frontend/credential-block.js |
| editor.cred-reveal | Reveal or mask a credential password | Click Show password or Hide password in a credential row. | frontend/credential-block.js |
| editor.cred-copy | Copy a login, password or pair | Use the copy button beside the field or Login:password in the same row. | frontend/credential-block.js |
| editor.cred-remove | Remove a credential row | Click Remove entry next to the row. | frontend/credential-block.js |
| editor.data-format | Switch the data language | Choose an option in Data format. | frontend/data-editor.js |
| editor.import | Insert a UTF-8 or UTF-16 file | Use Insert file in the data toolbar. | frontend/data-editor.js |
| editor.cancel-work | Cancel a pending data operation | Press Escape or click Cancel while an import or transform is running. | frontend/data-editor.js |
| editor.text-view | Open the CSV or TSV source | Click Text in the data view switch. | frontend/data-editor.js |
| editor.grid-view | Inspect CSV or TSV as a table | Click Table in the data view switch. | frontend/data-editor.js |
| editor.line-sort | Sort chosen lines naturally | Lines > Sort ascending or Sort descending. | frontend/data-editor.js |
| editor.line-unique | Remove duplicate lines | Lines > Remove duplicate lines. | frontend/data-editor.js |
| editor.line-trim | Trim line whitespace | Lines > Trim surrounding whitespace. | frontend/data-editor.js |
| editor.line-blanks | Remove whitespace-only lines | Lines > Remove blank lines. | frontend/data-editor.js |
| editor.goto | Navigate to a data line | Press Ctrl+G or click Ln/Col in the footer. | frontend/data-editor.js |
| editor.data-replace | Open CodeMirror replacement | Press Ctrl+H in a data note. | frontend/data-editor.js |
| editor.grid-header | Use the first row as a header | Toggle First row contains headers. | frontend/delimited-grid.js |
| editor.grid-sort | Sort records by one column | Click the Sort by column header. | frontend/delimited-grid.js |
| editor.grid-key | Select columns for duplicate comparison | Open Remove duplicates, choose Selected columns and mark the column headings. | frontend/delimited-grid.js |
| editor.grid-unique | Keep the first record per comparison key | Open Remove duplicates above the table, choose the scope and apply. | frontend/delimited-grid.js |
| editor.grid-jump | Jump from a displayed cell to its source | Select the cell and click Open in text. | frontend/delimited-grid.js |
| editor.grid-edge | Move to the edge of the grid | Press Ctrl+Arrow in the focused table. | frontend/delimited-grid.js |
| editor.grid-copy | Copy the complete selected field | Press Ctrl+C in a selected CSV or TSV cell. | frontend/delimited-grid.js |
| map.open-folder | Open a map folder | Use Create ▾ → Folder, then open its marker or sidebar row. | frontend/map-folders.js |
| map.locate-import | Find an imported folder on the map | Open the folder from the tree or switch its list to Map. | frontend/app.js |
| map.quick-entry | Capture a quick note entry | Use Add entry beside a quick note bubble, then Save. | frontend/map-quick-entry.js |
| map.quick-dictation | Dictate a quick note entry | Use the microphone beside the bubble or Dictate in its draft. | frontend/quick-note-voice.js |
| map.viewMap | Open the note map | Top bar → Map | frontend/app.js |
| map.viewList | Open all notes | Sidebar → All notes | frontend/app.js |
| map.viewPinned | Filter pinned notes | Sidebar → Pinned notes | frontend/app.js |
| map.newText | Create a text note | Create or primary+N | frontend/app.js |
| map.sidebarToggle | Hide or reveal the sidebar | Top bar sidebar button or primary+backslash | frontend/app.js |
| map.treeOpen | Open a note from the tree | Activate a note tree item | frontend/app.js |
| map.treeCollapse | Collapse or expand a branch | Area disclosure or Left / Right on its heading | frontend/sidebar-tree.js |
| map.treeNavigate | Move focus within a tree branch | Arrow keys on a tree item | frontend/sidebar-tree.js |
| map.treeEnd | Reach the last visible tree item | End in the sidebar tree | frontend/sidebar-tree.js |
| map.back | Return from an editor | Back button in the note header | frontend/app.js |
| map.clickSelect | Select one note | Select tool → click a node | frontend/graph.js |
| map.selectAll | Select every map note and drawing | Focus map → primary+A | frontend/app.js |
| map.selectBox | Select objects in a rectangle | Select tool → drag across empty canvas | frontend/graph.js |
| map.extend | Add or remove a selection member | Shift+click a node or stroke | frontend/graph.js |
| map.listRange | Select a contiguous list range | Select a checkbox → Shift+click another checkbox | frontend/app.js |
| map.listAll | Select all rows in the active list | Focus a visible row → primary+A | frontend/app.js |
| map.delete | Delete the current selection | Delete with focus on the map or list | frontend/app.js |
| map.confirmDelete | Confirm note removal | Deletion dialog → Delete | frontend/app.js |
| map.cancelDelete | Cancel note removal | Deletion dialog → Cancel | frontend/app.js |
| map.undo | Undo a workspace action | primary+Z or the toast Undo button | frontend/app.js |
| map.group | Group selected artwork and notes | Selection → Group or primary+G | frontend/map-groups.js |
| map.ungroup | Release a map group | Selection → Ungroup or primary+Shift+G | frontend/map-groups.js |
| map.drag | Move a note or selected group | Drag a selected note or drawing edge | frontend/graph.js |
| map.clear | Clear a map selection or cancel linking | Esc on the map | frontend/app.js |
| map.zoom | Zoom at current camera position | Scale controls or + / − | frontend/graph.js |
| map.actual | Reset scale to one hundred percent | Scale readout or 0 | frontend/graph.js |
| map.pan | Move the map camera | H then drag on canvas | frontend/graph.js |
| map.selectTool | Resume selection after panning | V on the map | frontend/app.js |
| map.freeLayout | Switch between free and linked layouts | View → Free layout | frontend/app.js |
| map.linkTool | Start a manual note link | L or chain button | frontend/app.js |
| map.linkTarget | Complete a manual link | Click source then destination in Link mode | frontend/app.js |
| map.pin | Pin or unpin one note | Note context menu → Pin or Unpin | frontend/app.js |
| map.showArea | Center the map on a grid | Select the grid in the sidebar or switch its list to Map | frontend/app.js |
| map.arrangeImport | Arrange an existing import on the map | Right-click the import folder in the sidebar and choose Arrange on map | frontend/app.js |
| map.areaCreate | Open folder and grid creation | Sidebar Areas and notes → + | frontend/app.js |
| map.gridCreate | Create a grid with an optional name | Create ▾ → Grid, or use the plus beside Folders and notes → Grid | frontend/app.js |
| map.gridEdit | Open dimensions and spacing | Grid context menu → Edit grid | frontend/app.js |
| map.gridSpacing | Change horizontal and vertical spacing independently | Grid settings → Horizontal spacing / Vertical spacing | frontend/app.js |
| map.gridShrink | Reduce capacity | Grid settings → Columns / Rows | frontend/app.js |
| map.gridSwap | Swap two occupied grid slots | Drag one seated note onto another | frontend/map-slots.js |
| map.gridRelease | Remove a note from its seat | Note context menu → Take out of grid | frontend/app.js |
| map.deleteArea | Remove a folder while keeping its contents | Focus folder in tree → Delete → Delete folder | frontend/app.js |
| map.deleteGrid | Remove a grid while keeping its notes | Focus grid in tree → Delete | frontend/app.js |
| map.stageInsert | Insert a stage at a specific position | Plus beside stage heading → enter a name | frontend/stage-insert.js |
| map.stageRemove | Remove a stage and choose a destination | Right-click stage heading → Delete stage | frontend/stage-removal.js |
| map.routeCreate | Start recording a route | View → Routes → New route | frontend/map-routes.js |
| map.routePick | Append a map stop | Click a node while recording a route | frontend/map-routes.js |
| map.routeOrder | Change stop order | Stops and excerpts → Move up or Move down | frontend/map-routes.js |
| map.routeSave | Save a route and its name | Route editor → Save route | frontend/map-routes.js |
| map.routePlay | Present a saved route | View → Routes → Play route | frontend/map-routes.js |
| map.routeStep | Move the route to the next stop | Right arrow while playing | frontend/map-routes.js |
| map.routeExit | Exit route playback | Esc while playing | frontend/map-routes.js |
| map.ink | Open the map drawing tools | P or Draw on the map | frontend/map-ink.js |
| map.inkSquare | Draw a constrained rectangle | Rectangle → Shift+drag | frontend/map-ink.js |
| map.inkCaption | Create and commit a multiline map caption | Text → click → type → primary+Enter | frontend/map-ink-text.js |
| map.inkExit | Finish drawing | Map drawing toolbar → Finish drawing | frontend/map-ink.js |
| map.listToggle | Select a note directly from a list row | Primary+click a list row, or click another row while selecting | frontend/app.js |
| map.listDestination | Choose a folder for selected notes | List selection bar → Move to folder… | frontend/area-picker.js |
| map.switchSpace | Switch to a known local workspace | Space switcher → select workspace | frontend/app.js |
| native.encrypt | Encrypt a project | Settings → Set a project password | frontend/vault-ui.js |
| native.change | Change the project password | Settings → Change password | frontend/vault-ui.js |
| native.unprotect | Remove project protection | Settings → Remove project password | frontend/vault-ui.js |
| native.unlock | Unlock after restart | Unlock screen → project password | frontend/lock-screen.js |
| native.note-interval | Remember an unlocked note for a time interval | Open a protected note → unlock duration | frontend/vault-ui.js |
| native.note-reopen | Reopen a separately protected note | Note editor → Back to map → open the note again | frontend/note-vault.js |
| native.seal-note | Protect one note independently | Note editor → note protection | frontend/vault-ui.js |
| native.save-secret | Save an entry in a credentials block | Protected note → Insert → Logins and passwords → enter a row | frontend/credential-block.js |
| native.system-lock | Lock the desktop during editing | Windows lock notification while an editor is open | internal/desktop/session_lock_windows.go |
| native.pair-agent | Register a local agent client | Settings → Add agent… | frontend/agent-client-settings.js |
| native.copy-agent | Copy the MCP client configuration | Settings → External agents → Copy configuration | frontend/agent-client-settings.js |
| native.forget-agent | Revoke a paired client | Settings → External agents → Forget → confirm | frontend/agent-client-settings.js |
| native.server | Check access to a sync server | Space switcher → Connect to server… → Sign in to server | frontend/workspace-server-ui.js |
| native.publish | Publish a project | Server project picker → create / publish space | frontend/server-project-picker.js |
| native.join | Open an existing remote project | Server project picker → Open project | frontend/server-project-picker.js |
| native.rejoin | Reconnect a downloaded working copy | Server project picker → choose existing working folder | frontend/server-project-picker.js |
| native.autoconnect | Remember the server connection for next startup | Server connection → automatic reconnection option | frontend/app.js |
| native.rename | Rename the shared project | Server project → Rename | frontend/server-project-picker.js |
| native.delete-server | Delete the shared project for everyone | Server project → Delete from server… → Delete for everyone | frontend/server-project-picker.js |
| native.offline-edit | Edit a working copy while offline | Disconnect test server and edit local note | frontend/workspace-storage.js |
| native.remote-update | Receive another client’s change | Open same project on two devices, then save a note | frontend/app.js |
| native.review | Review diverging versions | Sidebar → Compare versions | frontend/workspace-conflicts.js |
| native.choose-local | Select this computer’s version | Conflict review → This computer | frontend/workspace-conflicts.js |
| native.choose-remote | Select shared version | Conflict review → From the shared space | frontend/workspace-conflicts.js |
| native.attachment | Add an image to a synced note | Editor → Insert image → save | frontend/editor.js |
| search.occurrences | Browse individual matches within a note | Use the match control beside a result, then the previous or next arrow or Alt+Left/Right. | frontend/search-occurrences.js |
| search.filters | Choose where and what to search | Use Filters to choose a field, note type or area; clear active filters to broaden the search. | frontend/search-filters.js |
| search.map | Open search across the current space | Map search box or primary+K | frontend/app.js |
| search.editor | Search the space while editing a note | primary+Shift+F with an editor field focused | frontend/app.js |
| search.query | Look up titles, note content and tags | Type in Search query | frontend/search-worker.js |
| search.area | Filter to an area and its descendants | Folder or grid dropdown | frontend/search.js |
| search.pinned | Filter to pinned or seated notes | Pinned only toggle | frontend/search.js |
| search.case | Match the original text case | Match case toggle | frontend/search.js |
| search.regex | Interpret query as a regular expression | Regular expression toggle | frontend/search-worker.js |
| search.navigate | Choose and open a result from the keyboard | Down / Up then Enter in Search query | frontend/search.js |
| search.back | Return to saved search results | Back to results in the destination editor | frontend/app.js |
| search.dismiss | Dismiss the search and resume its origin | Escape in Search notes | frontend/search.js |
| search.highlight | Highlight workspace search results on the map | Highlight on map or primary+Enter in Search query | frontend/app.js |
| workspace.open-tasks | Review open tasks in the active space | Library → Open tasks | frontend/workspace-tasks.js |
| workspace.import-notes | Import an Obsidian vault or a Markdown export | Use the import command in Add or in the workspace menu. | frontend/app.js |
| workspace.export-notes | Export a workspace or an area | Choose Export to Markdown or ZIP in the workspace menu. | frontend/workspace-note-export.js |
| workspace.note-password | Manage a note password | Note header or note menu → Password | frontend/note-vault.js |
| workspace.space-password | Check or change the protection of the active space | Space menu → Space protection | frontend/vault-ui.js |
| workspace.relock | Choose when to request a password again | Settings → Auto-lock or the note unlock dialog | frontend/vault-ui.js |
| workspace.review-conflict | Compare versions of a shared item | Compare versions or Connection details → Compare versions | frontend/workspace-conflicts.js |
| workspace.defer-conflict | Return to a pending decision | Version comparison → Decide later or Escape | frontend/app.js |
| workspace.settings | Open settings | Sidebar → Settings | frontend/vault-ui.js |
| workspace.system | Follow the system color scheme | Settings → Theme → Use system setting | frontend/vault-ui.js |
| workspace.light | Choose the light palette | Settings → Theme → Light | frontend/vault-ui.js |
| workspace.dark | Choose the dark palette | Settings → Theme → Dark | frontend/vault-ui.js |
| workspace.language | Change interface language | Settings → Language | frontend/app.js |
| workspace.space-menu | Open the space switcher | Sidebar → current space | frontend/app.js |
| workspace.switch | Switch to a named space | Space switcher → space name | frontend/app.js |
| workspace.help | Open the controls reference | Sidebar → Controls | frontend/app.js |
| workspace.help-key | Open controls from the map keyboard | F1 or ? on the map | frontend/app.js |
| workspace.dismiss | Dismiss the active dialog | Escape | frontend/app.js |
| workspace.demo | Open the example workspace | Space switcher → Demo atlas | frontend/app.js |
| workspace.new | Start creating a local space | Space switcher → Create space… | frontend/workspace-ui.js |
| workspace.name | Name a new space | New space → Name | frontend/workspace-ui.js |
| workspace.create | Submit the new workspace | New space → Create or Enter | frontend/workspace-ui.js |
| workspace.cancel | Cancel workspace creation | New space → Cancel | frontend/workspace-ui.js |
| workspace.manage | Manage local workspaces | Space switcher → Spaces on this computer… | frontend/workspace-ui.js |
| workspace.remove | Request removal of a local space | Spaces on this computer → trash icon | frontend/workspace-ui.js |
| workspace.keep | Cancel workspace removal | Removal confirmation → Cancel | frontend/workspace-ui.js |
| workspace.confirm | Confirm local deletion | Removal confirmation → Delete space | frontend/workspace-ui.js |
| workspace.status | Open connection details | Sidebar footer → storage status | frontend/workspace-status.js |
| workspace.check-server-credentials | Verify a server address and password | Space menu → Connect to server… → Sign in to server | frontend/workspace-server-ui.js |
| workspace.server-backups | Manage server backups and restore a separate local copy | Space protection or Sync settings → Server backups… | frontend/workspace-backups.js |
| workspace.require-post-quantum | Require post-quantum key exchange for the current server | Connection details → Require for this server | frontend/workspace-status.js |
| workspace.status-dismiss | Close connection details | Details → Close or Escape | frontend/workspace-status.js |
| workspace.status-outside | Dismiss connection details with the pointer | Click outside connection details | frontend/workspace-status.js |
| workspace.extensions | Open extension manager | Settings → Extensions | frontend/extensions.js |
| workspace.open-extension | Open the built-in tag explorer | Tag Spectrum → Open | frontend/extensions.js |
| workspace.tag | View all notes sharing a tag | Tag explorer → tag button | frontend/extensions.js |
| workspace.open-tag-note | Open a note from the tag explorer | Tag explorer → note title | frontend/extensions.js |
| workspace.all-tags | Return to tag frequencies | Tag explorer → All tags | frontend/extensions.js |
| workspace.import | Install an extension manifest | Extensions → Install from JSON | frontend/extensions.js |
| workspace.apply-language | Activate a language pack | Extensions → language pack → Use language | frontend/extensions.js |
| workspace.update-pack | Replace an installed language pack | Extensions → language pack → Update… | frontend/extensions.js |
| workspace.remove-pack | Uninstall a language pack | Extensions → language pack → Remove | frontend/extensions.js |
| workspace.template | Export a language template | Extensions → Save language template… | frontend/extensions.js |
| workspace.back-extension | Return from an extension panel | Extension → All extensions | frontend/extensions.js |
