# Приёмочные цепочки

206 сценариев из прежнего каталога. Сохраняются исходные шаги и ожидаемые результаты. Наличие сценария не означает его прохождение.

## board.canvas-resize-center

board.pan, board.select, board.label · medium

1. Select a shape near the center, zoom in, then pan slightly. Narrow the window and reopen the shape caption.
2. Widen the window and check the same region and zoom.

**Ожидается**  Resizing preserves the world point at the center and the chosen zoom. The shape stays in view and editable without using Fit.

## board.canvas-ink-ux

board.draw, board.move, board.stroke, board.undo · high

1. Make a freehand stroke on a blank canvas and leave the drawing tool. Drag the stroke to a new position, then change its color.
2. Undo the color change and the move separately. Reopen the canvas.

**Ожидается**  The original stroke can be moved by its ink. Editing it preserves its geometry and undo restores its color and original position in both themes.

## board.canvas-add-ux

board.text-frame, board.draw, board.rect, board.select · high

1. Open an empty canvas and add text, a drawing and a table using the visible tools.
2. Switch out of drawing, choose a shape from the keyboard, and repeat in a narrow window.

**Ожидается**  The three primary creation tools are identifiable by their captions, and the drawing choices remain reachable in either theme.

## board.canvas-text-ux

board.text-frame, board.select, board.move, board.undo · high

1. Create a text area and type. Move it, return to its text and continue editing.
2. Use the keyboard to resume editing and verify the selection and text in both themes.

**Ожидается**  Moving the frame preserves its content. Clicking or using the edit command returns to the editor without creating an extra object.

## board.canvas-table-ux

board.select, board.move, board.undo, board.redo · high

1. Edit a formula, move the table, and return to the last working cell.
2. Use keyboard controls to resume the edit. Undo the move and reopen the note.

**Ожидается**  Moving preserves the cells and current draft. Keyboard focus can return to the working cell in either theme.

## board.canvas-caption-ux

board.rect, board.label, board.move, board.lock, board.undo · medium

1. Move a rectangle and use its visible caption action. Write a label, return to the canvas, then move and undo.
2. Lock the shape, then unlock and resume editing after reopening. Repeat in the other theme.

**Ожидается**  The caption travels with its shape, undoing the move keeps its text, and a locked shape does not offer a caption edit.

## board.image-delete

board.select, board.extend, board.delete, board.undo, board.redo · high

1. Select the first of two raster images and Shift-click the second.
2. Delete both, undo once, then redo.

**Ожидается**  Both images disappear together, undo restores both original image objects, and redo leaves only the unrelated shape.

## board.locked-group

board.all, board.delete, board.undo, board.lock · high

1. Open a board with a two-shape group containing one locked member and an ungrouped shape.
2. Focus the stage, press Ctrl+A and Delete, then undo.

**Ожидается**  The ungrouped shape alone disappears. The locked group stays complete, and undo restores the free shape.

## board.nested-group

board.select, board.extend, board.group, board.ungroup, board.move · high

1. Select two separate shapes and group them. Add a third shape to create an outer group.
2. Ungroup once, deselect and click the first shape. Tap the right arrow.

**Ожидается**  Only the two members of the original inner group move; the third stays at its original position.

## board.layer-history

board.select, board.back, board.front, board.undo, board.redo · medium

1. With shapes A, B and C in that order, select B and bring it to the front.
2. Undo, redo, then send the same shape to the back.

**Ожидается**  Layer order is A,C,B after bringing forward, A,B,C after undo, A,C,B after redo and B,A,C after sending back. Contents stay intact.

## board.caption-delete

board.select, board.label, board.escape, board.delete, board.undo · high

1. Enter the caption of a rectangle, select its final character and press Delete.
2. Press Escape, then Delete on the stage and undo once.

**Ожидается**  The first Delete edits just the caption. The second removes the shape. Undo restores that shape with its edited caption and leaves its neighbour alone.

## board.duplicate-history

board.select, board.duplicate, board.nudge, board.undo, board.redo · medium

1. Duplicate one shape, nudge the new selection, close and reopen the canvas, then undo twice.
2. Close and reopen the canvas again and redo both operations.

**Ожидается**  Undo and redo both survive reopening. Undo restores the nudge and then removes the duplicate. Redo recreates exactly one duplicate at its moved position. The original stays in place.

## board.disjoint-rows

board.axes, board.delete-axes, board.undo · high

1. Select the first and third row headers in a four-row table, leaving the second unselected.
2. Press Delete, then undo once.

**Ожидается**  Only the second and fourth original rows survive the deletion, in order. Undo restores all four and their distinct cell values.

## board.delete-last-axis

board.axes, board.delete-axes, board.undo · high

1. Select every column header of a populated table, then press Delete.
2. Undo the deletion.

**Ожидается**  One empty column remains with the original row count. Undo restores all columns, their order and their contents.

## board.clear-range

board.cell, board.range, board.clear, board.undo · high

1. Select A1:B2 in a three-by-three table containing nine distinct values.
2. Clear the contents and undo once.

**Ожидается**  The grid stays three by three and the five unselected values stay unchanged. Undo restores all four cleared values.

## board.tab-cancel

board.cell, board.edit, board.tab, board.cancel-cell, board.accept · medium

1. Edit the rightmost cell of the first row, type a new value and press Tab.
2. Start another edit in the new position, type a draft and press Escape. Return with Shift+Tab.

**Ожидается**  The first change is committed, the draft in the first cell of the second row is discarded, and the final selection is back at the edited cell.

## board.formula-picks

board.cell, board.fx, board.reference, board.accept, board.undo · high

