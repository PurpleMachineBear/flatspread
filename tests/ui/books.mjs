// Books: their list, their name and their settings
import { active, assert, box, bring, click, ev, forgive, goods, ids, idle, item, items, key, leave, mod, newBook, openBook, pg, picture, read, redo, right, row, scan, settled, shoot, shown, test, text, tick, total, type, undo, until, view, wait } from './help.mjs';

const books = async () => { await click('#booksBtn'); await until('$("books").open'); }, more = title => click(`(${row(title)}.querySelector('.icon'))`), shut = async () => { await key('Escape'); await until('!$("books").open'); };
test('the settings of a book show what they do, and each can be undone', scan(2), async () => {
  await click('#optsBtn'); await picture('settings'); for (const c of ['gray', 'bw', 'photo', 'color']) { await click(`#opts [data-v=${c}]`); await until(`S.book.options.color === '${c}' && ${idle}`); assert.equal(await shown('#opts'), true, c); assert.equal(await ev(`$("opts").querySelector('[data-v=${c}]').getAttribute('aria-pressed')`), 'true'); }
  assert.equal(await shown('#rot'), false, 'what is seldom needed is one step further'); assert.equal(await text('#optsSum'), 'Color'); await click('#optsMore summary'); await picture('settings-more'); await click('#rot'); await until(`S.book.options.rotate === 90 && ${idle}`); assert.equal(await text('#optsSum'), 'Color · 90°');
  // The shutter works beside them, and a message stands beside them.
  const n = (await ids()).length; await key(' '); await until(`S.book.shots.length === ${n + 1} && ${idle}`); assert.equal(await ev('S.book.options.rotate'), 90); await undo(); assert.equal(await shown('#opts'), true); assert.equal(await shown('#toast'), true); assert.equal(await ev('(([a, b]) => a.right <= b.left || b.right <= a.left)([$("toast"), $("opts")].map(e => e.getBoundingClientRect()))'), true); await picture('beside-settings'); await key('Escape'); assert.equal(await shown('#opts'), false);
  await undo(); assert.equal(await ev('S.book.options.rotate'), 0); for (const c of ['photo', 'bw', 'gray', 'color']) { await undo(); assert.equal(await ev('S.book.options.color'), c); } await redo(); assert.equal(await ev('S.book.options.color'), 'gray');
});
test('a book that reads from right to left runs that way', scan(3), async () => {
  const swap = async () => { await click('#optsBtn'); await click('[data-opt=swapLR]'); await settled(); await key('Escape'); }, x = no => ev(`${pg(no)}.getBoundingClientRect().left`);
  await swap(); await picture('right-to-left'); assert.ok(await x(1) > await x(2) && await x(2) > await x(3), 'the first page is on the right'); assert.deepEqual(await ev('[picking, sel.size]'), [false, 0]);
  await view(1); await click('#vPrev'); assert.match(await text('#vPos'), /^Pages 3–4/); await key('ArrowRight'); assert.match(await text('#vPos'), /^Pages 1–2/); assert.equal(await ev('$("vNext").ariaDisabled'), 'true'); await key('ArrowLeft'); assert.match(await text('#vPos'), /^Pages 3–4/); await leave();
  await click(tick(1)); assert.deepEqual(await ev('picks().map(x => x.p.side)'), ['R', 'L']); await swap(); assert.deepEqual(await ev('picks().map(x => [x.no, x.p.side])'), [[1, 'L'], [2, 'R']]);
});
test('the name of a book is changed where it stands, and never lost', scan(2), async () => {
  const name = () => ev('$("title").value'), was = await name(); await click('#title'); assert.match(await text('#shot'), /^You are typing the title/); await key('a', mod); await type('Alice'); await key('Enter'); await until('S.book.title === "Alice"'); assert.equal(await active(), 'shoot'); await wait(200); assert.equal((await ids()).length, 2, 'the Enter took a photo'); await undo(); assert.equal(await name(), was); await redo(); assert.equal(await name(), 'Alice');
  await click('#title'); await key('a', mod); await type('Nothing'); await key('Escape'); assert.equal(await name(), 'Alice'); assert.equal(await shown('#shot'), false); await click('#title'); await key('a', mod); await key('Backspace'); await key('Enter'); await settled(); assert.equal(await name(), 'Alice', 'a book has a name'); assert.equal(await ev('S.steps.undo.length'), 1);
  // What is written there is no key for the pages, and a click beside them ends the writing.
  await click('#title'); await key('a', mod); await type('r f'); await key('Delete'); assert.equal((await ids()).length, 2); await type('Bob'); const r = await box('#scroll'); await click([r.right - 30, r.bottom - 6]); await until('S.book.title === "r fBob"'); assert.notEqual(await active(), 'title');
});
test('books are begun, opened, and one begun by mistake goes again', scan(2), async () => {
  const one = await ev('bookId'), first = await ev('S.book.title'); await click('#freshBook'); await until(`S.books.length === 2 && !S.book.shots.length`); await until('!$("toast").hidden'); await picture('new-book'); await click('#undo'); await until(`S.books.length === 1 && bookId === '${one}'`);
  // With a photo on its way it stays.
  await books(); await type('Second'); await key('Enter'); await until('S.book?.title === "Second" && !$("toast").hidden'); const two = await ev('bookId'); await ev('(shoot(), $("undo").click(), 1)'); await until(`S.book?.shots.length === 1 && ${idle}`); await until('/^There are pages in this book/.test($("toastMsg").textContent)'); assert.equal(await ev('bookId'), two); forgive(/\/trash$/); await undo(); await until('!S.book.shots.length');
  await books(); await picture('books'); await click(`(${row(first)}.querySelector('.open'))`); await until(`S.book?.id === '${one}'`); assert.equal((await ids()).length, 2);
});
test('a book thrown away comes back, and never takes the place of the one that is open', scan(1), async () => {
  const one = await ev('bookId'), two = await newBook('Second'); await goods(); await bring(1, 'good(600)'); const away = async () => { await more('Second'); await picture('book-more'); await click('.acts button:last-child'); await until(`S.binned.some(b => b.id === '${two}')`); await ev('queue.then(() => 1)'); }, back = () => until(`!S.binned.length && S.books.some(b => b.id === '${two}')`);
  await books(); await away(); await until('!S.book && !S.scanner.book'); await shut(); await picture('no-book'); await key('z', mod); await back(); await until(`bookId === '${two}' && total === 1`);
  await openBook(one); await books(); await away(); assert.equal(await ev('bookId'), one); await picture('binned');
  // A click beside a button closes nothing, one beside the panel does. In the list there is a way back, too.
  const r = await box('#books'); for (const at of [[r.x + 6, r.y + 6], [r.x + r.width / 2, r.y + 8]]) await click(at); assert.equal(await ev('$("books").open'), true); await click(`([...document.querySelectorAll("#bookList .note button")][0])`); await back(); await ev('queue.then(() => 1)'); assert.equal(await text('#toastMsg'), 'Put back: “Second”.'); await click([r.x - 20, r.y + 20]); await until('!$("books").open'); assert.deepEqual(await ev('[bookId, $("viewer").open]'), [one, false]);
});
test('in the list a book keeps the name that was typed', read(1), async () => {
  const title = await ev('S.book.title'); await books(); await more(title); await type('Typed'); await click('#booksName'); await until('S.book.title === "Typed" && [...document.querySelectorAll("#bookList b")].some(b => b.textContent === "Typed")');
  if (!await shown('.acts')) await more('Typed'); await ev('(document.querySelector(".acts input").select(), 1)'); await type('Not this'); await key('Escape'); assert.equal(await ev('$("books").open'), true); await shut(); await wait(400); assert.equal(await ev('S.book.title'), 'Typed'); await undo(); assert.equal(await ev('S.book.title'), title);
  // The other button offers the same.
  await books(); await right(`(${row(title)}.querySelector('.open'))`); assert.deepEqual(await items(), ['Open', 'Rename', 'Show folder', 'Move to Trash']); await click(item('Rename')); await type('Again'); await key('Enter'); await until('S.book.title === "Again"');
});
test('a second Enter starts no second book', read(1), async () => {
  await books(); await type('Once'); await ev('($("newBook").requestSubmit(), $("newBook").requestSubmit(), 1)'); await until('S.book?.title === "Once"'); await wait(400); assert.equal(await ev('S.books.length'), 2);
});
test('an empty book has settings and says how pages come in', read(0), async () => {
  await newBook('Empty'); assert.deepEqual([await shown('#optsBtn'), await shown('#pick'), await text('#empty h2')], [true, false, 'This book has no pages yet']); await picture('empty-book'); await click('#optsBtn'); await click('#opts [data-v=gray]'); await until('S.book.options.color === "gray"');
});
