// Injected at the end of app.js in the disposable build only. A hidden
// controller may suspend requestAnimationFrame, so drive the normal tick
// synchronously. Do not bypass preview caches or replace canvas methods.
async function desktopProbe() {
  const expect = (condition, message) => { if (!condition) throw new Error(message); };
  const frame = () => {
    if (graph.frame) cancelAnimationFrame(graph.frame);
    graph.tick(performance.now());
    graph.canvas.getBoundingClientRect(); // include any synchronous DOM layout
  };
  const sample = (action) => {
    const start = performance.now();
    action();
    frame();
    return performance.now() - start;
  };
  const archive = () => document.querySelector('#areas .area-tree-row[data-area-id="archive"]');
  const center = element => {
    const rect = element.getBoundingClientRect();
    return {clientX:rect.left + rect.width / 2, clientY:rect.top + rect.height / 2};
  };
  const camera = zoom => graph.restoreCamera({x:4950, y:4950, zoom});
  const showMap = () => {
    graph.setVisible(true);
    mapFolders.setVisible(true);
    graph.resize();
  };

  (await import('./theme.js')).setTheme('dark');
  await document.fonts.ready;
  showMap();
  expect(native && ready && showingMap(), 'expected an active Wails workspace');
  expect(graph.nodes.size === 10000 && graph.edges.length === 19800,
    'bad fixture: ' + graph.nodes.size + ' nodes, ' + graph.edges.length + ' edges');
  expect(archive() && workspace().areas.some(a => a.id === 'archive' && a.parentId === 'inbox'),
    'missing Archive under Inbox in sidebar');
  expect(graph.view.links && !graph.view.manualLayout, 'expected linked overview');
  expect(innerWidth === 1220 && innerHeight === 840, 'unexpected viewport ' + innerWidth + 'x' + innerHeight);
  camera(.055);
  // Pinned fixture, advance until the initial solver sleeps before measuring idle.
  while (graph.remaining > 0) graph.step();
  frame();
  await native.BenchReady(JSON.stringify({
    engine:'Wails/WebView2', nodes:graph.nodes.size, edges:graph.edges.length,
    width:innerWidth, height:innerHeight, map_width:graph.width, map_height:graph.height,
    dpr:devicePixelRatio, theme:document.documentElement.dataset.theme, hidden:document.hidden,
    zoom:graph.zoom, preview_supported:graph.zoomPreview.supported,
    timing:'JS performance.now: input + Graph.tick + synchronous layout, excludes compositor, present and vsync'
  }));

  showMap();
  camera(.055);
  frame();
  const wheel = {...center(graph.canvas), deltaMode:0, deltaY:-2.4, preventDefault(){}};
  const zoom_ms = [], drag_ms = [];
  let preview_frames = 0;
  for (let i = -10; i < 60; i++) {
    const ms = sample(() => graph.wheel(wheel));
    if (i >= 0) {
      zoom_ms.push(ms);
      if (graph.zoomPreview.cropped) preview_frames++;
    }
  }
  const zoom_end = graph.zoom;
  expect(Math.abs(zoom_end - .055 * Math.exp(.00165 * 2.4 * 70)) < 1e-6, 'wheel did not zoom');
  library.view.manualLayout = true;
  graph.setView(library.view);
  camera(.4);
  const ids = new Set();
  for (let y = 45; y < 55; y++) for (let x = 45; x < 55; x++) ids.add('n' + (100*y + x));
  graph.changeSelection(ids);
  frame();
  const node = graph.nodes.get('n5050'), rect = graph.canvas.getBoundingClientRect();
  const x = rect.left + node.screenX, y = rect.top + node.screenY;
  const to = center(archive());
  const point = t => ({
    button:0, pointerType:'mouse', pointerId:1, preventDefault(){},
    clientX:x + t * (to.clientX - x), clientY:y + t * (to.clientY - y)
  });
  // Synthetic input has no OS-owned pointer to capture. Only skip that call.
  graph.canvas.setPointerCapture = () => {};
  try { graph.pointerDown(point(0)); }
  finally { delete graph.canvas.setPointerCapture; }
  expect(graph.drag?.node === node, 'missed n5050');
  for (let i = 1; i <= 60; i++) drag_ms.push(sample(() => graph.pointerMove(point(i/60))));
  expect(graph.drag?.mobileMembers?.length === 100 && archive().classList.contains('area-drop-target'),
    '100-note drag did not reach Archive');
  const drop_ms = sample(() => graph.pointerUp(point(1)));
  const moved = workspace().notes.filter(n => n.areaId === 'archive');
  expect(moved.length === 100 && moved.every(n => ids.has(n.id)) &&
    workspace().notes.length === 10000 && graph.nodes.size === 9900, 'incorrect move: ' + moved.length);
  await native.BenchResult(JSON.stringify({
    zoom_ms, drag_ms, drop_ms, moved:moved.length, preview_frames, zoom_end, after_nodes:graph.nodes.size
  }));
  window.runtime.Quit();
}