1. In a blank cell type =SUM(. Click the cells containing 2 and 5 in succession.
2. Close the function, commit, then undo.

**Ожидается**  The inserted references are separate arguments, the result is 7, and undo restores only the formula cell to blank.

## board.cross-rename

board.cell, board.edit, board.rename, board.accept, board.undo · high

1. Create two tables with a formula in Totals pointing to the input cell of Prices.
2. Rename Prices to New prices; inspect both displayed value and reference in the formula field. Undo.

**Ожидается**  The computed result stays the same after the rename. The formula names New prices, and undo restores the old table name and original working formula.

## board.insert-dependency

board.insert-col, board.cell, board.edit, board.undo · high

1. In a table with A1=4, B1=5, C1 = A1+B1, insert a column to the left of B.
2. Inspect the moved formula and undo.

**Ожидается**  The new B is blank, the old B moves to C, and D still evaluates to 9 by referring to A and C. Undo restores the original layout.

## board.chart-update

board.cell, board.range, board.chart, board.chart-type, board.edit, board.accept, board.undo · high

1. Make a chart from two numeric values, switch its type and change one source value.
2. Inspect the plotted data, then undo the cell edit.

**Ожидается**  The chart keeps the chosen type, updates to the new source value and returns to its original data on undo; the source table is still present.

## board.minimal-table

board.name, board.numbers, board.letters, board.header, board.cell, board.edit · medium

1. Hide the table name, row numbers and column letters, and mark the first row as headers.
2. Edit a cell, close the note and reopen it.

**Ожидается**  All three decorative elements remain hidden. The marked row, saved data and ability to select cells survive reopening.

## board.autofill-cancel

board.range, board.series, board.cancel-fill, board.cycle, board.undo · high

1. Select seed values 1 and 3, drag the handle through the fourth cell and press Escape before releasing.
2. Repeat while holding Ctrl and release over the fourth cell. Undo.

**Ожидается**  Cancel leaves the targets empty. Holding Ctrl produces 1,3,1,3; undo clears only the filled cells.

## board.sum-neighbour

board.range, board.sum, board.cell, board.undo · medium

1. Select two numeric cells in a column whose next cell is already occupied.
2. Inspect the Sum action and use it if enabled. Undo any insertion.

**Ожидается**  The displayed total equals the two selected values. The existing value beneath them is never overwritten.

## board.inline-reopen

board.inline-focus, board.insert-table, board.cell, board.edit, board.accept · high

1. Activate a drawing embedded between two text paragraphs. Change a numeric cell and commit.
2. Close the note and reopen it through the sidebar.

**Ожидается**  The updated cell and enclosing drawing persist. Both neighbouring paragraphs still contain their original text.

## board.polyline-bend

board.polyline, board.bend, board.unbend, board.undo · medium

1. Draw a three-vertex line. Drag one segment midpoint out to create a curve, then Alt-click the new vertex.
2. Undo that removal.

**Ожидается**  Removing the extra vertex preserves the original endpoints and undo restores the bend.

## board.chart-interchange

board.chart, board.export, board.import, board.chart-read · high

1. Export a drawing containing a table formula and a chart, then import it into an empty test note.
2. Change the imported input value and inspect the imported chart.

**Ожидается**  The formula still calculates and the imported chart reads the imported table. The original note does not change.

## board.frame-default

board.text-frame, board.text-only, board.save-look, board.fit · medium

1. Give a canvas text area the Text only appearance and save it as the default.
2. Open another canvas in the same project, create a second text area, type in it and fit the view.

**Ожидается**  Both areas show their text without a fill or border, including after leaving edit mode; the new canvas uses the saved appearance.

## board.dock-focus

board.select, board.duplicate, board.zoom, board.undo, board.back, board.front, board.label · high

1. Click Duplicate on a selected shape, click Zoom in and immediately undo with the keyboard.
2. Navigate using Tab from Send to back to Bring to front. Activate it with Enter and check where keyboard focus remains.
3. Edit a shape caption, type new text and undo from the text field.

**Ожидается**  Undo removes just the new copy after changing zoom. Keyboard activation leaves focus on the layer button, and undo in the caption restores its text with the shape still present.

## board.style-history

board.select, board.roughness, board.fill, board.undo, board.redo · medium

1. Select a filled rectangle, open Object style and click Sketchy outline. Click No fill.
2. Use Ctrl+Z and redo before clicking the stage again.

**Ожидается**  Undo restores only the rectangle fill and keeps the sketchy outline; redo removes the fill again. Its neighbour is untouched.

## board.sketch-marquee

board.rect, board.diamond, board.ellipse, board.line, board.draw, board.erase, board.marquee, board.crossing, board.delete, board.undo · high

1. Draw a rectangle, diamond, ellipse, line and pen mark in separate places. Erase the pen mark.
2. Drag a left-to-right selection box over half of the rectangle and press Delete. Reverse the same box from right to left, delete and undo.

**Ожидается**  Only the pen mark disappears when erased. The partial left-to-right box cannot remove the rectangle. The reverse box removes only the touched rectangle; undo restores it in the original layer order.

## board.grow-function

board.grow-row, board.grow-col, board.cell, board.jump, board.functions, board.suggest, board.accept, board.undo · medium

1. Open a table with A1=2, A2=3 and a gap in A3. Append a row and a column using the edge buttons.
2. Use Ctrl+Down from A1 to reach the end of the filled run. In the new bottom-right cell browse functions, then type =s, accept SUM and enter A1:A2. Commit and undo.

**Ожидается**  The table grows from four rows and three columns to five rows and four columns. Navigation stops at A2. The formula yields 5. Undo removes just the formula and preserves both the size and input data.

## board.bound-arrow-drag

board.arrow, board.bind, board.select, board.move, board.undo, board.redo · high

1. Join the facing midpoints of two rectangles with the Arrow tool.
2. Drag the right rectangle diagonally while the left rectangle stays in place. Undo once and redo, then close and reopen the canvas.

**Ожидается**  The left endpoint remains attached to the stationary rectangle; the right endpoint follows the moving rectangle on both axes. Undo restores the original endpoint positions, redo restores the move, and both bindings survive reopening.

## board.remove-related-inline-table

board.cell, board.remove-table, board.undo, board.redo · high

1. Open a text note with paragraphs, an input table and a separate summary table referencing it.
2. Remove the input table using its Table actions menu. Undo, redo and undo again. Reopen the note.

**Ожидается**  The source disappears and the dependent formula reports a missing reference. Undo restores the source values and live result. Redo removes only the source. Reopening after the final undo retains both paragraphs, tables and working formula.

## board.image-transform

board.image, board.resize, board.rotate, board.undo, board.redo · high

1. Insert a local PNG through the canvas file picker. Resize its corner, then rotate the selected image with Shift held.
2. Undo rotation, undo resize and redo both. Close and reopen the note.

**Ожидается**  Each transformation undoes independently. The original pixels and sibling shape stay intact; on reopen the image retains the resized geometry and snapped rotation.

## board.group-pan-nudge

board.inside-group, board.pan, board.undo, board.redo · medium

1. Group two shapes beside a third. Clear selection and Ctrl/Cmd-click one member, then nudge it to the right.
2. Pan using the hand tool. Undo the nudge, redo it and reopen the canvas. Select the group normally and nudge it again.

**Ожидается**  Only the chosen member moves on the first nudge. Panning translates all shapes on screen equally and retains their document coordinates and edit history. After reopening, a normal nudge moves both group members and leaves the third shape still.

## board.stroke-corners-pattern

board.stroke, board.rounded, board.pattern, board.undo, board.redo · medium

1. Select one of two rectangles. Change its stroke color, round its corners and apply a crosshatched fill.
2. Undo the three changes individually, redo them and reopen the canvas.

**Ожидается**  The rendered rectangle changes at each step. Undo and redo recover the corresponding appearance at each step. Reopening retains all three choices and the sibling keeps its original appearance.

## board.inline-frame-history

board.inline-resize, board.undo, board.redo · high

1. Open a drawing embedded between two paragraphs. Drag its bottom corner outward, then use Shift+ArrowDown on the resize handle.
2. Undo the keyboard resize and the drag, redo both and reopen the note.

**Ожидается**  Dragging changes both frame dimensions. The keyboard adds forty pixels of height. Both steps undo separately. Reopening retains the final frame, the original shape geometry and the two surrounding paragraphs.

## board.tsv-row-history

board.table-paste, board.insert-row, board.undo, board.redo · high

1. Paste a two-by-two block of tab-separated values into B2 beside a label, a footer and a dependent formula.
2. Insert a row above the pasted block. Inspect the formula, undo the row and paste, redo both and reopen.

**Ожидается**  All four cells are pasted in one edit. Row insertion shifts the block, footer and formula references together. Each undo and redo restores the corresponding grid and computed result. The final grid and formula persist.

## editor.folder-file-batch

editor.add-folder-files, editor.save-attachment · high

1. Create a map folder and choose a Python script, CSV, linked Markdown documents, a referenced image and a binary file in a single picker operation.
2. Check the imported sources and link, save the binary file and undo the batch from the folder.

**Ожидается**  All selected files belong to the folder. Unicode Python source and CSV line endings survive, the Markdown link and image resolve, the downloaded bytes match, and one undo removes the batch while preserving the original note and folder.

## editor.attachment-block

editor.save-attachment, editor.move-block, editor.undo · high

1. Save an attached binary file and compare the bytes with the original.
2. Move its block above a paragraph, delete the block, undo and reopen the note.

**Ожидается**  The filename is visible, the bytes are preserved, and moving or restoring the block keeps the original download.

## editor.python-terminal

editor.python-run, editor.data-format · high

1. Open a saved Python data note, run it explicitly and send a line of input.
2. Read output, errors and exit status, clear the transcript, stop a subsequent run and close the note during another run.

**Ожидается**  Opening a script leaves it idle. Each explicit run uses its current source, input reaches the active run, and its temporary terminal and running process are released when the editor closes.

## editor.idea-task-list

editor.idea-tasks · high

1. Review a plan with active, completed and cancelled tasks, then mark the first task done using the keyboard.
2. Reopen a cancelled item, inspect a task result and change its status. Return to the idea and reload.

**Ожидается**  Open work is easy to locate, closed work can be recovered, weighted progress agrees with the state, and protected tasks stay out of the plan in both themes.

## editor.checklist-ux

editor.task, editor.cancel-task, editor.complete, editor.undo, editor.end-list · high

1. Start a checklist from the toolbar, continue with Enter, complete an item, and leave the list.
2. Cancel and reopen an item. Convert a mixed selection to a checklist, undo and reopen the saved note.

**Ожидается**  Each selected paragraph remains an individual item, existing outcomes and text survive conversion and undo, and the cancellation action is visible in both themes.

## editor.opening-feedback

editor.tabs, editor.back · medium

1. Switch between two open notes while the next editor's read is delayed, with and without reduced motion.
2. Fail the read and reopen the same note.

**Ожидается**  The wait has a visible label, the map stays covered during the switch, and the indicator disappears on success or error in both themes.

## editor.reorder-feedback

editor.move-block · medium

1. Move a quick entry past the visible part of the list using the keyboard. Move an account within its block.
2. Check the destination, focus and expiry in both themes with and without reduced motion.

**Ожидается**  The moved row is briefly marked and its grip remains visible and focused. Reduced motion uses a static mark.

## editor.credential-add-ux

editor.credentials, editor.cred-add · high

1. Insert Logins and passwords into an unlocked note and add an account without hovering.
2. Press Enter through the fields and add again while an empty row exists.

**Ожидается**  The resource field takes focus, partially filled records are retained, and an existing empty row is reused in both themes.

## editor.credential-search-ux

editor.cred-add, editor.cred-filter, editor.cred-remove · high

1. Find an account in a long list by both resource and login, then try a password-only term.
2. Recover from an empty result, edit or remove a filtered account, and return to the complete list.

**Ожидается**  The filter and result count stay reachable. Only resources and logins participate. Clearing the filter restores the records in order.

## editor.credential-copy-ux

editor.cred-copy, editor.cred-reveal · high

1. Copy the login, masked password and pair individually from an account.
2. Try an unsuccessful clipboard write and retry. Reveal the password and leave the field.

**Ожидается**  Each successful action confirms its own value. An error is visible and the password is concealed again.

## editor.quick-find-ux

editor.find, editor.next, editor.prev, editor.dismiss-find · high

1. Find a term occurring in several dated quick entries.
2. Navigate between matching blocks, edit a result and dismiss search in both themes.

**Ожидается**  The find control is visible, each result and its date are readable beneath the toolbar, and the focused block follows navigation.

## editor.data-dedupe-ux

editor.grid-unique, editor.grid-key, editor.grid-view, editor.undo · high

1. Open duplicate removal and compare complete rows, then undo.
2. Choose specific columns, review the comparison and test cancellation and removal in both themes.
3. Choose keys at opposite ends of a wide table. Return from Text once without changes, then after editing the source.

**Ожидается**  The scope and first-row retention rule are visible before applying. Choosing keys does not sort the data. The result count and undo reflect the actual removed records. Offscreen keys keep their names and changing the source requires selecting new keys before removal.

## editor.data-view-ux

editor.data-format, editor.text-view, editor.grid-view, editor.undo · high

1. Open pasted CSV or TSV from a plain text note using the labelled view switch, then return to the source by keyboard.
2. Repeat in narrow and wide windows, undo an edit, reopen the note, and dismiss the delimiter choice for prose.

**Ожидается**  The switch stays in place. Quoted cells, mixed-language content, line endings and undo history survive the round trip, and cancelling leaves the source format alone.

## editor.data-sort-ux

editor.grid-sort, editor.grid-view, editor.text-view, editor.undo · high

1. Sort a numeric column by its heading and reverse the direction from the keyboard.
2. Sort a second column and undo all three changes, in both themes.

**Ожидается**  Headings show sorting before hover, the active heading announces direction and retains focus, and undo restores the original record order.

## editor.move-block-gutter

editor.move-block, editor.undo, editor.redo · high

1. Move a code block with the grip, cancel a drag, undo and redo. Try the up/down commands and keyboard arrows.
2. Drag a table while editing a cell, undo, redo and reopen the note. Drag a paragraph past the viewport edge of a long note.

**Ожидается**  The insertion line shows the destination, the document scrolls at the viewport edge, and one undo restores the previous order. Cell values and their formula results survive the move and reopening in either theme.

## editor.insert-between-blocks

editor.insert-gap, editor.insert-menu, editor.undo · high

1. Add content at the first, interior and final block boundaries.
2. Dismiss the picker, repeat with the keyboard and undo the insertion.

**Ожидается**  The new block appears at the indicated boundary, surrounding blocks keep their content and order, and cancelling leaves the note intact.

## editor.insert-menu-ux

editor.insert-menu, editor.code, editor.undo · medium

1. Navigate the Insert menu in a narrow and a wide editor and choose a block.
2. Check the resulting document, keyboard dismissal and the toolbar in both themes.

**Ожидается**  The picker stays within the window, preserves the intended editing position, and its actions are accessible by keyboard.

## editor.file-drop-position

editor.image, editor.insert-gap, editor.undo · high

1. Select text in one paragraph and drop an image into a different paragraph.
2. Drop another file on the upper edge of that image and undo both drops. Drop into the gap between two intact paragraphs.
3. During a delayed image read, rewrite the target paragraph and select text in another one.

**Ожидается**  Dropping inside a word splits it at the pointer. Dropping between blocks preserves both neighbours. If the original paragraph changes during the read, the image goes at its edge and the new selection keeps its text. Each drop has its own undo step.

## editor.narrow-header

editor.details, editor.back · medium

1. Switch between Russian and English and between system light and dark themes. Resize the editor to 480 pixels.
2. Focus Folder and links and use Enter to open and close the panel. Widen the window.

**Ожидается**  The compact control has a localized accessible name, a visible icon and keyboard focus, and toggles the details panel. Its full caption fits the button on wider windows.

## editor.overflow-tabs

editor.tabs, editor.back · medium

1. Open six notes, narrow the window, and switch to an offscreen note using the list of open tabs.
2. Move focus to another tab, reorder it, open it and close the active tab from the keyboard.

**Ожидается**  The overflow list fits the window. Keyboard navigation skips inactive tab buttons, the selected note stays in view, and closing it leaves focus on the next tab.

## editor.rename-quote

editor.title, editor.quote, editor.save, editor.back · medium

1. Rename the open note and apply Quote to its middle paragraph.
2. Save, return to the library and reopen it.

**Ожидается**  The new sidebar title, quotation and surrounding ordinary paragraphs survive reopening.

## editor.inline-ink-link

editor.bold, editor.italic, editor.color, editor.link · high

1. Select the middle word and apply bold, italic and a palette color. Select a different word and attach a URL with Ctrl+K.
2. Reopen the note and inspect all runs.

**Ожидается**  The styled word retains all three marks, the separate label links to the intended URL and the neighbouring text stays plain.

## editor.number-to-task

editor.numbering, editor.task, editor.undo · medium

1. Type 1) and a space, add a second item with Enter, then toggle Task on the second line.
2. Undo the conversion.

