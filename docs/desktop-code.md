# Working on the Videron desktop client

[Русский](desktop-code.ru.md) · [Home](../README.md)

Start with what the user did. The window owns the current selection and the view. A note or folder is identified by its ID. A row number, node index or screen position is valid only for the current projection.

## Find the right module

| What you want to change | Start here | Related behaviour |
| --- | --- | --- |
| App startup, initial state and window lifetime | [main.rs](../src/main.rs) | [Window placement](../src/display/placement.rs) |
| The order in which the window is drawn | [shell.rs](../src/shell.rs) | [Active surface](../src/shell/surface.rs), [file and demo controls](../src/shell/standalone.rs) |
| What a mouse gesture or shortcut does | [pointer.rs](../src/shell/pointer.rs), [keyboard.rs](../src/shell/keyboard.rs) | [Command dispatch](../src/shell/commands.rs), [shortcut mapping](../src/shortcuts.rs) |
| Library tree, selection and tabs | [Rows](../src/explorer/rows.rs), [navigation](../src/explorer.rs) | [Tab state](../src/tab_session.rs), [keyboard navigation](../src/tree_keys.rs) |
| Map links and notes | [Frame preparation](../src/draw.rs), [lines](../src/lines.rs), [note shapes](../src/draw/note.rs) | [Forces](../src/layout.rs) and [board edits](../src/board.rs) |
| Colours and short transitions | [Palette](../src/draw/palette.rs), [map transitions](../src/map_transition.rs) | [Notices](../src/shell/feedback.rs), [control animation](../src/session_panel/motion.rs) |
| Editing vs reading | [Formatting toolbar](../src/editor_bar/toolbar.rs), [document](../src/editor_doc.rs) | [Editor lifetime](../src/editor_host.rs), [read-only preview](../src/shell/preview.rs) |
| Saving, switching and locking | [Autosave](../src/autosave.rs), [session](../src/session.rs) | [UI and disk handoff](../src/persist_ui.rs), [storage](../src/storage.rs) |

If a pasted group is clipped, check three calculations. [Keyboard paste](../src/note_copy.rs) resolves the destination folder and passes half the viewport size in pixels. [Vacancy search](../src/creation.rs) converts the available space to map coordinates and accounts for the bounds of the whole group. [The selection bar](../src/workspace.rs) is positioned in pixels relative to those bounds. [The bottom-right corner test](../src/note_copy_checks.rs) checks both camera stability and visibility of the copies.

## Follow an edit across modules

| Interaction | Control flow | Important invariant |
| --- | --- | --- |
| Move a frame into a folder, then undo | [Pointer and drop target](../src/explorer/drag.rs) → [commands](../src/board/commands.rs) → [transfer](../src/board/transfer.rs) → [transaction](../src/board/transaction.rs) → [history](../src/board/history.rs) | Validate all affected pages before writing. A failed drop must leave the previous action available for undo. |
| Select and type across formatting runs | [UTF-8 selection](../src/editor_doc/selection.rs) → [input](../src/editor_doc/input.rs) → [fragments](../src/editor_doc/fragments.rs) → [undo](../src/editor_doc/undo.rs) | Preserve fields unknown to this editor. Test byte positions with several scripts, line breaks and emoji. |
| Search, then switch workspace | [Requests](../src/library_search/request.rs) → [dialog](../src/library_search/panel.rs) → [visible rows](../src/library_search/results.rs) | Check identity before presenting a result. The [local picker](../src/library_search/picker.rs) handles Unicode expansion separately. |
| Switch tabs or spaces | [Tab strip](../src/explorer/strip.rs), [navigation panes](../src/explorer/panes.rs), [header](../src/library_panel/chrome.rs), [catalogue](../src/library_panel/catalog.rs), [forms](../src/library_panel/forms.rs) | Keep commands and stable IDs independent of where the controls are drawn. |
| Group open tasks by source | [Index](../src/workspace_tasks/index.rs) → [filters](../src/workspace_tasks/filters.rs) → [source legend](../src/workspace_tasks/sources.rs) → [virtual list](../src/workspace_tasks/panel.rs) | Each open item belongs to one source. Filtering reuses the same counts and preserves the jump back to the original block. |

