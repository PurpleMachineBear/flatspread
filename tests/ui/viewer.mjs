// Looking at pages one by one, and checking those that are marked
import { active, assert, box, bring, click, double, drag, ev, forgive, frames, goods, heard, ids, idle, item, key, keysOf, leave, listen, look, mod, mouse, order, pg, picture, place, read, redo, reload, right, scan, send, settled, shoot, shown, stub, test, text, tick, toTile, total, twice, type, undo, until, view, wait, wheel, wrong } from './help.mjs';

const at = () => ev('nth(cur)');
test('the viewer stays where it is while a page is changed', read(3), async () => {
  await view(4); assert.match(await text('#vPos'), /^Pages 3–4 of 6/); await picture('viewer'); assert.deepEqual(await ev('[...document.querySelectorAll("#viewer button")].filter(usable).map(b => b.id)'), ['vPrev', 'vNext', ...await ev('$("vFlag").hidden') ? [] : ['vFlag'], 'vCompare', 'vClose', 'vRe', 'vLook', 'vDel', 'vMore'].filter(Boolean).filter((b, i, l) => l.indexOf(b) === i));
  await click('#vMore'); await click(item('Leave page 4 out of the export')); await until('$("vPos").textContent.startsWith("Page 3 of")'); assert.match(await text('#vCaps'), /Left out/); await picture('left-out-viewer'); await click('#vMore'); await click(item('Include in export')); await until('$("vPos").textContent.startsWith("Pages 3–4")');
  await click('#vLook'); await click('#lColor [data-v=bw]'); await until(`mine()[0].s.override?.color === 'bw' && ${idle}`); assert.match(await text('#vPos'), /^Pages 3–4/); await picture('viewer-looks'); await click('#lOwn'); await until(`!mine()[0].s.override && ${idle}`); await key('Escape'); assert.deepEqual(await ev('[$("looks").hidden, $("viewer").open]'), [true, true]); await leave();
});
test('a photo that lies upside down gets its pages in the right order', read(2), async () => {
  const out = () => ev('S.book.shots[0].pages.map(p => !!p.hidden).join()'), own = 'S.book.shots[0].override'; await view(1); await click('#vMore'); await click(item('Leave page 1 out of the export')); await settled(); assert.equal(await out(), 'true,false');
  // Two quarter turns asked for at once are two.
  await ev('($("lRot").click(), $("lRot").click(), 1)'); await settled(); assert.deepEqual(await ev(`[${own}.rotate === (S.book.options.rotate + 180) % 360, ${own}.turn]`), [true, 0]); assert.equal(await out(), 'false,true'); await picture('upside-down'); await undo(); assert.equal(await ev(`${own}.turn`), 90); assert.equal(await out(), 'true,false'); await undo(); assert.equal(await ev(`${own} === undefined`), true);
});
test('keys and mouse look around in the viewer', read(5), async () => {
  await view(4); await key('c'); await until('photo && sheet.children.length === 3 && [...sheet.querySelectorAll("img")].every(i => i.complete)'); await picture('compare'); await key('c');
  await click('#vWrap'); await until('Z > 1'); const l = await ev('wrap.scrollLeft'), p = await place('#vWrap'); await drag(p, [p[0] - 150, p[1]]); assert.equal(await ev('wrap.scrollLeft'), l + 150); assert.equal(await ev('Z > 1'), true); await picture('zoomed'); await key(' '); assert.match(await text('#vPos'), /^Pages 5–6/); assert.equal(await ev('Z > 1'), true); await key('0');
  for (const [k, to, more] of [['Home', 0], ['ArrowDown', 1], ['ArrowUp', 0], ['ArrowRight', 1], [' ', 2], [' ', 1, 8], ['ArrowLeft', 0], ['End', 4], ['PageUp', 3], ['PageDown', 4], ['PageDown', 4], ['Home', 0]]) { await key(k, more || 0); assert.equal(await at(), to, k); }
  // Enlarged, the arrow keys move the page, and Page Down goes on.
  const pos = () => ev('[wrap.scrollLeft, wrap.scrollTop]'); await key('+'); await key('+'); const a = await pos(); await key('ArrowRight'); await key('ArrowDown'); const b = await pos(); assert.ok(b[0] > a[0] && b[1] > a[1]); assert.equal(await at(), 0); await key('c'); await until('wrap.classList.contains("linked")'); const v = await ev('eye.v'); await key('ArrowDown'); assert.ok(await ev('eye.v') > v); await key('PageDown'); assert.equal(await at(), 1);
  await leave(); await until('document.activeElement === cards.get(S.book.shots[1].page)');
});
test('a click on a page enlarges it, two do so too, and one beside it leads out', scan(2), async () => {
  await view(3); const r = await box('#vMove figure'), p = [r.left + 40, r.top + 60]; await double(p); assert.equal(await ev('Z'), 2.5); await double(p); assert.equal(await ev('Z'), 1);
  // The second click does nothing to what lay below, whatever that is: a page, the warning, a switch.
  await leave(); await wrong({ [(await ids())[0] + '/0']: { blurred: true } }); const below = []; await look(2400, 1000); await ev('(document.documentElement.style.setProperty("--left", "22%"), 1)');
  for (const q of ['#grid .pg', '#warnMsg', 'label.switch', '#dim']) { const r = await box(q), at = [r.left + 8, r.top + r.height / 2]; await view(3); if (!await ev(`(e => wrap.contains(e) && !e.closest('figure'))(document.elementFromPoint(${at}))`)) { await leave(); continue; } below.push(q); assert.equal(await ev(`getComputedStyle(document.elementFromPoint(${at})).cursor`), 'auto'); const was = await ev('[S.scanner.auto, S.scanner.light]'); await double(at); await until('!$("viewer").open'); await wait(200); assert.deepEqual(await ev('[$("viewer").open, [S.scanner.auto, S.scanner.light]]'), [false, was], q); }
  assert.ok(below.length > 1, below.join());
});
test('removing in the viewer goes on to the next pages, and undo comes back', read(4), async () => {
  const [a, b, c, d] = await ids(); await view(3); await key('Delete'); await order([a, c, d]); assert.equal(await ev('cur'), c); await undo(); await order([a, b, c, d]); assert.equal(await ev('cur'), b); await double('#vDel'); await settled(); await order([a, c, d]); await undo();
  await key('End'); await click('#vDel'); await order([a, b, c]); assert.equal(await ev('cur'), c);
  // Whoever goes from one to the next that is marked goes on to such a one, not to a good page.
  await undo(); await leave(); await wrong({ [a + '/0']: { blurred: true }, [d + '/0']: { cut: true } }); await click('#warn'); assert.equal(await ev('cur'), a); await click('#vDel'); await order([b, c, d]); assert.equal(await ev('cur'), d); assert.match(await text('#vCaps'), /Page 5: Text cut off at the edge/);
});
test('enlarged beside the photo, both show the same place', read(2), async () => {
  await view(1); await key('c'); await until('!!pair()'); const [x, y] = await place('#vMove figure:nth-child(2)'); await click([x - 40, y - 90]); await until('Z > 1 && wrap.classList.contains("linked")');
  const same = () => ev('(() => { const r = wrap.getBoundingClientRect(), y = r.top + r.height / 2, two = pair(), a = under(r.left + r.width / 4, y, two), b = under(r.left + r.width * 3 / 4, y, two); return [a.k === b.k, Math.abs(a.u - b.u) < .04, Math.abs(a.v - b.v) < .04, Math.abs(b.u - eye.u) < .01]; })()');
  assert.deepEqual(await same(), [true, true, true, true]); await picture('beside'); const was = await ev('({ ...eye })'); await drag([x, y], [x - 60, y - 60]); const now = await ev('({ ...eye })'); assert.ok(now.u > was.u && now.v > was.v, 'dragging moves both'); assert.deepEqual(await same(), [true, true, true, true]);
  await key('c'); assert.deepEqual(await ev('[photo, Z > 1, wrap.classList.contains("linked"), wrap.scrollTop > 0]'), [false, true, false, true]);
});
test('the wheel turns the pages in the viewer, one for each push', read(6), async () => {
  const notch = (y, more) => wheel('#vWrap', y, more), many = async (l, gap = 500) => { for (const y of l) { await notch(y, { gap }); gap = 16; } await frames(); };
  await view(1); for (const k of [1, 2, 3]) { await notch(100, { gap: 170 }); await until(`nth(cur) === ${k}`); } await notch(-4); await until('nth(cur) === 2'); await notch(0, { deltaX: 100 }); await until('nth(cur) === 3');
  // A touchpad sends many small steps: together they are one push, and a touch is none.
  await many([2, 6, 14, 30, 44, 50, 48, 46, 43, 41, 38, 30, 20, 9, 2]); assert.equal(await at(), 4); await many([1, 1, 2, 1, 1]); await wait(100); assert.equal(await at(), 4, 'a touch is no push'); await many([-20, -20]); assert.equal(await at(), 3);
  // It goes on for long after the fingers have left, also while the computer is busy and some of the steps come late. That is no other push, but pushing again is. Notches of a mouse are one each.
  const count = (n, gap, d) => ev(`(() => { const r = { ...roll, t: -1e9, at: -1e9, close: 0, v: 0, top: 0, low: 0, d: 0, gap: 0, done: true }; let t = 0, n = 0; for (let i = 0; i < ${n}; i++) { const g = (${gap})(i); t += g; push(r, t, (${d})(t, g)); if (!r.done && Math.abs(r.sum) >= 30) { pushed(r); n++; } } return n; })()`);
  for (const gap of ['() => 130', 'i => 110 + i * 37 % 60', '() => 250']) assert.equal(await count(20, gap, '() => 120'), 20, gap);
  for (const tau of [250, 400, 600]) for (const gap of ['i => 16', 'i => 8', 'i => i % 7 ? 16 : 120', 'i => i % 3 ? 16 : 55', 'i => i === 6 ? 180 : 16', 'i => i > 4 && i < 9 ? 90 : 16']) for (const v of [.6, 8]) for (const up of [40, 160]) assert.equal(await count(150, gap, `(t, g) => ${v} * g * (t < ${up} ? t / ${up} : Math.exp((${up} - t) / ${tau}))`), 1, [tau, gap, v, up].join());
  for (const gap of ['i => 16', 'i => 8']) assert.equal(await count(200, gap, '(t, g) => (t => 3 * g * (t < 90 ? t / 90 : Math.exp((90 - t) / 300)))(t < 600 ? t : t - 600)'), 2, gap);
  // The first page has none before it. Enlarged, the wheel moves the page, and with Ctrl it still enlarges.
  await key('Home'); await notch(-100); await frames(); assert.equal(await at(), 0); await notch(-200, { modifiers: 2 }); await until('Z > 1'); const y = await ev('wrap.scrollTop'); await notch(100); await until(`wrap.scrollTop > ${y}`); assert.equal(await at(), 0);
});
test('enlarged, the wheel goes on where the page ends, and turning keeps the place', read(5), async () => {
  const notch = async (y, more) => { await wheel('#vWrap', y, more); await frames(); await wait(60); }, down = async () => { await ev('(wrap.scrollTop = wrap.scrollHeight, 1)'); await frames(); }; await view(1); await ev('(enlarge(4), 1)'); await frames(); await ev('(wrap.scrollTop = 0, wrap.scrollLeft = wrap.scrollWidth * .6, 1)');
  const mids = f => ev(`(m => { const l = [...sheet.children].map(g => g.getBoundingClientRect()), k = l.findLastIndex(r => r.left <= m), r = l[k]; return ${f}; })(wrap.getBoundingClientRect().left + wrap.clientWidth / 2)`), column = () => mids('k'), within = () => mids('(m - r.left) / r.width'), side = () => ev('(wrap.scrollLeft + wrap.clientWidth / 2) / wrap.scrollWidth'), u = await within(), left = await side();
  await notch(200); await until('wrap.scrollTop > 100'); assert.equal(await at(), 0); await down(); const end = await ev('wrap.scrollTop');
  await notch(200); assert.equal(await at(), 1); assert.deepEqual(await ev('[wrap.scrollTop, Z]'), [0, 4]); assert.equal(await column(), 0, 'after the right page comes the next left one'); assert.ok(Math.abs(await within() - u) < .02, 'jumped to a side');
  await notch(-200); assert.equal(await at(), 0); assert.equal(await column(), 1); assert.ok(Math.abs(await ev('wrap.scrollTop') - end) < 40, 'back at the end of the page before'); await notch(0, { deltaX: 300 }); assert.equal(await at(), 0);
  // One long push reaches the end and no further, and what is left of one that turned the page does not move the next.
  const many = l => ev(`(() => { for (const deltaY of ${JSON.stringify(l)}) { if (scrolls(wrap, deltaY)) wrap.scrollTop += deltaY; wrap.dispatchEvent(new WheelEvent('wheel', { deltaY, bubbles: true, cancelable: true })); } })()`), long = [30, 40, 50, 60, 55, 50, 45, 40, 30, 20, 10];
  await ev('(wrap.scrollTop = wrap.scrollHeight - wrap.clientHeight - 90, 1)'); await wait(250); await many(long); await wait(80); assert.equal(await at(), 0); await wait(250); await many(long); await wait(80); assert.equal(await at(), 1);
  // The keys keep the place as well. Beside the photo it is the same.
  await ev('(wrap.scrollLeft = wrap.scrollWidth * .6, wrap.scrollTop = 300, 1)'); await key('PageDown'); assert.equal(await at(), 2); assert.ok(Math.abs(await ev('wrap.scrollTop') - 300) < 60 && Math.abs(await side() - left) < .05);
  await key('c'); await until('wrap.classList.contains("linked")'); await notch(100); assert.equal(await at(), 2); await ev('(eye.k = 0, eye.v = 1, size(), 1)'); await notch(200); assert.deepEqual([await at(), await ev('[eye.k, eye.v]')], [2, [1, 0]]); await ev('(eye.v = 1, size(), 1)'); await notch(200); assert.deepEqual([await at(), await ev('[eye.k, eye.v]')], [3, [0, 0]]);
});
test('enlarged, the wheel leads past every page, in the order they are read', read(4), async () => {
  // From the first to the last and back, for either binding, alone and beside the photo
  const where = () => ev('(l => { const m = wrap.getBoundingClientRect(), c = m.left + m.width / 2, linked = wrap.classList.contains("linked"), g = [...sheet.children].filter(g => !g.classList.contains("photo")), k = linked ? eye.k : Math.max(0, g.findLastIndex(g => g.getBoundingClientRect().left <= c)); return l.find(x => x.key === g[k]?.of)?.no; })(list)'), all = [1, 2, 3, 4, 5, 6, 7, 8];
  await stub(`if (p.startsWith('state') && r.book) { r.book.options.swapLR = !!window.turned; for (const s of r.book.shots) s.pages.forEach((p, i) => p.side = (i === 0) === !!window.turned ? 'R' : 'L'); }`);
  for (const swapLR of [false, true]) for (const beside of [false, true]) {
    await ev(`(turned = ${swapLR}, refresh())`); assert.equal(await ev('rtl(list[0].s)'), swapLR); await ev(`(open(list[0].s.page), 1)`); await until('$("viewer").open'); if (beside) { await key('c'); await until('!!pair()'); } await ev('(enlarge(3), 1)'); await ev('(Object.assign(eye, { k: shownPages().findIndex(x => x.key === mine()[0].key), u: .5, v: 0 }), size(), wrap.scrollLeft = shownPages()[0].key === mine()[0].key ? wrap.clientWidth * .2 : wrap.scrollWidth - wrap.clientWidth * 1.2, 1)');
    const go = async d => { await ev(`(readOnward(${d}), 1)`); if (beside) await until('!!pair()'); }, on = [await where()], back = [];
    for (let i = 1; i < 8; i++) { await go(1); on.push(await where()); assert.ok(await ev('wrap.classList.contains("linked") ? eye.v === 0 : wrap.scrollTop === 0')); } assert.deepEqual(on, all, `${swapLR} ${beside}`);
    for (let i = 8; i--;) { back.push(await where()); if (i) await go(-1); } assert.deepEqual(back, [...all].reverse(), `back ${swapLR} ${beside}`); await key('Escape'); await until('!$("viewer").open');
  }
  // Where both pages are in view, the next photo comes.
  await view(1); await ev('(readOnward(1), 1)'); assert.equal(await at(), 1);
});
test('the pages go to where one looked last, and show it', scan(9), async () => {
  await look(1200, 800); await ev('(toEnd(), 1)'); const [first] = await ids(), down = 'scroller.scrollHeight - scroller.clientHeight - scroller.scrollTop < 2 && scroller.scrollTop > 300'; await until(down);
  await click('#lastPages'); await until('$("viewer").open'); await leave(); await wait(100); assert.ok(await ev(down), 'a look at the last capture moves nothing');
  await click('#lastPages'); await until('$("viewer").open'); await key('Home'); await click('#vClose'); await until('!$("viewer").open'); await until(`visible('${first}')`); assert.deepEqual(await ev(`[follow, cards.get('${first}').classList.contains('here')]`), [false, true]); await picture('here'); await until(`!cards.get('${first}').classList.contains('here')`);
});
test('a gap names the pages that may be missing, and leads to where they can be put in', scan(5), async () => {
  const [a, b, c, d, e] = await ids(), main = () => ev('[...$("vBoth").querySelectorAll(".primary")].filter(usable).map(b => b.id)'), cap = k => text(`[data-key="${k}/0"] .cap`);
  await ev(`(window.numbers = { '${a}/0': 1 }, 1)`); await wrong({ [b + '/0']: { gap: [2, 5] }, [c + '/0']: { gap: [9, 1] }, [d + '/0']: { gap: [7, 9] }, [e + '/0']: { gap: [10, 80] } });
  assert.match(await cap(b), /Pages 3–4 of the book may be missing/); assert.match(await cap(c), /Same printed number as page 1/); assert.match(await cap(d), /Page 8 of the book may be missing/); assert.match(await cap(e), /Printed numbers jump from 10 to 80/); assert.equal(await text('#warnMsg'), '4 pages to check'); await picture('gap');
  await view(3); assert.equal(await text('#vCaps > div:first-child > span'), 'Page 3: Pages 3–4 of the book may be missing'); assert.deepEqual(await main(), ['vIns']); await picture('gap-viewer'); await key('ArrowRight'); assert.deepEqual(await main(), []); assert.equal(await shown('#vIns'), false); await key('ArrowLeft'); await click('#vIns'); await until(`S.scanner.before === '${b}'`); assert.match(await text('#armedMsg'), /goes before pages 3–4/);
});
test('pages missing here are looked for elsewhere in the book, and among those taken out', read(6), async () => {
  const [a, b, c, d] = await ids(), cap = k => text(`[data-key="${k}/0"] .cap`), main = () => ev('[...$("vBoth").querySelectorAll(".primary")].filter(usable).map(b => b.id)');
  const all = await keysOf(0, 1, 2, 3, 4, 5), n = Object.fromEntries([1, 2, 5, 0, 3, 0].map((v, i) => [all[i], v]).filter(e => e[1])); await wrong({ [b + '/0']: { gap: [2, 5] } }); await ev(`(window.numbers = ${JSON.stringify(n)}, refresh())`);
  assert.match(await cap(b), /Book page 3–4 is not here but on page 5–6/); await view(3); assert.deepEqual(await main(), []); await picture('elsewhere'); await leave();
  // Of one of the two nothing is known: then it may be missing.
  await ev(`(window.numbers = ${JSON.stringify({ [all[0]]: 1, [all[4]]: 9 })}, refresh())`); assert.match(await cap(b), /Pages 3–4 of the book may be missing/);
  await ev(`askRemove(['${a}'])()`); await settled(); assert.match(await cap(b), /may be missing \(2 pages removed here\)/); await undo(); assert.doesNotMatch(await cap(b), /removed here/);
});
test('one key says that a page is fine, and goes on where checking had stopped', read(6), async () => {
  const [, b, c, d] = await ids(), first = b + '/0', marks = { [first]: { blurred: true }, [b + '/1']: { glare: true }, [c + '/0']: { gap: [2, 5] }, [d + '/0']: { covered: true } }; await wrong(marks); await click('#warn'); assert.equal(await at(), 1); const hint = () => ev('[...$("vCaps").querySelectorAll(".fine:not([hidden]) kbd")].map(k => k.style.visibility !== "hidden")');
  assert.deepEqual(await hint(), [true, false]); assert.deepEqual(await ev('[...$("vCaps").children].map(d => d.firstChild.textContent)'), ['Page 3: Blurred, please retake', 'Page 4: Glare; move the book a little and retake']); await picture('fine-key'); assert.equal(await text('#vFlagN'), '(2)');
  await key('n'); assert.equal(await at(), 2); await leave(); await click('#warn'); assert.equal(await at(), 2); await key('f'); await until('nth(cur) === 3'); await settled(); assert.equal(await text('#toastMsg'), 'No longer marked: page 5.'); await key('f'); await until('nth(cur) === 1'); assert.equal(await shown('#vFlag'), false); await key('f'); await until('toCheck.length === 1'); assert.deepEqual([await at(), await hint()], [1, [true]]);
  await key('f'); await until('/^No longer marked: page 4\\. Nothing is left to check\\.$/.test($("toastMsg").textContent)'); assert.equal(await shown('#undo'), true); await picture('checked'); await key('f'); for (let i = 1; i < 5; i++) { await undo(); assert.equal(await ev('toCheck.length'), i); }
  // Only what was seen is fine: what turns up later about the same page is told, and that alone. Two reasons have a line each.
  await ev(`(open('${d}'), 1)`); await click('#vCaps .fine'); await settled(); await wrong({ ...marks, [d + '/0']: { covered: true, gap: [2, 9] } }); assert.equal(await ev(`flaw(list.find(x => x.key === '${d}/0'))`), 'pages 3–8 of the book may be missing');
  await wrong({ [d + '/0']: { torn: true, glare: true } }); await ev(`(open('${d}'), 1)`); assert.deepEqual((await text('#vCaps .flag')).split('\n'), ['Page 7: Part of the photo is missing', 'Glare; move the book a little and retake']); await picture('two-reasons');
});
test('several pages are said to be fine at once', read(4), async () => {
  const [a, b, c] = await ids(); await wrong(Object.fromEntries([a, b, c].map(id => [id + '/0', { blurred: true }]))); await key('a', mod); await picture('several-fine'); await click('#pFine'); await settled(); assert.equal(await text('#toastMsg'), 'No longer marked: pages 1, 3, 5.'); assert.equal(await ev('toCheck.length'), 0); await undo(); assert.equal(await ev('toCheck.length'), 3); await click(tick(7)); assert.equal(await shown('#pFine'), false);
});
test('buttons keep their places while pages are worked on and warnings come and go', read(6), async () => {
  const [, b] = await ids(); await wrong({ [b + '/1']: { blurred: true } }); await view(3); await ev('(window.b1 = $("vCaps").children[1].querySelector(".fine")).focus()'); await ev('(() => { for (let i = 0; i < 5; i++) { S = structuredClone(S); index(S.book); render(S); } })()'); assert.equal(await ev('b1.isConnected && document.activeElement === b1'), true); await key('Escape'); await until('!$("viewer").open');
  const where = `(() => { const keep = S, r = [], box = b => { const q = b.getBoundingClientRect(); return [q.left, q.top]; }; open('${b}');
    for (const bad of [[], [0], [1], [0, 1]]) { const next = structuredClone(keep); next.gaps = []; next.book.shots[1].pages.forEach((p, i) => Object.assign(p, { blurred: false, glare: false, fine: false, hidden: false, covered: bad.includes(i) })); S = next; index(S.book); render(next); r.push(['vClose', 'vRe', 'vLook', 'vDel', 'vMore', 'vCompare'].flatMap(b => box($(b)))); }
    S = keep; index(S.book); render(keep); $('viewer').close(); return r; })()`;
  for (const w of [1360, 1000, 700]) { await look(w, 860); const [first, ...more] = await ev(where); for (const l of more) assert.ok(l.every((v, i) => Math.abs(v - first[i]) < 2), `at ${w}: ${first} and ${l}`); }
  // Nor do the pages move that somebody looks at.
  await look(1360, 500); await ev('(scroller.scrollTop = 200, 1)'); await until('!follow'); const seen = await ev(`(() => { const keep = S, r = [], places = () => [$("optsBtn"), $("pick")].map(e => Math.round(e.getBoundingClientRect().top)).join(), watched = () => fixed(inView())[0], at = e => Math.round(e.getBoundingClientRect().top); for (const blurred of [false, true, false, true]) { const next = structuredClone(keep); next.gaps = []; for (const s of next.book.shots) for (const p of s.pages) Object.assign(p, { blurred: blurred && s === next.book.shots.at(-1), covered: false, glare: false, fine: false }); const old = S, p = places(), w = watched(), y = at(w); S = next; index(S.book); render(old); r.push([$("warn").hidden, places() === p, at(w) - y]); } return r; })()`);
  assert.deepEqual(seen, [[true, true, 0], [false, true, 0], [true, true, 0], [false, true, 0]]);
});
test('a photo that failed or cannot be read says what to do', read(2), async () => {
  await ev('toCheck.length && askFine(toCheck)()'); await goods(); await bring(1, 'good(0)'); assert.match(await text('#warnMsg'), /^1 photo failed/); assert.equal(await total(), 4); await click('#export'); assert.match(await text('#exWarn'), /^1 photo failed\. Its pages will be missing\./); await picture('export-warning'); await click('#exCheck'); await until('$("viewer").open'); assert.match(await text('#vCaps'), /^none\.jpg: No page found/); await picture('failed-viewer'); await key('Delete'); await until('S.book.shots.length === 2'); await leave(); assert.equal(await ev('lost'), 0);
  // Half of a photo gives pages that are marked; of one that ends where the picture begins nothing can be shown.
  const part = (name, end) => bring(1, `good(600).then(async f => { const b = await f.arrayBuffer(), a = new Uint8Array(b); return new File([b.slice(0, ${end})], "${name}.jpg", { type: "image/jpeg" }); })`);
  await part('half', 'b.byteLength / 2'); assert.ok(await ev('list.filter(x => x.s === S.book.shots.at(-1)).every(x => flawed(x) && wrongs(x)[0] === "part of the photo is missing")')); await undo();
  await part('torn', 'a.findIndex((x, i) => x === 255 && a[i + 1] === 0xda) + 14'); assert.equal(await ev('S.book.shots.at(-1).status'), 'error'); await ev('(open(S.book.shots.at(-1).page), 1)'); await until('unread.size'); await frames(); assert.match(await text('#vCaps'), /torn\.jpg/); assert.match(await text('#vMove'), /damaged[^]*\nRemove it and import the photo again/); assert.deepEqual(await ev('["vLook", "vCompare"].filter(b => !$(b).disabled)'), []); await key('+'); assert.equal(await ev('Z'), 1); await picture('torn'); forgive(/\/raw\//);
  // One that is too small to read is marked.
  await leave(); await bring(1, 'good(600).then(createImageBitmap).then(async b => { const c = Object.assign(document.createElement("canvas"), { width: 450, height: 350 }); c.getContext("2d").drawImage(b, 0, 0, 450, 350); return new File([await new Promise(f => c.toBlob(f, "image/jpeg"))], "tiny.jpg", { type: "image/jpeg" }); })'); assert.match(await ev('trouble(list.at(-1))'), /^Photo too small to be read well/);
});
