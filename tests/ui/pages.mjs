// The pages of a book: choosing, moving, removing, bringing back
import { active, assert, box, click, double, drag, ev, frames, goods, ids, idle, item, items, key, keysOf, leave, look, mod, mouse, openBook, newBook, order, pg, picture, read, redo, right, scan, settled, shoot, shown, still, stub, test, text, tick, toTile, total, type, undo, until, view, wait, wheel, wrong } from './help.mjs';

test('pages are selected singly, as a range and all at once', read(9), async () => {
  await click(tick(2)); assert.equal(await text('#pickedN'), 'Selected: pages 1–2'); await picture('one-photo'); await click(pg(5), 8); assert.equal(await text('#pickedN'), '6 selected'); await click(pg(5)); assert.equal(await text('#pickedN'), '4 selected'); await picture('selected');
  await key('a', mod); assert.equal(await ev('picks().length === total && sel.size === S.book.shots.length'), true); await key('Escape'); assert.equal(await shown('#picked'), false);
  // A range can shrink again.
  await click(tick(1)); await click(pg(9), 8); assert.equal(await ev('sel.size'), 5); await click(pg(4), 8); assert.equal(await ev('sel.size'), 2); await key('ArrowLeft', 8); assert.equal(await ev('sel.size'), 1);
});
test('several pages are selected and removed by plain clicks', read(5), async () => {
  const all = await ids(); await click('#pick'); assert.equal(await text('#pickedN'), 'Click or frame pages'); assert.equal(await ev('[$("pDel"), $("pMove"), $("pExport"), $("pHide")].every(b => b.disabled)'), true); await picture('picking');
  for (const n of [1, 6, 4, 6]) await click(pg(n)); assert.equal(await text('#pickedN'), '4 selected'); assert.equal(await ev('$("viewer").open'), false);
  await click('#pDel'); await order(all.slice(2)); assert.equal(await shown('#picked'), false); await undo(); await order(all);
  // Either page stands for the photo, and whoever takes the last one back goes on selecting.
  await click(tick(1)); await click(pg(2)); assert.deepEqual(await ev('[sel.size, picking, $("viewer").open]'), [0, true, false]); await click(pg(4)); assert.equal(await text('#pickedN'), 'Selected: pages 3–4'); await key('Escape'); assert.equal(await shown('#picked'), false);
  await view(1);
});
test('while one selects, a frame also begins on a page, and a selected page is dragged', read(5), async () => {
  const mid = k => ev(`(r => [r.left + r.width / 2, r.top + r.height / 2])(document.querySelector('[data-key="' + list[${k}].key + '"]').getBoundingClientRect())`), chosen = () => ev('list.map((x, i) => sel.has(x.s.page) ? i + 1 : 0).filter(Boolean)'), all = await ids();
  await ev('(scroller.scrollTop = 0, 1)'); await click('#pick'); const [a, b] = [await mid(0), await mid(2)]; await drag(a, b); assert.deepEqual(await chosen(), [1, 2, 3, 4]); assert.equal(await shown('#band'), false); assert.equal(await ev('$("viewer").open'), false);
  await key('Escape'); await click('#pick'); await click(await mid(0)); assert.deepEqual(await chosen(), [1, 2]); // the next click is one again
  await key('Escape'); await click('#pick'); await drag(a, b); await key('Escape'); await click(pg(1)); await until('$("viewer").open'); await leave(); // and also where that opens a page
  await key('Escape'); await click('#pick'); await key('Escape'); assert.notEqual(await active(), 'pick'); assert.deepEqual(await ids(), all);
});
test('a frame drawn from an empty place selects, and a click there ends that', read(9), async () => {
  const at = (k, dx, dy) => ev(`(r => [r.left + ${dx}, r.top + ${dy}])(document.querySelector('[data-key="' + list[${k}].key + '"]').firstChild.getBoundingClientRect())`), chosen = () => ev('list.map((x, i) => sel.has(x.s.page) ? i + 1 : 0).filter(Boolean)'), n = (await ids()).length; await look(900, 600);
  // From the gap behind pages 1 and 2 over 3 and 4; back again they are not selected any more
  const from = await at(2, -12, 4), to = await at(3, 40, 60); await drag(from, to, { stay: true }); assert.deepEqual(await chosen(), [3, 4]); assert.equal(await shown('#band'), true); await picture('band'); await mouse('Moved', [from[0] + 6, from[1]], { buttons: 1 }); assert.deepEqual(await chosen(), []); await mouse('Released', [from[0] + 6, from[1]]); assert.equal(await shown('#band'), false);
  await key('Escape'); await drag(from, to); assert.deepEqual(await chosen(), [3, 4]); assert.equal(await ev('$("viewer").open'), false);
  // Shift adds, the command key turns over, without either it begins anew, and Esc gives back what was selected.
  const left = await at(0, -8, 4), one = await at(0, 30, 60); await drag(left, one, { modifiers: 8 }); assert.deepEqual(await chosen(), [1, 2, 3, 4]); await drag(left, one, { modifiers: 4 }); assert.deepEqual(await chosen(), [3, 4]); await drag(left, one); assert.deepEqual(await chosen(), [1, 2]);
  await drag(from, to, { stay: true }); assert.deepEqual(await chosen(), [3, 4]); await key('Escape'); assert.deepEqual(await chosen(), [1, 2]); await mouse('Released', to); assert.deepEqual(await chosen(), [1, 2]);
  // A click that just misses a photo is meant for it.
  for (const want of [[1, 2, 3, 4], [1, 2]]) { await click(await at(2, -5, 40)); assert.deepEqual(await chosen(), want); }
  // At the edge the pages move along.
  const end = async () => { const r = await box('#scroll'); return [r.right - 40, r.bottom - 3]; }; await drag(left, await end(), { stay: true }); await mouse('Moved', await end(), { buttons: 1 }); /* the bar below is as high as what it says */ await until('scroller.scrollTop > 60 && sel.size > 4'); await mouse('Released', await end());
  await ev('(scroller.scrollTop = 0, 1)'); await click(await at(2, -12, 40)); assert.deepEqual(await chosen(), []); assert.equal(await shown('#picked'), false); assert.equal((await ids()).length, n);
});
test('while one selects, a double click opens and changes nothing', read(3), async () => {
  await click(tick(1)); await double(pg(3)); await until('$("viewer").open'); assert.equal(await ev('mine().some(x => x.no === 3)'), true); await leave(); assert.deepEqual(await ev('[...sel].map(id => nth(id))'), [0]);
  await double(tick(3)); await wait(100); assert.equal(await ev('$("viewer").open'), false);
});
test('selecting moves nothing, and the bar does not cover what was just chosen', scan(9), async () => {
  await ev('(scroller.scrollTop = 0, 1)'); await frames(); const id = await ev(`(s => [...$('grid').children].findLast(c => c.getBoundingClientRect().top < s.bottom - 30).dataset.id)(scroller.getBoundingClientRect())`), card = `(cards.get('${id}'))`, r = await box(card);
  await click([r.left + r.width / 2, Math.min(r.top + 20, 850)], mod); await until('sel.size === 1'); await until(`(r => r.bottom <= $('picked').getBoundingClientRect().top + 2 || r.height > scroller.clientHeight)(cards.get('${id}').getBoundingClientRect())`); await picture('bar'); await key('Escape');
  await ev('toEnd()'); await click('#pick'); await still(() => ev('scroller.scrollTop')); /* the end is reached smoothly */ await ev('(window.watched = $("grid").lastElementChild.dataset.id, 1)'); const y = () => ev('Math.round(cards.get(watched).getBoundingClientRect().top)'), top = await y(); await ev('($("grid").lastElementChild.firstElementChild.click(), 1)'); assert.equal(await ev('sel.size'), 1); assert.equal(await y(), top); /* then the bar uncovers it */ await until('cards.get(watched).getBoundingClientRect().bottom <= scroller.getBoundingClientRect().bottom'); const rest = await still(y); await shoot(); assert.equal(await still(y), rest); await key('Escape');
});
test('R takes again what is selected, not what was captured last', scan(3), async () => {
  const [a, b, c] = await ids(), was = await ev('S.book.shots.map(s => s.id)'); await click(tick(1)); await key('r'); await until(`S.scanner.retake === '${a}'`); await key(' '); await until(`S.book.shots[0].id !== '${was[0]}' && ${idle}`); await order([a, b, c]); assert.deepEqual(await ev('S.book.shots.slice(1).map(s => s.id)'), was.slice(1));
});
test('pages that are left out or out of the book are told of by how many they are', scan(3), async () => {
  const [a, b, c] = await ids(); await click(tick(1)); await click('#pHide'); await settled(); await click(tick(1)); await click(tick(3)); await ev(`askOrder(['${a}', '${b}'], r => r.length)()`); await settled(); await order([c, a, b]); assert.equal(await text('#toastMsg'), 'Moved. Now pages 3–4.');
  await undo(); assert.equal(await text('#toastMsg'), 'Moved back. Now pages 1–2.'); await ev(`askOrder(['${a}'], r => r.length)()`); await settled(); assert.equal(await text('#toastMsg'), 'Moved: 2 pages.'); await undo(); assert.equal(await text('#toastMsg'), 'Moved back: 2 pages.'); await undo(); await shoot(); await undo(); await ev('(ways(), 1)'); assert.equal(await ev('$("redoBtn").title'), 'Redo: Captured: 2 pages');
  // Its button goes when there is nothing to do again any more.
  assert.equal(await text('#undo'), 'Redo'); await ev(`api('scanner/shoot', { book: bookId })`); await until(`S.book.shots.length === 4 && ${idle}`); assert.equal(await shown('#toast') && await text('#undo') === 'Redo', false);
});
test('the arrow keys reach the pages from wherever they mean nothing else', read(9), async () => {
  const at = () => ev('nth(document.activeElement.dataset?.id)'); await key('ArrowRight'); assert.equal(await at(), 0); await key('ArrowRight'); await key('ArrowRight'); assert.equal(await at(), 2); await ev('(document.activeElement.blur(), 1)'); await key('ArrowLeft'); assert.equal(await at(), 2, 'it begins where one was'); await key('End'); assert.equal(await at(), 8);
  await ev('(document.activeElement.blur(), 1)'); await key('Home'); assert.equal(await at(), 0); await ev('(document.activeElement.blur(), 1)'); await key('End'); assert.equal(await at(), 8);
  await look(1000, 600); await key('Home'); await ev('(toEnd(), 1)'); await wait(500); await ev('(document.activeElement.blur(), 1)'); await key('ArrowLeft'); assert.equal(await ev('visible(document.activeElement.dataset.id) && nth(document.activeElement.dataset.id) > 0'), true, 'it begins with what is seen');
  // A page that was opened with the mouse has no frame afterwards: Space takes a photo there.
  const ring = () => ev('getComputedStyle(cards.get(focusKey)).outlineStyle'); await key('Home'); assert.notEqual(await ring(), 'none'); await click(pg(1)); await until('$("viewer").open'); await click('#vClose'); await until('!$("viewer").open'); assert.equal(await ring(), 'none');
  // Not in a panel, nor in a field, nor where they move something else.
  await click('#optsBtn'); await key('ArrowDown'); assert.equal(await at(), -1); await key('Escape'); await click('#title'); await key('ArrowLeft'); assert.equal(await active(), 'title'); await key('Escape');
});
test('what is selected follows its photo', scan(2), async () => {
  await ev('(shoot(), 1)'); await until('S.book.shots.at(-1).status === "queued"'); await key('a', mod); await until(`total === 6 && ${idle}`); assert.equal(await ev('sel.size'), 3);
  await key('r'); assert.equal(await text('#toastMsg'), 'Select only the one to retake.'); assert.equal(await ev('S.scanner.retake'), ''); await ev('(retake(S.book.shots.at(-1).page), 1)'); await until('S.scanner.retake'); const old = await ev('S.book.shots.at(-1).id'); await key(' '); await until(`S.book.shots.at(-1).id !== '${old}' && ${idle}`); assert.equal(await ev('sel.size'), 3);
});
test('leaving out, removing and moving can be undone, and what is undone is named and shown', read(9), async () => {
  const all = await ids(), hidden = () => ev('list.filter(x => x.p?.hidden).length'), down = () => ev('(scroller.scrollTop = scroller.scrollHeight, 1)').then(frames), first = () => ev(`visible('${all[1]}')`); await look(1000, 600);
  await click(tick(3)); await click(pg(5), 8); await click('#pHide'); await until('list.filter(x => x.p?.hidden).length === 4'); await settled(); assert.equal(await text('#toastMsg'), 'Left out of the export: 4 pages.'); await down(); assert.equal(await first(), false);
  assert.match(await ev('$("undoBtn").title'), /^Undo: Left out of the export: 4 pages$/); await click('#undoBtn'); await until('!list.some(x => x.p?.hidden)'); await settled(); assert.equal(await text('#toastMsg'), 'Undone: “Left out of the export: 4 pages”'); assert.equal(await text('#undo'), 'Redo'); assert.equal(await first(), true); assert.equal(await ev('[...document.querySelectorAll(".shot.here")].map(c => nth(c.dataset.id)).join()'), '1,2'); await picture('undone-shown');
  await down(); await click('#redoBtn'); await until('list.filter(x => x.p?.hidden).length === 4'); await settled(); assert.equal(await first(), true); await undo(); assert.equal(await hidden(), 0);
  // Long after the message is gone, one step after the other, and as fast as one presses.
  await click(tick(1)); await click('#pDel'); await order(all.slice(1)); await click(tick(1)); await click('#pHide'); await until('list.filter(x => x.p?.hidden).length === 2'); await settled(); await ev('hush(), 1'); await click('#undoBtn'); await click('#undoBtn'); await settled(); await order(all); assert.equal(await hidden(), 0);
  await click('#redoBtn'); await click('#redoBtn'); await settled(); await order(all.slice(1)); assert.equal(await hidden(), 2); await click('#undoBtn'); await click('#undoBtn'); await settled(); await order(all);
  // What is not there cannot be pressed, and says why.
  assert.deepEqual(await ev('[$("undoBtn").ariaDisabled, $("redoBtn").ariaDisabled]'), ['true', 'false']); await click('#undoBtn'); assert.equal(await text('#toastMsg'), 'There is nothing to undo.');
  // Names are short, however the pages lie.
  assert.deepEqual(await ev(`[[1], [1, 2], [1, 2, 5], [1, 3, 5, 6], [1, 3, 5, 7], [0, 3]].map(l => these(l.map(no => ({ no, s: no }))))`), ['page 1', 'pages 1–2', 'pages 1–2, 5', 'pages 1, 3, 5–6', '4 pages', '2 pages']);
});
test('undo and redo bring back the very order, however pages were moved in between', scan(3), async () => {
  const all = [await ids()], did = async what => { await what(); await settled(); all.push(await ids()); }, move = f => ev(`askOrder(${f})()`);
  await did(shoot); await did(() => move('[S.book.shots.at(-1).page], () => 0')); await did(shoot); await did(() => ev('askRemove([S.book.shots[1].page])()')); await did(() => move('[S.book.shots[0].page], rest => rest.length'));
  for (let k = 0; k < 2; k++) { for (let i = all.length - 2; i >= 0; i--) { await undo(); await order(all[i]); } for (let i = 1; i < all.length && !k; i++) { await redo(); await order(all[i]); } }
});
test('an undo takes back what the message says, whatever the scanner does meanwhile, and forgets nothing', scan(3), async () => {
  const [a, b, c] = await ids(); await ev(`askRemove(['${b}'])()`); await ev('api("scanner/shoot", { book: bookId })'); await until(`S.book.shots.length === 3 && ${idle}`); const last = (await ids()).at(-1);
  assert.match(await text('#toastMsg'), /^Removed: 2 pages/); await click('#undo'); await settled(); await order([a, b, c, last]); await undo(); await order([a, b, c]);
  // What somebody has done since is the latest, also when the message has not come round to saying so.
  await ev(`(inTurn(askRemove(['${b}'])), inTurn(askRemove(['${c}'])), 1)`); await settled(); await order([a]); await undo(); await order([a, c]); await undo(); await order([a, b, c]);
  // What cannot be taken back right now can be later.
  await ev(`askRemove(['${b}'])()`); await ev('(window.real = api, api = (p, x) => /undo$/.test(p) ? Promise.reject(Error("not now")) : real(p, x), 1)'); await undo(); assert.equal(await text('#toastMsg'), 'not now'); await ev('(api = real, 1)'); await undo(); await order([a, b, c]);
});
test('what is meant is settled at the click, whatever is looked at by then', read(3), async () => {
  const [a, b, c] = await ids(), here = await ev('bookId'), other = await newBook('Other'); await openBook(here); await ev('(() => { const real = api; api = async (p, x) => { if (/options$/.test(p)) await new Promise(f => setTimeout(f, 400)); return real(p, x); }; return 1; })()');
  await key('a', mod); await click('#pLook'); await click('#lColor [data-v=gray]'); await key('Escape'); await key('Escape'); await click(tick(5)); await key('Delete'); await click(tick(1)); await settled(); await order([a, b]); await key('Escape'); await undo(); await order([a, b, c]); await undo(); assert.equal(await ev('S.book.shots.some(s => s.override)'), false);
  await click('#optsBtn'); await click('[data-opt=swapLR]'); await key('Escape'); await ev(`(openBook('${other}'), 1)`); await until(`S.book?.id === '${other}'`); await settled(); await wait(100); assert.equal(await ev('S.book.options.swapLR'), false); await openBook(here); assert.equal(await ev('S.book.options.swapLR'), true);
});
test('a page is dragged to another place', read(9), async () => {
  const [a, b, ...more] = await ids(); await drag(pg(1), pg(4)); await order([b, a, ...more]); await undo(); await order([a, b, ...more]);
  // Between the photos, beside them and below the last one
  const r = await ev(`(() => { scroller.scrollTop = scroller.scrollHeight; const l = [...$('grid').querySelectorAll('.shot')], q = b => b.getBoundingClientRect(), a = l.at(-2), b = l.at(-1); carried = [l[0].dataset.id];
    const over = (x, y) => { document.elementFromPoint(x, y).dispatchEvent(new DragEvent('dragover', { clientX: x, clientY: y, bubbles: true, cancelable: true, dataTransfer: new DataTransfer() })); return spot && [spot[0] === a.dataset.id ? 'a' : spot[0] === b.dataset.id ? 'b' : '?', spot[1]]; };
    const same = Math.abs(q(a).top - q(b).top) < 4, out = [same ? over((q(a).right + q(b).left) / 2 - 2, q(a).bottom - 40) : ['a', 1], over(q(b).right + 6, q(b).bottom - 40), over(q(b).left + q(b).width * .75, Math.min(q(b).bottom + 8, innerHeight - 4)), over(q(b).left + 5, Math.min(q(b).bottom + 8, innerHeight - 4))]; drop(null); carried = null; return out; })()`);
  assert.deepEqual(r, [['a', 1], ['b', 1], ['b', 1], ['b', 1]]);
  // Beyond the edge of the pages it scrolls on.
  await look(1000, 600); await click(tick(3)); /* the bar is below the pages */ await ev('(scroller.scrollTop = 0, 1)'); await frames(); const over = (y, n) => ev(`(async () => { const c = cards.get(S.book.shots[0].page), o = { dataTransfer: new DataTransfer(), bubbles: true, cancelable: true, clientX: innerWidth - 200, clientY: ${y} }; c.dispatchEvent(new DragEvent('dragstart', o)); for (let i = 0; i < ${n}; i++) $('pages').dispatchEvent(new DragEvent('dragover', o)); c.dispatchEvent(new DragEvent('dragend', o)); return scroller.scrollTop; })()`);
  const far = await over('innerHeight - 1', 10); assert.ok(far > 100, String(far)); assert.ok(await over('scroller.getBoundingClientRect().top - 5', 3) < far);
  // Nothing but pages can be dragged from inside.
  const loose = () => ev(`all('*').filter(e => !e.closest('.shot')).filter(e => { const d = new DragEvent('dragstart', { bubbles: true, cancelable: true, dataTransfer: new DataTransfer() }); e.dispatchEvent(d); return !d.defaultPrevented; }).map(e => e.id || e.tagName)`); assert.deepEqual(await loose(), []); await key('Escape'); await view(1); assert.deepEqual(await loose(), []);
});
test('pages are moved behind a page by its number', read(9), async () => {
  const all = await ids(), [a, b, c, ...more] = all; await click(tick(1)); await click('#pMove'); assert.equal(await text('#moverName'), 'Move pages 1–2'); assert.equal(await ev('$("moveGo").disabled'), true); await type('1'); await key('Enter'); assert.match(await text('#moveNote'), /^Page 1 is one of those/); assert.equal(await ev('$("moveAfter").getAttribute("aria-invalid")'), 'true'); await until('$("say").textContent === $("moveNote").textContent && $("say").parentNode === $("mover")'); await picture('refused-move');
  await type('9999'); await key('Enter'); assert.equal(await text('#moveNote'), 'There is no page 9999.'); await type('5'); assert.match(await text('#moveNote'), /^Pages 5–6 are on one photo, so this goes after page 6/); await picture('move-after'); await click('#moveHere button'); await order([b, c, a, ...more]); assert.equal(await text('#toastMsg'), 'Moved. Now pages 5–6.'); assert.equal(await ev('sel.size'), 0);
  await undo(); await order(all); await click(tick(5)); await click('#pMove'); await click('#moveFirst'); await order([c, a, b, ...more]); await undo(); await order(all);
  // Of one that is moved to where it is, there is nothing to undo.
  await ev(`askOrder(['${a}'], () => 0)()`); assert.equal(await text('#toastMsg'), 'Already there: pages 1–2.'); assert.equal(await ev('S.steps.undo.length'), 0);
  // What was apart is not told of as if it were everything between, and the panel goes along with the book.
  await click(tick(1)); await click(tick(5)); await click('#pMove'); await type('18'); await key('Enter'); await until('/^Moved/.test($("toastMsg").textContent)'); await undo(); assert.equal(await text('#toastMsg'), 'Moved back. Now pages 1–2, 5–6.');
  await click(tick(3)); await click('#pMove'); await ev(`askRemove(['${a}'])()`); assert.equal(await text('#moverName'), 'Move pages 1–2');
});
test('what an undo took out is told of only once no redo brings it back', scan(2), async () => {
  const all = await ids(); await shoot(); await undo(); assert.equal(await shown('#goneRow'), false); await redo(); await undo(); await click(tick(1)); await click('#pHide'); await settled(); assert.equal(await text('#goneN'), 'Removed: 2 pages');
  await undo(); assert.equal(await text('#goneN'), 'Removed: 2 pages', 'the redo is of something else'); assert.equal(await shown('#goneRow'), true);
  await click('#goneBtn'); await click('#goneList button:not(.look)'); await settled(); assert.equal((await ids()).length, all.length + 1);
});
test('removed pages wait in a list, and are put back one by one or all at once', scan(4), async () => {
  const [a, b, c, d] = await ids(); await click(tick(3)); await key('Delete'); await order([a, c, d]); await shoot(); const last = (await ids()).at(-1); await ev('hush(), 1');
  await click('#goneBtn'); await until('$("goneList").querySelector("img").naturalWidth > 0'); assert.match(await text('#goneList'), /before pages 3–4/); await picture('removed'); await click('#goneList .look'); await until('/full$/.test($("goneList").querySelector("img").src) && $("goneList").querySelector("img").naturalWidth > 1500'); await picture('removed-large'); await click('#goneList .look');
  await click('#goneList button:not(.look)'); await order([a, b, c, d, last]); await until('!$("gone").open'); assert.equal(await shown('#goneRow'), false);
  for (const want of [[a, c, d, last], [a, c, d], [a, b, c, d]]) { await undo(); await order(want); }
  await ev(`askRemove(['${a}', '${c}'])()`); await ev(`askRemove(['${d}'])()`); await click('#goneBtn'); await picture('put-all-back'); await click('#goneAll'); await order([a, b, c, d, last]); await until('!$("gone").open'); await undo(); await order([b]); await undo(); await order([b, d]);
});
test('several pages get another look at once, and it is one step', read(4), async () => {
  await click(tick(2)); await click(pg(3), 8); await click('#pLook'); await picture('looks'); const [bar, panel] = [await box('#picked'), await box('#looks')]; assert.ok(panel.bottom <= bar.bottom && panel.top > 0); assert.equal(await ev('$("lOwn").disabled'), true);
  await click('#lColor [data-v=gray]'); await settled(); assert.equal(await ev('list.map(x => x.p.mode || x.s.mode).slice(0, 5).join()'), 'gray,gray,gray,gray,color'); assert.equal(await ev('$("lColor").querySelector("[aria-pressed=true]").dataset.v'), 'gray'); await click('#lRot'); await settled(); assert.equal(await ev('list.slice(0, 5).map(x => x.p.w > x.p.h).join()'), 'true,true,true,true,false');
  await click('#lOwn'); await settled(); assert.equal(await ev('S.book.shots.some(s => s.override)'), false); await undo(); assert.equal(await ev('list[0].p.w > list[0].p.h'), true); await undo(); assert.equal(await ev('list[0].p.w < list[0].p.h && (list[0].p.mode || list[0].s.mode)'), 'gray'); await undo(); assert.equal(await ev('S.book.shots.some(s => s.override)'), false);
});
test('the other button shows what can be done', scan(4), async () => {
  const [a, b, c, d] = await ids(); await right(pg(2)); assert.deepEqual((await items()).filter(m => !/fine/.test(m)), ['Open', 'Select', 'Retake', 'Insert pages before', 'Leave out of export', 'Move…', 'Remove both pages']); await picture('menu'); await click(item('Leave out of export')); await settled(); assert.deepEqual(await ev('[list[0].p.hidden, list[1].p.hidden]'), [false, true]); await right(`(document.querySelector('.pg.out'))`); await click(item('Include in export')); await settled(); assert.equal(await total(), 8);
  // Esc closes only the menu, and so does a click beside it, which does nothing else.
  await right(pg(1)); await key('Escape'); assert.deepEqual(await ev('[$("menu").hidden, sel.size]'), [true, 0]); await right(pg(1)); await click(pg(7)); await wait(60); assert.deepEqual(await ev('[$("menu").hidden, $("viewer").open]'), [true, false]); await right(pg(1)); await click(tick(7)); await wait(60); assert.deepEqual(await ev('[$("menu").hidden, sel.size]'), [true, 0]);
  // On what is selected it is about all of that; on another photo about that one alone.
  await click(tick(1)); await click(tick(3)); await right(pg(3)); assert.deepEqual((await items()).filter(m => !/fine/.test(m)), ['Export', 'Leave out', 'Move…', 'Remove']); await click(item('Remove')); await order([c, d]); await undo(); await order([a, b, c, d]);
  await click(tick(1)); await right(pg(5)); await click(item('Move…')); await until('$("mover").open'); await type('1'); await key('Enter'); await order([a, c, b, d]); assert.equal(await ev('sel.size'), 1, 'what is selected stays so'); await undo(); await key('Escape');
  // With the keys, and in the viewer, where a click beside it leaves the page open
  await toTile(1); await ev(`(cards.get(focusKey).dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true })), 1)`); const at = () => ev('document.activeElement.textContent'); assert.equal(await at(), 'Open'); await key('ArrowUp'); assert.equal(await at(), 'Remove both pages'); await key('ArrowDown'); await key('Enter'); await until('$("viewer").open');
  await right('#vMove figure'); assert.deepEqual((await items()).filter(m => !/fine/.test(m)), ['Retake', 'Insert pages before', 'Leave out of export', 'Move…', 'Remove both pages']); const w = await box('#vWrap'); await click([w.left + 20, w.top + 80]); await wait(60); assert.deepEqual(await ev('[$("menu").hidden, $("viewer").open]'), [true, true]); await click('#vMore'); assert.deepEqual((await items()).filter(m => !/fine/.test(m)), ['Insert pages before', 'Leave page 1 out of the export', 'Leave page 2 out of the export', 'Move…'], 'what has a button there is not said twice'); await picture('viewer-menu'); await key('Escape'); await leave();
  await right('#lastPages img'); assert.ok((await items()).includes('Open')); await key('Escape'); const low = await box('#scroll'); await right([low.left + low.width / 2, low.bottom - 8]); assert.deepEqual(await items(), ['Select all', 'Import photos']); await key('Escape');
  assert.deepEqual(await ev('["view", "title", "lastName"].map(i => $(i).dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true })))'), [false, true, false]); // the browser's own menu is for text only
});
test('the menu means the photo that is there, and one page of it', scan(4), async () => {
  const [, id] = await ids(), n = 4; await wrong({ [id + '/0']: { blurred: true }, [id + '/1']: { glare: true } }); await right(pg(4)); await click(item('Page is fine')); await settled(); assert.deepEqual(await ev('toCheck.map(x => x.no)'), [3]); assert.equal(await text('#toastMsg'), 'No longer marked: page 4.');
  await right(pg(4)); assert.equal(await ev('[...$("menu").children].some(b => /fine/.test(b.textContent))'), false, 'it would be the page beside it that is fine'); await key('Escape');
  // The photo is taken again while the menu is open.
  for (const [what, came] of [['Select', 'sel.size === 1'], ['Retake', 'S.scanner.retake'], ['Move…', '$("mover").open'], ['Remove both pages', 'S.book.shots.length === 3']]) {
    await right(pg(3)); const was = await ev(`shot('${id}').id`); await ev(`api('scanner/shoot', { book: bookId, replace: '${id}' })`); await until(`shot('${id}').id !== '${was}' && ${idle}`); await click(item(what)); await until(came); if (what === 'Retake') assert.match(await text('#armedMsg'), /pages 3–4/); if (what === 'Move…') assert.match(await text('#moverName'), /pages 3–4/);
    if (/^Remove/.test(what)) await undo(); else { await key('Escape'); await until('!S.scanner.retake'); }
  }
  // The second half of a double click does nothing to what lies behind.
  await right(pg(3)); await double(item('Remove both pages')); await until(`S.book.shots.length === ${n - 1}`); await wait(100); assert.deepEqual(await ev('[$("viewer").open, sel.size]'), [false, 0]);
});
test('small pages use small pictures, large ones sharp ones', read(4), async () => {
  const seen = `[...document.querySelectorAll('.pg img')].filter(i => i.complete && i.naturalWidth).map(i => [i.src.split('/').pop(), i.naturalWidth / i.clientWidth / devicePixelRatio])`, size = n => ev(`(resize(${n}), 1)`), all = kind => until(`(() => { const p = ${seen}; return p.length > 1 && p.every(([k]) => k === '${kind}') && p; })()`);
  await size(60); for (const [, sharp] of await all('tile')) assert.ok(sharp > .9, 'blurred: ' + sharp); await size(400); await all('thumb');
});