**Ожидается**  Both list markers increment, only the second line becomes a checkbox, and undo recovers its prior numbering and text.

## editor.code-clipboard

editor.code, editor.code-copy, editor.paste, editor.undo · high

1. Select inline text and convert it to a code block. Replace the code with two lines and click Copy code.
2. Paste the captured plain text between characters in another paragraph and undo the paste. This chain supplies an in-memory clipboard.

**Ожидается**  Copy delivers both code lines verbatim. Paste retains their soft line break at the caret and one undo restores the destination paragraph, leaving the code untouched.

## editor.erase-one-image

editor.erase-block, editor.undo, editor.back · high

1. With two named images between paragraphs, click Remove block on the second image.
2. Undo and reopen.

**Ожидается**  Only the chosen image disappears. Undo and reopen preserve both names, their order and both paragraphs.

## editor.drag-rich-span

editor.move-span, editor.span, editor.undo, editor.redo · high

1. Select a span across three paragraphs, including a bold middle paragraph. Drag it into the middle of a word in the fourth paragraph.
2. Undo, redo and reopen.

**Ожидается**  The insertion caret appears before release. Text moves exactly once, the destination splits at that character, bold survives and one undo restores all four paragraphs.

## editor.data-edit-location

editor.data-format, editor.goto, editor.data-replace, editor.undo · high

1. Change a plain data note to CSV. Use Go to line to insert a marker on the third line.
2. Open the replace panel with its keyboard shortcut, replace two matches, undo and reopen.

**Ожидается**  The marker lands on the requested line, replacement reaches both exact matches, undo restores the previous lines and CSV remains selected after reopening.

## editor.cancel-line-job

editor.cancel-work, editor.line-sort · high

1. Start an ascending line sort, with its first worker request held pending by the test. Click Cancel and release the request.
2. Retry the same sort normally and undo.

**Ожидается**  Cancellation is acknowledged and retains the original data. A new worker sorts the lines successfully and undo restores the original order.

## editor.copy-grid-edges

editor.grid-edge, editor.grid-copy · medium

1. Open a CSV wider and taller than the viewport. Move from the first cell to the last row and column with Ctrl+Arrow and copy a field longer than its preview into the in-memory clipboard.
2. Navigate to the opposite corner and copy again.

**Ожидается**  The lower-right value includes its original newline, comma and text past the visible ellipsis. The second copy returns the first data cell without its header.

## editor.regex-captures

editor.find, editor.regex, editor.replace-panel, editor.replace-all, editor.undo · high

1. Open a note with one rich paragraph "item-12" and a JSON code block containing "item-34".
2. Enable regex, find item-(\d+) and replace all with ref:$1.
3. Close find, undo once and inspect both blocks.

**Ожидается**  Both exact numbers survive replacement; a single undo restores the original rich text and code.

## editor.bad-regex

editor.find, editor.regex, editor.next · medium

1. Open Find and enter an unclosed parenthesis in regex mode.
2. Check invalid feedback; then correct it to cat and advance.

**Ожидается**  The invalid query disables navigation. The corrected query returns two matches and enables Next.

## editor.word-case

editor.find, editor.whole, editor.case, editor.next, editor.prev, editor.dismiss-find · medium

1. Search for "cat" in "CAT cat catfish".
2. Toggle whole word, then case sensitivity; turn case sensitivity off and navigate forward then back.

**Ожидается**  The counts progress from three to two to one. After navigation the original match is active again.

## editor.preserved-case

editor.replace-panel, editor.keep-case, editor.replace-one, editor.replace-all, editor.undo · medium

1. Find "cat" in "CAT cat Cat" with "dog" as replacement and Preserve case enabled.
2. Replace the first result, then replace all remaining results; undo the second operation.

**Ожидается**  The results read "DOG dog Dog", and undoing Replace all keeps the prior single "DOG" change.

## editor.find-history

editor.find, editor.next, editor.history, editor.dismiss-find, editor.back · medium

1. Find "alpha", navigate, then search "beta" and navigate.
2. Recall the earlier query with ArrowUp. Close the note and open a different note.

**Ожидается**  The earlier query can be recalled in this note. The other note opens Find with an empty query.

## editor.scope-edit

editor.find, editor.scope, editor.replace-panel, editor.replace-all · high

1. Select only the last word in "fox fox" and enable Find in selection.
2. Type "fox " before the original sentence while the panel is open. Replace fox with cat in the selection.

**Ожидается**  The text becomes "fox fox cat"; the other two occurrences stay intact.

## editor.format-json-undo

editor.format-json, editor.undo, editor.redo, editor.back · high

1. Open a note with compact nested JSON and adjacent prose.
2. Format the JSON, undo, redo, return to the map and reopen.

**Ожидается**  Undo restores the exact compact text. Redo and reopen retain the line breaks and values. The neighbouring prose is unchanged.

## editor.invalid-json

editor.code-language, editor.format-json · high

1. Set a code block containing invalid JSON to JSON.
2. Click Format JSON twice and inspect the text, focus and status.

**Ожидается**  The original invalid text is preserved. The status reports the error line and column and the caret stays in the code field.

## editor.indent-code

editor.code-indent, editor.code-outdent, editor.continue · medium

1. Select the complete two-line source in a code block.
2. Press Tab, then Shift+Tab. Press Ctrl+Enter and type in the following paragraph.

**Ожидается**  Both lines gain indentation and then return exactly to their original content; further typing changes only the paragraph.

## editor.remove-code-undo

editor.code-remove, editor.undo, editor.save, editor.back · high

1. Remove a code block between two paragraphs using its own header.
2. Undo, close the note and reopen it.

**Ожидается**  The neighbouring paragraphs survive removal. Undo and reopen restore the one code block, language and source in its original position.

## editor.task-state

editor.cancel-task, editor.complete, editor.undo, editor.redo · medium

1. Convert an existing paragraph to a cancellable task.
2. Mark it complete with Ctrl+Enter, cancel it using the cross, undo and redo.

**Ожидается**  The cross and check are mutually exclusive; undo restores completion, redo restores cancellation, and the task label stays the same.

## editor.nested-list

editor.bullets, editor.break, editor.nest, editor.outdent, editor.end-list · medium

1. Start an empty paragraph with "- " and type a parent.
2. Start another item, nest it, type a child, outdent, then press Enter twice.

**Ожидается**  Parent and child retain their text. The last empty paragraph has no list marker or indent.

