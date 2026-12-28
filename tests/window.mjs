// Tries the window of the Mac app with the interface in it, see window.m. The rest of the interface
// is tried in a browser by ui.mjs. A window appears for half a minute; nothing outside it is touched.
//   node tests/window.mjs target/release/flatspread demo
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const [app, demo] = process.argv.slice(2), home = mkdtempSync(join(tmpdir(), 'window-test-')), lib = join(home, 'library');
mkdirSync(lib); writeFileSync(join(lib, 'settings.json'), '{"lang":"en"}');
execFileSync('cc', ['-O1', '-fobjc-arc', '-mmacosx-version-min=12.0', join(import.meta.dirname, 'window.m'), '-o', join(home, 'window'), '-framework', 'Cocoa', '-framework', 'WebKit'], { stdio: 'inherit' });
const server = spawn(app, ['-library', lib, '-simulate', demo, '-no-window'], { stdio: ['ignore', 'pipe', 'pipe'] });
const url = await new Promise((ok, no) => { let s = ''; const see = d => { s += d; const m = s.match(/http:\/\/\S+/); if (m) ok(m[0]); }; server.stdout.on('data', see); server.stderr.on('data', see); server.on('exit', () => no(Error('ended: ' + s))); });
const { status, signal } = spawnSync(join(home, 'window'), [url], { stdio: 'inherit', timeout: 180000 });
server.removeAllListeners('exit'); server.kill(); await new Promise(f => setTimeout(f, 500)); rmSync(home, { recursive: true, force: true, maxRetries: 5 });
if (signal) console.log('it did not end by itself: ' + signal); process.exit(status ?? 1);
