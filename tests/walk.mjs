// Wanders through the interface at random and compares: whatever was done in whatever order, an undo
// has to bring back exactly what was there before, a redo what was there after, and on the disk
// there must be all that belongs to a book and nothing else.
//   node tests/walk.mjs target/release/flatspread demo [walks] [first number] [steps]
// Every second walk is in a hurry and does not wait for anything. The number of a walk that failed
// repeats it. This tries samples; docs/verification.md says what is proven for all orders.
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { begin, click, end, errors, ev, idle, key, lib, look as size, mod, mouse, odd, send, text, until, wait } from './browser.mjs';

const [app, demo] = process.argv.slice(2, 4).map(p => resolve(p)), [walks = 10, first = 1, steps = 30] = process.argv.slice(4).map(Number);
let seed = 0; const chance = () => (seed = (seed * 1103515245 + 12345) & 0x7fffffff) / 0x80000000, below = n => Math.floor(chance() * n), one = l => l[below(l.length)];

// Once the open book was thrown away, none is.
const done = () => ev('queue.then(() => refresh()).then(() => 1)'), rest = async () => { await done(); await until(`!S.book && !S.scanner.taking || ${idle}`); await until('!importing'); await done(); await chosen(); };
// What is shown as selected is what is selected, and every photo of the book is there once, in order.
const chosen = async () => { const w = await ev(`(() => { const ids = (S.book?.shots || []).map(s => s.id), l = [...$('grid').children]; return l.map(c => c.dataset.id).join() !== ids.join() ? 'other photos are shown: ' + l.map(c => c.dataset.id) + ' for ' + ids : [...sel].some(id => !ids.includes(id)) ? 'selected but gone' : l.some(c => (c.ariaSelected === 'true') !== sel.has(c.dataset.id)) ? 'shown as selected, or not' : ids.length && l.filter(c => c.tabIndex === 0).length !== 1 ? 'the keys cannot get there' : ''; })()`); if (w) throw Error(w); };
const sane = async what => { const wrong = await odd(); if (wrong.length) throw Error(`after “${what}”: ${wrong.join(', ')}`); };
const calm = async () => { for (let i = 0; i < 5 && await ev(`!!document.querySelector('dialog[open],.pop:not([hidden])') || sel.size > 0 || picking`); i++) { await key('Escape'); await wait(50); } };
// All that can be seen of the books of this walk, once every photo is worked on
let since = '';
const books = () => ev(`(async () => {
  const get = async b => (await fetch('/api/state?book=' + b)).json(), look = o => o && [o.color, o.pages, o.rotate, o.turn, o.swapLR, o.flatten, o.fingers, o.edges, o.specks, ...(o.each || []).map(e => [e.color, e.turn || 0].join(' '))].join(' ').replace(/( +0){2}$/, '');
  for (;;) {
    const all = {}; let busy = false;
    for (const { id } of (await get('')).books) if (id >= '${since}') { const b = (await get(id)).book; busy ||= b.shots.some(s => s.status === 'queued'); all[id] = [b.title, look(b.options), ...b.shots.map(s => [s.id, s.status, ...s.pages.map(p => p.side + (p.hidden ? ' out' : '') + (p.fine ? ' fine' : '') + ' ' + (p.mode || s.mode)), (s.fine || []).join('+'), look(s.override) || ''].join(', '))]; }
    if (!busy) return all; await new Promise(f => setTimeout(f, 40));
  }
})()`);
function disk(id) {
  const dir = d => existsSync(join(lib, id, d)) ? readdirSync(join(lib, id, d)) : [], b = JSON.parse(readFileSync(join(lib, id, 'book.json'))), pages = dir('pages'), raw = dir('raw').filter(f => !/laser/.test(f)), wrong = [];
  for (const f of pages) { const [id, rev] = f.split('_r'), s = b.shots.find(s => s.id === id); if (!s || parseInt(rev) !== s.made) wrong.push('left over: ' + f); }
  for (const s of b.shots) { if (!raw.includes(s.id + '.jpg')) wrong.push('no photo ' + s.id); if (s.status === 'done') s.pages.forEach((_, i) => pages.includes(`${s.id}_r${s.made}_${i}.jpg`) || wrong.push(`no page ${s.id} ${i}`)); }
  for (const f of raw) if (!b.shots.some(s => s.id + '.jpg' === f)) wrong.push('in no book: ' + f);
  for (const r of b.removed || []) if (!dir('removed').includes(r.shot.id + '.jpg')) wrong.push('not to be brought back: ' + r.shot.id);
  if (new Set(b.shots.map(s => s.id)).size < b.shots.length) wrong.push('a photo is there twice');
  return wrong;
}

