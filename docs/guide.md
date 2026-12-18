# Videron user guide

**English** · [Русский](guide.ru.md)

Videron gives every note a place on a map. Your first workspace opens on an empty canvas. Choose **Explore the demo** to open a separate space with example notes and a drawing. Use the space switcher in the upper left to return to your own workspace.

## Run Videron on Windows

A local Windows build produces `build/bin/Videron.exe`. To switch versions, close Videron and run the new executable. Windows needs the Microsoft Edge WebView2 Runtime. The editor, canvas, fonts, search and built-in extension are bundled with the app. You can work on notes offline. [Build the desktop app](../README.md#build-the-desktop-app)

Use **Settings → Language** to select English, Russian or an installed language pack. The setting takes effect immediately and is saved on this device. On first launch, open **Настройки → Язык** and select **English**.

On first launch, **Settings → Theme → Use system setting** follows the appearance of Windows or macOS. The map, editors and open dialogs update when the system switches themes. Choose **Light** or **Dark** to keep a fixed theme. Videron remembers this choice on this device across workspaces.

## Folders and notes

The sidebar shows notes inside their folders and grids. Click the arrow beside a folder to collapse its branch, or click its name to open it on the map. Use **Map / List** next to search to switch views for that folder. Drag the sidebar's right edge to resize it.

In **List**, tick a note and hold **Shift** while clicking another row to select a range. Move the end of the range with **Shift+↑/↓**. Use **Ctrl+Shift** (**⌘Shift** on Mac) while clicking to keep earlier selections. After deleting notes, **Ctrl+Z** (**⌘Z**) restores the notes and their selection. Save any quick drafts first. Undo cannot recover unsaved drafts.

### Folders on the map

Choose **Create ▾ → Folder…**, enter a name and click the folder icon to open it over the main map. Drag the window by its title to move it, or drop the title on the tab strip to open the folder as a tab.

- **Tiles** shows subfolders first. Each badge counts the notes and folders directly inside that subfolder. Choose **By name** or **Last modified**. Use **−** and **+** to switch between three sizes. Large tiles show previews. Folders where most notes are drawings start at this size.
- **Quick Look** lets you browse without opening the editor. Hover over a note in the folder, on the map or in the list and tap **Space**. Use **←** and **→** to browse, **Enter** to open and **Esc** to close. Notes protected by a separate password and notes with credential blocks show a lock in place of their contents.
- **Map** opens by default for folders with drawings on the folder background or grouped notes. Drag items to place them, drag the background to pan and scroll to zoom. **Arrange** lines up the notes and subfolder icons in this folder only. Pinned items, groups, drawings, grids and the layouts inside subfolders stay in place. Press **Ctrl+Z** (**⌘Z** on macOS) once to undo the arrangement.

Hovering over an item highlights its location in the sidebar and vice versa. Select a folder name in the path above the map to return to that folder.

In **Tiles**, **Ctrl+click** (**⌘+click** on macOS) the first tile, then **Shift+click** the last to select a range in the current sort order. Right-click a selected note and choose **Move to folder…** to move the selection. **To the main map** moves notes out of their folder.

Switching views or sorting tiles preserves your map layout. Videron remembers the view, sort order and icon size for each folder on this device.

To move a frame already grouped with notes, drag its edge onto the folder icon or drop it at a spot on the open canvas. The frame and its contents keep their relative positions. Drag the group onto a subfolder or back onto the main map to move it again. **Ctrl+Z** (**⌘Z** on macOS) undoes the entire move. Deleting a folder moves its contents up one level. If older notes share the same position, open the folder menu and choose **Separate overlapping notes**. Pinned notes and groups stay in place.

Inside a folder, **Add here** creates notes and subfolders, and **Add files…** copies files from your computer. You can also drop files directly onto the canvas. Python scripts, text, tables and images open in the corresponding editors. Other files appear as attachments with a **Save file…** button. Each file can be up to 16 MiB, with up to 32 MiB per batch.

### Import notes

Choose **Create ▾ → Import from Obsidian or files…** on the map, or use the same command in the space menu. Choose **Notes folder…** and select your whole Obsidian vault to copy its notes, subfolders and referenced local images. **ZIP or file…** accepts a zipped vault, a Notion **Markdown & CSV** export or individual Markdown, Excalidraw, CSV and TSV files. Supported Excalidraw shapes open as editable drawings, including drawings in previously imported Obsidian notes.

Review the counts of notes, folders and images, then choose **Add to map**. The map moves to the copies. Click **Import · source name** in the confirmation to see what arrived. Later, click that folder or a subfolder in the sidebar to reopen it. Links between notes become map connections, and CSV and TSV files open as data notes. **Ctrl+Z** (**⌘Z** on macOS) immediately after the import undoes the batch.

If an older import looks scattered, switch to **Tiles** to browse it. To change the map layout, right-click the folder in the sidebar and choose **Arrange on map**. Repeat inside any subfolder you want to tidy.

To take notes out of a folder, drag them onto the main map. You can also right-click the selection and choose **To the main map**. **Ctrl+Z** restores the original folder and positions.

### Export to Markdown or Obsidian

Open **Export to Markdown or ZIP…** in the space menu. **What to export** lets you choose the whole space or one area with its subfolders. To take just the imported notes back to Obsidian, open their folder first. Videron preselects it for export. Choose **Folder for Obsidian…**, select a destination and open the resulting folder as a vault in Obsidian. **Save ZIP…** packages the same files into an archive you can unpack on another computer.

Areas become folders. Map connections between exported notes appear in a linked-notes section. Embedded images are saved in `_attachments` and referenced by relative paths. Notes retain supported text formatting and tags. Data notes become fenced blocks. Canvas notes and drawings export their supported text, images and tables as Markdown, with no editable map or drawing layout.

File attachments are linked by their original names. Their exported copies in `_attachments` have an additional `.bin` extension. Use **Save file…** inside the note to save a copy under its original name.

Markdown and ZIP exports are unencrypted. An encrypted workspace requires explicit confirmation. The export excludes individually encrypted notes and the contents of credential blocks.

### Quick notes

Choose **Create ▾ → Quick note** on the map. To add another entry, hover over the bubble or select it. Click **+ Entry** to type, or the microphone beside it to dictate. Click **Save** or use **Ctrl+Enter** or **Ctrl+S** (**⌘Enter** or **⌘S** on Mac). The entry appears at the top. Zoom in and hover over the bubble to read the latest entry without opening the note.

If you quit with an unsaved entry still open, Videron asks whether to save it, continue editing, or discard it. Finish dictation before quitting.

Press **Esc** or click outside the entry to put a draft aside. Choose **Drafts** on the map or in the list to resume one. The number on the button counts unfinished entries in this space. You can also use **Resume draft** in the quick note. The trash button discards the draft.

Drafts stay in memory. Videron warns you about unfinished entries before quitting. Locking the app clears drafts, and leaving an encrypted space clears its drafts. In a note with its own password, **Esc** offers **Continue editing** or **Discard**. Save the entry before leaving the note or locking the app.

Offline dictation is available on Windows x64, macOS (Intel and Apple silicon), and Linux (x64 and ARM64). Choose a microphone and language under **Settings → Voice input**. **Real time**, the initial mode, previews words as you speak Russian or English. The preview can revise a word as you continue speaking. Click **Stop dictation** to review and edit the text, or **Save** to finish recognition and add the entry in one step.

For spelling and punctuation, choose **More accurate**. With the live preview model installed for the selected language, you can read the words while Whisper refines each phrase. If you already use Whisper, choose **Download live preview** in the same settings. **Faster** uses a smaller Whisper model. For bilingual notes, choose **Auto** and pause between languages. Automatic detection uses phrase-based Whisper transcription.

Videron shows the download size before installing the recognizer and models. On Windows x64, the initial real-time download is about 60 MB for Russian or 55 MB for English. A second language reuses the installed recognizer. Audio stays on the computer and dictation works offline. [Vosk speech models](https://alphacephei.com/vosk/models)

Open the note to format, move or delete an entry. Choose **Find entry** or press **Ctrl+F** (**⌘F** on Mac). **Enter** and **Shift+Enter** move between matches. From the map, the main search shows the matching entry’s excerpt and date. Select the result to open that entry.

## Data notes

Choose **Create ▾ → Python script** to keep a runnable script in the workspace. In an existing data note, choose **Python** as its format or insert a `.py` file into an empty note. **Run Python** (**Ctrl+Enter**, or **⌘Enter** on macOS) runs the current text with the Python 3 installed on this computer, using your account and home directory. The terminal displays output as it arrives and accepts replies to `input()`. **Stop** ends the run. Closing the editor also stops it. Opening, importing or syncing a note never starts its script.

Choose **Create ▾ → Data note** to create a note with a line editor. Type, paste text, or use **Insert file…**. When you insert a file into an empty note, its extension helps the editor select the format. Supported formats include JSON, JSON Lines, CSV, TSV, JavaScript, TypeScript, Python and SQL.

The **Lines** menu acts on the selected lines or, with no selection, the whole document. Sort in either direction, remove duplicate or empty lines, or trim whitespace. Removing duplicates keeps the first exact match. Sorting recognizes numbers in text, so `item2` comes before `item10`. **Ctrl+Z** undoes the whole operation, **Ctrl+F** opens find and replace, and **Ctrl+G** jumps to a line. On a Mac, use **⌘** for these editor shortcuts.

Use **Table** to open CSV or TSV, including data pasted into a plain text note. Videron looks for commas or tabs across several rows. If either delimiter could fit, you can choose one. **Text** returns to the source. In a narrow window, **More** holds the file and line commands.

Click a column heading to sort. Its arrow shows the direction. Click again or press **Enter** on the heading to reverse it. **Remove duplicates…** compares all columns by default. To compare a subset, choose **Selected columns** and mark the headings. For example, selecting city and date keeps the first row for each city–date pair in the current order, including that row’s other fields. Apply the operation to see how many rows were removed.

Turn off the first-row header if your file begins with data. The choice is saved per note. Double-click a cell or press **F2** to edit it. You can also start typing to replace the selected value. **Enter** saves and moves down, **Tab** moves across, **Shift+Enter** inserts a line break and **Esc** cancels the edit. Videron adds any missing separators and escapes quotes automatically.

With a cell selected, **Ctrl+C** copies its full value and **Ctrl+Arrow** moves to the edge of its row or column. Choose **Open in text** to see an existing field in the source. Undo edits, sorting or deduplication directly in the table with **Ctrl+Z** or **⌘Z**. **Esc** cancels an ongoing sort or import and keeps the editor open.

## Use the map

Press **F1** on the map for its controls. With the map focused, **+** and **−** change zoom, **0** returns to 100%, and **F** fits the map in the window. On macOS, shortcut hints show **⌘** for Command.

In an open note, **Ctrl+S** (**⌘S** on Mac) writes your current edits to local storage immediately. You can save a formula while the caret is still in its field. Autosave continues as you type.

### Tabs and navigation

- To copy a selection of text, an image or an attachment from a text note, drag it over another tab for half a second and drop it in the document. You can also drag a file from your computer into a text note. A quick note adds dropped text as its newest entry. A canvas accepts text or images. In a data note, use Text mode for dropped text. Undo the insertion with **Ctrl+Z** (**⌘Z** on macOS). For notes with a separate password, use manual copy and paste.
- Opening a note adds a tab. Click to switch or drag to reorder. When titles match, tabs show the folder names. Return to an unchanged note in the same session to resume at your previous position.
- **Back** and **Forward** retrace visits to notes, folders and views, including links you followed. Use the tab strip arrows, **Alt+← / →** (**⌘[ / ⌘]** on macOS) or the side buttons on your mouse.
- **Esc** leaves the editor and keeps the tab open. Click **×** to close the tab. **Ctrl+Shift+T** (**⌘⇧T** on macOS) restores the last closed tab in its original position.
- Press **F8** in a note for **Focus mode**. Move the pointer to the top edge of the window to reveal the tabs and tools temporarily. Press **F8** again or **Esc** to exit this mode.

### Create, read and link notes

- Choose **Create** (**Ctrl+N**) for text or **Create ▾ → Canvas note** (**Ctrl+Shift+N**) for a canvas. When a folder is open, both the shortcuts and the note types in **Create ▾** add notes there. Close the folder to create on the main map.
- Double-click a node or its visible title to open it, or drag either to move it. Right-click to pin the note or create a link. Pinned notes stay in position when linked notes pull toward each other.
- Turn on **View → Free layout** to hide link lines and stop automatic movement. Drag a note or a whole selection to place it, including pinned notes. Drop the selection inside an area to move the notes there, or on a grid to use the highlighted slots. Turning free layout off resumes automatic movement using the existing links.
- Right-click a note and choose **Appearance**, or select it and click the palette button. Set its shape, color and icon. Reset the color to inherit the area's color. The 288 SVG icons are searchable by English or Russian name. [Lucide](https://lucide.dev/license) · [Phosphor Duotone](https://github.com/phosphor-icons/core)
- Type the same tag, such as `#observation`, in two notes to link them. For a manual link, click two nodes with the chain tool. In a folder, the sidebar or the list, right-click a note and choose **Link to another note**. Find the other note by its title or folder name. The editor lists links and backlinks.
- Zoom in to 175% to read a note on the map. Use the card's arrows to browse excerpts, the pin to remember an excerpt, and the title to open the editor. Toggle **Read as you zoom** under **View**.
- Use the mouse wheel to zoom. **H** switches to panning, **V** switches back to selection and **F** fits the whole map to the window. Right-click an empty spot to create a note there.

In **Appearance → Shape size**, leave **By content** selected or choose **Manual** for a fixed diameter. A note in a narrow grid cell fits the available space and returns to its chosen size when you take it out. In the icon picker, choose the center, left or right position before picking an icon. **Edge badges** changes their size or hides them. The preview shows your choices together with the note’s lock or pin.

If you sync notes with individual passwords, update Videron on each computer before saving a custom diameter or edge badge on those notes. Clients through 0.50.0 only recognize shape, center icon and color in an encrypted note’s public appearance.

Choose the pencil in the lower-left map toolbar (**P**) to draw around notes. Use the pen for a freehand outline or drag out a rectangle or ellipse. Hold **Shift** for a square or circle. With **Text**, click where the caption should start and type. **Enter** adds a line, **Ctrl+Enter** finishes, and a double-click opens the caption for editing.

Click a drawing’s outline on the map to select it. Drag the outline to move it or a handle to resize it. Hold **Shift** while resizing a shape to keep its proportions. For a caption, drag a corner to change its font size. Open the color swatch and move over the palette to preview the result on the map. Click to keep the color or press **Esc** to restore it. **Glow** adds a halo. Box-select several drawings and press **Delete** to remove them together. One **Ctrl+Z** restores them in their original stacking order.

To move a frame, its caption and its notes together, use the selection arrow (**V**) and drag a box around them. You can also add or remove individual objects with **Shift**+click. Choose **Group** below the selection or press **Ctrl+G**. Drag the frame's outline, the caption or a member note to move the whole group. **Ctrl+Z** restores every member's position in one step. Choose **Ungroup** or press **Ctrl+Shift+G** to edit the objects separately. On macOS, use **⌘** for these shortcuts.

Grouping a note from a grid frees its seat. Undoing the grouping restores the seat if it is still available. Before grouping individually encrypted notes in a synced space, update Videron on each computer. Older clients cannot read group membership on a locked note.

### Routes, charts and search

- In an open note, **Ctrl+F** finds text and **Ctrl+H** opens replacement (**⌘F** and **⌥⌘F** on macOS). Use **Enter** or **Shift+Enter** in the find field to move between matches. The text and canvas editors support case, whole-word and regular-expression matching. In regex mode, use `$1`, `$2` and so on to reuse captured text in the replacement. **Replace all** is a single undo step. **Esc** closes the panel. Credential entries are excluded.
- Open **View → Routes**, create a route, and click the notes in presentation order. Reorder the stops and pick an excerpt for each. Save the route and press Play. **←** and **→** move between stops. **Esc** returns to your original map view.
- Choose **Progress from table…** in an area's menu, then pick a cell and a target. A value of 7 with a target of 10 fills 70% of the outline. Choose **Chart from table…** on a note to link it to a series. Hover over the note to see the chart. Both features read from tables in the current space, including calculated values.
- On the map, **Ctrl+K** opens search in the current workspace. With an empty query you see recently modified notes. Type a word or phrase to see the matching line, note type and area. An exact title comes first. Open **Filters** to search only titles, note contents or tags, or limit results by note type, area and pin status. Case sensitivity and JavaScript regular expressions are also available. **Clear** keeps the query.
- If a note has several matches, use the number beside its result to browse them. The arrows or **Alt+← / →** change the preview. Click **Open** or press **Enter** in the search field to jump to the displayed match.
- Hover over a result and choose **Show in folder** or **Show on map** to highlight just that note without opening the editor.
- If a plain text search finds nothing, choose **Create “…”** to use the query as a new note title. Check the destination below the title. A folder selected in **Filters** takes precedence over the current folder. Pressing **Enter** in the search field alone never creates a note.
- Choose **Highlight on map** to outline the matching notes in amber. Other notes remain visible and selectable. The folder header counts results in the folder and its subfolders. Open a highlighted bubble or a note marked with an amber dot in the sidebar to jump to the match, or click the search field to return to the results. **Esc** or the close button beside the count restores the original map position and zoom.
- **Ctrl+Shift+F** searches the space from the map or any note editor. In a text paragraph, **Ctrl+K** inserts a link. You can also use the magnifier at the top of the editor for workspace search. Click a result or press **Enter** to scroll to a match and briefly highlight it. This works in titles, paragraphs, code blocks, data notes and table cells in notes or on canvases. **Back to results** restores the query, filters and selected row.
- Search runs locally. Unlock an encrypted library or folder space to search its notes. Notes with their own password stay out of workspace results even while open in an editor. Locking the space closes its search.

### Organize folders

In the **Folders and notes** tree, **Ctrl+click** (**⌘+click** on macOS) toggles individual folders or notes. **Shift+click** selects the visible rows between two items. Drag selected notes onto a folder to move them together. **Delete** removes the selected rows. **Ctrl+Z** (**⌘Z** on macOS) undoes the batch.

- Existing freeform areas open as folders. Empty folders stay on the map and in the tree. Select a folder tile with the selection box and press **Delete** to move its contents up a level.
- Select folder icons, notes and drawings together with the selection box. Drag from an item to move the whole selection. Open the folder's **Map** to see its contents at their original positions. **Esc** cancels the drag and **Ctrl+Z** restores the selection's positions.
- Drag a folder onto another folder to nest it. Pause over a collapsed folder in the tree to reveal its contents. Drop on **Top level** to move it to the root. Use **…** to create a subfolder, rename the folder or delete it.
- Press **Delete** and confirm to remove selected notes from the map or list. After a move or deletion, click **Undo** in the notification or press **Ctrl+Z** on the map or in the list. Each open space remembers the 20 most recent moves and deletions in order. Restoring a note brings back its content, appearance and links in both directions.

### Grids and stage tracks

- For aligned rows, choose **Create ▾ → Grid…** on the map. Set the number of columns and rows (1–100 each) and click **Create grid**. You can leave the name blank. To put the grid at a particular spot, right-click there and choose **Create grid here…**. Drag notes onto a slot marker. The highlight previews the slots the group will occupy, taking occupied slots into account. Notes stay in their slots and retain their links. Drag the title to move the whole grid. An unnamed grid shows a small grip at the top when you hover over it or select an empty cell. In the area's list view, **Show on map** takes you to its slots.
- Double-click an empty slot to create a text note, or an occupied one to open its note. Inside a regular grid, dragging a note onto an occupied slot swaps the two. When space allows, a group retains its layout as it moves. Within the same stage of a track you can also swap two notes. **Ctrl+Z** undoes the whole move.
- To bring columns closer together, drag the grid's lower-right corner left. Drag up to bring rows closer or diagonally to adjust both. For precise values, hover over the grid and click the settings button at the top. **Grid spacing** accepts separate horizontal and vertical distances from 24 to 320 map units. **Esc** cancels the drag. **Ctrl+Z** restores the spacing and note positions.
- To free a slot, drag one or more notes beyond the grid or track and drop them in an empty part of the map. Notes leaving a nested grid go to the nearest freeform parent area or, if there is none, to the top level. **Esc** cancels the drag and **Ctrl+Z** restores the original slots. For a single note, you can also choose **Take out of grid**.
- In an existing stage track, double-click an empty slot to create a note at that stage. To move a note, choose **Stage** beside it in the area list, choose **Change stage…** from the note’s map menu, or drag it to the destination column. Full stages are marked in the chooser. Moving a note changes its position on the track. Its checklist and linked task status are independent. **Ctrl+Z** restores its previous slot.
- Drag a stage heading or the track's empty background to move the track with its notes. Hold **Shift** while dragging to draw a selection box. The sliders button beside the track title opens its settings on the map. Double-click a stage heading to focus its name field. Undo a move or a saved settings change with **Ctrl+Z**.
- Hover over a stage heading to reveal its six-dot handle. On a touchscreen, tap the heading first. Drag the handle and use the insertion line between columns to position the stage. Its notes move with it in their existing rows. **Esc** cancels the gesture, and **Ctrl+Z** restores the previous order after a drop.
- Hover between stage headings, or at either end of a track, and click **+** to insert a stage. Enter its name and press **Enter**. To remove a stage, right-click its heading and choose **Delete stage…**. Move its notes into another stage or onto the map beside the track. If the destination needs more rows, the panel shows the resulting row count before you confirm. Undo an insertion or restore a deleted stage and its notes with **Ctrl+Z**.
- To remove a whole grid or stage track, use the pointer tool and drag a selection box around it, starting on empty map space. Once the entire grid is outlined, press **Delete**. You can also select the grid by clicking its title or an empty slot. Its notes and links stay on the map. To remove those notes too, draw a new selection box around them and press **Delete** again. **Ctrl+Z** undoes each deletion in turn.

## Lists, tags and folder links

Use **Insert** to add a block at the caret. To place one between existing blocks, hover over the gap and click **+**. The first and last edges work too. To move a whole block, drag the six-dot handle on its left to the insertion line. You can also click the handle and choose **Move up** or **Move down**. One **Ctrl+Z** (**⌘Z** on Mac) restores its position.

Drag across consecutive paragraphs or list items to select text. To move it, press inside the selection and drag to the insertion caret, including between letters in a word. The move keeps text formatting. **Ctrl+Z** (or **⌘Z** on a Mac) undoes it in one step. You can also select several paragraphs and turn them into a list using the paragraph style menu.

To separate two sections of a text note, type `---` in its own paragraph and press **Enter**. A horizontal line appears and you can keep typing below it. To insert one in existing text, place the cursor where you want to split the paragraph and choose **Insert → Horizontal rule**. Click the line and press **Delete** to remove it.

Tags such as `#projects` are highlighted as you type. Click a tag to open another note with the same tag. If several notes match, choose one from the list beside the tag.

At the start of a paragraph, type `-`, `*` or `+` followed by a space for a bulleted list. For a numbered list, start with `1.` or `1)` and a space. **Enter** starts the next item. **Tab** nests the current item and **Shift+Tab** moves it up one level. Press **Enter** on an empty subitem to return to the parent list or on an empty top-level item to end the list.

Under **Library → Open tasks**, choose **New checklist** and type the first item. The list brings together unfinished checklist items and open tasks linked to ideas in this space. Select a row to jump to the original item and update it there. Notes protected with individual passwords stay out of this list.

In an existing note, select one or more paragraphs and choose **Checklist** on the toolbar. Choose it again to remove their checkboxes and keep the text. **Insert → Checklist item** adds a new item. Choose **Cancellable checklist item** if the item can also be cancelled. Canvas text areas have checklist controls on their floating toolbar.

Click the box beside an item to check it off and strike through the text. On a cancellable item, **Cancel** sets it aside and **Cancelled** reopens it. You can also start a checklist by typing `[ ]` followed by a space. **Enter** continues the list with an unchecked item. With the cursor in the item text, **Ctrl+Enter** (**⌘+Enter** on Mac) toggles completion.

In a text note with two or more tasks, the header shows your progress. It counts completed tasks out of the active total and lists cancelled tasks separately.

In a text note, choose **Insert → Link to folder** and choose a directory. If you select text first, it becomes the link label. You can also enter a full path with **Ctrl+K**. On a canvas use **… → Link to folder…**. Click a folder link to open it in your file manager. On a canvas you can drag the link into position.

## Code and JSON in text notes

Paste a JSON object or array into an empty paragraph. The editor recognizes it and highlights keys, strings, numbers and booleans. Click **Format JSON** to indent the block and add line breaks. If the JSON contains a syntax error, the command reports the line and column and moves the caret there.

Choose **Insert → Code block** to create a block at the caret or convert selected text in a paragraph to code. You can also paste a block fenced with triple backticks and a language name. Choose the syntax language or copy the code from the block header. **Ctrl+Enter** continues the note in a regular paragraph below the block. Space search includes the source code. The map takes its tags from the title and regular note content.

## Canvas notes and drawings

Choose **Draw** and drag to draw freehand. Choose **Draw** again to return to selection and drag a stroke by its ink. The arrow beside **Draw** opens shapes, lines and the eraser. To label a rectangle, diamond or ellipse, select it and choose **Caption**, double-click it or press **Enter**. The caption stays centered when the shape moves or changes size.

On a canvas, choose **Text**. Click to create a text area, or drag to set its initial size. When the text or an inserted image needs more room, the bottom edge grows downward. Drag the six-dot handle, an edge or the empty space below the text to move the whole area. Drag a corner to resize it. **Esc** returns to the canvas. With the area selected, press **Enter** or choose **Edit text** to resume at the previous caret position.

Click in the text to open the formatting toolbar above it. Text areas support headings, lists and subitems, links, images and code blocks. To change the area itself, select it and open **Style**. Set the background and border separately, or choose **Text only** for a transparent background and no border. Choose **Save as default** to apply this look to new text areas on all canvases in the project.

**Delete** removes the selected canvas objects. While editing a label, it deletes the character at the caret or the selected text. To remove the whole label, press **Esc**, then **Delete**. **Ctrl+Z** undoes the last action. **Ctrl+Shift+Z** or **Ctrl+Y** redoes it.

Arrange text, images, lines and shapes freely on the canvas. With the selection tool, drag an object directly to move it, including a text object. A single click in text places the caret. Drag across characters while editing to select them. Double-click a blank part of the canvas to add a new label. Paste images from the clipboard, insert a file, or drag one in. Space search includes canvas text and hashtags in that text link notes on the map.

- Drag a selection box or add objects with **Shift**-click. A left-to-right box selects only fully enclosed shapes. A right-to-left box also picks up shapes it touches. **Ctrl+G** groups the selection and **Ctrl+Shift+G** removes one level of grouping. Groups can be nested. Drag a member to move the group, a corner to resize it, or the top handle to rotate it. Hold **Shift** to rotate in 15° increments. **Ctrl**-click to select one object inside a group.
- Use the lock button or **Ctrl+Shift+L** to lock or unlock selected objects. Alignment guides help match centers and edges while moving them. Hold **Ctrl** during a drag to turn off snapping temporarily.
- Drag a line or arrow endpoint to reposition it. When it approaches a shape, attachment points appear. An attached endpoint follows its point when the shape moves or rotates. Drag the midpoint of a segment to bend it into a smooth curve through the pointer. You can reposition that point later. For an existing polyline, choose **Corners → Rounded corners** in the style panel. Drag once to create a straight line or click successive points to draw a polyline. Finish with a double-click or **Enter**. **Alt**-click an intermediate point to remove the bend. Hold **Shift** to constrain the direction in 15° steps.
- In the style panel, choose the roughness of the outline, stroke pattern, corner style, colors and hatching. New labels use Excalifont, a handwriting font that supports Cyrillic. A regular font and a monospace font are also available. The pen responds to stylus pressure. When you draw with a mouse, the stroke width varies with movement. The font and drawing engines are bundled and work offline. [Excalifont](https://github.com/excalidraw/excalidraw/tree/master/packages/excalidraw/fonts/Excalifont) · [Rough.js](https://github.com/rough-stuff/rough) · [perfect-freehand](https://github.com/steveruizok/perfect-freehand)

To draw in a text note, place the caret between words or paragraphs and choose **Insert → Drawing**. A drawing area appears with the pen selected. Clicking an existing drawing reveals its tools and lets you select an object immediately. Drag the lower-right corner to adjust width and height, or focus the corner and use the arrow keys. Click a paragraph to resume writing. **Esc** exits the area after the current action finishes. Changes save automatically. Inside the area, the mouse wheel scrolls the note and **Ctrl**+wheel zooms the drawing.

In both text notes and canvas notes, **Area and links** toggles the side panel. Videron remembers whether the panel is open.

Open **File** in the drawing toolbar to import or export an `.excalidraw` file. Supported objects include rectangles, diamonds, ellipses, lines, arrows, freehand strokes, text and embedded raster images. Group nesting, locks, attachments, pen pressure and font identifiers survive the round trip. Videron uses available local fonts to display each family and reports unsupported object types on import. [Excalidraw file format](https://docs.excalidraw.com/docs/codebase/json-schema)

## Floating tables

In a text note, place the caret in a paragraph and choose **Insert → Table**. The table appears in the text flow. Start typing in A1. On a canvas, choose **Table**. Drag its title or six-dot handle to move it and drag a corner to resize it. Choose **Edit cell** or press **Enter** with the table selected to return to its last active cell. **Ctrl+Z** (**⌘Z** on Mac) undoes a move in one step.

### Rows, columns and headers

Hover over the table and click the round handle below it to add a row, or the one on the right to add a column. Drag the handle farther to add several at once. To insert in the middle, right-click a row number or column letter and choose which side to insert on. Formulas and chart ranges follow the displaced cells.

Drag across row numbers or column letters to select several rows or columns. Alternatively, click the first heading and **Shift**-click the last. **Ctrl**-click adds or removes an individual row or column from the selection. Press **Delete**, or use the selection's context menu, to delete them. **Ctrl+Z** restores the entire group with its formulas. When ordinary cells are selected, **Delete** clears their contents.

Use **⋯** to hide the title, row numbers or column letters independently. The same menu lets you mark the first row or first column as headers. To mark a different row or column as headers, use a cell's context menu. With row numbers or column letters hidden, select a cell range and right-click inside it to delete the rows or columns it spans. Deleting every row or column leaves one empty row or column.

### Edit cells and fill series

**Ctrl+Arrow** (**⌘+Arrow** on Mac) moves to the end of a run of filled cells, or across a gap to the next entry. Hold **Shift** as well to extend the selection.

Select a cell and start typing. **Enter** commits the edit. **Tab** moves right and wraps to the start of the next row at the edge. **Shift+Tab** moves in reverse. Drag or use **Shift** to select a range. Pasting one copied value fills the selection. Relative references in copied formulas adjust to the new position. Paste multiple cells to insert data in rows and columns.

To extend a series, select its starting cells and drag the round dot at the corner of the selection. For example, `1`, `3` continues with `5`, `7`. The dates `31.01.2024` and `29.02.2024` continue with `31.03.2024`, `30.04.2024`. A single number repeats, and a single date advances by one day. With `2`, `4`, `8` the app recognizes doubling. It can also continue weekday names, months and numbered labels such as “Stage 01.” Relative references shift as formulas fill.

Drag in any direction. When you select several columns and drag down, each column continues its own series. For whole-row or whole-column selections, the fill handle appears in the header. Hatching previews the target cells. A tooltip beside the pointer shows the address and value of the last cell. Hold **Ctrl** to cycle through the selected values, using calculated results for formulas. Press or release **Ctrl** at any point during the drag. Drag beyond the bottom or right edge to create additional rows or columns. **Esc** cancels the fill. **Ctrl+Z** restores the table to its state before the fill.

### Formulas and charts

Start a formula with `=`. Click a cell or select a range to insert its reference. References in the formula and their cells share a highlight color. References can point to another table in the same note, even under a different paragraph. For example, `=B2*C2` multiplies two cells, `=SUM('Sales'::D2:D8)` totals a range in a neighboring table, and `=ROUND(AVERAGE(B2:B8),2)` rounds the average to two decimal places. Renaming a table updates its references.

Start typing a function name such as `=s`. Suggestions beneath the formula bar include descriptions and syntax. To browse all functions, click **Functions** or press **Shift+F3**. Click a suggestion, or use the arrow keys and press **Tab** or **Enter** to insert it. Inside the parentheses, clicking A1 and then B1 produces `=SUM(A1,B1)`. Dragging from A1 to B1 adds the range `A1:B1`. **Esc** closes the suggestions.

The supported functions are `SUM`, `AVERAGE`, `COUNT`, `MIN`, `MAX`, `ABS` and `ROUND`. Russian aliases such as `СУММ` and `СРЗНАЧ` also work. Use semicolons to separate arguments when entering numbers with a decimal comma, for example `=ROUND(1,45;1)`. A dollar sign (`$`) fixes a row or column when copying a formula. A table can have up to 500 rows and 52 columns.

Select a range to see its sum, average and numeric count below the table. Click one of the totals to insert the corresponding formula into an empty cell below the range. Use **Create chart** beside the totals to create a separate chart object on the canvas. Include headers and labels in the selection to show them on the chart. Hover for exact values and switch between line and bar charts. Changes to source values or formulas update the chart.

Tables and charts appear as images in exported `.excalidraw` files. The file also contains the formulas, cell contents and chart references so Videron can restore the editable objects on import.

## Content and storage

A note is made up of versioned blocks. Text supports paragraphs, headings, quotes, indentation, font styles, colors and hyperlinks. Insert images from a file, the clipboard or by dragging them in. An embedded drawing or table retains its size and editable contents, including shapes, cells and charts.

Click **+** beside the space name, enter a name and choose **Create**. The space lives in the local library by default. To store it separately, choose a folder, including one managed by a cloud drive. Select **Encrypt space** to protect that folder from its first write. To move an existing local space into a folder, choose **Spaces on this computer… → Move to folder…**.

The selected folder contains the document `Videron.space` and a hidden `.videron-sync` directory with its history. When using a cloud drive, sync the **entire folder**, including the hidden directory, on both computers. On the second computer, choose **Open from folder…**. If you encrypted the space, enter the same password. Its encryption covers the document, attachments and history. Links to other folders retain their paths.

Edits to different notes merge automatically, including after working offline. When two versions of the same note conflict, **Compare versions** shows your copy beside the copy from the shared space. The preview highlights changed passages. Select a side, then choose **Keep local version** or **Keep shared version**. The entire chosen note syncs to the other computers. If one side deleted the note, choosing that side requires **Delete note**.

Choose **Decide later** or press **Esc** to leave both versions available. You can finish typing and return with **Compare versions** on the map or in connection details, even after restarting Videron. If you switch spaces and come back in the same session, the comparison remembers the step and your provisional choices. After a restart or a new edit to either version, select the version again. For a note with its own password, unlock each preview separately to see the differences.

**Ctrl+Z** remembers recent edits separately for each note until you quit Videron. Return from another project to undo or redo in a text note, canvas, or data note. If another computer updated the note, Undo keeps changes it can distinguish from yours. It stops where the two edits overlap or their positions are ambiguous. Undo history stays on this computer in memory. Reopen a protected note with its usual unlock method to use its history.

**Sync with your own server.** Open **Space → Connect to server…** and enter your Videron Sync address and server password. Choose **Connect this space** to send the notes you already have. If the server already holds a project, choose **Connect this space… → Create and connect** to keep your notes in a separate project. On another computer choose the same server project and **Open project**. Videron chooses a working folder automatically. For an encrypted space, also enter its space password.

**Check an edit.** After editing a note, look for **Saved to server**. While offline, you can continue editing. Videron sends the pending changes when the connection returns. Click the status at the bottom of the sidebar for the server address and sync details. [Set up and connect to Videron Sync](server-setup.md)

**Reconnect when you open a space.** Reopening a linked space resumes sync after unlocking it if necessary. For manual connections, open **Sync settings…** and clear **Connect when this space opens**. The next time you open that space, use **Sync paused → Connect** to sync for the session. **Disconnect on this computer** removes this working copy’s saved connection. To stop another computer from syncing any project on the server, open [**Server devices…**](server-setup.md#manage-devices) in the same settings.

On Windows, the local library normally lives at `%APPDATA%\Videron\workspace.json`. For spaces stored in separate folders, the library keeps the names, paths and encryption status. To remove a working copy from the list on one computer, choose **Spaces on this computer… → Remove from list**. Its files stay in their folder. The optional **Also delete the working copy from this folder** checkbox removes the notes and history from disk. The project remains on the Videron server.

Videron writes a snapshot to a temporary file, then replaces the previous version after a successful write. Closing the window normally waits for pending changes to save. Libraries with configurable spaces use schema version 3. Videron also reads schemas 1 and 2. Embedded images increase file size and memory use.

### Server backups

Open the connected space and choose **Settings → Space protection → Server backups…**. You can also reach the list from **Sync settings… → Server backups…**. Each row shows the date, time, size, source and encryption status. If prompted to update, install a server build that supports backups.

**Restore without overwriting your work**

1. Choose **Restore…** beside the version you want.
2. Keep the suggested name with the backup date or enter a new, unused name.
3. Choose **Create and open**. Videron opens a separate space on this computer with sync off. The original working copy and server project stay unchanged.

The new space includes the revision history up to that backup. An encrypted copy keeps the same space password. An unencrypted copy stays unencrypted.

**Create and keep backups**

Before a major edit, wait for **Saved to server**, then choose **Create backup**. If sync is paused, reconnect first. The server also checks for changes every 15 minutes. After the first backup, it saves a new one automatically only if the project changed and at least 24 hours have passed since the last automatic or manual backup.

**Backups to keep** defaults to **3** per project. Choose **1–30** and click **Save**. Both kinds share the same limit. At capacity, each new backup replaces the oldest, even if you made it manually. If lowering the limit or creating a manual backup would remove copies, Videron asks you to confirm. Removal is permanent.

**Delete from server…** also deletes that project's automatic and manual backups. [Maintenance archives](server-setup.md#managed-backups) are separate and do not count toward the limit. Keep a copy on another disk in case the server drive fails.

## Encryption

**Protect one note.** Use **Set password** in the note header or right-click the note on the map and choose **Set note password…**. Edits are saved encrypted while the note is open. The header shows **Unlocked**. Its menu offers **Lock note now**, which saves your edits and ends access, and **Remove note password…**, which asks for the current password.

**Store logins and passwords.** In a text note, choose **Insert → Logins and passwords**. If the note needs its own password, Videron asks you to set one before entering account details. Fill in the resource, login and password. Choose **Add account** for another row. Once you have two accounts, you can filter by resource, login or a word from each. With focus in the block, **Ctrl+F** (**⌘F** on macOS) opens its search. In the search field, **Enter** goes to the first match and **Esc** clears the filter.

Click the copy icon beside **Login** or **Password** to copy just that value. The icon briefly changes to a check mark when the copy succeeds. **Login:password** copies both values together. The eye reveals the password. Workspace search and **Copy for AI** exclude these entries. Remove the credential blocks first if you want to turn off note encryption. Update all clients sharing the note before using credential blocks.

Under **Ask for the password again**, choose **Next time I open this note**, **5**, **15** or **60 min**, or **When I leave this space**. A fixed interval starts when you unlock the note, including while you type. When it expires, Videron saves and locks it. Switching spaces, locking Videron or quitting also ends access. Videron remembers the last choice you successfully unlocked with on this device.

Videron encrypts the title, text, searchable copy, tags, code, drawings, tables and attachments in the file. The map shows an **Encrypted note** node. Its shape, icon and color stay visible when you encrypt it. Right-click the node and choose **Appearance** to change them while it is locked. Notes encrypted in older versions keep their previous style private until you choose a visible style.

Set a note's title in the editor. The map, sidebar and tabs show that title while the note is unlocked. A locked note shows a textured placeholder. The title is encrypted with the note. Older versions could store a separate map label in readable form. The next time you unlock and save such a note, Videron moves that label inside the encrypted record and keeps the title you set in the editor.

Videron stores the visible appearance with the map, alongside the node’s position, folder, pin, manual links, timestamps and open count. Space search and extensions exclude the note's protected contents. A note password protects versions saved while it is enabled. Earlier plaintext versions remain readable in the history until you encrypt the space. After that, the space password alone unlocks those earlier versions. Versions saved with a note password still require it as well.

**Protect an existing space.** Open **Settings → Space protection → Encrypt space…**. Enter and confirm a space password, then choose **Encrypt**.

- If the space lives in the local library, Videron moves just that space to its own encrypted folder on this computer. **Set library password** protects the library itself, including all spaces still inside it, the list of linked folders and installed extensions.
- If the space already has a folder, Videron encrypts the map, notes, attachments and full revision history in place. **Create encrypted copy…** starts a separate history in another folder and leaves the original and its server project unchanged.
- For a linked project, update Videron Sync and the app on each computer first. Stay connected until Videron confirms that it has encrypted the local and server histories. On each other computer, choose **Enter space password…** in **Sync settings…**. Until then its local copy retains its previous protection. Videron encrypts offline edits and compares versions when sync resumes.

Before you confirm, check how many backups Videron Sync found. It also encrypts this project in matching [server backups](#server-backups) and configured [maintenance archives](server-setup.md#managed-backups). Keep the space password for recovery. Exports, third-party backups outside the managed folder and copies on disconnected servers keep their previous protection.

If the connection drops before confirmation, keep the new password, reconnect and check sync. If Videron asks you to finish cleanup, reopen the space.

**Auto-lock.** Under **Settings → Auto-lock**, select an idle interval in minutes or **No idle timer** (the default). Input restarts the idle timer. **Lock now** ends access immediately. Locking Windows also covers protected content and saves pending edits before releasing keys, even with the idle timer off. If both the library and a note have passwords, you enter each one to return to the note.

Use a long, unique passphrase and store it in your password manager. Recovering access requires the password. The desktop app encrypts data with AES-256-GCM and derives the key with Argon2id using 64 MiB of memory, three passes and four threads. Each new password setup receives a random salt and each write uses a fresh random nonce. [Argon2id parameters in RFC 9106](https://www.rfc-editor.org/rfc/rfc9106.html#section-4)

### Touch ID on macOS

On a Mac with Touch ID set up, enter the password for a protected note, space or library and select **Use Touch ID on this Mac**. Next time, choose **Unlock with Touch ID** in that item's unlock dialog. Each item has its own setting. Choose **Turn off Touch ID on this Mac** in the dialog to clear it.

Videron saves an encrypted copy of the derived unlock key, protected by the Secure Enclave and the fingerprints enrolled on that Mac. Set up Touch ID again using your Videron password if you change the enrolled fingerprints or move to another Mac.

### Saved access on macOS

When opening a protected note, space or library with its password, you can select **Remember access on this Mac**. Next time choose **Open with saved key** in the unlock dialog. This setting starts off for each item. Choose **Forget saved key** in the same dialog to remove saved access.

The macOS login keychain encrypts the derived unlock key and controls which app can read it. Videron keeps no copy of the original password for this feature. Someone who can use Videron in your unlocked Mac account can open any item you chose to remember. The key stays on this Mac, and an app update may require you to enable saved access again with your password. [macOS Keychain access controls](https://developer.apple.com/documentation/security/access-control-lists)

## AI agents and notes

Open the idea you want to share and click **AI** in the note editor. You can also right-click the note on the map.

**Paste a snapshot into a chat.** Choose **Copy for AI** and paste into the conversation. The Markdown includes headings, nested checklists, code with its language and the full contents of data notes. Each drawing describes the positions of shapes, paths, labels and arrow connections. Tables include cell addresses, formulas and their calculated values. Charts identify their source table and range.

Rich paste can also carry embedded images and drawing previews. A chat that accepts only plain text receives image captions and drawing geometry. Attach the original image separately if the agent needs to inspect its pixels. Copying an individually encrypted note requires opening it with its password first. The system clipboard then contains the readable copy.

**Register an existing agent once.** In **Settings → External agents → Add agent…**, enter a name you will recognize, such as “Codex on my laptop”. Choose **Add and copy configuration**. In that local MCP client’s settings, add the generated `videron` entry under `mcpServers`. If the client uses another format, transfer the command, arguments and environment variables. Replace any temporary Videron configuration from an earlier version. Reload the client’s MCP settings if needed. Keep the configuration private and register each client separately. Registrations belong to this computer.

**Share one idea.** With Videron open and unlocked, choose **AI → Share with agent…** on the note, select the registered client and choose **Read** or **Manage tasks**. Ask the agent to read the shared note. **Read** lets it read the idea and list its linked tasks. **Manage tasks** also lets it create and update those tasks. Other notes, including notes reached through ordinary links or tags, stay private. For an individually password-protected idea, unlock it and use **Copy for AI**.

The note header shows the client’s name and rights. Click the **×** beside its name, or choose **Stop sharing** in the agent dialog, to end access. One idea can be shared at a time. Switching spaces, locking Videron or closing the app also ends access. To share again, choose the client and rights on the desired note. The client keeps its configuration.

If you move or rename the Videron executable, open **Settings → External agents** in the new location. Click the copy button beside your client and replace its MCP configuration to update the executable path. Choose **Forget** to remove a client’s registration and end its access.

MCP clients can discover the tools with `tools/list` before a note is shared. To read shared content, call `read_idea` or `list_tasks`. When a result includes a `nextOffset`, pass it as `offset` together with the returned `scope` to fetch the next page. For `create_tasks` or `update_task`, pass the `scope` from `read_idea` for the current grant.

Each task is a separate note. Use space encryption to protect the idea and all its task notes together.

**Start an agent from the note.** Install and sign in to the ACP-compatible agent or adapter you want to use on this computer. Choose **AI → Run an agent…** on the note. Videron includes launch profiles for OpenCode (`opencode acp`), Qwen Code (`qwen --acp`), Claude Agent ACP (`claude-agent-acp`) and Codex ACP (`codex-acp`). For another adapter, enter its executable and arguments. Model selection, accounts and local inference are configured in the adapter.

Choose the working folder explicitly if the agent should implement the idea in an existing project. With the folder left empty, the agent starts in a temporary directory that is removed when the run ends. The selected folder is the process's working directory. Its access to files and network follows the installed adapter's own permissions. Enter an instruction such as “Split this idea into tasks, implement the first in the selected project and record how you tested it.” Start the run and respond to any permission requests from the adapter in Videron.

A run starts a fresh conversation by default. If the adapter supports resuming, **Continue the previous conversation in its working folder** reopens the last conversation for the same idea, adapter profile, folder and access level.

With task management enabled, the agent can create a separate note for each task. **Idea tasks** lists open work first and groups completed and cancelled tasks under **Closed**. Open a task to read its result, change **Task status** or return to its idea. The completed count excludes cancellations. When tasks have different weights, **By effort** also shows how much of the estimated work is done. Adding work can lower that percentage.

Zoom in on a task to read its status on the map, even if its description is empty. For an external agent, an in-progress task pulses for 30 seconds after its latest successful tool call. The task keeps its status when the pulse stops. A finished task turns green. The area containing the idea shows progress weighted by effort.

## Extensions

**English** · [Русский](guide.ru.md#расширения)

### Language packs

Choose **Settings → Extensions → Install from JSON**, select a language pack, then click **Use language** beside its name. The language also appears in **Settings → Language**. To install a revised translation, click **Update…** on the pack. Removing the active pack switches the interface to English.

To create a translation, choose **Save language template…** in Extensions. The template is bundled with Videron and is also available [in the repository](../frontend/languages/template.json). Give it a unique `id`, set `name` to the name readers will recognize in their language, and set `locale` to a language tag such as `fr` or `pt-BR`. Keep the English keys in `messages` and translate the values. Keep named placeholders such as `{total}`, the `$` placeholders in code-editor messages, and any leading or trailing spaces. You can omit a key to use the English label. A small pack can start with just two entries.

```json
{
  "apiVersion": 1,
  "type": "language",
  "id": "community.fr",
  "name": "Français",
  "locale": "fr",
  "messages": {
    "New note": "Nouvelle note",
    "{done} of {total} done": "Terminé : {done} sur {total}"
  }
}
```

Language packs contain text and work offline. They are stored in the local library and covered by its encryption. When a custom language is selected, the first password prompt after a restart or lock uses English until the library is unlocked. Your own notes and names stay as written.

### Custom views

Open **Settings → Extensions → Tag spectrum** and select a tag to see its notes. Click a note in the list to open it.

You can import a custom view through the same window. Save this manifest as a `.json` file and choose it in the import dialog to display the number of notes exposed to the extension in the current space.

```json
{
  "apiVersion": 1,
  "id": "example.note-count",
  "name": "Note count",
  "description": "Shows how many notes are available in the active space.",
  "html": "<style>body{font:18px system-ui;color:#ededed;background:#171717}</style><p id='value'></p><script>addEventListener('message', e => { if (e.source === parent && e.data.type === 'videron:data') document.getElementById('value').textContent = 'Notes in this space: ' + e.data.notes.length }); parent.postMessage({type:'videron:ready'}, '*')</script>"
}
```

Views run in a separate, sandboxed iframe with a Content Security Policy. Use the `language` field in `videron:data` to choose labels for your own view. The built-in Tag spectrum uses the app's translations.

| Message | Direction | Purpose |
| --- | --- | --- |
| `videron:ready` | Extension → app | Request the current space's data. |
| `videron:data` | App → extension | Delivers `apiVersion`, the active language tag (such as `ru`, `en` or `fr-CA`), and the `notes` and `areas` arrays. The language tag is in `language`. |
| `videron:open-note` | Extension → app | Open the note with the supplied `id`. |

A note record contains `id`, `title`, `type` (`text`, `canvas` or `data`), `appearance` (shape, icon and color), `tags`, `areaId`, `pinned`, `opens`, `x`, `y`, `weight` and `links`. The `links` array holds manual links. Compare `tags` to reconstruct tag links. An area record contains `id`, `parentId`, `name` and `color`.

### Note and workspace commands

For example, you can add a meeting action and its owner to the end of a note. Import the example JSON through **Settings → Extensions → Install from JSON**, then right-click a text note on the map, in the list or in the sidebar and choose **Add a meeting follow-up**. When several commands are available, open **Extension commands…** to see them. Review the requested access, enter the next step and click **Add to note**. [Meeting follow-up example](examples/meeting-follow-up.json)

To keep a daily journal, install the daily note example. Right-click an empty spot on the map and choose **Open today's note**. It opens today’s entry or creates one with the `#daily` tag. Workspace commands are also available in Extensions. [Daily note example](examples/daily-note.json)

Each example comes in English and Russian. To switch the language of its menu commands, remove the installed example in **Extensions** and install the file linked in the other guide. Notes you created with it stay in your space. [Russian examples](guide.ru.md#команды-для-заметок-и-пространства)

Add a `commands` array to a view manifest to register actions. Each entry has a unique `id`, a menu `title` and a `scope`. Use `note` for actions on a selected note, or `workspace` for actions in the active space. A note command may set `noteTypes` to any combination of `text`, `canvas` and `data` to appear only on those types.

Declare the methods your extension uses in `permissions`. Videron asks for access each time the extension opens and names the selected note when applicable. A view opened from Extensions can see map metadata and request permission to create notes. Launching a note command also lets the user share that note’s text or allow new paragraphs. Individually password-protected notes stay private.

| Method | Parameters | What it does |
| --- | --- | --- |
| `notes.read` | `{}` | Reads the selected note’s text and returns `{id, title, type, text}`. |
| `notes.append` | `{text}` | Adds plain text at the end of the selected text note. |
| `notes.create` | `{title, text?}` | Creates a text note in the active space and returns `{id}`. |

Every view has access to the built-in JavaScript SDK. Call `videron.start({onData, onCommand, onTheme})` with the callbacks your view uses. The example calls `await videron.notes.append(text)` when the user clicks its button. Other methods include `await videron.notes.read()`, `await videron.notes.create(title, text)` and `videron.openNote(id)`. Workspace commands can request creation. Reading and appending require a note command.

For direct messaging, the iframe sends `videron:ready` on startup. On a command launch, the app sends `videron:data` followed by `{type:"videron:command", id, noteId}`. Here `id` identifies the command and `noteId` is the selected note’s ID, or `null` for workspace commands. To call a method, send `{type:"videron:request", requestId, method, params}` to `parent` with `postMessage`. Give each request a unique string ID. Listen for messages from `parent` with `type:"videron:response"` and the same `requestId`. A successful response contains `result`, and a failed response contains an `error` string. The app chooses the target note from the user’s selection.

## Build from source

The desktop app uses Go with Wails 2 and a JavaScript interface with Canvas 2D. Go embeds the static `frontend/` files in the executable. Install the Go version specified in `go.mod`, then run the following command from the project root.

```sh
go run github.com/wailsapp/wails/v2/cmd/wails@v2.17.1 build -s -skipbindings -trimpath
```

For a browser preview, run `python -m http.server 8745 --bind 127.0.0.1 --directory frontend` and open `http://127.0.0.1:8745`. In the preview, data is kept in the browser's local storage. Run `node --test` with Node.js 22 or later for the formula, chart and drawing-format tests.

For browser interaction tests, run `npm ci` and `npm run browsers` once in `tools/ui-check`, then run `npm test` there. The tests open temporary Chromium and WebKit profiles with sample notes.

Run `npm run check:regressions` to check quick notes, folders, navigation and editing in both themes. For individual catalog runs, pass `--theme dark` or `--theme light` to `npm run check:flows` after the `--` separator.

Run `npm run review` in the same directory for the interaction catalog. It exercises workflows in isolated browser profiles and runs the selected Go integration tests against temporary libraries and local servers. Open `output/qa/Videron-QA.html` from the project root to filter actions and workflows, inspect their expected results and see which environments actually ran them. On Windows it also tests an encrypted note in a separate WebView2 desktop instance, using a temporary profile and an in-memory clipboard. Each run saves its own JSON results. To repeat one workflow, use `npm run check:flows -- --area map --case map.list-range --engine webkit`.

For the Windows shell checks, run `npm run review -- --windows-shell` from an interactive Windows session. Videron copies a synthetic login and password through its desktop UI. A separate process checks the system clipboard. The folder workflow selects a temporary directory in the Windows picker, reopens the saved note, follows its link and verifies the exact directory and marker file in Explorer.

When extending the catalog, record how to reach the control, then write a sequence and its expected state before running it. Vary selection, focus, input method and operation order. Include a neighbouring object that should survive, one undo step and a reopen when persistence matters. Keep a reproduced failure as a scenario and run it against both the affected revision and the fix.

To build the desktop client for another operating system, follow the platform-specific setup instructions for its compiler and WebView. [Wails environment setup](https://v2.wails.io/docs/gettingstarted/installation/)
