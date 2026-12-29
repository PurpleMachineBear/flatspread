// Wanders through the interface at random and compares: whatever was done in whatever order, an undo
// has to bring back exactly what was there before, a redo what was there after, no other book may
// change, and on the disk there must be all that belongs to a book.
//   node tests/walk.mjs target/release/flatspread demo [walks] [first number] [steps]
// Every second walk is in a hurry and does not wait for anything. The number of a walk that failed
// repeats it. JOBS=4 runs four side by side. This tries samples; docs/verification.md says what is
// proven for all orders.
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { click, end, ev, here, idle, key, look as size, mod, mouse, odd, send, steady, text, type, until, wait, wheel, within } from './browser.mjs';

const [app, demo] = process.argv.slice(2, 4).map(p => resolve(p)), [walks = 10, first = 1, steps = 30] = process.argv.slice(4).map(Number), photos = readdirSync(demo).filter(f => /\.jpe?g$/.test(f) && !/laser/.test(f));
const chance = () => (here().seed = (here().seed * 1103515245 + 12345) & 0x7fffffff) / 0x80000000, below = n => Math.floor(chance() * n), one = l => l[below(l.length)];

const done = () => ev('queue.then(() => refresh()).then(() => 1)'), rest = async () => { await done(); await until(`!importing && (!S.book && !S.scanner.taking || ${idle})`); await done(); await chosen(); }; // once the open book was thrown away, none is
// What is shown as selected is what is selected, and every photo of the book is there once, in order.
const chosen = async () => {
  const w = await ev(`(() => {
    const ids = (S.book?.shots || []).map(s => s.page), l = [...$('grid').children], shown = l.map(c => c.dataset.id);
    if (shown.join() !== ids.join()) return 'other photos are shown: ' + shown + ' for ' + ids;
    if ([...sel].some(id => !ids.includes(id))) return 'selected but gone';
    if (l.some(c => (c.ariaSelected === 'true') !== sel.has(c.dataset.id))) return 'shown as selected, or not';
    return ids.length && l.filter(c => c.tabIndex === 0).length !== 1 ? 'the keys cannot get there' : '';
  })()`); if (w) throw Error(w);
};
const sane = async what => { const wrong = await odd(); if (wrong.length) throw Error(`after “${what}”: ${wrong.join(', ')}`); };
const calm = async () => { for (let i = 0; i < 6 && await ev(`!!document.querySelector('dialog[open],.pop:not([hidden])') || sel.size > 0 || picking`); i++) { await key('Escape'); await wait(50); } };
// All that can be seen of the books, once every photo is worked on, and which step was the last one
const books = () => ev(`(async () => {
  const get = async b => (await fetch('/api/state?book=' + b)).json(), look = o => JSON.stringify(o || '');
  for (;;) {
    const all = {}; let busy = false;
    for (const { id } of (await get('')).books) { const { book: b, steps } = await get(id); busy ||= b.shots.some(s => s.status === 'queued'); all[id] = { last: steps.undo[0]?.n || 0, is: [b.title, look(b.options), ...b.shots.map(s => [s.id, s.status, ...s.pages.map(p => p.side + (p.hidden ? ' out' : '') + (p.fine ? ' fine' : '')), (s.fine || []).join('+'), look(s.override)].join(', '))] }; }
    if (!busy) return all; await new Promise(f => setTimeout(f, 40));
  }
})()`);
// Every photo is there and belongs to the book, also those taken out, and every page has its picture.
function disk(id) {
  const dir = d => readdirSync(join(here().lib, id, d)), b = JSON.parse(readFileSync(join(here().lib, id, 'book.json'))), pages = dir('pages'), raw = dir('raw').filter(f => /\.jpg$/.test(f) && !/laser/.test(f)).map(f => f.slice(0, -4)), all = [...b.shots, ...(b.removed || []).map(r => r.shot)].flatMap(s => [s.id, ...(s.under || []), ...(s.also || [])]);
  return [...all.filter(n => !raw.includes(n)).map(n => 'no photo ' + n), ...raw.filter(n => !all.includes(n)).map(n => 'in no book: ' + n), ...all.filter((n, i) => all.indexOf(n) < i).map(n => 'there twice: ' + n),
    ...b.shots.filter(s => s.status === 'done').flatMap(s => s.pages.map((_, i) => `${s.id}_r${s.made}_${i}.jpg`)).filter(p => !pages.includes(p)).map(p => 'no page ' + p)];
}