const page = (id, i = 0) => `.pg[data-key="${id}/${i}"]`, some = async () => { await calm(); return one(await ev('S.book.shots.map(s => s.id)')); };
// Every third time a frame is drawn with the mouse, from beside a photo over it and maybe some more.
const frame = async () => {
  const [l, t] = await ev(`(b => { b.scrollIntoView({ block: 'center' }); const r = b.getBoundingClientRect(); return [r.left, r.top]; })(document.querySelectorAll('.shot')[${await ev('document.querySelectorAll(".shot").length').then(below)}])`), a = [l - 9, t + 9], b = [l + 20 + below(300), t + 40 + below(160)];
  await mouse('mousePressed', a); for (const f of [.5, 1]) await mouse('mouseMoved', a.map((v, i) => v + (b[i] - v) * f)); await mouse('mouseReleased', b);
};
const select = async n => { await calm(); if (n > 1 && below(3) === 0) { await frame(); if (await ev('sel.size')) return; } const l = await ev('[...new Set(list.filter(x => x.p).map(x => x.s.id))]'), ks = [...new Set(Array.from({ length: n }, () => one(l)))]; for (const k of ks) await click(page(k), mod); };
const shoot = async () => { const was = await ev('S.scanner.taken'); await key(' '); await until(`S.scanner.taken > ${was} && !S.scanner.taking`); };
// The other button of the mouse, on a photo or on a page in the viewer, and one line of what it offers
const other = async (q, name) => {
  await ev(`document.querySelector('${q}')?.scrollIntoView({ block: 'center' })`); const p = await ev(`(b => { const r = b.getBoundingClientRect(); return [r.left + r.width / 2, r.top + Math.min(60, r.height / 2)]; })(document.querySelector('${q}'))`);
  await mouse('mousePressed', p, { button: 'right' }); await mouse('mouseReleased', p, { button: 'right' }); await until('!$("menu").hidden'); const line = `[...document.querySelectorAll('#menu button:enabled')].find(b => /^(${name})$/.test(b.textContent))`;
  if (!await ev(`!!${line}`)) { await key('Escape'); return false; } await click(`(${line})`); return true;
};
const inBook = async q => { await calm(); if (await ev("$('optsBtn').checkVisibility()")) { await click('#optsBtn'); await click(q); await key('Escape'); } };
const look = async q => { await click('#pLook'); await click(q); await calm(); };
const openAt = async i => { await calm(); await click('#booksBtn'); await click(`#bookList li:nth-child(${i + 1}) .open`); await done(); };
const mine = () => ev(`S.books.map((b, i) => [i, b.id]).filter(b => b[1] >= '${since}')`);
const COLORS = ['color', 'gray', 'bw', 'photo'];
const DO = {
  shoot: async () => { await calm(); await shoot(); },
  retake: async () => { const s = await some(); await click(page(s)); await click('#vRe'); await until('S.scanner.retake'); await shoot(); },
  insert: async () => { const s = await some(); await click(page(s)); await click('#vIns'); await until('S.scanner.before'); await shoot(); },
  cancel: async () => { const s = await some(); await click(page(s)); await click('#vRe'); await until('S.scanner.retake'); await key('Escape'); await until('!S.scanner.retake'); },
  remove: async () => { await select(1 + below(3)); await key('Delete'); },
  removeOne: async () => { const s = await some(); await click(page(s)); await click('#vDel'); await calm(); },
  putBack: async () => { const n = await ev('S.book.removed?.length || 0'); if (!n) return; await calm(); await click('#goneBtn'); await click(`#goneList div:nth-child(${1 + below(Math.min(n, 4))}) button`); await done(); await calm(); },
  allBack: async () => { const n = await ev('S.book.removed?.length || 0'); if (n < 2) return; await calm(); await click('#goneBtn'); await click('#goneAll'); await done(); await calm(); },
  after: async () => { await select(1 + below(2)); await click('#pMove'); await send('Input.insertText', { text: String(1 + below(await ev('total'))) }); await key('Enter'); await wait(60); await calm(); },
  front: async () => { await select(1); await click('#pMove'); await click('#moveFirst'); },
  step: async () => { const s = await some(), q = one(['#vUp', '#vDown']); await click(page(s)); if (await ev(`document.querySelector('${q}').ariaDisabled === 'true'`)) return calm(); await click(q); await calm(); },
  leaveOut: async () => { await select(1 + below(3)); await click(one(await ev('["pHide", "pShow"].filter(b => !$(b).hidden).map(b => "#" + b)'))); },
  leaveOne: async () => { await calm(); const k = one(await ev('list.filter(x => x.p).map(x => x.key)')); await click(`.pg[data-key="${k}"] .leave`); },
  allFine: async () => { await select(3); if (await ev('$("pFine").hidden')) return calm(); await click('#pFine'); },
  menuRemove: async () => { await other(page(await some()), 'Remove|Remove both pages'); },
  // In the viewer, where the buttons have to say what became of the page.
  leaveInside: async () => { await calm(); await click(page(await some())); await until('$("viewer").open'); if (!await ev('mine()[0].p')) return calm(); const k = below(await ev('mine().length')); for (let i = 0; i < 1 + below(2); i++) { await click(`($('vCaps').children[${k}].out)`); await done(); await sane('leaveInside'); } await calm(); },
  menuLeave: async () => { await other(page(await some()), 'Leave out of export|Include in export'); },
  menuFine: async () => { await other(page(await some()), 'Page is fine|Pages are fine'); },
  menuAll: async () => { await select(2 + below(2)); if (await ev('sel.size') < 2) return calm(); const id = await ev('[...sel][0]'); await other(page(id), one(['Leave out', 'Include', 'Remove', 'Pages are fine'])); },
  menuMove: async () => { await other(page(await some()), 'Move…'); await until('$("mover").open'); await send('Input.insertText', { text: String(1 + below(await ev('total'))) }); await key('Enter'); await wait(60); await calm(); },
  menuInside: async () => { await click(page(await some())); await other('#vMove figure', one(['Leave out of export|Include in export', 'Remove|Remove both pages', 'Page is fine|Pages are fine'])); await done(); await calm(); },
  menuRetake: async () => { await other(page(await some()), 'Retake'); await until('S.scanner.retake'); await shoot(); },
  // Dropped on “Books” one is asked where to; here it is the beginning of this one.
  ontoBooks: async () => { const s = await some(); await ev(`(() => { const d = new DataTransfer(), c = cards.get('${s}'), o = { dataTransfer: d, bubbles: true, cancelable: true }; c.dispatchEvent(new DragEvent('dragstart', o)); $('booksBtn').dispatchEvent(new DragEvent('dragover', o)); $('booksBtn').dispatchEvent(new DragEvent('drop', o)); c.dispatchEvent(new DragEvent('dragend', o)); return 1; })()`); await until('$("mover").open'); await click('#moveFirst'); await done(); await calm(); },
  // Looks on, with the wheel and the keys, and changes nothing
  lookOn: async () => { await click(page(await some())); for (let i = 0; i < 4; i++) { const [x, y] = await ev('(r => [r.left + r.width / 2, r.top + r.height / 2])($("vWrap").getBoundingClientRect())'); if (chance() < .6) await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x, y, deltaX: 0, deltaY: one([-120, 120]) }); else await key(one(['Home', 'End', 'ArrowDown', 'ArrowUp', ' '])); await wait(60); } await calm(); },
  color: async () => { await select(1 + below(3)); await look(`#lColor [data-v=${one(COLORS)}]`); },
  turn: async () => { await select(1 + below(2)); await look('#lRot'); },
  asBook: async () => { await select(3); if (await ev("$('lOwn').disabled")) return calm(); await look('#lOwn'); },
  fine: async () => { const s = await ev('toCheck.find(x => x.p)?.s.id'); if (!s) return; await calm(); await click(page(s)); await ev(`[...$('vCaps').querySelectorAll('.fine:not([hidden])')].find(usable)?.click()`); await done(); await calm(); },
  fineByKey: async () => { const s = await ev('toCheck.find(x => x.p)?.s.id'); if (!s) return; await calm(); await click(page(s)); await key('f'); await done(); await calm(); },
  // Some pages come out, and nothing changes; nor does it when the window gets another size.
  exportSome: async () => {
    await calm(); const n = await ev('usable($("export")) && $("export").ariaDisabled !== "true" ? total : 0'), a = 1 + below(n), b = Math.min(n, a + below(3)); if (!n) return;
    await click('#export'); await click('#exSome'); await send('Input.insertText', { text: `${a}-${b}` }); await key('Enter'); await until('!$("exDone").hidden', 60000); const m = await text('#exFacts'); if (parseInt(m) !== b - a + 1) throw Error(`pages ${a} to ${b} came out as ${m}`); await calm();
  },
  window: async () => { await size(one([900, 1100, 1360, 1900]), one([600, 760, 860, 1200])); await wait(60); },
  bookColor: () => inBook(`[data-key=color] [data-v=${one(COLORS)}]`),
  bookPages: () => inBook(`[data-key=pages] [data-v=${one(['auto', 'double', 'single'])}]`),
  bookTurn: () => inBook('#rot'),
  bookOther: () => inBook(`[data-opt=${one(['flatten', 'fingers', 'edges', 'specks', 'swapLR'])}]`),
  rename: async () => { await calm(); await click('#title'); await ev("$('title').select()"); await send('Input.insertText', { text: 'name ' + below(1000) }); if (chance() < .5) await key('Enter'); else await ev("$('title').blur()"); },
  files: async (more, n = 1 + below(3)) => { if (!await ev('S.scanner.retake')) await calm(); const { result } = await send('Runtime.evaluate', { expression: "document.querySelector('#file')" }), all = readdirSync(demo).filter(f => /\.jpe?g$/.test(f) && !/laser/.test(f)); await send('DOM.setFileInputFiles', { objectId: result.objectId, files: Array.from({ length: n }, () => join(demo, one(all))) }); if (!more && chance() < .5) await until('!importing'); },
  fileFor: async () => { const s = await some(); await click(page(s)); await click('#vRe'); await until('S.scanner.retake'); await DO.files(false, 1); await until('!S.scanner.retake'); }, // it takes the place of that page
  dropIn: async () => { const s = await some(); await ev(`(async () => { const d = new DataTransfer(), c = cards.get('${s}'); d.items.add(new File([await (await fetch('/raw/' + bookId + '/${s}')).blob()], 'dropped.jpg', { type: 'image/jpeg' })); c.scrollIntoView({ block: 'center' }); const r = c.getBoundingClientRect(), o = { dataTransfer: d, cancelable: true, bubbles: true, clientX: r.left + r.width * ${chance().toFixed(2)}, clientY: r.top + 20 }; c.dispatchEvent(new DragEvent('dragover', o)); c.dispatchEvent(new DragEvent('drop', o)); })()`); await until('!importing'); },
  filesTwice: async () => { await DO.files(true); await DO.files(); }, // the second ones while the first are still coming in
  start: async () => { await calm(); await click('#booksBtn'); await click('#newTitle'); await send('Input.insertText', { text: 'book ' + below(1000) }); await key('Enter'); await done(); },
  open: async () => { const l = (await mine()).filter(b => b[1] !== now), b = l.length && one(l); if (b) await openAt(b[0]); },
  moveOut: async () => { await select(1 + below(2)); await click('#pMove'); await click('#moveTitle'); await send('Input.insertText', { text: 'moved ' + below(1000) }); await key('Enter'); await done(); await calm(); },
  moveOver: async () => { const l = (await mine()).filter(b => b[1] !== now); if (!l.length) return; const to = one(l)[1]; await select(1 + below(2)); await click('#pMove'); await click(`#moveList li:nth-child(${1 + await ev(`S.books.filter(b => b.id !== bookId).findIndex(b => b.id === '${to}')`)}) .open`); await done(); await calm(); },
  // From the book where pages went to, an undo leads back to the one where they came from.
  undoAfar: async () => { const to = await ev(`(u => u?.into && !u.hinted && S.books.some(b => b.id === u.into) && S.books.some(b => b.id === u.book) ? u.into : '')(undone.at(-1))`); if (!to) return; await calm(); if (to !== await ev('bookId')) await openAt(await ev(`S.books.findIndex(b => b.id === '${to}')`)); await key('z', mod); await until('/came from/.test($("toastMsg").textContent) && !$("undo").hidden'); await click('#undo'); await done(); await key('z', mod); await done(); },
  throwAway: async () => { const l = await mine(); if (l.length < 2) return; await calm(); await click('#booksBtn'); await click(`#bookList li:nth-child(${1 + one(l)[0]}) .icon`); await click('.acts button:last-child'); await done(); await calm(); },
};
let now = '';
const often = ['shoot', 'shoot', 'retake', 'retake', 'insert', 'remove', 'remove', 'putBack', 'after', 'step', 'leaveOut', 'leaveOut', 'color', 'moveOut', 'moveOver', 'undoAfar'], ALL = Object.keys(DO);

