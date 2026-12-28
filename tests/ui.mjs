// Drives the whole interface in a real browser against the app with a simulated scanner:
//   node tests/ui.mjs target/release/flatspread demo [folder for pictures]
// Needs Node 22 and Chrome or Chromium, nothing else. CHROME names the browser if it is not found.
// ONLY='connecting|first capture|jump' runs the tests with these names, for work on one of them.
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import assert from 'node:assert/strict';
import { begin, clear, click, end, errors, ev, idle, key, kids, lib, look, mod, mouse, odd, place, press2, reload, send, shown, text, twice, until, wait } from './browser.mjs';

const [app, demo, pictures] = process.argv.slice(2).map(p => resolve(p)); let failed = 0;
let shots = 0;
// Whatever a picture is taken of, one can read there what one writes.
const picture = async name => {
  assert.deepEqual(await ev('[...document.querySelectorAll("input:not([type]),input[type=text],input[type=number]")].filter(e => e.checkVisibility() && e.clientWidth < 60 && (getComputedStyle(e).fieldSizing !== "content" || e.scrollWidth > e.clientWidth)).map(e => e.id)'), [], 'no room to write: ' + name); assert.deepEqual(await odd(), [], name);
  if (!pictures) return; mkdirSync(pictures, { recursive: true }); const r = await send('Page.captureScreenshot', { format: 'png' }); writeFileSync(join(pictures, `${String(++shots).padStart(2, '0')}-${name}.png`), Buffer.from(r.data, 'base64')); };
async function test(name, f) { // each builds on the one before
  if (process.env.ONLY && !new RegExp(process.env.ONLY).test(name)) return;
  const t = Date.now();
  try { await f(); console.log(`ok   ${name} (${Date.now() - t} ms)`); } catch (e) { failed++; console.log(`FAIL ${name}\n     ${e.message}`); await picture('fail').catch(() => {}); await ev('(window.honest?.(), window.real && (api = real), all("dialog[open]").forEach(d => d.close()), stage.hidden || leave(), all(".pop").forEach(p => p.hidden = true), document.activeElement.blur(), keyed = false, clear(), target(false))').catch(() => {}); } // the next one starts afresh
}
const total = () => ev('total');
// Nothing open, nothing selected, nothing on its way
const calm = async () => { for (let i = 0; i < 6 && await ev(`!!document.querySelector('dialog[open],.pop:not([hidden])') || sel.size > 0 || picking`); i++) { await key('Escape'); await wait(60); } await until('!looking'); await ev('(hush(), 1)'); await until(idle); };
const shoot = async () => { const k = await ev('S.book ? S.book.shots.length : 0'); await key(' '); await until(`S.book?.shots.length === ${k + 1} && ${idle}`); };
// Photos to import: a white page of that width on a dark desk, or nothing on it
const goods = () => ev('window.good = async w => { const c = Object.assign(document.createElement("canvas"), { width: 1800, height: 1400 }), g = c.getContext("2d"); g.scale(2, 2); g.fillRect(0, 0, 900, 700); if (w) { g.fillStyle = "#fff"; g.fillRect(150, 80, w, 540); } return new File([await new Promise(f => c.toBlob(f, "image/jpeg"))], (w || "none") + ".jpg", { type: "image/jpeg" }); }, 1');
// What the app finds wrong with pages, by their key: any of the marks, or gap: [from, to]. What is
// said to be fine, the app itself keeps.
const wrong = marks => ev(`(() => { if (!window.marked) { const real = api; api = async (p, x) => { const r = await real(p, x); if (p.startsWith('state') && r.book) { r.gaps = []; for (const s of r.book.shots) s.pages.forEach((p, i) => {
  const { gap, ...m } = marked[s.id + '/' + i] || {}, fine = s.fine || [], step = gap?.join('>'); Object.assign(p, { blurred: false, covered: false, glare: false, cut: false, torn: false, tiny: false }, m);
  p.fine = Object.keys(m).length > 0 && Object.keys(m).every(k => (p.side === 'S' ? ['L', 'R'] : [p.side]).every(h => fine.includes(h + ' ' + k))); if (gap && !fine.includes(step)) r.gaps.push({ page: s.id + '/' + i, from: gap[0], to: gap[1], steps: [s.id + '/' + step] });
}); } return r; }; window.honest = () => { api = real; delete window.marked; return refresh(); }; } window.marked = ${JSON.stringify(marks)}; return refresh(); })()`), honest = () => ev('window.honest?.()');
const pg = no => `(list => $('grid').querySelector('[data-key="' + list.find(x => x.no === ${no}).key + '"]'))(list)`;
const tickOf = page => `${page}.closest('.shot').querySelector('.tick')`; // one for all pages of a photo
const undo = async () => { if (await shown('#undo')) await click('#undo'); else await key('z', mod); // on a slow machine the message may be gone by now
  await until(idle); await wait(250); };

