// Compare the Rust planner with the original client in the sibling checkout.
// Use stable names, whole coordinates and manual sizes to isolate placement
// from translations and font metrics. No real library is read or written.
import { deepStrictEqual, strictEqual } from "node:assert";
import { execFileSync } from "node:child_process";
import { planFolderContentsLayout } from "../../Videron/frontend/folder-layout.js";

let seed = 97;
function rand(max) {
  seed = (seed * 16807) % 2147483647;
  return seed % max;
}
const point = () => ({ x: rand(600) - 300, y: rand(400) - 200 });

function fixture(count) {
  const parent = { id: "base", name: "base", mapStyle: "folder", anchor: point(), folderLayoutVersion: 1 };
  const space = { areas: [parent], notes: [] };
  for (let j = 0; j < count % 7; j++) {
    space.areas.push({
      id: "f" + j, parentId: parent.id, mapStyle: "folder",
      name: "Folder " + (j + 1) * 3, anchor: point(),
    });
  }
  for (let j = 0; j < count; j++) {
    space.notes.push({
      id: "n" + j, title: "Note " + rand(10000), areaId: parent.id,
      appearance: { radius: 16 + rand(63) }, ...point(),
      pinned: count % 2 === 0 && rand(6) === 0,
    });
  }
  return space;
}

const cases = Array.from({ length: 200 }, (_, i) => fixture(i + 1));
const output = execFileSync("cargo", [
  "run", "--quiet", "--release", "--locked", "--no-default-features",
  "--example", "measure_folder", "--", "--plans",
], {
  cwd: new URL("../", import.meta.url),
  windowsHide: true,
  input: cases.map(c => JSON.stringify(c)).join("\n") + "\n",
  encoding: "utf8",
  maxBuffer: 8 * 1024 * 1024,
});
const actual = output.trim().split(/\r?\n/).map(line => JSON.parse(line));
strictEqual(actual.length, cases.length);
let changed = 0;
for (const [i, space] of cases.entries()) {
  const layout = planFolderContentsLayout(space, space.areas[0]);
  const expected = {};
  for (const { id, x, y } of layout?.after ?? []) expected[id] = [x, y];
  for (const { id, after: { x, y } } of layout?.entries ?? []) expected[id] = [x, y];
  deepStrictEqual(actual[i], expected, "coordinate mismatch in fixture " + (i + 1));
  changed += Object.keys(expected).length;
}
console.log(cases.length, "folders,", changed, "positions matched");