async function walk(number) {
  seed = number * 7919 + 13; for (let i = 0; i < 5; i++) chance();
  const hurry = number % 2 === 0, log = [], notes = new Map(), depth = () => ev('undone.length');
  const same = async (n, what) => { const want = notes.get(n); if (!want) return; const is = await books(); for (const id of new Set([...Object.keys(want), ...Object.keys(is)])) for (let i = 0; i < Math.max(want[id]?.length || 0, is[id]?.length || 0); i++) if (want[id]?.[i] !== is[id]?.[i]) throw Error(`${what}\n  was ${want[id]?.join('\n      ')}\n  is  ${is[id]?.join('\n      ')}`); };
  // Presses the keys for it. The step may belong to another book than the one that is open.
  const back = async forth => {
    const u = await ev(forth ? 'redone.length ? [redone.at(-1).home, said(redone.at(-1))] : null' : 'undone.length ? [undone.at(-1).book, said(undone.at(-1))] : null'); if (!u) return false;
    await calm(); if (u[0] && u[0] !== await ev('bookId')) await openAt(await ev(`S.books.findIndex(b => b.id === '${u[0]}')`));
    const n = await depth(); if (!hurry) await rest(); if (chance() < .4) await click(forth ? '#redoBtn' : '#undoBtn'); else await key('z', forth ? mod + 8 : mod); await done(); log.push((forth ? 'redo ' : 'undo ') + u[1]);
    const k = await depth(); if (k !== n + (forth ? 1 : -1)) throw Error(`${forth ? 'redo' : 'undo'} went from step ${n} to ${k}: ${await text('#toastMsg')}`);
    if (!notes.has(k)) notes.set(k, await books()); else await same(k, `after ${forth ? 'redoing' : 'undoing'} “${u[1]}”`); return true;
  };
  try {
    await calm(); await DO.start(); since = await ev('bookId'); await ev('(undone.length = redone.length = 0, 1)'); for (let i = 0; i < 4; i++) await shoot(); await rest(); notes.set(await depth(), await books());
    for (let i = 0; i < steps; i++) {
      now = await ev('S.book ? bookId : ""'); const c = chance();
      if (hurry && c < .18) { await key('z', c < .12 ? mod : mod + 8); log.push(c < .12 ? 'undo, quickly' : 'redo, quickly'); await wait(below(150)); continue; }
      if (c < .12) { await back(false); continue; }
      if (c < .18) { await back(true); continue; }
      let what = chance() < .5 ? one(often) : one(ALL); if (!now) what = 'start'; else if (await ev('S.book.shots.length') < 2 && !['start', 'open', 'putBack', 'files'].includes(what)) what = 'shoot';
      const n = await depth(); log.push(what);
      // In a hurry, what one is about to click may be gone.
      await DO[what]().catch(async e => { if (!hurry) throw e; log.push('  ' + e.message.split('\n')[0].slice(0, 80)); await calm(); });
      await sane(what);
      if (hurry) { await wait(below(120)); continue; }
      await rest(); const k = await depth(); if (k > n) { for (const old of notes.keys()) if (old > n) notes.delete(old); notes.set(k, await books()); } else if (what !== 'open') await same(k, `after “${what}”, which nothing can undo`);
    }
    await calm(); await rest(); if (hurry) { notes.clear(); notes.set(await depth(), await books()); }
    const top = await depth(), last = notes.get(top); while (await back(false)); if (await depth()) throw Error('not all can be undone');
    while (await depth() < top) if (!await back(true)) throw Error('not all can be redone'); notes.set(top, last); await same(top, 'after undoing and redoing all');
    for (const [, id] of await mine()) for (let i = 0, l; (l = disk(id)).length; i++) { if (i > 20) throw Error(`the files of ${id}: ${l.join('; ')}`); await wait(100); }
    const wrong = errors.splice(0).filter(e => !hurry || !/status of 4\d\d/.test(e)); // what the app refuses, it says
    if (wrong.length) throw Error(wrong.join('\n'));
    console.log(`ok   walk ${number}, ${log.length} steps`); return true;
  } catch (e) { const now = await ev('JSON.stringify([S.book?.shots.filter(s => s.status === "queued"), S.scanner, S.trouble])').catch(() => ''); console.log(`FAIL walk ${number}: ${e.message}\n     after ${log.join(', ')}\n     with ${now}`); await calm().catch(() => {}); await ev('(all("dialog[open]").forEach(d => d.close()), over())').catch(() => {}); errors.length = 0; return false; }
}

let failed = 0;
try {
  await begin(app, demo); await click('#empty button'); await until('frames');
  for (let i = first; i < first + walks; i++) if (!await walk(i)) failed++;
} catch (e) { failed++; console.log('FAIL ' + e.message); }
await end();
console.log(failed ? `${failed} of ${walks} walks failed` : `all ${walks} walks came back`); process.exit(failed ? 1 : 0);