try {
  await begin(app, demo);

  await test('an empty library explains the first steps', async () => {
    assert.match(await text('#empty h2'), /first book/); assert.equal(await ev('document.querySelectorAll("#empty li").length'), 3); assert.equal(await shown('#scan'), false); await picture('empty');
  });
  await test('connecting shows the live picture', async () => { await click('#empty button'); await until('frames'); assert.equal(await shown('#preview'), true); await click('#lit'); await until('S.scanner.light === 1'); await click('#dim'); await until('S.scanner.light === 0'); assert.equal(await shown('#connect'), false); assert.match(await text('#shot'), /Press Space/); await picture('ready'); });
  await test('the first capture starts a book by itself', async () => { await shoot(); assert.equal(await total(), 2); assert.equal(await text('#total'), '2 pages'); assert.match(await text('#lastName'), /pages 1–2/); });
  await test('the number of the new pages appears large', async () => { await key(' '); await until('/^✓ 3–4/.test($("shot").textContent) && !$("shot").hidden'); await picture('captured'); await until(idle); });
  await test('new pages scroll into view by themselves', async () => { while (await total() < 18) await shoot(); assert.equal(await total(), 18); await until('scroller.scrollHeight > scroller.clientHeight + 200'); await until('scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 2'); await picture('scanning'); });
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
    await click(tickOf(pg(2))); await click(pg(5), 8); assert.equal(await text('#pickedN'), '6 selected'); await click(pg(5)); assert.equal(await text('#pickedN'), '4 selected'); await picture('selected');
    await key('a', mod); assert.equal(await ev('picks().length === total && sel.size === S.book.shots.length'), true); await key('Escape'); assert.equal(await shown('#picked'), false);
  });
  await test('several pages are selected and removed by plain clicks', async () => {
    const all = await total(); await ev('scroller.scrollTop = 0'); await click('#pick'); assert.equal(await text('#pickedN'), 'Click the pages you want, or draw a frame around them'); assert.equal(await ev('[$("pDel"), $("pMove"), $("pExport"), $("pHide")].every(b => b.disabled)'), true); await picture('picking');
    for (const n of [1, 6, 4, 6]) await click(pg(n)); assert.equal(await text('#pickedN'), '4 selected'); assert.equal(await ev('$("viewer").open'), false);
    await click('#pDel'); await until(`total === ${all - 4}`); assert.equal(await shown('#picked'), false); await undo(); await until(`total === ${all}`);
    await click('#pick'); await click('#pAll'); assert.equal(await ev('sel.size === S.book.shots.length'), true); await click(pg(1)); assert.equal(await ev('sel.size === S.book.shots.length - 1'), true); await click('#pick'); assert.equal(await shown('#picked'), false);
    // Either page stands for the photo; whoever takes the last one back goes on selecting.
    await click(tickOf(pg(1))); assert.equal(await text('#pickedN'), 'Selected: pages 1–2'); await click(pg(2)); assert.deepEqual(await ev('[sel.size, picking, $("viewer").open]'), [0, true, false]); await click(pg(4)); assert.equal(await text('#pickedN'), 'Selected: pages 3–4'); await key('Escape');
    await click('#pick'); await key('Escape'); assert.equal(await shown('#picked'), false); await click(pg(1)); await until('$("viewer").open'); await key('Escape'); await until('!$("viewer").open');
  });
  await test('a frame drawn from an empty place selects, and a click there ends that', async () => {
    const at = async (k, dx, dy) => ev(`(r => [r.left + ${dx}, r.top + ${dy}])(document.querySelector('[data-key="' + list[${k}].key + '"]').firstChild.getBoundingClientRect())`), n = await ev('S.book.shots.length'), keys = () => ev('list.map((x, i) => sel.has(x.s.id) ? i + 1 : 0).filter(Boolean)');
    await ev('(scroller.scrollTop = 0, 1)'); await wait(100); const drag = async (a, b, modifiers = 0, stay) => { await mouse('mousePressed', a, { modifiers }); for (const f of [.3, .7, 1]) await mouse('mouseMoved', a.map((v, i) => v + (b[i] - v) * f), { modifiers }); if (!stay) await mouse('mouseReleased', b, { modifiers }); };
    // From the gap behind pages 1 and 2 over 3 and 4; back again they are not selected any more
    const from = await at(2, -12, 4), to = await at(3, 40, 60); await drag(from, to, 0, true); assert.deepEqual(await keys(), [3, 4]); assert.equal(await shown('#band'), true); await picture('band'); await mouse('mouseMoved', [from[0] + 6, from[1]]); assert.deepEqual(await keys(), []); await mouse('mouseReleased', [from[0] + 6, from[1]]); assert.equal(await shown('#band'), false);
    await drag(from, to); assert.deepEqual(await keys(), [3, 4]); assert.equal(await ev('$("viewer").open'), false);
    // Shift adds, the command key turns over, without either it begins anew, and Esc gives back what was selected.
    const left = await at(0, -8, 4), one = await at(0, 30, 60); await drag(left, one, 8); assert.deepEqual(await keys(), [1, 2, 3, 4]); await drag(left, one, 4); assert.deepEqual(await keys(), [3, 4]); await drag(left, one); assert.deepEqual(await keys(), [1, 2]);
    await drag(from, to, 0, true); assert.deepEqual(await keys(), [3, 4]); await key('Escape'); assert.deepEqual(await keys(), [1, 2]); await mouse('mouseReleased', to); assert.deepEqual(await keys(), [1, 2]);
    // A click that just misses a photo is meant for it.
    const miss = await at(2, -5, 40); for (const want of [[1, 2, 3, 4], [1, 2]]) { await mouse('mousePressed', miss); await mouse('mouseReleased', miss); assert.deepEqual(await keys(), want); await wait(450); }
    // At the edge the pages move along.
    const end = await ev('(r => [r.right - 40, r.bottom - 3])(scroller.getBoundingClientRect())'); await drag(left, end, 0, true); await mouse('mouseMoved', await ev('(r => [r.right - 40, r.bottom - 3])(scroller.getBoundingClientRect())')); /* the bar below is as high as what it says */ await until('scroller.scrollTop > 60 && sel.size > 4'); await mouse('mouseReleased', end); assert.equal(await ev('scroller.scrollTop > 60'), true); const many = await keys(); assert.equal(many[0], 1);
    // A click beside the pages ends it, and a long selection can be had back.
    await ev('(scroller.scrollTop = 0, 1)'); await wait(100); const beside = await at(2, -12, 40); await mouse('mousePressed', beside); await mouse('mouseReleased', beside); assert.deepEqual(await keys(), []); assert.equal(await shown('#picked'), false); await click('#undo'); assert.deepEqual(await keys(), many); await key('Escape'); assert.equal(await ev('S.book.shots.length'), n);
  });
  await test('only the selected pages are exported', async () => {
    await until(idle, 120000); // pages still in progress are not exported
    await click(tickOf(pg(2))); await click(pg(4), 8); await click('#pExport'); assert.equal(await ev('$("exportForm").which.value'), 'picked'); await picture('export'); await click('#exGo'); await until('!$("exDone").hidden', 60000);
    assert.match(await text('#exFacts'), /^4 pages/); assert.match(await text('#exFile'), /p1-4\.pdf$/); await picture('exported'); await click('#exporter .shut'); assert.equal(readdirSync(join(lib, 'exports')).filter(f => f.endsWith('.pdf')).length, 1);
  });
  await test('the export button takes the whole book when nothing is selected', async () => { await key('Escape'); await click('#export'); assert.equal(await ev('$("exportForm").which.value'), 'all'); await click('input[value=small]'); await click('#exGo'); await until('!$("exDone").hidden', 90000); assert.equal(await ev('parseInt($("exFacts").textContent) === total'), true); await key('Escape'); });
  await test('leaving out, removing and moving can be undone', async () => {
    const all = await total(), ids = await ev('S.book.shots.map(s => s.id).join()');
    await click(tickOf(pg(2))); await click('#pHide'); await until(`total === ${all - 2}`); await undo(); await until(`total === ${all}`);
    await click(tickOf(pg(1))); assert.deepEqual(await ev('[$("pickedN").textContent, $("pDel").textContent, $("pMove").textContent, cards.get(list[1].s.id).ariaSelected]'), ['Selected: pages 1–2', 'Remove', 'Move…', 'true']); await picture('one-photo'); await click('#pDel'); await until(`total === ${all - 2}`); await undo(); await until(`total === ${all}`);
    await click(tickOf(pg(3))); await click(pg(6), 8); await click('#pMove'); await picture('move'); await ev('$("moveTitle").value = "Second book"'); await click('#moveNew button'); await until(`total === ${all - 4}`); await until('/4 pages to “Second book”/.test($("toastMsg").textContent)'); assert.equal(await ev('S.books.length'), 2);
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
    await click(tickOf(pg(1))); await click(pg(9), 8); assert.equal(await ev('sel.size'), 5); await click(pg(4), 8); assert.equal(await ev('sel.size'), 2); await key('ArrowLeft', 8); assert.equal(await ev('sel.size'), 1);
    const [tile, bar] = await ev('[cards.get(focusKey), $("picked")].map(e => e.getBoundingClientRect().toJSON())'); assert.ok(tile.bottom <= bar.top + 30); await key('Escape');
  });
  await test('pages left out stay out of an export of selected ones', async () => {
    // One page alone is left out where it lies.
    await click(pg(2) + '.querySelector(".leave")'); await until('list[1].p.hidden'); assert.equal(await ev('list[0].p.hidden || $("viewer").open || sel.size > 0'), false); await picture('left-out');
    await click(tickOf(pg(1))); assert.equal(await text('#pickedN'), '2 selected, 1 of them left out of the export'); assert.deepEqual([await shown('#pHide'), await shown('#pShow')], [true, true]); await click('#pExport'); assert.match(await text('#exPicked'), /selected 1 page \(1 more left out of the export\)$/); await click('input[value=pictures]'); await click('#exName'); await send('Input.insertText', { text: 'two: words' }); await click('#exGo'); await until('!$("exDone").hidden', 60000);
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
    await ev('(S.exporting = undefined, letGo(), 1)'); await until('!$("exDone").hidden'); await until('!S.exporting && S.exported'); await wait(300); assert.equal(await shown('#toast'), false); /* it is in the window already */ await key('Escape'); assert.equal(readdirSync(join(lib, 'exports')).length, n + 1);
    await begin('new Response(JSON.stringify({ error: "the export was stopped" }), { status: 409 })'); await click('#exStop'); await ev('(letGo(), 1)');
    await until('!$("exportForm").hidden && $("toastMsg").textContent === "The export was stopped."'); assert.equal(await shown('#exWrong'), false); await key('Escape');
  });
  await test('pages are moved behind a page by its number', async () => {
    const [a, b, c] = await ev('S.book.shots.slice(0, 3).map(s => s.id)'); await click(tickOf(pg(1))); await click('#pMove'); await send('Input.insertText', { text: '1' }); await key('Enter'); assert.match(await text('#moveNote'), /^Page 1 is one of those/); assert.equal(await ev('$("moveAfter").getAttribute("aria-invalid")'), 'true'); await send('Input.insertText', { text: '5' }); assert.match(await text('#moveNote'), /^Pages 5–6 are on one photo, so this goes after page 6/); await picture('move-after'); await click('#moveHere button'); await until(`S.book.shots.slice(0, 3).map(s => s.id).join() === '${[b, c, a]}'`); await undo(); await until(`S.book.shots[0].id === '${a}'`);
  });
  await test('the viewer stays where it is while a page is changed', async () => {
    await click(pg(4)); await until('$("viewer").open'); assert.match(await text('#vPos'), /^Pages 3–4 of/); await wait(300); await picture('viewer');
    await click('#vCaps > div:nth-child(2) button:first-child'); await until('$("vPos").textContent.startsWith("Page 3 of")'); await undo(); await until('$("vPos").textContent.startsWith("Pages 3–4")');
    await click('#vColor [data-v=bw]'); await until(`mine()[0].s.override?.color === 'bw' && ${idle}`); assert.match(await text('#vPos'), /^Pages 3–4/); assert.equal(await shown('#vOwn'), true); await click('#vOwn'); await until(`!mine()[0].s.override && ${idle}`);
  });
  await test('keys and mouse look around in the viewer', async () => {
    await key('c'); await until('photo && sheet.children.length === 3'); await wait(500); await picture('compare'); await key('c');
    await click('#vWrap'); await until('Z > 1'); const p = await place('#vWrap'), l = await ev('wrap.scrollLeft'); await mouse('mousePressed', p, { buttons: 1 }); await mouse('mouseMoved', [p[0] - 150, p[1]], { buttons: 1 }); await mouse('mouseReleased', [p[0] - 150, p[1]]); assert.equal(await ev('wrap.scrollLeft'), l + 150); assert.equal(await ev('Z > 1'), true); await picture('zoomed');
    await key(' '); assert.match(await text('#vPos'), /^Pages 5–6/); assert.equal(await ev('Z > 1'), true); await key('0'); await key('ArrowLeft'); assert.match(await text('#vPos'), /^Pages 3–4/); await key('Escape'); await until('!$("viewer").open'); await until('document.activeElement.dataset.id === list.find(x => x.no === 3).s.id');
  });
  await test('removing in the viewer goes on to the next pages, undo comes back', async () => { await click(pg(3)); const id = await ev('cur'); await key('Delete'); await until(`cur !== '${id}' && !S.book.shots.some(s => s.id === '${id}')`); await undo(); await until(`cur === '${id}' && $("vPos").textContent.startsWith("Pages 3–4")`); await key('Escape'); await until('!$("viewer").open'); });
  await test('buttons stay under the pointer while pages are worked on', async () => {
    await click(pg(3)); await until('$("viewer").open'); await ev('(window.b = $("vCaps").children[1].querySelector("button:first-child")).focus()'); await ev('(() => { for (let i = 0; i < 5; i++) { S = structuredClone(S); render(S); } })()'); assert.equal(await ev('b.isConnected && document.activeElement === b'), true); await click('#vCaps > div:nth-child(2) button:first-child'); await until('$("vPos").textContent.startsWith("Page 3 of")'); await undo(); await until('$("vPos").textContent.startsWith("Pages 3–4")');
  });
  await test('the viewer goes along when its photo is taken again', async () => {
    const id = await ev('cur'); await ev(`api('scanner/shoot', { book: bookId, replace: '${id}' })`); await until(`!S.book.shots.some(s => s.id === '${id}') && ${idle}`); assert.match(await text('#vPos'), /^Pages 3–4/); assert.equal(await ev(`S.book.shots.find(s => s.id === cur).under[0]`), id); await undo(); await until(`S.book.shots[1].id === '${id}' && ${idle}`); assert.match(await text('#vPos'), /^Pages 3–4/); await key('Escape');
  });
  await test('a forgotten page is put in where it belongs, and the next ones go to the end', async () => {
    const ids = await ev('S.book.shots.map(s => s.id)'), order = () => ev('S.book.shots.map(s => s.id)');
    await click(pg(5)); await click('#vIns'); await until('S.scanner.before'); assert.match(await text('#armedMsg'), /goes before pages 5–6/); assert.equal(await ev('$("armedPics").children.length'), 2); await picture('insert'); await key('Escape'); await until('!S.scanner.before && $("armed").hidden');
    await click(pg(5)); await click('#vIns'); await until('S.scanner.before'); await shoot(); assert.match(await text('#armedMsg'), /^Inserted: pages 5–6\. The next photo goes to the end of the book\.$/); assert.equal(await text('#disarm'), 'Done'); await picture('inserted'); await click('#another'); await until('S.scanner.before'); assert.match(await text('#armedMsg'), /before pages 7–8/); await shoot(); await click('#disarm'); await until('$("armed").hidden'); assert.ok(await ev(`visible(S.book.shots[2].id)`), 'the place that was mended is out of sight'); await shoot();
    const now = await order(); assert.deepEqual([...now.slice(0, 2), ...now.slice(4, -1)], ids); assert.ok(now[2] < now[3]); await key('z', mod); await until(`S.book.shots.length === ${ids.length + 2}`);
    await key('z', mod); await until(`S.book.shots.length === ${ids.length + 1}`); assert.match(await text('#toastMsg'), /^Undone: “Captured: pages 7–8”$/); assert.equal(await text('#undo'), 'Redo'); await click('#undo'); await until(`S.book.shots.length === ${ids.length + 2}`); await ev(`askRemove(${JSON.stringify(now.slice(2, 4))})()`); await until(`S.book.shots.length === ${ids.length}`);
    // Automatic capture waits until the book is back where it was.
    await ev('target(true)'); await until('S.scanner.auto'); await click(pg(5)); await until('!S.scanner.auto'); await click('#vIns'); await until('S.scanner.before && !S.scanner.auto'); await shoot(); assert.match(await text('#armedMsg'), /^Inserted: pages 5–6\. Go back/); await click('#disarm'); await until('S.scanner.auto && $("armed").hidden'); await ev('target(false)'); await until('!S.scanner.auto && !S.scanner.taking'); await until(idle);
    const more = (await order()).filter(i => !ids.includes(i)); await ev(`askRemove(${JSON.stringify(more)})()`); await until(`S.book.shots.map(s => s.id).join() === '${ids}'`);
    // Without the page that was named, the place is before the one after it.
    await click(pg(5)); await click('#vIns'); await until(`S.scanner.before === '${ids[2]}'`); await ev(`askRemove(['${ids[2]}'])()`); await until(`S.scanner.before === '${ids[3]}'`); assert.match(await text('#armedMsg'), /goes before pages 5–6/); await key('Escape'); await until('!S.scanner.before'); await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${ids}' && ${idle}`);
  });
  await test('automatic capture waits while pages are looked at', async () => {
    await ev('target(true)'); await until('S.scanner.auto'); await click(pg(3)); await until('!S.scanner.auto'); assert.match(await text('#vHold'), /is paused/); await until('!S.scanner.taking'); await wait(500); const n = await ev('S.book.shots.length'); await wait(900); assert.equal(await ev('S.book.shots.length'), n); assert.equal(await ev('wanted'), true);
    await key('Escape'); await until('S.scanner.auto'); await ev('target(false)'); await until('!S.scanner.auto && !S.scanner.taking'); await wait(500); await until(idle);
  });
  await test('a key held down removes one photo, not the book', async () => {
    const n = await ev('S.book.shots.length'); await click(pg(1)); await key('Delete', 0, 12); await until(`S.book.shots.length === ${n - 1}`); await wait(400); assert.equal(await ev('S.book.shots.length'), n - 1); await undo(); await until(`S.book.shots.length === ${n}`); await key('Escape');
  });
  await test('a retake waits for the page, replaces it and can be undone', async () => {
    await click(pg(3)); const id = await ev('cur'), n = await ev('S.book.shots.length'); await click('#vRe'); await until('S.scanner.retake'); assert.match(await text('#armedMsg'), /Retaking pages 3–4/); await picture('retake'); assert.match(await text('#disarm'), /^Cancel/); await key('Escape'); await until('!S.scanner.retake');
    await click(pg(3)); await click('#vRe'); await until('S.scanner.retake'); await key(' '); await until(`!S.scanner.retake && !S.book.shots.some(s => s.id === '${id}') && ${idle}`); assert.equal(await ev('S.book.shots.length'), n); assert.match(await text('#toastMsg'), /Retaken: pages 3–4/); assert.equal(await text('#lastName'), 'Retaken: pages 3–4'); await picture('retaken'); assert.equal(await shown('#armed'), false); await undo(); await until(`S.book.shots[1].id === '${id}' && ${idle}`); assert.match(await text('#lastName'), /^Last capture: pages/);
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
  await test('the wheel turns the pages in the viewer, one for each push', async () => {
    const at = () => ev('S.book.shots.findIndex(s => s.id === cur)'), n = await ev('S.book.shots.length'), notch = async (y, x = 0, modifiers = 0) => { await send('Input.dispatchMouseEvent', { type: 'mouseWheel', ...(([x, y]) => ({ x, y }))(await place('#vWrap')), deltaX: x, deltaY: y, modifiers }); };
    await click(pg(1)); assert.equal(await at(), 0); for (const k of [1, 2, 3]) { await notch(100); await until(`S.book.shots.findIndex(s => s.id === cur) === ${k}`); await wait(170); }
    await wait(250); await notch(-4); await until('S.book.shots.findIndex(s => s.id === cur) === 2'); await wait(300); await notch(0, 100); await wait(200); assert.equal(await at(), 3); await wait(200);
    // A touchpad sends many small steps: together they are one push, and a touch is none.
    const many = l => ev(`(() => { for (const deltaY of ${JSON.stringify(l)}) wrap.dispatchEvent(new WheelEvent('wheel', { deltaY, bubbles: true, cancelable: true })); })()`);
    await wait(250); await many([2, 6, 14, 30, 44, 50, 48, 46, 43, 41, 38, 30, 20, 9, 2]); assert.equal(await at(), 4); await wait(250); await many([1, 1, 2, 1, 1]); await wait(150); assert.equal(await at(), 4, 'a touch is no push'); await wait(250); await many([-20, -20]); assert.equal(await at(), 3);
    // It goes on for long after the fingers have left, also while the computer is busy and some of the steps come late. That is no other push, but pushing again is. Notches of a mouse are one each.
    const count = (n, gap, d) => ev(`(() => { const r = { ...roll, t: -1e9, at: -1e9, close: 0, v: 0, top: 0, low: 0, d: 0, gap: 0, done: true }; let t = 0, n = 0; for (let i = 0; i < ${n}; i++) { const g = (${gap})(i); t += g; push(r, t, (${d})(t, g)); if (!r.done && Math.abs(r.sum) >= 30) { pushed(r); n++; } } return n; })()`);
    for (const gap of ['() => 130', 'i => 110 + i * 37 % 60', '() => 250']) assert.equal(await count(20, gap, '() => 120'), 20, gap);
    for (const tau of [250, 400, 600]) for (const gap of ['i => 16', 'i => 8', 'i => i % 7 ? 16 : 120', 'i => i % 3 ? 16 : 55', 'i => i === 6 ? 180 : 16', 'i => i > 4 && i < 9 ? 90 : 16']) for (const v of [.6, 8]) for (const up of [40, 160]) assert.equal(await count(150, gap, `(t, g) => ${v} * g * (t < ${up} ? t / ${up} : Math.exp((${up} - t) / ${tau}))`), 1, [tau, gap, v, up].join());
    for (const gap of ['i => 16', 'i => 8']) assert.equal(await count(200, gap, '(t, g) => (t => 3 * g * (t < 90 ? t / 90 : Math.exp((90 - t) / 300)))(t < 600 ? t : t - 600)'), 2, gap);
    // The first page has none before it. Enlarged, the wheel moves the page, and with Ctrl it still enlarges.
    await key('Escape'); await click(pg(1)); await notch(-100); await wait(300); assert.equal(await at(), 0); await notch(-200, 0, 2); await until('Z > 1'); const y = await ev('wrap.scrollTop'); await notch(100); await wait(300); assert.equal(await at(), 0); assert.ok(await ev('wrap.scrollTop') > y); await key('0'); await key('Escape'); assert.equal(await ev('S.book.shots.length'), n);
  });
  await test('enlarged, the wheel goes on where the page ends, and turning keeps the place', async () => {
    await calm(); const at = () => ev('S.book.shots.findIndex(s => s.id === cur)'), notch = async (y, x = 0) => { const [a, b] = await place('#vWrap'); await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: a, y: b, deltaX: x, deltaY: y }); await wait(220); };
    await click(pg(1)); await ev('(enlarge(4), wrap.scrollTop = 0, wrap.scrollLeft = wrap.scrollWidth * .6, 1)'); const side = () => ev('(wrap.scrollLeft + wrap.clientWidth / 2) / wrap.scrollWidth'), left = await side(), mids = f => ev(`(m => { const l = [...sheet.children].map(g => g.getBoundingClientRect()), k = l.findLastIndex(r => r.left <= m), r = l[k]; return ${f}; })(wrap.getBoundingClientRect().left + wrap.clientWidth / 2)`), column = () => mids('k'), within = () => mids('(m - r.left) / r.width'), u = await within(); assert.ok(await ev('wrap.scrollLeft') > 200);
    await notch(200); assert.equal(await at(), 0); assert.ok(await ev('wrap.scrollTop') > 100); await ev('(wrap.scrollTop = wrap.scrollHeight, 1)'); await wait(60); const end = await ev('wrap.scrollTop');
    await notch(200); assert.equal(await at(), 1); assert.deepEqual([await ev('wrap.scrollTop'), await ev('Z')], [0, 4]); assert.equal(await column(), 0, 'after the right page comes the next left one'); assert.ok(Math.abs(await within() - u) < .02, 'jumped to a side');
    await notch(-200); assert.equal(await at(), 0); assert.equal(await column(), 1); assert.ok(Math.abs(await ev('wrap.scrollTop') - end) < 40, 'back at the end of the page before'); await notch(-200); assert.equal(await at(), 0); await notch(0, 300); assert.equal(await at(), 0);
    // One long push reaches the end and no further, and what is left of one that turned the page does not move the next.
    const many = l => ev(`(() => { for (const deltaY of ${JSON.stringify(l)}) { if (scrolls(wrap, deltaY)) wrap.scrollTop += deltaY; wrap.dispatchEvent(new WheelEvent('wheel', { deltaY, bubbles: true, cancelable: true })); } })()`);
    await ev('(wrap.scrollTop = wrap.scrollHeight - wrap.clientHeight - 90, 1)'); await wait(250); await many([30, 40, 50, 60, 55, 50, 45, 40, 30, 20, 10]); await wait(100); assert.equal(await at(), 0); await wait(250);
    await ev('(window.kept1 = 0, wrap.addEventListener("wheel", e => setTimeout(() => { kept1 += !e.defaultPrevented; })), 1)'); await many([30, 40, 50, 60, 55, 50, 45, 40, 30, 20, 10]); await wait(60); assert.equal(await at(), 1);
    // The keys keep the place as well. Beside the photo it is the same.
    await ev('(wrap.scrollLeft = wrap.scrollWidth * .6, wrap.scrollTop = 300, 1)'); await key('PageDown'); assert.equal(await at(), 2); assert.ok(Math.abs(await ev('wrap.scrollTop') - 300) < 60 && Math.abs(await side() - left) < .05, String([await ev('wrap.scrollTop'), await side(), left]));
    await key('c'); await until('wrap.classList.contains("linked")'); await notch(100); assert.equal(await at(), 2); await ev('(eye.k = 0, eye.v = 1, size(), 1)'); await notch(200); assert.deepEqual([await at(), await ev('[eye.k, eye.v]')], [2, [1, 0]]); await ev('(eye.v = 1, size(), 1)'); await notch(200); assert.deepEqual([await at(), await ev('[eye.k, eye.v]')], [3, [0, 0]]); await key('Escape'); await until('!$("viewer").open');
  });
  await test('enlarged, the wheel leads past every page, in the order they are read', async () => {
    // From the first to the last and back, for either binding, alone and beside the photo
    await calm(); const where = () => ev('(l => { const m = wrap.getBoundingClientRect(), c = m.left + m.width / 2, linked = wrap.classList.contains("linked"), g = [...sheet.children].filter(g => !g.classList.contains("photo")), k = linked ? eye.k : Math.max(0, g.findLastIndex(g => g.getBoundingClientRect().left <= c)); if (!g[k]) return JSON.stringify([linked, eye, g.length, sheet.children.length, photo, wrap.className, $("viewer").open, cur]); return l.find(x => x.key === g[k].of).no; })(list)');
    const all1 = await ev('list.filter(x => x.no && nth(x.s.id) < 4).map(x => x.no)');
    await ev('(() => { const real = api; window.turned = null; api = async (p, x) => { const r = await real(p, x); if (turned !== null && p.startsWith("state") && r.book) { r.book.options.swapLR = turned; for (const s of r.book.shots) if (s.pages.length === 2) s.pages.forEach((p, i) => p.side = (i === 0) === turned ? "R" : "L"); } return r; }; window.notTurned = () => { api = real; return refresh(); }; return 1; })()');
    for (const swapLR of [false, true]) for (const beside of [false, true]) {
      await ev(`(turned = ${swapLR}, refresh())`); assert.equal(await ev('S.book.options.swapLR && rtl(list[0].s)'), swapLR);
      await ev(`(open(list[0].key), 1)`); await until('$("viewer").open'); if (await ev('photo') !== beside) await key('c'); if (beside) await until('!!pair()'); await ev('(enlarge(3), 1)'); await ev('(Object.assign(eye, { k: shownPages().findIndex(x => x.key === mine()[0].key), u: .5, v: 0 }), size(), wrap.scrollLeft = shownPages()[0].key === mine()[0].key ? wrap.clientWidth * .2 : wrap.scrollWidth - wrap.clientWidth * 1.2, 1)');
      const on = [await where()], back = []; for (let i = 1; i < all1.length; i++) { await ev('(readOnward(1), 1)'); if (beside) await until('!!pair() || !photo'); on.push(await where()); assert.ok(await ev('wrap.classList.contains("linked") ? eye.v === 0 : wrap.scrollTop === 0')); } assert.deepEqual(on, all1, `${swapLR} ${beside}`);
      for (let i = all1.length; i--;) { back.push(await where()); if (i) await ev('(readOnward(-1), 1)'); if (beside) await until('!!pair() || !photo'); } assert.deepEqual(back, [...all1].reverse(), `back ${swapLR} ${beside}`);
      if (beside) await key('c'); await key('0'); await key('Escape'); await until('!$("viewer").open');
    }
    await ev('notTurned()');
    // Where both pages are in view, the next photo comes.
    await click(pg(1)); await ev('(readOnward(1), 1)'); assert.equal(await ev('nth(cur)'), 1); await key('Escape'); await until('!$("viewer").open');
  });
  await test('a click on a page enlarges it, two do so too, and one beside it leads out', async () => {
    await calm(); await click(pg(3)); const p = await ev('(r => [r.left + 40, r.top + 60])(sheet.children[0].getBoundingClientRect())'), twice1 = async p => { for (const n of [1, 2]) { await mouse('mousePressed', p, { clickCount: n }); await mouse('mouseReleased', p, { clickCount: n }); } };
    await twice1(p); assert.equal(await ev('Z'), 2.5); await wait(450); await twice1(p); assert.equal(await ev('Z'), 1); await wait(450);
    const beside = await ev('(r => [r.left + 20, r.top + 80])(wrap.getBoundingClientRect())'); assert.equal(await ev(`getComputedStyle(document.elementFromPoint(${beside})).cursor`), 'auto'); await twice1(beside); await until('!$("viewer").open'); await wait(500); assert.equal(await ev('$("viewer").open'), false, 'the second click opened what lay below');
  });
  await test('the page number can be typed where it stands, and all keys that turn pages do', async () => {
    await calm(); const at = () => ev('S.book.shots.findIndex(s => s.id === cur)'), n = await ev('S.book.shots.length'), last = await total(); await click(pg(1)); await click('#vPos'); assert.equal(await ev('document.activeElement.id'), 'vTo'); await send('Input.insertText', { text: '7' }); await picture('go-to'); await key('Enter'); assert.ok(await ev('mine().some(x => x.no === 7)'));
    await click('#vPos'); await send('Input.insertText', { text: '99999' }); await key('Enter'); assert.ok(await ev(`mine().some(x => x.no === ${last})`)); await click('#vPos'); await key('Escape'); assert.deepEqual(await ev('[$("viewer").open, $("vTo").hidden, $("vPos").hidden]'), [true, true, false]); await click('#vPos'); await send('Input.insertText', { text: 'x' }); await key('Enter'); assert.ok(await ev(`mine().some(x => x.no === ${last})`));
    for (const [k, to, more] of [['Home', 0], ['ArrowDown', 1], ['ArrowUp', 0], ['ArrowDown', 1], [' ', 2], [' ', 1, 8], ['End', n - 1], ['Home', 0]]) { await key(k, more || 0); assert.equal(await at(), to, k); } await key('Escape'); await until('!$("viewer").open');
  });
  await test('the pages go to where one looked last, and show it', async () => {
    await calm(); await ev('(scroller.scrollTop = scroller.scrollHeight, follow = true, 1)'); await wait(100); const first = await ev('S.book.shots[0].id'), down = () => ev('scroller.scrollHeight - scroller.clientHeight - scroller.scrollTop < 2 && scroller.scrollTop > 300'); assert.ok(await down()); // what is told of the last pages may still grow
    await click('#lastPages'); await until('$("viewer").open'); await key('Escape'); await until('!$("viewer").open'); await wait(100); assert.ok(await down(), 'a look at the last capture moves nothing');
    await click('#lastPages'); await until('$("viewer").open'); await key('Home'); await click('#vClose'); await until('!$("viewer").open'); await until(`visible('${first}')`); assert.deepEqual(await ev(`[follow, cards.get('${first}').classList.contains('here')]`), [false, true]); await picture('here'); await until(`!cards.get('${first}').classList.contains('here')`);
  });
  await test('the wheel moves the pages also over what is above them, and makes them larger', async () => {
    await calm(); await ev('(scroller.scrollTop = 0, 1)'); const turn = async (q, y, modifiers = 0) => { const [a, b] = await place(q); await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: a, y: b, deltaX: 0, deltaY: y, modifiers }); await wait(150); };
    for (const q of ['#lastPages', '#lastName', '#tools']) { const y = await ev('scroller.scrollTop'); await turn(q, 60); assert.ok(await ev('scroller.scrollTop') > y + 30, q); }
    const was = await ev('+(kept.size || 130)'), wide1 = await ev('wide'); for (const _ of 'abc') await turn('#scroll', -100, 2); const [now, wide2] = await ev('[kept.size, wide]'); assert.ok(now > was * 2 && wide2 > wide1 * 1.3, [was, now, wide1, wide2].join()); assert.equal(await ev('$("viewer").open'), false);
    // Two fingers, as WebKit tells of them
    const fingers = (q, ...ks) => ev(`(() => { for (const [n, k] of ${JSON.stringify([['gesturestart', 1], ...ks.map(k => ['gesturechange', k])])}) $('${q}').dispatchEvent(Object.assign(new Event(n, { bubbles: true, cancelable: true }), { scale: k, clientX: 400, clientY: 400 })); })()`);
    await fingers('scroll', .8, .5); assert.ok(Math.abs(await ev('kept.size') - now / 2) < 2); await wait(500); await ev(`(resize(${was}), 1)`); await wait(500); assert.equal(+JSON.parse(readFileSync(join(lib, 'settings.json'))).size, was);
    await click(pg(1)); await fingers('vWrap', 1.5, 2); assert.ok(Math.abs(await ev('Z') - 2) < .01); await key('Escape'); await until('!$("viewer").open');
  });
  await test('the window can be divided otherwise', async () => {
    await calm(); const at = q => ev(`(r => [Math.round(r.left + r.width / 2), Math.round(r.top + r.height / 2)])($('${q}').getBoundingClientRect())`), drag = async (q, dx, dy) => { const a = await at(q); await mouse('mouseMoved', a, { button: 'none' }); await mouse('mousePressed', a); for (const k of [.4, 1]) await mouse('mouseMoved', [a[0] + dx * k, a[1] + dy * k]); await mouse('mouseReleased', [a[0] + dx, a[1] + dy]); await wait(80); return [a, await at(q)]; };
    const perRow = () => ev('(l => l.filter(r => Math.abs(r.top - l[0].top) < 5).length)([...$("grid").children].map(c => c.getBoundingClientRect()))'), few = await perRow(); await ev('(scroller.scrollTop = 200, 1)'); await wait(100);
    const [a, b] = await drag('split', -350, 0); assert.ok(Math.abs(b[0] - a[0] + 350) < 9, `${a} ${b}`); assert.ok(await perRow() > few); assert.equal(await ev('$("pages").getBoundingClientRect().right <= innerWidth + 1'), true); await picture('divided');
    // The picture of the last capture can go, and comes back.
    await drag('fold', 0, -300); assert.equal(await shown('#lastPages'), false); assert.equal(await shown('#lastRe'), true); await picture('folded'); await drag('fold', 0, 250); assert.equal(await shown('#lastPages'), true); assert.ok(await ev('$("lastPages").offsetHeight') > 150);
    // It is so the next time, too, and fits a small window. The keys do it as well, and a double click undoes it.
    await wait(200); await reload('list.length'); await until('frames'); assert.ok(Math.abs((await at('split'))[0] - b[0]) < 9); await look(900, 600); await ev('($("split").focus(), 1)'); for (let i = 0; i < 25; i++) await key('ArrowRight'); assert.deepEqual(await ev('[$("pages").offsetWidth >= 380, $("pages").getBoundingClientRect().right <= innerWidth + 1, document.scrollingElement.scrollWidth <= innerWidth]'), [true, true, true]); await picture('divided-small'); await look(1360, 860);
    for (const q of ['split', 'fold']) { const p = await at(q); for (const n of [1, 2]) { await mouse('mousePressed', p, { clickCount: n }); await mouse('mouseReleased', p, { clickCount: n }); } await wait(100); } assert.deepEqual(await ev('[kept.left, kept.tall]'), ['', '']); assert.deepEqual(await at('split'), a); await goods(); await click('#lastName');
  });
  await test('the other button shows what can be done', async () => {
    await calm(); const right = async (q, x = 0) => { const p = await place(q); await mouse('mousePressed', p, { button: 'right' }); await mouse('mouseReleased', p, { button: 'right' }); await until('!$("menu").hidden'); }, item = name => `([...document.querySelectorAll('#menu button')].find(b => b.textContent === ${JSON.stringify(name)}))`, names = () => ev('[...document.querySelectorAll("#menu button")].map(b => b.textContent).filter(n => !/fine/.test(n))'), n = await ev('S.book.shots.length'), all = await total();
    await right(pg(2)); assert.deepEqual(await names(), ['Open', 'Select', 'Retake', 'Insert pages before', 'Leave out of export', 'Move…', 'Remove both pages']); await picture('menu'); await click(item('Leave out of export')); await until(`total === ${all - 1}`); assert.equal(await ev('list[1].p.hidden && !list[0].p.hidden'), true); await key('z', mod); await until(`total === ${all}`);
    // Esc closes only the menu, and so does a click beside it.
    await right(pg(1)); await key('Escape'); assert.deepEqual(await ev('[$("menu").hidden, sel.size]'), [true, 0]); await right(pg(1)); await click('#lastName'); assert.equal(await ev('$("menu").hidden'), true); await right(pg(1)); await click(pg(5)); await wait(100); assert.deepEqual(await ev('[$("menu").hidden, $("viewer").open]'), [true, false]); await right(pg(1)); await click(tickOf(pg(5))); await wait(100); assert.deepEqual(await ev('[$("menu").hidden, sel.size]'), [true, 0]); await click(tickOf(pg(5))); assert.equal(await ev('sel.size'), 1); await key('Escape');
    // On what is selected it is about all of that; on another photo about that one alone.
    await click(tickOf(pg(1))); await click(tickOf(pg(3))); await right(pg(3)); assert.deepEqual(await names(), ['Export', 'Leave out', 'Move…', 'Remove']); await click(item('Remove')); await until(`S.book.shots.length === ${n - 2}`); await key('z', mod); await until(`S.book.shots.length === ${n} && ${idle}`);
    await click(tickOf(pg(1))); const third = await ev('list[4].s.id'); await right(`[data-id="${third}"]`); await click(item('Move…')); await until('$("mover").open'); await send('Input.insertText', { text: '1' }); await key('Enter'); await until(`S.book.shots[1].id === '${third}'`); assert.equal(await ev('sel.size'), 1, 'what is selected stays so'); await key('z', mod); await until(`S.book.shots[2].id === '${third}'`); await key('Escape');
    // With the keys, and in the viewer
    await ev(`(focusKey = list[0].s.id, grid(), focusTile(), cards.get(focusKey).dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true })), 1)`); assert.equal(await ev('document.activeElement.textContent'), 'Open'); await key('ArrowUp'); assert.equal(await ev('document.activeElement.textContent'), 'Remove both pages'); await key('ArrowDown'); await key('Enter'); await until('$("viewer").open'); assert.equal(await ev('S.book.shots.length'), n);
    await right('#vMove figure'); { const b = await ev('(r => [r.left + 20, r.top + 80])(wrap.getBoundingClientRect())'); await mouse('mousePressed', b); await mouse('mouseReleased', b); await wait(100); assert.deepEqual(await ev('[$("menu").hidden, $("viewer").open]'), [true, true]); } await right('#vMove figure'); assert.deepEqual(await names(), ['Retake', 'Insert pages before', 'Leave out of export', 'Move…', 'Remove both pages']); await key(' '); assert.deepEqual(await ev('[$("viewer").open, $("menu").hidden, S.scanner.taking]'), [true, false, false]); await key('Escape'); await key('Escape'); await until('!$("viewer").open');
    await right('#lastPages img'); assert.ok((await names()).includes('Open')); await key('Escape'); await ev('(scroller.scrollTop = scroller.scrollHeight, 1)'); await wait(80); const low = await ev('(r => [r.left + r.width / 2, r.bottom - 8])(scroller.getBoundingClientRect())'); await mouse('mousePressed', low, { button: 'right' }); await mouse('mouseReleased', low, { button: 'right' }); assert.equal((await names())[0], 'Select all'); await key('Escape');
    // The browser's own menu is for text only.
    assert.deepEqual(await ev('["view", "title", "lastName"].map(i => $(i).dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true })))'), [false, true, false]);
    // A book
    await click('#booksBtn'); await right('#bookList li:last-child .open'); assert.deepEqual(await names(), ['Open', 'Rename', 'Show folder', 'Move to Trash']); await click(item('Rename')); await until('document.activeElement.closest(".acts")'); await key('Escape'); await until('!$("books").open');
  });
  await test('nothing but pages can be dragged from inside', async () => {
    await calm(); const n = await ev('S.book.shots.length'), loose = () => ev(`all('*').filter(e => !e.closest('.shot')).filter(e => { const d = new DragEvent('dragstart', { bubbles: true, cancelable: true, dataTransfer: new DataTransfer() }); e.dispatchEvent(d); return !d.defaultPrevented; }).map(e => e.id || e.tagName)`);
    assert.deepEqual(await loose(), []); await click(pg(1)); assert.deepEqual(await loose(), []); await key('Escape'); await until('!$("viewer").open');
    // As with a mouse: over the live picture, and let go over the pages
    const [a, b] = [await place('#view'), await place('#scroll')]; await mouse('mousePressed', a); for (const f of [.2, .6, 1]) await mouse('mouseMoved', a.map((v, i) => v + (b[i] - v) * f)); await mouse('mouseReleased', b); await wait(300); assert.equal(await ev('S.book.shots.length'), n); assert.equal(await ev('importing'), 0); await calm();
  });
  await test('what can be undone is in view, and says what it is', async () => {
    await calm(); const id = await ev('S.book.shots[1].id'), title = b => ev(`$('${b}').title`); await click(pg(3), 0); await key('Escape'); await until('!$("viewer").open'); await click(tickOf(pg(3))); await click('#pLook'); await click('#lColor [data-v=gray]'); await until(`still('${id}').override?.color === 'gray'`); await calm();
    assert.match(await title('undoBtn'), /^Undo: Colors changed: pages 3–4$/); await picture('undo-button'); await click('#undoBtn'); await until(`still('${id}').override?.color !== 'gray'`); assert.match(await title('redoBtn'), /^Redo: Colors changed: pages 3–4$/);
    await calm(); await click('#redoBtn'); await until(`still('${id}').override?.color === 'gray'`); await calm(); await click('#undoBtn'); await until(`still('${id}').override?.color !== 'gray'`);
    // Pressed twice, they go two steps, however fast that is.
    const out = () => ev('list.filter(x => x.p?.hidden).length'), step = () => ev('undone.length'), n = await step(); for (const k of [1, 2]) { await calm(); await click(`.shot[data-id="${await ev(`S.book.shots[${k}].id`)}"] .tick`); await click('#pHide'); await until(`list.filter(x => x.p?.hidden).length === ${k * 2}`); } await calm(); await wait(500);
    for (const b of ['#undoBtn', '#redoBtn', '#undoBtn', '#redoBtn', '#undoBtn']) { await click(b); await click(b); await ev('queue'); assert.deepEqual([await step(), await out()], b === '#undoBtn' ? [n, 0] : [n + 2, 4], b); await wait(500); }
    // What is not there cannot be pressed, and says why.
    const kept1 = await ev('(window.kept1 = undone.splice(0), window.kept2 = redone.splice(0), hush(), ways(), $("undoBtn").getAttribute("aria-disabled") + $("redoBtn").getAttribute("aria-disabled"))'); assert.equal(kept1, 'truetrue'); await click('#undoBtn'); assert.equal(await text('#toastMsg'), 'There is nothing to undo.'); await ev('(undone.push(...kept1), redone.push(...kept2), ways(), 1)'); await calm();
  });
  await test('whatever is undone is named, and shown', async () => {
    await calm(); const first = await ev('list.filter(x => nth(x.s.id) === 1 || nth(x.s.id) === 2).map(x => x.key)'), up = () => ev(`first1.some(k => visible(k.split('/')[0]))`); await ev(`(window.first1 = ${JSON.stringify(first)}, 1)`); await click(tickOf(pg(3))); await click(pg(5), 8);
    await click('#pHide'); await until('list.filter(x => x.p?.hidden).length === 4'); assert.equal(await text('#toastMsg'), 'Left out of the export: pages 3–6.'); await ev('(scroller.scrollTop = scroller.scrollHeight, 1)'); await wait(100); assert.equal(await up(), false);
    await click('#undoBtn'); await until('!list.some(x => x.p?.hidden)'); assert.equal(await text('#toastMsg'), 'Undone: “Left out of the export: pages 3–6”'); await until(`visible(first1[0].split('/')[0])`); assert.match(await ev('[...document.querySelectorAll(".shot.here")].map(c => nth(c.dataset.id)).join()'), /^(0,)?1(,2)?$/); // the first one was looked at before await picture('undone-shown');
    await ev('(scroller.scrollTop = scroller.scrollHeight, 1)'); await click('#redoBtn'); await until('list.filter(x => x.p?.hidden).length === 4'); assert.equal(await up(), true); await click('#undoBtn'); await until('!list.some(x => x.p?.hidden)');
    // Names are short, however the pages lie.
    assert.deepEqual(await ev(`[[1], [1, 2], [1, 2, 5], [1, 3, 5, 6], [1, 3, 5, 7], [0, 3]].map(l => these(l.map(no => ({ no }))))`), ['page 1', 'pages 1–2', 'pages 1–2, 5', 'pages 1, 3, 5–6', '4 pages', '2 pages']); await calm();
  });
  await test('what is in view stays there when the window or the book changes', async () => {
    await calm(); const at1 = () => ev('(b => [b[0].dataset.id, b[1] - scroller.getBoundingClientRect().top])(fixed(inView(true)))'); await ev('(scroller.scrollTop = scroller.scrollHeight / 2, 1)'); await wait(150); const was = await at1(), shows = () => ev(`(r => r.top > scroller.getBoundingClientRect().top - 2 && r.top < innerHeight)(cards.get('${was[0]}').getBoundingClientRect())`);
    for (const [w, h] of [[2200, 1300], [900, 600], [1100, 900], [1360, 860]]) { await look(w, h); await wait(300); assert.ok(await shows(), `${w} × ${h}`); }
    // Another book, and back: also there, and at the end if one was there
    const here = await ev('bookId'), here1 = await at1(); await ev('newBook("Beside it")'); await until('S.book?.title === "Beside it"'); const side = await ev('bookId'); await ev(`openBook('${here}')`); await until(`S.book?.id === '${here}'`); await wait(200); const now = await at1(); assert.equal(now[0], here1[0]); assert.ok(Math.abs(now[1] - here1[1]) < 3, String([now, here1])); assert.equal(await ev('follow'), false);
    await ev('(toEnd(), 1)'); await wait(150); await ev(`openBook('${side}')`); await until(`S.book?.id === '${side}'`); await ev(`openBook('${here}')`); await until(`S.book?.id === '${here}'`); await wait(200); assert.ok(await ev('follow && scroller.scrollHeight - scroller.clientHeight - scroller.scrollTop < 2'));
    await ev(`api('books/${side}/trash', {}).then(() => refresh())`); await until(`!S.books.some(b => b.id === '${side}')`); await calm();
  });
  await test('the bar does not cover what was just chosen', async () => {
    await calm(); await ev('(scroller.scrollTop = 0, 1)'); await wait(100); const id = await ev(`(s => [...$('grid').children].find(c => { const r = c.getBoundingClientRect(); return r.top < s.bottom - 30 && r.bottom > s.bottom + 5; })?.dataset.id || '')(scroller.getBoundingClientRect())`) || await ev('[...$("grid").children].findLast(c => c.getBoundingClientRect().bottom < scroller.getBoundingClientRect().bottom + 5).dataset.id');
    const p = await ev(`(r => [r.left + r.width / 2, Math.min(r.top + 20, innerHeight - 12)])(cards.get('${id}').getBoundingClientRect())`); await mouse('mousePressed', p, { modifiers: mod }); await mouse('mouseReleased', p, { modifiers: mod }); await until('sel.size === 1'); await wait(1300);
    assert.ok(await ev(`(r => r.bottom <= $('picked').getBoundingClientRect().top + 2 || r.height > scroller.clientHeight)(cards.get('${id}').getBoundingClientRect())`)); await picture('bar'); await calm();
  });
  await test('beyond the edge of the pages, a drag scrolls on', async () => {
    await calm(); await ev('(scroller.scrollTop = 0, 1)'); await wait(100); const over1 = (y, n) => ev(`(async () => { const c = cards.get(S.book.shots[0].id), o = { dataTransfer: new DataTransfer(), bubbles: true, cancelable: true, clientX: innerWidth - 200, clientY: ${y} }; c.dispatchEvent(new DragEvent('dragstart', o)); for (let i = 0; i < ${n}; i++) $('pages').dispatchEvent(new DragEvent('dragover', o)); c.dispatchEvent(new DragEvent('dragend', o)); return scroller.scrollTop; })()`);
    const far = await over1('innerHeight - 1', 10), bottom = await ev('scroller.getBoundingClientRect().bottom < innerHeight - 1'); assert.ok(!bottom || far > 100, String(far)); await ev('($("pill").hidden = false, 1)'); await ev('(scroller.scrollTop = 0, 1)'); assert.ok(await over1('$("pill").getBoundingClientRect().bottom', 10) > 100); const y = await ev('scroller.scrollTop'); assert.ok(await over1('scroller.getBoundingClientRect().top - 5', 3) < y); await ev('(pill(), 1)'); await calm();
  });
  await test('one key says that a page is fine, and goes on', async () => {
    await calm(); const [a, b, c] = await ev('[list[2].key, list[3].key, list[6].key]'); await wrong({ [a]: { blurred: true }, [b]: { glare: true }, [c]: { gap: [2, 5] } }); await click('#warnGo'); const hint1 = () => ev('[...$("vCaps").querySelectorAll(".fine:not([hidden]) kbd")].map(k => k.style.visibility !== "hidden")');
    assert.deepEqual(await hint1(), [true, false]); await picture('fine-key');
    // Each button says what it does, also after what it did.
    for (const k of [0, 1, 0, 1]) { await click(`($('vCaps').children[${k}].out)`); await ev('queue'); assert.deepEqual(await odd(), [], `page ${k}`); }
    await key('f'); await until(`toCheck.length === 2`); assert.deepEqual([await ev('nth(cur)'), await hint1()], [1, [true]]); await key('f'); await until('toCheck.length === 1 && nth(cur) === 3'); await key('f'); await until('!toCheck.length'); await key('f'); await key('Escape'); await until('!$("viewer").open'); for (let i = 0; i < 3; i++) await key('z', mod); await until('toCheck.length === 3'); await honest(); await calm();
  });
  await test('some pages can be exported by their numbers', async () => {
    // Whatever pages are meant, in whatever way they are written, those come out; and nothing comes of what is no list of pages.
    assert.equal(await ev(`(() => { let seed = 7; const r = n => (seed = (seed * 48271) % 2147483647) % n, pickOne = l => l[r(l.length)];
      for (let i = 0; i < 3000; i++) { const last = 1 + r(40), want = new Set(), parts = []; for (let k = 1 + r(4); k--;) { const a = 1 + r(last), b = Math.min(last, a + r(9)), sp = pickOne(['', ' ']); for (let n = a; n <= b; n++) want.add(n); parts.push(a === b && r(2) ? String(a) : a + sp + pickOne(['-', '–', '~', '到', '－']) + sp + b); }
        const m = parts.join(pickOne([', ', ',', ' ', '、', '，', ' , '])), got = numbers(pickOne(['', ' ', '第 ']) + m + pickOne(['', ' ', ',', ' 頁']), last); if (got.join() !== [...want].sort((a, b) => a - b).join()) return m + ' → ' + got; if (numbers(m + pickOne([', 0', ', ' + (last + 1), ' x', '-', ', 5-3', ', -1']), last).length) return 'taken: ' + m; }
      return ['', ' ', ',', '-', 'x', '1.5', '1--2', '2-1'].filter(m => numbers(m, 9).length).join('|'); })()`), '');
    await calm(); await click('#export'); assert.equal(await shown('#exPicked'), false); await click('#exSome'); assert.equal(await ev('whichPages()'), 'some'); await key('Enter'); assert.match(await text('#exWrong'), /^Type page numbers from 1 to \d+/); assert.equal(await ev('document.activeElement.id'), 'exSome'); await picture('export-numbers-wrong');
    await send('Input.insertText', { text: '3-4, 7' }); assert.equal(await shown('#exWrong'), false); assert.ok((await ev('$("exName").value')).endsWith(' p3-4,7')); await picture('export-numbers'); await key('Enter'); await until('!$("exDone").hidden', 60000); assert.match(await text('#exFacts'), /^3 pages/); await key('Escape'); await click('#export'); assert.equal(await ev('whichPages() + $("exSome").value'), 'all'); await key('Escape'); await calm();
    // A long folder does not push anything out of the window.
    await click('#export'); await ev('($("exDir").textContent = "/a-long-folder".repeat(12), 1)'); assert.ok(await ev('$("exporter").scrollWidth <= $("exporter").clientWidth && $("exName").getBoundingClientRect().right < $("exporter").getBoundingClientRect().right')); await key('Escape');
  });
  await test('a gap leads to where it can be mended', async () => {
    await calm(); const [a, b] = await ev('[list[2].key, list[4].key]'), main1 = () => ev('[...$("vBoth").querySelectorAll(".primary")].map(b => b.id)'); await wrong({ [a]: { gap: [2, 5] }, [b]: { gap: [9, 1] } }); await ev(`(S.printed = { ...S.printed, '${await ev('list[0].key')}': 1 }, 1)`);
    await click(pg(3)); assert.deepEqual(await main1(), ['vIns']); await key('Escape'); await until('!$("viewer").open'); await ev(`(open('${b}'), 1)`); assert.deepEqual(await main1(), []); assert.match(await text('#vCaps .flag:not([hidden])'), /Page 1 has the same number/); await picture('same-number'); await key('Escape'); await honest(); await calm();
  });
  await test('the menu means the photo that is there, and one page of it', async () => {
    const right = async q => { const p = await place(q); await mouse('mousePressed', p, { button: 'right' }); await mouse('mouseReleased', p, { button: 'right' }); await until('!$("menu").hidden'); }, item = m => `([...$('menu').children].find(b => b.textContent === '${m}'))`;
    await calm(); await ev('(scroller.scrollTop = 0, 1)'); const [a, b] = await ev('[list[2].key, list[3].key]'), id = a.split('/')[0]; await wrong({ [a]: { blurred: true } });
    // At the page that is fine, the other one is named; at the one that is not, it is that one alone.
    await right(pg(4)); assert.equal(await ev(`!!${item('Page is fine')}`), false); await click(item('Page 3 is fine')); await until('!toCheck.length'); assert.equal(await text('#toastMsg'), 'No longer marked: page 3.'); await undo(); await until('toCheck.length === 1');
    await wrong({ [a]: { blurred: true }, [b]: { glare: true } }); await right(pg(4)); await click(item('Page is fine')); await until('toCheck.length === 1'); assert.equal(await ev('toCheck[0].no'), 3); await undo(); await until('toCheck.length === 2'); await honest();
    // The photo is taken again while the menu is open.
    for (const [what, came] of [['Select', 'sel.size === 1'], ['Retake', 'S.scanner.retake'], ['Move…', '$("mover").open'], ['Remove both pages', 'toastMsg.textContent === "Removed: pages 3–4."']]) {
      const now = await ev(`still('${id}').id`); await right(pg(3)); await ev(`api('scanner/shoot', { book: bookId, replace: '${now}' })`); await until(`still('${now}').id !== '${now}' && ${idle}`); await click(item(what)); await until(came); if (what === 'Retake') assert.match(await text('#armedMsg'), /pages 3–4/); if (what === 'Move…') assert.match(await text('#moverName'), /pages 3–4/); if (what[0] === 'R' && what !== 'Retake') await undo(); else { await key('Escape'); await until('!S.scanner.retake'); } await calm();
    }
    // The second half of a double click does nothing to what lies behind.
    const n = await ev('S.book.shots.length'); await right(pg(3)); const p = await place(item('Remove both pages')); await ev(`(scroller.scrollTop += cards.get(still('${id}').id).getBoundingClientRect().top - ${p[1]} + 40, 1)`); for (const k of [1, 2]) { await mouse('mousePressed', p, { clickCount: k }); await mouse('mouseReleased', p, { clickCount: k }); } await until(`S.book.shots.length === ${n - 1}`); await wait(200); assert.equal(await ev('$("viewer").open || sel.size > 0'), false); await undo(); await until(`S.book.shots.length === ${n}`); await calm();
  });
  await test('what one chooses from goes along with the book', async () => {
    await calm(); const n = await total(), told = () => ev('+/\\d+/.exec($("exAll").textContent)[0]'); await click(tickOf(pg(3))); await click('#pExport'); assert.equal(await ev('whichPages()'), 'picked'); assert.equal(await told(), n);
    // Left out and brought back, taken away and put back, while the window is open
    const id = await ev('[...sel][0]'); await ev(`askHide(list.filter(x => x.no === 1), true)()`); await until(`total === ${n - 1}`); assert.equal(await told(), n - 1); await key('z', mod); await until(`total === ${n}`); assert.equal(await told(), n);
    await ev(`askRemove(['${id}'])()`); await until(`total === ${n - 2}`); assert.deepEqual([await told(), await ev('whichPages()'), await shown('#exPicked')], [n - 2, 'all', false]); await click('#exGo'); await until('!$("exDone").hidden', 60000); assert.ok((await text('#exFacts')).startsWith(`${n - 2} pages`)); await key('Escape'); await undo(); await until(`total === ${n}`);
    // So does the panel for moving.
    await click(tickOf(pg(3))); await click('#pMove'); assert.equal(await text('#moverName'), 'Move pages 3–4'); await ev(`askRemove([S.book.shots[0].id])()`); await until(`total === ${n - 2}`); assert.equal(await text('#moverName'), 'Move pages 1–2'); await key('Escape'); await undo(); await until(`total === ${n}`);
    // What was apart is not told of as if it were everything between.
    await calm(); await click(tickOf(pg(1))); await click(tickOf(pg(5))); await click('#pMove'); await send('Input.insertText', { text: String(n) }); await key('Enter'); await until('/^Moved/.test($("toastMsg").textContent)'); await undo(); assert.equal(await text('#toastMsg'), 'Moved back. Now pages 1–2, 5–6.'); await calm();
  });
  await test('a click beside the pages ends the writing of the title', async () => {
    await calm(); const was = await ev('S.book.title'); await click('#title'); await key('End'); await send('Input.insertText', { text: ' x' }); await ev('(scroller.scrollTop = scroller.scrollHeight, 1)'); const p = await ev('(r => [r.right - 30, r.bottom - 6])(scroller.getBoundingClientRect())'); await mouse('mousePressed', p); await mouse('mouseReleased', p); await until(`S.book.title === '${was} x'`); assert.equal(await ev('document.activeElement === $("title")'), false); await undo(); await until(`S.book.title === '${was}'`); await calm();
  });
  await test('beside the pages all fits, however narrow that is', async () => {
    await calm(); const title = await ev('S.book.title'), fits = () => ev(`(() => { const l = [...$('scan').children].filter(e => e.offsetHeight).map(e => [e.id, e.getBoundingClientRect(), e.scrollHeight - e.clientHeight, e.scrollWidth - e.clientWidth]); return l.filter(([id, r, h, w], i) => id !== 'view' && (h > 4 || w > 1) || i && l[i - 1][1].bottom > r.top + 1).map(l => l[0]); })()`);
    await ev(`rename(bookId, 'A long title of a book about nothing in particular, second volume')`); await click(pg(3)); await click('#vIns'); await until('S.scanner.before');
    for (const [w, h] of [[900, 600], [1000, 640], [1360, 860]]) for (const left of ['24%', '']) { await look(w, h); await ev(`(document.body.style.setProperty('--left', '${left}'), 1)`); await wait(80); assert.deepEqual(await fits(), [], `${w} ${left}`); if (w === 900 && left) await picture('narrow-insert'); }
    await key('Escape'); await until('!S.scanner.before'); await look(900, 600); await ev(`(document.body.style.setProperty('--left', '24%'), asked = false, render(S), 1)`); await wait(80); assert.deepEqual(await fits(), []); await picture('narrow'); await ev(`(document.body.style.removeProperty('--left'), 1)`); await look(1360, 860); await undo(); await until(`S.book.title === '${title}'`); await calm();
  });
  await test('while one selects, a double click opens and changes nothing', async () => {
    await calm(); await click(tickOf(pg(1))); const p = await place(pg(3)); for (const n of [1, 2]) { await mouse('mousePressed', p, { clickCount: n }); await mouse('mouseReleased', p, { clickCount: n }); } await until('$("viewer").open'); assert.equal(await ev('mine().some(x => x.no === 3)'), true); await key('Escape'); await until('!$("viewer").open'); assert.deepEqual(await ev('[...sel].map(id => nth(id))'), [0]);
    const tick = await place(tickOf(pg(3))); for (const n of [1, 2]) { await mouse('mousePressed', tick, { clickCount: n }); await mouse('mouseReleased', tick, { clickCount: n }); } await wait(100); assert.equal(await ev('$("viewer").open'), false); await key('Escape');
  });
  await test('photos dropped on the books are asked where to', async () => {
    await calm(); const id = await ev('S.book.shots[1].id'); await ev(`(() => { const d = new DataTransfer(), c = cards.get('${id}'), o = { dataTransfer: d, bubbles: true, cancelable: true }; c.dispatchEvent(new DragEvent('dragstart', o)); $('booksBtn').firstChild.dispatchEvent(new DragEvent('dragover', o)); window.lit1 = $('booksBtn').classList.contains('into'); $('booksBtn').dispatchEvent(new DragEvent('drop', o)); c.dispatchEvent(new DragEvent('dragend', o)); return 1; })()`);
    await until('$("mover").open'); assert.deepEqual(await ev('[lit1, $("booksBtn").classList.contains("into"), $("moverName").textContent, sel.size]'), [true, false, 'Move pages 3–4', 0]); await click('#moveFirst'); await until(`S.book.shots[0].id === '${id}'`); await key('z', mod); await until(`S.book.shots[1].id === '${id}'`);
  });
  await test('a file gets the name that is shown, and goes where it says', async () => {
    await calm(); const title = await ev('S.book.title'), name = () => ev('$("exName").value'); await click('#export'); assert.equal(await name(), title); await click('input[value=small]'); assert.equal(await name(), title + ' (small)'); await click('input[value=full]'); assert.equal(await name(), title); assert.match(await text('#exDir'), /exports$/); assert.equal(await shown('#exChoose'), false); await key('Escape');
    await click(tickOf(pg(1))); await click(tickOf(pg(5))); await click('#pExport'); assert.equal(await name(), title + ' p1-2,5-6'); await picture('export-name'); await click('#exGo'); await until('!$("exDone").hidden', 60000); assert.ok((await text('#exFile')).endsWith(' p1-2,5-6.pdf')); await key('Escape'); await calm();
    // Emptied, it is the usual one again; its end can be added to.
    await click('#export'); await click('#exName'); assert.equal(await ev('getSelection().toString()'), title); await key('End'); await send('Input.insertText', { text: '-2' }); assert.equal(await name(), title + '-2'); await ev('refresh()'); assert.equal(await name(), title + '-2'); await ev('$("exName").select()'); await key('Backspace'); await ev('refresh()'); assert.equal(await name(), ''); await click('#exportName'); assert.equal(await name(), title);
    // Where the app can ask for a folder, it does.
    await ev('(() => { window.real = api; window.asked = 0; api = async (p, x) => { if (p === "exports/choose") { asked++; return {}; } const r = await real(p, x); if (p.startsWith("state")) r.exports = { dir: asked ? "/Users/me/Desktop" : r.exports.dir, choose: true }; return r; }; return refresh(); })()'); await click('#exChoose'); await until('$("exDir").textContent === "~/Desktop"'); await picture('export-folder'); await ev('(api = real, refresh())'); await key('Escape');
  });
  await test('what stands over the live picture leads to the page', async () => {
    await calm(); const id = await ev('S.book.shots[1].id'), bad = await ev('list.find(x => x.s.id === S.book.shots[1].id).key'); await wrong({ [bad]: { blurred: true } }); await ev(`(warn('${id}'), 1)`); await click('#shot .woe'); await until('$("viewer").open'); assert.equal(await ev('cur'), id); await key('Escape'); await until('!$("viewer").open');
    await click('#warnMsg'); await until('$("viewer").open'); assert.equal(await ev('cur'), id); await key('Escape'); await until('!$("viewer").open'); await honest();
  });
  await test('the menus of the program and their keys do what they say', async () => {
    await calm(); await ev('(window.picked1 = 0, $("file").click = () => { picked1++; }, 1)'); await key('o', mod); assert.equal(await ev('picked1'), 1); await key('e', mod); await until('$("exporter").open'); assert.equal(await ev('fromMenu("import")'), true); assert.equal(await ev('picked1'), 1, 'not behind a panel'); await key('Escape'); await until('!$("exporter").open');
    await key(',', mod); assert.equal(await shown('#prefs'), true); await key('Escape'); await ev('fromMenu("new")'); await until('$("books").open'); assert.equal(await ev('document.activeElement.id'), 'newTitle'); await key('Escape'); await until('!$("books").open'); await ev('(delete $("file").click, 1)');
    // The size is that of the page one looks at, and else for the window to change.
    assert.equal(await ev('fromMenu("larger")'), false); await click(pg(1)); await key('+', mod); assert.equal(await ev('Z'), 1.5); await key('-', mod); assert.equal(await ev('Z'), 1); await ev('(fromMenu("larger"), fromMenu("larger"))'); await key('0', mod); assert.equal(await ev('Z'), 1); await key('e', mod); await until('!$("viewer").open && $("exporter").open'); await key('Escape'); await until('!$("exporter").open');
    const a = await ev('list[0].s.id'); await ev(`askRemove(['${a}'])()`); await ev('fromMenu("undo")'); await until(`S.book.shots[0].id === '${a}'`); await ev('fromMenu("redo")'); await until(`S.book.shots[0].id !== '${a}'`); await ev('fromMenu("undo")'); await until(`S.book.shots[0].id === '${a}' && ${idle}`);
  });
  await test('several pages get another look at once', async () => {
    await click(tickOf(pg(2))); await click(pg(3), 8); await click('#pLook'); await picture('looks'); const [bar, box] = await ev('["picked", "looks"].map(i => $(i).getBoundingClientRect().toJSON())'); assert.ok(box.bottom <= bar.bottom && box.top > 0);
    await click('#lColor [data-v=gray]'); await until(`list.slice(0, 5).map(x => x.p?.mode || x.s.mode).join() === "gray,gray,gray,gray,color" && ${idle}`); assert.equal(await ev('$("lColor").querySelector("[aria-pressed=true]").dataset.v'), 'gray'); await click('#lRot'); await until(`list.slice(0, 5).map(x => x.p.w > x.p.h).join() === "true,true,true,true,false" && ${idle}`);
    await key('Escape'); await key('Escape'); assert.equal(await shown('#picked'), false); await key('z', mod); await until(`list[1].p.w < list[1].p.h && list[2].p.w < list[2].p.h && ${idle}`); await key('z', mod); await until(`S.book.shots.every(s => !s.override) && ${idle}`);
  });
  await test('the focus is never lost to somebody who uses the keys', async () => {
    const on = () => ev('document.activeElement.id || document.activeElement.dataset.id || document.activeElement.tagName'), rest = () => ev('new Promise(f => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(f, 30))))');
    await ev('(focusKey = list[2].s.id, grid(), focusTile())'); const key3 = await on(); await key('Enter'); await until('$("viewer").open'); await key('Escape'); await until('!$("viewer").open'); await rest(); assert.equal(await on(), key3); const n = await ev('S.book.shots.length'); await key(' '); assert.equal(await ev('sel.size'), 1); await wait(200); assert.equal(await ev('S.book.shots.length'), n);
    await ev('$("pAll").focus()'); await key('Enter'); await rest(); assert.equal(await on(), 'pExport'); await key('Escape'); await rest(); assert.equal(await on(), key3);
    const next = await ev('list[4].s.id'); await key(' '); await key('Delete'); await until(`S.book.shots.length === ${n - 1}`); await rest(); assert.equal(await on(), next); await key('z', mod); await until(`S.book.shots.length === ${n} && ${idle}`); await rest(); assert.equal(await on(), next);
    await ev('(open(S.book.shots.at(-2).id), $("vNext").focus())'); for (const _ of 'ab') { await key('Enter'); await rest(); assert.deepEqual([await on(), await ev('cur === S.book.shots.at(-1).id')], ['vNext', true]); } await key('Escape'); await until('!$("viewer").open');
    const focus = await ev('(() => { const b = $("optsBtn"); b.focus(); return getComputedStyle(b).outlineStyle; })()'); assert.equal(focus, 'solid'); await key('Enter'); assert.equal(await ev('[...document.querySelectorAll("#opts .seg [aria-pressed=true]")].some(b => b !== document.activeElement && getComputedStyle(b).outlineStyle !== "none")'), false); await key('Escape');
    await ev('$("unplug").focus()'); await key('Enter'); await until('S.scanner.status === "off"'); await rest(); assert.equal(await on(), 'connect'); await key('Enter'); await until('frames'); await rest(); assert.equal(await on(), 'shoot'); await ev('document.activeElement.blur()'); await click('#lastName');
  });
  await test('what happens is said once, in one place', async () => {
    assert.equal(await ev('document.querySelectorAll("[role=status],[role=alert],[aria-live]").length'), 1); await until('begun || greeted'); await wait(300); await ev('(window.heardAll = [], new MutationObserver(() => { const m = $("say").textContent; if (m) heardAll.push(m); }).observe($("say"), { childList: true }), 1)');
    await shoot(); await until('heardAll.length'); await wait(400); const last = await ev('S.book.shots.at(-1).id'); assert.deepEqual(await ev('heardAll'), [await ev(`(bad => bad.length ? flaws(bad) : 'Captured: ' + called('${last}') + '.')(list.filter(x => x.s.id === '${last}').map(x => ({ ...x, gap: 0 })).filter(flawed))`)]); /* the printed numbers are read later */ await ev('(heardAll.length = 0, 1)'); await key('z', mod); await until(`!S.book.shots.some(s => s.id === '${last}')`); await until('heardAll.length'); assert.match(await ev('heardAll.join("|")'), /^[^|]*Undone: “Captured: [^|]*$/);
  });
  await test('a page is taken again from where the keys are, and the scanner is connected for it', async () => {
    const n = await ev('S.book.shots.length'); await click('#unplug'); await until('S.scanner.status === "off"'); await ev('(focusKey = list[2].s.id, grid(), focusTile())'); const id = await ev('list[2].s.id'); await key('r'); await until(`S.scanner.status === "on" && S.scanner.retake === '${id}'`, 20000); await until('frames'); await key('r'); assert.equal(await ev('S.scanner.retake'), id); await key('Escape'); await until('!S.scanner.retake'); await click(pg(3)); assert.equal(await ev('$("vRe").disabled || $("vIns").disabled'), false); assert.equal(await text('#vDel'), 'Remove both pages'); await key('Escape'); assert.equal(await ev('S.book.shots.length'), n);
  });
  await test('removed pages wait in a list, and an undo can be taken back', async () => {
    const n = await total(), order = await ev('S.book.shots.map(s => s.id).join()'); const had = await ev('S.book.removed?.length || 0'); await click(tickOf(pg(3))); await key('Delete'); await until(`total === ${n - 2}`); await shoot(); const later = await ev('S.book.shots.at(-1).id');
    await ev('$("toast").hidden = true'); await click('#goneBtn'); assert.equal(await ev('$("goneList").children.length'), had + 1); await until('$("goneList").querySelector("img").naturalWidth > 0'); await picture('removed'); await click('#goneList .look'); await until('/full$/.test($("goneList").querySelector("img").src) && $("goneList").querySelector("img").naturalWidth > 1500'); await picture('removed-large'); await click('#goneList .look'); await click('#goneList button:not(.look)'); await until(`S.book.shots.map(s => s.id).join() === '${order},${later}'`); if (had) await key('Escape'); await until('!$("gone").open');
    await key('z', mod); await until(`(S.book.removed?.length || 0) === ${had + 1}`); await key('z', mod + 8); await until(`(S.book.removed?.length || 0) === ${had}`); await until(idle);
    await key('z', mod); await until(`(S.book.removed?.length || 0) === ${had + 1}`); await key('z', mod); await until(`S.book.shots.at(-1).id !== '${later}'`); await key('z', mod + 8); await until(`S.book.shots.at(-1).id === '${later}'`); await key('z', mod); await until(`S.book.shots.at(-1).id !== '${later}'`); await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${order}' && ${idle}`);
  });
  await test('what is selected follows its photo', async () => {
    const n = await total(); await ev('(shoot(), 1)'); await until('S.book.shots.at(-1).status === "queued"'); await key('a', mod); await until(`total === ${n + 2} && ${idle}`); assert.equal(await ev('sel.size === S.book.shots.length'), true);
    await key('r'); await until('S.scanner.retake'); const old = await ev('S.scanner.retake'); await key(' '); await until(`!S.book.shots.some(s => s.id === '${old}') && ${idle}`); assert.equal(await ev('sel.size === S.book.shots.length'), true); await key('Escape'); await key('z', mod); await until(`S.book.shots.some(s => s.id === '${old}') && ${idle}`); await ev(`askRemove(['${old}'])()`); await until(`total === ${n}`);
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
    await ev('scroller.scrollTop = 0'); await ev('(focusKey = list[2].s.id, grid(), cards.get(focusKey).focus())'); await key('Tab', 8); await key('Tab'); const next = await ev('list[4].s.id'); await key(' '); await until('sel.size === 1'); await key('Delete'); await until(`total === ${n - 2}`); await until(`document.activeElement.dataset?.id === '${next}'`); await undo(); await until(`total === ${n} && ${idle}`);
  });
  await test('selecting moves nothing', async () => {
    await ev('toEnd()'); await click('#pick'); await ev('(window.watched = $("grid").lastElementChild.dataset.id, 1)'); const y = () => ev('Math.round(cards.get(watched).getBoundingClientRect().top)'), top = await y(); await ev('($("grid").lastElementChild.firstElementChild.click(), 1)'); assert.equal(await ev('sel.size'), 1); assert.equal(await y(), top); await ev('(shoot(), 1)'); const n = await total(); await until(`total === ${n + 2} && ${idle}`); assert.equal(await y(), top); await key('Escape'); await ev('askRemove([S.book.shots.at(-1).id])()'); await until(`total === ${n}`); await ev('toEnd()');
  });
  await test('the last steps can be undone long after their message is gone', async () => {
    const all = await total(); await click(tickOf(pg(1))); await click('#pDel'); await until(`total === ${all - 2}`); await click(tickOf(pg(2))); await click('#pHide'); await until(`total === ${all - 4}`);
    await ev('$("toast").hidden = true'); await key('z', mod); await until(`total === ${all - 2}`); await key('z', mod); await until(`total === ${all}`);
  });
  await test('undo waits its turn, takes back what came last, and forgets nothing that did not work', async () => {
    const order = () => ev('S.book.shots.map(s => s.id).join()'), ids = await order(), all = await total();
    await shoot(); const with1 = await order(); await click(tickOf(pg(1))); await click('#pHide'); await until(`total === ${all}`);
    await ev('(takeBack(), takeBack(), 1)'); await until(`S.book.shots.map(s => s.id).join() === '${ids}' && total === ${all}`); await ev('(takeForth(), takeForth(), 1)'); await until(`S.book.shots.map(s => s.id).join() === '${with1}' && total === ${all}`); assert.equal(await ev('redone.length'), 0);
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
    await click(pg(1)); await click('#vCaps > div:nth-child(1) button:not(.fine)'); await until('list[0].p.hidden'); assert.equal(await out(), 'true,false');
    await click('#vRot'); await until(`${own}?.turn === 90 && ${idle}`); assert.equal(await out(), 'true,false'); await click('#vRot'); await until(`${own}?.rotate === (S.book.options.rotate + 180) % 360 && ${own}.turn === 0 && ${idle}`); assert.equal(await out(), 'false,true'); await picture('upside-down');
    await key('z', mod); await until(`${own}?.turn === 90 && ${idle}`); assert.equal(await out(), 'true,false'); await key('z', mod); await until(`!${own} && ${idle}`);
    // Each page turned by itself comes to the same, and what is chosen stays chosen.
    await click('#vScope button:nth-child(2)'); await click('#vRot'); await click('#vRot'); await until(`${own}?.each[0].turn === 180 && ${idle}`); await click('#vScope button:nth-child(3)'); await click('#vRot'); await click('#vRot'); await until(`${own}?.rotate === (S.book.options.rotate + 180) % 360 && ${idle}`); assert.equal(await out(), 'false,true'); assert.equal(await ev('$("vScope").children[1].getAttribute("aria-pressed")'), 'true');
    for (let i = 0; i < 4; i++) await key('z', mod); await until(`!${own} && ${idle}`); await key('z', mod); await until('!list[0].p.hidden'); await key('Escape'); await until('!looking');
  });
  await test('where Space is asked for, it takes the photo', async () => {
    const on = () => ev('document.activeElement.id'), n = await ev('S.book.shots.length');
    const tile = async () => { await ev('(focusKey = list[2].s.id, grid(), focusTile(), 1)'); await key('Enter'); await until('$("viewer").open'); };
    for (const [b, armed] of [['vIns', 'S.scanner.before'], ['vRe', 'S.scanner.retake']]) { await tile(); await ev(`($('${b}').focus(), 1)`); await key('Enter'); await until(armed); await until('document.activeElement.id === "shoot"', 3000); await key('Escape'); await until(`!${armed}`); }
    // Also when the browser tells that the viewer is closed only after all that.
    await tile(); await ev(`(() => { $('viewer').onclose = () => setTimeout(() => { closed(); window.late = true; }, 500); window.late = false; $('vRe').focus(); return 1; })()`); await key('Enter'); await until('late'); assert.equal(await on(), 'shoot'); await key('Escape'); await until('!S.scanner.retake');
    await tile(); await ev('(late = false, 1)'); await key('Escape'); await ev('($("optsBtn").focus(), 1)'); await until('late'); assert.equal(await on(), 'optsBtn'); await ev('(() => { $("viewer").onclose = closed; return 1; })()');
    await tile(); await ev('($("vIns").focus(), 1)'); await key('Enter'); await until('S.scanner.before && document.activeElement.id === "shoot"'); await key(' '); await until(`S.book.shots.length === ${n + 1} && ${idle}`); await key('Escape'); await until('$("armed").hidden'); await key('z', mod); await until(`S.book.shots.length === ${n} && ${idle}`); await on();
  });
  await test('a page that is fine gives the focus to nothing that would change one', async () => {
    const [a, b] = await ev('[list[1].key, list[3].key]'); await wrong({ [a]: { gap: [7, 16] }, [b]: { gap: [17, 26] } });
    await ev('(keyed = true, $("warnGo").focus(), 1)'); await key('Enter'); await until('$("viewer").open'); const first = await ev('cur'); await ev('([...document.querySelectorAll("#vCaps .fine")].find(b => !b.hidden).focus(), 1)'); await key('Enter'); await until(`cur !== '${first}'`); await until('document.activeElement.className === "fine"', 3000);
    await key('Enter'); await until('!toCheck.length'); await wait(200); assert.equal(await ev('document.activeElement.id'), 'vWrap'); await key('Escape'); await until('!looking'); for (const _ of 'ab') await key('z', mod); await until('toCheck.length === 2'); await honest();
  });
  await test('whoever uses the keys goes on from where they were', async () => {
    const on = () => ev('document.activeElement.id || document.activeElement.className.split(" ")[0]'), n = await ev('S.book.shots.length'), books = await ev('S.books.length'), all = await total();
    await ev('(window.heardAll = [], new MutationObserver(() => { const m = $("say").textContent; if (m) heardAll.push(m); }).observe($("say"), { childList: true }), 1)'); const heard = async () => { await wait(400); const l = await ev('heardAll.join("|")'); await ev('(heardAll.length = 0, 1)'); return l; };
    await key('Tab'); await ev('(focusKey = list[2].s.id, grid(), focusTile(), 1)'); await key(' '); await ev('($("pMove").focus(), 1)'); await key('Enter'); await until('$("mover").open'); await ev('($("moveTitle").focus(), $("moveTitle").value = "Keys", 1)'); await key('Enter');
    await until(`S.books.length === ${books + 1} && S.book.shots.length === ${n - 1} && !$("mover").open`); await wait(200); assert.equal(await on(), 'shot'); // not at the undo, which the next key would press
    await key('z', mod); await until(`S.books.length === ${books} && S.book.shots.length === ${n} && ${idle}`);
    await ev('(focusKey = list.at(-1).s.id, grid(), focusTile(), 1)'); await key('Enter'); await until('$("viewer").open'); await ev('(open(list[0].key), 1)'); await key('Escape'); await until('!$("viewer").open'); await wait(200); assert.equal(await ev('((a, b) => a.top >= b.top && a.bottom <= b.bottom)(document.activeElement.getBoundingClientRect(), scroller.getBoundingClientRect())'), true);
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
    await click('#export'); assert.match(await text('#exWarn'), /^1 photo failed\. Its pages will be missing\./); await picture('export-warning'); await key('Escape'); await click('(document.querySelector(".shot:not(:has(.bad)) .tick"))'); await click('#pExport'); assert.equal(await shown('#exNote'), false); await click('#exWhich input[value=all]'); assert.equal(await shown('#exNote'), true); // only what goes into the file counts
    await click('#exCheck'); await until('$("viewer").open'); await ev('clear()'); await ev('open(list.find(x => x.s.status === "error").key)'); assert.match(await text('#vCaps'), /^No page found/); await picture('failed-viewer'); await key('Delete'); await until(`S.book.shots.length === ${n}`); await key('Escape'); assert.equal(await ev('lost'), 0);
  });
  await test('book settings are applied to every page', async () => { await click('#optsBtn'); await picture('settings'); await ev('window.tops = new Set, window.watch = setInterval(() => tops.add($("optsBtn").getBoundingClientRect().top), 5)'); await click('#opts [data-v=gray]'); await until(`S.book.options.color === 'gray' && ${idle}`, 180000); assert.match(await ev('$("optsBtn").title'), /Gray/); await click('#opts [data-v=color]'); await until(`S.book.options.color === 'color' && ${idle}`, 180000); await ev('clearInterval(watch)'); assert.equal(await ev('tops.size'), 1); await key('Escape'); assert.equal(await shown('#opts'), false); });
  await test('the shutter works beside the open settings, and they close when the keyboard moves on', async () => {
    const n = await ev('S.book.shots.length'), o = await ev('JSON.stringify(S.book.options)'); await click('#optsBtn'); await key(' '); await until(`S.book.shots.length === ${n + 1} && ${idle}`); assert.equal(await ev('JSON.stringify(S.book.options)'), o); await key('Escape'); assert.equal(await shown('#opts'), false);
    // A message is beside the settings, not on them.
    await key('z', mod); await until(`S.book.shots.length === ${n}`); await click('#optsBtn'); await key('z', process.platform === 'darwin' ? 12 : 10); await until(`S.book.shots.length === ${n + 1} && ${idle}`); assert.equal(await shown('#toast'), true); assert.equal(await ev('(() => { const [a, b] = [$("toast"), $("opts")].map(e => e.getBoundingClientRect()); return a.right <= b.left || b.right <= a.left; })()'), true); await picture('beside-settings'); await key('Escape');
    await ev('$("gear").focus()'); await key('Tab'); await key('Tab', 8); await key('Enter'); assert.equal(await ev('document.activeElement.id + document.activeElement.matches(":focus-visible")'), 'langtrue'); await key('Tab'); await key('Tab'); assert.equal(await shown('#prefs'), true); await key('Tab'); assert.equal(await shown('#prefs'), false); assert.equal(await ev('document.activeElement.id'), 'gear'); await ev('document.activeElement.blur()');
  });
  await test('a book that reads right to left runs that way', async () => { await click('#optsBtn'); await click('[data-opt=swapLR]'); await until(`S.book.options.swapLR && ${idle}`, 180000); await key('Escape'); const [a, b] = [await place(pg(1)), await place(pg(2))]; assert.ok(a[0] > b[0]); assert.deepEqual(await ev('[picking, sel.size, $("opts").hidden]'), [false, 0, true]); await picture('right-to-left'); await click(pg(1)); await click('#vPrev'); assert.match(await text('#vPos'), /^Pages 3–4/); await key('ArrowRight'); assert.match(await text('#vPos'), /^Pages 1–2/); assert.equal(await ev('$("vNext").ariaDisabled'), 'true'); await key('Escape'); await click(tickOf(pg(1))); assert.deepEqual(await ev('picks().map(x => x.p.side)'), ['R', 'L']); await click('#optsBtn'); await click('[data-opt=swapLR]'); await until(`!S.book.options.swapLR && ${idle}`, 180000); await key('Escape'); assert.deepEqual(await ev('picks().map(x => [x.no, x.p.side])'), [[1, 'L'], [2, 'R']]); await key('Escape'); });
  await test('the projector turns, freezes and draws', async () => {
    await click('#project'); await until('!stage.hidden && $("sImg").naturalWidth'); await key('r'); assert.equal(await ev('V.a'), 90); await key(' '); assert.equal(await shown('#sHold'), true); await key(' '); await key('p'); await click('#sMove'); assert.equal(await ev('$("sInk").children.length'), 1);
    const [x, y] = await place('#sMove'); await mouse('mousePressed', [20, 60]); for (let i = 1; i < 9; i++) await mouse('mouseMoved', [20 + i * x / 8, 60 + i * y / 8]); await mouse('mouseReleased', [20 + x, 60 + y]);
    assert.equal(await ev('getSelection().isCollapsed'), true); // drawing marks nothing, in WebKit neither:
    const css = await ev('fetch("app.css").then(r => r.text())'); assert.equal(css.match(/[^-]user-select:/g).length, css.match(/-webkit-user-select:/g).length); const lines = await ev('$("sInk").children.length'); await key('z', mod); assert.equal(await ev('$("sInk").children.length'), lines - 1);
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
    await click('#freshBook'); await until('S.books.length === 2 && !S.book.shots.length'); await shoot(); assert.equal(await total(), 2); await click('#booksBtn'); await picture('books'); await click('#bookList li:nth-child(1) .icon'); assert.equal(await shown('.acts'), true); await click('(() => [...document.querySelectorAll("#bookList .open")].find(b => b.innerText.includes("First book")))()'); await until('S.book.title === "First book"'); await ev('(toEnd(), 1)');
  });
  await test('a title is never lost, and a book thrown away comes back', async () => {
    await click('#title'); await ev('$("title").select()'); await key('Delete'); await key('Enter'); assert.equal(await ev('$("title").value'), 'First book'); const id = await ev('bookId'), n = await total(), k = await ev('S.books.length');
    await click('#booksBtn'); await click('(() => [...document.querySelectorAll("#bookList li")].find(b => b.innerText.includes("First book")).querySelector(".icon"))()'); await click('.acts button:last-child'); await until(`S.books.length === ${k - 1} && !S.book && !S.scanner.book`); await key('Escape'); await picture('no-book'); await key('z', mod); await until(`bookId === '${id}' && total === ${n}`);
  });
  await test('a book on its way to the Trash is in the list, and a click beside a button closes nothing', async () => {
    const id = await ev('bookId'), n = await total(); await click('#booksBtn'); await click('(() => [...document.querySelectorAll("#bookList li")].find(b => b.innerText.includes("First book")).querySelector(".icon"))()'); const k = await ev('S.binned.length'); await click('.acts button:last-child'); await until(`S.binned.length === ${k + 1} && !S.book && undone.at(-1)?.bin`); await ev('undone.length = 0'); await picture('binned');
    const [x, y, w] = await ev('(r => [r.left, r.top, r.width])($("books").getBoundingClientRect())'); for (const at of [[x + 6, y + 6], [x + w / 2, y + 8]]) { await mouse('mousePressed', at); await mouse('mouseReleased', at); } assert.equal(await ev('$("books").open'), true);
    await click('(() => [...document.querySelectorAll("#bookList li")].find(b => b.innerText.includes("“First book” will go to the Trash")).querySelector("button"))()'); await until(`S.binned.length === ${k}`); assert.equal(await text('#toastMsg'), 'Put back: “First book”.'); await click('(() => [...document.querySelectorAll("#bookList .open")].find(b => b.innerText.includes("First book")))()'); await until(`bookId === '${id}' && total === ${n}`);
    await click('#booksBtn'); await mouse('mousePressed', [x - 20, y + 20]); await mouse('mouseReleased', [x - 20, y + 20]); await until('!$("books").open');
  });
  await test('photos of other kinds are imported, other files are named', async () => {
    const n = await ev('S.book.shots.length'); await ev('(async () => { const c = Object.assign(document.createElement("canvas"), { width: 1800, height: 1400 }), g = c.getContext("2d"); g.scale(2, 2); g.fillRect(0, 0, 900, 700); g.fillStyle = "#fff"; g.fillRect(150, 80, 600, 540); const png = await new Promise(f => c.toBlob(f, "image/png")); await importFiles([new File([png], "a.png", { type: "image/png" }), new File(["x"], "b.txt", { type: "text/plain" }), new File(["x"], "c.jpg", { type: "image/jpeg" })]); })()');
    assert.deepEqual((await text('#toastMsg')).split('\n'), ['Imported 1 photo.', '2 files were not imported: b.txt, c.jpg']);
    // They are listed until somebody has seen to them, or they have come in.
    assert.equal(await text('#refusedMsg'), '2 files were not imported'); await click('#refusedGo'); assert.deepEqual(await ev('[...document.querySelectorAll("#fileList li")].map(l => l.innerText.split("\\n"))'), [['b.txt', 'Not a photo'], ['c.jpg', 'The file is damaged, or of a kind that cannot be read here. JPEG and PNG can.']]); await picture('not-imported'); await key('Escape'); assert.equal(await shown('#refused'), true);
    await goods(); await ev('(async () => importFiles([new File([await good(600)], "c.jpg", { type: "image/jpeg" })]))()'); assert.equal(await text('#refusedMsg'), '1 file was not imported'); await click('#refusedGo'); await click('#filesDone'); assert.equal(await shown('#refused'), false); await key('z', mod); await until(`S.book.shots.length === ${n + 1} && !importing`);
    await until(`S.book.shots.length === ${n + 1} && ${idle}`); assert.equal(await ev('S.book.shots.at(-1).status'), 'done'); errors.splice(0, Infinity, ...errors.filter(e => !/\/import$/.test(e))); // c.jpg, as it should
  });
  await test('photos from files go where the next one goes, and those that failed are told', async () => {
    const ids = await ev('S.book.shots.map(s => s.id)'); await goods();
    await click(pg(3)); await click('#vIns'); await until('S.scanner.before'); const before = await ev('S.scanner.before'), at = ids.indexOf(before); await ev('(async () => importFiles([await good(600), await good(590)]))()'); await until(`S.book.shots.length === ${ids.length + 2} && ${idle}`); const now = await ev('S.book.shots.map(s => s.id)'); assert.deepEqual([...now.slice(0, at), ...now.slice(at + 2)], ids); await until('/^Inserted: /.test($("armedMsg").textContent)'); await key('Escape'); await until('$("armed").hidden');
    await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${ids}'`); await key('z', mod + 8); await until(`S.book.shots.map(s => s.id).join() === '${now}'`); await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${ids}' && ${idle}`);
    await ev('(async () => importFiles([await good(600), await good(0)]))()'); await until('/^Imported 1 photo.\\n1 photo failed: none.jpg$/.test($("toastMsg").textContent)'); await picture('import-failed'); await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${ids}' && ${idle}`);
  });
  await test('jumps in the printed page numbers are pointed out', async () => {
    const key3 = await ev('list[4].key'); await wrong({ [key3]: { gap: [7, 16] } }); assert.match(await text(`[data-key="${key3}"] .cap`), /Printed numbers jump 7 → 16/); assert.match(await text('#warnMsg'), /to check/); await picture('gap'); await click(`(document.querySelector('[data-key="${key3}"]'))`); assert.match(await text('#vCaps'), /Printed numbers jump 7 → 16. Pages may be missing/); await click('#vCaps > div:nth-child(1) .fine'); await until('!list[4].gap'); await key('Escape');
    // Only what was seen is fine: what turns up later about the same page is told, and that alone.
    await wrong({ [key3]: { covered: true } }); await ev(`(open('${key3}'), 1)`); await click('#vCaps .fine'); await until('!toCheck.length'); await wrong({ [key3]: { covered: true, gap: [2, 9] } }); assert.deepEqual(await ev('toCheck.map(x => x.key)'), [key3]); assert.match(await text('#vCaps .flag'), /^Printed numbers jump 2 → 9\./);
    await wrong({ [key3]: { covered: true, glare: true } }); assert.deepEqual((await text('#vCaps .flag')).split('\n').map(l => l.split(' ').slice(0, 2).join(' ')), ['Fingers may', 'A lamp']); await picture('two-reasons'); await key('Escape'); await honest(); for (const _ of 'ab') await key('z', mod); await until('!S.book.shots.some(s => s.fine)');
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
    assert.notEqual(sizes[0], sizes[1]); await until(`!importing && S.book.shots.length === 2 && ${idle}`, 180000); assert.match(await text('#toastMsg'), /^Imported 2 photos\.\n1 file was not imported: notes\.txt$/);
    assert.deepEqual(await ev('Promise.all(S.book.shots.map(async s => (await (await fetch(`/raw/${bookId}/${s.id}`)).blob()).size))'), sizes);
    await ev('(undone.pop(), 1)'); await key('z', mod); await until('/^There are pages in this book/.test($("toastMsg").textContent)'); assert.equal(await ev('bookId'), made); assert.equal(await ev('S.book.shots.length'), 2); errors.splice(0, Infinity, ...errors.filter(e => !/\/trash$/.test(e))); // as it should
    const [one, two] = await ev('S.book.shots.map(s => s.id)'); await click(tickOf(pg(3))); await click('#pMove');
    await click(`(() => [...document.querySelectorAll("#moveList .open")].find(b => b.innerText.includes("First book")))()`); await until(`S.book.shots.map(s => s.id).join() === '${one}'`);
    // The trash of this computer is not for tests: only what would be asked for is looked at.
    await ev(`openBook('${from}')`); await until(`S.book.id === '${from}'`); await ev('(() => { const f = fetch; window.asked = []; window.fetch = (u, o) => /trash$/.test(u) ? (window.asked.push(u), Promise.resolve(new Response("{}"))) : f(u, o); window.fetchAgain = () => { window.fetch = f; }; })()');
    await click('#booksBtn'); const row = `[...document.querySelectorAll("#bookList li")][S.books.findIndex(b => b.id === '${made}')]`; await click(`(${row}.querySelector(".icon:last-child"))`); await click(`([...${row}.querySelectorAll(".acts button")].at(-1))`);
    await until('window.asked.length'); assert.deepEqual(await ev('window.asked'), [`/api/books/${made}/trash`]); await ev('fetchAgain()'); await key('Escape');
    await until(`S.book.id === '${from}' && total === ${had + 2} && S.book.shots.at(-1).id === '${two}' && ${idle}`);
  });
  // The interface does one thing after the other. What each was about must not change while it waits.
  const all3 = () => ev('S.book.shots.map(s => s.id)'), tick = id => `.shot[data-id="${id}"] .tick`, slowly = ms => ev(`(() => { const real = api; api = async (p, b) => { if (/options$/.test(p)) await new Promise(f => setTimeout(f, ${ms})); return real(p, b); }; window.apiAgain = () => { api = real; }; })()`);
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
    const n = await total(); await click(tickOf(pg(1))); await click('#pMove'); assert.equal(await ev('$("moveGo").disabled'), true);
    await ev('$("moveAfter").focus()'); await send('Input.insertText', { text: '1' }); await click('#moveGo'); assert.match(await text('#moveNote'), /^Page 1 is one of those/); await until('$("say").textContent === $("moveNote").textContent && $("say").parentNode === $("mover")'); await picture('refused-move');
    await ev('$("moveAfter").select()'); await send('Input.insertText', { text: '9999' }); await click('#moveGo'); await until('$("moveNote").textContent === "There is no page 9999."'); await key('Escape');
    await click('#pHide'); await until(`total === ${n - 2}`); await click('#booksBtn'); assert.equal(await ev('$("toast").parentNode === $("books")'), true); await click('#undo'); await until(`total === ${n}`); assert.equal(await ev('$("books").open'), true); await key('Escape');
  });
  await test('small and dark windows hold everything', async () => {
    const over = () => ev('[...document.querySelectorAll("header > *, #controls > *, #more > *, #tools > *")].filter(e => e.checkVisibility() && e.getBoundingClientRect().right > innerWidth + 1).map(e => e.id || e.className).join()');
    await look(900, 640, true); await picture('small-dark'); assert.equal(await over(), ''); await click(pg(1)); await look(680, 430, true); await key('c'); await wait(300); await picture('tiny-viewer'); assert.equal(await ev('wrap.clientHeight >= innerHeight / 2'), true); await ev('$("vDel").scrollIntoView()'); assert.equal(await ev('(r => r.bottom <= innerHeight + 1 && r.top >= 0)($("vDel").getBoundingClientRect())'), true); await key('Escape'); await look(900, 640, true); await click('#connect'); await until('frames'); await picture('small-scan'); assert.equal(await over(), ''); assert.equal(await ev('(r => r.height > 150)($("view").getBoundingClientRect())'), true);
  });
  for (const l of ['zh-Hant', 'zh-Hans']) await test('everything is shown in ' + l, async () => {
    await look(1360, 860, l === 'zh-Hans'); await ev(`keep('lang', '${l}')`); await reload(`lang === '${l}' && list.length`); await until('frames');
    const english = () => ev('[...document.querySelectorAll("button,label,p,h2,h3,span,strong,legend,[aria-label],[placeholder]")].filter(e => e.checkVisibility() && !e.closest(".open,#title,#lang,#exDir")).flatMap(e => [...[...e.childNodes].filter(c => c.nodeType === 3).map(c => c.data), e.getAttribute("aria-label") || "", e.getAttribute("placeholder") || ""]).filter(s => /[a-z]{3,}/i.test(s.replace(/PDF|JPEG|Finder|macOS|First book|Second book|USB|Esc/g, ""))).join(" | ")');
    assert.equal(await english(), ''); await picture(l); await click(pg(1)); assert.equal(await english(), ''); await picture(l + '-viewer'); await key('Escape'); await click('#optsBtn'); assert.equal(await english(), ''); await key('Escape'); await click('#export'); assert.equal(await english(), ''); await picture(l + '-export'); await key('Escape'); await click('#gear'); await click('#prefs summary'); assert.equal(await english(), ''); await picture(l + '-keys'); await key('Escape');
  });
  await test('another language is gone on with, and Space works what a screen reader has reached', async () => {
    // A page to be taken again is so after that, too.
    const again = await ev('S.book.shots[0].id'); await ev(`(retake('${again}'), 1)`); await until(`S.scanner.retake === '${again}'`);
    await ev('($("lang").value = "en", $("lang").onchange({ target: $("lang") }), 1)'); await until('typeof S === "object" && S && lang === "en" && list.length'); await until('document.activeElement.id === "gear" && $("say").textContent.includes("Language: English")'); assert.equal(await ev('S.scanner.retake'), again); assert.equal(await shown('#armed'), true); await ev('(over(), 1)'); await until('!S.scanner.retake');
    await ev('($("booksBtn").focus(), 1)'); const n = await ev('S.book.shots.length'); await key(' '); await until('$("books").open'); await key('Escape'); assert.equal(await ev('S.book.shots.length'), n); await until('frames'); await key('Escape'); await until('document.activeElement.id === "shoot"');
  });
  await test('no button takes the place of another when a warning comes or goes', async () => {
    const at = `(() => { const keep = S, two = list.find(x => x.s.pages.length === 2 && x.s.status === 'done').s.id, r = [], box = b => { const q = b.getBoundingClientRect(); return [q.left, q.top, q.width].map(Math.round).join(); };
      open(two); for (const bad of [[], [0], [1], [0, 1]]) { const next = structuredClone(keep); next.gaps = []; next.book.shots.find(s => s.id === two).pages.forEach((p, i) => Object.assign(p, { blurred: false, glare: false, fine: false, hidden: false, covered: bad.includes(i) })); S = next; render(next);
        const l = [...$('vCaps').children].map(d => [...d.querySelectorAll('button')]); r.push([l.map(b => box(b[0])).join(' | '), l.every(b => { const q = b[1].getBoundingClientRect(), on = document.elementFromPoint(q.left + q.width / 2, q.top + q.height / 2)?.closest('button'); return b[1].hidden ? !on : on === b[1]; })]); }
      S = keep; render(keep); $('viewer').close(); return r; })()`;
    for (const w of [1360, 1000, 700]) { await look(w, 860); const r = await ev(at); assert.equal(new Set(r.map(x => x[0])).size, 1, `at ${w}: ${r.map(x => x[0]).join('\n')}`); assert.deepEqual(r.map(x => x[1]), [true, true, true, true], 'at ' + w); } await look(1360, 860);
  });
  await test('it is said that Space selects while the keys are among the pages', async () => {
    await ev('(focusKey = list[1].s.id, grid(), focusTile())'); await key('ArrowRight'); await until('/^Space selects pages now/.test($("shot").textContent)', 5000); assert.equal(await shown('#shoot kbd'), false); await picture('space-selects');
    const n = await ev('S.book.shots.length'); await key(' '); assert.equal(await ev('sel.size'), 1); await key('Escape'); assert.equal(await ev('sel.size'), 0); /* once is enough, as it says there */ assert.deepEqual(await ev('[document.activeElement.id, $("shot").hidden]'), ['shoot', true]); assert.equal(await shown('#shoot kbd'), true); assert.equal(await ev('S.book.shots.length'), n);
  });
  await test('everything removed is put back at once, and that is one step', async () => {
    const ids = await ev('S.book.shots.map(s => s.id).join()'), gone = await ev('(S.book.removed || []).length'), two = await ev('S.book.shots.slice(0, 2).map(s => s.id)'); await ev(`askRemove(${JSON.stringify(two)})()`); await until(`(S.book.removed || []).length === ${gone + 2} && ${idle}`);
    const left = await ev('S.book.shots.map(s => s.id).join()'); await ev('$("goneBtn").click()'); await until('$("gone").open'); await picture('put-all-back'); await click('#goneAll'); await until(`!S.book.removed?.length && !$("gone").open && ${idle}`); assert.equal(await ev('S.book.shots.filter(s => ' + JSON.stringify(two) + '.includes(s.id)).length'), 2);
    await key('z', mod); await until(`(S.book.removed || []).length === ${gone + 2} && ${idle}`); assert.equal(await ev('S.book.shots.map(s => s.id).join()'), left); await key('z', mod); await until(`(S.book.removed || []).length === ${gone} && ${idle}`); assert.equal(await ev('S.book.shots.map(s => s.id).join()'), ids);
  });
  await test('pages can be dropped between the photos, beside them and below the last one', async () => {
    const r = await ev(`(() => { hush(); scroller.scrollTop = scroller.scrollHeight; const l = [...$('grid').querySelectorAll('.shot')], q = b => b.getBoundingClientRect(), a = l.at(-2), b = l.at(-1); carried = [l[0].dataset.id];
      const over = (x, y) => { document.elementFromPoint(x, y).dispatchEvent(new DragEvent('dragover', { clientX: x, clientY: y, bubbles: true, cancelable: true, dataTransfer: new DataTransfer() })); return spot && [spot[0] === a.dataset.id ? 'a' : spot[0] === b.dataset.id ? 'b' : '?', spot[1]]; };
      const same = Math.abs(q(a).top - q(b).top) < 4, out = [same ? over((q(a).right + q(b).left) / 2 - 2, q(a).bottom - 40) : ['a', 1], over(q(b).right + 6, q(b).bottom - 40), over(q(b).left + q(b).width * .75, Math.min(q(b).bottom + 8, innerHeight - 4)), over(q(b).left + 5, Math.min(q(b).bottom + 8, innerHeight - 4))]; drop(null); carried = null; return out; })()`);
    assert.deepEqual(r, [['a', 1], ['b', 1], ['b', 1], ['b', 1]]);
  });
  await test('what belongs to one book does not show in another', async () => {
    const one = await ev('bookId'); await ev('newBook("Other")'); await until('S.book.title === "Other"'); const other = await ev('bookId'); await ev(`openBook('${one}')`); await until(`S.book.id === '${one}'`);
    // The photo comes when another book is open already.
    const n = await ev('S.book.shots.length'); await ev(`(shoot(), openBook('${other}'))`); await until(`S.books.find(b => b.id === '${one}').pages > 0 && !S.scanner.taking && ${idle}`); await wait(300); assert.equal(await ev('$("shot").hidden'), true); assert.equal(await ev('S.book.shots.length'), 0);
    await ev(`openBook('${one}')`); await until(`S.book.id === '${one}' && S.book.shots.length === ${n + 1} && ${idle}`); assert.deepEqual(await ev('[newest === S.book.shots.at(-1).id, $("lastName").textContent.startsWith("Last capture")]'), [true, true]);
    // An empty book warns of nothing.
    await ev(`openBook('${other}')`); await until(`S.book.id === '${other}'`); await ev('(asked = true, render(S))'); assert.equal(await ev('$("target").classList.contains("ask") || /has 0/.test($("targetMsg").textContent)'), false); await ev(`(asked = false, openBook('${one}'))`); await until(`S.book.id === '${one}'`);
    // The export goes on, and says whose it is.
    await ev('$("export").click()'); await click('#exGo'); await until('S.exporting || !$("exDone").hidden'); await ev(`(() => { const p = S.exporting || { book: '${one}', of: 4, read: 0, written: 1 }; const next = structuredClone(S); next.exporting = p; next.book = null; const at = bookId; bookId = '${other}'; S = next; naming(); window.whose = $('exportName').textContent; bookId = at; return 1; })()`); assert.match(await ev('whose'), /^Export: “.+”$/); await ev('refresh()'); await until('!$("exDone").hidden', 90000); await key('Escape');
  });
  await test('a second key press starts no second book, and what was opened since stays open', async () => {
    const n = await ev('S.books.length'); await click('#booksBtn'); await ev('$("newTitle").focus()'); await send('Input.insertText', { text: 'Once' }); await ev('($("newBook").requestSubmit(), $("newBook").requestSubmit(), 1)'); await until('S.book?.title === "Once"'); await wait(400); assert.equal(await ev('S.books.length'), n + 1);
    const once = await ev('bookId'), other = await ev(`S.books.find(b => b.id !== bookId && b.pages).id`); await click('#booksBtn'); await click('(() => [...document.querySelectorAll("#bookList li")].find(b => b.innerText.includes("Once")).querySelector(".icon"))()'); await click('.acts button:last-child'); await until('!S.book'); await key('Escape');
    await ev(`openBook('${other}')`); await until(`S.book?.id === '${other}'`); await key('z', mod); await until(`S.books.some(b => b.id === '${once}')`); await wait(300); assert.equal(await ev('bookId'), other);
  });
  await test('photos that are still coming in are not lost by leaving', async () => {
    assert.deepEqual(await ev('[false, true].map(on => { const was = importing; importing = on; const e = new Event("beforeunload", { cancelable: true }); dispatchEvent(e); importing = was; return e.defaultPrevented; })'), [false, true]);
  });
  await test('a number is not said before it is certain', async () => {
    await ev(`(() => { window.real ??= api; api = async (p, x) => { const r = await real(p, x); if (p.startsWith('state') && r.book) r.book.shots[0].status = 'queued'; return r; }; window.larges = []; window.hears = new MutationObserver(() => larges.push($('shot').textContent)); hears.observe($('shot'), { childList: true }); document.activeElement.blur(); return 1; })()`);
    const n = await ev('S.book.shots.length'); await key(' '); await until(`S.book.shots.length === ${n + 1} && S.book.shots.at(-1).status === 'done'`); await wait(500); const l = await ev('(hears.disconnect(), api = real, larges)'); await ev('refresh()'); assert.ok(l.some(m => /^[✓⚠]/.test(m)), l.join('|')); assert.ok(l.every(m => !/\d/.test(m)), l.join('|'));
  });
  await test('every jump of the page numbers is said while one captures, also one that shows only later', async () => {
    const back = await ev('bookId'); await ev('newBook("Jumps")'); await until('S.book.title === "Jumps"');
    // As it is with a real book: a number proves to be wrong when one or two more have been read.
    await ev(`(() => { window.real ??= api; api = async (p, x) => { const r = await real(p, x); if (p.startsWith('state') && r.book) { const s = r.book.shots; r.reading = +(s.at(-1)?.status === 'queued'); r.gaps = s.flatMap((q, i) => i && s.length > i + 1 + i % 2 && s[i + 1 + i % 2].status !== 'queued' ? [{ page: q.id + '/0', from: 9, to: 8 }] : []); } return r; }; return 1; })()`);
    await ev('(window.spoken = [], window.hears = new MutationObserver(() => spoken.push($("say").textContent)), hears.observe($("say"), { childList: true }), document.activeElement.blur(), 1)');
    for (let i = 1; i <= 7; i++) { await key(' '); await until(`S.book.shots.length === ${i} && ${idle} && !S.reading`, 60000); await wait(400); }
    const jumps = await ev('list.filter(x => x.gap).map(x => x.no)'), said = (await ev('spoken.join("|")')).match(/Page \d+: printed number/g) || []; await ev('(hears.disconnect(), api = real, 1)'); await ev('refresh()');
    assert.deepEqual(jumps, [3, 5, 7, 9]); assert.deepEqual(said.map(m => +m.match(/\d+/)[0]), jumps);
    // A number typed goes there, and a control at its end keeps the focus and does nothing.
    await key('1'); await key('2'); assert.deepEqual(await ev('[focusKey, document.activeElement.dataset.id || document.activeElement.id]'), Array(2).fill(await ev('list.find(x => x.no === 12).s.id')));
    await key('Enter'); await until('$("viewer").open'); await wait(1600); await key('9'); await until('cur === list.find(x => x.no === 9).s.id'); await key('Tab'); await ev('($("vNext").focus(), 1)');
    for (let i = 0; i < 8; i++) await key('Enter'); assert.deepEqual(await ev('[cur === S.book.shots.at(-1).id, document.activeElement.id]'), [true, 'vNext']); await key('Escape'); await until('!$("viewer").open');
    await ev(`(window.first = '${back}', 1)`);
  });
  await test('whatever is done between two digits ends the number', async () => {
    const at = () => ev('nos(focusKey)'); await wait(1600);
    for (const between of [() => key('ArrowRight'), () => key('Escape'), () => key('a', mod), () => click('#lastName')]) {
      await key('1'); assert.equal(await at(), '1–2'); await between(); await key('3'); assert.equal(await at(), '3–4'); await ev('(clear(), 1)'); await wait(1600);
    }
    await key('1'); await key('0'); assert.equal(await at(), '9–10'); await wait(1600);
  });
  await test('two presses in a moment do a thing once', async () => {
    // Two photos in a row have something wrong; one of them is said to be fine.
    const [a, b] = await ev('S.book.shots.slice(0, 2).map(s => s.id)'); await wrong({ [a + '/0']: { gap: [1, 9] }, [b + '/0']: { gap: [11, 19] } });
    await ev(`(open('${a}'), $('vCaps').querySelector('.fine').focus(), byKeys(true), 1)`); const fine = () => ev(`['${a}', '${b}'].map(id => !list.some(x => x.s.id === id && x.gap))`); assert.deepEqual(await fine(), [false, false]);
    await twice('Enter'); await until(`cur === '${b}'`); await wait(500); assert.deepEqual(await fine(), [true, false]);
    await key('Enter'); await until('!toCheck.length'); await key('Escape'); await key('z', mod); await key('z', mod); await until('toCheck.length === 2'); await honest();
    // Moved once, and that can be undone.
    const n = await ev('S.books.length'), ids = await ev('S.book.shots.map(s => s.id).join()'); await click(`(cards.get('${a}').querySelector('.tick'))`); await click('#pMove'); await click('#moveTitle'); await send('Input.insertText', { text: 'Only one' }); await twice('Enter');
    await until(`S.books.length === ${n + 1} && !$("mover").open`); await wait(400); assert.match(await text('#toastMsg'), /^Moved 2 pages to “Only one”/); assert.equal(await shown('#undo'), true); assert.equal(await ev('S.books.length'), n + 1);
    // In that book there is nothing older to undo; it is said where the move can be.
    const here = await ev('bookId'), there = await ev('S.books.find(b => b.title === "Only one").id'); await ev(`openBook('${there}')`); await until(`S.book?.id === '${there}' && ${idle}`); await shoot(); await ev(`askRemove([S.book.shots[1].id])()`); await until('S.book.shots.length === 1');
    await key('z', mod); await until('S.book.shots.length === 2'); await key('z', mod); await until('S.book.shots.length === 1'); await key('z', mod); await until('/came from “Jumps”/.test($("toastMsg").textContent)'); await click('#undo'); await until(`S.book?.id === '${here}'`);
    await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${ids}' && ${idle}`);
    // Moved once more, it is said there again.
    await key('z', mod + 8); await until(`S.book.shots.length < ${ids.split(',').length}`); await ev(`openBook('${there}')`); await until(`S.book?.id === '${there}' && ${idle}`); await key('z', mod); await until('/came from “Jumps”/.test($("toastMsg").textContent)'); await click('#undo'); await until(`S.book?.id === '${here}'`); await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${ids}' && ${idle}`);
    // The focus goes to a page then, which the second press neither opens nor selects.
    for (const k of ['Enter', ' ']) { const n = await ev('S.book.shots.length'); await click(`(cards.get(list[2].s.id).querySelector('.tick'))`); await ev('(byKeys(true), $("pDel").focus(), 1)'); await twice(k); await until(`S.book.shots.length === ${n - 1}`); await wait(500); assert.deepEqual(await ev('[$("viewer").open, sel.size]'), [false, 0], k); await key('z', mod); await until(`S.book.shots.length === ${n} && ${idle}`); }
  });
  await test('a book thrown away again and again never takes the place of the one that is open', async () => {
    const here = await ev('bookId'); await ev('newBook("Thrown")'); await until('S.book?.title === "Thrown"'); const it = await ev('bookId');
    await click('#booksBtn'); await click('(() => [...document.querySelectorAll("#bookList li")].find(b => b.innerText.includes("Thrown")).querySelector(".icon"))()'); await click('.acts button:last-child'); await until('!S.book'); await key('Escape'); await ev(`openBook('${here}')`); await until(`S.book?.id === '${here}'`);
    for (const [forth, there] of [[0, true], [8, false], [0, true], [8, false]]) { await key('z', mod + forth); await until(`S.books.some(b => b.id === '${it}') === ${there}`); await wait(200); assert.equal(await ev('bookId'), here); }
  });
  await test('what comes of an import is said where its photos are', async () => {
    await goods(); const one = await ev('bookId'), n = await ev('S.book.shots.length'); await ev('newBook("Beside")'); await until('S.book?.title === "Beside"'); const two = await ev('bookId'); await ev(`openBook('${one}')`); await until(`S.book?.id === '${one}'`);
    // A photo without a page comes in, and by then another book is open.
    await ev(`(async () => { const fs = [await good(600), await good(0)]; const p = importFiles(fs); openBook('${two}'); await p; return 1; })()`); await until(`!importing && S.book?.id === '${two}' && S.books.find(b => b.id === '${one}').pages > ${await ev('total')}`); await wait(600); assert.match(await text('#toastMsg'), /^“Jumps”: Imported 2 photos/); assert.equal(await shown('#undo'), false);
    await ev('(async () => importFiles([await good(580)]))()'); await until(`S.book.shots.length === 1 && !importing && ${idle}`); await until('/^Imported 1 photo\\.$/.test($("toastMsg").textContent)'); // its own, and nothing of the other one
    await ev(`openBook('${one}')`); await until(`S.book?.id === '${one}' && ${idle}`); await until('/1 photo failed: none.jpg$/.test($("toastMsg").textContent)'); await key('z', mod); await until(`S.book.shots.length === ${n} && ${idle}`);
    // The name for a file is one for this book.
    await click('#export'); await click('#exName'); await send('Input.insertText', { text: 'Mine' }); await key('Escape'); await click('#export'); assert.equal(await ev('$("exName").value'), 'Mine'); await key('Escape'); await click(tickOf(pg(1))); await click('#pExport'); assert.match(await ev('$("exName").value'), /^Jumps p/); await key('Escape'); await key('Escape'); await ev(`openBook('${two}')`); await until(`S.book?.id === '${two}'`); await click('#export'); assert.equal(await ev('$("exName").value'), 'Beside'); await key('Escape'); await ev(`openBook('${one}')`); await until(`S.book?.id === '${one}'`);
  });
  const over = async () => (await ev('$("shot").hidden ? "" : $("shot").textContent')).split('\n').filter(Boolean);
  await test('no warning hides another, and none outlasts what it is about', async () => {
    await until('$("shot").hidden || $("shot").className === "lull"'); const [first1, old, late] = await ev('S.book.shots.slice(-3).map(s => s.id)'); await wrong(Object.fromEntries([first1, old, late].map(id => [id + '/0', { blurred: true }]))); const says = id => ev(`'⚠ ' + complaint('${id}').replace(/(\\p{L}) (?=\\d)/gu, '$1\\u00a0')`);
    // Said in either order, the newest photo comes first, and what is said of the next one hides neither.
    for (const order of [[old, late], [late, old]]) {
      await ev('(warned = [], lasting(), 1)'); await ev(`(${JSON.stringify(order)}.forEach(id => warn(id)), 1)`); assert.deepEqual(await over(), [await says(late), await says(old)]);
      await ev('(overlay("✓ 9–10", "", 300), 1)'); assert.equal((await over()).length, 3); await wait(500); assert.equal((await over()).length, 2);
    }
    // Of more than two only the newest is told, and how many there are besides.
    await ev(`(warn('${first1}'), 1)`); assert.deepEqual(await over(), [await says(late), '3 pages to check in all']); await picture('warnings');
    // However narrow the live picture is, they leave most of it free.
    for (const left of ['300px', '45%', '']) { await ev(`(document.body.style.setProperty('--left', '${left}'), lasting(), 1)`); await wait(60); assert.ok(await ev('$("shot").offsetHeight < .3 * $("view").offsetHeight'), left); if (left === '300px') await picture('warnings-narrow'); } await ev(`(warned = warned.filter(w => w.id !== '${first1}'), lasting(), 1)`);
    await ev(`askRemove(['${late}'])()`); await until(`!S.book.shots.some(s => s.id === '${late}')`); assert.deepEqual(await over(), [await says(old)]); await key('z', mod); await until(`S.book.shots.some(s => s.id === '${late}')`);
    // Moved, it is another page, and one that is fine or left out is no longer warned of.
    await ev(`(warned = [], warn('${late}'), 1)`); const was = await over(); await ev(`askOrder(['${late}'], () => 0)()`); await until(`S.book.shots[0].id === '${late}'`); const now = await over(); assert.notDeepEqual(now, was); assert.deepEqual(now, [await says(late)]); await key('z', mod); await until(`S.book.shots.at(-1).id === '${late}'`);
    for (const how of ['fine', 'hidden']) { await ev(`(warned = [], warn('${late}'), 1)`); assert.equal((await over()).length, 1); await ev(`(l => mark(bookId, '${how}' === 'fine' ? { fine: l.flatMap(shown) } : { pages: l.map(named), hidden: true }))(list.filter(x => x.s.id === '${late}')).then(r => { window.back = r.was; return refresh(); })`); await until(`complaint('${late}') === ''`); assert.deepEqual(await over(), [], how); await ev('mark(bookId, { was: back }).then(refresh)'); }
    // What somebody changes by hand is no news of the scanner.
    await ev(`(recent = ['${late}'], looked = false, 1)`); await ev(`askOrder(['${old}'], () => 0)()`); assert.deepEqual(await ev('[recent.length, looked]'), [0, true]); await key('z', mod); await until(`S.book.shots.at(-2).id === '${old}'`); await honest(); await until('$("shot").hidden || $("shot").className !== "bad"');
    // Both things that are wrong with a page are at the page, and in lines of their own beside it.
    const k = await ev('list[2].key'); await ev(`(() => { window.real = api; api = async (p, x) => { const r = await real(p, x); if (p.startsWith('state')) { r.gaps = [{ page: '${k}', from: 1, to: 9 }]; r.book.shots.find(s => '${k}'.startsWith(s.id)).pages.forEach((p, i) => { if (!i) Object.assign(p, { blurred: true, covered: false }); }); } return r; }; return refresh(); })()`);
    assert.match(await text(`[data-key="${k}"] .cap`), /Blurred, please retake[^]*Printed numbers jump 1 → 9/); await ev(`(open('${k}'), 1)`); assert.equal((await text('#vCaps .flag')).split('\n').length, 2); await key('Escape'); await ev('(api = real, refresh())');
  });
  await test('checking goes on where it stopped, and it is said when nothing is left', async () => {
    const keys = await ev('[0, 1, 2].map(i => list.filter(x => x.p && x.p === x.s.pages[0])[i + 1].key)'), ids = keys.map(k => k.split('/')[0]); await wrong(Object.fromEntries(keys.map(k => [k, { glare: true }]))); const okay = '#vCaps .fine';
    await click('#warnGo'); assert.equal(await ev('cur'), ids[0]); assert.equal(await text('#vFlagN'), '(2)'); await key('n'); assert.equal(await ev('cur'), ids[1]); await key('Escape'); await until('!$("viewer").open'); await click('#warnGo'); assert.equal(await ev('cur'), ids[1]);
    await click(okay); await until(`cur === '${ids[2]}'`); await wait(450); await click(okay); await until(`cur === '${ids[0]}'`); assert.equal(await shown('#vFlag'), false); await wait(450); await click(okay); await until('/Nothing is left to check\\.$/.test($("toastMsg").textContent)'); assert.equal(await shown('#undo'), true); await picture('checked');
    for (const _ of 'abc') await key('z', mod); await until(`!list.some(x => x.p?.fine && ${JSON.stringify(keys)}.includes(x.key))`); await key('Escape'); await honest();
  });
  await test('a bad photo is told where the live picture is not in sight', async () => {
    const id = await ev('S.book.shots.at(-1).id'), n = await ev('S.book.shots.length'); await wrong({ [id + '/0']: { covered: true } });
    await click('#project'); await until('!stage.hidden && $("sImg").naturalWidth'); await ev(`(announce(still('${id}')), 1)`); assert.match(await text('#toastMsg'), /^⚠ .*fingers in the way/); assert.equal(await text('#undo'), 'Retake'); await click('#undo'); await until(`!still('${id}') || still('${id}').id !== '${id}'`); await until(`S.book.shots.length === ${n} && ${idle}`);
    await ev('(toast("Something"), 1)'); await key('Escape'); await until('stage.hidden'); assert.equal(await shown('#toast'), false); await key('z', mod); await until(`!!S.book.shots.find(s => s.id === '${id}') && ${idle}`);
    await look(800, 900); await ev('(document.scrollingElement.scrollTop = 9999, 1)'); await wait(100); await ev(`(announce(still('${id}')), 1)`); assert.match(await text('#toastMsg'), /^⚠ .*fingers in the way/); await picture('narrow-warning'); await click('#undo'); await until(`S.scanner.retake === '${id}'`); await key('Escape'); await until('!S.scanner.retake');
    await ev('(document.scrollingElement.scrollTop = 0, hush(), 1)'); await wait(100); await ev(`(announce(still('${id}')), 1)`); assert.equal(await shown('#toast'), false); await look(1360, 860); await honest();
  });
  await test('photos that are brought in together stay together, and each import is told', async () => {
    await goods(); const one = await ev('bookId'); await ev('newBook("Two imports")'); await until('S.book?.title === "Two imports"'); const names = () => ev('S.book.shots.map(s => s.name)');
    await ev('(window.toasts = [], new MutationObserver(() => toasts.push($("toastMsg").textContent)).observe($("toastMsg"), { childList: true }), 1)'); await ev(`(async () => { const call = async (p, n) => Promise.all([...Array(n)].map(async (_, i) => new File([await good(600)], p + i + '.jpg', { type: 'image/jpeg' }))); const [a, b] = [await call('a', 5), await call('b', 2)]; b.push(new File(['x'], 'broken.jpg', { type: 'image/jpeg' }), new File(['x'], 'note.txt')); await Promise.all([importFiles(a), new Promise(f => setTimeout(f, 30)).then(() => importFiles(b))]); return 1; })()`);
    await until(`!importing && S.book.shots.length === 7 && ${idle}`); assert.deepEqual(await names(), ['a0', 'a1', 'a2', 'a3', 'a4', 'b0', 'b1'].map(n => n + '.jpg')); const m = await ev('toasts.join("|")'); assert.match(m, /Imported 5 photos\.\nImported 2 photos\.\n2 files were not imported: note\.txt, broken\.jpg/); // on a slow machine something newer may stand there by now
    await picture('imports');
    // What a file is does not follow from its name, and one with four inks is not damaged.
    const kinds = await ev(`(async () => { const c = Object.assign(document.createElement('canvas'), { width: 1800, height: 1400 }), g = c.getContext('2d'); g.scale(2, 2); g.fillRect(0, 0, 900, 700); g.fillStyle = '#fff'; g.fillRect(150, 80, 600, 540); const png = await new Promise(f => c.toBlob(f, 'image/png')), head = inks => new File([new Uint8Array([255, 216, 255, 224, 0, 4, 0, 0, 255, 192, 0, 11, 8, 0, 9, 0, 9, inks, 1, 17, 0])], 'x.jpg'); await importFiles([new File([png], 'really a.jpg', { type: 'image/jpeg' })]); return [await plain(await good(600)), await plain(head(3)), await plain(head(1)), await plain(head(4)), await plain(png)]; })()`);
    assert.deepEqual(kinds, [true, true, true, false, false]); await until(`S.book.shots.length === 8 && ${idle}`); assert.equal(await ev('S.book.shots.at(-1).status'), 'done');
    // Put in between, all of them are named; and a page that is moved to where it is, is not moved.
    await ev(`(insert(S.book.shots[1].id), 1)`); await until('S.scanner.before'); await ev('(async () => importFiles([await good(600), await good(590)]))()'); await until(`S.book.shots.length === 10 && ${idle}`); await until('$("armedMsg").textContent.startsWith("Inserted: " + t("pages {n}", { n: span(list.slice(...[1, 3].map(i => list.findIndex(x => x.s === S.book.shots[i]))).map(x => x.no)) }))'); await key('Escape'); await until('$("armed").hidden');
    const steps = await ev('undone.length'); await ev('askOrder([S.book.shots[0].id], () => 0)()'); assert.match(await text('#toastMsg'), /^Already there: /); assert.equal(await ev('undone.length'), steps);
    errors.splice(0, Infinity, ...errors.filter(e => !/\/import$/.test(e))); await ev(`openBook('${one}')`); await until(`S.book?.id === '${one}' && ${idle}`);
  });
  await test('what Space and Esc do is what is written there', async () => {
    const hint = () => ev('!$("shot").hidden && $("shot").className === "typing"'), n = await ev('S.book.shots.length'); await ev('(focusKey = list[0].s.id, grid(), focusTile(), 1)'); await until('$("shot").className === "typing" && !$("shot").hidden');
    await click('(cards.get(list[0].s.id).querySelector(".tick"))'); assert.deepEqual([await hint(), await ev('[keyed, sel.size]')], [false, [false, 1]]); await key('ArrowRight'); await until('$("shot").className === "typing"'); await key('Escape'); await key('Escape'); assert.equal(await ev('document.activeElement.id'), 'shoot');
    // While a page is to be taken again: first back to the shutter, then away from that.
    await ev(`(retake(S.book.shots[0].id), 1)`); await until('S.scanner.retake'); assert.equal(await shown('#disarm kbd'), true); await ev('(focusTile(), 1)'); await until('$("shot").className === "typing"'); assert.deepEqual([await shown('#disarm kbd'), await shown('#shoot kbd')], [false, false]);
    await key('Escape'); assert.deepEqual([await ev('document.activeElement.id'), await ev('!!S.scanner.retake'), await shown('#disarm kbd'), await hint()], ['shoot', true, true, false]); await key('Escape'); await until('!S.scanner.retake'); assert.equal(await ev('S.book.shots.length'), n);
  });
  await test('buttons keep their places', async () => {
    const at = (...ids) => ev(`${JSON.stringify(ids)}.map(id => { const r = $(id).getBoundingClientRect(); return [id, Math.round(r.top), Math.round(r.left)]; })`), fixed = ['shoot', 'total', 'dim', 'unplug'];
    for (const [w, h] of [[1360, 860], [1100, 700], [900, 600]]) {
      await look(w, h); await wait(200); const was = await at(...fixed), tools = await at('optsBtn', 'pick'); await click('#pick'); assert.deepEqual(await at('optsBtn', 'pick'), tools); await picture('select-' + w); await key('Escape');
      const id = await ev('S.book.shots[1].id'); await ev(`(retake('${id}'), 1)`); await until('S.scanner.retake'); await wait(100); assert.deepEqual(await at(...fixed), was, w + ': retake'); await picture('retake-' + w); await ev('(over(), 1)'); await until('$("armed").hidden');
      // Out of the viewer it goes at the same corner, whatever is in the bar.
      const corner = () => ev('(r => [Math.round(r.top) < 14, Math.round($("viewer").clientWidth - r.right), $("viewer").scrollHeight - $("viewer").clientHeight])($("vClose").getBoundingClientRect())'); await ev(`(open('${id}'), 1)`); assert.deepEqual(await corner(), [true, 14, 0], w + ' ' + await text('#vCaps')); await ev('($("vState").textContent = "In progress… In progress…", $("vHold").textContent = "Automatic capture is paused", 1)'); assert.deepEqual(await corner(), [true, 14, 0], w + ' ' + await text('#vCaps'));
      await click('#vScope button:nth-child(2)'); assert.equal(await ev('document.querySelectorAll("#vMove .chosen").length'), 1); await click('#vScope button:nth-child(1)'); assert.equal(await ev('document.querySelectorAll("#vMove .chosen").length'), 0); await key('Escape'); await until('!$("viewer").open');
    }
    // A panel stays at its button when the window changes, and inside it.
    for (const b of ['optsBtn', 'gear']) { await look(1360, 860); await click('#' + b); await look(1000, 640); await wait(150); assert.equal(await ev(`(([p, q]) => p.right <= innerWidth && p.left >= 0 && p.bottom <= innerHeight && p.top <= q.bottom + 8 && p.left <= q.right && (p.right >= q.left || p.right <= $("pages").getBoundingClientRect().left && $("pages").getBoundingClientRect().left - p.right <= 12))([document.querySelector(".pop:not([hidden])"), $("${b}")].map(e => e.getBoundingClientRect()))`), true, b); await key('Escape'); }
    await look(1360, 860);
  });
  // Round eight of the reviews
  await test('photos can be put in from files, in between and in the place of another', async () => {
    await ev('openBook(first)'); await until(`S.book?.id === first && ${idle}`); await goods(); const all3 = () => ev('S.book.shots.map(s => s.id)'), ids = await all3();
    const dropAt = (k, share) => ev(`(async () => { const d = new DataTransfer(); for (const w of [600, 590]) d.items.add(await good(w)); const c = $('grid').children[${k}]; c.scrollIntoView({ block: 'center' }); const r = c.getBoundingClientRect(), o = { dataTransfer: d, cancelable: true, bubbles: true, clientX: r.left + r.width * ${share}, clientY: r.top + 20 }; c.dispatchEvent(new DragEvent('dragover', o)); const bar = !!document.querySelector('.shot.before,.shot.after'); c.dispatchEvent(new DragEvent('drop', o)); return [bar, !!document.querySelector('.shot.before,.shot.after')]; })()`);
    for (const [k, share, at] of [[1, .1, 1], [1, .9, 2], [ids.length - 1, .9, ids.length]]) {
      assert.deepEqual(await dropAt(k, share), [true, false]); await until(`S.book.shots.length === ${ids.length + 2} && !importing && ${idle}`); const now = await all3(); assert.deepEqual([...now.slice(0, at), ...now.slice(at + 2)], ids, k + ' ' + share); assert.deepEqual(await ev(`S.book.shots.slice(${at}, ${at + 2}).map(s => s.name)`), ['590.jpg', '600.jpg']); await key('z', mod); await until(`S.book.shots.length === ${ids.length} && ${idle}`);
    }
    await ev(`(retake('${ids[1]}'), 1)`); await until('S.scanner.retake'); await ev('(async () => importFiles([await good(600)]))()'); await until(`!S.scanner.retake && !importing && ${idle}`); const now = await all3(); assert.equal(now.length, ids.length); assert.notEqual(now[1], ids[1]); assert.deepEqual([now[0], ...now.slice(2)], [ids[0], ...ids.slice(2)]); await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${ids}' && ${idle}`);
  });
  await test('a photo too small to read, or that ends amid the text, is marked, and so is each until all are seen to', async () => {
    const long = await ev('S.books.reduce((a, b) => b.pages > a.pages ? b : a).id'); await ev(`openBook('${long}')`); await until(`S.book?.id === '${long}' && ${idle}`);
    const n = await ev('S.book.shots.length'); await ev('(async () => { const b = await createImageBitmap(await good(600)), c = Object.assign(document.createElement("canvas"), { width: 450, height: 350 }); c.getContext("2d").drawImage(b, 0, 0, 450, 350); await importFiles([new File([await new Promise(f => c.toBlob(f, "image/jpeg"))], "tiny.jpg", { type: "image/jpeg" })]); })()'); await until(`S.book.shots.length === ${n + 1} && ${idle}`);
    assert.match(await ev('trouble(list.at(-1))'), /^tiny\.jpg: The photo is so small/); await key('z', mod); await until(`S.book.shots.length === ${n} && ${idle}`);
    // Whoever goes from one to the next and removes one goes on to the next that is marked, not to a good page.
    const ids = await ev('S.book.shots.map(s => s.id)'); await wrong(Object.fromEntries([1, 4, 6].map(i => [ids[i] + '/0', i === 4 ? { cut: true } : { blurred: true }]))); await click('#warnGo'); assert.equal(await ev('cur'), ids[1]); await click('#vDel'); await until(`cur === '${ids[4]}' && S.book.shots.length === ${n - 1}`); assert.match(await text('#vCaps'), /ends in the middle of the text/); await picture('cut-off'); await key('z', mod); await until(`S.book.shots.length === ${n}`); await key('Escape'); await until('!$("viewer").open');
    // Several are said to be fine at once, and it is said once.
    await click('#pick'); await click('#pAll'); assert.equal(await shown('#pFine'), true); await picture('several-fine'); await click('#pFine'); await until('/^No longer marked: /.test($("toastMsg").textContent)'); assert.equal(await ev('toCheck.length'), 0); await key('z', mod); await until('toCheck.length === 3'); await honest(); await click(tickOf(pg(3))); assert.equal(await shown('#pFine'), await ev('picks().some(x => x.p && flawed(x))')); await key('Escape');
  });
  await test('the keys get everywhere and stay in sight', async () => {
    const seen = () => ev('(e => { const r = e.getBoundingClientRect(), b = scroller.getBoundingClientRect(); const top = Math.max(0, b.top), low = Math.min(innerHeight, b.bottom); return [e.dataset.id || e.id, r.top >= top - 1 && r.bottom <= low + 1 || [r.top, r.bottom, top, low].map(Math.round).join()]; })(document.activeElement)'), ids = await ev('S.book.shots.map(s => s.id)'), settled = () => wait(250);
    await ev('hush(), 1'); await ev(`(focusKey = '${ids[2]}', grid(), focusTile(), 1)`); const way = []; for (let i = 0; i < 40 && !way.includes('booksBtn'); i++) { await key('Tab'); await wait(30); way.push(await ev('document.activeElement.id || document.activeElement.className')); } assert.ok(way.includes('booksBtn'), way.join());
    // Where a page has gone, or come back to, there the keys are.
    await ev(`(focusKey = '${ids[2]}', grid(), focusTile(), 1)`); await key(' '); await key('ArrowRight', 8); await ev('($("pMove").focus(), 1)'); await key('Enter'); await until('$("mover").open'); await send('Input.insertText', { text: String(await total()) }); await wait(450); await key('Enter'); await until(`S.book.shots.at(-2).id === '${ids[2]}'`); await settled(); assert.deepEqual(await seen(), [ids[2], true]); await key('z', mod); await until(`S.book.shots[2].id === '${ids[2]}'`);
    await ev(`askRemove(['${ids[1]}'])()`); await ev('toEnd()'); await click('#goneBtn'); await ev('(byKeys(true), document.querySelector("#goneList button:not(.look)").focus(), 1)'); await key('Enter'); await until(`S.book.shots[1].id === '${ids[1]}'`); await key('Escape'); await until('!$("gone").open'); await settled(); assert.deepEqual(await seen(), [ids[1], true]);
    // In a narrow window what is selected stays where it is while one goes through the buttons for it.
    await look(820, 900); await ev(`(focusKey = '${ids[4]}', grid(), focusTile(), 1)`); await key(' '); await settled(); const top = () => ev(`Math.round(cards.get('${ids[4]}').getBoundingClientRect().top)`), was = await top(); for (const b of ['pAll', 'pExport', 'pLook', 'pMove', 'pDel']) { await ev(`($('${b}').focus({ focusVisible: true }), 1)`); await wait(60); assert.equal(await top(), was, b); } await picture('narrow-keys'); await key('Escape'); await look(1360, 860);
    // The sign for Space stays only where Space does that.
    const sign = q => ev(`getComputedStyle(document.querySelector('${q} kbd')).visibility`); await until('S.scanner.status === "on"'); await ev('(byKeys(true), $("lit").focus(), 1)'); assert.equal(await sign('#shoot'), 'hidden'); await ev('($("shoot").focus(), 1)'); assert.equal(await sign('#shoot'), 'visible');
    await click('#project'); await until('!stage.hidden'); await ev('(byKeys(true), $("sPen").focus(), 1)'); assert.equal(await sign('#sFreeze'), 'hidden'); await ev('($("sFreeze").focus(), 1)'); assert.equal(await sign('#sFreeze'), 'visible'); await key('Escape'); await until('stage.hidden');
  });
  await test('Tab goes through a row as one reads it, and nothing is said twice', async () => {
    const rows = () => ev(`['header', '#tools', '#picked', '#viewer .bar', '#vCaps > div', '#more', '#controls'].flatMap(q => all(q)).filter(b => b.checkVisibility()).flatMap(b => { const l = [...b.querySelectorAll('button,input,select')].filter(usable).map(e => [e.id || e.textContent, e.getBoundingClientRect()]); return l.slice(1).filter(([, r], i) => Math.abs(r.top - l[i][1].top) < 6 && r.left < l[i][1].left && l[i][0] !== 'pNone' && b.id !== 'picked').map(([n]) => n); })`);
    const ids = await ev('S.book.shots.map(s => s.id)'); assert.deepEqual(await rows(), []); await wrong({ [ids[1] + '/0']: { blurred: true }, [ids[1] + '/1']: { blurred: true } }); await ev(`(open('${ids[1]}/0'), 1)`); assert.deepEqual(await rows(), []); await key('Escape'); await until('!$("viewer").open');
    await ev('(window.heardAll = [], new MutationObserver(() => { const m = $("say").textContent; if (m) heardAll.push(m); }).observe($("say"), { childList: true }), 1)'); const heard = async () => { await wait(700); return ev('heardAll.splice(0).join(" | ")'); }, once = m => { const l = m.split(/(?<=[.?!])\s+(?:\| )?/).map(x => x.trim()).filter(Boolean); assert.equal(new Set(l).size, l.length, m); return m; };
    await wrong({ [ids[1] + '/0']: { blurred: true } }); await heard(); await click('#warnGo'); await heard(); await ev(`(window.marked = {}, 1)`); await click('#vCaps .fine'); assert.match(once(await heard()), /[Nn]o longer marked.*Nothing is left to check\./); await key('Escape'); await honest(); await key('z', mod); await until('!S.book.shots[1].fine');
    await heard(); await ev('(async () => importFiles([await good(600), await good(0)]))()'); await until(`!importing && S.book.shots.length === ${ids.length + 2} && ${idle}`); once(await heard()); await key('z', mod); await until(`S.book.shots.length === ${ids.length} && ${idle}`);
    await ev(`(insert('${ids[2]}'), 1)`); await until('S.scanner.before'); await heard(); await shoot(); assert.match(once(await heard()), /Inserted: pages 5–6\./); await key('Escape'); await until('$("armed").hidden'); await key('z', mod); await until(`S.book.shots.length === ${ids.length} && ${idle}`);
    // Quotes within quotes are others.
    await click(tickOf(pg(1))); await click('#pMove'); await click('#moveTitle'); await send('Input.insertText', { text: 'Quoted' }); await key('Enter'); await until(`S.book.shots.length === ${ids.length - 1} && !$("mover").open`); await key('z', mod); await until(`S.book.shots.length === ${ids.length}`); await until('/‘Quoted’”$/.test($("toastMsg").textContent)');
  });
  await test('a second press does nothing to what comes next, also without a button', async () => {
    const ids = await ev('S.book.shots.map(s => s.id)'), same = () => until(`S.book.shots.map(s => s.id).join() === '${ids}' && ${idle}`); await ev('(target(false), document.activeElement.blur(), byKeys(false), 1)');
    for (const b of ['#vRe', '#vIns']) { await ev(`(open('${ids[1]}'), 1)`); await click(b); await until('S.scanner.retake || S.scanner.before'); await press2(' ', 250); await until(`!S.scanner.retake && !S.scanner.taking && S.book.shots.map(s => s.id).join() !== '${ids}'`); await wait(900); await until(idle); assert.equal(await ev('S.book.shots.length'), ids.length + (b === '#vIns')); assert.equal(await ev('S.book.shots.at(-1).id'), ids.at(-1)); await key('Escape'); await key('z', mod); await same(); }
    for (const k of ['Delete', 'Backspace']) { await ev(`(open('${ids[1]}'), byKeys(false), 1)`); await press2(k, 200); await until(`S.book.shots.length === ${ids.length - 1}`); await wait(500); assert.equal(await ev('S.book.shots.length'), ids.length - 1); await key('z', mod); await same(); await key('Escape'); }
  });
  await test('an undo takes back what the message says, whatever the scanner does meanwhile', async () => {
    const ids = await ev('S.book.shots.map(s => s.id)'); await ev(`askRemove(['${ids[1]}'])()`); await until('!$("undo").hidden');
    // What it takes by itself is told differently from what somebody asked for.
    const more = await ev(`(async () => { const n = undone.length; await api('scanner/shoot', { book: bookId }); while (S.book.shots.length < ${ids.length}) { await new Promise(f => setTimeout(f, 50)); await refresh(); } const u = undone.at(-1); return undone.length - n; })()`); assert.equal(more, 1);
    await until(idle); await ev(`(() => { const [u] = undone.splice(-1), old = undone.at(-1); redone.length = 0; u.auto = true; undone.push(u); offer(said(old), old); })()`); await key('z', mod); await until(`S.book.shots[1].id === '${ids[1]}' && S.book.shots.length === ${ids.length + 1}`);
    await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${ids}' && ${idle}`);
    // What somebody has done since is the latest, also when the message has not come round to saying so.
    await ev(`askRemove(['${ids[1]}'])()`); await until('!$("undo").hidden && offered'); await ev(`(inTurn(askRemove(['${ids[2]}'])), takeBack(), 1)`); await ev('queue.then(() => 1)'); await until(`S.book.shots.map(s => s.id).join() === '${ids.filter((_, i) => i !== 1)}'`); await key('z', mod); await until(`S.book.shots.map(s => s.id).join() === '${ids}' && ${idle}`);
  });
  await test('what is wrong with a photo stays in the message when others come', async () => {
    const ids = await ev('S.book.shots.map(s => s.id)'), [a, b] = ids.slice(-2), said = () => ev('$("toastMsg").textContent.split("\\n")'), on = async () => [await shown('#toast'), await shown('#undo') && await text('#undo')]; await wrong({ [a + '/0']: { covered: true }, [b + '/1']: { gap: [4, 9] } });
    for (const projected of [true, false]) {
      if (projected) { await click('#project'); await until('!stage.hidden'); } else { await look(700, 700); await ev('scroller.scrollTop = 9e9, scrollTo(0, 9e9), 1'); await until('unseen()'); }
      const first = await ev(`(() => { hush(); newest = '${a}'; announce(still('${a}')); return complaint('${a}'); })()`); assert.deepEqual([await said(), await on()], [['⚠ ' + first], [true, 'Retake']]);
      // The next one is good, or its number does not follow: both are said, and the first stays.
      await ev(`(newest = '${b}', recent = ['${b}'], looked = false, skipped(), 1)`); assert.deepEqual(await said(), ['⚠ ' + first, '⚠ ' + await ev(`complaint('${b}')`)]); assert.deepEqual(await on(), [true, projected ? false : 'Retake']); await picture(projected ? 'both-projected' : 'both-narrow');
      // One taken again that is no better says so, and not only that it was taken again.
      await ev(`(() => { hush(); newest = '${a}'; const u = { what: 'Retaken: page 1.', book: bookId }; undone.push(u); announce(still('${a}'), u); undone.splice(undone.indexOf(u), 1); })()`); assert.deepEqual([await said(), await on()], [['⚠ ' + first], [true, 'Retake']]);
      await ev('hush(), 1'); if (projected) { await key('Escape'); await until('stage.hidden'); } else await look(1360, 860);
    }
    await honest(); await ev('(alarms = [], 1)');
  });
  await test('files that are no photos are named, also while others still come in', async () => {
    const n = await ev('S.book.shots.length'); await ev('(refused.clear(), refresh())'); await goods(); await ev('(async () => { const a = importFiles([await good(600), await good(590)]); await importFiles([new File(["x"], "list.txt", { type: "text/plain" })]); await a; })()'); await until(`S.book.shots.length === ${n + 2} && ${idle}`);
    await until('/1 file was not imported: list\\.txt/.test($("toastMsg").textContent)'); assert.equal(await text('#refusedMsg'), '1 file was not imported'); await click('#refusedGo'); await click('#filesDone'); await key('z', mod); await until(`S.book.shots.length === ${n} && ${idle}`);
  });
  await test('automatic capture is not forgotten when the page is loaded again', async () => {
    const ids = await ev('S.book.shots.map(s => s.id)'), again = async () => { const first = await ev('first'); await reload('list.length'); await until('frames'); await ev(`(window.first = '${first}', 1)`); };
    await ev('target(true)'); await until('S.scanner.auto'); await ev(`(retake('${ids[1]}'), 1)`); await until('S.scanner.retake && !S.scanner.auto'); await again(); assert.equal(await ev('S.scanner.auto'), false); assert.equal(await ev('hadBefore'), true);
    await key(' '); await until(`!S.scanner.retake && ${idle} && !$("armed").hidden`); assert.equal(await text('#disarm'), 'Switch on'); await again(); assert.equal(await text('#disarm'), 'Switch on'); await click('#disarm'); await until('S.scanner.auto && $("armed").hidden'); await ev('target(false)'); await until('!S.scanner.auto && !S.scanner.taking'); await wait(500); await until(idle);
    // Without that nothing is switched on.
    await again(); assert.deepEqual(await ev('[hadBefore, regain, S.scanner.auto]'), [false, '', false]);
  });
  await test('what is drawn can be cleared with the pen put away', async () => {
    await click('#project'); await until('!stage.hidden && $("sImg").naturalWidth'); assert.equal(await shown('#sClear'), false); await key('p'); await mouse('mousePressed', [500, 300]); await mouse('mouseMoved', [600, 360]); await mouse('mouseReleased', [600, 360]); await key('p');
    assert.deepEqual([await shown('#sClear'), await shown('#sUndo'), await shown('#sInks')], [true, true, false]); await click('#sClear'); assert.deepEqual([await shown('#sClear'), await ev('$("sInk").children.length')], [false, 0]); await key('Escape'); await until('stage.hidden');
  });
  await test('a photo that cannot be read says what to do, and an empty book has settings', async () => {
    await goods(); const one = await ev('bookId'); await ev('newBook("Empty")'); await until('S.book?.title === "Empty"'); assert.deepEqual([await shown('#optsBtn'), await shown('#pick'), await text('#empty h2')], [true, false, 'This book has no pages yet']);
    await click('#optsBtn'); await click('#opts [data-v=gray]'); await until('S.book.options.color === "gray"'); await key('Escape');
    // Half of a photo gives pages that are marked; of one that ends where the picture begins nothing can be shown.
    const part = (name, end) => ev(`(async () => { const b = await (await good(600)).arrayBuffer(), a = new Uint8Array(b); await importFiles([new File([b.slice(0, ${end})], "${name}.jpg", { type: "image/jpeg" })]); return 1; })()`);
    await part('half', 'b.byteLength / 2'); await until(`S.book.shots.length === 1 && ${idle}`); assert.deepEqual(await ev('list.map(x => [flawed(x), wrongs(x)[0]])'), await ev('list.map(() => [true, "part of the photo is missing"])')); await key('z', mod); await until('!S.book.shots.length');
    await part('torn', 'a.findIndex((x, i) => x === 255 && a[i + 1] === 0xda) + 14'); await until(`S.book.shots.length === 1 && S.book.shots[0].status === "error"`); await ev('(open(list[0].key), 1)'); await until('unread.size'); await wait(100);
    assert.match(await text('#vCaps'), /torn\.jpg/); assert.match(await text('#vMove'), /damaged[^]*\nRemove it and import the photo again/); assert.deepEqual(await ev('["vIn", "vOut", "vFit", "vRot", "vCompare"].filter(b => !$(b).disabled)'), []); await picture('torn'); await key('Escape'); errors.splice(0, Infinity, ...errors.filter(e => !/\/raw\//.test(e))); await ev(`openBook('${one}')`); await until(`S.book?.id === '${one}'`);
    // The export that began before the window was opened anew says when it is done.
    await ev('(() => { window.real = api; let k = 0; api = async (p, x) => { const r = await real(p, x); if (p.startsWith("state")) { k++; r.exporting = k < 3 ? { book: r.book.id, of: 4, read: 4, written: k } : undefined; r.exported = { n: k < 3 ? 1 : 2, name: "Anew.pdf" }; } return r; }; return 1; })()'); for (const _ of 'abc') await ev('refresh()'); await until('/^Exported: Anew.pdf/.test($("toastMsg").textContent)'); await ev('(api = real, refresh())');
    await ev('openBook(first)'); await until(`S.book.id === first && ${idle}`);
  });
  await test('a book keeps the name that was typed, and an undo works among the books', async () => {
    await calm(); const id = await ev('bookId'), title = await ev('S.book.title'), typed = async s => { await click(`#bookList li:nth-child(${1 + await ev(`S.books.findIndex(b => b.id === '${id}')`)}) .icon`); await send('Input.insertText', { text: s }); };
    await click('#booksBtn'); await typed('Typed'); await click('#booksName'); await until('S.book.title === "Typed" && [...document.querySelectorAll("#bookList b")].some(b => b.textContent === "Typed")'); await typed('Not this'); await key('Escape'); assert.equal(await ev('$("books").open'), true); await key('Escape'); await until('!$("books").open'); await wait(400); assert.equal(await ev('S.book.title'), 'Typed');
    await key('z', mod); await until(`S.book.title === ${JSON.stringify(title)}`); await ev('newBook("Bin")'); await until('S.book?.title === "Bin"'); await goods(); await ev('(async () => importFiles([await good(600)]))()'); await until(`!importing && ${idle}`); const bin = await ev('bookId'); await ev(`openBook('${id}')`); await until(`S.book?.id === '${id}'`); await click('#booksBtn'); await click(`#bookList li:nth-child(${1 + await ev(`S.books.findIndex(b => b.id === '${bin}')`)}) .icon`); await click('.acts button:last-child'); await until(`S.binned.some(b => b.id === '${bin}')`); await key('z', mod); await until(`!S.binned.some(b => b.id === '${bin}') && [...document.querySelectorAll('#bookList b')].some(b => b.textContent === 'Bin')`); assert.equal(await ev('$("books").open'), true); await key('Escape');
  });
  await test('in a narrow window nothing scrolls away by itself', async () => {
    await look(800, 900); await ev('(keyed = false, document.activeElement.blur(), document.scrollingElement.scrollTop = 0)'); await shoot(); assert.equal(await ev('document.scrollingElement.scrollTop'), 0); assert.equal(await shown('#pill'), true); assert.equal(await ev('(r => r.bottom <= innerHeight)($("pill").getBoundingClientRect())'), true); await picture('narrow'); await click('#pill'); await until('document.scrollingElement.scrollTop > 100'); await click(tickOf(pg(await total()))); await ev('document.scrollingElement.scrollTop = 300'); assert.equal(await ev('(r => r.bottom <= innerHeight)($("picked").getBoundingClientRect())'), true); await picture('narrow-selected'); await key('Escape');
    // What the next photo is for can be seen, wherever one was.
    await ev('open(S.book.shots.at(-1).id)'); await click('#vIns'); await until('!$("armed").hidden'); await wait(200); assert.equal(await ev('$("view").getBoundingClientRect().top >= -1 && $("armed").getBoundingClientRect().bottom <= innerHeight'), true); await picture('narrow-armed'); await key('Escape'); await until('$("armed").hidden'); await look(1360, 860);
  });
  await test('nothing went wrong unseen', async () => assert.deepEqual(errors, []));
  await test('an app that has ended is not mistaken for one that works', async () => { kids[0].removeAllListeners('exit'); clear(); kids[0].kill(); await until('!$("dead").hidden', 15000); await picture('dead'); });
} catch (e) { failed++; console.log('FAIL ' + e.message); }
await end();
console.log(failed ? `${failed} failed` : 'all passed'); process.exit(failed ? 1 : 0);
