// Drives the whole interface in a real browser against the app with a simulated scanner:
//   node tests/ui.mjs target/release/flatspread demo [folder for pictures]
// Needs Node 22 and Chrome or Chromium, nothing else. CHROME names the browser if it is not found.
import { mkdirSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import assert from 'node:assert/strict';
import { begin, clear, click, end, errors, ev, idle, key, kids, lib, look, mod, mouse, place, send, shown, text, until, wait } from './browser.mjs';

const [app, demo, pictures] = process.argv.slice(2).map(p => resolve(p)); let failed = 0;
let shots = 0;
const picture = async name => { if (!pictures) return; mkdirSync(pictures, { recursive: true }); const r = await send('Page.captureScreenshot', { format: 'png' }); writeFileSync(join(pictures, `${String(++shots).padStart(2, '0')}-${name}.png`), Buffer.from(r.data, 'base64')); };
async function test(name, f) { // each builds on the one before
  const t = Date.now();
  try { await f(); console.log(`ok   ${name} (${Date.now() - t} ms)`); } catch (e) { failed++; console.log(`FAIL ${name}\n     ${e.message}`); await picture('fail').catch(() => {}); await ev('(all("dialog[open]").forEach(d => d.close()), stage.hidden || leave(), all(".pop").forEach(p => p.hidden = true), document.activeElement.blur(), keyed = false, clear(), target(false))').catch(() => {}); } // the next one starts afresh
}
const total = () => ev('total');
const shoot = async () => { const k = await ev('S.book ? S.book.shots.length : 0'); await key(' '); await until(`S.book?.shots.length === ${k + 1} && ${idle}`); };
const pg = no => `(list => $('grid').querySelector('[data-key="' + list.find(x => x.no === ${no}).key + '"]'))(list)`;
const undo = async () => { if (await shown('#undo')) await click('#undo'); else await key('z', mod); // on a slow machine the message may be gone by now
  await until(idle); await wait(250); };

try {
  await begin(app, demo);

  await test('an empty library explains the first steps', async () => {
    assert.match(await text('#empty h2'), /first book/); assert.equal(await ev('document.querySelectorAll("#empty li").length'), 3); assert.equal(await shown('#scan'), false); await picture('empty');
  });
  await test('connecting shows the live picture', async () => { await click('#empty button'); await until('frames'); assert.equal(await shown('#preview'), true); await click('#lit'); await until('S.scanner.light === 1'); await click('#dim'); await until('S.scanner.light === 0'); assert.equal(await shown('#connect'), false); assert.match(await text('#shot'), /Press Space/); await picture('ready'); });
  await test('the first capture starts a book by itself', async () => { await shoot(); assert.equal(await total(), 2); assert.equal(await text('#total'), '2 pages'); assert.match(await text('#lastName'), /pages 1–2/); });
  await test('the number of the new pages appears large', async () => { await key(' '); await until('$("shot").textContent === "✓ 3–4" && !$("shot").hidden'); await picture('captured'); await until(idle); });
  await test('new pages scroll into view by themselves', async () => { for (let i = 0; i < 7; i++) await shoot(); assert.equal(await total(), 18); await until('scroller.scrollHeight > scroller.clientHeight + 200'); await until('scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 2'); await picture('scanning'); });
  await test('pages that are lower for a moment do not end the following', async () => {
    const [before, during] = await ev('(() => { const g = $("grid"), y = scroller.scrollTop; g.style.display = "none"; const low = scroller.scrollTop; g.style.display = ""; render(S); return [y, low]; })()');
    assert.ok(during < before, 'the pages were not lower');
    await wait(150); assert.equal(await ev('follow'), true); await until('scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 2');
  });
  await test('somebody reading earlier pages is left alone', async () => {
    await ev('scroller.scrollTop = 0'); await wait(100); await shoot(); assert.equal(await ev('scroller.scrollTop'), 0); assert.match(await text('#pill'), /2 new pages/); await picture('pill');
    await click('#pill'); await until('scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 2'); assert.equal(await shown('#pill'), false);
  });
  await test('Space works a control reached by keyboard, not the shutter', async () => {
    const k = await total(); await ev('$("shoot").focus()'); await key('Tab'); assert.equal(await ev('document.activeElement.id'), 'auto'); await key(' '); await until('S.scanner.auto'); await until(`total > ${k}`, 60000); await picture('auto');
    await key(' '); await until('!S.scanner.auto'); await wait(500); await until(idle); const m = await total(); await wait(700); assert.equal(await total(), m); await ev('document.activeElement.blur()');
  });

  await test('pages are selected singly, as a range and all at once', async () => {
    await click(pg(2) + '.querySelector(".tick")'); await click(pg(5), 8); assert.equal(await text('#pickedN'), '4 selected'); await click(pg(5)); assert.equal(await text('#pickedN'), '3 selected'); await picture('selected');
    await key('a', mod); assert.equal(await ev('sel.size === total'), true); await key('Escape'); assert.equal(await shown('#picked'), false);
  });
  await test('several pages are selected and removed by plain clicks', async () => {
    const all = await total(); await ev('scroller.scrollTop = 0'); await click('#pick'); assert.equal(await text('#pickedN'), 'Click the pages you want'); assert.equal(await ev('[$("pDel"), $("pMove"), $("pExport"), $("pHide")].every(b => b.disabled)'), true); await picture('picking');
    for (const n of [1, 2, 4]) await click(pg(n)); assert.equal(await text('#pickedN'), '3 selected'); assert.equal(await ev('$("viewer").open'), false);
    await click('#pDel'); await until(`total === ${all - 4}`); assert.equal(await shown('#picked'), false); await undo(); await until(`total === ${all}`);
    await click('#pick'); await click('#pAll'); assert.equal(await ev('sel.size === list.length'), true); await click(pg(1)); assert.equal(await ev('sel.size === list.length - 1'), true); await click('#pick'); assert.equal(await shown('#picked'), false);
    await click('#pick'); await key('Escape'); assert.equal(await shown('#picked'), false); await click(pg(1)); await until('$("viewer").open'); await key('Escape'); await until('!$("viewer").open');
  });
  await test('only the selected pages are exported', async () => {
    await until(idle, 120000); // pages still in progress are not exported
    await click(pg(2) + '.querySelector(".tick")'); await click(pg(4), 8); await click('#pExport'); assert.equal(await ev('$("exportForm").which.value'), 'picked'); await picture('export'); await click('#exGo'); await until('!$("exDone").hidden', 60000);
    assert.match(await text('#exFacts'), /^3 pages/); assert.match(await text('#exFile'), /p2-4\.pdf$/); await picture('exported'); await click('#exporter .shut'); assert.equal(readdirSync(join(lib, 'exports')).filter(f => f.endsWith('.pdf')).length, 1);
  });
  await test('the export button takes the whole book when nothing is selected', async () => { await key('Escape'); await click('#export'); assert.equal(await ev('$("exportForm").which.value'), 'all'); await click('input[value=small]'); await click('#exGo'); await until('!$("exDone").hidden', 90000); assert.equal(await ev('parseInt($("exFacts").textContent) === total'), true); await key('Escape'); });
  await test('leaving out, removing and moving can be undone', async () => {
    const all = await total(), ids = await ev('S.book.shots.map(s => s.id).join()');
    await click(pg(2) + '.querySelector(".tick")'); await click('#pHide'); await until(`total === ${all - 1}`); await undo(); await until(`total === ${all}`);
    await click(pg(1) + '.querySelector(".tick")'); assert.match(await text('#pNote'), /other page of the same photo/); assert.deepEqual(await ev('[$("pDel").textContent, $("pMove").textContent, tileOf(list[1].key).className]'), ['Remove 2 pages', 'Move 2 pages…', 'pg with']); await picture('along'); await click('#pDel'); await until(`total === ${all - 2}`); await undo(); await until(`total === ${all}`);
    await click(pg(3) + '.querySelector(".tick")'); await click(pg(6), 8); await click('#pMove'); await picture('move'); await ev('$("moveTitle").value = "Second book"'); await click('#moveNew button'); await until(`total === ${all - 4}`); await until('/4 pages to “Second book”/.test($("toastMsg").textContent)'); assert.equal(await ev('S.books.length'), 2);
    await undo(); await until(`total === ${all} && S.books.length === 1`); assert.equal(await ev('S.book.shots.map(s => s.id).join()'), ids);
  });
  await test('small pages use small pictures, large ones sharp ones', async () => {
    const seen = `[...document.querySelectorAll('.pg img')].filter(i => i.complete && i.naturalWidth).map(i => [i.src.split('/').pop(), i.naturalWidth / i.clientWidth / devicePixelRatio])`, size = n => ev(`($('size').value = ${n}, $('size').dispatchEvent(new Event('input')), 1)`), was = await ev("$('size').value");
    const all = kind => until(`(() => { const p = ${seen}; return p.length > 1 && p.every(([k]) => k === '${kind}') && p; })()`);
    await size(60); for (const [, sharp] of await all('tile')) assert(sharp > .9, 'blurred: ' + sharp);
    await size(400); await all('thumb'); await size(was);
    await ev('new Promise(f => requestAnimationFrame(() => requestAnimationFrame(f)))'); // the view settles at the end once more
  });
  await test('a page is dragged to another place', async () => {
    const [a, b] = await ev('S.book.shots.slice(0, 2).map(s => s.id)'), from = await place(pg(1)), to = await place(pg(4));
    await send('Input.setInterceptDrags', { enabled: false }); await mouse('mouseMoved', from, { button: 'none' }); await mouse('mousePressed', from, { buttons: 1 }); for (const f of [.2, .6, 1, 1.01]) { await mouse('mouseMoved', [from[0] + (to[0] - from[0]) * f, from[1] + (to[1] - from[1]) * f], { buttons: 1 }); await wait(60); } await mouse('mouseReleased', to);
    await until(`S.book.shots[0].id === ${JSON.stringify(b)} && S.book.shots[1].id === ${JSON.stringify(a)}`); await undo(); assert.equal(await ev('S.book.shots[0].id'), a);
  });

  await test('a range can shrink again, and the bar covers nothing', async () => {
    await click(pg(1) + '.querySelector(".tick")'); await click(pg(9), 8); assert.equal(await ev('sel.size'), 9); await click(pg(4), 8); assert.equal(await ev('sel.size'), 4); await key('ArrowLeft', 8); assert.equal(await ev('sel.size'), 3);
    const [tile, bar] = await ev('[document.querySelector(`[data-key="${focusKey}"]`), $("picked")].map(e => e.getBoundingClientRect().toJSON())'); assert.ok(tile.bottom <= bar.top + 30); await key('Escape');
  });
  await test('pages left out stay out of an export of selected ones', async () => {
    await click(pg(2) + '.querySelector(".tick")'); await click('#pHide'); await until('list[1].p.hidden'); const pages = '(list => $("grid").querySelectorAll(".pg"))(list)';
    await click(`(${pages}[1].querySelector('.tick'))`); assert.equal(await ev('$("pExport").disabled'), true); await click(`(${pages}[2].querySelector('.tick'))`); await click('#pExport'); assert.match(await text('#exPicked'), /selected 1 page \(1 more left out of the export\)$/); await click('input[value=pictures]'); await click('#exName'); await send('Input.insertText', { text: 'two: words' }); await click('#exGo'); await until('!$("exDone").hidden', 60000);
    assert.match(await text('#exFacts'), /^1 page/); assert.equal(await text('#exFile'), 'Folder “two- words”'); assert.deepEqual(readdirSync(join(lib, 'exports', 'two- words')), ['001.jpg']); await key('Escape'); await key('Escape'); await ev('document.activeElement.blur()'); await key('z', mod); await until('!list[1].p.hidden');
  });
  await test('a long export shows how far it is and can be stopped', async () => {
    // The answer is held back until the test lets it go, however fast the computer is.
    const n = readdirSync(join(lib, 'exports')).length, begin = async answer => {
      await ev(`(() => { const real = window.fetch; window.letGo = null; window.fetch = (u, o) => { if (!u.endsWith('/export')) return real(u, o); window.fetch = real; return Promise.resolve(${answer}).then(r => new Promise(f => { window.letGo = () => f(r); })); }; })()`);
      await click('#export'); await click('input[value=pictures]'); await click('#exGo'); await until('!!window.letGo', 60000);
    };
    await begin('real(u, o)'); // Set and read in one go: news of the real export may come in at any time.
    assert.deepEqual(await ev('(S.exporting = { book: bookId, of: 40, read: 40, written: 16 }, render(S), [$("exWhat").textContent, $("export").textContent])'), ['Writing pages, 16 of 40', 'Exporting…']); await picture('exporting');
    await ev('(S.exporting = undefined, letGo(), 1)'); await until('!$("exDone").hidden'); await key('Escape'); assert.equal(readdirSync(join(lib, 'exports')).length, n + 1);
    await begin('new Response(JSON.stringify({ error: "the export was stopped" }), { status: 409 })'); await click('#exStop'); await ev('(letGo(), 1)');
    await until('!$("exportForm").hidden && $("toastMsg").textContent === "The export was stopped."'); assert.equal(await shown('#exWrong'), false); await key('Escape');
  });
  await test('pages are moved behind a page by its number', async () => {
    const [a, b, c] = await ev('S.book.shots.slice(0, 3).map(s => s.id)'); await click(pg(1) + '.querySelector(".tick")'); await click('#pMove'); await send('Input.insertText', { text: '1' }); await key('Enter'); assert.match(await text('#moveNote'), /^Page 1 is one of those/); assert.equal(await ev('$("moveAfter").getAttribute("aria-invalid")'), 'true'); await send('Input.insertText', { text: '5' }); assert.match(await text('#moveNote'), /^Pages 5–6 are on one photo, so this goes after page 6/); await picture('move-after'); await click('#moveHere button'); await until(`S.book.shots.slice(0, 3).map(s => s.id).join() === '${[b, c, a]}'`); await undo(); await until(`S.book.shots[0].id === '${a}'`);
  });
  await test('the viewer stays where it is while a page is changed', async () => {
    await click(pg(4)); await until('$("viewer").open'); assert.match(await text('#vPos'), /^Pages 3–4 of/); await wait(300); await picture('viewer');
    await click('#vCaps > div:nth-child(2) button:last-child'); await until('$("vPos").textContent.startsWith("Page 3 of")'); await undo(); await until('$("vPos").textContent.startsWith("Pages 3–4")');
    await click('#vColor [data-v=bw]'); await until(`mine()[0].s.override?.color === 'bw' && ${idle}`); assert.match(await text('#vPos'), /^Pages 3–4/); assert.equal(await shown('#vOwn'), true); await click('#vOwn'); await until(`!mine()[0].s.override && ${idle}`);
  });
  await test('keys and mouse look around in the viewer', async () => {
    await key('c'); await until('photo && sheet.children.length === 3'); await wait(500); await picture('compare'); await key('c');
    await click('#vWrap'); await until('Z > 1'); const p = await place('#vWrap'), l = await ev('wrap.scrollLeft'); await mouse('mousePressed', p, { buttons: 1 }); await mouse('mouseMoved', [p[0] - 150, p[1]], { buttons: 1 }); await mouse('mouseReleased', [p[0] - 150, p[1]]); assert.equal(await ev('wrap.scrollLeft'), l + 150); assert.equal(await ev('Z > 1'), true); await picture('zoomed');
    await key(' '); assert.match(await text('#vPos'), /^Pages 5–6/); assert.equal(await ev('Z > 1'), true); await key('0'); await key('ArrowLeft'); assert.match(await text('#vPos'), /^Pages 3–4/); await key('Escape'); await until('!$("viewer").open'); await until('document.activeElement.dataset.key === list.find(x => x.no === 3).key');
  });
  await test('removing in the viewer goes on to the next pages, undo comes back', async () => { await click(pg(3)); const id = await ev('cur'); await key('Delete'); await until(`cur !== '${id}' && !S.book.shots.some(s => s.id === '${id}')`); await undo(); await until(`cur === '${id}' && $("vPos").textContent.startsWith("Pages 3–4")`); await key('Escape'); });
  await test('buttons stay under the pointer while pages are worked on', async () => {
    await click(pg(3)); await ev('(window.b = $("vCaps").children[1].lastChild).focus()'); await ev('(() => { for (let i = 0; i < 5; i++) { S = structuredClone(S); render(S); } })()'); assert.equal(await ev('b.isConnected && document.activeElement === b'), true); await click('#vCaps > div:nth-child(2) button:last-child'); await until('$("vPos").textContent.startsWith("Page 3 of")'); await undo(); await until('$("vPos").textContent.startsWith("Pages 3–4")');
  });
  await test('the viewer goes along when its photo is taken again', async () => {
    const id = await ev('cur'); await ev(`api('scanner/shoot', { book: bookId, replace: '${id}' })`); await until(`!S.book.shots.some(s => s.id === '${id}') && ${idle}`); assert.match(await text('#vPos'), /^Pages 3–4/); assert.equal(await ev(`S.book.shots.find(s => s.id === cur).under[0]`), id); await undo(); await until(`S.book.shots[1].id === '${id}' && ${idle}`); assert.match(await text('#vPos'), /^Pages 3–4/); await key('Escape');
  });
  await test('a forgotten page is put in where it belongs, and the next ones go to the end', async () => {
    const ids = await ev('S.book.shots.map(s => s.id)'), order = () => ev('S.book.shots.map(s => s.id)');
    await click(pg(5)); await click('#vIns'); await until('S.scanner.before'); assert.match(await text('#armedMsg'), /goes in before pages 5–6/); assert.equal(await ev('$("armedPics").children.length'), 2); await picture('insert'); await key('Escape'); await until('!S.scanner.before && $("armed").hidden');
    await click(pg(5)); await click('#vIns'); await until('S.scanner.before'); await shoot(); assert.match(await text('#armedMsg'), /^Put in: pages 5–6\. The next photo goes to the end of the book\.$/); assert.equal(await text('#disarm'), 'Done'); await picture('inserted'); await click('#another'); await until('S.scanner.before'); assert.match(await text('#armedMsg'), /before pages 7–8/); await shoot(); await click('#disarm'); await until('$("armed").hidden'); await shoot();
    const now = await order(); assert.deepEqual([...now.slice(0, 2), ...now.slice(4, -1)], ids); assert.ok(now[2] < now[3]); await key('z', mod); await until(`S.book.shots.length === ${ids.length + 2}`);
    await key('z', mod); await until(`S.book.shots.length === ${ids.length + 1}`); assert.match(await text('#toastMsg'), /^Undone \(Captured: pages 7–8\)$/); assert.equal(await text('#undo'), 'Redo'); await click('#undo'); await until(`S.book.shots.length === ${ids.length + 2}`); await ev(`askRemove(${JSON.stringify(now.slice(2, 4))})()`); await until(`S.book.shots.length === ${ids.length}`);
    // Automatic capture waits until the book is back where it was.
    await ev('target(true)'); await until('S.scanner.auto'); await click(pg(5)); await until('!S.scanner.auto'); await click('#vIns'); await until('S.scanner.before && !S.scanner.auto'); await shoot(); assert.match(await text('#armedMsg'), /^Put in: pages 5–6\. Go back/); await click('#disarm'); await until('S.scanner.auto && $("armed").hidden'); await ev('target(false)'); await until('!S.scanner.auto && !S.scanner.taking'); await until(idle);
    const more = (await order()).filter(i => !ids.includes(i)); await ev(`askRemove(${JSON.stringify(more)})()`); await until(`S.book.shots.map(s => s.id).join() === '${ids}'`);
    // Without the page that was named, the place is before the one after it.
    await click(pg(5)); await click('#vIns'); await until(`S.scanner.before === '${ids[2]}'`); await ev(`askRemove(['${ids[2]}'])()`); await until(`S.scanner.before === '${ids[3]}'`); assert.match(await text('#armedMsg'), /goes in before pages 5–6/); await key('Escape'); await until('!S.scanner.before'); await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${ids}' && ${idle}`);
  });
  await test('automatic capture waits while pages are looked at', async () => {
    await ev('target(true)'); await until('S.scanner.auto'); await click(pg(3)); await until('!S.scanner.auto'); assert.match(await text('#vHold'), /goes on when this is closed/); await until('!S.scanner.taking'); await wait(500); const n = await ev('S.book.shots.length'); await wait(900); assert.equal(await ev('S.book.shots.length'), n); assert.equal(await ev('wanted'), true);
    await key('Escape'); await until('S.scanner.auto'); await ev('target(false)'); await until('!S.scanner.auto && !S.scanner.taking'); await wait(500); await until(idle);
  });
  await test('a key held down removes one photo, not the book', async () => {
    const n = await ev('S.book.shots.length'); await click(pg(1)); await key('Delete', 0, 12); await until(`S.book.shots.length === ${n - 1}`); await wait(400); assert.equal(await ev('S.book.shots.length'), n - 1); await undo(); await until(`S.book.shots.length === ${n}`); await key('Escape');
  });
  await test('a retake waits for the page, replaces it and can be undone', async () => {
    await click(pg(3)); const id = await ev('cur'), n = await ev('S.book.shots.length'); await click('#vRe'); await until('S.scanner.retake'); assert.match(await text('#armedMsg'), /Retaking pages 3–4/); await picture('retake'); assert.match(await text('#disarm'), /^Cancel/); await key('Escape'); await until('!S.scanner.retake');
    await click(pg(3)); await click('#vRe'); await until('S.scanner.retake'); await key(' '); await until(`!S.scanner.retake && !S.book.shots.some(s => s.id === '${id}') && ${idle}`); assert.equal(await ev('S.book.shots.length'), n); assert.match(await text('#toastMsg'), /Retaken: pages 3–4/); assert.equal(await text('#lastName'), 'Retaken: pages 3–4'); await picture('retaken'); assert.equal(await shown('#armed'), false); await undo(); await until(`S.book.shots[1].id === '${id}'`); assert.match(await text('#lastName'), /^Last capture: pages/);
  });
  await test('after a retake automatic capture waits until the book is back in place', async () => {
    await ev('target(true)'); await until('S.scanner.auto'); await click(pg(3)); await until('!S.scanner.auto && !S.scanner.taking'); await until(idle); await click('#vRe'); await until('S.scanner.retake && !S.scanner.auto'); await key(' '); await until(`!S.scanner.retake && ${idle} && !$("armed").hidden`);
    assert.match(await text('#armedMsg'), /Retaken: pages 3–4\. Go back/); assert.equal(await text('#disarm'), 'Switch on'); await picture('go-back'); assert.equal(await ev('S.scanner.auto'), false); await click('#disarm'); await until('S.scanner.auto && $("armed").hidden'); await ev('target(false)'); await until('!S.scanner.auto'); await wait(500); await until(idle);
  });
  await test('R takes the last capture again, and automatic capture goes on by itself', async () => {
    await ev('document.activeElement.blur()'); const n = await ev('S.book.shots.length'), id = await ev('newestShot().id'); await ev('newest = ""'); const last = await ev('S.book.shots.at(-1).id');
    await ev('target(true)'); await until('S.scanner.auto'); await key('r'); await until(`S.scanner.retake === '${last}' && !S.scanner.auto`); await key(' '); await until(`!S.book.shots.some(s => s.id === '${last}') && S.scanner.auto`); await ev('target(false)'); await until('!S.scanner.auto'); await wait(500); await until(idle); assert.equal(await shown('#armed'), false);
  });
  await test('the last capture keeps its place while the next one is worked on', async () => {
    await ev('window.tops = new Set, window.holes = 0, window.watch = setInterval(() => { tops.add($("tools").getBoundingClientRect().top); if ($("last").hidden || !$("lastPages").children.length) holes++; }, 5)'); for (let i = 0; i < 3; i++) await shoot(); await ev('clearInterval(watch)'); assert.equal(await ev('tops.size'), 1); assert.equal(await ev('holes'), 0);
  });
  await test('one page of a pair has a look of its own', async () => {
    const wide = () => ev('list.slice(0, 2).map(x => x.p.w > x.p.h)'); assert.deepEqual(await wide(), [false, false]);
    await click(pg(1)); assert.deepEqual(await ev('[...$("vScope").children].map(b => b.textContent)'), ['Both pages', 'Page 1', 'Page 2']); await click('#vScope button:nth-child(3)'); await click('#vRot'); await until(`list[1].p.w > list[1].p.h && ${idle}`); assert.deepEqual(await wide(), [false, true]);
    await click('#vColor [data-v=gray]'); await until(`list[1].p.mode === "gray" && ${idle}`); assert.equal(await ev('$("vColor").querySelector("[aria-pressed=true]").dataset.v'), 'gray'); await picture('one-page'); await click('#vScope button:nth-child(2)'); assert.equal(await ev('$("vColor").querySelector("[aria-pressed=true]").dataset.v'), 'color'); await click('#vScope button:nth-child(1)'); assert.equal(await ev('$("vColor").querySelector("[aria-pressed=true]")'), null);
    await key('z', mod); await until(`!list[1].p.mode && ${idle}`); await key('z', mod); await until(`list[1].p.w < list[1].p.h && ${idle}`); assert.equal(await ev('S.book.shots[0].override === undefined'), true);
    await key('z', mod + 8); await until(`list[1].p.w > list[1].p.h && ${idle}`); await click('#vOwn'); await until(`list[1].p.w < list[1].p.h && ${idle}`); await key('Escape');
  });
  await test('enlarged beside the photo, both show the same place', async () => {
    await click(pg(1)); await key('c'); await until('!!pair()'); const [x, y] = await place('#vMove figure:nth-child(2)'); await mouse('mouseMoved', [x - 40, y - 90], { button: 'none' }); await mouse('mousePressed', [x - 40, y - 90]); await mouse('mouseReleased', [x - 40, y - 90]); await until('Z > 1 && wrap.classList.contains("linked")');
    const same = () => ev('(() => { const r = wrap.getBoundingClientRect(), y = r.top + r.height / 2, two = pair(), a = under(r.left + r.width / 4, y, two), b = under(r.left + r.width * 3 / 4, y, two); return [a.k === b.k, Math.abs(a.u - b.u) < .04, Math.abs(a.v - b.v) < .04, Math.abs(b.u - eye.u) < .01]; })()');
    assert.deepEqual(await same(), [true, true, true, true]); await picture('beside'); const was = await ev('({ ...eye })');
    await mouse('mousePressed', [x, y]); await mouse('mouseMoved', [x - 60, y - 60]); await mouse('mouseReleased', [x - 60, y - 60]); const now = await ev('({ ...eye })'); assert.ok(now.u > was.u && now.v > was.v, 'dragging moves both'); assert.deepEqual(await same(), [true, true, true, true]);
    await key('c'); assert.deepEqual(await ev('[photo, Z > 1, wrap.classList.contains("linked"), wrap.scrollTop > 0]'), [false, true, false, true]); await key('0'); await key('Escape');
  });
  await test('enlarged, the arrow keys move the page, and Page Down goes on', async () => {
    const pos = () => ev('[wrap.scrollLeft, wrap.scrollTop]'); await click(pg(3)); await key('+'); await key('+'); const a = await pos(); await key('ArrowRight'); await key('ArrowDown'); const b = await pos(); assert.ok(b[0] > a[0] && b[1] > a[1]); assert.match(await text('#vPos'), /^Pages 3–4/);
    await key('c'); await until('wrap.classList.contains("linked")'); const v = await ev('eye.v'); await key('ArrowDown'); assert.ok(await ev('eye.v') > v); await key('c'); await key('PageDown'); assert.match(await text('#vPos'), /^Pages 5–6/); await key('PageUp'); assert.match(await text('#vPos'), /^Pages 3–4/); await key('Escape');
  });
  await test('several pages get another look at once', async () => {
    await click(pg(2) + '.querySelector(".tick")'); await click(pg(4), 8); await click('#pLook'); await picture('looks'); const [bar, box] = await ev('["picked", "looks"].map(i => $(i).getBoundingClientRect().toJSON())'); assert.ok(box.bottom <= bar.bottom && box.top > 0);
    await click('#lColor [data-v=gray]'); await until(`list.slice(0, 5).map(x => x.p?.mode || x.s.mode).join() === "color,gray,gray,gray,color" && ${idle}`); assert.equal(await ev('$("lColor").querySelector("[aria-pressed=true]").dataset.v'), 'gray'); await click('#lRot'); await until(`list.slice(0, 5).map(x => x.p.w > x.p.h).join() === "false,true,true,true,false" && ${idle}`);
    await key('Escape'); await key('Escape'); assert.equal(await shown('#picked'), false); await key('z', mod); await until(`list[1].p.w < list[1].p.h && list[2].p.w < list[2].p.h && ${idle}`); await key('z', mod); await until(`S.book.shots.every(s => !s.override) && ${idle}`);
  });
  await test('the focus is never lost to somebody who uses the keys', async () => {
    const on = () => ev('document.activeElement.id || document.activeElement.dataset.key || document.activeElement.tagName'), rest = () => ev('new Promise(f => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(f, 30))))');
    await ev('(focusKey = list[2].key, grid(), focusTile())'); const key3 = await on(); await key('Enter'); await until('$("viewer").open'); await key('Escape'); await until('!$("viewer").open'); await rest(); assert.equal(await on(), key3); const n = await ev('S.book.shots.length'); await key(' '); assert.equal(await ev('sel.size'), 1); await wait(200); assert.equal(await ev('S.book.shots.length'), n);
    await ev('$("pAll").focus()'); await key('Enter'); await rest(); assert.equal(await on(), 'pExport'); await key('Escape'); await rest(); assert.equal(await on(), key3);
    const next = await ev('list[4].key'); await key(' '); await key('Delete'); await until(`S.book.shots.length === ${n - 1}`); await rest(); assert.equal(await on(), next); await key('z', mod); await until(`S.book.shots.length === ${n} && ${idle}`); await rest(); assert.equal(await on(), next);
    await key('End'); await key('Enter'); await ev('($("vPrev").focus(), 1)'); await key('Tab'); assert.notEqual(await on(), 'vNext'); await ev('(open(S.book.shots.at(-2).id), $("vNext").focus())'); await key('Enter'); await rest(); assert.equal(await on(), 'vPrev'); await key('Escape'); await until('!$("viewer").open');
    const focus = await ev('(() => { const b = $("optsBtn"); b.focus(); return getComputedStyle(b).outlineStyle; })()'); assert.equal(focus, 'solid'); await key('Enter'); assert.equal(await ev('[...document.querySelectorAll("#opts .seg [aria-pressed=true]")].some(b => b !== document.activeElement && getComputedStyle(b).outlineStyle !== "none")'), false); await key('Escape');
    await ev('$("unplug").focus()'); await key('Enter'); await until('S.scanner.status === "off"'); await rest(); assert.equal(await on(), 'connect'); await key('Enter'); await until('frames'); await rest(); assert.equal(await on(), 'shoot'); await ev('document.activeElement.blur()'); await click('#lastName');
  });
  await test('what happens is said once, in one place', async () => {
    assert.equal(await ev('document.querySelectorAll("[role=status],[role=alert],[aria-live]").length'), 1); await until('begun || greeted'); await wait(300); await ev('(window.heardAll = [], new MutationObserver(() => { const m = $("say").textContent; if (m) heardAll.push(m); }).observe($("say"), { childList: true }), 1)');
    await shoot(); await until('heardAll.length'); await wait(400); const last = await ev('S.book.shots.at(-1).id'); assert.deepEqual(await ev('heardAll'), [await ev(`(bad => bad.length ? 'Page ' + span(bad.map(x => x.no)) + ': ' + flaw(bad) : 'Captured: ' + called('${last}') + '.')(list.filter(x => x.s.id === '${last}' && flawed(x)))`)]); await ev('(heardAll.length = 0, 1)'); await key('z', mod); await until(`!S.book.shots.some(s => s.id === '${last}')`); await until('heardAll.length'); assert.match(await ev('heardAll.join("|")'), /^[^|]*Undone \(Captured: [^|]*$/);
  });
  await test('a page is taken again from where the keys are, and the scanner is connected for it', async () => {
    const n = await ev('S.book.shots.length'); await click('#unplug'); await until('S.scanner.status === "off"'); await ev('(focusKey = list[2].key, grid(), focusTile())'); const id = await ev('list[2].s.id'); await key('r'); await until(`S.scanner.status === "on" && S.scanner.retake === '${id}'`, 20000); await until('frames'); await key('r'); assert.equal(await ev('S.scanner.retake'), id); await key('Escape'); await until('!S.scanner.retake'); await click(pg(3)); assert.equal(await ev('$("vRe").disabled || $("vIns").disabled'), false); assert.equal(await text('#vDel'), 'Remove both pages'); await key('Escape'); assert.equal(await ev('S.book.shots.length'), n);
  });
  await test('removed pages wait in a list, and an undo can be taken back', async () => {
    const n = await total(), order = await ev('S.book.shots.map(s => s.id).join()'); const had = await ev('S.book.removed?.length || 0'); await click(pg(3) + '.querySelector(".tick")'); await key('Delete'); await until(`total === ${n - 2}`); await shoot(); const later = await ev('S.book.shots.at(-1).id');
    await ev('$("toast").hidden = true'); await click('#goneBtn'); assert.equal(await ev('$("goneList").children.length'), had + 1); await until('$("goneList").querySelector("img").naturalWidth > 0'); await picture('removed'); await click('#goneList button'); await until(`S.book.shots.map(s => s.id).join() === '${order},${later}'`); if (had) await key('Escape'); await until('!$("gone").open');
    await key('z', mod); await until(`(S.book.removed?.length || 0) === ${had + 1}`); await key('z', mod + 8); await until(`(S.book.removed?.length || 0) === ${had}`); await until(idle);
    await key('z', mod); await until(`(S.book.removed?.length || 0) === ${had + 1}`); await key('z', mod); await until(`S.book.shots.at(-1).id !== '${later}'`); await key('z', mod + 8); await until(`S.book.shots.at(-1).id === '${later}'`); await key('z', mod); await until(`S.book.shots.at(-1).id !== '${later}'`); await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${order}' && ${idle}`);
  });
  await test('what is selected follows its photo', async () => {
    const n = await total(); await ev('(shoot(), 1)'); await until('S.book.shots.at(-1).status === "queued"'); await key('a', mod); await until(`total === ${n + 2} && ${idle}`); assert.equal(await ev('sel.size === list.length'), true);
    await key('r'); await until('S.scanner.retake'); const old = await ev('S.scanner.retake'); await key(' '); await until(`!S.book.shots.some(s => s.id === '${old}') && ${idle}`); assert.equal(await ev('sel.size === list.length'), true); await key('Escape'); await key('z', mod); await until(`S.book.shots.some(s => s.id === '${old}') && ${idle}`); await ev(`askRemove(['${old}'])()`); await until(`total === ${n}`);
  });
  await test('nothing asked for is lost while a photo is on its way', async () => {
    const n = await ev('S.book.shots.length'), last = await ev('S.book.shots.at(-1).id'); await ev('(shoot(), $("lastRe").click(), 1)'); await until('S.scanner.retake'); assert.equal(await ev(`S.scanner.retake !== '${last}' && S.scanner.retake === S.book.shots.at(-1).id`), true); // the one on its way is meant
    const armed = await ev('S.scanner.retake'); await ev(`askRemove(['${armed}'])()`); await until('!S.scanner.retake && $("armed").hidden'); assert.equal(await ev('S.book.shots.length'), n); // pages that are gone cannot be taken again
    await ev('target(true)'); await until('S.scanner.auto'); await key('r'); await until('S.scanner.retake && !S.scanner.auto'); await ev('openBook(bookId)'); await until('!S.scanner.retake && S.scanner.auto'); await ev('target(false)'); await until('!S.scanner.auto && !S.scanner.taking'); await until(idle);
    const more = await ev(`S.book.shots.map(s => s.id).slice(${n})`); if (more.length) { await ev(`askRemove(${JSON.stringify(more)})()`); await until(`S.book.shots.length === ${n}`); }
  });
  await test('keys do what is seen', async () => {
    const n = await total(); await click('#title'); assert.equal(await shown('#shot'), true); assert.match(await text('#shot'), /^You are typing the title/); await key('ArrowLeft'); await key('Escape'); assert.equal(await shown('#shot'), false);
    await click('#booksBtn'); await key('ArrowLeft'); await key('Escape'); await key(' '); await until(`total === ${n + 2} && ${idle}`); assert.equal(await ev('$("books").open'), false); await ev('askRemove([S.book.shots.at(-1).id])()'); await until(`total === ${n}`);
    await ev('scroller.scrollTop = 0'); await ev('(focusKey = list[2].key, grid(), tileOf(focusKey).focus())'); await key('Tab', 8); await key('Tab'); const next = await ev('list[4].key'); await key(' '); await until('sel.size === 1'); await key('Delete'); await until(`total === ${n - 2}`); await until(`document.activeElement.dataset?.key === '${next}'`); await undo(); await until(`total === ${n} && ${idle}`);
  });
  await test('selecting moves nothing', async () => {
    await ev('toEnd()'); await click('#pick'); await ev('(window.watched = $("grid").lastElementChild.querySelector(".pg").dataset.key, 1)'); const y = () => ev('Math.round(tileOf(watched).getBoundingClientRect().top)'), top = await y(); await ev('($("grid").lastElementChild.firstElementChild.click(), 1)'); assert.equal(await ev('sel.size'), 1); assert.equal(await y(), top); await ev('(shoot(), 1)'); const n = await total(); await until(`total === ${n + 2} && ${idle}`); assert.equal(await y(), top); await key('Escape'); await ev('askRemove([S.book.shots.at(-1).id])()'); await until(`total === ${n}`); await ev('toEnd()');
  });
  await test('the last steps can be undone long after their message is gone', async () => {
    const all = await total(); await click(pg(1) + '.querySelector(".tick")'); await click('#pDel'); await until(`total === ${all - 2}`); await click(pg(2) + '.querySelector(".tick")'); await click('#pHide'); await until(`total === ${all - 3}`);
    await ev('$("toast").hidden = true'); await key('z', mod); await until(`total === ${all - 2}`); await key('z', mod); await until(`total === ${all}`);
  });
  await test('undo waits its turn, takes back what came last, and forgets nothing that did not work', async () => {
    const order = () => ev('S.book.shots.map(s => s.id).join()'), ids = await order(), all = await total();
    await shoot(); const with1 = await order(); await click(pg(1) + '.querySelector(".tick")'); await click('#pHide'); await until(`total === ${all + 1}`);
    await ev('(takeBack(), takeBack(), 1)'); await until(`S.book.shots.map(s => s.id).join() === '${ids}' && total === ${all}`); await ev('(takeForth(), takeForth(), 1)'); await until(`S.book.shots.map(s => s.id).join() === '${with1}' && total === ${all + 1}`); assert.equal(await ev('redone.length'), 0);
    // What cannot be taken back right now can be later.
    await ev('(() => { const real = api; api = (p, b) => /mark$/.test(p) ? Promise.reject(Error("not now")) : real(p, b); window.apiAgain = () => { api = real; }; })()'); await key('z', mod); await until('$("toastMsg").textContent === "not now"'); await key('z', mod); await wait(200); assert.equal(await order(), with1);
    await ev('(apiAgain(), 1)'); await key('z', mod); await until(`total === ${all + 2}`);
    // A photo that the scanner took by itself is taken back before those that came earlier.
    await ev('target(true)'); await until('S.scanner.auto'); await until(`S.book.shots.length > ${with1.split(',').length}`, 60000); await ev('target(false)'); await until(`!S.scanner.auto && !S.scanner.taking && ${idle}`); await wait(300); const more = (await order()).split(',');
    for (let n = more.length; n > ids.split(',').length; n--) { await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${more.slice(0, n - 1)}'`); }
    // Two quarter turns asked for at once are two.
    await click(pg(1)); await ev('($("vRot").click(), $("vRot").click(), 1)'); await until(`turnedBy(S.book.shots[0].override || S.book.options) === 180 && ${idle}`); await key('z', mod); await until('S.book.shots[0].override?.turn === 90'); await key('z', mod); await until(`!S.book.shots[0].override && ${idle}`); await key('Escape'); await until('!looking');
  });
  await test('undo and redo bring back the very order, however pages were moved in between', async () => {
    const order = () => ev('S.book.shots.map(s => s.id).join()'), all = [await order()];
    const did = async what => { await what(); await until(idle); all.push(await order()); };
    const move = f => ev(`askOrder(${f})()`);
    await did(shoot); await did(() => move('[S.book.shots.at(-1).id], () => 0')); await did(shoot); await did(() => ev('askRemove([S.book.shots[1].id])()')); await did(() => move('[S.book.shots[0].id], rest => rest.length'));
    for (let k = 0; k < 2; k++) {
      for (let i = all.length - 2; i >= 0; i--) { await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${all[i]}'`, 5000); }
      for (let i = 1; i < all.length && !k; i++) { await key('z', mod + 8); await until(`S.book.shots.map(s => s.id).join() === '${all[i]}'`, 5000); }
    }
    await until(idle);
  });
  await test('a photo that lies upside down gets its pages in the right order', async () => {
    const out = () => ev('S.book.shots[0].pages.map(p => !!p.hidden).join()'), own = 'S.book.shots[0].override';
    await click(pg(1)); await click('#vCaps > div:nth-child(1) button:nth-of-type(2)'); await until('list[0].p.hidden'); assert.equal(await out(), 'true,false');
    await click('#vRot'); await until(`${own}?.turn === 90 && ${idle}`); assert.equal(await out(), 'true,false'); await click('#vRot'); await until(`${own}?.rotate === (S.book.options.rotate + 180) % 360 && ${own}.turn === 0 && ${idle}`); assert.equal(await out(), 'false,true'); await picture('upside-down');
    await key('z', mod); await until(`${own}?.turn === 90 && ${idle}`); assert.equal(await out(), 'true,false'); await key('z', mod); await until(`!${own} && ${idle}`);
    // Each page turned by itself comes to the same, and what is chosen stays chosen.
    await click('#vScope button:nth-child(2)'); await click('#vRot'); await click('#vRot'); await until(`${own}?.each[0].turn === 180 && ${idle}`); await click('#vScope button:nth-child(3)'); await click('#vRot'); await click('#vRot'); await until(`${own}?.rotate === (S.book.options.rotate + 180) % 360 && ${idle}`); assert.equal(await out(), 'false,true'); assert.equal(await ev('$("vScope").children[1].getAttribute("aria-pressed")'), 'true');
    for (let i = 0; i < 4; i++) await key('z', mod); await until(`!${own} && ${idle}`); await key('z', mod); await until('!list[0].p.hidden'); await key('Escape'); await until('!looking');
  });
  await test('where Space is asked for, it takes the photo', async () => {
    const on = () => ev('document.activeElement.id'), n = await ev('S.book.shots.length');
    const tile = async () => { await ev('(focusKey = list[2].key, grid(), focusTile(), 1)'); await key('Enter'); await until('$("viewer").open'); };
    for (const [b, armed] of [['vIns', 'S.scanner.before'], ['vRe', 'S.scanner.retake']]) { await tile(); await ev(`($('${b}').focus(), 1)`); await key('Enter'); await until(armed); await until('document.activeElement.id === "shoot"', 3000); await key('Escape'); await until(`!${armed}`); }
    await tile(); await ev('($("vIns").focus(), 1)'); await key('Enter'); await until('S.scanner.before && document.activeElement.id === "shoot"'); await key(' '); await until(`S.book.shots.length === ${n + 1} && ${idle}`); await key('Escape'); await until('$("armed").hidden'); await key('z', mod); await until(`S.book.shots.length === ${n} && ${idle}`); await on();
  });
  await test('a page that is fine gives the focus to nothing that would change one', async () => {
    await ev('window.others = [], 1'); while (await ev('toCheck.length || S.reading')) { await ev('(l => (others.push(...l), mark(bookId, { pages: l, fine: true })))(toCheck.map(named))'); await ev('refresh()'); await wait(200); }
    await ev('window.real = api'); await ev(`(() => { const [a, b] = [list[1].key, list[3].key]; api = async (p, x) => { const r = await real(p, x); if (p.startsWith('state')) r.gaps = [a, b].filter(k => !window.fines?.includes(k)).map(page => ({ page, from: 7, to: 16 })); return r; }; })()`); await ev('refresh()');
    await ev('($("warnGo").focus(), 1)'); await key('Enter'); await until('$("viewer").open'); const first = await ev('cur'); await ev('([...document.querySelectorAll("#vCaps button")].find(b => b.textContent === "Page is fine" && b.checkVisibility()).focus(), 1)'); await ev('window.fines = [list[1].key]'); await key('Enter'); await until(`cur !== '${first}'`); await until('document.activeElement.textContent === "Page is fine"', 3000);
    await ev('window.fines.push(list[3].key)'); await key('Enter'); await until('list[3].p.fine'); await wait(200); assert.equal(await ev('document.activeElement.id'), 'vWrap'); await key('Escape'); await until('!looking'); await ev('api = real, 1'); await ev('mark(bookId, { pages: [list[1], list[3]].map(named).concat(others), fine: false })'); await ev('refresh()');
  });
  await test('whoever uses the keys goes on from where they were', async () => {
    const on = () => ev('document.activeElement.id || document.activeElement.className.split(" ")[0]'), n = await ev('S.book.shots.length'), books = await ev('S.books.length'), all = await total();
    await ev('(window.heardAll = [], new MutationObserver(() => { const m = $("say").textContent; if (m) heardAll.push(m); }).observe($("say"), { childList: true }), 1)'); const heard = async () => { await wait(400); const l = await ev('heardAll.join("|")'); await ev('(heardAll.length = 0, 1)'); return l; };
    await key('Tab'); await ev('(focusKey = list[2].key, grid(), focusTile(), 1)'); await key(' '); await ev('($("pMove").focus(), 1)'); await key('Enter'); await until('$("mover").open'); await ev('($("moveTitle").focus(), $("moveTitle").value = "Keys", 1)'); await key('Enter');
    await until(`S.books.length === ${books + 1} && S.book.shots.length === ${n - 1} && !$("mover").open`); await wait(200); assert.equal(await on(), 'pg'); // not at the undo, which the next key would press
    await key('z', mod); await until(`S.books.length === ${books} && S.book.shots.length === ${n} && ${idle}`);
    await ev('(focusKey = list.at(-1).key, grid(), focusTile(), 1)'); await key('Enter'); await until('$("viewer").open'); await ev('(open(list[0].key), 1)'); await key('Escape'); await until('!$("viewer").open'); await wait(200); assert.equal(await ev('((a, b) => a.top >= b.top && a.bottom <= b.bottom)(document.activeElement.getBoundingClientRect(), scroller.getBoundingClientRect())'), true);
    await key('Escape'); assert.equal(await on(), 'shoot'); await ev('($("lastPages").focus(), 1)'); await key('Enter'); await until('$("viewer").open'); await key('Escape'); await until('!$("viewer").open'); assert.equal(await on(), 'lastPages');
    await ev('(open(list[0].key), 1)'); await heard(); await key('Delete'); await until(`S.book.shots.length === ${n - 1}`); assert.match(await heard(), new RegExp(`Removed: .*Pages 1–2 of ${all - 2}`)); await key('z', mod); await until(`S.book.shots.length === ${n} && ${idle}`); await key('Escape'); await until('!$("viewer").open');
    await key('a', mod); assert.match(await heard(), new RegExp(`${all} selected`)); await key('Escape'); await ev('($("export").focus(), 1)'); await key('Enter'); await until('$("exporter").open'); await heard(); await ev('($("exGo").focus(), 1)'); await key('Enter'); await key('Enter'); await until('!$("exDone").hidden', 60000); assert.match(await heard(), /^Preparing .*Exported/); await key('Escape');
    await ev('($("prefs").hidden = false, 1)'); assert.equal(await shown('#prefs summary'), true); await ev('($("prefs").hidden = true, document.activeElement.blur(), 1)');
  });
  await test('a photo that failed is told apart from pages to check', async () => {
    const n = await ev('S.book.shots.length'), pages = await total();
    // A warning moves neither the buttons nor the pages that somebody looks at, whether it comes or goes.
    await ev('scroller.scrollTop = 300'); await until('!follow');
    await ev('(window.places = () => [$("lastRe"), $("optsBtn"), $("size")].map(e => Math.round(e.getBoundingClientRect().top)).join(" "), window.watched = () => fixed(inView())[0], window.at = e => Math.round(e.getBoundingClientRect().top), 1)');
    const seen = await ev('(() => { const keep = S, r = []; const to = next => { const old = S, p = places(), w = watched(), y = at(w); S = next; render(old); r.push([$("warn").hidden, places() === p, at(w) - y]); }; for (const blurred of [false, true, false, true]) { const next = JSON.parse(JSON.stringify(keep)); for (const s of next.book.shots) { s.error = ""; for (const p of s.pages) Object.assign(p, { blurred: blurred && s === next.book.shots.at(-1), covered: false, glare: false, fine: false }); } next.gaps = []; to(next); } to(keep); return r; })()');
    assert.deepEqual(seen.slice(0, 4), [[true, true, 0], [false, true, 0], [true, true, 0], [false, true, 0]]); assert.deepEqual(seen[4].slice(1), [true, 0]);
    const start = await ev('places()');
    await ev('(async () => { const c = Object.assign(document.createElement("canvas"), { width: 800, height: 600 }); c.getContext("2d").fillRect(0, 0, 800, 600); await fetch(`/api/books/${bookId}/import`, { method: "POST", body: await new Promise(f => c.toBlob(f, "image/jpeg")) }); })()'); await until(`S.book.shots.length === ${n + 1} && ${idle}`);
    assert.equal(await ev('places()'), start); await ev('toEnd()');
    assert.match(await text('#warnMsg'), /^1 photo failed/); assert.equal(await total(), pages); assert.match(await text('#lastNote'), /^No page found/); await picture('failed');
    await click('#export'); assert.match(await text('#exWarn'), /^1 photo failed\. The pages will be missing\./); await picture('export-warning'); await key('Escape'); await click('(document.querySelector(".pg:not(.bad) .tick"))'); await click('#pExport'); assert.equal(await shown('#exNote'), false); await click('#exWhich input[value=all]'); assert.equal(await shown('#exNote'), true); // only what goes into the file counts
    await click('#exCheck'); await until('$("viewer").open'); await ev('clear()'); await ev('open(list.find(x => x.s.status === "error").key)'); assert.match(await text('#vCaps'), /^No page found/); await picture('failed-viewer'); await key('Delete'); await until(`S.book.shots.length === ${n}`); await key('Escape'); assert.equal(await ev('lost'), 0);
  });
  await test('book settings are applied to every page', async () => { await click('#optsBtn'); await picture('settings'); await ev('window.tops = new Set, window.watch = setInterval(() => tops.add($("optsBtn").getBoundingClientRect().top), 5)'); await click('#opts [data-v=gray]'); await until(`S.book.options.color === 'gray' && ${idle}`, 180000); assert.match(await text('#optsNow'), /Gray/); await click('#opts [data-v=color]'); await until(`S.book.options.color === 'color' && ${idle}`, 180000); await ev('clearInterval(watch)'); assert.equal(await ev('tops.size'), 1); await key('Escape'); assert.equal(await shown('#opts'), false); });
  await test('the shutter works beside the open settings, and they close when the keyboard moves on', async () => {
    const n = await ev('S.book.shots.length'), o = await ev('JSON.stringify(S.book.options)'); await click('#optsBtn'); await key(' '); await until(`S.book.shots.length === ${n + 1} && ${idle}`); assert.equal(await ev('JSON.stringify(S.book.options)'), o); await key('Escape'); assert.equal(await shown('#opts'), false);
    // A message is beside the settings, not on them.
    await key('z', mod); await until(`S.book.shots.length === ${n}`); await click('#optsBtn'); await key('z', process.platform === 'darwin' ? 12 : 10); await until(`S.book.shots.length === ${n + 1} && ${idle}`); assert.equal(await shown('#toast'), true); assert.equal(await ev('(() => { const [a, b] = [$("toast"), $("opts")].map(e => e.getBoundingClientRect()); return a.right <= b.left || b.right <= a.left; })()'), true); await picture('beside-settings'); await key('Escape');
    await ev('$("gear").focus()'); await key('Tab'); await key('Tab', 8); await key('Enter'); assert.equal(await ev('document.activeElement.id + document.activeElement.matches(":focus-visible")'), 'langtrue'); await key('Tab'); await key('Tab'); assert.equal(await shown('#prefs'), true); await key('Tab'); assert.equal(await shown('#prefs'), false); assert.equal(await ev('document.activeElement.id'), 'gear'); await ev('document.activeElement.blur()');
  });
  await test('a book that reads right to left runs that way', async () => { await click('#optsBtn'); await click('[data-opt=swapLR]'); await until(`S.book.options.swapLR && ${idle}`, 180000); await key('Escape'); const [a, b] = [await place(pg(1)), await place(pg(2))]; assert.ok(a[0] > b[0]); assert.deepEqual(await ev('[picking, sel.size, $("opts").hidden]'), [false, 0, true]); await picture('right-to-left'); await click(pg(1)); await click('#vPrev'); assert.match(await text('#vPos'), /^Pages 3–4/); await key('ArrowRight'); assert.match(await text('#vPos'), /^Pages 1–2/); assert.equal(await ev('$("vNext").disabled'), true); await key('Escape'); await click(pg(1) + '.querySelector(".tick")'); assert.equal(await ev('picks()[0].p.side'), 'R'); await click('#optsBtn'); await click('[data-opt=swapLR]'); await until(`!S.book.options.swapLR && ${idle}`, 180000); await key('Escape'); assert.deepEqual(await ev('picks().map(x => [x.no, x.p.side])'), [[2, 'R']]); await key('Escape'); });
  await test('the projector turns, freezes and draws', async () => {
    await click('#project'); await until('!stage.hidden && $("sImg").naturalWidth'); await key('r'); assert.equal(await ev('V.a'), 90); await key(' '); assert.equal(await shown('#sHold'), true); await key(' '); await key('p'); await click('#sMove'); assert.equal(await ev('$("sInk").children.length'), 1);
    const [x, y] = await place('#sMove'); await mouse('mousePressed', [20, 60]); for (let i = 1; i < 9; i++) await mouse('mouseMoved', [20 + i * x / 8, 60 + i * y / 8]); await mouse('mouseReleased', [20 + x, 60 + y]);
    assert.equal(await ev('getSelection().isCollapsed'), true); // drawing marks nothing, in WebKit neither:
    const css = await ev('fetch("app.css").then(r => r.text())'); assert.equal(css.match(/[^-]user-select:/g).length, css.match(/-webkit-user-select:/g).length); await click('#sUndo');
    await picture('projector'); await click('#sUndo'); await click('#sFreeze'); await wait(400); const still = await ev('$("sImg").src'); await wait(600); assert.equal(await ev('$("sImg").src'), still); await click('#sFreeze'); await until(`$("sImg").src !== '${still}'`);
    for (let i = 0; i < 4; i++) await key('+'); await key('ArrowLeft'); await key('ArrowUp'); assert.ok(await ev('V.x > 0 && V.y > 0')); await key('0'); await key('Escape'); assert.equal(await ev('stage.hidden'), true);
    await ev('target(true)'); await until('S.scanner.auto'); await click('#project'); await until('!S.scanner.auto'); await click('#sPen'); await key(' '); const held = await shown('#sHold'); await ev('leave()'); await until('S.scanner.auto'); await ev('target(false)'); await until('!S.scanner.auto'); await wait(500); await until(idle);
    assert.equal(held, true, 'Space pressed the button clicked last instead of freezing the picture');
    // A page that is to be taken again still is after a look at the projector.
    await click(pg(1)); const id = await ev('cur'); await click('#vRe'); await until(`S.scanner.retake === '${id}'`); await click('#project'); await until('!stage.hidden'); await wait(200); await ev('leave()'); await wait(300); assert.equal(await ev('S.scanner.retake'), id); assert.equal(await shown('#armed'), true); await key('Escape'); await until('!S.scanner.retake');
  });
  await test('books are named, started and opened', async () => {
    await click('#title'); await ev('$("title").select()'); await send('Input.insertText', { text: 'First book' }); const had = await total(); await key('Enter'); await until('S.book.title === "First book"'); assert.equal(await ev('document.activeElement.id'), 'shoot'); await wait(200); assert.equal(await ev('S.scanner.taking'), false); assert.equal(await total(), had);
    await key('z', mod); await until('S.book.title !== "First book"'); await key('z', mod + 8); await until('S.book.title === "First book"');
    await click('#freshBook'); await until('S.books.length === 2 && !S.book.shots.length'); await undo(); await until('S.books.length === 1 && S.book.title === "First book"');
    // With a photo on its way it stays. Step by step it goes, and comes back as it was.
    await click('#freshBook'); await until('S.books.length === 2 && !S.book.shots.length'); const made = await ev('bookId'); await ev('(shoot(), $("undo").click(), 1)'); await until(`S.book?.shots.length === 1 && ${idle}`); await until('/^There are pages in this book/.test($("toastMsg").textContent)'); assert.equal(await ev('bookId'), made); errors.splice(0, Infinity, ...errors.filter(e => !/\/trash$/.test(e))); await shoot(); const two = await ev('S.book.shots.map(s => s.id).join()');
    await ev('(takeBack(), takeBack(), takeBack(), 1)'); await until('S.books.length === 1 && S.book.title === "First book"'); await ev('(takeForth(), takeForth(), takeForth(), 1)'); await until(`bookId === '${made}' && S.book.shots.map(s => s.id).join() === '${two}' && ${idle}`); await ev('(takeBack(), takeBack(), takeBack(), 1)'); await until('S.books.length === 1 && S.book.title === "First book"');
    await click('#freshBook'); await until('S.books.length === 2 && !S.book.shots.length'); await shoot(); assert.equal(await total(), 2); await click('#booksBtn'); await picture('books'); await click('#bookList li:nth-child(1) .icon'); assert.equal(await shown('.acts'), true); await click('(() => [...document.querySelectorAll("#bookList .open")].find(b => b.innerText.includes("First book")))()'); await until('S.book.title === "First book"'); await until('scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 2');
  });
  await test('a title is never lost, and a book thrown away comes back', async () => {
    await click('#title'); await ev('$("title").select()'); await key('Delete'); await key('Enter'); assert.equal(await ev('$("title").value'), 'First book'); const id = await ev('bookId'), n = await total(), k = await ev('S.books.length');
    await click('#booksBtn'); await click('(() => [...document.querySelectorAll("#bookList li")].find(b => b.innerText.includes("First book")).querySelector(".icon"))()'); await click('.acts button:last-child'); await until(`S.books.length === ${k - 1} && !S.book && !S.scanner.book`); await key('Escape'); await picture('no-book'); await key('z', mod); await until(`bookId === '${id}' && total === ${n}`);
  });
  await test('a book on its way to the Trash is in the list, and a click beside a button closes nothing', async () => {
    const id = await ev('bookId'), n = await total(); await click('#booksBtn'); await click('(() => [...document.querySelectorAll("#bookList li")].find(b => b.innerText.includes("First book")).querySelector(".icon"))()'); const k = await ev('S.binned.length'); await click('.acts button:last-child'); await until(`S.binned.length === ${k + 1} && !S.book`); await ev('undone.length = 0'); await picture('binned');
    const [x, y, w] = await ev('(r => [r.left, r.top, r.width])($("books").getBoundingClientRect())'); for (const at of [[x + 6, y + 6], [x + w / 2, y + 8]]) { await mouse('mousePressed', at); await mouse('mouseReleased', at); } assert.equal(await ev('$("books").open'), true);
    await click('(() => [...document.querySelectorAll("#bookList li")].find(b => b.innerText.includes("“First book” goes to the Trash")).querySelector("button"))()'); await until(`S.binned.length === ${k}`); assert.equal(await text('#toastMsg'), 'Put back: “First book”.'); await click('(() => [...document.querySelectorAll("#bookList .open")].find(b => b.innerText.includes("First book")))()'); await until(`bookId === '${id}' && total === ${n}`);
    await click('#booksBtn'); await mouse('mousePressed', [x - 20, y + 20]); await mouse('mouseReleased', [x - 20, y + 20]); await until('!$("books").open');
  });
  await test('photos of other kinds are imported, other files are named', async () => {
    const n = await ev('S.book.shots.length'); await ev('(async () => { const c = Object.assign(document.createElement("canvas"), { width: 900, height: 700 }), g = c.getContext("2d"); g.fillRect(0, 0, 900, 700); g.fillStyle = "#fff"; g.fillRect(150, 80, 600, 540); const png = await new Promise(f => c.toBlob(f, "image/png")); await importFiles([new File([png], "a.png", { type: "image/png" }), new File(["x"], "b.txt", { type: "text/plain" }), new File(["x"], "c.jpg", { type: "image/jpeg" })]); })()');
    assert.deepEqual((await text('#toastMsg')).split('\n'), ['Imported 1 photo.', '1 file is no photo and was skipped.', 'c.jpg: The photo is damaged and cannot be read.']); await until(`S.book.shots.length === ${n + 1} && ${idle}`); assert.equal(await ev('S.book.shots.at(-1).status'), 'done'); errors.splice(0, Infinity, ...errors.filter(e => !/\/import$/.test(e))); // c.jpg, as it should
  });
  await test('photos from files go where the next one goes, and those that failed are told', async () => {
    const ids = await ev('S.book.shots.map(s => s.id)'); await ev('window.good = async w => { const c = Object.assign(document.createElement("canvas"), { width: 900, height: 700 }), g = c.getContext("2d"); g.fillRect(0, 0, 900, 700); if (w) { g.fillStyle = "#fff"; g.fillRect(150, 80, w, 540); } return new File([await new Promise(f => c.toBlob(f, "image/jpeg"))], (w || "none") + ".jpg", { type: "image/jpeg" }); }, 1');
    await click(pg(3)); await click('#vIns'); await until('S.scanner.before'); const before = await ev('S.scanner.before'), at = ids.indexOf(before); await ev('(async () => importFiles([await good(600), await good(590)]))()'); await until(`S.book.shots.length === ${ids.length + 2} && ${idle}`); const now = await ev('S.book.shots.map(s => s.id)'); assert.deepEqual([...now.slice(0, at), ...now.slice(at + 2)], ids); await until('/^Put in: /.test($("armedMsg").textContent)'); await key('Escape'); await until('$("armed").hidden');
    await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${ids}'`); await key('z', mod + 8); await until(`S.book.shots.map(s => s.id).join() === '${now}'`); await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${ids}' && ${idle}`);
    await ev('(async () => importFiles([await good(600), await good(0)]))()'); await until('/^Imported 1 photo.\\n1 photo failed: none.jpg$/.test($("toastMsg").textContent)'); await picture('import-failed'); await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${ids}' && ${idle}`);
  });
  await test('jumps in the printed page numbers are pointed out', async () => {
    const key3 = await ev('list[4].key'); await ev(`(() => { const real = api; api = async (p, b) => { const r = await real(p, b); if (p.startsWith('state')) r.gaps = [{ page: '${key3}', from: 7, to: 16 }]; return r; }; })()`); await ev('refresh()'); assert.match(await text(`[data-key="${key3}"] .cap`), /Page numbers jump: 7 → 16/); assert.match(await text('#warnMsg'), /to check/); await picture('gap'); await click(`(document.querySelector('[data-key="${key3}"]'))`); assert.match(await text('#vCaps'), /jump from 7 to 16/); await click('#vCaps > div:nth-child(1) button:nth-of-type(1)'); await until('list[4].p.fine'); await key('Escape');
  });
  await test('dropped photos are added in the order of their names, and move to a book that is there', async () => {
    const from = await ev('bookId'), had = await total(), n = await ev('S.books.length'), old = await ev('S.book.shots.map(s => s.id)');
    await click('#freshBook'); await until(`S.books.length === ${n + 1} && !S.book.shots.length`); const made = await ev('bookId');
    const sizes = await ev(`(async () => {
      let a, b, d = new DataTransfer(); const file = (b, name, type) => d.items.add(new File([b], name, { type }));
      for (const s of ${JSON.stringify(old)}) { b = await (await fetch('/raw/${from}/' + s)).blob(); a ||= b; if (a.size !== b.size) break; } // two that can be told apart
      file(b, 'page 10.jpg', 'image/jpeg'); file('no photo', 'notes.txt', 'text/plain'); file(a, 'page 2.jpg', 'image/jpeg');
      dispatchEvent(new DragEvent('drop', { dataTransfer: d, cancelable: true })); return [a.size, b.size];
    })()`);
    assert.notEqual(sizes[0], sizes[1]); await until(`!importing && S.book.shots.length === 2 && ${idle}`, 180000); assert.match(await text('#toastMsg'), /^Imported 2 photos\.\n1 file is no photo and was skipped\.$/);
    assert.deepEqual(await ev('Promise.all(S.book.shots.map(async s => (await (await fetch(`/raw/${bookId}/${s.id}`)).blob()).size))'), sizes);
    await ev('(undone.pop(), 1)'); await key('z', mod); await until('/^There are pages in this book/.test($("toastMsg").textContent)'); assert.equal(await ev('bookId'), made); assert.equal(await ev('S.book.shots.length'), 2); errors.splice(0, Infinity, ...errors.filter(e => !/\/trash$/.test(e))); // as it should
    const [one, two] = await ev('S.book.shots.map(s => s.id)'); await click(pg(3) + '.querySelector(".tick")'); await click('#pMove');
    await click(`(() => [...document.querySelectorAll("#moveList .open")].find(b => b.innerText.includes("First book")))()`); await until(`S.book.shots.map(s => s.id).join() === '${one}'`);
    // The trash of this computer is not for tests: only what would be asked for is looked at.
    await ev(`openBook('${from}')`); await until(`S.book.id === '${from}'`); await ev('(() => { const f = fetch; window.asked = []; window.fetch = (u, o) => /trash$/.test(u) ? (window.asked.push(u), Promise.resolve(new Response("{}"))) : f(u, o); window.fetchAgain = () => { window.fetch = f; }; })()');
    await click('#booksBtn'); const row = `[...document.querySelectorAll("#bookList li")][S.books.findIndex(b => b.id === '${made}')]`; await click(`(${row}.querySelector(".icon:last-child"))`); await click(`([...${row}.querySelectorAll(".acts button")].at(-1))`);
    await until('window.asked.length'); assert.deepEqual(await ev('window.asked'), [`/api/books/${made}/trash`]); await ev('fetchAgain()'); await key('Escape');
    await until(`S.book.id === '${from}' && total === ${had + 2} && S.book.shots.at(-1).id === '${two}' && ${idle}`);
  });
  // The interface does one thing after the other. What each was about must not change while it waits.
  const all3 = () => ev('S.book.shots.map(s => s.id)'), tick = id => `.pg[data-key="${id}/0"] .tick`, slowly = ms => ev(`(() => { const real = api; api = async (p, b) => { if (/options$/.test(p)) await new Promise(f => setTimeout(f, ${ms})); return real(p, b); }; window.apiAgain = () => { api = real; }; })()`);
  const back = async (n, more = 0) => { for (; n; n--) { await key('z', mod + more); await ev('queue.then(() => refresh()).then(() => 1)'); } await until(idle); };
  await test('what is meant is settled at the click, whatever is looked at by then', async () => {
    const ids = await all3(), here = await ev('bookId'), other = await ev('S.books.find(b => b.id !== bookId).id'), swap = await ev('S.book.options.swapLR'); await slowly(500);
    await key('a', mod); await click('#pLook'); await click('#lColor [data-v=gray]'); await key('Escape'); await key('Escape'); await click(tick(ids[2])); await key('Delete'); await key('Escape'); await click(tick(ids[0]));
    await until(`!S.book.shots.some(s => s.id === '${ids[2]}')`); await until(idle); assert.deepEqual(await all3(), ids.filter((_, i) => i !== 2)); await key('Escape'); await back(2); assert.deepEqual(await all3(), ids);
    // The same for the book
    const theirs = await ev(`fetch('/api/state?book=${other}').then(r => r.json()).then(s => s.book.options.swapLR)`); await click('#optsBtn'); await click('[data-opt=swapLR]'); await key('Escape'); await ev(`(openBook('${other}'), 1)`); await until(`bookId === '${other}' && S.book?.id === bookId`); await ev('queue.then(() => refresh())'); await wait(100);
    assert.equal(await ev('S.book.options.swapLR'), theirs); await ev(`openBook('${here}')`); await until(`S.book?.id === '${here}' && ${idle}`); assert.equal(await ev('S.book.options.swapLR'), !swap); await back(1); assert.equal(await ev('S.book.options.swapLR'), swap); await ev('(apiAgain(), 1)');
  });
  await test('a photo taken while files come in is a step of its own', async () => {
    const ids = await all3(); await ev('(async () => importFiles(await Promise.all([600, 590, 580, 570, 560].map(good))))().then(() => 1)&&1'); await key(' '); await until(`S.book.shots.length === ${ids.length + 6} && !importing && ${idle}`); const now = await all3(); await ev('queue');
    await back(2); assert.deepEqual(await all3(), ids); await back(2, 8); assert.deepEqual(await all3(), now); await back(2); assert.deepEqual(await all3(), ids);
  });
  await test('a page removed after a move stays where it can be brought back', async () => {
    const ids = await all3(), here = await ev('bookId'), n = await ev('S.books.length'); await click(tick(ids[1])); await click(tick(ids[2])); await click('#pMove'); await click('#moveTitle'); await send('Input.insertText', { text: 'Moved' }); await key('Enter'); await until(`S.books.length === ${n + 1}`); await until('!$("mover").open');
    const there = await ev('S.books.find(b => b.title === "Moved").id'); await ev(`openBook('${there}')`); await until(`S.book?.id === '${there}' && ${idle}`); await click(tick(ids[1])); await key('Delete'); await until('S.book.shots.length === 1'); await ev(`openBook('${here}')`); await until(`S.book?.id === '${here}'`);
    await key('z', mod); await until(`S.book.shots.length === ${ids.length - 1}`); await until('/Not all of them/.test($("toastMsg").textContent)'); assert.deepEqual(await all3(), ids.filter((_, i) => i !== 1)); assert.equal(await ev(`S.books.some(b => b.id === '${there}')`), true);
    await ev(`openBook('${there}')`); await until(`S.book?.id === '${there}'`); await key('z', mod); await until('S.book.shots.length === 1'); await click(tick(ids[1])); await click('#pMove'); await click(`#moveList li:nth-child(${1 + await ev(`S.books.filter(b => b.id !== bookId).findIndex(b => b.id === '${here}')`)}) .open`); await until('!$("mover").open'); await ev(`openBook('${here}')`); await until(`S.book?.id === '${here}' && S.book.shots.length === ${ids.length} && ${idle}`);
    await ev(`api('books/${there}/trash', {}).then(() => refresh())`); await until(`S.books.length === ${n}`); errors.splice(0, Infinity, ...errors.filter(e => !/\/trash$/.test(e))); // it could not go, as it should
  });
  await test('a double click removes one page, and Esc right after Space loses no photo', async () => {
    const ids = await all3(); await click('.pg[data-key="' + ids[1] + '/0"]'); await until('$("viewer").open'); await click('#vDel'); await click('#vDel'); await wait(300); assert.equal((await all3()).length, ids.length - 1); await key('Escape'); await undo(); assert.deepEqual((await all3()).sort(), [...ids].sort()); const now = await all3();
    await click('.pg[data-key="' + now[1] + '/0"]'); await key('r'); await until('S.scanner.retake'); await key(' '); await key('Escape'); await until(`S.book.shots[1].id !== '${now[1]}' && ${idle}`); assert.equal((await all3()).length, now.length); assert.equal(await ev('S.scanner.retake'), ''); await undo(); assert.deepEqual(await all3(), now); await ev('(over(), 1)'); await until('$("armed").hidden');
  });
  await test('without the scanner the pages take the whole width', async () => { await click('#unplug'); await until('S.scanner.status === "off"'); assert.equal(await shown('#scan'), false); assert.equal(await shown('#connect'), true); assert.equal(await ev('$("export").classList.contains("primary")'), true); await picture('library'); });
  await test('a message stands in front of an open dialog, and its undo works there', async () => {
    const n = await total(); await click(pg(1) + '.querySelector(".tick")'); await click('#pMove'); assert.equal(await ev('$("moveGo").disabled'), true);
    await ev('$("moveAfter").focus()'); await send('Input.insertText', { text: '1' }); await click('#moveGo'); assert.match(await text('#moveNote'), /^Page 1 is one of those/); await until('$("say").textContent === $("moveNote").textContent && $("say").parentNode === $("mover")'); await picture('refused-move');
    await ev('$("moveAfter").select()'); await send('Input.insertText', { text: '9999' }); await click('#moveGo'); await until('$("moveNote").textContent === "There is no page 9999."'); await key('Escape');
    await click('#pHide'); await until(`total === ${n - 1}`); await click('#booksBtn'); assert.equal(await ev('$("toast").parentNode === $("books")'), true); await click('#undo'); await until(`total === ${n}`); assert.equal(await ev('$("books").open'), true); await key('Escape');
  });
  await test('small and dark windows hold everything', async () => {
    const over = () => ev('[...document.querySelectorAll("header > *, #controls > *, #more > *, #tools > *")].filter(e => e.checkVisibility() && e.getBoundingClientRect().right > innerWidth + 1).map(e => e.id || e.className).join()');
    await look(900, 640, true); await picture('small-dark'); assert.equal(await over(), ''); await click(pg(1)); await look(680, 430, true); await key('c'); await wait(300); await picture('tiny-viewer'); assert.equal(await ev('wrap.clientHeight >= innerHeight / 2'), true); await ev('$("vDel").scrollIntoView()'); assert.equal(await ev('(r => r.bottom <= innerHeight + 1 && r.top >= 0)($("vDel").getBoundingClientRect())'), true); await key('Escape'); await look(900, 640, true); await click('#connect'); await until('frames'); await picture('small-scan'); assert.equal(await over(), ''); assert.equal(await ev('(r => r.height > 150)($("view").getBoundingClientRect())'), true);
  });
  for (const l of ['zh-Hant', 'zh-Hans']) await test('everything is shown in ' + l, async () => {
    await look(1360, 860, l === 'zh-Hans'); await ev(`keep('lang', '${l}')`); await send('Page.reload'); await until(`typeof S === "object" && S && lang === '${l}' && list.length`); await until('frames');
    const english = () => ev('[...document.querySelectorAll("button,label,p,h2,h3,span,strong,legend,[aria-label],[placeholder]")].filter(e => e.checkVisibility() && !e.closest(".open,#title,#lang")).flatMap(e => [...[...e.childNodes].filter(c => c.nodeType === 3).map(c => c.data), e.getAttribute("aria-label") || "", e.getAttribute("placeholder") || ""]).filter(s => /[a-z]{3,}/i.test(s.replace(/PDF|JPEG|Finder|macOS|First book|Second book|USB|Esc/g, ""))).join(" | ")');
    assert.equal(await english(), ''); await picture(l); await click(pg(1)); assert.equal(await english(), ''); await picture(l + '-viewer'); await key('Escape'); await click('#optsBtn'); assert.equal(await english(), ''); await key('Escape'); await click('#export'); assert.equal(await english(), ''); await picture(l + '-export'); await key('Escape'); await click('#gear'); await click('#prefs summary'); assert.equal(await english(), ''); await picture(l + '-keys'); await key('Escape');
  });
  await test('another language is gone on with, and Space works what a screen reader has reached', async () => {
    await ev('($("lang").value = "en", $("lang").onchange({ target: $("lang") }), 1)'); await until('typeof S === "object" && S && lang === "en" && list.length'); await until('document.activeElement.id === "gear" && $("say").textContent.includes("Language: English")');
    await ev('($("booksBtn").focus(), 1)'); const n = await ev('S.book.shots.length'); await key(' '); await until('$("books").open'); await key('Escape'); assert.equal(await ev('S.book.shots.length'), n); await until('frames'); await key('Escape'); await until('document.activeElement.id === "shoot"');
  });
  await test('in a narrow window nothing scrolls away by itself', async () => {
    await look(800, 900); await ev('document.scrollingElement.scrollTop = 0'); await shoot(); assert.equal(await ev('document.scrollingElement.scrollTop'), 0); assert.equal(await shown('#pill'), true); assert.equal(await ev('(r => r.bottom <= innerHeight)($("pill").getBoundingClientRect())'), true); await picture('narrow'); await click('#pill'); await until('document.scrollingElement.scrollTop > 100'); await click(pg(await total()) + '.querySelector(".tick")'); await ev('document.scrollingElement.scrollTop = 300'); assert.equal(await ev('(r => r.bottom <= innerHeight)($("picked").getBoundingClientRect())'), true); await picture('narrow-selected'); await key('Escape'); await look(1360, 860);
  });
  await test('nothing went wrong unseen', async () => assert.deepEqual(errors, []));
  await test('an app that has ended is not mistaken for one that works', async () => { kids[0].removeAllListeners('exit'); clear(); kids[0].kill(); await until('!$("dead").hidden', 15000); await picture('dead'); });
} catch (e) { failed++; console.log('FAIL ' + e.message); }
await end();
console.log(failed ? `${failed} failed` : 'all passed'); process.exit(failed ? 1 : 0);
