// Compare the native reader with the original client using only synthetic notes.
import { deepStrictEqual, strictEqual } from "node:assert";
import { execFileSync } from "node:child_process";
import { preferredFragment, readingFragments } from "../../Videron/frontend/map-reading.js";

const paragraph = (...parts) => ({ type: "paragraph", runs: parts.map(text => ({ text })) });
const heading = text => ({ ...paragraph(text), type: "heading" });
const code = text => ({ type: "code", text });
const drawing = (...elements) => ({ type: "drawing", board: { elements } });
const table = (id, name, cells) => ({
  type: "table", id, name, rows: 5, cols: 6, headerRows: [0], headerCols: [1], cells,
});
const image = {
  type: "image", alt: "  Сто   пикселей ",
  src: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=",
};
const canvas = [
  { type: "rect", id: "shape", label: "Подпись 🪐" },
  { type: "text", id: "area", body: [heading("Заголовок"), paragraph("Дубль"), image, code("a=1"), paragraph("Дубль")] },
  { type: "text", text: "Без id" },
  { ...image, id: "image" },
  table("data", "План", { A1: "Город", B2: "8", C2: "=B2+1", D4: "=F5*2", F5: "7" }),
];
const address = ({ key, path, kind }) => ({ key, path, kind });
const cases = [], expected = [];
function check(name, note, previous = []) {
  const items = readingFragments(note);
  // Test exact keys, a stale fingerprint after edits, and a missing fragment.
  const preferences = [null, { key: "missing", path: "body/999", kind: "text" }, ...previous];
  for (const item of items) preferences.push(address(item), { ...address(item), key: "edited" });
  cases.push({ name, note, preferences });
  expected.push({
    fragments: items.map(f => ({
      address: address(f), text: f.text ?? f.label, heading: !!f.heading, task: f.taskState ?? null,
      table: f.kind === "table" ? { rows: f.rows(), headerRows: f.headerRows, headerCols: f.headerCols } : null,
    })),
    choices: preferences.map(pref => {
      const f = preferredFragment(items, pref);
      return f ? { key: f.key, pinned: !!pref && (pref.key === f.key || pref.path === f.path) } : null;
    }),
  });
  return items.map(address);
}

check("empty", {});
check("sealed", { sealed: "placeholder", plain: "never visible", body: [paragraph("hidden")] });
check("legacy", { plain: "One\r\n\nМосква 🐈\nМосква 🐈" });
check("tags and headings", { body: [heading("Title"), paragraph("#tag #два"), paragraph(" Три", " 📝 "), code("x")] });
check("headings only", { body: [heading("A"), { ...heading("B"), type: "subheading" }] });
check("tasks", { type: "quick", body: ["pending", "done", "cancelled"].map(taskState =>
  ({ ...paragraph("Повтор"), listStyle: "task-choice", taskState })) });
check("attachments and skipped blocks", { body: [
  { type: "credentials", rows: [] }, { type: "image", src: "https://example.invalid/a.png" },
  image, image, { type: "attachment", name: "folder/смета.pdf" }, { type: "attachment", name: "смета.pdf" },
] });
check("canvas", { type: "canvas", board: { elements: canvas } });
check("embedded drawing", { body: [paragraph("Вводная"), drawing(...canvas), { type: "drawing", strokes: [{}] }] });
check("same table id across drawings", { body: [
  drawing(table("same", "Sales", { A1: "3" })), drawing(table("same", "Total", { A1: "=Sales!A1*2" })),
] });
check("same labels and table names", { type: "canvas", board: { elements: [
  table("first", "Итог", { A1: "first" }), table("second", "Итог", { A1: "second" }),
  { type: "text", id: "one", text: "Итог" }, { type: "text", id: "two", text: "Итог" },
] } });
for (const length of [0, 1, 958, 959, 960, 961, 4000]) {
  check("data " + length, { type: "data", dataText: "я".repeat(length) });
}
for (const word of ["новая", "🐝", "е\u0308", "雪", "👩‍🚀", "a".repeat(960) + "b"]) {
  const body = [heading("Начало"), paragraph("   ", word), paragraph("Ещё"), paragraph(word), { ...paragraph(word), type: "quote" }];
  const prefs = check("before " + cases.length, { type: "text", body });
  check("insert " + cases.length, { body: [paragraph("Новый абзац"), ...body] }, prefs);
  check("edit " + cases.length, { body: [body[0], paragraph("Правка"), body[2]] }, prefs);
}
const actual = JSON.parse(execFileSync("cargo", [
  "run", "--quiet", "--release", "--locked", "--no-default-features", "--example", "check_reading",
], {
  cwd: new URL("../", import.meta.url), windowsHide: true,
  input: JSON.stringify(cases), encoding: "utf8", maxBuffer: 8 * 1024 * 1024,
}));
strictEqual(actual.length, cases.length);
for (const [i, test] of cases.entries()) {
  try {
    deepStrictEqual(actual[i], expected[i]);
  } catch (error) {
    console.error("Map reading mismatch in " + test.name);
    throw error;
  }
}
console.log("Map reading matches for %d notes, %d fragments and %d choices.", cases.length,
  expected.reduce((n, c) => n + c.fragments.length, 0), expected.reduce((n, c) => n + c.choices.length, 0));
