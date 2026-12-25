// Reproduce a style edit using the historical client, without checking out
// old files or opening a profile. No dependencies outside Node 22.15+ and git.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

const repo = fileURLToPath(new URL("../../Videron/", import.meta.url));
const git = (...args) => execFileSync("git", ["-C", repo, ...args], {
  encoding: "utf8", maxBuffer: 8 * 1024 * 1024
});
const commit = "5fe0957c9653d67f64dee1a19f1ea5cf03614415";
assert.equal(git("rev-parse", "v0.50.0^{}").trim(), commit);
const prefix = "v050:/frontend/";
const hooks = registerHooks({
  resolve(specifier, context, next) {
    if (!specifier.startsWith(prefix) && !context.parentURL?.startsWith(prefix))
      return next(specifier, context);
    const url = new URL(specifier, context.parentURL).href;
    assert.ok(url.startsWith(prefix));
    return { url, shortCircuit: true };
  },
  load(url, context, next) {
    if (!url.startsWith(prefix)) return next(url, context);
    const source = git("show", commit + ":" + new URL(url).pathname.slice(1));
    return { format: "module", source, shortCircuit: true };
  },
});
const { checkNote } = await import(prefix + "data.js");
const { appearanceOf } = await import(prefix + "icons/node-art.js");
const { WorkspaceRecords } = await import(prefix + "workspace-records.js");
hooks.deregister();

const base = { shape: "pentagon", color: "#0a8cfe", icon: "lucide/flag" };
const modern = { ...base, radius: 78, leftIcon: "phosphor/robot",
  rightIcon: "lucide/atom", badgeSize: "large" };
const note = { id: "a", title: "", plain: "", body: [], tags: [], links: [],
  sealed: "opaque-test-envelope", appearance: base };
checkNote(note);
assert.throws(() => checkNote({ ...note, appearance: modern }), /зашифрованной/);
const space = { areas: [], notes: [note] };
const records = new WorkspaceRecords(space);
note.appearance = { ...appearanceOf(note), shape: "square",
  color: "#fedcba", icon: "phosphor/heart" };
checkNote(note);
records.mark({ notes: [note] });
const draft = records.prepare(space);
assert.ok(draft.hasSealedNotes);
const output = { commit, base, modern, patch: JSON.parse(JSON.stringify(draft.patch)) };
const fixture = new URL("../fixtures/appearance-v050.json", import.meta.url);
if (process.argv.includes("--write"))
  writeFileSync(fixture, JSON.stringify(output, null, 2) + "\n");
assert.deepEqual(output, JSON.parse(readFileSync(fixture, "utf8")));