## editor.divider-delete

editor.rule, editor.rule-remove, editor.undo · medium

1. Insert a horizontal rule at the end of the first paragraph.
2. Focus the rule and delete it, then undo.

**Ожидается**  Exactly one rule returns between the same paragraphs. Their texts are unchanged.

## editor.selected-lines

editor.line-sort, editor.undo · high

1. In a data note with header, item10, item2 and footer, keyboard-select just the two middle lines.
2. Choose Lines > Sort ascending, then undo.

**Ожидается**  The header and footer stay in place; item2 precedes item10. One undo recovers the original document.

## editor.line-cleanup

editor.line-trim, editor.line-blanks, editor.line-unique, editor.undo · high

1. Open a data note with whitespace, duplicate values and a blank line.
2. Trim the lines, remove blanks, remove duplicates, then undo the last command.

**Ожидается**  The final values keep their first original order; undo restores the duplicate without restoring removed whitespace.

## editor.csv-tuple

editor.grid-view, editor.grid-key, editor.grid-unique, editor.text-view, editor.undo · high

1. Open a CSV with id,region,label and records sharing an id across regions.
2. Compare duplicates by id and region together, then remove duplicates.
3. Inspect source text and undo once.

**Ожидается**  Only the second record with the same id AND region is removed. The header, first occurrence, other regions and original row order survive undo.

## editor.csv-quoted-sort

editor.grid-view, editor.grid-sort, editor.text-view, editor.undo · high

1. Open a CSV with a quoted comma and a quoted multiline description.
2. Sort on its numeric id, switch to Text, check full values, then undo.

**Ожидается**  The entire records move together, including the quoted multiline field. Undo recovers the original order and text.

## editor.tsv-first-row

editor.grid-view, editor.grid-header, editor.back, editor.grid-jump · medium

1. Open a TSV with data in its first row and turn off First row contains headers.
2. Close and reopen the note, switch to Table, then open a first-row cell in Text.

**Ожидается**  The header choice is remembered. The first row is accessible as data and navigating to its cell opens the correct source text.

## editor.malformed-csv

editor.grid-view, editor.text-view · high

1. Open malformed CSV containing an unterminated quote as Table.
2. Read the parser feedback, return to Text and check the original source.

**Ожидается**  The grid reports a quote/record error; the source text including its unfinished quote is retained.

## editor.insert-file

editor.import, editor.undo · high

1. Move the caret between two sentinel words in a data note.
2. Insert a UTF-16LE file with a BOM that contains Cyrillic text, then undo.

**Ожидается**  The decoded characters appear at the caret with both sentinels preserved. Undo recovers the original source.

## editor.clipboard-paste

editor.paste-rich, editor.span, editor.heading, editor.undo · high

1. Select across two paragraphs and deliver HTML and plain clipboard formats to the note editor. The browser test uses an in-memory paste event.
2. Apply Heading to the second pasted paragraph; undo that style, then undo the paste. Repeat with the selection dragged backwards.

**Ожидается**  Two independently editable paragraphs replace the selection with bold and italic intact. Applying Heading to the second leaves the first unchanged. Undo the style, then one undo restores the original paragraphs. The OS clipboard is outside this browser check.

## editor.protected-credentials

editor.credentials, editor.cred-add, editor.cred-filter, editor.cred-remove, editor.cred-reveal, editor.cred-copy, editor.back · high

1. Add three synthetic credentials to a password-protected note. Filter for the third login and remove its entry.
2. Filter for the second login, reveal and hide its password, then copy the pair. Edit the private paragraph, close and unlock the note, then undo. Deliver a session-lock event, unlock again and redo. Close the note and search for the password.
3. Restart and unlock the note. Verify the surviving entries and read the filtered login, masked password and pair separately through the Windows clipboard API.

**Ожидается**  Undo and redo work after unlocking in the same process. A process restart preserves the final text and both credentials with empty history. Locked secrets are absent from the library search and the stored public note. The Windows clipboard receives the selected login, masked password and pair exactly as entered.

## editor.folder-link-label

editor.folder, editor.save, editor.back · medium

1. Select words in the middle of a paragraph. Attach a temporary directory with spaces and a Unicode character using the native folder picker.
2. Press Ctrl+S, return to the map, reopen the note and click the saved link. Inspect the Explorer folder view.

**Ожидается**  The original label and surrounding sentence survive reopening. Explorer displays the exact chosen path and its unique marker file.

## editor.image-batch

editor.image, editor.undo, editor.redo, editor.back · high

1. Place the caret between L and R in the same paragraph.
2. Choose two different PNG files together in the image picker, undo once and redo.
3. Leave the note and reopen it from the sidebar.

**Ожидается**  Both images appear in picker order between the letters. One undo restores the original single paragraph, and redo and reopen retain both image names and original neighbours.

## editor.invalid-import

editor.import · high

1. Open a data note containing sentinel text and place the caret mid-line.
2. Insert a file containing invalid UTF-8 bytes and no BOM.
3. After the decoding error, type a marker in the original data note.

**Ожидается**  The editor reports the encoding problem, retains all original text and accepts further input.

## map.folder-contents

map.open-folder, map.treeOpen, map.back · high

1. Create a map folder and drag a note into it. Create a nested folder and drag the note into it.
2. Return from its editor, then drag the note back onto the map. Undo, reload and reopen the nested folder.

**Ожидается**  The open folder shows its own contents. All moves preserve the note, nesting and undo in both themes.

## map.spatial-folder-frame

map.open-folder, map.treeOpen, map.undo · high

1. Drag a frame containing a note and a Python script from the main map into a folder, undo, then repeat. Move the frame and an independent note within the folder.
2. Move the frame into a nested map, open its script, return to that map and drag it out. Undo the transfer, reopen the workspace and inspect both layouts.

**Ожидается**  Frame, script and note travel as one group with unchanged offsets. Independent notes keep their freely chosen positions after a restart. One undo restores every member of a moved frame.

## map.folder-tabs

map.open-folder · medium

1. Drag the folder window by its title. Cancel a second drag with Escape.
2. Drag the title to the top of the window to open it as a tab. Open a note, return to the folder, undock and dock it again.
3. Reorder the folder tab, close it and reopen the same folder on the map.

**Ожидается**  The popup can be moved and keeps its position on cancellation. Docking works before any note tabs exist. The tab can switch, reorder and close beside a note tab, and all contents stay in the folder.

## map.folder-mixed-selection

map.open-folder, map.undo · high

1. Shift-click a child folder and a note, then move them on the parent folder map and undo.
2. Select a child folder, grid, note and drawing with a Shift-drag marquee. Move them together and undo.

**Ожидается**  Everything in the selection moves by the same world delta. The child folder's inner map, grid seats, and item ownership are preserved. One undo restores every position.

## map.folder-selection-move

map.open-folder, map.viewMap · high

1. Open a legacy freeform folder fixture, then marquee its map icon and a loose note.
2. Drag from the note, undo, drag from the folder icon, and undo again.
3. Select just the folder and delete it, then undo.

**Ожидается**  The folder and note translate together. The child folder and its note keep their membership. Deletion promotes the child folder and preserves both notes.

## map.task-status-card

map.zoom · high

1. Zoom into a linked task with an empty body in both themes.
2. Move to a normal note, tasks with a missing or private parent, and a locked note.

**Ожидается**  The empty task shows its localized status. Normal notes show their excerpts, protected relationships have no status, and a locked note closes the card.

## map.change-stage-ux

map.showArea, map.undo · medium

1. Open a note's context menu on an existing stage track and inspect the available stages.
2. Open the same track from the sidebar, change a note's stage using the keyboard, and undo the move.

**Ожидается**  The current stage is marked, full stages cannot be selected, and changing stage moves only the intended note. Undo restores its original place.

## map.marquee-feedback

map.selectBox · high

1. Extend a marquee from empty space over two notes, then an entire occupied grid. Verify that the preview names each selection before release.
2. Delete the selected grid, verify all notes remain, undo and cancel a second marquee.

**Ожидается**  The preview describes the selection Delete will act on and disappears on release or cancellation, with either motion preference and in both themes.

## map.import-location-ux

map.locate-import · high

1. Import nested notes while displaying a list and starting from a distant camera.
2. Open the imported folder from the confirmation, locate a subfolder, then reopen it from the tree after reloading.

**Ожидается**  The map focuses the imported notes and the same folder can be found again in both themes.

## map.quick-capture-ux

map.quick-entry · high

1. Open a quick draft from the bubble at desktop and narrow widths.
2. Resume a draft after Escape, discard it explicitly, then save two entries using the button and keyboard.

**Ожидается**  Typing leaves the microphone off. A saved entry appears once at the top and the draft controls fit in either theme.

## map.quick-voice-ux

map.quick-entry, map.quick-dictation · high

1. Recover from a microphone permission error and start dictation.
2. Observe a partial transcript, then finish and save during recognition.

**Ожидается**  Both themes distinguish active capture from finalization. One entry contains the final phrase and preserves the typed text.

## map.compact-create-menu

map.newText, map.gridCreate · medium

1. Use the creation toolbar in a narrow window in each theme.
2. Open Add with the keyboard, return focus with Escape and create a quick entry.

**Ожидается**  All controls fit, each additional action has a name, and the quick entry is saved.

## map.selection-by-caption

map.clickSelect, map.selectBox, map.selectTool · medium

1. Click note captions to select and extend a selection, then open a note.
2. Check the selection tool and count in both themes.

**Ожидается**  Visible captions act as part of their notes. Selection feedback and the move action are distinct.

## map.drag-destinations

map.drag, map.gridSwap, map.undo · high

1. Drag selected notes from the map into a subfolder in both themes, then undo.
2. Move the same selection onto a grid, try dropping another note into the full grid, then undo. Cancel the next grid drop with Escape.

