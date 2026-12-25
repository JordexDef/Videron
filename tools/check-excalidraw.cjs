// Optional, offline once prepared. Dependencies are isolated in .local/excal-check.
// Input comes from tests/canvas_exchange.rs, never from a user workspace.
const fs = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");
const dir = path.join(__dirname, "..", ".local", "excal-check");
const load = require("node:module").createRequire(path.join(dir, "check.cjs"));
const { JSDOM } = load("jsdom");
const { buildSync } = load("esbuild");

function editor() {
  const bundle = buildSync({
    absWorkingDir: dir,
    stdin: {
      contents: 'export { restore, newElementWith, serializeAsJSON } from "@excalidraw/excalidraw";',
      resolveDir: dir,
    },
    define: { "process.env.NODE_ENV": '"production"' },
    format: "iife",
    globalName: "editor",
    platform: "browser",
    write: false,
    bundle: true,
    logLevel: "silent",
  });
  const dom = new JSDOM("", {
    url: "http://localhost/",
    runScripts: "outside-only",
    pretendToBeVisual: true,
  });
  const win = dom.window;
  win.matchMedia = () => ({ matches: false, addListener() {}, removeListener() {} });
  const { createCanvas } = load("@napi-rs/canvas");
  win.HTMLCanvasElement.prototype.getContext = function(type) {
    return type === "2d" ? createCanvas(this.width, this.height).getContext(type) : null;
  };
  win.TextEncoder = TextEncoder;
  win.TextDecoder = TextDecoder;
  win.eval(bundle.outputFiles[0].text);
  return { api: win.editor, close: () => win.close() };
}

function check() {
  const { api, close } = editor();
  try {
    const source = JSON.parse(fs.readFileSync(path.join(dir, "source.excalidraw"), "utf8"));
    const { elements, appState, files } = api.restore(source, null, null, {
      repairBindings: true,
      refreshDimensions: false,
    });
    const moved = elements.map((e) =>
      e.id === "sheet" ? api.newElementWith(e, { x: e.x + 37 }) : e,
    );
    const output = api.serializeAsJSON(moved, appState, files, "local");
    const saved = JSON.parse(output);
    assert.equal(saved.elements.length, source.elements.length);
    assert.equal(saved.elements.find((e) => e.id === "sheet").x, 377);
    assert.equal(Object.keys(saved.files).length, 1);
    assert.ok(!output.includes("private"));
    fs.writeFileSync(path.join(dir, "saved.excalidraw"), output);
    console.log("Editor restored and saved", saved.elements.length, "elements.");
  } finally {
    close();
  }
}

try {
  check();
} catch (error) {
  console.error(error.stack.slice(0, 1000));
  process.exitCode = 1;
}
