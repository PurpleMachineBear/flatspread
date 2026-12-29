// Capturing: what the live picture shows and says, and where a photo goes
import { active, assert, auto, box, byHand, click, drag, ev, forgive, frames, heard, ids, idle, item, key, keysOf, leave, listen, look, newBook, openBook, order, pg, picture, press2, read, redo, reload, right, scan, settled, shoot, shown, still, stub, test, text, tick, toTile, total, twice, undo, until, view, wait, wrong } from './help.mjs';

test('an empty library explains the first steps', read(0), async () => {
  assert.match(await text('#empty h2'), /first book/); assert.equal(await ev('document.querySelectorAll("#empty li").length'), 3); assert.equal(await shown('#scan'), false);
  assert.deepEqual(await ev('[...document.querySelectorAll("#empty button")].map(b => b.textContent)'), ['Connect scanner', 'Import photos']); await picture('empty');
});
test('the scanner is connected, and the first capture starts a book by itself', read(0), async () => {
  await click('#empty button'); await until('frames'); assert.deepEqual([await shown('#preview'), await shown('#connect')], [true, false]); await until('/Press Space/.test($("shot").textContent)'); await picture('ready');
  await click('#lit'); await until('S.scanner.light === 1'); await click('#dim'); await until('S.scanner.light === 0');
  await shoot(); assert.equal(await text('#count'), '2 pages'); assert.equal(await text('#lastName'), 'Last capture: pages 1–2');
  await key(' '); await until('/^✓ 3–4/.test($("shot").textContent) && !$("shot").hidden'); await picture('captured');
});
test('new pages scroll into view, and whoever reads earlier ones is left alone', scan(9), async () => {
  const atEnd = 'scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 2'; await shoot(); await until('scroller.scrollHeight > scroller.clientHeight + 200'); await until(atEnd); await picture('scanning');
  // Pages that are lower for a moment do not end the following.
  const [before, during] = await ev('(() => { const g = $("grid"), y = scroller.scrollTop; g.style.display = "none"; const low = scroller.scrollTop; g.style.display = ""; render(S); return [y, low]; })()');
  assert.ok(during < before, 'the pages were not lower'); await frames(); assert.equal(await ev('follow'), true); await until(atEnd);
  await ev('(scroller.scrollTop = 0, 1)'); await until('!follow'); await shoot(); assert.equal(await ev('scroller.scrollTop'), 0); assert.match(await text('#pill'), /2 new pages/); await picture('pill');
  await click('#pill'); await until(atEnd); assert.equal(await shown('#pill'), false);
});
test('automatic capture takes a page that was turned, and waits while pages are looked at', scan(2), async () => {
  // Space works the control that the keys have reached, not the shutter.
  await ev('($("shoot").focus(), 1)'); await key('Tab'); assert.equal(await active(), 'auto'); await key(' '); await until('S.scanner.auto'); await until('total > 4', 60000); await picture('auto');
  await view(1); assert.match(await text('#vHold'), /is paused/); await settled(120000); const n = await total(); await wait(900); assert.equal(await total(), n); await leave(); await until(`total > ${n}`, 60000);
  await click('label.switch'); await until('!S.scanner.auto'); await settled(120000); const m = await total(); await wait(900); assert.equal(await total(), m);
});
test('a forgotten page is put in where it belongs, and the next one goes to the end', scan(4), async () => {
  const [a, b, c, d] = await ids(); await view(5); assert.equal(await shown('#vIns'), false); await click('#vMore'); await click(item('Insert pages before')); await until('S.scanner.before && !$("viewer").open');
  assert.match(await text('#armedMsg'), /goes before pages 5–6/); assert.equal(await ev('$("armedPics").children.length'), 2); assert.match(await text('#disarm'), /^Cancel/); await picture('insert'); await key('Escape'); await until('!S.scanner.before && $("armed").hidden');
  await right(pg(5)); await click(item('Insert pages before')); await until('S.scanner.before'); await shoot(); assert.equal(await text('#toastMsg'), 'Inserted: pages 5–6. The next photo goes to the end of the book.'); assert.equal(await shown('#armed'), false); await picture('inserted');
  assert.equal(await text('#undo'), 'Insert another'); await click('#undo'); await until('S.scanner.before'); assert.match(await text('#armedMsg'), /before pages 7–8/); await shoot(); assert.ok(await ev('visible(S.book.shots[3].page)'), 'the place that was mended is out of sight'); await shoot();
  const now = await ids(); assert.deepEqual([now[0], now[1], now[4], now[5]], [a, b, c, d]); assert.equal(now.length, 7);
  for (const want of [now.slice(0, 6), now.toSpliced(3, 1).slice(0, 5), [a, b, c, d]]) { await undo(); await order(want); } assert.equal(await text('#toastMsg'), 'Undone: “Captured: pages 5–6”');
  // Without the page that was named, the place is before the one after it.
  await right(pg(5)); await click(item('Insert pages before')); await until('S.scanner.before'); await ev(`askRemove(['${c}'])()`); assert.match(await text('#armedMsg'), /goes before pages 5–6/); await shoot(); const last = await ids(); assert.deepEqual([last[0], last[1], last[3]], [a, b, d]);
});
test('a page is taken again and keeps its place', scan(3), async () => {
  const [a, b, c] = await ids(); await view(3); await click('#vRe'); await until('S.scanner.retake'); assert.match(await text('#armedMsg'), /^Retaking pages 3–4/); await picture('retake'); await key('Escape'); await until('!S.scanner.retake'); assert.equal(await shown('#armed'), false);
  await view(3); await key('r'); await until('S.scanner.retake'); const was = await ev('S.book.shots[1].id'); await key(' '); await until(`!S.scanner.retake && S.book.shots[1].id !== '${was}' && ${idle}`); await order([a, b, c]);
  assert.equal(await text('#lastName'), 'Last capture: pages 3–4'); assert.equal(await shown('#armed'), false); await undo(); await until(`S.book.shots[1].id === '${was}'`); await settled(); assert.equal(await text('#toastMsg'), 'Undone: “Retaken: pages 3–4”');
  // The viewer goes along when its photo is taken again.
  await view(3); await ev(`api('scanner/shoot', { book: bookId, replace: '${b}' })`); await until(`S.book.shots[1].id !== '${was}' && ${idle}`); assert.match(await text('#vPos'), /^Pages 3–4/); await undo(); await until(`S.book.shots[1].id === '${was}'`); assert.match(await text('#vPos'), /^Pages 3–4/);
});
test('a retake that is cancelled leaves the list where it was, and what is selected', scan(9), async () => {
  const [a, b] = await ids(), last = async () => (await ids()).at(-1), at = () => ev('scroller.scrollTop'), top = () => ev('(scroller.scrollTop = 0, 1)').then(frames); await look(1000, 600); await ev('(toEnd(), 1)'); await frames();
  // Begun at the end of the book, it goes back there, whether it is done or not.
  await ev(`(retake('${a}'), 1)`); await until('S.scanner.retake'); await top(); await key('Escape'); await until('!S.scanner.retake'); await until(`visible('${await last()}')`);
  await ev(`(retake('${a}'), 1)`); await until('S.scanner.retake'); const was = await ev('S.book.shots[0].id'); await key(' '); await until(`!S.scanner.retake && S.book.shots[0].id !== '${was}' && ${idle}`);
  await top(); await click(tick(3)); await key('r'); await until('S.scanner.retake'); await wait(700); const y = await still(at); await key('Escape'); await until('!S.scanner.retake'); await wait(500); assert.equal(await at(), y, 'one had gone elsewhere'); assert.deepEqual(await ev('[...sel]'), [b]); await key('Escape'); assert.equal(await ev('sel.size'), 0);
  await shoot(); await until(`visible('${await last()}')`);
});
test('after a retake automatic capture waits until the book is back in place', scan(3), async () => {
  const held = 'S.scanner.held && !S.scanner.auto && !$("armed").hidden', [a] = await ids();
  await auto(); await ev(`(retake('${a}'), 1)`); await until('S.scanner.retake && !S.scanner.auto'); assert.equal(await ev('$("auto").disabled'), true); await reload('list.length'); await until('frames && !$("armed").hidden'); assert.match(await text('#armedMsg'), /^Retaking pages 1–2/);
  await key(' '); await until(`!S.scanner.retake && ${idle} && ${held}`); assert.match(await text('#armedMsg'), /^Go back to where you stopped/); assert.equal(await text('#disarm'), 'Switch on'); await picture('go-back'); await reload('list.length'); await until(`frames && ${held}`);
  await click('#disarm'); await until('S.scanner.auto && $("armed").hidden');
  // A photo that lands at the end of the book shows that it is there again.
  await ev(`(retake('${a}'), 1)`); await until('S.scanner.retake'); await key(' '); await until(`!S.scanner.retake && ${idle} && ${held}`); const n = (await ids()).length; await key(' '); await until(`S.scanner.auto && S.book.shots.length > ${n}`);
  // The last capture taken again leaves the book where it is, and a cancelled one changes nothing.
  await click('#lastRe'); /* which waits for a photo that automatic capture takes just now */ await until('S.scanner.retake && !S.scanner.auto'); const again = await ev('S.scanner.retake'), goes = `S.scanner[S.book.shots.at(-1).page === '${again}' ? 'auto' : 'held']`; /* or it took one more meanwhile */ await key(' '); await until(`!S.scanner.retake && ${goes}`); if (await ev('S.scanner.held')) await click('#disarm'); await until('S.scanner.auto');
  await ev(`(retake('${a}'), 1)`); await until('S.scanner.retake'); await key('Escape'); await until('!S.scanner.retake && S.scanner.auto'); await byHand(); assert.equal(await ev('S.scanner.held'), false);
});
test('nothing asked for is lost while a photo is on its way', scan(2), async () => {
  const [a, b] = await ids(); await ev('(shoot(), $("lastRe").click(), 1)'); await until('S.scanner.retake'); assert.ok(await ev(`S.book.shots.length === 3 && shot(S.scanner.retake) === S.book.shots.at(-1)`), 'the one on its way is meant');
  await ev('askRemove([S.book.shots.at(-1).page])()'); await until('!S.scanner.retake && $("armed").hidden'); await order([a, b]); // pages that are gone cannot be taken again
  await view(1); await key('r'); await until('S.scanner.retake'); await key(' '); await key('Escape'); await until(`S.book.shots[0].id !== '${a}' && ${idle}`); assert.equal((await ids()).length, 2); assert.equal(await ev('S.scanner.retake'), ''); // Esc right after Space
});
test('the last capture keeps its place while the next one is worked on', scan(2), async () => {
  await ev('window.tops = new Set, window.holes = 0, window.watch = setInterval(() => { tops.add($("tools").getBoundingClientRect().top); if ($("last").hidden || !$("lastPages").children.length) holes++; }, 5)'); for (let i = 0; i < 3; i++) await shoot(); await ev('clearInterval(watch)'); assert.deepEqual(await ev('[tops.size, holes]'), [1, 0]);
});
test('a number is not said before it is certain', scan(2), async () => {
  await stub(`if (p.startsWith('state') && r.book) r.book.shots[0].status = 'queued'`); await ev('(window.larges = [], new MutationObserver(() => larges.push($("shot").textContent)).observe($("shot"), { childList: true }), 1)');
  await key(' '); await until('S.book.shots.length === 3 && S.book.shots.at(-1).status === "done"'); await until('larges.some(m => /^[✓⚠]/.test(m))'); await wait(200); const l = await ev('larges'); assert.ok(l.every(m => !/\d/.test(m)), l.join('|'));
});
test('every jump of the page numbers is said while one captures, also one that shows only later', scan(0), async () => {
  // As it is with a real book: a number proves to be wrong when one or two more have been read.
  await stub(`if (p.startsWith('state') && r.book) { const s = r.book.shots; r.printed = {}; r.reading = +(s.at(-1)?.status === 'queued'); r.gaps = s.flatMap((q, i) => i && s.length > i + 1 + i % 2 && s[i + 1 + i % 2].status !== 'queued' ? [{ page: q.id + '/0', from: 9, to: 8 }] : []); }`);
  await listen(); for (let i = 1; i <= 7; i++) { await key(' '); await until(`S.book?.shots.length === ${i} && ${idle} && !S.reading`); await wait(300); }
  const jumps = await ev('list.filter(x => x.gap).map(x => x.no)'), said = (await heard()).match(/Page \d+: printed numbers go back from 9 to 8/g) || []; assert.deepEqual(jumps, [3, 5, 7, 9]); assert.deepEqual(said.map(m => +m.match(/\d+/)[0]), jumps);
});
const over = async () => (await ev('$("shot").hidden ? "" : $("shot").textContent')).split('\n').filter(Boolean), says = id => ev(`'⚠ ' + complaint('${id}').replace(/(\\p{L}) (?=\\d)/gu, '$1\\u00a0')`);
test('no warning hides another, and none outlasts what it is about', scan(4), async () => {
  const [, first, old, late] = await ids(); await wrong(Object.fromEntries([first, old, late].map(id => [id + '/0', { blurred: true }])));
  // Said in either order, the newest photo comes first, and what is said of the next one hides neither.
  await ev(`([${JSON.stringify(first)}, '${old}', '${late}'].forEach((id, i) => turnOf.set(id, i + 1)), 1)`);
  for (const both of [[old, late], [late, old]]) {
    await ev(`(warned = [], lasting(), ${JSON.stringify(both)}.forEach(id => warn(id)), 1)`); assert.deepEqual(await over(), [await says(late), await says(old)]);
    await ev('(overlay("✓ 9–10", "", 300), 1)'); assert.equal((await over()).length, 3); await until('!/✓/.test($("shot").textContent)'); assert.equal((await over()).length, 2);
  }
  // Of more than two only the newest is told, and how many there are besides. They leave most of the picture free.
  await ev(`(warn('${first}'), 1)`); assert.deepEqual(await over(), [await says(late), '3 pages to check in all']); await picture('warnings');
  for (const left of ['300px', '45%', '']) { await ev(`(document.body.style.setProperty('--left', '${left}'), lasting(), 1)`); await frames(); assert.ok(await ev('$("shot").offsetHeight < .3 * $("view").offsetHeight'), left); if (left === '300px') await picture('warnings-narrow'); }
  // What stands there leads to the page.
  await ev(`(warned = [], warn('${old}'), 1)`); await click('#shot .woe'); await until('$("viewer").open'); assert.equal(await ev('cur'), old); await leave();
  // Taken out, fine or left out it is no longer warned of, and moved it is another page.
  await ev(`(warned = [], [${JSON.stringify(old)}, '${late}'].forEach(id => warn(id)), 1)`); await ev(`askRemove(['${late}'])()`); assert.deepEqual(await over(), [await says(old)]); await undo();
  await ev(`(warned = [], warn('${late}'), 1)`); const was = await over(); await ev(`askOrder(['${late}'], () => 0)()`); const now = await over(); assert.notDeepEqual(now, was); assert.deepEqual(now, [await says(late)]); await undo();
  for (const how of ['askFine(xs)', 'askHide(xs, true)']) { await ev(`(warned = [], warn('${late}'), 1)`); assert.equal((await over()).length, 1); await ev(`(xs => ${how}())(list.filter(x => x.key === '${late}/0'))`); assert.deepEqual(await over(), [], how); await undo(); }
  // What somebody changes by hand is no news of the scanner.
  await ev(`(recent = ['${late}'], looked = false, 1)`); await ev(`askOrder(['${old}'], () => 0)()`); assert.deepEqual(await ev('[recent.length, looked]'), [0, true]);
});
test('a bad photo is told where the live picture is not in sight, and can be taken again from there', scan(3), async () => {
  const id = (await ids()).at(-1); await wrong({ [id + '/0']: { covered: true } });
  await click('#project'); await until('!stage.hidden && $("sImg").naturalWidth'); await ev(`(newest = '${id}', announce(shot('${id}'), {}), 1)`); assert.equal(await text('#toastMsg'), '⚠ Page 5: fingers may hide something'); assert.equal(await text('#undo'), 'Retake'); await click('#undo'); await until(`S.book.shots.at(-1).id !== '${id}' && ${idle}`); assert.equal((await ids()).length, 3); await wait(300);
  await ev('(toast("Something"), 1)'); await key('Escape'); await until('stage.hidden'); assert.equal(await shown('#toast'), false); await undo(); await until(`S.book.shots.at(-1).id === '${id}'`);
  await look(800, 900); await ev('(document.scrollingElement.scrollTop = 9999, 1)'); await until('unseen()'); await ev(`(announce(shot('${id}'), {}), 1)`); assert.match(await text('#toastMsg'), /^⚠ Page 5: fingers/); await picture('narrow-warning'); await click('#undo'); await until(`S.scanner.retake === '${id}'`); await key('Escape'); await until('!S.scanner.retake');
  await ev('(document.scrollingElement.scrollTop = 0, hush(), 1)'); await until('!unseen()'); await ev(`(announce(shot('${id}'), {}), 1)`); assert.equal(await shown('#toast'), false);
});
test('what is wrong with a photo stays in the message when others come', scan(3), async () => {
  const [, a, b] = await ids(), said = () => ev('$("toastMsg").textContent.split("\\n")'), on = async () => [await shown('#toast'), await shown('#undo') && await text('#undo')]; await wrong({ [a + '/0']: { covered: true }, [b + '/1']: { gap: [4, 9] } });
  for (const projected of [true, false]) {
    if (projected) { await click('#project'); await until('!stage.hidden'); } else { await look(700, 700); await ev('(scrollTo(0, 9e9), 1)'); await until('unseen()'); }
    const first = await ev(`(() => { hush(); alarms = []; newest = '${a}'; announce(shot('${a}'), {}); return complaint('${a}'); })()`); assert.deepEqual([await said(), await on()], [['⚠ ' + first], [true, 'Retake']]);
    // The next one has a number that does not follow: both are said, and the first stays.
    await ev(`(newest = '${b}', recent = ['${b}'], looked = false, skipped(), 1)`); assert.deepEqual(await said(), ['⚠ ' + first, '⚠ ' + await ev(`complaint('${b}')`)]); assert.deepEqual(await on(), [true, projected ? false : 'Retake']); await picture(projected ? 'both-projected' : 'both-narrow');
    // One taken again that is no better says so, and not only that it was taken again.
    await ev(`(hush(), newest = '${a}', announce(shot('${a}'), { was: 'x' }), 1)`); assert.deepEqual([await said(), await on()], [['⚠ ' + first], [true, 'Retake']]);
    await ev('hush(), 1'); if (projected) { await key('Escape'); await until('stage.hidden'); }
  }
});
test('where no scanner is found it says so, and the pane can be closed', read(1), async () => {
  await stub(`if (p.startsWith('state')) r.scanner = { ...r.scanner, status: 'off', error: 'scanner not found or held by another program' }`); assert.equal(await shown('#scan'), false); await click('#connect'); await until('!$("scan").hidden'); assert.match(await text('#viewText'), /^No scanner found/); assert.equal(await text('#viewGo'), 'Connect again'); await picture('no-scanner');
  await click('#viewShut'); await until('$("scan").hidden'); assert.equal(await shown('#connect'), true);
});
test('without the scanner the pages take the whole width, and taking one again connects it', scan(2), async () => {
  await click('#gear'); await click('#unplug'); await until('S.scanner.status === "off"'); assert.deepEqual([await shown('#scan'), await shown('#connect'), await ev('$("export").classList.contains("primary")')], [false, true, true]); await picture('library');
  const [a] = await ids(); await toTile(1); await key('r'); await until(`S.scanner.status === "on" && S.scanner.retake === '${a}'`); await until('frames && document.activeElement.id === "shoot"'); await key('r'); assert.equal(await ev('S.scanner.retake'), a); await key('Escape'); await until('!S.scanner.retake'); assert.equal((await ids()).length, 2);
});
test('a second press does nothing to what comes next', scan(3), async () => {
  const [a, b, c] = await ids();
  for (const [ask, n] of [['retake', 3], ['insert', 4]]) { await ev(`(${ask}('${b}'), 1)`); await until('S.scanner.retake || S.scanner.before'); const was = await ev('S.book.shots[1].id'); await press2(' ', 250); await until(`!S.scanner.retake && !S.scanner.before && S.book.shots[1].id !== '${was}'`); await wait(500); await until(idle); assert.deepEqual([(await ids()).length, (await ids()).at(-1)], [n, c]); await undo(); await order([a, b, c]); }
  for (const k of ['Delete', 'Backspace']) { await view(3); await press2(k, 200); await until('S.book.shots.length === 2'); await wait(200); assert.equal((await ids()).length, 2); await undo(); await order([a, b, c]); await leave(); }
  await view(1); await key('Delete', 0, 12); await until('S.book.shots.length === 2'); await wait(200); assert.equal((await ids()).length, 2, 'held down it removes one photo, not the book');
});
test('what belongs to one book does not show in another', scan(2), async () => {
  const one = await ev('bookId'), other = await newBook('Other'); await openBook(one);
  // The photo comes when another book is open already.
  await ev(`(shoot(), openBook('${other}'))`); await until(`S.books.find(b => b.id === '${one}').pages === 6 && !S.scanner.taking && S.book.id === '${other}'`); await wait(200); assert.deepEqual(await ev('[$("shot").hidden, S.book.shots.length, $("target").hidden]'), [true, 0, true]);
  await openBook(one); assert.equal((await ids()).length, 3); assert.equal(await text('#lastName'), 'Last capture: pages 5–6');
  // Another window may have the scanner work for another book: that is said.
  await stub(`if (p.startsWith('state')) r.scanner.book = '${other}'`); assert.equal(await text('#targetMsg'), 'New pages go to “Other”.');
});
test('where new pages go is asked once, when an older book is open', scan(2), async () => {
  const one = await ev('bookId'); assert.match(await text('#targetMsg'), /has 4 pages already/); await picture('older-book'); await click('#freshBook'); await until(`bookId !== '${one}' && !S.book.shots.length`); assert.equal(await shown('#target'), false);
  await openBook(one); await shoot(); assert.equal(await shown('#target'), false);
});
test('an app that has ended is not mistaken for one that works', read(1), async w => { for (const k of w.kids) { k.removeAllListeners('exit'); k.kill(); } await until('!$("dead").hidden'); await picture('dead'); forgive(/./); });