**Ожидается**  The actual folder or grid destination is highlighted. Undo restores the original memberships and positions.

## map.grid-creation-ux

map.gridCreate, map.gridEdit · medium

1. Create an unnamed grid on the map in each theme.
2. Open an existing stage track and edit it.

**Ожидается**  Grid creation focuses on its dimensions. Existing tracks retain their stages and notes.

## map.mixed-delete

map.selectAll, map.delete, map.clear, map.selectBox, map.zoom, map.undo · high

1. Start with two strokes inside one marquee and a note outside it.
2. Select all and press Delete. Dismiss the mixed-selection hint.
3. Marquee both strokes only. Click Zoom in, press Delete and then Undo. Reload.

**Ожидается**  Mixed selection keeps all three objects. The second Delete removes both strokes only. Undo restores their original geometry and order; the note remains.

## map.group-move

map.clickSelect, map.extend, map.group, map.drag, map.undo, map.ungroup · high

1. Select a note and Shift-click a rectangular outline beside it. Group them.
2. Drag the outline to another position, then undo once.
3. Ungroup and verify both identifiers and positions.

**Ожидается**  The members share a group and move by the same vector. One undo restores both positions. Ungroup removes both memberships and keeps their positions.

## map.list-range

map.viewList, map.listRange, map.delete, map.cancelDelete, map.confirmDelete, map.undo · high

1. Open four notes in All notes. Select the first through third with Shift.
2. Press Delete, cancel, then delete the same range and confirm. Undo once.

**Ожидается**  Cancel keeps all four notes and the selection. Confirm removes exactly three. Undo restores the original notes and their directed links.

## map.row-focus

map.viewList, map.listToggle, map.listRange, map.listDestination, map.delete, map.cancelDelete · high

1. Click one checkbox in All notes and press Delete; cancel the single-note confirmation and clear the selection.
2. Primary-click a note row and Shift-click a different row. Open Move to folder, type XYZ, move the caret to the start and press Delete, then dismiss the picker.
3. Click a fourth row to add it to the existing selection and press Delete.

**Ожидается**  The first dialog names the single note. In the folder picker only X is deleted. The final Delete addresses the four selected notes and keeps every note intact when cancelled.

## map.pinned-filter

map.pin, map.viewPinned, map.viewMap, map.listAll, map.delete, map.confirmDelete, map.undo · high

1. Pin an unpinned note in a workspace with one other pinned note and a third unpinned note.
2. In Pinned notes select all visible rows, delete and confirm. Undo and return to Note map.

**Ожидается**  Only the two pinned notes enter the deletion. The third note keeps its content throughout; Undo restores both pins.

## map.tree-return

map.treeNavigate, map.treeCollapse, map.treeOpen, map.zoom, map.back · medium

1. Zoom in one step. Focus an expanded parent area with a nested child and note.
2. Collapse then expand it using arrow keys, descend to the note and press Enter.
3. Return from the editor.

**Ожидается**  Collapsed branches hide descendants. Keyboard navigation opens the intended note. Returning restores its tree focus and the prior map scale.

## map.tree-multiselect

map.treeNavigate, map.delete, map.confirmDelete, map.undo · high

1. Ctrl/Cmd-click a folder, Shift-click its second note, then toggle the folder off. Drag the two selected notes to another folder and undo.
2. Select a folder and an unrelated loose note in the tree, delete and undo the mixed selection.

**Ожидается**  Modifier clicks select across visible rows without opening them. Both dragged notes change parent. Deleting a folder preserves its unselected notes and a single undo restores the mixed selection's contents and memberships.

## map.tree-virtual

map.treeEnd, map.treeOpen, map.back · medium

1. Start on the first of 140 alphabetically named notes in the sidebar.
2. Use End, open the focused item with Enter, and return.
3. From Home, extend the selection with Shift+End, delete and undo.

**Ожидается**  The last note opens and regains focus on return. The keyboard range includes all 140 notes across virtualization, and a single undo restores them all.

## map.empty-grid

map.areaCreate, map.gridCreate, map.showArea, map.deleteGrid, map.undo · high

1. Create an unnamed two-by-two grid. Select it in the sidebar to focus the map.
2. Focus its sidebar row and press Delete. Undo and reload.

**Ожидается**  The unnamed grid is usable by its fallback label. Delete removes that grid alone. Its empty 2 × 2 shape and unnamed state survive undo and reload.

## map.unnamed-grid-navigation

map.treeOpen, map.treeNavigate · medium

1. Open the parent folder on the map, switch to List, then enter its unnamed grid. Open a nested folder, navigate back using the breadcrumb and switch to Map.

**Ожидается**  Both the grid row and its breadcrumb use the accessible label Grid. The Map and List switch preserves the selected folder.

## map.arrange-import

map.arrangeImport, map.undo · high

1. Open the sidebar menu of a legacy import containing overlapping notes and folder icons. Choose Arrange on map.
2. Wait for autosave, press the primary shortcut for Undo once and reload the workspace.

**Ожидается**  Notes and child folder icons separate in the selected folder. Inner maps, pinned and outside notes keep their coordinates. Membership, note contents and links survive. One undo restores every note and child icon position after reload.

## map.nested-promotion

map.deleteArea, map.undo, map.treeCollapse · high

1. In a parent folder delete a child folder containing a note and a subfolder.
2. Confirm removal, inspect the promoted children, then undo. Collapse and reopen the parent.

**Ожидается**  Both children move to the surviving parent. Undo restores both parent relationships and the link to an outside note.

## map.links-layout

map.linkTool, map.linkTarget, map.clear, map.freeLayout, map.viewPinned · medium

1. Start with three pinned notes and free layout. Select the source in Link mode and cancel.
2. Link the first two notes. Attempt the same link again in reverse.
3. Switch free layout off and on, then inspect Pinned notes.

**Ожидается**  Cancel makes no link. Exactly one manual link exists between the chosen notes; switching layouts keeps it and all three pins.

## map.grid-swap

map.drag, map.gridSwap, map.gridRelease, map.undo · high

1. Place two notes in adjacent seats of a grid on the map and swap them. Then open the same setup inside a parent folder.
2. Drag the first onto the second, then undo. Use Take out of grid on the first and undo again.

**Ожидается**  The two seats swap without replacing either note. Extraction places the note in the parent folder. Each undo restores the original seats.

## map.grid-capacity

map.gridEdit, map.gridShrink, map.gridSpacing, map.undo · high

1. Open grid settings for two notes occupying a two-column, one-row grid. Try shrinking to one seat.
2. Leave two columns, set horizontal spacing to 120 and vertical to 70, and save. Undo.

**Ожидается**  A one-seat grid cannot accept two notes and the form stays open. The valid pitches save independently. Undo restores the previous grid and both assignments.

## map.stage-undo

map.stageInsert, map.stageRemove, map.undo · high

1. Insert a named stage between two existing stages with one note each. Undo.
2. Right-click the first heading and delete that stage, moving its note to the second stage. Undo.

**Ожидается**  Insertion shifts the second note with its original stage. Destination notes survive stage removal. Each Undo restores the order and exact original slots.

## map.route-order

map.routeCreate, map.routePick, map.routeOrder, map.routeSave, map.routePlay, map.routeStep, map.routeExit · medium

1. Record a named route through two notes. Move the second stop up and save.
2. Play it, advance once with the keyboard, then leave with Escape.

**Ожидается**  Playback starts on the second picked note and then shows the first. The original map scale and position return after exiting.

## map.draw-caption

map.ink, map.inkSquare, map.inkCaption, map.inkExit, map.undo · medium

1. Draw a constrained rectangle. Add a caption with a line break and commit it.
2. Finish drawing, undo once, then reload.

**Ожидается**  First the map contains one square and the two-line caption. Undo removes only the caption; the square remains after reload.

## map.undo-peer-move

map.drag, map.undo, map.switchSpace · high

1. Drag one note, then a second in the shared project. A scripted peer delivers new coordinates for the second note through the prepared-merge bridge.
2. Press Ctrl+Z twice. Switch away, return, and drag the second note from the position the peer supplied. Undo once more.

**Ожидается**  The first Undo leaves the peer's coordinates intact and explains that the earlier move is unavailable. The second restores the unrelated local move. Reopening and dragging at the synchronized coordinates confirms the note is there and new moves can be undone.

## map.editor-project-history

map.drag, map.treeOpen, map.back, map.switchSpace, map.undo · high

1. Move a pinned note in free layout, open it, type and immediately leave for another project containing a data note with the same ID.
2. In the second project press Undo before editing, type, undo, redo and leave. Reopen the rich-text note in the first project and try Undo before and after a new edit.
3. Return to the first map and undo its move. Revisit the data note, undo, switch away and return to redo. Reload and press Undo in both notes.

**Ожидается**  The text and data editors retain independent undo and redo stacks despite the matching IDs. The map still undoes its own earlier move. Both texts persist after reload and their session histories start empty.

## map.workspace-undo

map.switchSpace, map.delete, map.confirmDelete, map.undo · high

1. Delete a note in the first workspace. Switch to another space containing a note with the same ID. Press Undo.
2. Return to the first workspace and press Undo there.

**Ожидается**  Undo in the other space cannot resurrect or alter the first space’s note. Undo in the original space restores its own title and links.

## map.empty-folder-lifecycle

map.delete, map.undo · high

1. Move the last note out of a nested folder and undo. Select two empty folder icons with a marquee and delete them, then undo. Focus and delete one empty folder with Delete.

**Ожидается**  Migrated folders stay visible when emptied. One undo restores a moved note or the deleted folders. Unrelated folders and grids stay visible.

## map.camera-return

