// Starts the app with a simulated scanner and a real browser, and does in it what a person does.
// Needs Node 22 and Chrome or Chromium, nothing else. CHROME names the browser if it is not found.
import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync, mkdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const chrome = process.env.CHROME || ['/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium', '/usr/bin/chromium-browser'].find(existsSync);
export const home = mkdtempSync(join(tmpdir(), 'ui-test-')), lib = join(home, 'library'), kids = [];
mkdirSync(lib); writeFileSync(join(lib, 'settings.json'), '{"lang":"en"}');
export const wait = ms => new Promise(f => setTimeout(f, ms));
function start(cmd, args, from) { // and wait for the line that says where it answers
  const p = spawn(cmd, args, { stdio: ['ignore', 'pipe', 'pipe'] }); kids.push(p);
  return new Promise((ok, no) => {
    let s = ''; const see = d => { s += d; const m = s.match(from); if (m) ok(m[0]); };
    p.stdout.on('data', see); p.stderr.on('data', see); p.on('exit', () => no(Error(`${cmd} ended: ${s}`)));
    setTimeout(() => no(Error(`${cmd} does not answer: ${s}`)), 20000);
  });
}

let ws, n = 0, session; const open = new Map(); export const errors = []; // whatever goes wrong in the page
export const send = (method, params = {}) => new Promise((ok, no) => { open.set(++n, [ok, no]); ws.send(JSON.stringify({ id: n, method, params, ...(session && { sessionId: session }) })); });
export const ev = async expression => {
  const r = await send('Runtime.evaluate', { expression: `(async () => (${expression}))()`, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
  return r.result.value;
};
// A page that is just being loaded cannot answer yet.
export const until = async (expression, ms = 30000) => { for (const t = Date.now(); ; await wait(40)) { const v = await ev(expression).catch(e => { if (!/navigated|context was destroyed/.test(e.message)) throw e; }); if (v) return v; if (Date.now() - t > ms) throw Error('waited in vain for ' + expression); } };
const CODES = { ' ': 'Space', Enter: 'Enter', Escape: 'Escape', Tab: 'Tab', ArrowLeft: 'ArrowLeft', ArrowRight: 'ArrowRight', ArrowDown: 'ArrowDown', ArrowUp: 'ArrowUp', Delete: 'Delete', Backspace: 'Backspace', Home: 'Home', End: 'End', PageUp: 'PageUp', PageDown: 'PageDown' }, VK = { ' ': 32, Enter: 13, Escape: 27, Tab: 9, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, Delete: 46, Backspace: 8, Home: 36, End: 35, PageUp: 33, PageDown: 34 };
// Enter or Space twice in a moment is a slip, which the app takes for one press. `twice` makes it;
// `key` presses like somebody who means it.
let struck = { k: '', t: 0 };
export const press2 = async (k, ms) => { await press(k); await wait(ms); await press(k); };
export const twice = async k => { await press(k); await press(k); };
export async function key(k, modifiers = 0, repeats = 0) {
  if (['Enter', ' ', 'Delete', 'Backspace'].includes(k) && k === struck.k) await wait(Math.max(0, 420 + struck.t - Date.now()));
  await press(k, modifiers, repeats); struck = { k, t: Date.now() };
}
async function press(k, modifiers = 0, repeats = 0) {
  const base = { key: k, code: CODES[k] || 'Key' + k.toUpperCase(), windowsVirtualKeyCode: VK[k] || k.toUpperCase().charCodeAt(0), modifiers }, text = modifiers & 6 ? undefined : k === 'Enter' ? '\r' : k.length === 1 ? k : undefined;
  await send('Input.dispatchKeyEvent', { type: text ? 'keyDown' : 'rawKeyDown', ...base, text }); for (; repeats > 0; repeats--) await send('Input.dispatchKeyEvent', { type: text ? 'keyDown' : 'rawKeyDown', ...base, text, autoRepeat: true }); await send('Input.dispatchKeyEvent', { type: 'keyUp', ...base });
}
export const place = q => ev(`(() => { const e = ${q.startsWith('(') ? q : `document.querySelector(${JSON.stringify(q)})`}; if (!e) throw Error('missing ' + ${JSON.stringify(q)}); e.scrollIntoView({ block: 'nearest' }); const r = e.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2; if (e.disabled) throw Error('disabled ' + ${JSON.stringify(q)}); const top = document.elementFromPoint(x, y); if (!r.width || !(e.contains(top) || top?.contains(e))) throw Error('covered or hidden ' + ${JSON.stringify(q)} + ' by ' + top?.outerHTML.slice(0, 120)); return [x, y]; })()`);
export async function mouse(type, [x, y], more = {}) { await send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1, ...more }); }
// Where something is once nothing moves any more: the list may still be scrolling.
export async function steady(q) { for (let p = await place(q); ;) { await ev('new Promise(f => requestAnimationFrame(() => requestAnimationFrame(f)))'); const n = await place(q); if (n[0] === p[0] && n[1] === p[1]) return n; p = n; } }
export async function click(q, modifiers = 0) { const p = await steady(q); await mouse('mouseMoved', p, { button: 'none' }); await mouse('mousePressed', p, { modifiers }); await mouse('mouseReleased', p, { modifiers }); }
export const look = (width, height, dark = false) => Promise.all([send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false }), send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: dark ? 'dark' : 'light' }] })]);
// Opens the interface of this app, whose scanner sees the photos in the folder `demo`.
export async function begin(app, demo) {
  const url = await start(app, ['-library', lib, '-simulate', demo, '-no-window'], /http:\/\/\S+/);
  const at = await start(chrome, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${join(home, 'browser')}`, '--no-first-run', '--no-default-browser-check', '--mute-audio', '--autoplay-policy=no-user-gesture-required', ...(process.env.CI ? ['--no-sandbox'] : []), 'about:blank'], /ws:\/\/\S+/);
  ws = new WebSocket(at); await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
  ws.onmessage = m => {
    const d = JSON.parse(m.data);
    if (d.id) { const [ok, no] = open.get(d.id); open.delete(d.id); d.error ? no(Error(d.error.message)) : ok(d.result); }
    if (d.method === 'Runtime.exceptionThrown') errors.push(d.params.exceptionDetails.exception?.description || d.params.exceptionDetails.text);
    if (d.method === 'Log.entryAdded' && d.params.entry.level === 'error' && !/\/(thumb|tile)$/.test(d.params.entry.url)) errors.push(d.params.entry.text + ' ' + (d.params.entry.url || ''));
  };
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
  session = (await send('Target.attachToTarget', { targetId, flatten: true })).sessionId;
  for (const d of ['Page', 'Runtime', 'Log']) await send(d + '.enable');
  await look(1360, 860); await send('Page.navigate', { url }); await until('typeof S === "object" && S');
}
// Loads the page again, and waits until it is there, not the one before.
export async function reload(and = 'true') { await ev('(window.before = 1)'); await send('Page.reload'); await until(`!window.before && typeof S === 'object' && S && (${and})`); }
// The trash of this computer is not for tests.
export const clear = () => { for (const b of readdirSync(lib)) if (existsSync(join(lib, b, '.trash'))) rmSync(join(lib, b), { recursive: true }); };
export async function end() {
  ws?.close(); clear(); for (const k of kids) { k.removeAllListeners('exit'); k.kill(); } await wait(500);
  rmSync(home, { recursive: true, force: true, maxRetries: 5 });
}
export const text = q => ev(`document.querySelector(${JSON.stringify(q)}).innerText.trim()`);
export const shown = q => ev(`(e => !!e && e.checkVisibility())(document.querySelector(${JSON.stringify(q)}))`);
// What must hold whatever is on the screen: no two buttons beside each other say the same, and what
// they say about a page is so.
export const odd = () => ev(`(() => {
  const seen = [...document.querySelectorAll('button')].filter(b => b.innerText.trim() && b.checkVisibility() && !b.closest('#grid')), twins = seen.filter((b, i) => seen.some((c, k) => k < i && c.parentElement === b.parentElement && c.innerText.trim() === b.innerText.trim())).map(b => 'twice: ' + b.innerText.trim());
  const xs = $('viewer').open && mine().length === $('vCaps').children.length && mine().every(x => x.p) ? shownPages() : []; return [...twins, ...xs.flatMap((x, k) => { const [fine, out] = ['fine', 'out'].map(n => $('vCaps').children[k][n].innerText.trim()); return [out === t(x.p.hidden ? 'Include in export' : 'Leave out of export') ? '' : out + ' at page ' + x.no, !fine || fine.startsWith(t('Page is fine')) ? '' : fine].filter(Boolean); })];
})()`);
export const idle = 'S.book && !S.book.shots.some(s => s.status === "queued") && !S.scanner.taking';
export const mod = process.platform === 'darwin' ? 4 : 2; // Command or Ctrl
