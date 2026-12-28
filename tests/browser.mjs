// Starts the app with a simulated scanner and a real browser, and does in it what a person does.
// Needs Node 22 and Chrome or Chromium, nothing else. CHROME names the browser if it is not found.
// SLOW=6 makes the browser work as slowly as on a machine with a sixth of the speed.
import { AsyncLocalStorage } from 'node:async_hooks';
import { spawn } from 'node:child_process';
import { constants, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const chrome = process.env.CHROME || ['/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium', '/usr/bin/chromium-browser'].find(existsSync);
const home = mkdtempSync(join(tmpdir(), 'ui-test-'));
export const wait = ms => new Promise(f => setTimeout(f, ms));
function start(cmd, args, from, kids) { // and wait for the line that says where it answers
  const p = spawn(cmd, args, { stdio: ['ignore', 'pipe', 'pipe'] }); kids.push(p);
  return new Promise((ok, no) => {
    let s = ''; const see = d => { s += d; const m = s.match(from); if (m) ok(m[0]); };
    p.stdout.on('data', see); p.stderr.on('data', see); p.on('exit', () => no(Error(`${cmd} ended: ${s}`)));
    setTimeout(() => no(Error(`${cmd} does not answer: ${s}`)), 60000);
  });
}

// What is done happens in a place of its own: an app, its library, its window. Several can be at
// work side by side, and none knows of the others.
const places = new AsyncLocalStorage(); export const here = () => places.getStore();
const browser = []; let ws, n = 0; const open = new Map(), windows = new Map();
export const send = (method, params = {}) => new Promise((ok, no) => { open.set(++n, [ok, no]); ws.send(JSON.stringify({ id: n, method, params, ...(here()?.session && { sessionId: here().session }) })); });
export const ev = async expression => {
  const r = await send('Runtime.evaluate', { expression: `(async () => (${expression}))()`, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
  return r.result.value;
};
// A page that is just being loaded cannot answer yet.
export const until = async (expression, ms = 30000) => { for (const t = Date.now(); ; await wait(40)) { const v = await ev(expression).catch(e => { if (!/navigated|context was destroyed/.test(e.message)) throw e; }); if (v) return v; if (Date.now() - t > ms) throw Error('waited in vain for ' + expression); } };
const CODES = { ' ': 'Space', Enter: 'Enter', Escape: 'Escape', Tab: 'Tab', ArrowLeft: 'ArrowLeft', ArrowRight: 'ArrowRight', ArrowDown: 'ArrowDown', ArrowUp: 'ArrowUp', Delete: 'Delete', Backspace: 'Backspace', Home: 'Home', End: 'End', PageUp: 'PageUp', PageDown: 'PageDown' }, VK = { ' ': 32, Enter: 13, Escape: 27, Tab: 9, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, Delete: 46, Backspace: 8, Home: 36, End: 35, PageUp: 33, PageDown: 34 };
// The app goes by the time that a press or a turn of the wheel bears, and here that is the time it is
// meant to have, however slow the computer is. Everything comes half a second after the one before,
// unless less is said: two presses in a moment are a slip, which the app takes for one.
const moment = gap => { const w = here(); w.clock = Math.max(Date.now(), (w.clock || 0) + gap); return w.clock / 1000; }, soon = gap => (here().clock = (here().clock || Date.now()) + gap) / 1000;
export const press2 = async (k, ms) => { await press(k, 0, 0, moment(500)); await press(k, 0, 0, soon(ms)); };
export const twice = k => press2(k, 20);
export const key = (k, modifiers = 0, repeats = 0) => press(k, modifiers, repeats, moment(500));
async function press(k, modifiers, repeats, timestamp) {
  const base = { key: k, code: CODES[k] || 'Key' + k.toUpperCase(), windowsVirtualKeyCode: VK[k] || k.toUpperCase().charCodeAt(0), modifiers, timestamp }, text = modifiers & 6 ? undefined : k === 'Enter' ? '\r' : k.length === 1 ? k : undefined, type = text ? 'keyDown' : 'rawKeyDown';
  for (let i = 0; i <= repeats; i++) await send('Input.dispatchKeyEvent', { type, ...base, text, autoRepeat: i > 0, ...(modifiers === 4 && k === 'a' && { commands: ['selectAll'] }) }); // as the menu of the program does it
  await send('Input.dispatchKeyEvent', { type: 'keyUp', ...base });
}
export const type = text => send('Input.insertText', { text });
export const place = q => ev(`(() => { const e = ${q.startsWith('(') ? q : `document.querySelector(${JSON.stringify(q)})`}; if (!e) throw Error('missing ' + ${JSON.stringify(q)}); e.scrollIntoView({ block: 'nearest' }); const r = e.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2; if (e.disabled) throw Error('disabled ' + ${JSON.stringify(q)}); const top = document.elementFromPoint(x, y); if (!r.width || !(e.contains(top) || top?.contains(e))) throw Error('covered or hidden ' + ${JSON.stringify(q)} + ' by ' + top?.outerHTML.slice(0, 120)); return [x, y]; })()`);
export async function mouse(type, [x, y], more = {}) { await send('Input.dispatchMouseEvent', { type: 'mouse' + type, x, y, button: 'left', clickCount: 1, timestamp: (here().clock ||= Date.now()) / 1000, ...more }); }
// Where something is once nothing moves any more: the list may still be scrolling.
export const frames = () => ev('new Promise(f => requestAnimationFrame(() => requestAnimationFrame(f)))');
export async function steady(q) { for (let p = await place(q); ;) { await frames(); const n = await place(q); if (n[0] === p[0] && n[1] === p[1]) return n; p = n; } }
const spot = async at => typeof at === 'string' ? steady(at) : at;
// `more`: { modifiers, button, clickCount }
export async function click(at, more = {}) { const p = await spot(at); if (typeof more === 'number') more = { modifiers: more }; moment(500); await mouse('Moved', p, { ...more, button: 'none' }); await mouse('Pressed', p, more); await mouse('Released', p, more); }
export async function double(at) { const p = await spot(at); await click(p); soon(100); for (const t of ['Pressed', 'Released']) await mouse(t, p, { clickCount: 2 }); }
export async function drag(from, to, more = {}) { const [a, b] = [await spot(from), await spot(to)]; moment(500); await mouse('Moved', a, { button: 'none' }); await mouse('Pressed', a, more); for (const f of [.2, .6, 1, 1.01]) { await mouse('Moved', a.map((v, i) => v + (b[i] - v) * Math.min(f, 1)), { ...more, buttons: 1 }); await frames(); } if (!more.stay) await mouse('Released', b, more); return [a, b]; }
// A turn of the wheel over something, a push of its own unless less time than that has gone by
export async function wheel(at, deltaY, { gap = 500, deltaX = 0, modifiers = 0 } = {}) { const [x, y] = await spot(at); await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x, y, deltaX, deltaY, modifiers, timestamp: (gap < 500 ? soon : moment)(gap) }); }
export const look = async (width, height, dark = false) => { await Promise.all([send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false }), send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: dark ? 'dark' : 'light' }] })]); await frames(); };
async function launch() {
  const at = await start(chrome, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${join(home, 'browser')}`, '--no-first-run', '--no-default-browser-check', '--mute-audio', '--autoplay-policy=no-user-gesture-required', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows', '--disable-background-timer-throttling', ...(process.env.CI ? ['--no-sandbox'] : []), 'about:blank'], /ws:\/\/\S+/, browser);
  ws = new WebSocket(at); await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
  ws.onmessage = m => {
    const d = JSON.parse(m.data), errors = windows.get(d.sessionId)?.errors;
    if (d.id) { const [ok, no] = open.get(d.id); open.delete(d.id); d.error ? no(Error(d.error.message)) : ok(d.result); }
    if (d.method === 'Runtime.exceptionThrown') errors?.push(d.params.exceptionDetails.exception?.description || d.params.exceptionDetails.text);
    if (d.method === 'Log.entryAdded' && d.params.entry.level === 'error' && !/\/(thumb|tile)$/.test(d.params.entry.url)) errors?.push(d.params.entry.text + ' ' + (d.params.entry.url || ''));
  };
}
let started;
// Does something with this app, whose scanner sees the photos in the folder `demo`, in a library that
// is a copy of `from`, or a new one.
export async function within(app, demo, from, what) {
  await (started ||= launch());
  const root = mkdtempSync(join(home, 'place-')), lib = join(root, 'library'), kids = [], w = { root, lib, kids, errors: [], clock: 0 };
  if (from) cpSync(from, lib, { recursive: true, mode: constants.COPYFILE_FICLONE }); else { mkdirSync(lib); writeFileSync(join(lib, 'settings.json'), '{"lang":"en"}'); }
  try {
    const url = await start(app, ['-library', lib, '-simulate', demo, '-no-window'], /http:\/\/\S+/, kids), { browserContextId } = await send('Target.createBrowserContext'); w.context = browserContextId; // with cookies of its own
    const { targetId } = await send('Target.createTarget', { url: 'about:blank', newWindow: true, browserContextId }); w.session = (await send('Target.attachToTarget', { targetId, flatten: true })).sessionId; windows.set(w.session, w);
    return await places.run(w, async () => {
      for (const d of ['Page', 'Runtime', 'Log']) await send(d + '.enable'); await send('Emulation.setFocusEmulationEnabled', { enabled: true }); if (process.env.SLOW) await send('Emulation.setCPUThrottlingRate', { rate: +process.env.SLOW });
      await look(1360, 860); await send('Page.navigate', { url }); await until('typeof S === "object" && S'); return await what(w);
    });
  } finally {
    windows.delete(w.session); if (w.context) await send('Target.disposeBrowserContext', { browserContextId: w.context }).catch(() => {});
    try { clear(lib); } finally { await Promise.all(kids.map(k => new Promise(f => { k.removeAllListeners('exit'); if (k.exitCode !== null || k.signalCode) return f(); k.on('exit', f); k.kill(); }))); }
    rmSync(root, { recursive: true, force: true, maxRetries: 5 });
  }
}
// Loads the page again, and waits until it is there, not the one before.
export async function reload(and = 'true') { await ev('(window.before = 1)'); await send('Page.reload'); await until(`!window.before && typeof S === 'object' && S && (${and})`); }
// The trash of this computer is not for tests.
export const clear = (lib = here().lib) => { for (const b of readdirSync(lib)) if (existsSync(join(lib, b, '.trash'))) rmSync(join(lib, b), { recursive: true, force: true, maxRetries: 9 }); };
export async function end() { ws?.close(); for (const k of browser) { k.removeAllListeners('exit'); k.kill(); } await wait(500); rmSync(home, { recursive: true, force: true, maxRetries: 5 }); }
export const states = join(home, 'states'); // libraries to begin with
export const text = q => ev(`document.querySelector(${JSON.stringify(q)}).innerText.trim()`);
export const shown = q => ev(`(e => !!e && e.checkVisibility())(document.querySelector(${JSON.stringify(q)}))`);
// What must hold whatever is on the screen: no two buttons beside each other say the same.
export const odd = () => ev(`(() => { const seen = [...document.querySelectorAll('button')].filter(b => b.innerText.trim() && b.checkVisibility() && !b.closest('#grid')); return seen.filter((b, i) => seen.some((c, k) => k < i && c.parentElement === b.parentElement && c.innerText.trim() === b.innerText.trim())).map(b => 'twice: ' + b.innerText.trim()); })()`);
export const idle = 'S.book && !S.book.shots.some(s => s.status === "queued") && !S.scanner.taking';
export const mod = process.platform === 'darwin' ? 4 : 2; // Command or Ctrl