map.pan, map.selectTool, map.zoom, map.actual, map.sidebarToggle, map.newText, map.back · medium

1. Pan with the hand tool, switch to Select and zoom in. Hide and reveal the sidebar, then widen it by dragging its edge and using the arrow keys.
2. Create a text note via the map shortcut and return. Reset zoom to 100 percent and reload.

**Ожидается**  The note is created at the current camera center. Returning preserves scale and camera center. Reload restores the sidebar width and the new note.

## native.draft-project-switch

native.publish, native.join, native.remote-update, native.review, native.choose-local, native.choose-remote · high

1. Edit a rich-text note in one encrypted working copy while a second client edits either the same note or its neighbour. Receive the peer revision, then save another local edit or save the original text after undo.
2. Switch to another server project with identical note IDs, save an edit there, then let the peer revise the first project again.
3. Return to the first project. Auto-merge independent notes or review both latest versions and exercise each choice in its own run.
4. Reopen both working copies and download the project to a fresh folder. Reopen the other project separately.

**Ожидается**  A superseded or suspended review cannot commit. The final local and remote texts are available after returning. Undoing the local change back to the shared base lets the newer remote edit through automatically. Both existing copies and a fresh download converge on the combined or chosen version, and the other project retains its own edit.

## native.vault-lifecycle

native.encrypt, native.unlock, native.change, native.unprotect · high

1. Enable protection and save the project.
2. Reopen it, rotate the password, try the previous password and remove protection.

**Ожидается**  The project file remains encrypted while protection is active; valid transitions preserve data and a wrong password does not overwrite it.

## native.lock-edit

native.seal-note, native.system-lock, native.unlock, native.note-reopen · high

1. Open a separately protected note inside a protected project.
2. Trigger the lock handler during the session, then resume the project and note.

**Ожидается**  A stale save cannot overwrite the protected copy; the project requires a password and the note navigation resumes once.

## native.unlock-deadline

native.seal-note, native.note-interval, native.note-reopen · high

1. Unlock a note for an interval, close and reopen within the interval.
2. Let the original deadline expire during an edit and finish the pending save.

**Ожидается**  Reopening does not extend the deadline; the final edit survives and the retained grant expires.

## native.credentials-at-rest

native.seal-note, native.save-secret, native.unlock · high

1. Attempt to save a synthetic credential in ordinary and folder libraries.
2. Seal the individual note, store it and unlock it.

**Ожидается**  Unsealed credential data is rejected by the tested save paths; the independently sealed note round-trips.

## native.pair-revoke

native.pair-agent, native.copy-agent, native.forget-agent · high

1. Register a test client, reopen the client registry and copy its configuration.
2. Forget it and request the client list again.

**Ожидается**  Registration alone does not grant note access. The client survives restart until revoked, and the forgotten client cannot open a grant.

## native.reconcile-offline

native.join, native.offline-edit, native.remote-update, native.review, native.choose-local · high

1. Edit different records in two working copies and merge.
2. Edit the same note on both, choose the local version and retry the merge commit.

**Ожидается**  Independent changes survive, conflicts require a choice, and a retry preserves the committed resolution.

## native.opposite-conflicts

native.offline-edit, native.review, native.choose-local, native.choose-remote · high

1. Create a conflict between two devices.
2. Before either decision propagates, resolve it in opposite directions on the devices.
3. Exchange their new revisions.

**Ожидается**  The conflicting decisions remain recoverable instead of silently dropping a version.

## native.encrypted-attachment

native.encrypt, native.attachment, native.publish, native.join, native.unlock · high

1. Publish a test encrypted workspace with an image and caption.
2. Download it into another folder, then unlock and read it.

**Ожидается**  The recipient needs its workspace password and recovers both image and caption.

## native.save-mid-upload

native.publish, native.attachment, native.remote-update · high

1. Begin uploading objects for a revision.
2. Save another edit while the upload is in progress, finish synchronization and inspect the remote store.

**Ожидается**  A revision is announced only after its objects are present, and the later save can reach the server.

## native.server-watch

native.server, native.publish, native.join, native.offline-edit, native.remote-update, native.review · high

1. Pair two local test clients to one temporary server.
2. Edit offline, reconnect, deliver live updates and reconcile competing changes.

**Ожидается**  Clients converge on the chosen merge; delivery and the last successful sync survive a connection interruption.

## native.restart-connection

native.server, native.autoconnect, native.join · high

1. Change automatic connection preferences on a linked workspace.
2. Reopen the client/profile and inspect the remembered connection policy.

**Ожидается**  Automatic reconnection uses the saved setting for that workspace across restarts.

## native.reuse-folder

native.server, native.join, native.rejoin · high

1. Join a workspace and leave its downloaded folder on disk.
2. Choose that same working folder when joining the same project again.

**Ожидается**  The original working copy is accepted and reused for the same space.

## native.server-delete-isolation

native.rename, native.delete-server, native.join, native.offline-edit · high

1. Rename a project and let another client observe the update.
2. Delete it on the temporary server, then inspect the clients and their local files.
3. Create a different project using the old name.

**Ожидается**  The peer receives the rename and deletion. Downloaded copies survive, and an old confirmation cannot target a new project with the same name.

## search.map-task-return

search.highlight, search.dismiss · medium

1. Expand the workspace checklist beyond a page, then focus a task and highlight its note on the map.
2. Press Escape to resume work.

**Ожидается**  The original list page, scroll offset and keyboard focus are restored.

## search.map-ux

search.query, search.occurrences, search.highlight, search.back, search.dismiss · high

1. Switch to a later match, highlight results on the map, then open its highlighted note.
2. Edit matching and unrelated notes, return to results and close the highlight mode.

**Ожидается**  The note opens at the chosen match, map membership follows edits, and leaving restores the previous camera.

## search.result-context

search.map, search.query, search.navigate · medium

1. Search for text shared by a CSV file and a regular note in nested areas.
2. Read the file type, area and matching line, then open the CSV result in each theme.

**Ожидается**  The preview shows only the matching line, the search names the current workspace, and opening reveals the highlighted value in the editor.

## search.occurrences-ux

search.query, search.occurrences, search.navigate, search.back · high

1. Look for repeated text in a note and browse its matches by pointer and keyboard.
2. Open a later match, return to its results, and exercise a large set of occurrences.

**Ожидается**  The preview and editor use the same selected occurrence. The result count on the map counts notes once.

## search.filters-ux

search.query, search.filters, search.area, search.back · high

1. Look for a term by title, contents or tags, then combine the scope with a note type.
2. Return from a result, clear active filters and recover from an empty or invalid search.

**Ожидается**  The scope stays visible while collapsed. Returning keeps the controls and query. Clearing restrictions preserves the typed text.

## search.quick-entry-location

search.map, search.query, search.navigate, search.back · medium

1. Look for a word in the middle entry of a quick note from the map, then open the result.
2. Return to results and repeat in the other theme and language.

**Ожидается**  The preview shows only the matching entry and its date. Opening focuses and highlights that entry and returning keeps the query.

## search.highlight-map

search.map, search.query, search.area, search.highlight, search.dismiss · high

1. Pan and zoom the map. Search for a missing term, then search for Contract and limit results to a parent area and its child.
2. Highlight on the map and open the marked folder to see which notes and child folders match. Close it, select an unrelated note, zoom and press Escape.
3. Change a matching query to a single offscreen note and immediately press primary+Enter. Select the new result on the map and use the close button.

**Ожидается**  The command is disabled for zero results. Only the two matching bubbles gain a highlight. Unrelated, out-of-scope and encrypted notes keep their usual appearance. The unrelated note remains selectable. Escape removes the marks and restores the original map position and zoom.

## search.highlight-editor

search.editor, search.query, search.highlight, search.dismiss · high

1. Edit a draft, open workspace search and enter a query that matches 80 notes. Only a fraction of the list is mounted.
2. Highlight all matches on the map, reopen search, check the original query and dismiss it. Press Escape again.

**Ожидается**  All 80 results are marked. Reopening search preserves the query, and leaving the map highlights returns to the draft with its latest text.

## search.draft-return

search.editor, search.query, search.navigate, search.back, search.dismiss · high

1. With a note open, append a unique character without explicitly saving and immediately open space search. Verify the new text is searchable.
2. Search for a term matching two other notes, choose the second with the keyboard, open it and use Back to results.
3. Check the selected row and query, then press Escape. Reopen the original note after a reload.

**Ожидается**  The draft is searchable immediately. Back preserves the query, ordering and chosen result. Escape returns to the original editor, including the appended character, and the edit survives reload.

## search.area-filters

search.map, search.query, search.area, search.pinned, search.case, search.dismiss · medium

1. Search for Fox among six notes in the root, a nested area and a separate area.
2. Select the parent folder. Enable exact case and Pinned only in sequence. Switch to the child, then to Top level.
3. Change the query to lowercase to leave zero matches. Clear filters from the empty state.

**Ожидается**  Each filter narrows the result IDs. The parent includes the child. Case excludes lowercase matches and Pinned only excludes unpinned notes. Top level lists only the root note. Clear filters restores all six hits, keeps the query and returns focus to it.

## search.regex-code

search.map, search.query, search.regex, search.navigate, search.back, search.dismiss · medium

1. Use Regex with an invalid expression and press Enter. Choose Search as text to find the literal parenthesis.
2. Re-enable regex and enter a pattern matching one error code on a late line in an ordinary note’s code block. Open the result.
3. Check the code caret and on-screen highlight. Return to results and dismiss.

**Ожидается**  The invalid pattern opens no note. The corrected query highlights the code token and scrolls it into view, with the caret at its start. Back preserves the valid expression and regex mode.

## search.space-isolation

search.map, search.query, search.back, search.dismiss · high