## Fonts, surfaces and charts

[Typography](../src/typography.rs) registers the static desktop faces from [Inter 4.1](https://github.com/rsms/inter/releases/tag/v4.1) locally. Include the [font licence](../assets/inter/LICENSE.txt) with distributions. Keep document and drawing metrics independent of the UI family. Change neutral tones, dividers and active states in [the palette](../src/draw/palette.rs). [Floating surfaces](../src/surfaces.rs) provide the radius, edge and shadow. The caller owns layout, focus and input.

The [trend renderer](../src/map_metrics_ui/paint/trend.rs) reads the same cached series in the list and on the map. A gap breaks the line and suppresses a change across it. A zero is a valid observation. The source remains a table in a note. Only public, visible rows in a wide list request a plot.

## Where the data lives

[lib.rs](../src/lib.rs) exposes the map model and the library modules. [main.rs](../src/main.rs) binds them to GPUI. Keep document changes in the model so that saving, undo and loading an older file can be tested without drawing the window.

| Scenario | Entry points | Rule to preserve |
| --- | --- | --- |
| Edit a text or canvas note | [Editor](../src/editor.rs), [canvas](../src/canvas_editor.rs), [canvas operations](../src/canvas_model.rs) | The editor owns the undo timeline. The map contains only a preview. |
| Work on large files | [Data editor](../src/data_editor.rs), [text buffer](../src/data_buffer.rs), [CSV and TSV](../src/delimited.rs) | Keep offsets in the unit expected by the buffer. A UTF-8 byte is not necessarily a character. |
| Dictate an entry | [Quick entry](../src/quick.rs), [audio](../src/voice.rs) | Draft changes stay separate until the user submits the entry. |
| Find and export notes | [Workspace search](../src/full_text.rs), [import](../src/note_import.rs), [export](../src/note_export.rs), [copy for AI](../src/ai_copy.rs) | Each operation has its own visibility rules. Use its filtered data. |
| Persist a change | [Writable document](../src/storage_editor.rs), [save queue](../src/autosave.rs), [vault](../src/vault.rs) | A finished write confirms its own snapshot. More recent edits can still be pending. |
| Receive a remote edit | [Events](../src/server_events.rs), [sync client](../src/sync_server.rs), [three-way merge](../src/shared_merge.rs) | A notification triggers a version check. Preserve local changes during the exchange. |
| Run a tool | [Extensions](../src/extensions.rs), [MCP](../src/mcp.rs), [ACP](../src/acp.rs) | Check the scope of each grant and its lifetime, including lock and workspace switch. |

## Follow one interaction

1. A click or keyboard command changes the current selection. The tree and map share note identities. Keyboard focus can move independently of selection.
2. The [surface](../src/shell/surface.rs) computes `MapSelection` once for a map frame. A selected drawing counts toward the total. Only a single selected note enables note-specific actions.
3. [Docking](../src/docking.rs) supplies the page, camera and focus to `Frame::prepare`. Highlighting uses visible links only. It never writes to the graph. The base layer remains reusable while the pointer moves.
4. A visual change ends after the transition. A document change goes through the editor or board history and the save queue. Do not write to storage from paint callbacks.

## Verify the change

Run in the project root using the [build setup](../README.md). These examples cover the core model, the native window and selected interaction chains.

```sh
cargo fmt --all -- --check
cargo test --locked --lib --bin videron-map --test layout --test board --test legacy_table
cargo test --locked --features screenshots --test library_restart -- note_tabs_restore tree_batch_selection editor_text_controls map_transition_from_map --test-threads=1
```

The window tests use disposable profiles. Inspect the paired screenshots in `output` for clipping, inactive states and focus visibility. Verify reduced motion separately. Take timing samples from an optimized build after all compilers and other test processes have finished. The [measurement log](performance-10.58.ru.md) explains the limits of the numbers.