const page = id => `((t, s) => (t.offsetHeight > s.clientHeight - 60 && t.scrollIntoView({ block: 'center' }), t))(cards.get('${id}').querySelector('.pg'), scroller)`, // one that is higher than the list is clicked in its middle, too
  some = async () => { await calm(); return one(await ev('list.filter(x => x.p).map(x => x.s.page)')); };
const open = async () => { await click(page(await some())); await until('$("viewer").open'); };
// Every third time a frame is drawn with the mouse, from beside a photo over it and maybe some more.
const frame = async () => {
  if (chance() < .5) await click('#pick'); // then it may begin on a page as well
  const [l, t] = await ev(`(b => { b.scrollIntoView({ block: 'center' }); const r = b.getBoundingClientRect(); return [r.left, r.top]; })($('grid').children[${below(await ev('$("grid").children.length'))}])`), a = [l + one([-9, await ev('picking') ? 60 : -9]), t + 20], b = [l + 40 + below(300), t + 60 + below(200)];
  await mouse('Pressed', a); for (const f of [.5, 1]) await mouse('Moved', a.map((v, i) => v + (b[i] - v) * f), { buttons: 1 }); await mouse('Released', b);
};
const select = async n => { await calm(); if (n > 1 && below(3) === 0) { await frame(); if (await ev('sel.size')) return; } for (const k of new Set(await Promise.all(Array.from({ length: n }, () => ev('list.filter(x => x.p).map(x => x.s.page)').then(one))))) await click(page(k), mod); };
// The simulated scanner has three pages. Three photos without a look between them, and the first page
// lies there again, which automatic capture rightly takes for the one it knows. What is asked for after the photo is
// the second picture from there on.
const shoot = async () => { const was = await ev('S.scanner.taken'); await key(' '); await until(`S.scanner.taken > ${was} && !S.scanner.taking`); for (let i = here().hurry ? 2 : 0; i < 2; i++) await until(`seq > ${await ev('seq')}`); };
const line = async name => { await until('!$("menu").hidden'); const b = `[...document.querySelectorAll('#menu button:enabled')].find(b => /^(${name})$/.test(b.textContent))`; if (!await ev(`!!${b}`)) { await key('Escape'); return false; } await click(`(${b})`); return true; };
// The other button of the mouse, on a photo or on a page in the viewer, and one line of what it offers
const other = async (q, name) => { const p = await steady(q); await click(p, { button: 'right' }); return line(name); };
const inBook = async q => { await calm(); await click('#optsBtn'); if (!await ev(`document.querySelector('${q}').checkVisibility()`)) await click('#optsMore summary'); await click(q); await calm(); };
const look = async q => { if (chance() < .5) { await select(1 + below(3)); await click('#pLook'); } else { await open(); await click('#vLook'); } if (!await ev(`document.querySelector('${q}').disabled`)) await click(q); await calm(); };
const openAt = async i => { await calm(); await click('#booksBtn'); await click(`#bookList li:nth-child(${i + 1}) .open`); await done(); };
const files = async (n = 1 + below(3)) => { const { result } = await send('Runtime.evaluate', { expression: "document.querySelector('#file')" }); await send('DOM.setFileInputFiles', { objectId: result.objectId, files: Array.from({ length: n }, () => join(demo, one(photos))) }); };
// Something is dragged over a photo and dropped there.
const dropOn = (id, what, from) => ev(`(async () => {
  const d = new DataTransfer(), c = cards.get('${id}'); ${what}; c.scrollIntoView({ block: 'center' }); const r = c.getBoundingClientRect(), o = { dataTransfer: d, cancelable: true, bubbles: true, clientX: r.left + r.width * ${chance().toFixed(2)}, clientY: r.top + 20 }, s = ${from ? `cards.get('${from}')` : 'null'};
  s?.dispatchEvent(new DragEvent('dragstart', { dataTransfer: d, bubbles: true, cancelable: true })); c.dispatchEvent(new DragEvent('dragover', o)); c.dispatchEvent(new DragEvent('drop', o)); s?.dispatchEvent(new DragEvent('dragend', { dataTransfer: d, bubbles: true })); return 1;
})()`);
const after = async () => { await until('$("mover").open'); await type(String(below(1 + await ev('total')))); await key('Enter'); await wait(60); await calm(); };
const COLORS = ['color', 'gray', 'bw', 'photo'];
const DO = {
  shoot: async () => { await calm(); await shoot(); },
  auto: async () => { await calm(); const was = await ev('S.scanner.taken'); await click('.switch:has(#auto)'); try { await until(`S.scanner.taken > ${was + below(2)}`, here().hurry ? 10000 : 30000); } finally { await click('.switch:has(#auto)'); await until('!S.scanner.auto && !S.scanner.taking'); } }, // or it would go on until the end
  retake: async () => { await open(); await click('#vRe'); await until('S.scanner.retake'); await shoot(); },
  cancel: async () => { await open(); await click('#vRe'); await until('S.scanner.retake'); await key('Escape'); await until('!S.scanner.retake'); },
  insert: async () => { await other(page(await some()), 'Insert pages before'); await until('S.scanner.before'); await shoot(); },
  remove: async () => { await select(1 + below(3)); await key('Delete'); },
  removeOne: async () => { await open(); await click('#vDel'); await calm(); },
  putBack: async () => { await calm(); if (!await ev('$("goneBtn").checkVisibility()')) return; await click('#goneBtn'); if (chance() < .3 && await ev('usable($("goneAll"))')) await click('#goneAll'); else await click(`(l => l[${below(4)} % l.length])([...document.querySelectorAll('#goneList button')])`); await done(); await calm(); },
  after: async () => { await select(1 + below(2)); await click('#pMove'); await after(); },
  front: async () => { await select(1); await click('#pMove'); await click('#moveFirst'); },
  drag: async () => { const a = await some(), b = await some(); if (a !== b) await dropOn(b, '', a); },
  leaveOut: async () => { await select(1 + below(3)); await click(one(await ev('["pHide", "pShow"].filter(b => !$(b).hidden).map(b => "#" + b)'))); },
  leaveOne: async () => { await calm(); const k = one(await ev('list.filter(x => x.p).map(x => x.key)')); await click(`.pg[data-key="${k}"] .leave`); },
  allFine: async () => { await select(3); if (await ev('$("pFine").hidden')) return calm(); await click('#pFine'); },
  fine: async () => { await calm(); const x = await ev('(x => x && [x.s.page, x.key])(toCheck.find(x => x.p))'); if (!x) return; await click(`.pg[data-key="${x[1]}"]`); if (chance() < .5) await key('f'); else await ev(`[...$('vCaps').querySelectorAll('.fine:not([hidden])')].find(usable)?.click()`); await done(); await calm(); },
  menu: async () => { await other(page(await some()), one(['Remove|Remove both pages', 'Leave out of export|Leave page \\\\d+ out of the export|Include in export', 'Page is fine|Pages are fine', 'Select'])); },
  menuAll: async () => { await select(2 + below(2)); if (await ev('sel.size') < 2) return calm(); await other(page(await ev('[...sel][0]')), one(['Leave out', 'Include', 'Remove', 'Pages are fine'])); },
  menuMove: async () => { await other(page(await some()), 'Move…'); await after(); },
  menuInside: async () => { await open(); await click('#vMore'); await line(one(['Leave out of export|Leave page \\\\d+ out of the export', 'Include in export', 'Page is fine|Pages are fine'])); await done(); await calm(); },
  // Looks on, with the wheel and the keys, and changes nothing
  lookOn: async () => { await open(); for (let i = 0; i < 4; i++) { if (chance() < .6) await wheel('#vWrap', one([-120, 120])); else await key(one(['Home', 'End', 'ArrowDown', 'ArrowUp', ' '])); await wait(60); } await calm(); },
  color: () => look(`#lColor [data-v=${one(COLORS)}]`),
  turn: () => look('#lRot'),
  asBook: () => look('#lOwn'),
  // As many pages come out as were chosen and are not left out, and nothing changes.
  exportSome: async () => {
    await select(1 + below(3)); const n = await ev('picks().filter(x => x.p && !x.p.hidden).length'); if (!n || await ev('$("pExport").disabled || $("pExport").ariaDisabled === "true"')) return calm();
    await click('#pExport'); await click('#exGo'); await until('!$("exDone").hidden', 300000); const m = await text('#exFacts'); if (parseInt(m) !== n) throw Error(`${n} pages came out as ${m}`); await calm();
  },
  window: async () => { await size(one([900, 1100, 1360, 1900]), one([600, 760, 860, 1200])); await wait(60); },
  bookColor: () => inBook(`[data-key=color] [data-v=${one(COLORS)}]`),
  bookPages: () => inBook(`[data-key=pages] [data-v=${one(['auto', 'double', 'single'])}]`),
  bookTurn: () => inBook('#rot'),
  bookOther: () => inBook(`[data-opt=${one(['flatten', 'fingers', 'edges', 'specks', 'swapLR'])}]`),
  rename: async () => { await calm(); await click('#title'); await ev("$('title').select()"); await type('name ' + below(1000)); if (chance() < .5) await key('Enter'); else await ev("$('title').blur()"); },
  files: async () => { await calm(); await files(); if (chance() < .5) await until('!importing'); },
  filesTwice: async () => { await calm(); await files(); await files(); }, // the second ones while the first are still coming in
  dropIn: async () => { const s = await some(); await dropOn(s, `d.items.add(new File([await (await fetch('/raw/' + bookId + '/' + cards.get('${s}').dataset.id)).blob()], 'dropped.jpg', { type: 'image/jpeg' }))`); await until('!importing'); },
  start: async () => { await calm(); await click('#booksBtn'); await click('#newTitle'); await type('book ' + below(1000)); await key('Enter'); await done(); },
  open: async () => { const l = await ev('S.books.map((b, i) => i).filter(i => S.books[i].id !== bookId)'); if (l.length) await openAt(one(l)); },
  throwAway: async () => { await calm(); await click('#booksBtn'); await click(`#bookList li:nth-child(${1 + below(await ev('S.books.length'))}) .icon`); await click('.acts button:last-child'); await done(); if (chance() < .5) { await click('#undo'); await done(); } await calm(); },
};
const often = ['shoot', 'shoot', 'retake', 'retake', 'insert', 'remove', 'remove', 'putBack', 'after', 'drag', 'leaveOut', 'leaveOut', 'color'], ALL = Object.keys(DO);

