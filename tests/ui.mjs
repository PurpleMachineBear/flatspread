// Drives the whole interface in a real browser against the app with a simulated scanner:
//   node tests/ui.mjs target/release/flatspread demo [folder for pictures]
// Needs Node 22 and Chrome or Chromium, nothing else. CHROME names the browser if it is not found.
// ONLY='connecting|first capture' runs the tests with these names. JOBS=4 runs four side by side.
// Every test has an app, a library and a window of its own, so none depends on another, and what
// one leaves behind is of no concern to the next.
import { cpSync, existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { end, ev, idle, key, send, shown, states, until, within } from './browser.mjs';
import { pictures, tests } from './ui/help.mjs';
for (const part of ['scan', 'pages', 'viewer', 'books', 'files', 'keys', 'look']) await import(`./ui/${part}.mjs`);

const [app, demo, folder] = process.argv.slice(2).map(p => resolve(p)), only = process.env.ONLY && new RegExp(process.env.ONLY), todo = tests.filter(t => !only || only.test(t.name)), jobs = +process.env.JOBS || 1;
if (folder) { mkdirSync(folder, { recursive: true }); pictures.folder = folder; }
let failed = 0;
async function run({ name, from: { n, scan }, f }) {
  const t = Date.now(), said = [];
  await within(app, demo, n ? join(states, String(n)) : '', async w => {
    try {
      if (n) await until(`S.book?.shots.length === ${n} && ${idle}`);
      if (scan) { await ev('connect()'); await until('frames && S.scanner.status === "on"'); await ev('(document.activeElement.blur(), byKeys(false), hush(), 1)'); }
      await f(w); if (w.errors.length) throw Error('unseen: ' + w.errors.join('\n'));
    } catch (e) {
      said.push(e.stack.split('\n').filter(l => !/node:|browser\.mjs/.test(l)).slice(0, 12).join('\n'), 'state: ' + await ev('JSON.stringify([$("toastMsg").textContent, S?.scanner, S?.steps?.undo.slice(0, 3)])').catch(() => 'none'));
      if (folder) await send('Page.captureScreenshot', { format: 'png' }).then(r => writeFileSync(join(folder, 'FAIL-' + name.replace(/\W+/g, '-').slice(0, 60) + '.png'), Buffer.from(r.data, 'base64'))).catch(() => {});
    }
  }).catch(e => said.push(e.message));
  if (said.length) { failed++; console.log(`FAIL ${name}\n     ${said.join('\n     ')}`); } else console.log(`ok   ${name} (${Date.now() - t} ms)`);
}
try {
  // Libraries to begin with: a book with one capture more in each. The first time that text is read
  // macOS prepares the models for this computer, which takes a while.
  const most = Math.max(0, ...todo.map(t => t.from.n)); if (most) await within(app, demo, '', async w => {
    await ev('connect()'); await until('frames');
    for (let i = 1; i <= most; i++) { await key(' '); await until(`S.book?.shots.length === ${i} && ${idle} && !S.reading`, 600000); await ev('new Promise(f => setTimeout(f, 60))'); cpSync(w.lib, join(states, String(i)), { recursive: true }); }
  });
  await Promise.all([...Array(jobs)].map(async () => { for (let t; t = todo.shift();) await run(t); }));
} catch (e) { failed++; console.log('FAIL ' + e.stack); }
await end();
console.log(failed ? `${failed} failed` : 'all passed'); process.exit(failed ? 1 : 0);
