// Compare the native store and visible stop indices with Videron's original client.
import { deepStrictEqual } from "node:assert";
import { execFileSync } from "node:child_process";
import { readingFragments } from "../../Videron/frontend/map-reading.js";
import { availableStops, storeRoute } from "../../Videron/frontend/map-routes.js";

const notes = ["a", "b", "c"].map(id => ({
  id, title: id, tags: [], links: [], bodyVersion: 1,
  body: ["Маяк", "На берегу 🌊"].map(text => ({ type: "paragraph", runs: [{ text }] })),
}));
const [first, second] = readingFragments(notes[0]).map(f => f.key);
const a = fragment => ({ noteId: "a", fragment });
const b = { noteId: "b", fragment: null }, c = { noteId: "c", fragment: null };
const drafts = [
  { id: "empty", name: "Empty", stops: [] },
  { id: "one", name: "  ", stops: [a(first), b, a(second), c] },
  { id: "two", name: "", stops: [b, c] },
  { id: "one", name: "  По побережью  ", stops: [c, a(second), b, a(first), b] },
  { id: "one", name: "", stops: [c, a(second), b, a(first), b] },
];
const space = { areas: [], notes, routes: [] };
const input = JSON.stringify({ space, drafts });
const expected = [];
function snapshot(saved = null) {
  const available = space.routes.map(route => availableStops(space, route).map(({ index }) => index));
  expected.push({ saved, routes: structuredClone(space.routes), available });
}
for (const draft of drafts) snapshot(storeRoute(space, draft));
space.notes = notes.filter(n => n.id !== "c");
snapshot();
space.notes = notes;
snapshot();
notes[1].sealed = true;
snapshot();
space.notes = notes.filter(n => n.id !== "c");
snapshot();

const actual = JSON.parse(execFileSync("cargo", [
  "run", "--quiet", "--release", "--locked", "--no-default-features", "--example", "check_routes",
], { cwd: new URL("../", import.meta.url), input, encoding: "utf8", windowsHide: true }));
deepStrictEqual(actual, expected);
console.log("Map routes match for %d draft writes and %d snapshots, including delete, undo and lock.",
  drafts.length, expected.length);
