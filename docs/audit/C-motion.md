# Анимации и источники кадров

Механический указатель к визуальной ревизии. requestAnimationFrame включает разовые измерения DOM, setInterval включает служебные таймеры. Для переходов приведена декларация, для JS — строка вызова.

| Тип | Имя или операция | Строка |
| --- | --- | --- |
| requestAnimationFrame | if(flight && graph.target===flight)requestAnimationFrame(cue); | frontend/app.js:3815 |
| requestAnimationFrame | scrollFrame = requestAnimationFrame(() => { | frontend/area-drag.js:81 |
| requestAnimationFrame | function schedule() { if (!raf) raf = requestAnimationFrame(place); } | frontend/area-picker.js:127 |
| animation | vb-caption-flash 2.2s linear | frontend/board.css:20 |
| keyframes | vb-caption-flash | frontend/board.css:25 |
| requestAnimationFrame | richLayoutFrame = requestAnimationFrame(() => { | frontend/board.js:1711 |
| requestAnimationFrame | function schedule() { if (!raf) raf = requestAnimationFrame(position) } | frontend/canvas-text-toolbar.js:14 |
| transition | opacity .12s ease-out | frontend/credential-block.css:168 |
| requestAnimationFrame | if(!frame && !finished)frame=requestAnimationFrame(()=>{frame=0;void draw()}) | frontend/delimited-grid.js:237 |
| requestAnimationFrame | if (scroll.scrollTop!==previous) frame = win.requestAnimationFrame(update) | frontend/editor-text-move.js:105 |
| requestAnimationFrame | if (!frame) frame=win.requestAnimationFrame(update) | frontend/editor-text-move.js:145 |
| requestAnimationFrame | frame = requestAnimationFrame(()=>{ | frontend/editor-text-selection.js:133 |
| animation | ve-save-check .22s ease-out both | frontend/editor.css:99 |
| keyframes | ve-save-check | frontend/editor.css:100 |
| animation | ve-search-fade 2.2s linear both | frontend/editor.css:115 |
| animation | none | frontend/editor.css:117 |
| keyframes | ve-search-fade | frontend/editor.css:122 |
| animation | none | frontend/editor.css:123 |
| transition | background .12s,color .12s | frontend/editor.css:152 |
| animation | ve-move-landed .9s ease-out both | frontend/editor.css:232 |
| keyframes | ve-move-landed | frontend/editor.css:233 |
| requestAnimationFrame | if(pending.size)frame=requestAnimationFrame(draw); | frontend/folder-tiles.js:76 |
| requestAnimationFrame | if(pending.size&&!frame)frame=requestAnimationFrame(draw); | frontend/folder-tiles.js:90 |
| requestAnimationFrame | this.frame = requestAnimationFrame(t => this.tick(t)); | frontend/graph.js:1651 |
| transition | border-color 120ms | frontend/inline-board.css:11 |
| animation | open-map-folder .15s ease-out | frontend/map-folders.css:16 |
| animation | none | frontend/map-folders.css:22 |
| transition | border-color .14s,transform .14s,box-shadow .14s | frontend/map-folders.css:184 |
| transition | none!important | frontend/map-folders.css:202 |
| keyframes | open-map-folder | frontend/map-folders.css:207 |
| animation | none | frontend/map-folders.css:208 |
| requestAnimationFrame | function schedule() { if (!frame) frame = requestAnimationFrame(paint); } | frontend/map-metrics.js:151 |
| animation | map-read-in .16s ease-out | frontend/map-reading.css:12 |
| keyframes | map-read-in | frontend/map-reading.css:63 |
| animation | none | frontend/map-reading.css:64 |
| animation | route-appear .14s ease-out | frontend/map-routes.css:104 |
| keyframes | route-appear | frontend/map-routes.css:105 |
| transition | opacity .1s,transform .12s | frontend/note-tabs.css:140 |
| animation | tab-dwell .5s linear | frontend/note-tabs.css:152 |
| keyframes | tab-dwell | frontend/note-tabs.css:154 |
| animation | none | frontend/note-tabs.css:155 |
| transition | none | frontend/note-tabs.css:194 |
| requestAnimationFrame | frame = requestAnimationFrame(scrollDrag); | frontend/note-tabs.js:295 |
| requestAnimationFrame | if (!frame) frame = requestAnimationFrame(scrollDrag); | frontend/note-tabs.js:326 |
| animation | note-title-drift calc(var(--duration) * .5) ease-in-out var(--delay) 2 alternate | frontend/note-title-spoiler.css:41 |
| keyframes | note-title-drift | frontend/note-title-spoiler.css:49 |
| animate | animation = surface.animate(closing ? [full, circle] : [circle, full], { | frontend/note-transition.js:60 |
| requestAnimationFrame | if (follow && !scrollFrame) scrollFrame = requestAnimationFrame(()=>{ | frontend/python-terminal.js:147 |
| requestAnimationFrame | requestAnimationFrame(()=>{ | frontend/quick-note-editor.js:348 |
| requestAnimationFrame | function scheduleDraw() { if (frame == null) frame = requestAnimationFrame(draw) } | frontend/search-reveal.js:140 |
| animation | vs-search-spin .9s linear infinite | frontend/search.css:72 |
| keyframes | vs-search-spin | frontend/search.css:73 |
| requestAnimationFrame | requestAnimationFrame(()=>{if(mounted())rename.focus()}) | frontend/server-project-picker.js:114 |
| transition | opacity .12s ease-out, background-color .12s ease-out | frontend/stage-controls.css:53 |
| transition | opacity .12s ease-out | frontend/stage-controls.css:54 |
| transition | background-color .14s,color .14s,border-color .14s | frontend/style.css:24 |
| transition | opacity .15s ease | frontend/style.css:34 |
| animation | map-agent-breathe 1.8s ease-in-out infinite | frontend/style.css:176 |
| keyframes | map-agent-breathe | frontend/style.css:177 |
| animation | map-return-fade 650ms ease-out both | frontend/style.css:180 |
| keyframes | map-return-fade | frontend/style.css:181 |
| animation | menu-appear 110ms ease-out | frontend/style.css:283 |
| animation | toast-appear 150ms ease-out | frontend/style.css:284 |
| keyframes | menu-appear | frontend/style.css:285 |
| keyframes | toast-appear | frontend/style.css:286 |
| requestAnimationFrame | function schedule() { if (!frame) frame = requestAnimationFrame(place); } | frontend/table-canvas-footer.js:53 |
| requestAnimationFrame | frame = requestAnimationFrame(() => { frame = 0; update(true); }); | frontend/table-fill-gesture.js:138 |
| animate | cell.animate([{backgroundColor:tint, offset:0}, {backgroundColor:tint, offset:reduced ? 1 : .78}, | frontend/table-view.js:584 |
| requestAnimationFrame | frame = requestAnimationFrame(scrollEdge); | frontend/table-view.js:882 |
| requestAnimationFrame | if (!frame) frame = requestAnimationFrame(scrollEdge); | frontend/table-view.js:892 |
| requestAnimationFrame | if (before !== scroll.scrollTop) scrollFrame = requestAnimationFrame(showDestination) | frontend/vertical-reorder.js:87 |
| requestAnimationFrame | frame = requestAnimationFrame(update); | frontend/voice-capture.js:119 |
| requestAnimationFrame | frame = requestAnimationFrame(update); | frontend/voice-capture.js:122 |
| setInterval | const devicePoll = mac && setInterval(refreshMicrophones, 1500); | frontend/voice-settings.js:187 |
| requestAnimationFrame | requestAnimationFrame(()=>{ | frontend/workspace-conflicts.js:457 |
| requestAnimationFrame | await new Promise(resolve => requestAnimationFrame(() => setTimeout(resolve, 0))); | frontend/workspace-note-export.js:91 |
| requestAnimationFrame | requestAnimationFrame(()=>{if(box.isConnected && !actions.hidden)manage.focus()}) | frontend/workspace-server-ui.js:90 |
| requestAnimationFrame | requestAnimationFrame(()=>{if(box.isConnected && actions.hidden)picker.focus()}) | frontend/workspace-server-ui.js:104 |
| requestAnimationFrame | requestAnimationFrame(()=>{if(box.isConnected && !verified)focusFirstField()}) | frontend/workspace-server-ui.js:252 |
| requestAnimationFrame | requestAnimationFrame(()=>{if(input.isConnected)input.focus()}) | frontend/workspace-server-ui.js:430 |
| animation | workspace-status-spin .9s linear infinite | frontend/workspace-status.css:43 |
| keyframes | workspace-status-spin | frontend/workspace-status.css:46 |
| animation | none  | frontend/workspace-status.css:48 |
| animation | ve-send-arrow 1s .45s ease-out 2 | frontend/workspace-status.css:83 |
| keyframes | ve-send-arrow | frontend/workspace-status.css:84 |
| animation | workspace-orbit 1s linear infinite | frontend/workspace-ui.css:62 |
| keyframes | workspace-orbit | frontend/workspace-ui.css:64 |
