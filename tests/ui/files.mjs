// Photos that come from files, and files that are made of the pages
import { active, assert, box, bring, click, ev, forgive, goods, honest, idle, ids, key, keysOf, leave, listen, look, mod, newBook, openBook, order, pg, picture, read, redo, right, item, scan, settled, shoot, shown, stub, test, text, tick, total, twice, type, undo, until, view, wait } from './help.mjs';
import { existsSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

const made = w => existsSync(join(w.lib, 'exports')) ? readdirSync(join(w.lib, 'exports')).sort() : [], which = () => ev('whichPages()'), name = () => ev('$("exName").value'), shut = async () => { await key('Escape'); await until('!$("exporter").open'); };
const go = async () => { await click('#exGo'); await until('!$("exDone").hidden', 300000); };
test('the pages that are selected are exported, or the whole book', read(3), async w => {
  await click(tick(2)); await click(pg(4), 8); await click('#pExport'); assert.equal(await which(), 'picked'); await picture('export'); await go(); assert.match(await text('#exFacts'), /^4 pages/); assert.match(await text('#exFile'), /p1-4\.pdf$/); await picture('exported'); await click('#exporter .shut'); assert.equal(made(w).length, 1);
  await key('Escape'); await click('#export'); assert.equal(await which(), 'all'); assert.equal(await shown('#exPicked'), false); await click('input[value=small]'); await go(); assert.match(await text('#exFacts'), /^6 pages/); await shut(); assert.equal(made(w).length, 2);
});
test('pages that are left out stay out, also of an export of selected ones', read(3), async w => {
  await click(`(${pg(2)}.querySelector('.leave'))`); await until('list[1].p.hidden'); assert.equal(await ev('list[0].p.hidden || $("viewer").open || sel.size > 0'), false); await picture('left-out');
  await click(tick(1)); assert.equal(await text('#pickedN'), '2 selected, 1 of them left out of the export'); assert.deepEqual([await shown('#pHide'), await shown('#pShow')], [true, false]); await click('#pExport'); assert.match(await text('#exPicked'), /selected 1 page \(1 more left out of the export\)$/);
  await click('input[value=pictures]'); await click('#exName'); await type('two: words'); await click('input[value=all]'); assert.match(await text('#exWarn'), /1 page is left out of the export/); await click('input[value=picked]'); await go(); assert.match(await text('#exFacts'), /^1 page/); assert.equal(await text('#exFile'), 'Folder “two- words”'); assert.deepEqual(readdirSync(join(w.lib, 'exports', 'two- words')), ['001.jpg']);
});
test('a file gets the name that is shown, and goes where it says', read(3), async () => {
  const title = await ev('S.book.title'); await click('#export'); assert.equal(await name(), title); await click('input[value=small]'); assert.equal(await name(), title + ' (small)'); await click('input[value=full]'); assert.equal(await name(), title); assert.match(await text('#exDir'), /exports$/); assert.equal(await shown('#exChoose'), false);
  // Emptied, it is the usual one again; its end can be added to.
  await click('#exName'); assert.equal(await ev('getSelection().toString()'), title); await key('End'); await type('-2'); assert.equal(await name(), title + '-2'); await ev('refresh()'); assert.equal(await name(), title + '-2'); await ev('($("exName").select(), 1)'); await key('Backspace'); await ev('refresh()'); assert.equal(await name(), ''); await click('#exportName'); assert.equal(await name(), title);
  // It is for this file and this book.
  await click('#exName'); await type('Mine'); await shut(); await click('#export'); assert.equal(await name(), 'Mine'); await shut(); const one = await ev('bookId'); await newBook('Beside'); await goods(); await bring(1, 'good(600)'); await click('#export'); assert.equal(await name(), 'Beside'); await shut(); await openBook(one);
  await click(tick(1)); await click(tick(5)); await click('#pExport'); assert.equal(await name(), title + ' p1-2,5-6'); await picture('export-name'); await go(); assert.ok((await text('#exFile')).endsWith(' p1-2,5-6.pdf')); await shut(); await key('Escape');
  // Where the app can ask for a folder, it does. A long one pushes nothing out of the window.
  await stub(`if (p === 'exports/choose') { await new Promise(f => { window.letPanel = f; }); window.asked = 1; } if (p.startsWith('state')) r.exports = { dir: window.asked ? '/Users/me/Desktop' : r.exports.dir, choose: true }`, /^exports.choose$/); await click('#export'); assert.equal(await ev('$("exAsk").hidden'), true); await click('#exChoose');
  // The panel of some systems takes its time. Until it was answered, the window says what it waits for.
  await until('!!window.letPanel'); assert.match(await text('#exAsk'), /window that opens/); assert.equal(await ev('$("exAsk").hidden || !$("exChoose").disabled'), false); await picture('export-asking'); await ev('(letPanel(), 1)'); await until('$("exDir").textContent === "~/Desktop"'); await until('$("exAsk").hidden && !$("exChoose").disabled'); await picture('export-folder');
  await ev('($("exDir").textContent = "/a-long-folder".repeat(12), 1)'); assert.ok(await ev('$("exporter").scrollWidth <= $("exporter").clientWidth && $("exName").getBoundingClientRect().right < $("exporter").getBoundingClientRect().right'));
});
test('a long export shows how far it is, can be stopped, and says when it is done', read(2), async w => {
  // The answer is held back until the test lets it go, however fast the computer is.
  const begin = async answer => { await ev(`(() => { const real = window.fetch; window.letGo = null; window.fetch = (u, o) => { if (!u.endsWith('/export')) return real(u, o); window.fetch = real; return Promise.resolve(${answer}).then(r => new Promise(f => { window.letGo = () => f(r); })); }; })()`); await click('#export'); await click('input[value=pictures]'); await click('#exGo'); await until('!!window.letGo', 60000); };
  await begin('real(u, o)'); // Set and read in one go: news of the real export may come in at any time.
  assert.deepEqual(await ev('(S.exporting = { book: bookId, of: 40, read: 40, written: 16 }, render(S), [$("exWhat").textContent, $("export").textContent])'), ['Writing pages, 16 of 40', 'Exporting…']); await picture('exporting');
  await ev('(S.exporting = undefined, letGo(), 1)'); await until('!$("exDone").hidden && !S.exporting && S.exported'); await wait(300); assert.equal(await shown('#toast'), false); /* it is in the window already */ await shut(); assert.equal(made(w).length, 1);
  await begin('new Response(JSON.stringify({ error: "the export was stopped" }), { status: 409 })'); await click('#exStop'); await ev('(letGo(), 1)'); await until('!$("exportForm").hidden && $("toastMsg").textContent === "The export was stopped."'); assert.equal(await shown('#exWrong'), false); await shut(); forgive(/\/export$/);
  // One that began before the window was opened anew says so as well.
  await ev('(window.k = 0, 1)'); await stub(`if (p.startsWith('state')) { k++; r.exporting = k < 3 ? { book: r.book.id, of: 4, read: 4, written: k } : undefined; r.exported = { n: k < 3 ? 1 : 2, name: 'Anew.pdf' }; }`); for (const _ of 'abc') await ev('refresh()'); await until('/^Exported: Anew.pdf/.test($("toastMsg").textContent)');
});
test('what is exported goes along with the book', read(4), async () => {
  const told = () => ev('+/\\d+/.exec($("exAll").textContent)[0]'), [, b] = await ids(); await click(tick(3)); await click('#pExport'); assert.deepEqual([await which(), await told()], ['picked', 8]);
  await ev('askHide(list.filter(x => x.no === 1), true)()'); assert.equal(await told(), 7); await ev('takeBack()'); await settled(); assert.equal(await told(), 8);
  await ev(`askRemove(['${b}'])()`); assert.deepEqual([await told(), await which(), await shown('#exPicked')], [6, 'all', false]); await go(); assert.match(await text('#exFacts'), /^6 pages/);
});
test('photos of any kind are imported, and other files are named until somebody has seen to them', read(1), async () => {
  await goods(); const png = 'good(600).then(createImageBitmap).then(async b => { const c = Object.assign(document.createElement("canvas"), { width: b.width, height: b.height }); c.getContext("2d").drawImage(b, 0, 0); return new Promise(f => c.toBlob(f, "image/png")); })';
  await bring(1, `${png}.then(b => new File([b], "a.png", { type: "image/png" })), new File(["x"], "b.txt", { type: "text/plain" }), new File(["x"], "c.jpg", { type: "image/jpeg" })`); assert.equal(await ev('S.book.shots.at(-1).status'), 'done'); assert.match(await text('#toastMsg'), /^Imported 1 photo\./);
  assert.equal(await text('#refusedMsg'), '2 files were not imported'); await click('#refusedGo'); assert.deepEqual(await ev('[...document.querySelectorAll("#fileList li")].map(l => l.innerText.split("\\n"))'), [['b.txt', 'Not a photo'], ['c.jpg', 'The file is damaged, or of a kind that cannot be read here. JPEG and PNG can.']]); await picture('not-imported'); await key('Escape'); assert.equal(await shown('#refused'), true);
  await bring(1, 'good(600, "c.jpg")'); assert.equal(await text('#refusedMsg'), '1 file was not imported'); await click('#refusedGo'); await click('#filesDone'); assert.equal(await shown('#refused'), false); forgive(/\/import/);
  // What a file is does not follow from its name, and one with four inks is not damaged.
  const kinds = await ev(`(async () => { const p = await ${png}, head = inks => new File([new Uint8Array([255, 216, 255, 224, 0, 4, 0, 0, 255, 192, 0, 11, 8, 0, 9, 0, 9, inks, 1, 17, 0])], 'x.jpg'); return [await plain(await good(600)), await plain(head(3)), await plain(head(1)), await plain(head(4)), await plain(p)]; })()`); assert.deepEqual(kinds, [true, true, true, false, false]); await bring(1, `${png}.then(b => new File([b], "really a.jpg", { type: "image/jpeg" }))`); assert.equal(await ev('S.book.shots.at(-1).status'), 'done');
});
test('what is brought in together is one step, in the order of the names', scan(2), async () => {
  const old = await ids(), names = () => ev('S.book.shots.slice(2).map(s => s.name)'); await goods();
  await ev('(async () => { const call = async (p, n) => Promise.all([...Array(n)].map((_, i) => good(600, p + (9 + i) + ".jpg"))); const [a, b] = [await call("a", 3), await call("b", 2)]; b.push(new File(["x"], "note.txt")); await Promise.all([importFiles(a.reverse()), new Promise(f => setTimeout(f, 30)).then(() => importFiles(b))]); return 1; })()');
  await until(`!importing && S.book.shots.length === 7 && ${idle}`); const now = await ids(); assert.deepEqual(await names(), ['a9', 'a10', 'a11', 'b9', 'b10'].map(n => n + '.jpg')); assert.equal(await text('#refusedMsg'), '1 file was not imported'); await picture('imports');
  await undo(); await undo(); await order(old); await redo(); await redo(); await order(now); await undo(); await undo(); await order(old);
  // A photo taken while files come in is a step of its own, and what comes after it another.
  await ev('(Promise.all([600, 590, 580, 570].map(w => good(w))).then(importFiles), 1)'); await key(' '); await until(`S.book.shots.length === 7 && !importing && ${idle}`); const all = await ids(), n = await ev('S.steps.undo.length'); assert.ok(n === 2 || n === 3, String(n)); for (let i = 0; i < n; i++) await undo(); await order(old); for (let i = 0; i < n; i++) await redo(); await order(all);
});
test('photos from files go where the next one goes, or where they are dropped', scan(3), async () => {
  const [a, b, c] = await ids(); await goods(); const drop = (k, share) => ev(`(async () => { const d = new DataTransfer(); for (const w of [600, 590]) d.items.add(await good(w)); const c = $('grid').children[${k}]; c.scrollIntoView({ block: 'center' }); const r = c.getBoundingClientRect(), o = { dataTransfer: d, cancelable: true, bubbles: true, clientX: r.left + r.width * ${share}, clientY: r.top + 20 }, bar = () => !!document.querySelector('.shot.before,.shot.after'); c.dispatchEvent(new DragEvent('dragover', o)); const was = bar(); c.dispatchEvent(new DragEvent('drop', o)); return [was, bar()]; })()`);
  for (const [k, share, at] of [[1, .1, 1], [1, .9, 2], [2, .9, 3]]) { assert.deepEqual(await drop(k, share), [true, false]); await until(`S.book.shots.length === 5 && !importing && ${idle}`); const now = await ids(); assert.deepEqual(now.toSpliced(at, 2), [a, b, c], k + ' ' + share); assert.deepEqual(await ev(`S.book.shots.slice(${at}, ${at + 2}).map(s => s.name)`), ['590.jpg', '600.jpg']); await undo(); await order([a, b, c]); }
  await ev(`(insert('${b}'), 1)`); await until('S.scanner.before'); await bring(2, 'good(600), good(590)'); assert.deepEqual((await ids()).toSpliced(1, 2), [a, b, c]); await undo(); await order([a, b, c]); await key('Escape'); await until('!S.scanner.before');
});
test('what comes of an import is said where its photos are', read(2), async () => {
  await goods(); const one = await ev('bookId'), title = await ev('S.book.title'), two = await newBook('Beside'); await openBook(one); await ev('(window.toasts = [], new MutationObserver(() => toasts.push($("toastMsg").textContent)).observe($("toastMsg"), { childList: true }), 1)');
  await ev(`(async () => { const fs = [await good(600), await good(0)], p = importFiles(fs); openBook('${two}'); await p; return 1; })()`); await until(`!importing && S.book?.id === '${two}' && S.books.find(b => b.id === '${one}').pages > 4`); await until(`toasts.some(m => m.startsWith('“${title}”: Imported 2 photos'))`); await click('#undo'); await until(`S.books.find(b => b.id === '${one}').pages === 4`); assert.equal(await ev('bookId'), two); await openBook(one); assert.equal((await ids()).length, 2);
  // Whoever closes the window while photos come in is asked.
  assert.deepEqual(await ev('[false, true].map(on => { const was = importing; importing = on; const e = new Event("beforeunload", { cancelable: true }); dispatchEvent(e); importing = was; return e.defaultPrevented; })'), [false, true]);
});
