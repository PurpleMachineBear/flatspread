// Working without a mouse, and without seeing the screen
import { active, assert, box, bring, click, ev, frames, goods, heard, ids, idle, item, key, keysOf, leave, listen, look, mod, order, pg, picture, press2, read, reload, scan, settled, shoot, shown, test, text, tick, toTile, total, twice, type, undo, until, view, wait, wrong, still } from './help.mjs';

const on = q => ev(`(byKeys(true), document.querySelector(${JSON.stringify(q)}).focus(), 1)`), rest = async () => { await frames(); await wait(40); }, hint = () => ev('!$("shot").hidden && $("shot").className === "typing"');
test('the focus is never lost to somebody who uses the keys', scan(5), async () => {
  const [, b, c, d, e] = await ids(); await toTile(3); await key('Enter'); await until('$("viewer").open'); await leave(); await rest(); assert.equal(await active(), b); await key(' '); assert.equal(await ev('sel.size'), 1); await wait(150); assert.equal((await ids()).length, 5, 'Space took a photo');
  await key('Delete'); await until('S.book.shots.length === 4'); await rest(); assert.equal(await active(), c); await undo(); await rest(); assert.equal((await ids()).length, 5);
  // A button that can do no more keeps the focus.
  await ev(`(open('${d}'), 1)`); await on('#vNext'); for (const _ of 'ab') { await key('Enter'); await rest(); assert.deepEqual([await active(), await ev('cur')], ['vNext', e]); } await leave();
  await on('#optsBtn'); assert.equal(await ev('getComputedStyle($("optsBtn")).outlineStyle'), 'solid'); await key('Enter'); assert.equal(await ev('[...document.querySelectorAll("#opts .seg [aria-pressed=true]")].some(b => b !== document.activeElement && getComputedStyle(b).outlineStyle !== "none")'), false); await key('Escape'); assert.equal(await active(), 'optsBtn');
  await on('#gear'); await key('Enter'); await on('#unplug'); await key('Enter'); await until('S.scanner.status === "off"'); await rest(); assert.equal(await active(), 'gear'); await on('#connect'); await key('Enter'); await until('frames && document.activeElement.id === "shoot"'); await rest(); assert.equal(await active(), 'shoot');
});
test('where a page has gone, or come back to, there the keys are', scan(9), async () => {
  const all = await ids(), seen = async id => { await wait(250); assert.deepEqual(await ev('(e => { const r = e.getBoundingClientRect(), b = scroller.getBoundingClientRect(); return [e.dataset.id, r.top >= b.top - 1 && r.bottom <= Math.min(innerHeight, b.bottom) + 1]; })(document.activeElement)'), [id, true]); };
  await toTile(5); await key(' '); await on('#pMove'); await key('Enter'); await until('$("mover").open'); await type('18'); await key('Enter'); await until(`S.book.shots.at(-1).page === '${all[2]}'`); await seen(all[2]); await undo(); await seen(all[2]);
  await ev(`askRemove(['${all[1]}'])()`); await ev('(toEnd(), 1)'); await click('#goneBtn'); await on('#goneList button:not(.look)'); await key('Enter'); await until(`S.book.shots[1].page === '${all[1]}'`); if (await ev('$("gone").open')) await key('Escape'); await until('!$("gone").open'); await seen(all[1]);
  await toTile(17); await key('Enter'); await until('$("viewer").open'); await key('Home'); await leave(); await seen(all[0]); await key('Escape'); assert.equal(await active(), 'shoot'); await on('#lastPages'); await key('Enter'); await until('$("viewer").open'); await leave(); await rest(); assert.equal(await active(), 'lastPages');
});
test('where Space is asked for, it takes the photo', scan(3), async () => {
  const open = async () => { await toTile(3); await key('Enter'); await until('$("viewer").open'); };
  await open(); await on('#vRe'); await key('Enter'); await until('S.scanner.retake && document.activeElement.id === "shoot"'); await key('Escape'); await until('!S.scanner.retake'); await open(); await on('#vMore'); await key('Enter'); await until('!$("menu").hidden'); await ev(`(${item('Insert pages before')}.focus(), 1)`); await key('Enter'); await until('S.scanner.before && document.activeElement.id === "shoot"'); await key(' '); await until(`S.book.shots.length === 4 && ${idle}`);
  // Also when the browser tells that the viewer is closed only after all that.
  await open(); await ev('(() => { const closed = $("viewer").onclose; $("viewer").onclose = () => setTimeout(() => { closed(); window.late = true; }, 500); window.late = false; return 1; })()'); await on('#vRe'); await key('Enter'); await until('late && S.scanner.retake'); await settled(); assert.equal(await active(), 'shoot'); await key('Escape'); await until('!S.scanner.retake');
  await open(); await ev('(late = false, 1)'); await key('Escape'); await on('#optsBtn'); await until('late'); assert.equal(await active(), 'optsBtn');
});
test('what Space and Esc do is what is written there', scan(3), async () => {
  const n = 3; await toTile(1); await key('ArrowRight'); await until('/^Space selects pages now/.test($("shot").textContent) && !$("shot").hidden'); assert.equal(await shown('#shoot kbd'), false); await picture('space-selects'); await key(' '); assert.equal(await ev('sel.size'), 1); await key('Escape'); assert.equal(await ev('sel.size'), 0); assert.deepEqual([await active(), await shown('#shot'), await shown('#shoot kbd')], ['shoot', false, true]);
  // While a page is to be taken again: first back to the shutter, then away from that.
  await ev('(retake(S.book.shots[0].page), 1)'); await until('S.scanner.retake'); assert.equal(await shown('#disarm kbd'), true); await ev('(focusTile(), 1)'); await until('$("shot").className === "typing"'); assert.deepEqual([await shown('#disarm kbd'), await shown('#shoot kbd')], [false, false]);
  await key('Escape'); assert.deepEqual([await active(), await ev('!!S.scanner.retake'), await shown('#disarm kbd'), await hint()], ['shoot', true, true, false]); await key('Escape'); await until('!S.scanner.retake'); assert.equal((await ids()).length, n);
  // The sign for Space stays only where Space does that.
  const sign = q => ev(`getComputedStyle(document.querySelector('${q} kbd')).visibility`); await on('#lit'); assert.equal(await sign('#shoot'), 'hidden'); await on('#shoot'); assert.equal(await sign('#shoot'), 'visible'); await click('#project'); await until('!stage.hidden'); await on('#sPen'); assert.equal(await sign('#sFreeze'), 'hidden'); await on('#sFreeze'); assert.equal(await sign('#sFreeze'), 'visible');
});
test('Tab goes everywhere, and through a row as one reads it', scan(5), async () => {
  const rows = () => ev(`['header', '#tools', '#picked', '#viewer .bar', '#vCaps > div', '#more', '#controls'].flatMap(q => all(q)).filter(b => b.checkVisibility()).flatMap(b => { const l = [...b.querySelectorAll('button,input,select')].filter(usable).map(e => [e.id || e.textContent, e.getBoundingClientRect()]); return l.slice(1).filter(([, r], i) => Math.abs(r.top - l[i][1].top) < 6 && r.left < l[i][1].left && l[i][0] !== 'pNone' && b.id !== 'picked').map(([n]) => n); })`), [, b] = await ids();
  await toTile(3); const way = []; for (let i = 0; i < 40 && !way.includes('booksBtn'); i++) { await key('Tab'); way.push(await active()); } assert.ok(way.includes('booksBtn'), way.join()); assert.deepEqual(await rows(), []); await wrong({ [b + '/0']: { blurred: true }, [b + '/1']: { blurred: true } }); await view(3); assert.deepEqual(await rows(), []); await leave();
  // A panel closes where Tab leads out of it, and the focus is at its button.
  await on('#gear'); await key('Enter'); assert.equal(await shown('#prefs summary'), true); for (let i = 0; i < 12 && await shown('#prefs'); i++) await key('Tab'); assert.deepEqual([await shown('#prefs'), await active()], [false, 'gear']);
  // In a narrow window what is selected stays where it is while one goes through the buttons for it.
  await look(820, 900); await toTile(9); await key(' '); await wait(250); const id = (await ids())[4], top = () => ev(`Math.round(cards.get('${id}').getBoundingClientRect().top)`), was = await still(top); for (const b of ['pExport', 'pLook', 'pMove', 'pDel']) { await on('#' + b); await frames(); assert.equal(await top(), was, b); } await picture('narrow-keys');
});
test('a page that is fine gives the focus to nothing that would change one', read(4), async () => {
  const [a, b] = await ids(); await wrong({ [a + '/1']: { blurred: true }, [b + '/1']: { blurred: true } }); await on('#warnGo'); await key('Enter'); await until('$("viewer").open'); assert.equal(await ev('cur'), a); await ev('([...document.querySelectorAll("#vCaps .fine")].find(b => !b.hidden).focus(), 1)');
  // Two presses in a moment do it once.
  await twice('Enter'); await until(`cur === '${b}'`); await wait(300); assert.equal(await ev('toCheck.length'), 1); await until('document.activeElement.className === "fine"'); await key('Enter'); await until('!toCheck.length'); await wait(200); assert.equal(await active(), 'vWrap');
  // The focus goes to a page then, which the second press neither opens nor selects.
  await leave(); for (const k of ['Enter', ' ']) { await click(tick(3)); await on('#pDel'); await twice(k); await until('S.book.shots.length === 3'); await wait(300); assert.deepEqual(await ev('[$("viewer").open, sel.size]'), [false, 0], k); await undo(); }
});
test('what happens is said once, in one place', scan(3), async () => {
  const once = m => { const l = m.split(/(?<=[.?!])\s+(?:\| )?/).map(x => x.trim()).filter(Boolean); assert.equal(new Set(l).size, l.length, m); return m; }, [, b, c] = await ids(); assert.equal(await ev('document.querySelectorAll("[role=status],[role=alert],[aria-live]").length'), 1); await ev('askFine(toCheck)()'); await until('begun || greeted'); await wait(300); await listen();
  await shoot(); await until('heardAll.length'); assert.match(once(await heard()), /Captured: pages 7–8\.|Page 7/); await undo(); assert.match(once(await heard()), /Undone: “Captured: [^|]*$/); // the printed numbers may have been read before
  await key('a', mod); assert.match(once(await heard()), /6 selected/); await key('Escape'); await view(1); await heard(); await key('Delete'); await until('S.book.shots.length === 2'); assert.match(once(await heard()), /Removed: .*Pages 1–2 of 4/); await undo(); await leave(); await heard();
  await wrong({ [b + '/0']: { blurred: true } }); await click('#warnGo'); await heard(); await click('#vCaps .fine'); assert.match(once(await heard()), /[Nn]o longer marked.*Nothing is left to check\./); await leave(); await heard();
  await ev(`(insert('${c}'), 1)`); await until('S.scanner.before'); await heard(); await shoot(); assert.match(once(await heard()), /Inserted: pages 5–6\./); await goods(); await bring(2, 'good(600), good(0)'); once(await heard());
  await on('#export'); await key('Enter'); await until('$("exporter").open'); await heard(); await on('#exGo'); await key('Enter'); await until('!$("exDone").hidden', 60000); assert.match(await heard(), /^Preparing .*Exported/);
});
test('the menus of the program and their keys do what they say', read(2), async () => {
  await ev('(window.asked = 0, $("file").click = () => { asked++; }, 1)'); await key('o', mod); assert.equal(await ev('asked'), 1); await key('e', mod); await until('$("exporter").open'); assert.equal(await ev('fromMenu("import")'), true); assert.equal(await ev('asked'), 1, 'not behind a panel'); await key('Escape'); await until('!$("exporter").open');
  await key(',', mod); assert.equal(await shown('#prefs'), true); await picture('preferences'); await click('#importBtn'); assert.equal(await ev('asked'), 2); assert.equal(await shown('#prefs'), false); await ev('fromMenu("new")'); await until('$("books").open'); assert.equal(await active(), 'newTitle'); await key('Escape'); await until('!$("books").open');
  // The size is that of the page one looks at, and else for the window to change.
  assert.equal(await ev('fromMenu("larger")'), false); await view(1); await key('+', mod); assert.equal(await ev('Z'), 1.5); await key('-', mod); assert.equal(await ev('Z'), 1); await ev('(fromMenu("larger"), fromMenu("larger"))'); await key('0', mod); assert.equal(await ev('Z'), 1); await key('e', mod); await until('!$("viewer").open && $("exporter").open'); await key('Escape'); await until('!$("exporter").open');
  const [a, b] = await ids(); await ev(`askRemove(['${a}'])()`); await ev('fromMenu("undo")'); await order([a, b]); await ev('fromMenu("redo")'); await order([b]); await ev('fromMenu("undo")'); await order([a, b]);
});
test('another language is gone on with, and Space works what a screen reader has reached', scan(2), async () => {
  const [a] = await ids(); await ev(`(retake('${a}'), 1)`); await until('S.scanner.retake'); await ev('(window.before = 1, $("lang").value = "zh-Hant", $("lang").onchange({ target: $("lang") }), 1)'); await until('!window.before && typeof S === "object" && S && lang === "zh-Hant" && list.length'); await until('document.activeElement.id === "gear" && /[\\u4e00-\\u9fff]/.test($("say").textContent)');
  assert.equal(await ev('S.scanner.retake'), a); await until('!$("armed").hidden'); await until('frames'); await on('#booksBtn'); await key(' '); await until('$("books").open'); await key('Escape'); assert.equal((await ids()).length, 2);
});