1. Search for a shared keyword in workspace North, open its result, return and dismiss.
2. Switch to workspace South, which contains a different note with the same ID. Open a fresh search, type the shared keyword, then type a North-only term.

**Ожидается**  A new search starts with an empty query in South. Its shared-keyword result belongs to South and the North-only term has zero results.

## search.latest-enter

search.map, search.query, search.navigate, search.dismiss · medium

1. Search for a first term and wait for the matching note.
2. Replace the query with a second term and immediately press Enter while results update. Return to results, enter a term with no matches and press Enter again.

**Ожидается**  Enter opens only the result for the newest query. A zero-result query leaves the search open.

## workspace.open-tasks-ux

workspace.open-tasks · high

1. Open the task list and navigate to a matching paragraph, canvas text item and linked task.
2. Finish work at the source, create a checklist, return and reload.

**Ожидается**  The list shows real unfinished items from the current space with their source. Navigation focuses the original control. Changes persist across reloads.

## workspace.note-import-ux

workspace.import-notes · high

1. Open Import from the empty map and from Add. Select a vault folder or file and inspect the preview.
2. Cancel, retry after an unreadable source, and dismiss the dialog with a picker pending.

**Ожидается**  The preview shows the chosen source, destination and import counts. Cancellation leaves the workspace intact and keyboard focus follows the current step.

## workspace.export-obsidian-ux

workspace.export-notes · high

1. Open Export from a nested area and compare the selected scope with the entire workspace.
2. Save the chosen area as a Markdown folder and ZIP. Cancel and retry the picker and check the resulting location.

**Ожидается**  Only notes in scope are exported, relative folder paths are preserved, and protected content exclusions are visible.

## workspace.desktop-protection

workspace.note-password, workspace.space-password, workspace.relock · high

1. Set different passwords on a note and its library, lock and reopen both.
2. Create an encrypted copy of a plain folder, edit its note, inspect stored history and reopen after restarting the app.

**Ожидается**  The note and library require their own passwords. The new folder and history contain no readable sample text. The original retains the earlier version.

## workspace.auto-lock

workspace.relock · high

1. Change the app idle timeout, then unlock a note for a time limit.
2. Reopen it before and after the deadline and inspect the saved edit.

**Ожидается**  The settings distinguish inactivity from time since note unlock. Expiry locks the note and preserves edits.

## workspace.note-protection

workspace.note-password · high

1. Protect a note from the map or its editor, then close, reopen and lock it.
2. Inspect the protected and unlocked indicators and the separate action for removing its password.

**Ожидается**  The entry is discoverable in context. Locking ends access while the saved note stays encrypted.

## workspace.space-protection

workspace.space-password · high

1. Open protection for a local space and inspect what the library password covers.
2. Compare with a folder-backed space and create a protected copy when needed.

**Ожидается**  The protection state and password scope identify the active space. An encrypted copy keeps the original and uses a separate history.

## workspace.password-form

workspace.note-password, workspace.space-password · high

1. Reveal the field being edited, correct a mismatch and submit.
2. Interrupt an unlock while the backend is busy.

**Ожидается**  Errors identify the field, other passwords stay masked and interrupting clears all fields before the outstanding request finishes.

## workspace.touch-id-unlock

workspace.note-password, workspace.space-password · high

1. Enroll the library, a private note and an encrypted folder during password unlock.
2. Open them with Touch ID or the saved key. Cancel a biometric request, retry and turn off both methods for the note.

**Ожидается**  Both methods are opt-in and scoped. Enrollment starts only after the password succeeds, and the password remains available.

## workspace.live-space-protection

workspace.space-password, workspace.status · high

1. Try to encrypt while the server is offline, then reconnect. Add a backup after the confirmation opens and verify that the changed count blocks submission.
2. Confirm the new count, encrypt the project and restore the managed backup with the space password. Repeat with VIDERON_AUDIT_BACKUPS=none for unmanaged storage.
3. On another client try a wrong password, then enter the correct one and edit a note. Cancel a revocation, then revoke the peer and sign in again.

**Ожидается**  The confirmation distinguishes zero matches from unmanaged backups. A managed archive restores byte for byte and external copies stay unchanged. Encrypted edits reach the other client. The revoked device needs the server password to reconnect and retains local data.

## workspace.backup-requests

workspace.server-backups, workspace.status · high

1. Fail the sync preceding a manual backup. Repeat online, change the limit and create another backup.

**Ожидается**  Failed sync prevents backup creation. Every later mutation sends the revision from the most recent catalog response.

## workspace.backup-dialog

workspace.server-backups, workspace.status · high

1. With sync paused, open backups against an older server, then refresh after upgrade. Try a missing backup and retry with an unencrypted one.
2. Repeat in Russian and English, in light and dark themes, including a narrow desktop window.

**Ожидается**  Unsupported and stale backups have a useful recovery path. Paused sync never uploads silently. The restored space opens locally without modifying the original.

## workspace.live-backups

workspace.server-backups, workspace.status, workspace.switch · high

1. Attempt a manual backup offline, then reconnect and create two manual backups of different revisions. Try stale backup creation and limit changes on a second desktop before and after reducing the limit.
2. Restore a manual backup and, when available, an older maintenance archive to separate local spaces. Edit the restored notes, then reopen the connected project.

**Ожидается**  The default is three. The changed limit applies to both clients and excludes maintenance archives. Restored spaces stay encrypted, have sync off and preserve the selected contents. The live project remains unchanged.

## workspace.live-edit-vs-delete

workspace.review-conflict, workspace.status · high

1. Disconnect the server, delete a note on one desktop and edit it on another.
2. Reconnect and inspect the deletion choice, then keep the shared edit and reopen the note on both desktops.

**Ожидается**  No choice is preselected. Selecting deletion names that action explicitly. Confirming the other choice restores the edited note on both clients.

## workspace.compare-differences

workspace.review-conflict · high

1. Compare a note with two separate edits and an inserted paragraph.
2. Inspect the highlighted fragments and reveal the surrounding text.

**Ожидается**  The changed phrases and the new paragraph stand out. Unchanged paragraphs stay readable and are not marked as edits.

## workspace.conflict-choice-ux

workspace.review-conflict, workspace.defer-conflict · high

1. Review both alternatives and select a version by keyboard.
2. Compare an edit with a deletion, then review and apply a group of choices.
3. Compare a changed table cell and a moved shape in a canvas note and an embedded drawing.

**Ожидается**  The outcome of each choice is explicit. No replacement or deletion is preselected. The canvas comparison identifies changed cells and objects and lets the reader open the entire drawing.

## workspace.resume-conflict

workspace.review-conflict, workspace.defer-conflict, workspace.status, workspace.switch · high

1. Defer the decision and continue working.
2. Leave and return to the space, then reopen the pending comparison and apply a version.

**Ожидается**  The correct space shows the outstanding decision and the user can resume it without a stale choice being applied.

## workspace.private-version-preview

workspace.review-conflict, workspace.defer-conflict · high

1. Unlock the local preview and then the shared preview of a separately protected note.
2. Inspect the differences, close the comparison, and open it again in the other theme.

**Ожидается**  Each preview requires its own successful unlock. Once both are open their differences are highlighted on both sides. Credential values remain private.

## workspace.create-ux

workspace.new, workspace.name, workspace.create · medium

1. Start a space from the sidebar, cancel, then create with just a name.
2. Choose a custom folder and return to the default using the keyboard. Repeat in both themes.

**Ожидается**  Creation is visible from the sidebar, cancellation preserves the current space, and the chosen storage location is explicit.

## workspace.connect-ux

workspace.check-server-credentials, workspace.status · high

1. Sign in to a server which already holds a project.
2. Open an existing project or publish the current notes separately, including cancellation and retry after interruption.

**Ожидается**  Opening and publishing have distinct outcomes. A retry reuses the project created by the original attempt.

## workspace.delivery-status

workspace.status, workspace.switch · high

1. Edit in a connected space and distinguish local persistence from the server acknowledgement.
2. Observe an offline or interrupted exchange and a later successful delivery in both themes.

**Ожидается**  The last edit stays pending until the server confirms the relevant saved revision. The editor and map show the current space's delivery state.

## workspace.publish-and-open

workspace.new, workspace.check-server-credentials, workspace.status · high

1. Create a local space and write a note before connecting.
2. Connect it as a new project on a server that already holds notes. Open that project on the second client.
3. Edit on the first client and check the server acknowledgement and the new text on the second.

**Ожидается**  The original note reaches the second computer and the subsequent edit is acknowledged and readable there. Each client chooses its own working folder automatically.

## workspace.server-signin-recovery

workspace.check-server-credentials · medium

1. Enter a server address and press Enter before typing a password.
2. Submit an invalid address and then an incorrect password. Correct each field and verify again.

**Ожидается**  The form identifies and focuses the field that needs attention, keeps the other value and clears obsolete feedback. Only complete credentials reach the server.

## workspace.post-quantum-connection

workspace.status, workspace.require-post-quantum, workspace.switch · high

1. Open connection details on a paused space, connect with a classical exchange and enable the server's post-quantum requirement.
2. Disable the requirement to reconnect, then enable it again with a hybrid-capable server. Switch to local storage and reopen the paused space.

**Ожидается**  The details show the negotiated origin exchange on a live connection. A classical connection is rejected under the strict policy. The preference survives reopening, and local or paused spaces never display an active hybrid exchange.

## workspace.undo-after-peer-shape

workspace.space-menu, workspace.switch · high

1. Nudge one shape on the canvas. Leave the project and have a peer move the other shape. Return and undo, then reopen and redo.
2. Let the peer move the originally nudged shape. Return to the canvas and try Undo and Redo.

**Ожидается**  Undo and redo preserve an independent shape's new position. When the peer moves the same shape, both commands preserve the more recent layout.