async function walk(number, w) {
  w.seed = number * 7919 + 13; for (let i = 0; i < 5; i++) chance();
  const hurry = w.hurry = number % 2 === 0, log = [], notes = new Map(); // how a book was after each of its steps
  const same = async what => { for (const [id, { last, is }] of Object.entries(await books())) { const k = id + ' ' + last, was = notes.get(k); notes.set(k, was || is); if (was && was.join('\n') !== is.join('\n')) throw Error(`${what}, step ${last} of ${id}\n  was ${was.join('\n      ')}\n  is  ${is.join('\n      ')}`); } };
  const next = way => ev(`S.book && S.steps?.${way}[0] ? [S.steps.${way}[0].n, speak(S.steps.${way}[0])] : null`);
  const back = async way => { // presses the keys or the button for it
    await calm(); await rest(); const s = await next(way); if (!s) return false;
    await ev(`(offered && offered.step?.n !== ${s[0]} && hush(), 1)`); // the keys do what the message offers
    if (chance() < .4) await click(`#${way}Btn`); else await key('z', way === 'redo' ? mod + 8 : mod); await rest(); log.push(way + ' ' + s[1]);
    if ((await next(way))?.[0] === s[0]) throw Error(`${way} did nothing: ${await text('#toastMsg')}`); await same(`after ${way} of “${s[1]}”`); return true;
  };
  try {
    await until('S.scanner'); await ev('connect()'); await until('frames'); await DO.start(); await same('at first'); for (let i = 0; i < 4; i++) await shoot(); await rest(); await same('at first');
    for (let i = 0; i < steps; i++) {
      const c = chance();
      if (hurry && c < .18) { await key('z', c < .12 ? mod : mod + 8); log.push(c < .12 ? 'undo, quickly' : 'redo, quickly'); await wait(below(150)); continue; }
      if (c < .18) { await back(c < .12 ? 'undo' : 'redo'); continue; }
      let what = chance() < .5 ? one(often) : one(ALL); if (!await ev('!!S.book')) what = 'start'; else if (await ev('S.book.shots.length') < 2 && !['start', 'open', 'putBack', 'files'].includes(what)) what = 'shoot';
      log.push(what);
      // In a hurry, what one is about to click may be gone.
      await DO[what]().catch(async e => { if (!hurry) throw e; log.push('  ' + e.message.split('\n')[0].slice(0, 80)); await calm(); });
      await sane(what); if (hurry) await wait(below(120)); else { await rest(); await same(`after “${what}”`); }
    }
    await calm(); await until('!importing'); await rest(); if (hurry) notes.clear();
    // Everything back to the beginning, and forth again
    for (const id of await ev('S.books.map(b => b.id)')) {
      if (await ev('bookId') !== id) await openAt(await ev(`S.books.findIndex(b => b.id === '${id}')`)); await rest(); await same('at the end'); const last = await next('undo');
      let n = 0; while (await back('undo')) n++; const all = await books(); if (all[id].is.length > 2) throw Error('not all can be undone: ' + all[id].is.join('\n'));
      while (n-- > 0) if (!await back('redo')) throw Error('not all can be redone'); if ((await next('undo'))?.[0] !== last?.[0]) throw Error('not where it was');
      for (let i = 0, l; (l = disk(id)).length; i++) { if (i > 20) throw Error(`the files of ${id}: ${l.join('; ')}`); await wait(100); }
    }
    const wrong = w.errors.filter(e => !hurry || !/status of 4\d\d/.test(e)); if (wrong.length) throw Error(wrong.join('\n')); // what the app refuses, it says
    console.log(`ok   walk ${number}, ${log.length} steps`); return true;
  } catch (e) { const now = await ev('JSON.stringify([S.book?.shots.filter(s => s.status === "queued").length, S.scanner, S.trouble, $("toastMsg").textContent])').catch(() => ''); console.log(`FAIL walk ${number}: ${e.message}\n     after ${log.join(', ')}\n     with ${now}`); return false; }
}

let failed = 0; const todo = Array.from({ length: walks }, (_, i) => first + i);
await Promise.all([...Array(+process.env.JOBS || 1)].map(async () => { for (let i; (i = todo.shift()) !== undefined;) if (!await within(app, demo, '', w => walk(i, w)).catch(e => console.log(`FAIL walk ${i}: ${e.message}`))) failed++; }));
await end(); console.log(failed ? `${failed} of ${walks} walks failed` : `all ${walks} walks came back`); process.exit(failed ? 1 : 0);
