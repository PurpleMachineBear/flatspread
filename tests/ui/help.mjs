// What the tests of the interface have in common
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import assert from 'node:assert/strict';
import { click, ev, here, idle, key, mod, odd, send, until, wait } from '../browser.mjs';

export { assert };
export * from '../browser.mjs';
export const tests = [], pictures = { folder: '' };
// `from`: how many captures there are in the book it begins with, and whether the scanner is connected
export const test = (name, from, f) => tests.push({ name, from, f });
export const read = n => ({ n, scan: false }), scan = n => ({ n, scan: true });
// Whatever a picture is taken of, one can read there what one writes.
export const picture = async name => {
  assert.deepEqual(await ev('[...document.querySelectorAll("input:not([type]),input[type=text],input[type=number]")].filter(e => e.checkVisibility() && e.clientWidth < 60 && (getComputedStyle(e).fieldSizing !== "content" || e.scrollWidth > e.clientWidth)).map(e => e.id)'), [], 'no room to write: ' + name); assert.deepEqual(await odd(), [], name);
  if (pictures.folder) writeFileSync(join(pictures.folder, name + '.png'), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
};
export const total = () => ev('total'), ids = () => ev('S.book.shots.map(s => s.page)');
const done = 'Promise.all([queue, turnstile]).then(refresh).catch(() => 0)'; // all that was asked for, and the page knows what came of it
export const settled = ms => ev(done + '.then(() => 1)').then(() => until(idle, ms));
export const order = want => until(`S.book?.shots.map(s => s.page).join() === '${want}' && ${idle}`).then(() => settled()); // and it is said
export const shoot = async () => { const k = await ev('S.book ? S.book.shots.length : 0'); await key(' '); await until(`S.book?.shots.length === ${k + 1} && ${idle}`); };
export const undo = async () => { await key('z', mod); await settled(); }, redo = async () => { await key('z', mod + 8); await settled(); };
export const auto = async () => { await ev('(automatic(true), 1)'); await until('S.scanner.auto'); }, byHand = async () => { await ev('(automatic(false), 1)'); await until('!S.scanner.auto && !S.scanner.taking'); await until(idle, 120000); /* on a slow computer pages are turned faster than they are made */ };
export const pg = no => `(list => $('grid').querySelector('[data-key="' + list.find(x => x.no === ${no}).key + '"]'))(list)`;
export const tick = no => `${pg(no)}.closest('.shot').querySelector('.tick')`; // one for all pages of a photo
export const right = async at => { await click(at, { button: 'right' }); await until('!$("menu").hidden'); };
export const item = m => `([...$('menu').children].find(b => b.textContent === ${JSON.stringify(m)}))`, items = () => ev('[...$("menu").children].map(b => b.textContent)');
export const view = async no => { await click(pg(no)); await until('$("viewer").open'); }, leave = async () => { await key('Escape'); await until('!$("viewer").open'); };
export const openBook = async id => { await ev(`(openBook('${id}'), 1)`); await until(`S.book?.id === '${id}' && ${idle}`); };
export const newBook = async title => { await ev(`(newBook(${JSON.stringify(title)}), 1)`); await until(`S.book?.title === ${JSON.stringify(title)}`); await settled(); return ev('bookId'); };
export const row = title => `([...document.querySelectorAll('#bookList li')].find(b => b.innerText.includes(${JSON.stringify(title)})))`;
// Photos to import: a white page of that width on a dark desk, or nothing on it
export const goods = () => ev('window.good = async (w, name) => { const c = Object.assign(document.createElement("canvas"), { width: 1800, height: 1400 }), g = c.getContext("2d"); g.scale(2, 2); g.fillRect(0, 0, 900, 700); if (w) { g.fillStyle = "#fff"; g.fillRect(150, 80, w, 540); } return new File([await new Promise(f => c.toBlob(f, "image/jpeg"))], name || (w || "none") + ".jpg", { type: "image/jpeg" }); }, 1');
export const bring = async (n, files) => { const k = await ev('S.book?.shots.length || 0'); await ev(`(async () => { await importFiles(await Promise.all([${files}])); return 1; })()`); await until(`!importing && S.book.shots.length === ${k + n} && ${idle}`); };
// What the app finds wrong with pages, by their key: any of the marks, or gap: [from, to]. What is
// said to be fine, the app itself keeps.
export const wrong = marks => ev(`(() => { if (!window.marked) { const real = api; api = async (p, x) => { const r = await real(p, x); if (p.startsWith('state') && r.book) { r.gaps = []; r.printed = window.numbers || {}; for (const s of r.book.shots) s.pages.forEach((p, i) => {
  const { gap, ...m } = marked[s.id + '/' + i] || {}, fine = s.fine || [], step = gap?.join('>'); Object.assign(p, { blurred: false, covered: false, glare: false, cut: false, torn: false, tiny: false }, m);
  p.fine = Object.keys(m).length > 0 && Object.keys(m).every(k => (p.side === 'S' ? ['L', 'R'] : [p.side]).every(h => fine.includes(h + ' ' + k))); if (gap && !fine.includes(step)) r.gaps.push({ page: s.id + '/' + i, from: gap[0], to: gap[1], steps: [s.id + '/' + step] });
}); } return r; }; } window.marked = ${JSON.stringify(marks)}; return refresh(); })()`);
export const keysOf = (...ks) => ev(`${JSON.stringify(ks)}.map(k => list[k].key)`); // pages, counted from 0
// Another answer from the app than the one it gives: `change` gets it as r, and what was asked as p.
// The app does not hear of what is `kept` from it.
export const stub = (change, kept = /^$/) => ev(`(() => { window.real ??= api; api = async (p, x) => { const r = ${kept}.test(p) ? {} : await real(p, x); ${change}; return r; }; return refresh(); })()`), honest = () => ev('(api = real, refresh())');
// All that is said to somebody who listens to the screen
export const listen = () => ev('(window.heardAll = [], new MutationObserver(() => { const m = $("say").textContent; if (m) heardAll.push(m); }).observe($("say"), { childList: true }), 1)');
export const heard = async () => { await ev(done + '.then(() => new Promise(f => setTimeout(f, 450)))'); return ev('heardAll.splice(0).join(" | ")'); };
// What goes wrong because the test wants it to
export const forgive = what => { const e = here().errors; e.splice(0, Infinity, ...e.filter(m => !what.test(m))); };
// What something is once it does not change any more
export const still = async f => { for (let a = await f(); ;) { await wait(150); const b = await f(); if (JSON.stringify(a) === JSON.stringify(b)) return b; a = b; } };
export const box = q => ev(`(r => ({ x: r.x, y: r.y, top: r.top, left: r.left, right: r.right, bottom: r.bottom, width: r.width, height: r.height }))(${q.startsWith('(') ? q : `document.querySelector(${JSON.stringify(q)})`}.getBoundingClientRect())`);
export const active = () => ev('document.activeElement.id || document.activeElement.dataset.id || document.activeElement.className.split(" ")[0] || document.activeElement.tagName');
export const toTile = no => ev(`(focusKey = list.find(x => x.no === ${no}).s.page, grid(), focusTile(), 1)`); // as if the keys had gone there