## workspace.identical-text-isolated-history

workspace.space-menu, workspace.switch · high

1. Give two notes in the shared project and a note with the same ID in a second project identical final text.
2. Reopen each note and press Undo. Return to the first note and press Redo.

**Ожидается**  Undo restores each note's own distinct original text despite identical final contents and repeated IDs across projects. The first note retains its own redo.

## workspace.undo-after-peer-data-row

workspace.space-menu, workspace.switch · high

1. Append a digit to a CSV row and rename the note. Switch projects, let a peer change another row, return and undo both edits. Reopen and redo both edits.
2. Have the peer overwrite the edited number. Return and press Undo and Redo.

**Ожидается**  The title and number undo and redo in chronological order while the other row retains the peer's number. When the peer replaces the edited number, undo and redo leave the peer's CSV intact.

## workspace.undo-after-peer-paragraph

workspace.space-menu, workspace.switch · high

1. Edit the first paragraph, switch projects and receive a second paragraph from the peer. Return to the note, undo, reopen and redo.
2. Switch projects again. Have the peer replace the entire edited paragraph, return to the note and try undo and redo.

**Ожидается**  Undo and redo change only the original paragraph while its edit is still applicable. Both peer paragraphs remain intact after the overlapping replacement, repeated commands and reload.

## workspace.live-peer-paragraph-undo

workspace.space-menu, workspace.switch · high

1. A edits the first paragraph and leaves the project. B receives the edit, updates the second paragraph and synchronizes it.
2. A returns and undoes the first edit. Check both paragraphs on B, reopen on A and redo. B then replaces the first paragraph while A is away.
3. A returns and presses Undo and Redo. Read both paragraphs again on each desktop.

**Ожидается**  A's first Undo reaches B while B's second paragraph survives. Redo restores A's text. Once B replaces that text, neither command brings back an old version or changes B's other paragraph.

## workspace.switch-with-response-pending

workspace.space-menu, workspace.switch · high

1. Save a paragraph, hold an incoming update for the neighbouring note, close the editor and select another project while the response is pending.
2. Release the response. Check the note with the same ID in the destination project. Return to the source project and reopen both notes.

**Ожидается**  The switch completes once. The destination keeps its own note and Undo history. After returning, the local edit is undoable, redo survives closing again, and the peer's neighbouring note stays intact.

## workspace.offline-independent-notes

workspace.space-menu, workspace.switch · high

1. Stop the server. Change the title and text of a different note on each client and close both editors.
2. Restart the server, wait for both new titles and reopen both notes on each client.

**Ожидается**  Both clients receive both complete edits without requiring a conflict decision.

## workspace.live-conflict-undo

workspace.space-menu, workspace.switch · high

1. Stop the loopback server. Write different endings in the same note on two clients, close the peer's editor, and restart the server while the first editor remains open.
2. With a conflict pending, undo and redo local input, append a final phrase, close the editor and inspect both versions. Choose Decide later, switch projects and return, then open the comparison from connection details.
3. Apply the local version, reopen the note, undo the last local phrase and redo it. Read the result on the other computer.

**Ожидается**  Both conflict previews include the complete latest edits. Choosing the unchanged local version preserves its typing history. Undo and redo work on the final phrase, and both computers receive the selected text.

## workspace.live-sync-undo

workspace.space-menu, workspace.switch · high

1. Edit a paragraph on desktop A. Rename a neighbouring note on desktop B and wait for its new title to reach the open editor's sidebar.
2. Undo and redo the paragraph edit. Switch to Personal, open its note with the same ID and press Undo. Return to the shared note, undo, reopen and redo.
3. Inspect the text on B and in a fresh download. Restart A and press Undo before typing.

**Ожидается**  Undo survives switching projects, redo survives closing again, and the other project's text is intact. A fresh process starts with empty history. The local paragraph and the peer's title survive restart and converge through the server.

## workspace.recheck-late-preview

workspace.space-menu, workspace.switch · high

1. Delay two successive conflict responses. Type and save during each request, then close the editor before the second response arrives.
2. Read the first conflict dialog, choose the local version, switch away and back, and press Undo in the reopened editor.

**Ожидается**  The first selectable local preview includes everything already saved. The choice applies once. Reopening preserves the local typing history and redo restores the complete text.

## workspace.typing-during-merge

workspace.space-menu, workspace.switch · high

1. Save a local paragraph. Hold the desktop bridge response to an independent change in a second note, type another paragraph and undo and redo that input.
2. Finish the merge, close the editor, open the other project and press Undo in a note with the same ID. Return to the first project and reopen both notes.

**Ожидается**  Undo and redo affect only local typing during the merge and after returning. The independent peer edit survives, and the other project's matching note ID has a separate history.

## workspace.defer-conflict-switch

workspace.space-menu, workspace.switch · high

1. Edit the same note locally and on the peer. With the conflict pending, undo and redo local input, type another word and return to the map.
2. Defer the decision, switch projects and return. Choose a peer version that contains the full local phrase plus its own ending. Reopen and press Undo and Redo.

**Ожидается**  The conflict preview includes the last local word and the peer's version before and after switching. The chosen peer branch retains the entire phrase and its ending through Undo and Redo.

## workspace.demo-extension-return

workspace.space-menu, workspace.demo, workspace.extensions, workspace.open-extension, workspace.back-extension, workspace.switch · medium

1. Switch from Personal to the Demo map and open Tag spectrum.
2. Go back to All extensions, close the manager and switch back to Personal.
3. Inspect the sidebar and open the original note.

**Ожидается**  The demo shows its own notes and tags. Returning to the list closes the extension view. Personal contains only the original note with its original text.

## workspace.follow-system

workspace.settings, workspace.system, workspace.dark, workspace.light, workspace.dismiss · medium

1. Open Settings with the system preference active.
2. Switch the OS color scheme while Settings is open.
3. Select Dark; change the OS to light, close, and reload.
4. Choose Light, then System, and change the OS again.

**Ожидается**  The live palette follows the OS only in System mode. The explicit choice and selected radio survive reopening.

## workspace.language-reload

workspace.language, workspace.help, workspace.help-key, workspace.dismiss · medium

1. Switch English to Russian.
2. Open Controls with F1, dismiss it, and reload.
3. Switch back to English and open Controls by mouse.

**Ожидается**  Headings and help change language immediately, the preference survives reload, and the note title remains unchanged.

## workspace.local-status

workspace.status, workspace.status-dismiss, workspace.status-outside, workspace.settings · medium

1. Open local storage status, read the details, and press Escape.
2. Reopen the status, then click Settings outside it.

**Ожидается**  The footer reports local storage without a server address. Escape returns keyboard focus to the footer; clicking Settings opens only that dialog.

## workspace.create-cancel

workspace.space-menu, workspace.new, workspace.name, workspace.cancel · medium

1. Start creating a space and enter only whitespace.
2. Enter a valid name and cancel.
3. Open the switcher again.

**Ожидается**  Create stays disabled for whitespace, becomes enabled for the valid name, and cancelling leaves the catalog and active space untouched.

## workspace.space-roundtrip

workspace.space-menu, workspace.new, workspace.name, workspace.create, workspace.switch · high

1. Create a space with leading and trailing spaces by pressing Enter.
2. Switch back to Personal, inspect the original note, and switch to the new space.
3. Reload.

**Ожидается**  The trimmed name survives restart, the new space is empty, and the original note remains in Personal.

## workspace.remove-cancel

workspace.space-menu, workspace.new, workspace.name, workspace.create, workspace.manage, workspace.remove, workspace.keep · high

1. Create a second space, switch back to Personal and request removal of the second space.
2. Cancel the confirmation and reopen the space.

**Ожидается**  The existing note and the second space both remain available and no deletion is applied.

## workspace.remove-local

workspace.space-menu, workspace.new, workspace.name, workspace.create, workspace.manage, workspace.remove, workspace.confirm · high

1. Create a second local space.
2. Delete that active test space after confirmation.
3. Reload, inspect the switcher, and open the original note.

**Ожидается**  The deleted space is absent; Personal remains active and its original note still opens with the same content.

## workspace.tag-roundtrip

workspace.extensions, workspace.open-extension, workspace.tag, workspace.all-tags, workspace.open-tag-note · medium

1. Open the built-in tag explorer with two tagged notes.
2. Open a shared tag and return to All tags.
3. Open the same tag again and follow the second note.

**Ожидается**  Both notes are listed for the tag. The selected note opens in the editor and the extension overlay closes.

## workspace.bad-import-retry

workspace.extensions, workspace.import, workspace.apply-language, workspace.language · medium

1. Choose a malformed JSON file, then a valid language pack in the same dialog.
2. Apply the pack, close the dialog and reload.

**Ожидается**  The first attempt shows an import error without installing anything. The second translates the sidebar and the selection survives reload.

## workspace.update-identity

workspace.extensions, workspace.import, workspace.update-pack, workspace.apply-language · high

1. Install a test language pack. In Update, select a pack with a different ID.
2. Retry with the same ID/locale and a changed translation, then activate it.

**Ожидается**  The unrelated update is rejected; only one pack remains, with the new translation.

## workspace.remove-active-language

workspace.extensions, workspace.import, workspace.apply-language, workspace.remove-pack, workspace.language · medium

1. Install and activate a language pack, then remove that active pack.
2. Inspect the sidebar language selector and reload.

**Ожидается**  The removed locale vanishes, the interface switches to a built-in language and all notes survive.

## workspace.download-template

workspace.extensions, workspace.template · low

1. Download the language template from Extensions and parse the resulting JSON.
2. Dismiss the manager and check the active language.

**Ожидается**  A nonempty language manifest with a messages dictionary is downloaded; no new locale is installed or selected.
