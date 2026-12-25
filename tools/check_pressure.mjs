// Optional interop check after build-local.ps1 -Screenshots. Only uses a disposable library.
import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { mkdtempDisposableSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { freehandPath, pressureSamples } from '../../Videron/frontend/freehand.js';

const root = fileURLToPath(new URL('../', import.meta.url));
const exe = join(root, 'target', 'debug', 'videron-map.exe');
const profile = mkdtempDisposableSync(join(tmpdir(), 'vd-library-test-'));
try {
  const file = join(profile.path, 'library.json');
  const note = {
    id: 'brush', title: 'Линия и нажим', type: 'canvas',
    board: {version: 2, elements: []}, x: 10, y: 12
  };
  writeFileSync(file, JSON.stringify({
    version: 3, active: 'personal', spaces: {personal: {name: 'Личное', areas: [], notes: [note]}}
  }));
  execFileSync(exe, ['--smoke', '--library-check=contact-light'], {
    cwd: root, env: {...process.env, VIDERON_LIBRARY_FIXTURE: profile.path},
    windowsHide: true, timeout: 60000, stdio: 'inherit'
  });

  const {spaces} = JSON.parse(readFileSync(file, 'utf8'));
  const [pen, mouse] = spaces.personal.notes[0].board.elements;
  const samples = pressureSamples(pen.pressures, pen.points.length);
  assert.equal(samples.length, 61);
  assert.equal(samples[0], 0.125);
  assert.equal(samples[30], 1);
  assert.equal(pressureSamples(mouse.pressures, mouse.points.length), null);
  for (const stroke of [pen, mouse]) {
    assert.equal(stroke.strokeProfile, 'freehand');
    const path = freehandPath(stroke);
    assert.match(path, /^M.+Q.+Z$/);
    assert.doesNotMatch(path, /NaN|Infinity/);
  }
  assert.notEqual(freehandPath(pen), freehandPath({...pen, pressures: undefined}));
  console.log('Go frontend rendered the Rust pen and mouse strokes. Pressure samples:', samples.length);
} finally {
  profile.remove();
}
