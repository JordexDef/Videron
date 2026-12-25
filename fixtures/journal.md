# Journal and attachment compatibility fixture

Open [Videron.space](journal/Videron.space) from the **journal** directory. Keep the adjacent `.videron-sync` directory with it. All data, including the PNG landscape, is synthetic. Use a disposable copy if testing a client that writes to the workspace.

The workspace **Северный берег** contains two linked notes. **Полевой журнал** (`log`) contains a heading, a paragraph, `coast.png` (384 × 112), the **Маршрут** table, a legacy drawing with three rings joined by two strokes, and `route.csv`. **Схема пути** (`scheme`) is a canvas. The same picture appears above a route from **Маяк** to **Бухта**. The distance appears above the arrow and the **Запасы** table sits on the right. Both tables use `=SUM(B2:B3)` in B4. Only the canvas table shows row numbers and column letters.

| Version | Revision prefix | Distance, km | Water, L | PNG bytes | CSV bytes |
| --- | --- | ---: | ---: | ---: | ---: |
| Current | `5e1bfeab` | 18 | 10 | 40,521 | 45 |
| Previous | `554b8302` | 15 | 9 | 40,476 | 45 |
| First | `75b1932e` | 12 | 8 | 1,449 | 44 |

The first revision stores each note as a single value. The next two store the large image string separately. Each revision references its own image from both notes. The history contains three revision manifests and nine objects in total.

## Expected SHA-256 after decoding

| Version | PNG | CSV |
| --- | --- | --- |
| Current | `4c52b99c8485acd66b52774d816b0956a8956860a5bc465c0a052e5c0c2b3501` | `213743b0d3ca6a80e95b8cb17fb7a43cd2afe3741cc4db75e212eb489fe8308a` |
| Previous | `b5d526c7cfe0658260dd589b0ff24cccac51adbff25925cbe9a8eead71d518ed` | `245812c830ac033136d7a5ae8a75c90de73b6bb18fdbfb28efc7b4d387d4c5ef` |
| First | `1d1d431a87bddff26a8e2cc517b4d6406e5456254902155831a0d65cdc42a786` | `4791b2f7a7099ff03e23348f3896796603e0f5b41913cbd51cb27066645d4417` |

## Original client cross-check

The original JavaScript helpers created and validated all three payloads. An isolated copy of the Go store wrote the workspace with `Create`, `Poll` and `SaveBranch`. The original `Open`, `readRevision` and `materialize` methods recovered the saved payloads. The hashes above refer to the raw decoded files. Regenerating a workspace gives it a new lineage and revision IDs.

Both notes from all three revisions opened in the original frontend in light and dark themes in Chromium and WebKit. Checks covered the two B4 values, the embedded PNG source and dimensions, and the downloaded CSV bytes. This exercise used local browser storage in disposable contexts, without native file dialogs or a network server for synchronization.
