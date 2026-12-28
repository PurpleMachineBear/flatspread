'use strict';
const $ = id => document.getElementById(id), all = q => [...document.querySelectorAll(q)];
const el = (t, c, x) => { const e = document.createElement(t); if (c) e.className = c; if (x != null) e.textContent = x; return e; };
const icon = n => { const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg'), u = document.createElementNS('http://www.w3.org/2000/svg', 'use'); u.setAttribute('href', '#i-' + n); s.append(u); return s; };
// What the app remembers comes with the page and goes back to the app.
const kept = document.documentElement.dataset;
const keep = (k, v) => { kept[k] = v; return api('settings', { [k]: v }).catch(() => {}); };
const mac = /Mac/.test(navigator.platform);
let bookId = kept.book || '', S = null, live = false, told = false;

// Whether the focus is where it is because somebody put it there, or came along with the mouse.
// A screen reader moves it and presses without any key or mouse that the page could see.
let keyed = true, struck = -1e9;

// Talking to the app
const ERR = {
  'scanner is not connected': 'The scanner is not connected.',
  'scanner disconnected': 'The scanner was disconnected. Please check the USB cable.',
  'scanner not found or held by another program': 'No scanner found, or the maker’s software is using it. Please check power and USB cable, and quit that software.',
  'pages are still being processed': 'Some pages are still in progress. Please try again once they are done.',
  'no pages to export': 'There are no pages to export.',
  'the folder for exports is not there': 'The folder for exports is not there any more. Choose another one, or connect its disk.',
  'authorization cancelled': 'Permission was cancelled, so the scanner is not connected.',
  'part of the photo was lost on the way': 'Part of this photo was lost on the way. Please check the page and retake it if needed.',
  'photo too large': 'The photo is larger than 80 MB and cannot be imported.',
  'the book was changed by another program': 'Another program has changed this book. Please restart Flatspread before going on.',
  'processing stopped the program twice': 'This photo stopped the program twice and is now skipped. The original is still there.',
  'invalid request': 'The app received a request that it does not understand.',
  'the scanner bridge did not start': 'The part that talks to the scanner did not start. Please try again.',
  'not found': 'This item was not found. It may have been removed.',
  'another export is still running': 'Another export is still running.',
  'the export was stopped': 'The export was stopped.',
  'photos could not be saved yet': 'Photos could not be saved yet.',
  'no room for more photos': 'There is no more room for photos, not even in memory. Please make some room on the disk.',
  'the book has pages': 'There are pages in this book by now, so it stays.',
};
const say = m => ERR[m] ? t(ERR[m])
  : /^no page found/.test(m) ? t('No page found. Please keep the whole page in view, on a surface of another color.')
  : /os error 28|No space left/.test(m) ? t('The disk is full. Please make some room.')
  : /os error 2\b/.test(m) ? t('A file of this book is missing.')
  : /os error (1|13|30)\b/.test(m) ? t('The folder with the books cannot be written to.')
  : /^(Failed to fetch|Load failed|NetworkError)/.test(m) ? t('This file could not be read, or the app does not answer.')
  : m === 'unreadable' ? t('The file is damaged, or of a kind that cannot be read here. JPEG and PNG can.')
  : /^jpeg/.test(m) ? t('The photo is damaged and cannot be read.')
  : /^processing failed/.test(m) ? t('This photo could not be processed. The original is still there.') : m;
async function api(path, body) {
  let r;
  try { r = await fetch('/api/' + path, body === undefined ? {} : { method: 'POST', body: JSON.stringify(body) }); }
  catch { if ($('dead').hidden) tell($('dead').textContent); $('dead').hidden = false; throw Error(t('The app does not answer.')); }
  $('dead').hidden = true;
  const j = await r.json().catch(() => ({ error: t('The app does not answer.') }));
  if (!r.ok) throw Object.assign(Error(say(j.error)), { gone: r.status === 404 });
  return j;
}
const act = f => async e => { try { await f(e); } catch (x) { toast(x.message); } };

// What those hear who listen to the screen: one sentence for whatever happens. Nothing else on the
// page speaks up by itself.
// What `about` the same thing has not been said yet when more comes gives way to that.
let saying = [];
const tell = (m, about) => {
  if (!m || saying.some(s => s.m.includes(m))) return;
  if (!saying.length) { $('say').textContent = ''; setTimeout(() => { $('say').textContent = saying.map(s => s.m).join(' '); saying = []; }, 150); }
  saying = saying.filter(s => !(about && s.about === about) && !m.includes(s.m)); // nor is it said twice, alone and with more
  saying.push({ m, about });
};
// Whatever changes a book, or takes a change back, waits for what was asked before, and then sees
// what came of that.
let queue = Promise.resolve();
// What has come to its end, or has to wait, keeps the focus, or the next key would do something else.
// `why` is what one gets to read for a click at it.
const dull = (b, off, why = '') => { b.setAttribute('aria-disabled', !!off); b.dataset.why = why; };
addEventListener('click', e => { const b = e.target.closest?.('[aria-disabled=true]'); if (!b) return; e.preventDefault(); e.stopImmediatePropagation(); b.dataset.why ? toast(b.dataset.why) : tell(t('That was the last step.')); }, true);
const inTurn = f => { const p = queue.then(f); queue = p.catch(() => {}); return p; };
// What is meant by a click is settled at once: `f` notes what is selected and open, and returns what
// to do with it when its turn comes. By then the pages may be others.
const doing = f => act(e => { const run = f(e); return run && inTurn(run); });
// What can be undone stays so after the message is gone, but only while its book is open: nobody
// expects a change elsewhere. It goes from one list to the other once that has worked.
let gone; const undone = [], redone = [];
const undoable = (what, back, again, book = bookId) => { const u = { what, back, again, book }; undone.push(u); redone.length = 0; hush(); if (undone.length > 200) undone.shift(); return u; };
let offered = null; // the step that the message in view would take back
const hush = () => { $('toast').hidden = true; offered = null; }; // what it offers is no longer the latest
const said = u => typeof u.what === 'string' ? u.what : u.what();
const pass = async (u, from, to, run) => {
  if (!from.includes(u)) return false;
  u.hinted = false; byHand();
  // What is gone for good must not stand in the way of all that was done before it.
  try { await run(); } catch (e) { if (e.gone) from.splice(from.indexOf(u), 1); throw e; }
  from.splice(from.indexOf(u), 1); to.push(u); await refresh(); return true;
};
// The order of the photos before a step and after it, with those that were taken out. Pages that
// were moved go back to that. What was taken out keeps its place by itself.
const order = u => !S.book || u?.book && u.book !== bookId ? [] : S.order;
const within = m => m.replaceAll('「', '『').replaceAll('」', '』').replaceAll('“', '‘').replaceAll('”', '’'); // quotes within quotes
// Pages, by their numbers as long as those are few
const these = xs => {
  const runs = []; for (const n of xs.map(x => x.no).filter(Boolean).sort((a, b) => a - b)) runs.at(-1)?.[1] === n - 1 ? runs.at(-1)[1] = n : runs.push([n, n]);
  const n = runs.map(([a, b]) => a === b ? String(a) : `${a}–${b}`).join(', '); return !runs.length || runs.length > 3 || xs.some(x => !x.no) ? count(xs.length) : t(/\D/.test(n) ? 'pages {n}' : 'page {n}', { n });
};
// Shows which pages came back, or changed once more, wherever one is in the book by then.
const showAll = u => {
  if ($('viewer').open || shut() || narrow.matches) return;
  const ids = [...new Set((u.at || []).map(id => still(id)?.id).filter(Boolean))]; if (!ids.length) return;
  // All of them, if they fit; else the first, unless some are there
  const a = cards.get(ids[0]), z = cards.get(ids.at(-1)), fit = a && z && z.getBoundingClientRect().bottom - a.getBoundingClientRect().top <= scroller.clientHeight;
  if (!ids.some(visible)) a?.scrollIntoView({ block: 'center' });
  if (fit && !ids.every(visible)) for (const c of [z, a]) c.scrollIntoView({ block: 'nearest' });
  follow &&= low();
  for (const id of ids) if (visible(id)) point(cards.get(id));
};
const undo = async u => {
  const what = said(u), is = order(u); hush(); if (!await pass(u, undone, redone, () => u.back(u.was))) return;
  u.is = is;
  u.home = bookId; toast(u.undid && u.undid() || t('Undone: “{what}”', { what: within(what.replace(/[。.]$/, '')) }), () => inTurn(() => redo(u)), t('Redo'));
  const e = document.activeElement; if (keyed && e?.matches('.shot')) e.scrollIntoView({ block: 'nearest' }); else showAll(u);
  ways();
};
const redo = async u => { const was = order(u); hush(); if (!await pass(u, redone, undone, () => u.again(u.is))) return; u.was = was; offer(said(u), u); showAll(u); ways(); };
// A photo on its way is what was done last, so it is waited for.
const landed = async () => { for (let i = 1; S.scanner.taking && i < 300; i++) { await new Promise(f => setTimeout(f, 50)); if (i % 20 === 0) await refresh(); } };
// A move is undone in the book where the pages came from. Where they went to, something older would
// be undone in its stead, so that is said first.
// What the scanner has done meanwhile by itself does not come before what the message still offers.
const atHand = () => $('toast').hidden ? null : offered, nextBack = o => { const i = undone.indexOf(o); return i >= 0 && undone.slice(i + 1).every(u => u.auto) ? o : undone.findLast(u => !u.book || u.book === bookId); };
const nextForth = () => redone.findLast(u => !u.book || u.home === bookId);
const takeBack = doing(() => { const o = atHand(); return async () => {
  await landed(); const u = nextBack(o), m = undone.findLast(u => u.into === bookId), from = m && S.books.find(b => b.id === m.book);
  if (from && !m.hinted && undone.indexOf(m) > undone.indexOf(u)) { m.hinted = true; return toast(t('The last pages here came from “{book}”. Undo the move there.', { book: from.title }), () => inTurn(() => openBook(from.id)), t('Open that book')); }
  if (u) await undo(u); else toast(t('There is nothing to undo.'));
}; });
const takeForth = doing(() => async () => { const u = nextForth(); if (u) await redo(u); else toast(t('There is nothing to redo.')); });
// Both have their buttons, which say what they are about.
$('undoBtn').onclick = takeBack; $('redoBtn').onclick = takeForth;
function ways() {
  $('undoBox').hidden = !S.book && !undone.length && !redone.length;
  for (const [b, u, name, none] of [[$('undoBtn'), nextBack(atHand()) || undone.find(u => u.into === bookId), 'Undo', 'There is nothing to undo.'], [$('redoBtn'), nextForth(), 'Redo', 'There is nothing to redo.']]) {
    dull(b, !u, t(none)); b.title = u && S.book ? t(name) + t(': ') + said(u).replace(/[。.]$/, '') : t(name);
  }
}
for (const b of [$('undoBtn'), $('redoBtn')]) b.onpointerenter = b.onfocus = ways;
// Behind an open dialog everything is inert, so the message has to move in there, and out again.
const seat = () => { const home = all('dialog[open]').at(-1) || ($('stage').hidden ? document.body : $('stage')); if ($('toast').parentNode === home) return; if (!saying.length) $('say').textContent = ''; home.append($('say'), $('toast')); };
const modal = d => { d.showModal(); seat(); };
addEventListener('close', seat, true);
// In the viewer it lies above the words about the pages, however many lines they take.
const aside = () => { if ($('viewer').open) $('viewer').style.setProperty('--caps', Math.max(10, innerHeight - $('vCaps').getBoundingClientRect().top + 10) + 'px'); };
function toast(m, run, name, about) {
  const box = $('toast'); seat(); offered = null;
  $('toastMsg').textContent = m; $('undo').hidden = !run; aside(); $('undo').textContent = name || t('Undo');
  $('undo').onclick = run && act(async () => { box.hidden = true; await run(); });
  // Beside an open panel, not over it
  const p = document.querySelector('.pop:not([hidden])')?.getBoundingClientRect(); box.dataset.side = !p ? '' : p.left + p.right > innerWidth ? 'left' : 'right';
  box.hidden = false; if (about !== false) tell(m, about); fade(run ? 12000 : 6000);
}
// What is wrong with a photo stays in the message for as long as it takes to read, also when the
// scanner goes on meanwhile. Its button is for the page that still lies there.
let alarms = [];
function report(m, id, run, name) {
  const old = alive().filter(a => a.id !== id); if (id) old.push({ m, id, run, name, till: performance.now() + 12000 }); else if (!old.length) return toast(m);
  const can = old.findLast(a => a.run && (stage.hidden || a.id === newest)) || {};
  toast([...id ? [] : [m], ...old.map(a => a.m)].join('\n'), can.run, can.name, false); alarms = old; tell(m); fade(12000);
}
const alive = () => $('toast').hidden ? [] : alarms.filter(a => a.till > performance.now() && complaint(a.id));
// It stays while somebody is about to press its button.
const fade = ms => { clearTimeout(gone); gone = setTimeout(() => { if ($('undo').matches(':hover,:focus')) fade(2000); else hush(); }, ms); };
const offer = (m, u) => { const here = u && (!u.book || u.book === bookId); toast(m, here && (() => inTurn(() => undo(u)))); if (here) offered = u; };
// Does something, says so, and knows how to take it back and to do it again. What is said may
// depend on what came of it.
const change = async (what, run, back, quiet, book = bookId, undid, at) => {
  const was = order(); byHand(); await run(); const u = Object.assign(undoable(what, back, run, book), { was, undid, at }); await refresh();
  quiet ? tell(said(u)) : offer(said(u), u);
};

// The scanner has its say in what happens, too: the app numbers its photos, so that none is missed
// or taken for something else, whatever goes on besides. Each can be undone.
let heardOf = '', heardNew = []; // the number of the last one, and those not shown yet
function hear() {
  if (heardOf === '' || S.scanner.taken < heardOf) heardOf = S.scanner.taken;
  for (const p of S.taken) if (p.n > heardOf) {
    heardOf = p.n; heardNew.push({ ...p, step: p.was ? replaced(p) : captured(p) });
    if (p.lost) toast(t('What this photo was meant for is gone. It is now at the end of “{book}”.', { book: S.books.find(b => b.id === p.book)?.title || '' }));
  }
}
let sent = 0, got = 0; // an answer that comes late must not bring back what is over
async function refresh() {
  const id = bookId, no = ++sent, r = await api(`state?book=${encodeURIComponent(id)}&since=${heardOf}`);
  if (id !== bookId) return refresh(); // another book was opened meanwhile
  if (no < got) return;
  got = no;
  const old = S; S = r; hear();
  if (S.broken.length && !told) { told = true; toast(t('{n} {n|book|books} cannot be read. See “Books” for details.', { n: S.broken.length })); }
  if (bookId && !S.book) { bookId = ''; keep('book', ''); }
  // The first photo without a book starts one.
  if (!bookId && S.scanner.status === 'on' && S.books.some(b => b.id === S.scanner.book)) { bookId = S.scanner.book; keep('book', bookId); return refresh(); }
  render(old);
}
let pend = false, again = false;
async function poke() {
  if (pend) { again = true; return; }
  pend = true;
  try { await refresh(); } catch { }
  pend = false;
  if (again) { again = false; poke(); }
}

// The pages of the book, in order. A page left out of the export has no number.
let most = 0; // so many photos were waiting to be worked on
let list = [], total = 0, toCheck = [], lost = 0; // lost: photos that failed
// What looks wrong with a page, the worst first. A page that is `fine` has nothing that nobody has looked at.
const flawsOf = x => !x.p || x.p.fine ? [] : [x.s.error && 'error', ...['torn', 'tiny', 'cut', 'blurred', 'covered', 'glare'].filter(f => x.p[f])].filter(Boolean);
const flawed = x => x.s.status === 'error' || !!x.p && !x.p.hidden && (!!x.gap || flawsOf(x).length > 0);
// All that is shown to be wrong with a page now, as the app notes it when somebody finds that fine
const shown = x => [...flawsOf(x).map(f => `${named(x)} ${f}`), ...(x.gap?.steps || [])];
function pagesOf(b) {
  const out = [], gaps = new Map((S.gaps || []).map(g => [g.page, g])); let n = 0;
  for (const s of b?.shots || []) {
    const ps = s.status === 'error' ? [] : s.pages;
    ps.forEach((p, i) => out.push({ s, p, i, key: `${s.id}/${i}`, no: p.hidden ? 0 : ++n, gap: gaps.get(`${s.id}/${i}`) }));
    if (!ps.length) out.push({ s, p: null, i: 0, key: s.id + '/0', no: 0 });
  }
  return out;
}
// While a photo is in work, and also if that fails, the pages made before are shown.
const url = (x, z) => x.s.made < 0 ? '' : `/page/${S.book.id}/${x.s.id}/${x.s.made}/${x.i}/${z}`;
const span = ns => { ns = ns.filter(Boolean); if (!ns.length) return ''; const a = Math.min(...ns), b = Math.max(...ns); return a === b ? String(a) : `${a}–${b}`; };
const nos = id => span(list.filter(x => x.s.id === id).map(x => x.no));
const called = id => { const n = nos(id); return !n ? t('this capture') : /–/.test(n) ? t('pages {n}', { n }) : t('page {n}', { n }); };
// The same with the numbers that one sees in the book, where these are others
const inBook = id => { const n = span(list.filter(x => x.s.id === id && x.no).map(x => S.printed?.[x.key])); return called(id) + (n && n !== nos(id) ? t(' (printed {n})', { n }) : ''); };
const rtl = s => s.pages.length === 2 && s.pages[0].side === 'R';
// Where a page lies in its photo, whichever way up that is shown
const lies = x => !x.p ? undefined : x.p.side === 'S' ? 'S' : (x.p.side === 'R') !== (x.s.way >= 180) ? 'R' : 'L';
const trouble = x => [woe(x), jump(x)].filter(Boolean).join('\n');
const file = s => s.name ? s.name + t(': ') : ''; // where it comes from a file, that is the one to import again
const WOE = {
  error: x => t('This page could not be processed again, so the earlier version is shown.') + t(' ') + say(x.s.error),
  torn: () => t('Part of this photo is missing. Retake the page, or import the photo again.'),
  tiny: () => t('The photo is so small that the text can hardly be read.'),
  cut: () => t('The photo ends in the middle of the text. Retake it with the whole page in view.'),
  blurred: () => t('Blurred because the paper was still moving. Please retake.'),
  covered: () => t('Fingers may hide something. Compare, and retake if needed.'),
  glare: () => t('A lamp reflects off the paper. Move the book a little and retake; both photos are then combined.'),
};
const woe = x => { const l = flawsOf(x); return x.s.status === 'error' ? file(x.s) + say(x.s.error) : (['torn', 'tiny', 'cut'].includes(l[0]) ? file(x.s) : '') + l.map(f => WOE[f](x)).join('\n'); };
// The same words wherever it is said
const leap = g => t(g.to > g.from ? 'printed numbers jump {from} → {to}' : g.to < g.from ? 'printed numbers go back {from} → {to}' : 'printed number {to} appears twice', g);
const twin = x => x.gap && x.gap.to <= x.gap.from ? list.find(y => y.no && y.key !== x.key && S.printed?.[y.key] === x.gap.to) : null; // the page with the same printed number
const jump = x => x.gap ? large(leap(x.gap)) + t('. ') + (twin(x) ? t('Page {n} has the same number.', { n: twin(x).no }) + t(' ') : '') + t(x.gap.to > x.gap.from ? 'Pages may be missing before this one.' : x.gap.to < x.gap.from ? 'Pages may be in the book twice.' : 'This page may have been captured twice.') : '';
const large = m => m.charAt(0).toUpperCase() + m.slice(1);
const SHORT = { error: () => t('could not be processed again'), torn: () => t('part of the photo is missing'), tiny: () => t('photo too small'), cut: () => t('text cut off at the edge'), blurred: () => t('blurred, please retake'), covered: () => t('fingers in the way'), glare: () => t('glare on glossy paper') };
const wrongs = x => [...flawsOf(x).map(f => SHORT[f]()), x.gap && leap(x.gap)].filter(Boolean);
const flaw = x => wrongs(x).join(t(', '));
const flaws = xs => { const m = new Map(); for (const x of xs) m.set(flaw(x), [...m.get(flaw(x)) || [], x.no]); return [...m].map(([f, n]) => t(n.length > 1 ? 'Pages {n}' : 'Page {n}', { n: span(n) }) + t(': ') + f).join(' · '); };
const count = n => t('{n} {n|page|pages}', { n });

function render(old) {
  const b = S.book, c = S.scanner, on = c.status === 'on', was = old?.scanner.status === 'on';
  const other = old?.book?.id !== b?.id, ids = [...new Set(list.map(x => x.s.id))];
  list = pagesOf(b); total = list.filter(x => x.no).length; toCheck = list.filter(flawed); lost = toCheck.filter(x => !x.p).length;
  const busy = (b?.shots || []).filter(s => s.status === 'queued').length;
  if (busy) most = other ? 0 : Math.max(most, busy); else { if (most > 4) tell(t('All pages are done.')); most = 0; }
  // Where the photo is gone that the keys had reached, the one next to it is.
  if (nth(focusKey) < 0) { const i = ids.indexOf(focusKey); focusKey = still(focusKey)?.id || [...ids.slice(i + 1), ...ids.slice(0, Math.max(0, i)).reverse()].find(k => nth(k) >= 0) || b?.shots[0]?.id || ''; }
  if (old && c.status !== old.scanner.status) tell(on ? t('The scanner is connected.') : c.status === 'connecting' ? t('Connecting…') : c.error ? say(c.error) : t('The scanner is not connected.'));
  if (old && c.light !== old.scanner.light) tell(`${t('Brightness')} ${c.light}`, 'light');
  // What is selected stays so when it is taken again.
  const nowadays = ids => ids.map(id => still(id)?.id).filter(Boolean);
  if (sel.size) { const l = nowadays([...sel]); sel.clear(); l.forEach(id => sel.add(id)); base = nowadays(base); anchor = still(anchor)?.id || ''; }

  if (document.activeElement !== $('title') || other) $('title').value = b ? b.title : '';
  $('title').disabled = !b;
  $('count').textContent = !b || !list.length ? '' : count(total); $('busy').textContent = busy ? '· ' + t('{n} {n|photo|photos} in progress', { n: busy }) : '';
  $('export').disabled = !S.exporting && !total; dull($('export'), !S.exporting && busy > 0, t('Some pages are still in progress.')); $('export').textContent = t(S.exporting ? 'Exporting…' : 'Export'); $('export').title = busy ? t('Some pages are still in progress.') : '';
  $('export').classList.toggle('primary', !stageOn() && total > 0); ways();
  $('project').hidden = !on; $('connect').hidden = stageOn();
  if (!on && !stage.hidden) { leave(); toast(say(c.error || 'scanner is not connected')); }
  scanPane(on, was);
  // Pages that are no longer there cannot be taken again.
  const mineNow = on && b && c.book === b.id && !c.taking && !asking;
  if (mineNow && c.retake && !still(c.retake)) { const back = hadBefore; hadBefore = false; target(back).catch(() => {}); }
  // Where the next one was to go in before a page, it is the page after that then.
  if (mineNow && slot && c.before === slot && !still(slot)) { const next = beyond(slot, 'before'); next ? insert(next.id) : over(); }
  if (b) {
    const o = b.options, fixes = ['flatten', 'fingers', 'edges', 'specks'].filter(k => o[k]).length;
    for (const s of all('#opts .seg')) press(s, o[s.dataset.key]);
    for (const i of all('[data-opt]')) i.checked = o[i.dataset.opt];
    $('rotNow').textContent = o.rotate + '°'; $('optsBtn').title = $('optsSum').textContent = `${t(COLOR[o.color])} · ${t(PAGES[o.pages])} · ${t('{n} {n|correction|corrections}', { n: fixes })}`;
  }
  const out = b?.removed || []; $('goneRow').hidden = !out.length; $('goneN').textContent = t('Removed: {what}', { what: count(out.reduce((n, r) => n + (r.shot.pages.length || 1), 0)) });
  if ($('gone').open) goneList();
  $('tools').hidden = !b; $('pick').hidden = $('sizeBox').hidden = !list.length;
  // Warnings come and go while photos are worked on: neither the buttons nor the pages may move.
  const seen = other ? [] : inView(); $('warn').hidden = !toCheck.length; const none = refused.get(bookId) || []; $('refused').hidden = !none.length; $('refusedMsg').textContent = t('{n} {n|file was|files were} not imported', { n: none.length });
  $('warnMsg').textContent = [lost && t('{n} {n|photo|photos} failed', { n: lost }), toCheck.length > lost && t('{n} {n|page|pages} to check', { n: toCheck.length - lost })].filter(Boolean).join(' · ');
  fill(); grid(); hold(seen); stick(); picked(); steps(on);
  if (other) { warned = []; lasting(); digits = $('exName').dataset.own = ''; news.clear(); [newest, instead] = latest.get(b?.id) || ['', '']; recent = []; known = new Set((b?.shots || []).map(s => s.id)); missed.clear(); follow = on; }
  arrivals(old, on); if (!other) skipped();
  // What was undone, taken again or is fine is not wrong any more, and what was moved is another page.
  if (!$('shot').hidden && over1.below !== below(over1.kind).join('\n')) over1.m ? overlay(over1.m, over1.kind, over1.end && over1.end - performance.now()) : lasting();
  judged();
  if (on && !was && !narrow.matches) toEnd();
  if (joining && c.status !== 'connecting') { joining = false; (on ? $('shoot') : $('viewGo')).focus({ focusVisible: true }); }
  lastPane(); if (other) goBack(on); waits(hadBefore ? 'had' : regain);
  if ($('viewer').open) view();
  if (old?.exporting || S.exporting) progress(old || S);
  // What the disk refuses stays in view until it is mended.
  const no = S.trouble ? say(S.trouble) + (S.trouble === 'the book was changed by another program' ? '' : t(' ') + t('As long as this lasts, the latest changes are only in memory, so please do not quit.')) : '';
  if ($('full').textContent !== no) { $('full').textContent = no; $('full').hidden = !no; if (no) { tell(no); sound(false); } }
  if ($('mover').open) moverName();
  $('exDir').textContent = short(S.exports.dir); $('exDir').title = S.exports.dir; $('exChoose').hidden = !S.exports.choose;
  if ($('exporter').open && !$('exportForm').hidden) { exportWhat(); exportNote(); nameIt(); }
}
const COLOR = { color: 'Color', gray: 'Gray', bw: 'B/W', photo: 'Original colors' }, PAGES = { auto: 'Auto', double: 'Two pages', single: 'One page' };
function press(seg, v) { for (const b of seg.children) b.setAttribute('aria-pressed', b.dataset.v === v); }

// The capture with this name, or the one that took its place
const still = id => id && S.book?.shots.find(s => s.id === id || s.under?.includes(id));
// The nearest one that is there `before` or `after` which a capture taken out was
const beyond = (id, way) => { const all = S.order || [], i = all.indexOf(id), there = id => S.book.shots.find(s => s.id === id); return i < 0 ? undefined : (way === 'before' ? all.slice(i + 1) : all.slice(0, i).reverse()).map(there).find(Boolean); };

// What has come in since the last look. The scanner says so aloud, because one looks at the book.
let known = new Set(), news = new Map(), missed = new Set(), follow = true;
let newest = '', instead = ''; // the capture taken last, and the one it replaced
const latest = new Map(); // the same for the other books
// Captures whose page numbers may still turn out to jump: some do only with the pages after them.
// Once the numbers have been read, nothing is said until the next capture.
let recent = [], readOn = false, looked = true;
const byHand = () => { recent = []; looked = true; }; // what comes of a change that somebody makes is in the list
const quiet = new Set(); // captures that come back by an undo
function arrivals(old, on) {
  let more = false, taken = false; const put = [], were = new Set((old?.book?.shots || []).map(s => s.id));
  for (const p of heardNew) latest.set(p.book, [p.shot, p.was]); // also of a book that was left before its photo came
  const mine = heardNew.filter(p => p.book === bookId && still(p.shot)); heardNew = [];
  for (const p of mine) {
    const into = !!slot && p.before === slot;
    turnOf.set(p.shot, p.n); news.set(p.shot, p.was ? p.step : null); taken ||= !!p.was || into; [newest, instead] = [p.shot, p.was]; recent = [...recent, p.shot].slice(-4); readOn = looked = false; added = into ? p.shot : ''; if (into) { slot = before = ''; put.push(p.shot); }
    if (!p.was) regain = '';
    flash();
  }
  for (const s of S.book?.shots || []) {
    if (!known.has(s.id)) {
      known.add(s.id);
      if (quiet.delete(s.id)) put.push(s.id);
      else if (!put.includes(s.id) && !s.under?.some(id => were.has(id))) { more = true; if (!follow || narrow.matches || held()) missed.add(s.id); } // it takes no other's place
    }
    if (news.has(s.id) && s.status !== 'queued') { announce(s, news.get(s.id)); news.delete(s.id); }
  }
  if (put.length && !narrow.matches) cards.get(put.at(-1))?.scrollIntoView({ block: 'nearest' });
  if (more && !narrow.matches && !held() && (follow || low())) toEnd(); else pill();
  if (taken) { const s = S.book.shots; if (s.at(-1).id === newest) { if (hadBefore) act(() => target(true))(); } else if (hadBefore) regain = newest; hadBefore = false; scanPane(on, on); }
  if (S.scanner.error && S.scanner.error !== old?.scanner.error || S.scanner.dropped > (old?.scanner.dropped || 0)) sound(false);
}
const restore = (b, shots) => { quietly(...shots); return api(`books/${b}/restore`, { shots }); };
const remove = (b, shots, undone = false) => api(`books/${b}/remove`, { shots, undone }); // `undone`: this takes back their capture
// What it took by itself is nothing that somebody did, so that neither ends a redo nor a message.
const byScanner = (p, what, back, again) => { if (!p.auto) return undoable(what, back, again, p.book); const u = { what, back, again, book: p.book, auto: true }; undone.push(u); return u; };
const captured = p => byScanner(p, () => t('Captured: {what}.', { what: called(p.shot) }), () => remove(p.book, [p.shot], true), () => restore(p.book, [p.shot]));
const replaced = p => byScanner(p, () => t('Retaken: {what}.', { what: called(p.shot) }), () => restore(p.book, [p.was]), () => restore(p.book, [p.shot]));
// In a narrow window the live picture may be scrolled away, with all that stands over it.
const unseen = () => { const r = $('view').getBoundingClientRect(); return r.bottom < 90 || r.top > innerHeight - 90; };
// Which page it is shows only when all before it are done.
const certain = s => { const all = S.book.shots; return !all.slice(0, all.indexOf(s)).some(o => o.status === 'queued'); };
const complaint = id => {
  const s = S.book?.shots.find(s => s.id === id), bad = s ? list.filter(x => x.s === s && flawed(x)) : [];
  return !bad.length ? '' : s.status === 'error' ? trouble(bad[0]) : certain(s) ? flaws(bad) : [...new Set(bad.map(flaw))].join(' · ');
};
function announce(s, u) {
  const what = complaint(s.id), sure = certain(s);
  if (what) { warn(s.id); sound(false); } else overlay('✓ ' + (sure ? nos(s.id) || t('Left out') : ''), '', 1500);
  const well = t('Captured: {what}.', { what: sure ? called(s.id) : t('this capture') });
  if (what && !stage.hidden) report(`⚠ ${what}`, s.id, () => { freeze(false); toast(t('Hold still…')); return api('scanner/shoot', { book: bookId, replace: s.id }); }, t('Retake')); // the page is still lying there
  else if (what && unseen()) report(`⚠ ${what}`, s.id, () => still(s.id) && retake(s.id), t('Retake'));
  else if (stage.hidden) tell(what || !u && well);
  else if (!u) report(well);
  // What is wrong comes before what one did. That can be undone all the same.
  if (u && undone.includes(u) && !(what && (!stage.hidden || unseen()))) alive().length ? report(said(u)) : offer(said(u), u);
}
// A page may have been skipped, which shows only when its number has been read. Say so while the
// book still lies open near that place. What comes of moving or removing pages later is in the list.
function skipped() {
  if (looked || S.scanner.status !== 'on') return;
  const x = list.find(x => x.gap && recent.includes(x.s.id) && !x.p.hidden); if (S.reading) readOn = true;
  if (!x) { if (readOn && !S.reading && still(recent.at(-1))?.status !== 'queued') looked = true; return; }
  recent = recent.filter(id => id !== x.s.id);
  const m = t('Page {n}', { n: x.no }) + t(': ') + leap(x.gap);
  warn(x.s.id); sound(false); if (!stage.hidden || unseen()) { const a = alive().find(a => a.id === x.s.id); report(a ? `${a.m}\n⚠ ${m}` : `⚠ ${m}`, x.s.id, a?.run, a?.name); } else tell(m);
}
// Photos from files are looked at when all of them are done, and when their book is open: what was
// brought into another one is said there. What is said of several imports at once is said together.
const brought = [], refused = new Map(); let importing = 0, several = [], batch = [], importsTold = []; // refused: the files that did not come in, by book, until somebody has seen to them; several: the photos put in between; batch: the imports that were under way together; importsTold: those in the last message
function judged() {
  if (importing) return false;
  const now = new Map((S.book?.shots || []).map(s => [s.id, s.status])), g = brought.filter(g => g.book === bookId && !g.ids.some(id => now.get(id) === 'queued')); if (!g.length) return false;
  for (const x of g) brought.splice(brought.indexOf(x), 1);
  const wrong = x => g.some(g => g.ids.includes(x.s.id)) && flawed(x);
  if (!list.some(wrong)) return false;
  if (list.some(x => !x.p && wrong(x))) sound(false);
  // As long as others are told of there, they stay in the message.
  const there = !$('toast').hidden && $('toastMsg').textContent === importsTold.text ? importsTold : []; tellImports([...there, ...g.filter(x => !there.includes(x))]); return true;
}
function tellImports(gs) {
  // How many are to be checked stands above the pages, if that can be seen.
  let first = ''; const bar = $('warn').getBoundingClientRect(), bare = $('warn').hidden || bar.bottom < 0 || bar.top > innerHeight;
  const lines = gs.map(g => {
    const here = g.book === bookId && !brought.includes(g), its = here ? list.filter(x => g.ids.includes(x.s.id) && flawed(x)) : [], bad = its.filter(x => x.s.status === 'error').map(x => x.s.name), n = bare ? its.length - bad.length : 0; first ||= its[0]?.key || '';
    return (g.book === bookId ? '' : t('“{book}”', { book: S.books.find(b => b.id === g.book)?.title || '' }) + t(': ')) + [g.sum(bad.length), bad.length && t('{n} {n|photo|photos} failed', { n: bad.length }) + t(': ') + some(bad), n && t('{n} {n|page|pages} to check', { n })].filter(Boolean).join('\n');
  }).join('\n');
  const u = gs.length === 1 && gs[0].u && gs[0].book === bookId ? gs[0].u : null, new1 = lines.split('\n').filter(l => !gs.some(g => importsTold.includes(g)) || !importsTold.text.split('\n').includes(l)); importsTold = Object.assign([...gs], { text: lines });
  toast(lines, ...first && bare ? [() => at(first) >= 0 && open(first), t('Check pages')] : u ? [() => inTurn(() => undo(u)), ''] : refused.get(bookId)?.length ? [showFiles, t('Show files')] : [undefined, ''], false); tell(new1.join(' '));
}
const some = names => names.slice(0, 3).join(t(', ')) + (names.length > 3 ? '…' : '');
const quietly = (...ids) => ids.forEach(i => { quiet.add(i); known.delete(i); });
// Over the live picture stands what comes next, or what came of the last photo. What is wrong with
// one stays there for as long as it takes to read, below what is said of a newer one: neither hides
// the other. Of many only the newest is told, and how many more there are: the book has to be seen.
let fading, over1 = { m: '', kind: '', below: '' }, warned = []; // what stands there; the photos with something wrong, the newest first
const turnOf = new Map(); // the number under which the scanner took a photo
const stillWarned = () => warned.filter(w => w.till > performance.now() && complaint(w.id));
const below = kind => {
  const l = ['', 'bad', 'hold'].includes(kind) ? stillWarned().map(w => '⚠ ' + complaint(w.id)) : [];
  return l.length < 3 ? l : [l[0], t('{n} pages to check in all', { n: toCheck.length })];
};
function warn(id) { warned = [...stillWarned().filter(w => w.id !== id), { id, till: performance.now() + 5000 }].sort((a, b) => (turnOf.get(b.id) || 0) - (turnOf.get(a.id) || 0)); lasting(); }
const lasting = () => { const l = stillWarned(); if (l.length) overlay('', 'bad', Math.max(...l.map(w => w.till)) - performance.now()); else { clearTimeout(fading); $('shot').hidden = true; standing(); } };
function overlay(m, kind, ms) {
  if (['lull', 'ready'].includes(kind)) tell(m);
  const e = $('shot'), bad = below(kind); over1 = { m, kind, end: ms && performance.now() + ms, below: bad.join('\n') };
  // A number stays with the word before it, and with where it leads to.
  const lines = [m, ...bad].filter(Boolean).map((l, i) => el('span', i || !m ? 'woe' : '', l.replace(/(\p{L}) (?=\d)/gu, '$1\u00a0').replaceAll(' → ', '\u00a0→\u00a0')));
  e.replaceChildren(...lines.flatMap((l, i) => i ? ['\n', l] : [l])); e.className = kind || (bad.length ? 'bad' : ''); e.hidden = false;
  clearTimeout(fading); fading = ms && setTimeout(lasting, ms);
}
// What holds as long as the keys are somewhere else than on the shutter. What a photo has to say
// comes first, and this again after it.
// Space presses the button that the keys have reached. Its sign stays only where it does what it says.
const hint = () => { const a = document.activeElement; document.documentElement.classList.toggle('pressing', keyed && a.matches('button,input,select,summary') && a !== $('shoot') && a !== $('sFreeze')); };
addEventListener('focusin', () => hint()); addEventListener('focusout', () => setTimeout(hint));
const elsewhere = () => S?.scanner.status !== 'on' ? '' : document.activeElement === $('title') ? 'You are typing the title. Press Enter to go back to capturing.' : keyed && !$('scan').hidden && $('grid').contains(document.activeElement) ? 'Space selects pages now. Press Esc to go back to capturing.' : '';
function standing() {
  const e = $('shot'), m = elsewhere(); $('scan').classList.toggle('away', !!m);
  if (m && (e.hidden || ['typing', 'ready', 'lull'].includes(e.className))) overlay(t(m), 'typing', 0); else if (!m && e.className === 'typing') e.hidden = true;
}
function flash() { const v = $('view'); v.classList.add('flash'); setTimeout(() => v.classList.remove('flash'), 250); sound(true); }
let audio;
addEventListener('pointerdown', () => audio?.resume(), true);
function sound(good) {
  if (kept.sound === 'off') return;
  try {
    audio ??= new AudioContext(); audio.resume();
    for (const [f, at, len] of good ? [[1250, 0, .05]] : [[330, 0, .16], [247, .2, .22]]) {
      const o = audio.createOscillator(), g = audio.createGain(), T = audio.currentTime + at;
      o.frequency.value = f; o.connect(g).connect(audio.destination);
      g.gain.setValueAtTime(.18, T); g.gain.exponentialRampToValueAtTime(.001, T + len); o.start(T); o.stop(T + len);
    }
  } catch { } // no loudspeaker, no sound
}
// In a narrow window everything scrolls together. The live picture is on top there, so nothing
// scrolls by itself.
const scroller = $('scroll'), narrow = matchMedia('(max-width:860px)');
function toEnd() { missed.clear(); follow = true; pill(); stick(true); if (narrow.matches) $('grid').lastElementChild?.scrollIntoView({ block: 'end' }); }
const low = () => scroller.scrollTop + scroller.clientHeight > scroller.scrollHeight - 120;
const visible = id => { const r = cards.get(id)?.getBoundingClientRect(), m = r && (r.top + r.bottom) / 2; return !!r && m > Math.max(0, scroller.getBoundingClientRect().top) && m < innerHeight; };
function pill() { for (const id of missed) if (visible(id)) missed.delete(id); const n = list.filter(x => missed.has(x.s.id)).length; $('pill').hidden = !n || sel.size > 0; $('pill').textContent = '↓ ' + t('{n} new {n|page|pages}', { n }); }
$('pill').onclick = () => { const x = list.find(x => missed.has(x.s.id)); if (keyed && x) focusKey = x.s.id; if (missed.has(S.book.shots.at(-1).id)) toEnd(); else { cards.get(x?.s.id)?.scrollIntoView({ block: 'center' }); pill(); } if (keyed) focusTile(); };
// Only somebody scrolling up ends the following: not pages coming in below, nor the browser moving
// up because the pages were lower for a moment.
let top0 = 0, tall0 = 0, end0 = true;
// What is in view stays where it is, whatever changes above it.
const inView = any => { if (follow && end0 && !any || narrow.matches) return []; const y = scroller.getBoundingClientRect().top; return [...$('grid').children].map(b => [b, b.getBoundingClientRect()]).filter(([, r]) => r.bottom > y && r.top < innerHeight).map(([b, r]) => [b, r.top, r.top >= y]); };
// The first that is seen from its top on stays where it is; what is cut off above it may grow.
const fixed = seen => { const l = seen.filter(([b]) => b.isConnected); return l.find(([, , whole]) => whole) || l[0]; };
const hold = seen => { const b = fixed(seen); if (b) scroller.scrollTop += b[0].getBoundingClientRect().top - b[1]; };
// Nothing moves under somebody who is selecting.
const held = () => picking || sel.size > 0 || !!band;
// Near the end is not at the end: there only more pages move it, or else what one is about to click
// would run away.
const noteScroll = () => { [top0, tall0] = [scroller.scrollTop, scroller.scrollHeight]; end0 = tall0 - scroller.clientHeight - top0 < 2; };
function stick(now) { if ((now || follow && (end0 || scroller.scrollHeight > tall0)) && !narrow.matches && !held()) scroller.scrollTop = scroller.scrollHeight; noteScroll(); }
scroller.onscroll = () => { const y = scroller.scrollTop, tall = scroller.scrollHeight, moved = y !== top0 && tall === tall0; if (!resizing() && overfull()) { if (low()) follow ||= y > top0; else if (y < top0 - 1 && tall === tall0) follow = false; } noteScroll(); if (moved) noteSpot(); if (follow && missed.size && !held()) missed.clear(); if (!$('pill').hidden) pill(); };
// When the window changes its size the same pages stay in view, also while that goes on. What the
// browser scrolls then is nothing that somebody did.
let spot0 = [], spotTop = 0, spotting = 0, sizedAt = -1e9;
// Where all pages fit there is no telling which one is looked at, so it stays as it was.
const overfull = () => scroller.scrollHeight > scroller.clientHeight + 1, resizing = () => performance.now() - sizedAt < 250, noteSpot = () => { if (!resizing() && overfull()) spotting ||= requestAnimationFrame(() => { spotting = 0; spot0 = inView(); spotTop = scroller.getBoundingClientRect().top; }); };
let size0 = '';
new ResizeObserver(() => { const size = [innerWidth, innerHeight].join(), other = size0 && size !== size0; size0 = size; if (other) sizedAt = performance.now(); fill(); stick(); const b = other && !follow && fixed(spot0); if (b && !band) scroller.scrollTop += b[0].getBoundingClientRect().top - scroller.getBoundingClientRect().top - (b[1] - spotTop); noteScroll(); if (!other) noteSpot(); }).observe(scroller);
new ResizeObserver(() => { stick(); noteSpot(); }).observe($('grid'));

// Pages, in pairs as they lie in the book
let picking = false; // whether a click selects, and does not open
let band = null; // the frame that is drawn around pages with the mouse
// What is selected is a photo, with all of its pages: only so can it be moved, removed or taken
// again. What concerns one page alone is done at that page.
const sel = new Set(); let anchor = '', focusKey = '', base = []; // base: what was selected when the range began
const cards = new Map(), nth = id => S?.book ? S.book.shots.findIndex(s => s.id === id) : -1;
function fill() { // whole rows, close to the size asked for
  const W = $('grid').clientWidth + 24, n = Math.max(1, Math.round(W / (2 * (kept.size || 130) + 24)));
  const s = Math.min(1.25 * (kept.size || 130), (W / n - 24) / 2 - .1);
  if (s !== wide) { wide = s; document.documentElement.style.setProperty('--s', s + 'px'); if (S) grid(); }
}
// Unpacked pictures are large: hundreds of them come at half the size where that is sharp enough.
let wide = 0;
const small = x => x.p.w / 8 > .9 * wide * devicePixelRatio;
function grid() {
  const g = $('grid'), shots = S.book?.shots || [], back = !!S.book?.options.swapLR;
  g.style.flexDirection = back ? 'row-reverse' : '';
  const by = new Map(shots.map(s => [s.id, []]));
  for (const x of list) by.get(x.s.id).push(x);
  shots.forEach((s, n) => {
    let box = cards.get(s.id);
    if (!box) { box = el('div', 'shot'); box.dataset.id = s.id; box.draggable = true; box.setAttribute('role', 'option'); box.append(el('div', 'both'), el('span', 'tick')); box.lastChild.append(icon('check')); cards.set(s.id, box); }
    const mine = by.get(s.id);
    const both = box.firstChild; both.classList.toggle('rtl', rtl(s));
    while (both.children.length > mine.length) both.lastChild.remove();
    const said = mine.map((x, i) => tile(both.children[i] || both.appendChild(blank()), x)), on = sel.has(s.id);
    box.setAttribute('aria-selected', on); box.tabIndex = s.id === focusKey ? 0 : -1; if (box.dataset.said !== said.join()) { box.dataset.said = said.join(); box.setAttribute('aria-label', said.join('; ')); }
    if (g.children[n] !== box) g.insertBefore(box, g.children[n] || null);
  });
  for (const [id, box] of cards) if (!by.has(id)) { box.remove(); cards.delete(id); }
}
function blank() {
  const e = el('div', 'pg'), im = el('div', 'im'), out = el('button', 'icon leave'); out.tabIndex = -1; out.append(icon('out'));
  im.append(el('span', 'txt'), out); e.append(im, el('span', 'cap')); return e;
}
function tile(e, x) {
  const [im, cap] = e.children, st = x.s.status, src = x.p ? url(x, small(x) ? 'tile' : 'thumb') : '', bad = flawed(x);
  e.dataset.key = x.key;
  if (e.dataset.src !== src) {
    e.dataset.src = src; im.querySelector('img')?.remove();
    if (src) { const p = el('img'); p.draggable = false; p.loading = 'lazy'; p.alt = ''; p.onerror = () => p.remove(); p.src = src; im.prepend(p); }
  }
  im.style.aspectRatio = x.p ? `${x.p.w} / ${x.p.h}` : '1.4';
  im.querySelector('.txt').textContent = src ? '' : t(st === 'error' ? 'Failed' : 'In progress…');
  const notes = [x.p?.hidden && t('Left out'), st === 'queued' && src && t('In progress…'), ...bad ? st === 'error' || x.s.error ? [t('Click to see why')] : wrongs(x).map(large) : []].filter(Boolean);
  const words = [x.no, ...notes].filter(Boolean).map(String);
  const own = special(x);
  if (cap.dataset.now !== words + own) {
    cap.dataset.now = words + own;
    // What follows the number goes below it where both do not fit, and then without the dot.
    cap.replaceChildren(...[bad && icon('warn'), x.p?.hidden && icon('out'), own && icon('own')].filter(Boolean), ...words.map(w => el('span', '', w)));
  }
  const out = im.querySelector('.leave'); out.hidden = !x.p; out.title = t(x.p?.hidden ? 'Include in export' : 'Leave out of export');
  e.className = 'pg' + (bad ? ' bad' : '') + (x.p?.hidden ? ' out' : '') + (st === 'queued' ? ' busy' : '') + (x.p ? '' : ' wide');
  const before = x.no ? 0 : list.slice(0, at(x.key)).findLast(y => y.no)?.no; // it has no number of its own
  return [x.no && t('Page {n}', { n: x.no }), !src && t(st === 'error' ? 'Failed' : 'In progress…'), ...notes, before && t('after {what}', { what: t('page {n}', { n: before }) }), own && t('own settings')].filter(Boolean).join(', ');
}
const at = key => list.findIndex(x => x.key === key);
// Panels over the page. In some of them one sees what an undo does.
const shut = () => !!document.querySelector('dialog[open]:not(#viewer)'), blind = () => !!document.querySelector('dialog[open]:not(#viewer,#books,#gone)') && !atHand(); // what a message offers there can be had
const picks = () => list.filter(x => sel.has(x.s.id));
// Whether a page looks otherwise than the book says
const special = x => { const o = x.s.override, b = S.book.options; return !!o && (['color', 'turn'].some(k => own(o, x.p?.side)[k]) || Object.keys(b).some(k => k !== 'each' && o[k] !== b[k])); };
function choose(id, how) {
  if (how === 'range' && nth(anchor) >= 0) { const [a, b] = [nth(anchor), nth(id)].sort((p, q) => p - q); sel.clear(); base.forEach(k => sel.add(k)); S.book.shots.slice(a, b + 1).forEach(s => sel.add(s.id)); }
  else { sel.has(id) ? sel.delete(id) : sel.add(id); anchor = id; base = [...sel]; }
  picking ||= !sel.size; // whoever takes back the last one goes on selecting
  focusKey = id; grid(); picked();
  // The bar that has come may cover it. A second click still finds it where the first did.
  if (sel.has(id)) setTimeout(() => { const c = cards.get(id), r = c?.getBoundingClientRect(), s = scroller.getBoundingClientRect(); if (sel.has(id) && focusKey === id && !narrow.matches && r.top > s.top && r.bottom > s.bottom) scroller.scrollBy({ top: Math.min(r.bottom - s.bottom + 8, r.top - s.top), behavior: calmly.matches ? 'auto' : 'smooth' }); }, 450);
}
function clear() { sel.clear(); anchor = ''; picking = false; follow &&= low(); grid(); picked(); }
function chooseAll() { for (const s of S.book.shots) sel.add(s.id); base = [...sel]; grid(); picked(); tell($('pickedN').textContent); }
const wantedPages = () => picks().filter(x => x.p && !x.p.hidden); // for the export
const shotsPicked = () => S.book.shots.map(s => s.id).filter(id => sel.has(id));
function picked() {
  const p = picks(), n = p.length;
  if (!list.length) picking = false;
  const open = picking || n > 0;
  const inside = open && !narrow.matches, turned = open !== document.body.classList.contains('picking') || inside !== ($('last').parentNode === scroller), seen = turned ? inView(true) : [];
  document.body.classList.toggle('picking', open); $('picked').hidden = !open; $('pick').setAttribute('aria-pressed', open);
  if (turned) { // The picture of the last capture makes room by scrolling with the pages, which all stay where they are.
    if (inside) scroller.prepend($('last')); else $('tools').after($('last')); hold(seen);
  }
  pill(); if (!open) return;
  const out = p.filter(x => x.p?.hidden).length, can = p.filter(x => x.p).length;
  $('pickedN').textContent = !n ? t('Click the pages you want, or draw a frame around them') : (sel.size === 1 && !out && nos(p[0].s.id) ? t('Selected: {what}', { what: called(p[0].s.id) }) : t('{n} selected', { n })) + (out && out < can ? t(', {n} of them left out of the export', { n: out }) : '');
  $('pAll').disabled = n === list.length; $('pMove').disabled = $('pDel').disabled = !n;
  $('pFine').hidden = !p.some(x => x.p && flawed(x)); $('pHide').hidden = can > 0 && out === can; $('pShow').hidden = !out; $('pHide').disabled = $('pLook').disabled = !can;
  const looks = new Set(p.filter(x => x.p).map(colorOf)); press($('lColor'), looks.size === 1 ? [...looks][0] : ''); $('lOwn').disabled = !p.some(x => x.s.override);
  $('pExport').disabled = !wantedPages().length || p.some(x => x.s.status === 'queued');
  $('pNote').textContent = tight.matches ? '' : t('Shift-click to select a range.');
  barred();
}
$('grid').onclick = e => {
  const p = e.target.closest('.shot'); if (!p) return;
  const x = e.target.closest('.leave') && list[at(e.target.closest('.pg').dataset.key)]; if (x?.p) return doing(() => askHide([x], !x.p.hidden))();
  const id = p.dataset.id; focusKey = id;
  if (mac && e.ctrlKey) return; // that is the other button
  if (e.shiftKey) choose(id, 'range'); else if (e.metaKey || e.ctrlKey || held() || e.target.closest('.tick')) choose(id); else open(id);
};
// While one selects, a double click opens: what its first half selected, the second one has taken back.
$('grid').ondblclick = e => { const p = e.target.closest('.shot'); if (p && !$('viewer').open && !e.target.closest('.tick,.leave') && !e.shiftKey && !e.metaKey && !e.ctrlKey) open(p.dataset.id); };
// From an empty place a frame is drawn around pages, as in every other program, and a click there
// ends the selection. Shift adds to what is selected, and the command key turns it over.
scroller.onpointerdown = e => {
  if (e.button || mac && e.ctrlKey || e.pointerType === 'touch' || band || e.target.closest('.shot,button,#last') || e.clientX > scroller.getBoundingClientRect().left + scroller.clientWidth) return;
  const g = $('grid').getBoundingClientRect(); band = { id: e.pointerId, x: e.clientX - g.left, y: e.clientY - g.top, to: [e.clientX, e.clientY], had: [...sel], was: picking, adds: e.shiftKey, turns: e.metaKey || e.ctrlKey, box: null, hits: '' };
  scroller.setPointerCapture(e.pointerId); if (document.activeElement.matches('input')) document.activeElement.blur(); // what is written there is done, as with a click anywhere else
};
scroller.onmousedown = e => { if (band) e.preventDefault(); }; // no text is marked
scroller.onpointermove = e => { if (band?.id === e.pointerId) { band.to = [e.clientX, e.clientY]; stretch(); } };
scroller.onpointerup = e => { if (band?.id === e.pointerId) letGo(); };
scroller.onpointercancel = () => band && letGo(true);
function stretch() {
  const b = band, g = $('grid').getBoundingClientRect(), [x, y] = [b.to[0] - g.left, b.to[1] - g.top];
  if (!b.box) { if (Math.hypot(x - b.x, y - b.y) < 5) return; b.box = $('grid').parentNode.appendChild(el('div')); b.box.id = 'band'; pull(); }
  const [l, r] = [Math.min(b.x, x), Math.max(b.x, x)], [u, d] = [Math.min(b.y, y), Math.max(b.y, y)], home = b.box.offsetParent.getBoundingClientRect(), into = b.box.offsetParent;
  Object.assign(b.box.style, { left: l + g.left - home.left + into.scrollLeft + 'px', top: u + g.top - home.top + into.scrollTop + 'px', width: r - l + 'px', height: d - u + 'px' });
  const hits = [...$('grid').children].filter(p => { const q = p.getBoundingClientRect(); return q.left - g.left < r && q.right - g.left > l && q.top - g.top < d && q.bottom - g.top > u; }).map(p => p.dataset.id);
  if (hits.join() === b.hits) return; b.hits = hits.join();
  const now = new Set(b.adds || b.turns ? b.had : []); for (const k of hits) b.turns && b.had.includes(k) ? now.delete(k) : now.add(k);
  sel.clear(); for (const s of S.book.shots) if (now.has(s.id)) sel.add(s.id);
  if (hits.length) { focusKey = hits.at(-1); anchor = hits[0]; } base = [...sel]; grid(); picked();
}
// Near the edge the pages move along.
function pull() {
  if (!band?.box) return;
  const r = narrow.matches ? { top: 0, bottom: innerHeight } : scroller.getBoundingClientRect(), y = band.to[1], d = y < r.top + 30 ? y - r.top - 30 : y > r.bottom - 30 ? y - r.bottom + 30 : 0;
  if (d) { (narrow.matches ? document.scrollingElement : scroller).scrollTop += Math.max(-24, Math.min(24, d / 3)); stretch(); }
  requestAnimationFrame(pull);
}
function letGo(undo) {
  const b = band; band = null; b.box?.remove();
  if (undo) { sel.clear(); for (const k of b.had) if (nth(k) >= 0) sel.add(k); base = [...sel]; picking = b.was; grid(); picked(); }
  else if (b.box) tell($('pickedN').textContent, 'picked');
  else if (sel.size || picking) { // a click that just missed a photo is meant for it
    const [x, y] = b.to, near = [...$('grid').children].find(p => { const q = p.getBoundingClientRect(); return x > q.left - 8 && x < q.right + 8 && y > q.top - 8 && y < q.bottom + 8; });
    if (near) choose(near.dataset.id, b.adds && 'range'); else if (!b.adds && !b.turns) unpick();
  }
}
// One click beside a page must not cost a long selection.
function unpick() {
  const had = [...sel], was = picking; clear(); if (had.length < 2) return;
  toast(t('Nothing is selected any more.'), () => { for (const k of had) if (nth(k) >= 0) sel.add(k); base = [...sel]; picking = was; grid(); picked(); }, t('Select again'));
}
$('grid').onkeydown = e => {
  const k = focusKey, i = nth(k), all = S.book?.shots, here = document.activeElement?.closest?.('.shot'); if (!here || i < 0) return;
  const go = d => { const to = all[Math.max(0, Math.min(all.length - 1, i + d))].id; if (e.shiftKey) { if (!anchor) { anchor = k; base = [...sel]; } choose(to, 'range'); } focusKey = to; grid(); focusTile(); };
  const row = d => { // the nearest photo in the row above or below
    const r = here.getBoundingClientRect(), all = [...$('grid').children].map(p => [p, p.getBoundingClientRect()]).filter(([, q]) => d > 0 ? q.top > r.top + 9 : q.top < r.top - 9);
    if (!all.length) return 0;
    const y = d > 0 ? Math.min(...all.map(a => a[1].top)) : Math.max(...all.map(a => a[1].top));
    const best = all.filter(a => Math.abs(a[1].top - y) < 9).sort((a, b) => Math.abs(a[1].left - r.left) - Math.abs(b[1].left - r.left))[0];
    return nth(best[0].dataset.id) - i;
  };
  const back = S.book.options.swapLR ? -1 : 1;
  const f = { ArrowLeft: () => go(-back), ArrowRight: () => go(back), ArrowUp: () => go(row(-1)), ArrowDown: () => go(row(1)), Home: () => go(-all.length), End: () => go(all.length), Enter: () => open(k), PageUp: () => go(-screenful()), PageDown: () => go(screenful()), ' ': () => { choose(k); focusTile(); tell($('pickedN').textContent, 'picked'); } }[e.key];
  if (!f || (e.key === ' ' && !keyed)) return;
  e.preventDefault(); e.stopPropagation(); f();
};
const screenful = () => { const b = scroller.getBoundingClientRect(); return Math.max(1, [...$('grid').children].filter(p => { const r = p.getBoundingClientRect(); return r.bottom > b.top && r.top < b.bottom - r.height / 2; }).length); };
// Typing a number goes to that page.
let digits = '', dialled;
function dial(d) {
  clearTimeout(dialled); dialled = setTimeout(() => { digits = ''; }, 1500);
  digits += d; const x = list.find(x => x.no === +digits); if (!x) return;
  if ($('viewer').open) { cur = x.s.id; view(); } else { focusKey = x.s.id; grid(); focusTile(); }
}
// Whatever else is done in between ends the number.
addEventListener('keydown', e => { if (!/^\d$/.test(e.key)) digits = ''; }, true); addEventListener('pointerdown', () => { digits = ''; }, true);
function focusTile() { byKeys(true); const p = cards.get(focusKey); p?.focus({ focusVisible: true, preventScroll: true }); p?.scrollIntoView({ block: 'nearest' }); }
$('size').value = kept.size || 130;
let sized;
const resize = v => { const seen = inView(); $('size').value = kept.size = Math.max(60, Math.min(400, v)); fill(); hold(seen); clearTimeout(sized); sized = setTimeout(() => keep('size', String(Math.round(kept.size))), 400); };
$('size').oninput = e => resize(+e.target.value);
pinch(scroller, k => resize((kept.size || 130) * k));
// The wheel moves the pages also over what stands above and below them.
$('pages').addEventListener('wheel', e => { if (!narrow.matches && !e.ctrlKey && !e.metaKey && !scroller.contains(e.target)) scroller.scrollTop += e.deltaY * (e.deltaMode ? 30 : 1); }, { passive: true });

// The window can be divided otherwise, by dragging the edges between its parts or with the arrow keys.
// A double click brings back what was there at first.
function divide(e, name, unit, over, at, [least, most]) {
  const root = document.documentElement.style, put = v => { const seen = inView(); if (v === '') root.removeProperty('--' + name); else root.setProperty('--' + name, v + unit); kept[name] = String(v); e.setAttribute('aria-valuenow', v === '' ? Math.round(at()) : v); document.body.classList.toggle('flat', !!kept.tall && +kept.tall < 9); fill(); hold(seen); stick(); };
  const to = v => put(Math.round(Math.max(least, Math.min(most, v)))), store = () => keep(name, kept[name]); let off = null;
  e.setAttribute('aria-valuemin', least); e.setAttribute('aria-valuemax', most); if (kept[name]) to(+kept[name]);
  e.onpointerdown = p => { if (p.button) return; p.preventDefault(); const r = e.getBoundingClientRect(); off = [p.clientX - r.left - r.width / 2, p.clientY - r.top - r.height / 2]; e.setPointerCapture(p.pointerId); };
  e.onpointermove = p => { if (off) to(over(p.clientX - off[0], p.clientY - off[1])); };
  e.onpointerup = e.onpointercancel = () => { if (off) store(); off = null; };
  e.ondblclick = () => { put(''); store(); };
  e.onkeydown = k => { const d = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }[k.key]; if (!d) return; k.preventDefault(); k.stopPropagation(); to(at() + 3 * d); store(); };
}

// What can be done to several pages at once; each has its way back. The app says what it really
// did, or what held before, and that is what an undo sends.
const mark = (book, what) => api(`books/${book}/mark`, what);
const named = x => `${x.s.id}/${lies(x)}`; // a page by its place in the photo, which stays the same
const askHide = (xs, hidden) => {
  const b = bookId, ys = xs.filter(x => x.p.hidden !== hidden), pages = ys.map(named), out = these(ys); let was; // left out, they have no number
  return () => change(() => hidden ? t('Left out of the export: {what}.', { what: out }) : t('Back in the export: {what}.', { what: these(list.filter(x => x.p && pages.includes(named(x)))) }), async () => { ({ was } = await mark(b, { pages, hidden })); }, () => mark(b, { was }), false, b, undefined, ys.map(x => x.s.id));
};
const askRemove = ids => {
  const b = bookId, gone1 = list.filter(x => ids.includes(x.s.id) && x.p), what = ids.length === 1 ? called(ids[0]) : these(gone1); let went;
  const back = async () => { await restore(b, went); if ($('viewer').open && b === bookId) { cur = went[0]; await refresh(); } };
  return () => change(t('Removed: {what}.', { what }), async () => { ({ shots: went } = await remove(b, ids)); }, back, false, b, undefined, ids);
};
// Where to is worked out from the order there is then: `place` finds it among the others.
const askOrder = (ids, place) => {
  const b = bookId, put = shots => api(`books/${b}/order`, { shots });
  return async () => {
    if (b !== bookId) return;
    const old = S.book.shots.map(s => s.id), moved = old.filter(i => ids.some(k => still(k)?.id === i)), rest = old.filter(i => !moved.includes(i)), i = place(rest, old), next = [...rest.slice(0, i), ...moved, ...rest.slice(i)];
    if (!moved.length || i < 0 || i > rest.length) return;
    const now = m => () => t(m, { what: moved.length > 1 ? these(list.filter(x => moved.includes(x.s.id))) : called(moved[0]) });
    if (next.join() === old.join()) return toast(now('Already there: {what}.')());
    await change(now('Moved. Now {what}.'), is => put(is || next), was => put(was), false, b, now('Moved back. Now {what}.'), moved);
    if (!$('viewer').open) { arrive(moved[0]); moved.filter(visible).forEach(id => point(cards.get(id))); }
  };
};
// Goes to a photo that has come to another place, or back, with the keys if these are in use.
const arrive = id => { if (nth(id) < 0) return; focusKey = id; grid(); if (keyed) focusTile(); else if (!narrow.matches) cards.get(id).scrollIntoView({ block: 'nearest' }); follow &&= low(); };
const nextTo = (to, side) => rest => { const i = rest.indexOf(still(to)?.id); return i < 0 ? i : i + (side > 0); };
// What the settings are stands beside their name where there is room for all of it.
const roomy = () => { const b = $('optsBtn'), n = $('optsNow'); b.classList.remove('few'); if (n.scrollWidth > n.clientWidth + 1) b.classList.add('few'); };
new ResizeObserver(roomy).observe($('tools')); new MutationObserver(roomy).observe($('optsSum'), { childList: true });
const calmly = matchMedia('(prefers-reduced-motion:reduce)'), tight = matchMedia('(max-height:700px),(max-width:1100px)'); tight.onchange = picked;
const barred = () => document.documentElement.style.setProperty('--bar', $('picked').offsetHeight + 'px'); // messages stay above it
new ResizeObserver(barred).observe($('picked'));
$('pNone').onclick = clear; $('pAll').onclick = chooseAll;
$('pick').onclick = () => { if (picking || sel.size) return clear(); picking = true; picked(); };
$('pExport').onclick = () => exportPanel(true);
for (const [id, hidden] of [['pHide', true], ['pShow', false]]) $(id).onclick = doing(() => { const xs = picks().filter(x => x.p && x.p.hidden !== hidden); clear(); return xs.length && askHide(xs, hidden); });
const askFine = xs => { const b = bookId, fine = xs.flatMap(shown); let was; const m = t('No longer marked: {what}.', { what: these(xs) }); return () => change(m, async () => { ({ was } = await mark(b, { fine })); }, () => mark(b, { was }), false, b, undefined, xs.map(x => x.s.id)); };
$('pFine').onclick = doing(() => { const xs = picks().filter(x => x.p && flawed(x)); clear(); return xs.length && askFine(xs); });
$('pDel').onclick = doing(() => { const ids = shotsPicked(); clear(); return ids.length && askRemove(ids); });
let movers = []; // the photos that the panel is about
const going = () => S.book.shots.map(s => s.id).filter(id => movers.some(m => still(m)?.id === id)), unselect = ids => { if (ids.some(id => sel.has(id))) clear(); };
$('pMove').onclick = () => moverFor(shotsPicked());
// They may have other numbers by now, or have been taken again.
const moverName = () => { const ids = going(); if (!ids.length) return; $('moveAfter').max = total; $('moverName').textContent = t('Move {what}', { what: ids.length === 1 ? called(ids[0]) : these(list.filter(x => ids.includes(x.s.id))) }); };
const moverFor = ids => {
  movers = ids;
  $('moveList').replaceChildren(...S.books.filter(b => b.id !== bookId).map(b => bookRow(b, () => transfer(b.id, b.title))));
  moverName(); $('moveTitle').value = $('moveAfter').value = ''; moveNote(); modal($('mover')); $('moveAfter').focus();
};
// What is said below the field. A photo with two pages stays whole: what follows its first page
// follows the second one, too.
const moveNote = wrong => {
  const v = $('moveAfter').value, x = +v > 0 && list.find(x => x.no === +v), last = x ? Math.max(...list.filter(y => y.s === x.s).map(y => y.no)) : 0, m = wrong || (last > +v ? t('Pages {n} are on one photo, so this goes after page {last}.', { n: nos(x.s.id), last }) : '');
  $('moveNote').textContent = m; $('moveNote').hidden = !m; $('moveNote').classList.toggle('flag', !!wrong); $('moveAfter').setAttribute('aria-invalid', !!wrong); $('moveGo').disabled = v === '';
};
$('moveAfter').oninput = () => moveNote();
$('moveHere').onsubmit = doing(e => { // the photo of the page named, and all others behind it
  e.preventDefault(); if ($('moveAfter').value === '') return;
  const n = +$('moveAfter').value, ids = going(), to = n > 0 ? list.find(x => x.no === n)?.s.id : undefined;
  const wrong = n && !to ? t('There is no page {n}.', { n }) : ids.includes(to) ? t('Page {n} is one of those to be moved.', { n }) : '';
  if (wrong) { moveNote(wrong); tell(wrong); $('moveAfter').select(); return; }
  $('mover').close(); unselect(ids); return askOrder(ids, to ? nextTo(to, 1) : () => 0);
});
$('moveFirst').onclick = doing(() => { $('mover').close(); const ids = going(); unselect(ids); return askOrder(ids, () => 0); });
$('moveNew').onsubmit = doing(e => { e.preventDefault(); return transfer('', $('moveTitle').value.trim()); });
let moving = false; // a second Enter would move them again
const transfer = (to, title) => {
  const from = bookId, ids = moving ? [] : going(); let into = to, went = ids, here = [], there = []; // the order of each book before they left it
  const go = async () => { const r = await api(`books/${from}/transfer`, { shots: went, to: into, title, order: there }); [into, went, here] = [r.id, r.shots, r.order]; return r.pages; };
  if (!ids.length) return;
  moving = true;
  return async () => {
    let n; try { n = await go(); } finally { moving = false; }
    $('mover').close(); unselect(ids); await refresh();
    const book = S.books.find(b => b.id === into)?.title || title, m = t('Moved {what} to “{book}”.', { what: count(n), book });
    const u = undoable(m, async () => {
      quietly(...went); const all = went.length, r = await api(`books/${into}/transfer`, { shots: went, to: from, order: here }); [went, there] = [r.shots, r.order];
      u.undid = went.length < all && (() => t('Not all of them were in “{book}” any more. Moved back: {what}.', { book, what: count(list.filter(x => went.includes(x.s.id)).length) }));
      if (bookId === into) await openBook(from);
      if (!to) await toss(into).catch(() => {}); // unless there is more in it by now
    }, async () => { if (!to) await api(`books/${into}/untrash`, {}).catch(() => {}); await go(); }, from);
    u.into = into; offer(m, u);
  };
};
// Takes a book away again that was made for something, if nothing is in it, also not among the
// removed pages. Photos whose capture was undone do not count: they come back with it.
const toss = id => api(`books/${id}/trash`, { empty: true });
// Fills a list anew. The focus stays at the same place in it.
const renew = (box, rows, what) => {
  const k = keyed ? [...box.children].findIndex(l => l.contains(document.activeElement)) : -1; box.replaceChildren(...rows);
  if (k >= 0) box.children[Math.min(k, box.children.length - 1)]?.querySelector(what)?.focus({ focusVisible: true });
};
// What was taken out of the book, the latest first
function goneList() {
  const out = [...S.book?.removed || []].reverse(); if (!out.length) return $('gone').close();
  // Where it was, by what is there now
  const place = r => { const next = beyond(r.shot.id, 'before'), last = beyond(r.shot.id, 'after'); return next && nos(next.id) ? t('before {what}', { what: called(next.id) }) : last && nos(last.id) ? t('after {what}', { what: called(last.id) }) : ''; };
  const now = out.map(r => r.shot.id + !!r.undone + place(r)).join(); if ($('goneList').dataset.now === now) return; $('goneList').dataset.now = now;
  $('goneAll').hidden = out.length < 2;
  renew($('goneList'), out.map((r, k) => {
    const s = r.shot, d = el('div'), i = el('img'), b = el('button', '', t('Put back')), when = t('Added {when}', { when: new Date(s.added).toLocaleString(lang, { dateStyle: 'medium', timeStyle: 'short' }) }); i.loading = 'lazy'; i.src = i.dataset.small = `/removed/${bookId}/${s.id}`; i.alt = '';
    const p = el('button', 'look'); p.append(i); p.setAttribute('aria-label', t('Larger') + t(': ') + [count(s.pages.length || 1), place(r)].filter(Boolean).join(t(', '))); p.setAttribute('aria-expanded', false);
    p.onclick = () => { const big = d.classList.toggle('big'); i.src = i.dataset.small + (big ? '/full' : ''); p.setAttribute('aria-expanded', big); d.scrollIntoView({ block: 'nearest' }); };
    b.setAttribute('aria-label', [`${t('Put back')} ${k + 1}/${out.length}`, count(s.pages.length || 1), place(r), when].filter(Boolean).join(t(', ')));
    b.onclick = doing(() => { const b = bookId, undone = r.undone; return () => still(s.id) ? null : change(() => t('Put back: {what}.', { what: called(s.id) }), () => { returned = s.id; return restore(b, [s.id]); }, () => remove(b, [s.id], undone), false, b); });
    d.append(p, el('span', 'small', [count(s.pages.length || 1), place(r)].filter(Boolean).join(' · ')), el('span', 'dim small', when), b); return d;
  }), 'button:not(.look)');
}
$('goneAll').onclick = doing(() => {
  const b = bookId, out = S.book.removed, some = undone => out.filter(r => !!r.undone === undone).map(r => r.shot.id), [kept, undid] = [some(false), some(true)];
  return () => change(t('Put back: {what}.', { what: count(out.reduce((n, r) => n + (r.shot.pages.length || 1), 0)) }), () => { returned = [...kept, ...undid][0]; return restore(b, [...kept, ...undid]); }, async () => { if (kept.length) await remove(b, kept); if (undid.length) await remove(b, undid, true); }, false, b);
});
let returned = ''; // the page put back last is where one goes on
$('gone').addEventListener('close', () => { const id = still(returned)?.id; returned = ''; if (id) requestAnimationFrame(() => arrive(id)); });
$('goneBtn').onclick = () => { returned = ''; $('opts').hidden = true; $('optsBtn').setAttribute('aria-expanded', false); $('goneList').dataset.now = ''; modal($('gone')); goneList(); };

// Dragging moves the photo, or everything selected; only files from outside are imported.
let carried = null, spot = null;
const nearest = e => e.target.closest?.('.shot') || e.target.closest?.('#scroll') && [...$('grid').querySelectorAll('.shot')].map(b => { const r = b.getBoundingClientRect(); return [4 * Math.max(r.top - e.clientY, e.clientY - r.bottom, 0) + Math.max(r.left - e.clientX, e.clientX - r.right, 0), b]; }).sort((a, b) => a[0] - b[0])[0]?.[1];
const drop = (box, side) => { for (const b of all('.shot.before,.shot.after')) b.classList.remove('before', 'after'); spot = box && !carried?.includes(box.dataset.id) ? [box.dataset.id, side] : null; if (spot) box.classList.add((side > 0) !== !!S.book.options.swapLR ? 'after' : 'before'); };
$('grid').ondragstart = e => { const p = e.target.closest?.('.shot'); if (!p) return; carried = sel.has(p.dataset.id) ? shotsPicked() : [p.dataset.id]; e.dataTransfer.setData('text/plain', ''); e.dataTransfer.effectAllowed = 'move'; };
// Nothing else in here can be dragged: a picture let go over the pages would come in as a file.
addEventListener('dragstart', e => { if (!carried) e.preventDefault(); });
$('grid').ondragend = () => { drop(null); carried = null; $('booksBtn').classList.remove('into'); };
addEventListener('dragover', e => {
  e.preventDefault();
  const files = !carried && e.dataTransfer.types.includes('Files');
  const away = !!carried && !!e.target.closest?.('#booksBtn'); $('booksBtn').classList.toggle('into', away);
  if (away) drop(null);
  else if (carried || files) {
    const b = carried || $('grid').contains(e.target) ? nearest(e) : null, r = b?.getBoundingClientRect(), end = $('grid').lastElementChild, below = b && e.clientY > end.getBoundingClientRect().bottom; // below them all is the end of the book
    if (below) drop(end, 1); else drop(b, r && (e.clientX > r.left + r.width / 2) !== !!S.book.options.swapLR ? 1 : -1);
  }
  if (files) document.body.classList.toggle('drop', !spot); // where the bar stands, or at the end
  // The browser scrolls near the edge of the pages. Beyond it, where a hand goes on to, nothing would move.
  const s = scroller.getBoundingClientRect(), way = (carried || files) && !narrow.matches && e.clientX > s.left ? (e.clientY > s.bottom ? 1 : e.clientY < s.top ? -1 : 0) : 0; if (way) scroller.scrollTop += way * 24;
});
addEventListener('dragleave', e => { if (!e.relatedTarget) { document.body.classList.remove('drop'); if (!carried) drop(null); } });
addEventListener('drop', doing(e => {
  e.preventDefault(); document.body.classList.remove('drop');
  const files = e.dataTransfer.files; if (!carried) { const to = spot && (S.book.shots[nth(spot[0]) + (spot[1] > 0)]?.id || ''); drop(null); if (files.length) act(() => importFiles(files, to ?? undefined))(); return; }
  if ($('booksBtn').classList.contains('into')) { $('booksBtn').classList.remove('into'); return void moverFor([...carried]); } // into which one?
  if (!spot) return;
  const ids = carried; if (sel.has(ids[0])) clear(); // as after moving them in any other way
  return askOrder(ids, nextTo(...spot));
}));

// Viewer: the pages of one photo side by side
let cur = '', curAt = 0, photo = false, Z = 1, scale = 1;
let part = { of: '', half: '' }; // whether a new look is for both pages or that in one half of the photo
const wrap = $('vWrap'), sheet = $('vMove');
const mine = () => list.filter(x => x.s.id === cur), unread = new Set(); // unread: photos that cannot even be shown
// Whoever looks at pages may move the book: automatic capture waits until the viewer is closed.
let looking = false, heard = '', opener = null, onward = false; // onward: from here the way led to the shutter
function open(key) {
  const first = !$('viewer').open; if (first) { opener = document.activeElement; onward = false; }
  cur = key.split('/')[0]; photo = rounds = false; Z = 1; heard = '';
  if (!$('viewer').open) { looking = true; $('vCaps').replaceChildren(); modal($('viewer')); if (wanted && S.scanner.status === 'on') act(() => target(true))(); }
  view(); wrap.focus({ focusVisible: keyed }); if (first) tell($('vHold').title);
}
function view() {
  let xs = mine();
  if (!xs.length) { // taken again, or removed: go on with what is there now
    const all = S.book?.shots || []; cur = (all.find(s => s.under?.includes(cur)) || all[Math.min(curAt, all.length - 1)])?.id; xs = mine();
    if (!xs.length) return $('viewer').close();
  }
  if (part.of !== cur || xs.length < 2) part = { of: cur, half: '' };
  const s = xs[0].s, ix = curAt = S.book.shots.indexOf(s), last = S.book.shots.length - 1, o = s.override || S.book.options, seen = rtl(s) ? [...xs].reverse() : xs, bare = !xs[0].p || s.made < 0, both = photo || bare;
  const n = nos(s.id), swap = S.book.options.swapLR;
  $('vPos').textContent = !n ? (s.status === 'done' ? t('Left out') : t('Photo {n} of {all}', { n: ix + 1, all: last + 1 })) : t(/–/.test(n) ? 'Pages {n} of {all}' : 'Page {n} of {all}', { n, all: total });
  if (heard !== cur) { heard = cur; tell([$('vPos').textContent, ...xs.filter(flawed).map(x => (x.no ? t('Page {n}', { n: x.no }) + t(': ') : '') + trouble(x))].join(t(', ')), 'place'); }
  const pause = wanted && S.scanner.status === 'on'; $('vHold').textContent = pause ? t('Automatic capture is paused') : ''; $('vHold').title = pause ? t('Automatic capture goes on when this is closed.') : '';
  // The arrows point the way the book runs, as the keys do.
  dull($('vPrev'), ix === (swap ? last : 0)); dull($('vNext'), ix === (swap ? 0 : last));
  for (const [b, m] of [[$('vPrev'), swap ? 'Next pages' : 'Previous pages'], [$('vNext'), swap ? 'Previous pages' : 'Next pages']]) b.title = t(m);
  const figs = [...both ? [{ src: `/raw/${S.book.id}/${s.id}`, raw: true }] : [], ...bare ? [] : seen.map(x => ({ src: url(x, 'full'), x }))];
  const key = figs.map(f => f.src).join(), torn = s.status === 'error' && /^jpeg/.test(s.error);
  const where = Z > 1 && sheet.dataset.key !== key && [(wrap.scrollLeft + wrap.clientWidth / 2) / wrap.scrollWidth, (wrap.scrollTop + wrap.clientHeight / 2) / wrap.scrollHeight];
  if (sheet.dataset.key !== key) {
    sheet.dataset.key = key;
    sheet.replaceChildren(...figs.map(f => {
      const g = el('figure', f.raw ? 'photo' : ''), i = el('img'); i.src = f.src; i.draggable = false; i.alt = f.raw ? t('Original photo') : t('Page {n}', { n: f.x.no || '–' });
      if (f.x) { g.of = f.x.key; g.map = url(f.x, 'map'); g.dataset.w = f.x.p.w; g.dataset.h = f.x.p.h; g.title = f.x.p.laser ? t('Flattened by laser measurement') : ''; } else {
        const why = () => { unread.add(s.id); g.dataset.w = 4; g.dataset.h = 3; g.replaceChildren(el('p', '', say(s.error) + '\n' + t('Remove it and import the photo again, or retake the page.'))); };
        i.onload = () => { g.dataset.w = i.naturalWidth; g.dataset.h = i.naturalHeight; size(); };
        i.onerror = () => { if (s.status === 'error') { why(); if (cur === s.id) view(); } };
        if (torn) { why(); return g; } // a browser may show nothing at all, and say nothing either
      }
      g.append(i); return g;
    }));
    for (const d of [1, -1]) for (const x of list.filter(x => x.s.id === S.book.shots[ix + d]?.id && x.p && x.s.made >= 0)) new Image().src = url(x, 'full');
  }
  figs.forEach((f, k) => sheet.children[k].classList.toggle('out', !!f.x?.p.hidden));
  if (both) for (const x of bare ? [] : seen) if (!maps.has(url(x, 'map'))) { const u = url(x, 'map'); maps.set(u, null); fetch(u).then(r => r.ok ? r.json() : null).then(m => { maps.set(u, m); if ($('viewer').open) size(); }).catch(() => maps.delete(u)); }
  sheet.classList.toggle('busy', s.status === 'queued'); $('vCaps').classList.toggle('two', !bare && xs.length > 1); $('vCaps').classList.toggle('photo', both); size();
  if (where) { wrap.scrollLeft = where[0] * wrap.scrollWidth - wrap.clientWidth / 2; wrap.scrollTop = where[1] * wrap.scrollHeight - wrap.clientHeight / 2; } // the same part of the next page
  $('vState').textContent = s.status === 'queued' ? t('In progress…') : '';
  // A photo that cannot even be shown: nothing about its look can be changed.
  const lost = unread.has(s.id); captions(bare ? [] : seen, s.status !== 'error' ? '' : lost ? s.name || '' : file(s) + say(s.error)); aside();
  for (const b of [...$('vColor').children, $('vRot'), $('vIn'), $('vOut'), $('vFit')]) b.disabled = lost;
  $('vCompare').setAttribute('aria-pressed', photo); $('vCompare').disabled = bare;
  const others = toCheck.filter(x => x.s.id !== cur).length; $('vFlag').hidden = !others; $('vFlagN').textContent = `(${others})`;
  $('vFor').hidden = bare || xs.length < 2;
  if (xs.length > 1) seen.forEach((x, k) => { const b = $('vScope').children[k + 1]; b.dataset.v = lies(x); b.textContent = x.no ? t('Page {n}', { n: x.no }) : t(k ? 'Right page' : 'Left page'); });
  press($('vScope'), part.half);
  if (!bare) seen.forEach((x, k) => sheet.children[k + both].classList.toggle('chosen', xs.length > 1 && part.half === lies(x)));
  $('vOwn').classList.toggle('off', !s.override); $('vOwn').disabled = !s.override; dull($('vUp'), ix === 0); dull($('vDown'), ix === last);
  for (const b of [$('vRe'), $('vIns')]) b.title = S.scanner.status === 'on' ? '' : t('The scanner is connected first.');
  $('vDel').textContent = t(xs.length > 1 ? 'Remove both pages' : 'Remove');
  const again = xs.some(x => flawed(x) && (!x.p || flawsOf(x).some(f => f !== 'tiny' && f !== 'error'))); $('vRe').classList.toggle('primary', again);
  $('vIns').classList.toggle('primary', !again && xs.some(x => flawed(x) && x.gap?.to > x.gap?.from));
  const looks = new Set(xs.filter(x => !part.half || lies(x) === part.half).map(colorOf)); press($('vColor'), looks.size === 1 ? [...looks][0] : '');
}
// What the page at one side has for itself
const own = (o, side) => o.each?.[side === 'L' ? 0 : side === 'R' ? 1 : 2] || {};
const colorOf = x => { const o = x.s.override || S.book.options; return own(o, x.p?.side).color || o.color; };
// What is said about each page, and its buttons. They stay the same elements while pages are worked
// on, or a click could land between two of them.
function captions(xs, wrong) {
  const row = $('vCaps'), n = wrong ? 1 : xs.length;
  while (row.children.length > n) row.lastChild.remove();
  while (row.children.length < n) {
    const d = el('div'), k = row.children.length, x = () => { const xs = mine(); return (rtl(xs[0].s) ? xs.reverse() : xs)[k]; };
    const both = el('span'), fine = el('button'), out = el('button'); fine.append(el('span', '', t('Page is fine')), el('kbd', '', 'F')); both.append(out, fine); d.append(el('strong'), both, el('span', 'flag')); // “Page is fine” comes and goes at the outer end, so that nothing takes its place
    Object.assign(d, { fine, out }); fine.className = 'fine'; fine.onclick = doing(() => isFine(x())); out.onclick = doing(() => askHide([x()], !x().p.hidden));
    row.append(d);
  }
  [...row.children].forEach((d, k) => {
    const [name, both, flag] = d.children, { fine, out } = d, x = xs[k], lead = !k && xs.length > 1 ? fine : out; if (both.firstChild !== lead) both.prepend(lead);
    name.textContent = !x ? '' : x.no ? t('Page {n}', { n: x.no }) : t('Left out');
    flag.textContent = wrong || trouble(x); flag.hidden = !wrong && !flawed(x); fine.hidden = !x || !flawed(x); both.hidden = !x;
    if (!x) return;
    out.textContent = t(x.p.hidden ? 'Include in export' : 'Leave out of export'); fine.lastChild.style.visibility = x.key === mine().find(flawed)?.key ? '' : 'hidden'; // it keeps its room
    for (const b of [fine, out]) b.setAttribute('aria-label', (b === fine ? b.firstChild : b).textContent + t(', ') + (x.no || xs.length < 2 ? name.textContent : t(k ? 'Right page' : 'Left page')));
  });
}
function isFine(x) {
  const b = bookId, id = x.s.id, fine = shown(x); let was;
  return async () => {
    await change(x.no ? t('Page {n} is no longer marked.', { n: x.no }) : t('No longer marked.'), async () => { ({ was } = await mark(b, { fine })); }, async () => { await mark(b, { was }); if (b === bookId) cur = id; }, false, b);
    if (cur === id && !mine().some(flawed)) nextFlag();
    if (!toCheck.length && b === bookId) offer(said(undone.at(-1)) + t(' ') + t('Nothing is left to check.'), undone.at(-1));
    if (keyed) ([...$('vCaps').querySelectorAll('.fine')].find(usable) || wrap).focus({ focusVisible: true });
  };
}
// Beside the photo, both are enlarged around the same place. Each page brings a grid of places with
// it that says where they are in the photo.
const maps = new Map(), eye = { k: 0, u: .5, v: .5 }; let fits = 1; // eye: the page and the place on it in the middle
const pair = () => { const [raw, ...pages] = sheet.children; return photo && raw?.classList.contains('photo') && +raw.dataset.w && pages.length && pages.every(g => maps.get(g.map)) ? { raw, pages } : null; };
function placed(m, u, v) {
  const n = 5, i = Math.max(0, Math.min(n - 2, Math.floor(u * (n - 1)))), j = Math.max(0, Math.min(n - 2, Math.floor(v * (n - 1)))), a = u * (n - 1) - i, b = v * (n - 1) - j;
  return [0, 1].map(d => { const g = (x, y) => m[2 * ((j + y) * n + i + x) + d]; return (g(0, 0) * (1 - a) + g(1, 0) * a) * (1 - b) + (g(0, 1) * (1 - a) + g(1, 1) * a) * b; });
}
function look(raw, pages) {
  eye.k = Math.min(eye.k, pages.length - 1);
  const W = (wrap.clientWidth - 4) / 2, H = wrap.clientHeight, g = pages[eye.k], m = maps.get(g.map), w = g.dataset.w * fits * Z, h = g.dataset.h * fits * Z, rw = +raw.dataset.w, rh = +raw.dataset.h;
  const [a, b, c] = [placed(m, 0, .5), placed(m, 1, .5), placed(m, eye.u, eye.v)], q = w / Math.hypot((b[0] - a[0]) * rw, (b[1] - a[1]) * rh);
  const put = (f, w, h, x, y) => Object.assign(f.firstChild.style, { width: w + 'px', height: h + 'px', left: W / 2 - x * w + 'px', top: H / 2 - y * h + 'px' });
  pages.forEach(p => p.hidden = p !== g); put(g, w, h, eye.u, eye.v); put(raw, rw * q, rh * q, c[0], c[1]);
  return { w, h };
}
const aim = (k, u, v, n) => { // over the edge of a page lies the other one
  if (u < 0 && k > 0) { k--; u++; } else if (u > 1 && k < n - 1) { k++; u--; }
  Object.assign(eye, { k, u: Math.max(0, Math.min(1, u)), v: Math.max(0, Math.min(1, v)) });
};
function under(x, y, { raw, pages }) { // the place on a page that shows at a point of the window
  const at = f => { const r = f.firstChild.getBoundingClientRect(); return [(x - r.left) / r.width, (y - r.top) / r.height]; };
  if (x > raw.getBoundingClientRect().right) { const n = pages.findIndex(g => !g.hidden && x <= g.getBoundingClientRect().right), k = n < 0 ? pages.length - 1 : n, [u, v] = at(pages[k]); return { k, u, v }; }
  const [fx, fy] = at(raw); let best = { d: 9 };
  pages.forEach((g, k) => { for (let i = 0; i < 1681; i++) { const u = i % 41 / 40, v = (i / 41 | 0) / 40, [a, b] = placed(maps.get(g.map), u, v), d = Math.hypot(a - fx, b - fy); if (d < best.d) best = { d, k, u, v }; } });
  return best;
}
let zoomed = 1; // what was said last
function size() { // fit everything into the window, then enlarge
  const two = pair(); wrap.classList.toggle('linked', !!two && Z > 1);
  if (!two || Z <= 1) for (const f of sheet.children) { f.hidden = false; f.firstChild.removeAttribute('style'); }
  const g = [...sheet.children], W = wrap.clientWidth - 24, H = wrap.clientHeight - 24, box = f => [+f.dataset.w || 4, +f.dataset.h || 3];
  const raw = g.filter(f => f.classList.contains('photo')), pages = g.filter(f => !raw.includes(f)), room = raw.length && pages.length ? (W - 14) / 2 : W;
  for (const part of [raw, pages]) {
    if (!part.length) continue;
    fits = Math.min((room - 3 * (part.length - 1)) / part.reduce((n, f) => n + box(f)[0], 0), H / Math.max(...part.map(f => box(f)[1])));
    const k = fits * Z, on = two && Z > 1;
    for (const f of part) { f.style.width = on ? '' : box(f)[0] * k + 'px'; f.style.height = on ? '' : box(f)[1] * k + 'px'; }
    scale = k * devicePixelRatio;
  }
  if (two && Z > 1) look(two.raw, two.pages);
  wrap.classList.toggle('zoomed', Z > 1); const now = Math.round(scale * 100) + '%'; if (Z !== zoomed) { zoomed = Z; tell(now, 'zoom'); } $('vFit').textContent = Z > 1 ? `${t('Fit')} · ${now}` : t('Fit'); $('vFit').setAttribute('aria-label', Z > 1 ? now + t(', ') + t('Fit to window') : t('Fit to window'));
}
function enlarge(z, x, y) { // around a point that stays where it is
  if ($('vIn').disabled) return;
  const two = pair(), r = wrap.getBoundingClientRect(), s = sheet.getBoundingClientRect();
  if (two) {
    const p = x === undefined ? { ...Z > 1 ? eye : { k: 0, u: .5, v: .5 } } : under(x, y, two); Z = Math.max(1, Math.min(8, z)); Object.assign(eye, p); size();
    if (Z > 1 && x !== undefined) { const { w, h } = look(two.raw, two.pages); aim(p.k, p.u - (x - r.left - r.width * (x < r.left + r.width / 2 ? .25 : .75)) / w, p.v - (y - r.top - r.height / 2) / h, two.pages.length); look(two.raw, two.pages); }
    return;
  }
  x ??= r.left + r.width / 2; y ??= r.top + r.height / 2;
  const fx = (x - s.left) / s.width, fy = (y - s.top) / s.height;
  Z = Math.max(1, Math.min(8, z)); size();
  const q = sheet.getBoundingClientRect(); wrap.scrollLeft += q.left + fx * q.width - x; wrap.scrollTop += q.top + fy * q.height - y;
}
new ResizeObserver(() => $('viewer').open && size()).observe(wrap);
const step = d => { const n = S.book.shots[S.book.shots.findIndex(s => s.id === cur) + d]; if (n) { cur = n.id; view(); } else tell(t('That was the last step.')); };
const goTo = i => { const s = S.book.shots.at(i); if (s && s.id !== cur) { cur = s.id; view(); } };
// The number of the page can be typed where it stands.
const typing = on => { $('vPos').hidden = on; $('vTo').hidden = !on; };
$('vPos').onclick = () => { if (!total) return; typing(true); $('vTo').value = mine().find(x => x.no)?.no || ''; $('vTo').focus({ focusVisible: true }); $('vTo').select(); };
$('vTo').onblur = () => typing(false);
$('vTo').onkeydown = e => {
  if (e.key !== 'Escape' && e.key !== 'Enter' || e.isComposing) return; e.preventDefault(); e.stopPropagation();
  const n = parseInt($('vTo').value, 10), x = e.key === 'Enter' && n > 0 && list.find(x => x.no === Math.min(n, total)); typing(false); (keyed ? $('vPos') : wrap).focus({ focusVisible: keyed }); if (x) { cur = x.s.id; view(); }
};
const flagged = () => { const i = at(cur + '/0'); return [...list.slice(i + 1), ...list.slice(0, i)].find(x => x.s.id !== cur && flawed(x))?.s.id; };
const nextFlag = () => { const id = flagged(); if (id) { round = cur = id; rounds = true; view(); } };
// Whoever stopped checking, to take a page again for one, goes on there and not from the start.
let round = '', rounds = false; // where, and whether that goes on now
const check = xs => { const i = Math.max(0, xs.findIndex(x => at(x.key) >= at((still(round)?.id || '') + '/0'))); if (xs[i]) { open(xs[i].key); round = xs[i].s.id; rounds = true; } };
const compare = () => { // enlarged, it goes on where one looks
  if ($('vCompare').disabled) return;
  const r = wrap.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2, pages = [...sheet.children].filter(g => !g.classList.contains('photo'));
  if (Z > 1 && !photo && pages.length) { const k = Math.max(0, pages.findLastIndex(g => g.getBoundingClientRect().left <= x)), q = pages[k].getBoundingClientRect(); aim(k, (x - q.left) / q.width, (y - q.top) / q.height, 1); }
  photo = !photo; view(); tell(t(photo ? 'The photo is shown beside the pages.' : 'The photo is hidden again.'), 'photo');
  if (Z > 1 && !photo && sheet.children[eye.k]) { const q = sheet.children[eye.k].getBoundingClientRect(); wrap.scrollLeft += q.left + eye.u * q.width - x; wrap.scrollTop += q.top + eye.v * q.height - y; }
};
// Ways to change it: of the page at one side, or of the whole photo
const paint = c => (o, one) => { if (one && c !== o.color) one.color = c; else if (one) delete one.color; else { o.color = c; for (const x of o.each) delete x.color; } };
// A photo that is upside down has its pages the other way round as well: what is the left one now
// was the right one, and takes its own look along.
const turnTo = (o, by) => { const r = S.book.options.rotate, over = by === 180; if ((o.rotate !== r) !== over) o.each.reverse(); o.rotate = over ? (r + 180) % 360 : r; o.turn = over ? 0 : by; };
const turnedBy = o => (o.turn + o.rotate - S.book.options.rotate + 360) % 360;
const quarter = (o, one) => {
  if (!one) return turnTo(o, (turnedBy(o) + 90) % 360);
  one.turn = ((one.turn || 0) + 90) % 360;
  const [a, b] = o.each.map(e => e.turn || 0); if (a !== b) return;
  o.each.forEach(e => delete e.turn); turnTo(o, (turnedBy(o) + a) % 360); // each was turned like the other
};
// The side at which this half of the photo is shown
const sideIn = (o, half) => (half === 'R') !== (o.rotate >= 180) ? 'R' : 'L';
// Changes how these pages look, starting from what they look like when it is their turn.
const restyle = (xs, name, what, quiet, make) => {
  const b = bookId, halves = new Map(); for (const x of xs) halves.set(x.s, [...halves.get(x.s) || [], lies(x)]);
  return () => {
    const looks = [];
    for (const [{ id, pages }, at] of halves) {
      const s = b === bookId && still(id); if (!s) continue;
      const o = structuredClone(s.override || S.book.options); o.each ??= [{}, {}];
      if (at.length === pages.length) make?.(o, null); else make?.(o, own(o, sideIn(o, at[0])));
      if (!o.each.some(e => Object.keys(e).length)) delete o.each;
      if (make ? JSON.stringify(o) !== JSON.stringify(s.override || S.book.options) : s.override) looks.push({ shot: s.id, ...(make && { options: o }) });
    }
    return looks.length && setLooks(b, t(what, { what: name }), { own: looks }, quiet, looks.map(l => l.shot));
  };
};
// What held before comes back as an answer, and is what the next undo or redo sends.
const setLooks = (book, m, looks, quiet, at) => { const set = async () => { ({ was: looks } = await api(`books/${book}/options`, looks)); }; return change(m, set, set, quiet, book, undefined, at); };
const restyleAll = (what, make) => { const xs = picks().filter(x => x.p); return restyle(xs, these(xs), what, true, make); };
const restyleOne = (what, quiet, make) => { const x = part.half && mine().find(x => lies(x) === part.half); return restyle(x ? [x] : mine(), x?.no ? t('page {n}', { n: x.no }) : called(cur), what, quiet, make); };
$('warn').onclick = () => check(toCheck);
// What stands over the live picture is a way to the page it is about, too.
const openFlaw = id => { const x = list.find(x => x.s.id === id && flawed(x)) || list.find(x => x.s.id === id); if (x) open(x.key); };
$('shot').onclick = e => { const k = [...$('shot').querySelectorAll('.woe')].indexOf(e.target.closest('.woe')), w = stillWarned(); if (k >= 0 && w.length) k && w.length > 2 ? check(toCheck) : openFlaw(w[Math.min(k, w.length - 1)].id); };
$('lastNote').onclick = () => openFlaw(newestShot()?.id);
$('vPrev').onclick = () => step(S.book.options.swapLR ? 1 : -1); $('vNext').onclick = () => step(S.book.options.swapLR ? -1 : 1); $('vClose').onclick = () => $('viewer').close(); $('vFlag').onclick = nextFlag; $('vCompare').onclick = compare;
$('vIn').onclick = () => enlarge(Z * 1.5); $('vOut').onclick = () => enlarge(Z / 1.5); $('vFit').onclick = () => enlarge(1);
const closed = $('viewer').onclose = () => {
  looking = false; if (wanted && S.scanner.status === 'on') act(() => target(true))();
  const x = mine()[0]; sheet.replaceChildren(); sheet.dataset.key = '';
  if (x) { focusKey = x.s.id; grid(); }
  // That the viewer is closed may be heard of later than what was done after it. Whoever has gone
  // on by then stays where they are.
  if (onward || ![opener, document.body].includes(document.activeElement)) return;
  if (x && keyed && opener === $('lastPages') && x.s === newestShot() && usable(opener)) opener.focus({ focusVisible: true });
  else if (x) {
    // One goes on where one looked last. Only a look at the last capture leaves the pages as they are.
    const p = cards.get(x.s.id); p?.focus({ focusVisible: keyed, preventScroll: true }); if (opener === $('lastPages') && x.s === newestShot()) return;
    p?.scrollIntoView({ block: 'nearest' }); if (p && !visible(x.s.id)) p.scrollIntoView({ block: 'center' }); follow &&= low(); point(p);
  }
};
// Shows for a moment which one it is.
const point = p => { p?.classList.remove('here'); void p?.offsetWidth; p?.classList.add('here'); };
$('grid').addEventListener('animationend', e => e.target.classList.remove('here'));
let pan = null;
const shove = (from, dx, dy) => { const two = pair(), { w, h } = look(two.raw, two.pages); aim(from.k, from.u - dx / w, from.v - dy / h, two.pages.length); look(two.raw, two.pages); };
const nudge = (x, y) => { const dx = x * wrap.clientWidth / 8, dy = y * wrap.clientHeight / 8; if (wrap.classList.contains('linked')) shove({ ...eye }, -dx, -dy); else { wrap.scrollLeft += dx; wrap.scrollTop += dy; } };
wrap.onpointerdown = e => { if (e.button || mac && e.ctrlKey) return; pan = { beside: e.target === wrap, x: e.clientX, y: e.clientY, l: wrap.scrollLeft, t: wrap.scrollTop, eye: { ...eye }, far: false }; wrap.setPointerCapture(e.pointerId); };
wrap.onpointermove = e => { if (!pan) return; const dx = e.clientX - pan.x, dy = e.clientY - pan.y; if (Math.hypot(dx, dy) > 4) pan.far = true; if (pan.far && Z > 1) { wrap.classList.add('drag'); if (wrap.classList.contains('linked')) return shove(pan.eye, dx, dy); wrap.scrollLeft = pan.l - dx; wrap.scrollTop = pan.t - dy; } };
// A click enlarges, and the second half of a double click does not take that back. Beside the pages it leads out.
let grew = -1e9;
wrap.onpointerup = e => { const p = pan; pan = null; wrap.classList.remove('drag'); if (!p || p.far || e.timeStamp - grew < 400) return; if (p.beside && Z === 1) return $('viewer').close(); grew = e.timeStamp; enlarge(Z > 1 ? 1 : 2.5, e.clientX, e.clientY); };
wrap.onpointercancel = () => { pan = null; wrap.classList.remove('drag'); };
// Two fingers, or the wheel with the command key, make something larger, around the point where they are.
// WebKit tells of fingers in its own way.
function pinch(e, by) {
  let k = 1;
  e.addEventListener('wheel', w => { if (!w.ctrlKey && !w.metaKey) return; w.preventDefault(); by(Math.exp(-Math.max(-40, Math.min(40, w.deltaY * (w.deltaMode ? 30 : 1))) / 100), w.clientX, w.clientY); }, { passive: false });
  e.addEventListener('gesturestart', g => { g.preventDefault(); k = 1; }); e.addEventListener('gesturechange', g => { g.preventDefault(); by(g.scale / k, g.clientX, g.clientY); k = g.scale; });
}
pinch(wrap, (k, x, y) => enlarge(Z * k, x, y));
// Enlarged, one reads page by page: after the left one comes the right one, unless that was in view
// as well, and then the next photo. The next page begins at its top, or at its end on the way back.
const shownPages = () => { const s = mine()[0]?.s; return s && rtl(s) ? mine().reverse() : mine(); };
function readOnward(d) {
  const mid = wrap.getBoundingClientRect().left + wrap.clientWidth / 2, boxes = () => [...sheet.children].filter(g => !g.classList.contains('photo')), linked = wrap.classList.contains('linked');
  const seen = shownPages(), g = boxes(), k = linked ? eye.k : Math.max(0, g.findLastIndex(g => g.getBoundingClientRect().left <= mid)), r = g[k]?.getBoundingClientRect(), u = linked ? eye.u : r ? Math.max(0, Math.min(1, (mid - r.left) / r.width)) : .5;
  let x = mine()[mine().findIndex(x => x.key === seen[k]?.key) + d];
  const to = seen.findIndex(y => y.key === x?.key), q = g[to]?.getBoundingClientRect(), half = wrap.clientWidth / 2;
  if (!q || !linked && Math.min(q.right, mid + half) - Math.max(q.left, mid - half) > .9 * q.width) { const was = cur; step(d); if (cur === was) return; x = mine().at(d > 0 ? 0 : -1); }
  Object.assign(eye, { k: Math.max(0, shownPages().findIndex(y => y.key === x.key)), u, v: d > 0 ? 0 : 1 }); size();
  const p = boxes()[eye.k]?.getBoundingClientRect(); if (p && !wrap.classList.contains('linked')) { wrap.scrollLeft += p.left + u * p.width - mid; wrap.scrollTop = d > 0 ? 0 : wrap.scrollHeight; }
}
// The wheel turns the pages where nothing is left to scroll: one notch, one photo. A touchpad sends many
// small steps and goes on after the fingers have left, slower and slower. All of that is one push,
// unless it goes on as fast as before, or gets faster again after it was slower.
const roll = { turned: false, t: -1e9, at: -1e9, gap: 0, close: 0, d: 0, sum: 0, v: 0, top: 0, low: 0, done: true }; let notch;
// Notes a step of the wheel at time `t`, and returns whether it begins another push.
function push(r, t, d) {
  const gap = Math.max(4, t - r.t), since = t - r.at, size = Math.abs(d), far = Math.exp(-gap / 80); r.v = r.v * far + size / gap * (1 - far); r.top = Math.max(r.top, r.v); if (r.v < .6 * r.top) r.low = Math.min(r.low, r.v);
  const anew = gap > 200 || d * r.d < 0; r.close = anew ? 0 : r.close + (gap < 30); // a mouse does not send several so close together
  const notches = gap > 70 && r.gap > 50 && r.close < 3 && size >= .9 * Math.abs(r.d) && since > 90, on = since > (r.close < 3 ? 320 : 500) && r.v > .8 * r.top, again = since > 150 && r.v > 1.6 * r.low + .1;
  const yes = anew || r.done && (notches || on || again); if (yes) Object.assign(r, { sum: 0, done: false }); Object.assign(r, { t, d, gap }); r.sum += d; return yes;
}
const pushed = r => Object.assign(r, { done: true, at: r.t, top: r.v, low: 1e9 });
const scrolls = (e, d) => { for (; e; e = e.parentElement) { if (/auto|scroll/.test(getComputedStyle(e).overflowY) && (d > 0 ? e.scrollTop + e.clientHeight < e.scrollHeight - 1 : e.scrollTop > 0)) return true; if (e === $('viewer')) return false; } };
$('viewer').addEventListener('wheel', e => {
  if (e.ctrlKey || e.metaKey || pan) return;
  const flat = Math.abs(e.deltaX) > Math.abs(e.deltaY), d = (flat ? e.deltaX * (S.book.options.swapLR ? -1 : 1) : e.deltaY) * (e.deltaMode ? 30 : 1); if (!d) return;
  const first = push(roll, e.timeStamp, d), big = Z > 1 && wrap.contains(e.target); clearTimeout(notch);
  if (first) roll.turned = false; else if (roll.turned) return e.preventDefault(); // the rest of it does not move the next page
  // Enlarged, it moves the page, and only another push at its end leads to the next one, which begins at its top.
  if (big && wrap.classList.contains('linked')) { e.preventDefault(); if (flat || (d > 0 ? eye.v < 1 : eye.v > 0)) { shove({ ...eye }, -e.deltaX, -e.deltaY); return pushed(roll); } }
  else if (flat ? big : scrolls(e.target, d)) return pushed(roll);
  e.preventDefault(); if (roll.done) return;
  const go = () => { pushed(roll); roll.turned = true; Z > 1 ? readOnward(Math.sign(d)) : step(Math.sign(d)); };
  if (Math.abs(roll.sum) >= 30) go(); else if (first && Math.abs(d) >= 3) notch = setTimeout(go, 60); // a slow notch of a mouse is a small step, but the only one
}, { passive: false });
$('vScope').onclick = e => { if (e.target.dataset.v !== undefined) { part.half = e.target.dataset.v; view(); } };
$('vRot').onclick = doing(() => restyleOne('Rotated: {what}.', false, quarter));
$('vColor').onclick = doing(e => { const c = e.target.dataset.v; return c && restyleOne('Colors changed: {what}.', true, paint(c)); });
$('lColor').onclick = doing(e => { const c = e.target.dataset.v; return c && restyleAll('Colors changed: {what}.', paint(c)); });
$('lRot').onclick = doing(() => restyleAll('Rotated: {what}.', quarter)); $('lOwn').onclick = doing(() => restyleAll('Settings of the book used: {what}.'));
$('vOwn').onclick = doing(() => restyleOne('Settings of the book used: {what}.', false));
const shift = d => doing(() => { const id = cur; return askOrder([id], (_, old) => old.indexOf(still(id)?.id) + d); });
$('vUp').onclick = shift(-1); $('vDown').onclick = shift(1);
$('vDel').onclick = doing(() => { const ids = S.book.shots.map(s => s.id), i = ids.indexOf(cur), run = askRemove([cur]); if (ids.length < 2) return run; const on = rounds && round === cur && flagged(), next = heard = cur = on || ids[i + 1] || ids[i - 1]; if (on) round = on; view(); // who goes from one to the next that is marked goes on so
  return async () => { await run(); if ($('viewer').open && heard === next) { heard = ''; view(); } }; }); // where one is then is said when the numbers are right
// That survives when the page is loaded again, for another language or by the browser.
let waited = sessionStorage.waits || ''; const resumed = waited, waits = w => { if (w !== waited) sessionStorage.waits = waited = w; };
let hadBefore = false, regain = ''; // automatic capture waits while a page is taken again, and until the book is back where it was
// Who wants a photo wants the scanner, too.
const online = async () => {
  if (S.scanner.status === 'on') return true;
  await connect(); await refresh();
  for (let i = 1; S.scanner.status === 'connecting' && i < 1200; i++) { await new Promise(f => setTimeout(f, 100)); if (i % 10 === 0) await refresh(); }
  return S.scanner.status === 'on';
};
// Where the next thing to do is to press Space, that has to take the photo.
const toShutter = meant => {
  if (meant) { onward = true; if (narrow.matches) $('view').scrollIntoView({ block: 'start' }); } // what the next photo is for is said there
  if (keyed && S.scanner.status === 'on' && !$('shoot').disabled) { onward = true; $('shoot').focus({ focusVisible: true }); }
};
const retake = act(async id => { const b = bookId; if (!await online()) return; await landed(); if (b !== bookId) return; hadBefore ||= wanted; regain = added = slot = before = ''; await target(false, id); toShutter(true); });
$('vRe').onclick = () => { const id = cur; $('viewer').close(); retake(id); };
// A place that was forgotten: the next photo goes in before this one, and only that one. Whoever
// turned on would otherwise have the rest of the book in the middle.
let wasLast = true; // whether the end of the book was in view before that
let before = '', slot = '', added = ''; // what the scanner is told, what is waited for, and what came
const insert = act(async id => { const b = bookId; if (!await online()) return; await landed(); if (b !== bookId) return; hadBefore ||= wanted; if (!slot && !added) wasLast = follow; regain = added = ''; before = slot = id; follow = false; await target(false); toShutter(true); });
$('vIns').onclick = () => { const id = cur; $('viewer').close(); insert(id); };
$('another').onclick = () => { const s = S.book.shots, id = s[s.findIndex(x => x.id === added) + 1]?.id; hadBefore ||= !!regain; if (id) insert(id); };
const over = act(async () => { // cancelled, or done
  if (S.scanner.taking) { await landed(); await refresh(); } // that photo was still for it
  if (S.scanner.retake || slot) tell(t('Cancelled.'));
  const on = hadBefore || !!regain, end = !S.scanner.retake && !!(slot || added); hadBefore = false; regain = added = slot = before = '';
  await target(on); if (end && wasLast && !narrow.matches) toEnd();
});
// While a photo is on its way, it is the one that is meant.
$('lastRe').onclick = act(async () => { if (S.scanner.taking) { await landed(); await refresh(); } if (newestShot()) await retake(newestShot().id); });
// Whoever opens another book, or connects again, is done with a retake.
const settle = () => { wanted ||= hadBefore; hadBefore = false; regain = added = slot = before = ''; };

// Scanner
let waiting = '', lulled;
let left = true, asked = false, begun = false, greeted = false, frames = false, seq = 0; // left: disconnected on purpose
const stageOn = () => S.scanner.status !== 'off' || !left && !!S.scanner.error;
function scanPane(on, was) {
  const c = S.scanner, b = S.book, show = stageOn(), armed = c.retake;
  if (c.status !== 'off') left = false;
  document.body.classList.toggle('scan', show); $('scan').hidden = !show;
  if (!show) { frames = false; return; }
  if (on && !was) { asked = !!b?.shots.length; begun = greeted = false; }
  if (on && !live) stream();
  if (!on) { frames = false; $('preview').hidden = true; $('shot').hidden = true; }
  $('viewMsg').hidden = frames;
  $('viewText').textContent = on ? t('Waiting for a picture…') : c.status === 'connecting' ? t('Connecting…') : say(c.error);
  $('viewMore').textContent = c.status === 'connecting' && mac ? t('macOS asks for your password, because only an administrator may read the scanner directly.') : '';
  $('viewGo').hidden = c.status !== 'off'; $('viewGo').textContent = t('Connect again');
  // The bar below the picture: what the next photo is for, or what went wrong.
  const wrong = on && !armed && c.error, ahead = b && c.before && c.book === b.id && b.shots.find(s => s.id === c.before || s.under?.includes(c.before));
  const has = id => b?.shots.some(s => s.id === id);
  if (c.auto) regain = '';
  if (c.auto || !has(added) || armed || ahead) added = '';
  if (!asking) before = ahead ? c.before : '';
  const bar = wrong || armed || ahead || added || regain, waits = armed || ahead, back = regain && t('Go back to where you stopped, then switch automatic capture on.');
  $('armed').hidden = !on || !bar; $('armed').classList.toggle('wrong', !!wrong); $('disarm').hidden = !!wrong; $('another').hidden = !!wrong || !added;
  const word = t(waits ? 'Cancel' : regain ? 'Switch on' : 'Done'); if ($('disarm').dataset.now !== word) { $('disarm').dataset.now = word; $('disarm').replaceChildren(word, ...waits ? [el('kbd', '', 'Esc')] : []); }
  const m = !on ? '' : wrong ? say(c.error) + (c.unsaved ? t(' ') + t('{n} {n|photo waits|photos wait} in memory until this is fixed.', { n: c.unsaved }) : '') + (c.dropped ? t(' ') + t('{n} {n|photo|photos} found no room and must be taken again.', { n: c.dropped }) : '')
    : armed ? t('Retaking {what}. Open the book there and press Space.', { what: inBook(armed) })
    : ahead ? t('The next photo goes before {what}. Open the book at the missing place and press Space.', { what: inBook(ahead.id) })
    : added ? t('Inserted: {what}.', { what: several.includes(added) ? t('pages {n}', { n: span(list.filter(x => several.includes(x.s.id)).map(x => x.no)) || '–' }) : called(added) }) + t(' ') + (back || t('The next photo goes to the end of the book.'))
    : regain ? (has(regain) ? t('Retaken: {what}.', { what: called(regain) }) + t(' ') : '') + back : '';
  // What was captured has been said already.
  if ($('armedMsg').textContent !== m) $('armedMsg').textContent = m;
  const heard = wrong || waits ? m : added ? (has(added) && certain(still(added)) && still(added).status !== 'queued' ? m : '') : back; if (heard !== undefined && heard !== '' && heard !== $('armedMsg').dataset.heard && stage.hidden) tell(heard); if (heard !== '' || !bar) $('armedMsg').dataset.heard = heard || '';
  const place = $('armed').hidden || wrong ? [] : list.filter(x => x.s.id === (armed || ahead?.id || added || regain)), pics = place.map(x => x.p && url(x, 'thumb') || `/raw/${b.id}/${x.s.id}`);
  if ($('armedPics').dataset.now !== pics.join()) { $('armedPics').dataset.now = pics.join(); $('armedPics').replaceChildren(...(place.length && rtl(place[0].s) ? [...pics].reverse() : pics).map(u => { const i = el('img'); i.alt = ''; i.src = u; return i; })); }
  if (!asking && stage.hidden && !looking) wanted = c.auto;
  $('auto').checked = c.auto; $('auto').disabled = !on || !!waits; $('view').classList.toggle('auto', on && c.auto);
  $('shoot').disabled = !on; $('shoot').title = on ? '' : t('The scanner is not connected.'); $('sShoot').disabled = !on;
  $('shootName').textContent = t(armed ? 'Retake' : c.auto ? 'Capture now' : 'Capture');
  if (c.taking) { begun = true; overlay(t('Hold still…'), 'hold', 15000); } else if ($('shot').className === 'hold' && begun) lasting();
  // Where nothing happens although pages are to be taken by themselves, say what to do.
  const lull = on && c.auto && stage.hidden && !c.taking ? `${b?.id} ${newest}` : '';
  if (lull !== waiting) { waiting = lull; clearTimeout(lulled); if ($('shot').className === 'lull') $('shot').hidden = true; if (lull) lulled = setTimeout(() => { if (waiting && !elsewhere()) overlay(t('Waiting for the page to be turned. If this one is still missing, press Space.'), 'lull', 0); }, 9000); }
  if (frames && !begun && !greeted) { greeted = true; if (!elsewhere()) overlay(t(c.auto ? 'Ready. Turn a page.' : 'Ready. Press Space.'), 'ready', 6000); }
  $('total').textContent = b ? count(total) : '';
  if (begun) asked = false;
  // Another window may have the scanner work for another book.
  const other = on && c.book && c.book !== b?.id && S.books.find(x => x.id === c.book);
  $('target').hidden = !b || !wrong && !$('armed').hidden; $('target').classList.toggle('ask', asked && total > 0); $('freshBook').hidden = !list.length;
  $('targetMsg').textContent = !b ? '' : other ? t('New pages go to “{book}”.', { book: other.title }) : asked && total ? t('New pages are added to “{book}”, which has {n} already.', { book: b.title, n: count(total) }) : t('New pages go to “{book}”.', { book: b.title });
  $('light').textContent = c.light > 0 ? '+' + c.light : String(c.light).replace('-', '−');
  $('dim').disabled = $('lit').disabled = !on; dull($('dim'), c.light <= -5); dull($('lit'), c.light >= 5);
  $('unplug').textContent = t(on ? 'Disconnect' : 'Close'); $('unplug').disabled = c.status === 'connecting';
}
// The capture taken last, which is not the last one of the book after a retake. Its place stays
// the same while it is worked on, so that nothing below jumps.
const newestShot = () => S.book?.shots.find(s => s.id === newest) || S.book?.shots.find(s => s.id === instead && !s.name) || S.book?.shots.at(-1);
function lastPane() {
  const s = newestShot(), box = $('lastPages'); $('last').hidden = !s || $('scan').hidden; if (!s) return;
  const xs = list.filter(x => x.s === s), fail = s.status === 'error', busy = !fail && s.made < 0, bad = xs.filter(flawed), again = s.id === newest && !!instead;
  $('lastName').textContent = t(again ? 'Retaken' : turnOf.has(s.id) || s.id === newest || s !== S.book.shots.at(-1) ? 'Last capture' : 'End of the book') + t(': ') + (busy ? t('In progress…') : fail ? t('Failed') : called(s.id));
  // Two lines at most, else little is left of the pages; all of it is in the viewer.
  $('lastNote').title = $('lastNote').textContent = fail ? trouble(xs[0]) : flaws(bad);
  $('lastRe').disabled = S.scanner.status !== 'on' || S.scanner.retake === s.id;
  box.classList.toggle('busy', busy || s.status === 'queued'); 
  box.onclick = () => open(s.id);
  if (box.dataset.book !== bookId) { box.dataset.book = bookId; box.dataset.key = ''; box.replaceChildren(); }
  if (busy) return;
  const seen = rtl(s) ? [...xs].reverse() : xs, src = fail ? [`/raw/${bookId}/${s.id}`] : seen.map(x => url(x, 'full'));
  if (box.dataset.key !== src.join()) { box.dataset.key = src.join(); box.replaceChildren(...src.map(u => { const i = el('img'); i.alt = ''; i.src = u; return i; })); }
  [...box.children].forEach((i, k) => { i.classList.toggle('bad', fail || flawed(seen[k])); i.dataset.of = seen[k]?.key || ''; });
}
async function stream() {
  live = true;
  while (S.scanner.status === 'on') {
    try {
      const r = await fetch('/preview?seq=' + seq);
      if (r.status !== 200) { await new Promise(f => setTimeout(f, 200)); continue; }
      seq = +r.headers.get('X-Seq');
      if (frozen) continue; // the projected picture is frozen
      const u = URL.createObjectURL(await r.blob()), im = stage.hidden ? $('preview') : $('sImg');
      await new Promise(f => { im.onload = im.onerror = f; im.src = u; });
      URL.revokeObjectURL(u); if (S.scanner.status !== 'on') break; // it went while the picture was on its way
      im.hidden = false; if (im === $('sImg')) fit();
      if (!frames && S.scanner.status === 'on') { frames = true; scanPane(true, true); }
      if (document.hidden) await new Promise(f => setTimeout(f, 500));
    } catch { await new Promise(f => setTimeout(f, 1000)); }
  }
  live = false;
}
// Requests go out one after another, so that the last word counts.
let wanted = false, asking = 0, turnstile = Promise.resolve();
const target = (auto, retake = '') => {
  wanted = auto; asking++;
  return inLine('target', { book: bookId, auto: auto && !looking, replace: retake, before }).finally(() => asking--);
};
const inLine = (what, body) => { const p = turnstile.then(() => api('scanner/' + what, body)); turnstile = p.catch(() => {}); return p; };
// What the photo is for has been said before: the page to be taken again, or the place it goes to.
const shoot = act(async () => { S.scanner.taking = true; try { await inLine('shoot', { book: bookId }); } finally { poke(); } });
// Reached by the keys, the shutter has the focus once there is one.
let joining = false;
const connect = act(async () => { left = false; settle(); await target(wanted); await api('scanner/connect', {}); });
const join = act(async () => { const by = keyed; await connect(); await refresh(); if (!by) return; joining = S.scanner.status === 'connecting'; if (joining) $('scan').focus({ focusVisible: false }); else toShutter(); });
$('shoot').onclick = shoot; $('connect').onclick = $('viewGo').onclick = join;
$('unplug').onclick = act(async () => { left = true; if (S.scanner.status === 'on') await api('scanner/disconnect', {}); else await refresh(); });
$('auto').onchange = act(e => target(e.target.checked));
$('disarm').onclick = over;
const light = d => act(() => api('scanner/light', { light: S.scanner.light + d }));
$('dim').onclick = light(-1); $('lit').onclick = light(1);

// Projector: the live picture fills the screen; it can be turned, enlarged, frozen and drawn on.
let frozen = false, pen = '', idle, shape = '';
const V = { a: +kept.turn || 0, z: 1, x: 0, y: 0 }, stage = $('stage');
const word = m => t(', ') + t(m); // `t` is a transform below
function fit() {
  const im = $('sImg'), n = im.naturalWidth, m = im.naturalHeight, W = stage.clientWidth, H = stage.clientHeight;
  if (!n) return;
  const odd = V.a % 180 !== 0, k = Math.min(W / (odd ? m : n), H / (odd ? n : m)), w = n * k, h = m * k;
  // Keep some of the picture in view.
  const lx = Math.max(0, ((odd ? h : w) * V.z - W) / 2), ly = Math.max(0, ((odd ? w : h) * V.z - H) / 2);
  V.x = Math.max(-lx, Math.min(lx, V.x)); V.y = Math.max(-ly, Math.min(ly, V.y));
  const t = `${w},${h},${V.a},${V.z},${V.x},${V.y}`;
  if (t === shape) return;
  shape = t; V.w = w;
  const s = $('sMove').style; s.width = w + 'px'; s.height = h + 'px';
  s.transform = `translate(${V.x}px,${V.y}px) rotate(${V.a}deg) scale(${V.z}) translate(-50%,-50%)`;
  $('sInk').setAttribute('viewBox', `${-1} ${-m / n} 2 ${2 * m / n}`);
  const now = Math.round(V.z * 100) + '%'; $('sZoom').textContent = now; $('sZoom').setAttribute('aria-label', now + word('Fit to window')); if (V.z !== V.said) { V.said = V.z; tell(now, 'zoom'); }
}
const mid = e => { const r = stage.getBoundingClientRect(); return [e.clientX - r.left - r.width / 2, e.clientY - r.top - r.height / 2]; };
function zoom(k, x = 0, y = 0) { // around a point that stays where it is
  const z = Math.max(1, Math.min(8, V.z * k)); k = z / V.z;
  V.x = x - (x - V.x) * k; V.y = y - (y - V.y) * k; V.z = z; fit();
}
const slide = (x, y) => { V.x += x * stage.clientWidth / 8; V.y += y * stage.clientHeight / 8; fit(); };
function turn() { V.a = (V.a + 90) % 360; keep('turn', String(V.a)); [V.x, V.y] = [-V.y, V.x]; fit(); tell(t('Rotate') + t(': ') + V.a + '°', 'turn'); }
function freeze(on) { frozen = on; $('sFreeze').setAttribute('aria-pressed', on); $('sHold').hidden = !on; }
function draw(c) {
  pen = c; stage.classList.toggle('pen', !!c); $('sPen').setAttribute('aria-pressed', !!c); $('sInks').hidden = !c; drawn();
  for (const b of $('sInks').querySelectorAll('[data-ink]')) b.setAttribute('aria-pressed', b.dataset.ink === c);
}
// What is drawn stays when the pen is put away, and so do the ways to be rid of it.
const drawn = () => { $('sUndo').hidden = $('sClear').hidden = !pen && !$('sInk').children.length; };
function wake() { stage.classList.remove('idle'); clearTimeout(idle); idle = setTimeout(() => { if (!keyed || !stage.contains(document.activeElement)) stage.classList.add('idle'); }, 3000); }
const behind = on => { for (const e of document.querySelectorAll('header,main')) e.inert = on; };
$('project').onclick = act(async () => {
  V.z = 1; V.x = V.y = 0; shape = '';
  $('sImg').src = ''; stage.hidden = false; seat(); behind(true); wake(); $('sFreeze').focus({ focusVisible: keyed });
  looking = true; await target(wanted, S.scanner.retake); // moving things under the camera must not fill the book
});
function leave() {
  if (document.fullscreenElement) document.exitFullscreen();
  stage.hidden = true; behind(false); freeze(false); $('sInk').replaceChildren(); draw(''); hush(); seat(); $('project').focus();
  looking = false; act(() => target(wanted, S.scanner.retake))();
}
const full = () => { if (document.fullscreenElement) document.exitFullscreen(); else stage.requestFullscreen?.().catch(() => toast(t('This window has no full-screen mode of its own. Please use the green button at its top left.'))); };
$('sRot').onclick = turn; $('sIn').onclick = () => zoom(1.25); $('sOut').onclick = () => zoom(.8); $('sZoom').onclick = () => { V.z = 1; fit(); };
$('sFreeze').onclick = () => freeze(!frozen); $('sPen').onclick = () => draw(pen ? '' : '#e5281f'); $('sFull').onclick = full; $('sClose').onclick = leave;
// Whoever comes to the front has the scanner.
addEventListener('focus', () => { if (S && bookId && S.scanner.status === 'on' && S.scanner.book !== bookId && !asking) act(() => target(wanted))(); });
// What is on the screen is what is kept, so a frozen picture goes on first.
$('sShoot').onclick = act(async () => { freeze(false); toast(t('Hold still…')); await api('scanner/shoot', { book: bookId, replace: S.scanner.retake }); });
$('sUndo').onclick = () => { $('sInk').lastChild?.remove(); drawn(); }; $('sClear').onclick = () => { $('sInk').replaceChildren(); drawn(); };
for (const b of $('sInks').querySelectorAll('[data-ink]')) { b.style.setProperty('--c', b.dataset.ink); b.onclick = () => draw(b.dataset.ink); }
stage.onwheel = e => { e.preventDefault(); wake(); zoom(Math.exp(-e.deltaY / (e.ctrlKey ? 100 : 400)), ...mid(e)); };
const inkAt = e => { // from the screen back into the unturned picture
  const [x, y] = mid(e), t = -V.a * Math.PI / 180, u = (x - V.x) / V.z, v = (y - V.y) / V.z, k = 2 / V.w;
  return `${((u * Math.cos(t) - v * Math.sin(t)) * k).toFixed(4)} ${((u * Math.sin(t) + v * Math.cos(t)) * k).toFixed(4)}`;
};
let line = null, grab = null;
stage.onpointerdown = e => {
  if (e.button || $('sBar').contains(e.target) || $('toast').contains(e.target)) return;
  stage.setPointerCapture(e.pointerId);
  if (!pen) { grab = [e.clientX - V.x, e.clientY - V.y]; return; }
  line = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  line.setAttribute('stroke', pen); line.setAttribute('d', `M${inkAt(e)}l0 0`); $('sInk').append(line);
};
stage.onpointermove = e => {
  wake();
  if (line) line.setAttribute('d', line.getAttribute('d') + 'L' + inkAt(e));
  else if (grab) { V.x = e.clientX - grab[0]; V.y = e.clientY - grab[1]; fit(); }
};
stage.onpointerup = stage.onpointercancel = () => { line = grab = null; };
new ResizeObserver(() => fit()).observe(stage); new ResizeObserver(() => stage.style.setProperty('--sbar', $('sBar').offsetHeight + 'px')).observe($('sBar'));

// What can be done with something, where the pointer is: the other button of the mouse shows it, or the key for that.
let shutMenu = () => {};
function menu(e, rows) {
  e.preventDefault(); shutMenu(); const m = $('menu'), was = document.activeElement, r = e.target.getBoundingClientRect(), [x, y] = e.clientX || e.clientY ? [e.clientX, e.clientY] : [r.left + 20, r.top + 20], keys = keyed;
  shutMenu = back => { if (m.hidden) return; m.hidden = true; removeEventListener('pointerdown', out, true); removeEventListener('wheel', out, true); if (back !== false) was?.focus({ focusVisible: keys, preventScroll: true }); };
  // A click beside it closes it, and does nothing else.
  const out = e => {
    if (m.contains(e.target)) return; shutMenu(); if (e.type !== 'pointerdown' || e.button || mac && e.ctrlKey) return;
    e.preventDefault(); e.stopImmediatePropagation(); const no = c => { c.preventDefault(); c.stopImmediatePropagation(); }; addEventListener('click', no, true);
    addEventListener('pointerup', () => setTimeout(() => removeEventListener('click', no, true)), { capture: true, once: true });
  };
  m.replaceChildren(...rows.filter(Boolean).map(([name, run, off]) => { const b = el('button', '', name); b.setAttribute('role', 'menuitem'); b.disabled = !!off; b.onclick = e => { shutMenu(); run(e); }; b.onpointerenter = () => b.focus({ focusVisible: false }); return b; }));
  (all('dialog[open]').at(-1) || document.body).append(m); m.hidden = false; m.style.maxHeight = innerHeight - 20 + 'px';
  m.style.left = Math.max(10, Math.min(x, innerWidth - m.offsetWidth - 10)) + 'px'; m.style.top = Math.max(10, y + m.offsetHeight > innerHeight - 10 ? Math.min(y, innerHeight - 10) - m.offsetHeight : y) + 'px';
  m.tabIndex = -1; (keyed ? m.querySelector('button:enabled') : m).focus({ focusVisible: keyed }); addEventListener('pointerdown', out, true); addEventListener('wheel', out, true);
}
$('menu').onkeydown = e => {
  const l = [...$('menu').querySelectorAll('button:enabled')], i = l.indexOf(document.activeElement), to = { ArrowDown: i + 1, ArrowUp: i < 0 ? -1 : i - 1, Home: 0, End: -1 }[e.key];
  e.preventDefault(); e.stopPropagation(); // whatever it is, it is not for the page
  if (to !== undefined) { byKeys(true); l.at(to % l.length).focus({ focusVisible: true }); } else if (e.key === 'Escape' || e.key === 'Tab') shutMenu(); else if ((e.key === 'Enter' || e.key === ' ') && !e.repeat) l[i]?.click();
};
addEventListener('blur', () => shutMenu()); addEventListener('resize', () => shutMenu());
// What can be done with a photo, or with all that is selected if it is one of these. `x`: the page the pointer is at
function photoMenu(e, id, x) {
  const many = sel.has(id) && sel.size > 1, ids = many ? shotsPicked() : [id], xs = list.filter(y => ids.includes(y.s.id)), ps = xs.filter(y => y.p), bad = ps.filter(flawed), inside = $('viewer').open, one = x?.p ? x : ps.length === 1 ? ps[0] : null, off = one && flawed(one) ? [one] : bad;
  // The photo may be taken again while one chooses: then it is the new one that is meant.
  const now = () => still(id)?.id, that = () => list.find(y => y.p && y.s.id === now() && lies(y) === lies(one));
  const out = f => () => { if (inside) $('viewer').close(); f(now()); };
  menu(e, many ? [
    [t('Export'), () => exportPanel(true), $('pExport').disabled], !$('pHide').hidden && [t('Leave out'), () => $('pHide').click(), $('pHide').disabled], !$('pShow').hidden && [t('Include'), () => $('pShow').click()],
    bad.length && [t('Pages are fine'), () => $('pFine').click()], [t('Move…'), () => moverFor(ids)], [t('Remove'), () => $('pDel').click()],
  ] : [
    !inside && [t('Open'), () => open(now())], !inside && [t(sel.has(id) ? 'Clear selection' : 'Select'), () => choose(now())],
    [t('Retake'), out(retake)], [t('Insert pages before'), out(insert)],
    one && [t(one.p.hidden ? 'Include in export' : 'Leave out of export'), doing(() => { const y = that(), hide = !one.p.hidden; return y && y.p.hidden !== hide && askHide([y], hide); })],
    off.length && [off.length > 1 ? t('Pages are fine') : one && off[0] !== one ? t('Page {n} is fine', { n: off[0].no }) : t('Page is fine'), doing(() => now() !== id ? toast(t('This was captured again meanwhile.')) : inside && off.length === 1 ? isFine(off[0]) : askFine(off))],
    [t('Move…'), () => moverFor([now()])], [t(ps.length > 1 ? 'Remove both pages' : 'Remove'), () => inside ? $('vDel').click() : doing(() => { const id = now(); unselect([id]); return askRemove([id]); })()],
  ]);
}
$('grid').oncontextmenu = e => { const p = e.target.closest('.shot'); if (!p) return; const x = list[at(e.target.closest('.pg')?.dataset.key)]; focusKey = p.dataset.id; grid(); photoMenu(e, p.dataset.id, x); };
$('viewer').oncontextmenu = e => { if (wrap.contains(e.target)) photoMenu(e, cur, list[at(document.elementsFromPoint(e.clientX, e.clientY).find(f => f.of)?.of)]); };
$('lastPages').oncontextmenu = e => { const s = newestShot(); if (s) photoMenu(e, s.id, list[at($('lastPages').children[[...$('lastPages').children].indexOf(e.target)]?.dataset.of)]); };
scroller.oncontextmenu = e => { if (!e.defaultPrevented && S.book) menu(e, [[t('Select all'), chooseAll, !list.length], [t('Import photos'), () => $('importBtn').click()], S.book.removed?.length && [t('Put back…'), () => $('goneBtn').click()]]); };
// Elsewhere the browser would offer things that are none of the app's, like loading the page again.
addEventListener('contextmenu', e => { if (!e.target.matches?.('input') && getSelection().isCollapsed) e.preventDefault(); });

// Small panels under their button
function panel(btn, box) {
  box.tabIndex = -1;
  const shut = back => { if (box.hidden) return; box.hidden = true; btn.setAttribute('aria-expanded', false); removeEventListener('pointerdown', out, true); if (back) btn.focus(); };
  const out = e => { if (!box.contains(e.target) && !btn.contains(e.target)) shut(); };
  const place = () => {
    const r = btn.getBoundingClientRect(), room = Math.max(innerHeight - r.bottom, r.top) - 16; box.style.maxHeight = room > 240 ? room + 'px' : ''; // never over its own button
    const h = box.offsetHeight, y = r.bottom + 6 + h > innerHeight - 10 && r.top > h + 16 ? r.top - 6 - h : r.bottom + 6; box.style.top = Math.max(10, Math.min(y, innerHeight - h - 10)) + 'px'; box.style.left = Math.max(10, Math.min(r.left, innerWidth - box.offsetWidth - 10)) + 'px';
    // While one scans, there is room beside the pages: one sees what a change does to them.
    const side = $('pages').getBoundingClientRect().left - box.offsetWidth - 10; if (box === $('opts') && !$('scan').hidden && !narrow.matches && side >= 10) Object.assign(box.style, { left: side + 'px', top: Math.max(10, Math.min(r.top, innerHeight - h - 10)) + 'px' }); };
  addEventListener('resize', () => box.hidden || place()); const ro = new ResizeObserver(() => box.hidden || place()); ro.observe(box); ro.observe(btn.parentNode);
  btn.onclick = () => {
    if (!box.hidden) return shut();
    box.hidden = false; btn.setAttribute('aria-expanded', true); hush(); place();
    addEventListener('pointerdown', out, true); keyed ? box.querySelector('button,input,select').focus({ focusVisible: true }) : box.focus({ focusVisible: false });
  };
  box.onkeydown = e => { // Tab leads out of it at either end
    const all = [...box.querySelectorAll('button:not(:disabled),input,select,summary')];
    if (e.key === 'Escape' || e.key === 'Tab' && e.target === (e.shiftKey ? all[0] : all.at(-1))) { e.stopPropagation(); e.preventDefault(); shut(true); }
  };
  box.addEventListener('focusout', e => { const to = e.relatedTarget; if (to && !box.contains(to) && to !== btn) shut(); });
}
divide($('split'), 'left', '%', x => 100 * x / innerWidth, () => 100 * $('split').getBoundingClientRect().left / innerWidth, [24, 74]);
divide($('fold'), 'tall', 'vh', (x, y) => 100 * (y - $('last').getBoundingClientRect().top - 60) / innerHeight, () => 100 * ($('last').offsetHeight - 60) / innerHeight, [0, 65]);
panel($('optsBtn'), $('opts')); panel($('gear'), $('prefs')); panel($('pLook'), $('looks'));
const setOpt = ch => {
  const b = bookId;
  return () => { if (b !== bookId) return; const o = { ...S.book.options }; ch(o); if (JSON.stringify(o) !== JSON.stringify(S.book.options)) return setLooks(b, t('Book settings changed.'), { options: o }, true); };
};
for (const s of all('#opts .seg')) s.onclick = doing(e => e.target.dataset.v && setOpt(o => o[s.dataset.key] = e.target.dataset.v));
for (const i of all('[data-opt]')) i.onchange = () => { const on = i.checked; doing(() => setOpt(o => o[i.dataset.opt] = on))(); };
$('rot').setAttribute('aria-label', t('Camera direction') + t(': ') + t('Rotate 90°'));
$('rot').onclick = doing(() => setOpt(o => o.rotate = (o.rotate + 90) % 360));
$('sound').checked = kept.sound !== 'off'; $('sound').onchange = e => { keep('sound', e.target.checked ? 'on' : 'off'); sound(true); };
for (const [k, name] of Object.entries(LANGS)) { const o = el('option', '', name); o.value = k; $('lang').append(o); }
$('lang').value = lang; $('lang').onchange = async e => { await keep('lang', e.target.value); sessionStorage.setItem('lang', 'new'); location.reload(); };
if (sessionStorage.getItem('lang')) { sessionStorage.removeItem('lang'); $('gear').focus({ focusVisible: true }); tell(`${t('Language')}${t(': ')}${LANGS[lang]}`); } // whoever chose it goes on from there
const arrows = '← → ↑ ↓', shift1 = mac ? '⇧' : 'Shift+', ctrl = mac ? '⌘' : 'Ctrl+', enlarging = ['+ − 0', t('Larger, smaller, fit')];
for (const [name, keys] of [
  [t('Capture'), [[t('Space'), t('Take a photo')], ['R', t('Retake the last pages, or those you moved to with the arrow keys')], ['Esc', t('Cancel, or go back to capturing')], [`${ctrl}Z  ${shift1}${ctrl}Z`, t('Undo, redo')]]],
  [t('Pages'), [[arrows, t('Go to another page')], ['1 2 3 …', t('Go to the page with this number')], ['Home  End', t('First page, last page')], ['Enter', t('Open the page')], [t('Space'), t('Select')], [`${shift1}${arrows}`, t('Extend the selection')], [`${ctrl}A`, t('Select all')], [`${ctrl}${t('Wheel')}`, t('Thumbnail size')], ['Delete', t('Remove what is selected')]]],
  [t('Page viewer'), [[arrows, t('Previous or next pages')], [t('Wheel'), t('Previous or next pages')], ['1 2 3 …', t('Go to the page with this number')], ['Home  End', t('First page, last page')], enlarging, [`${ctrl}${t('Wheel')}`, t('Larger, smaller')], [arrows, t('Move the enlarged picture')], ['N  F', t('Next to check, page is fine')], ['C  R', t('Compare, retake')], ['Delete', t('Remove these pages')]]],
  [t('Books'), [[`${mac ? `${ctrl}N  ` : ''}${ctrl}O  ${ctrl}E`, t(mac ? 'New book, import photos, export' : 'Import photos, export')]]],
  [t('Projector'), [[t('Space'), t('Freeze')], ['R  P  F', t('Rotate, pen, full screen')], enlarging, [arrows, t('Move the picture')], ['Esc', t('End projection')]]],
]) $('keyList').append(el('h3', '', name), ...keys.map(([k, what]) => { const l = el('div', 'row'); l.append(el('kbd', '', k), el('span', '', what)); return l; }));

// Books
// Space writes into the title now. Whoever looks at the book has to hear that no photo is taken.
let fresh = false; // a title nobody has given yet is replaced as a whole
$('title').onclick = () => { if (fresh) $('title').select(); fresh = false; };
$('title').onfocus = () => { fresh = /^\d{4}-\d\d-\d\d \d\d:\d\d$/.test($('title').value); if (fresh && keyed) $('title').select(); standing(); };
$('title').onblur = () => standing();
// The same for a page that the keys have reached.
for (const on of ['focusin', 'focusout']) $('grid').addEventListener(on, () => queueMicrotask(standing)); // the focus has not arrived yet
const rename = (book, title) => inTurn(async () => { // from the list of books, it can be undone wherever one is
  const old = S.books.find(b => b.id === book)?.title, put = title => async () => { await api(`books/${book}/title`, { title }); await refresh(); if ($('books').open) bookList(); };
  if (old !== undefined && title !== old) await change(t('Renamed to “{book}”.', { book: title }), put(title), put(old), true, book === bookId ? book : '');
});
$('title').onchange = act(async e => { const v = e.target.value.trim(); if (v) await rename(bookId, v); else e.target.value = S.book.title; });
$('title').onkeydown = e => { if (e.key === 'Escape') e.target.value = S.book.title; else if (e.key !== 'Enter' || e.isComposing) return; e.preventDefault(); /* else the key presses what gets the focus now */ e.target.blur(); if (S.scanner.status === 'on') $('shoot').focus({ focusVisible: keyed }); else if (list.length) focusTile(); };
// Where one was in a book, unless that was its end: there one goes on
// Where one was in each book when it was left, unless that was the end, where new pages come
const goBack = on => {
  const p = leftAt.get(bookId), c = p && !narrow.matches && cards.get(still(p.id)?.id);
  if (c) { scroller.scrollTop += c.getBoundingClientRect().top - scroller.getBoundingClientRect().top - p.y; follow = false; noteScroll(); noteSpot(); pill(); }
  else if (on && !narrow.matches) toEnd(); else { scroller.scrollTop = 0; pill(); }
};
const leftAt = new Map(), leaving = () => { const b = fixed(inView(true)); if (!bookId) return; if (follow && end0 || !b) leftAt.delete(bookId); else leftAt.set(bookId, { id: b[0].dataset.id, y: b[1] - scroller.getBoundingClientRect().top }); };
async function openBook(id) { if (id !== bookId) leaving(); settle(); hush(); bookId = id; clear(); keep('book', id); $('books').close(); await target(wanted); await refresh(); if (S.book) tell(S.book.title + t(', ') + count(total), 'book'); }
// Undone, it goes, unless there are pages in it.
const newBook = async title => {
  const from = bookId, b = await api('books', { title }); await openBook(b.id);
  const m = title.trim() ? t('New book: “{book}”.', { book: b.title }) : t('New book started. Click its title at the top to name it.');
  offer(m, undoable(m, async () => { await landed(); await toss(b.id); await openBook(from); }, async () => { await api(`books/${b.id}/untrash`, {}); await openBook(b.id); }, b.id));
  toShutter();
};
$('freshBook').onclick = doing(() => async () => { await newBook(''); asked = false; });
function bookRow(b, run) {
  const l = el('li'), k = el('button', 'open'), i = el('img', 'cover'), d = el('div'); i.alt = '';
  k.title = b.title; if (b.cover) i.src = `/page/${b.cover}/tile`; else i.style.visibility = 'hidden';
  d.append(el('b', '', b.title), el('span', 'dim small', `${count(b.pages)} · ${new Date(b.created).toLocaleDateString(lang, { dateStyle: 'medium' })}`));
  k.append(i, d); if (b.id === bookId) { k.append(icon('check')); k.setAttribute('aria-current', true); }
  k.onclick = doing(run); l.append(k); return l;
}
const backAgain = title => t('Put back: {what}.', { what: t('“{book}”', { book: title }) });
function bookList() {
  renew($('bookList'), [...S.books.map(b => {
    const l = bookRow(b, () => () => openBook(b.id)), m = el('button', 'icon'); m.append(icon('more')); m.setAttribute('aria-label', t('More for “{book}”', { book: b.title })); m.setAttribute('aria-expanded', false);
    const folder = act(() => api(`books/${b.id}/folder`, {})), trash = doing(() => async () => {
      let was = false, then = ''; const show = () => { if ($('books').open) bookList(); };
      await change(t('“{book}” will go to the Trash when you quit Flatspread.', { book: b.title }), async () => { was = b.id === bookId; await api(`books/${b.id}/trash`, {}); await refresh(); then = bookId; show(); }, async () => { await api(`books/${b.id}/untrash`, {}); if (was && bookId === then) await openBook(b.id); /* not away from one opened since */ else await refresh(); show(); }, false, '', () => backAgain(b.title));
      undone.at(-1).bin = b.id;
    });
    l.oncontextmenu = e => { if (!e.target.closest('.acts')) menu(e, [[t('Open'), doing(() => () => openBook(b.id))], [t('Rename'), () => { if (!l.querySelector('.acts')) m.onclick(); l.querySelector('input').select(); }], [t('Show folder'), folder], [t('Move to Trash'), trash]]); };
    m.onclick = () => {
      const had = l.querySelector('.acts'); all('.acts').forEach(a => a.remove()); all('#bookList [aria-expanded]').forEach(x => x.setAttribute('aria-expanded', false)); if (had) return;
      const f = el('form', 'acts'), i = el('input'), ok = el('button', '', t('Rename')), show = el('button', '', t('Show folder')), bin = el('button', '', t('Move to Trash'));
      i.value = b.title; i.setAttribute('aria-label', t('Title of the book')); show.type = bin.type = 'button'; m.setAttribute('aria-expanded', true);
      // As the title at the top, it is kept wherever one goes on. Until then the list stays as it is, or a click would miss.
      let sent = false; const name = act(async () => { const v = i.value.trim(); if (v && v !== b.title && !sent) { sent = true; try { await rename(b.id, v); } finally { sent = false; } } });
      f.onsubmit = act(async e => { e.preventDefault(); if (!i.value.trim()) { i.value = b.title; return i.select(); } i.value.trim() === b.title ? bookList() : await name(); });
      i.onblur = () => { if (!i.value.trim()) i.value = b.title; else setTimeout(name, 200); }; i.onkeydown = e => { if (e.key === 'Escape' && i.value !== b.title) { e.preventDefault(); e.stopPropagation(); i.value = b.title; i.select(); } };
      show.onclick = folder; bin.onclick = trash;
      f.append(i, ok, show, bin); l.append(f); i.select();
    };
    l.append(m); return l;
  }), ...S.binned.map(b => {
    const l = el('li', 'note'), k = el('button', '', t('Put back')); l.append(el('span', 'grow', t('“{book}” will go to the Trash when you quit Flatspread.', { book: b.title })), k); k.setAttribute('aria-label', t('Put back') + t(', ') + b.title);
    k.onclick = doing(() => async () => { const u = undone.findLast(u => u.bin === b.id); if (u) await undo(u); else { await api(`books/${b.id}/untrash`, {}); await refresh(); } bookList(); toast(backAgain(b.title)); }); return l;
  }), ...S.broken.map(id => {
    const l = el('li', 'note'), b = el('button', '', t('Rebuild')); l.append(el('span', 'grow', t('The data file of “{book}” cannot be read. The photos are still there, and the book can be made again from them.', { book: id })), b);
    b.onclick = act(async () => { await api(`books/${id}/rescue`, {}); await refresh(); bookList(); }); return l;
  })], '.icon,button:not(.open)');
  $('booksName').textContent = t(S.books.length ? 'Books' : 'New book');
}
$('booksBtn').onclick = () => { bookList(); modal($('books')); $('newTitle').focus(); };
let founding = false; // a second Enter would start another book, without a title
$('newBook').onsubmit = doing(e => { e.preventDefault(); if (founding) return; founding = true; const v = $('newTitle').value; $('newTitle').value = ''; return async () => { try { await newBook(v); } finally { founding = false; } }; });
for (const d of ['books', 'gone', 'files', 'mover', 'exporter']) { let out = false; const off = e => { const r = $(d).getBoundingClientRect(); return e.target === $(d) && (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom); }; $(d).onpointerdown = e => { out = off(e); }; $(d).onclick = e => { if (out && off(e)) $(d).close(); out = false; }; $(d).querySelector('.shut').onclick = () => $(d).close(); }
function steps(on) {
  const e = $('empty'), none = !list.length; e.hidden = !none; if (!none) { e.dataset.now = ''; return; }
  const link = S.scanner.status, now = [bookId, link, S.books.length].join(); if (e.dataset.now === now) return;
  e.dataset.now = now;
  const li = (done, m, b) => { const l = el('li', done ? 'did' : ''); l.append(el('span', '', m)); if (b) l.append(b); return l; };
  const go = el('button', 'primary', t(link === 'connecting' ? 'Connecting…' : 'Connect scanner')); go.disabled = link === 'connecting'; go.onclick = join;
  const ol = el('ol'); ol.append(li(on, t('Switch the scanner on and plug in its USB cable.')), li(on, t(on ? 'The scanner is connected.' : 'Connect it to this app.'), !on && go), li(false, t('Open the book flat under it and press Space.')));
  e.replaceChildren(el('h2', '', t(bookId ? 'This book has no pages yet' : S.books.length ? 'No book open' : 'Scan your first book')), ol, el('p', 'dim', t('You can also drop photos here.')));
}

// Export. It runs in the app; the dialog and the button only show how far it is.
let job = false, mineOut = '', doubtful = [], saidAt = 0; // when it was last said how far it is
// What is wrong with the pages that would go into the file
// Page numbers as in “3, 5-12”. What is no such thing, or lies outside the book, gives nothing.
function numbers(m, last) {
  const l = m.normalize('NFKC').replace(/[第頁页]/g, ' ').replace(/\s*[-–—~−〜至到]\s*/g, '-').split(/[,;、。\s]+/).filter(Boolean), to = new Set();
  for (const p of l) { const [, a, b = a] = /^(\d+)(?:-(\d+))?$/.exec(p) || []; if (!(+a >= 1 && +a <= +b && +b <= last)) return []; for (let n = +a; n <= +b; n++) to.add(n); }
  return [...to].sort((a, b) => a - b);
}
const whichPages = () => $('exportForm').elements.which.value, exported = () => { if (whichPages() === 'picked') return wantedPages(); const l = new Set(whichPages() === 'some' ? numbers($('exSome').value, total) : []); return list.filter(x => l.has(x.no)); }; // those not all
function exportNote() {
  const which = whichPages(), on = which === 'some' && new Set(exported().map(x => x.s.id));
  doubtful = toCheck.filter(x => which === 'all' || (on || sel).has(x.s.id)); const lost = doubtful.filter(x => !x.p).length, n = doubtful.length - lost;
  $('exNote').hidden = !doubtful.length && !S.reading; $('exCheck').hidden = !doubtful.length;
  $('exWarn').textContent = [lost && t('{n} {n|photo|photos} failed. {n|Its|Their} pages will be missing.', { n: lost }), n && t('{n} {n|page|pages} still to check.', { n }), S.reading && t('Page numbers are still being checked, {n} {n|page|pages} to go.', { n: S.reading })].filter(Boolean).join('\n');
}
$('exWhich').onchange = () => { exportNote(); nameIt(); if (whichPages() === 'some') $('exSome').focus(); };
$('exSome').onfocus = () => { if (whichPages() === 'some') return; $('exportForm').elements.which.value = 'some'; exportNote(); nameIt(); };
const amiss = (e, m) => { $('exWrong').hidden = false; $('exWrong').textContent = m; e.setAttribute('aria-invalid', true); e.focus(); e.select(); tell(m); };
$('exSome').oninput = () => { $('exWrong').hidden = true; $('exSome').removeAttribute('aria-invalid'); exportNote(); nameIt(); };
// The name that the file gets if nobody gives it another one, as the app would call it
function plainName() {
  const f = new FormData($('exportForm')), part = [];
  if (f.get('which') !== 'all') for (const { no } of exported()) part.at(-1)?.[1] === no - 1 ? part.at(-1)[1] = no : part.push([no, no]);
  const p = part.map(([a, b]) => a === b ? a : `${a}-${b}`).join(',');
  return S.book.title + (!p ? '' : p.length <= 24 ? ' p' + p : ` ${exported().length}p`) + (f.get('file') === 'small' ? t(' (small)') : '');
}
const nameIt = () => { const e = $('exName'); if (!e.dataset.own && e !== document.activeElement && e.value !== plainName()) e.value = plainName(); };
$('exName').oninput = () => { $('exName').dataset.own = $('exName').value.trim() ? '1' : ''; }; $('exName').onblur = nameIt;
let entered = false; $('exName').onfocus = () => { entered = true; }; $('exName').onclick = () => { if (entered && !$('exName').dataset.own) $('exName').select(); entered = false; }; // whoever types now wants another name
for (const i of all('[name=file]')) i.onchange = nameIt;
const short = p => p.replace(/^\/(Users|home)\/[^/]+/, '~');
$('exChoose').onclick = act(async () => { $('exChoose').disabled = true; try { await api('exports/choose', {}); await refresh(); $('exWrong').hidden = true; } finally { $('exChoose').disabled = false; } });
// What there is to choose from goes along with the book, which may change while one chooses.
function exportWhat() {
  const n = wantedPages().length, less = xs => { const n = xs.filter(x => x.p?.hidden).length; return n ? t(' ({n} more left out of the export)', { n }) : ''; }, [whole, few] = $('exWhich').querySelectorAll('input');
  $('exAll').textContent = t('Whole book, {what}', { what: count(total) }) + less(list); $('exPicked').textContent = t('Only the selected {what}', { what: count(n) }) + less(picks());
  few.closest('label').hidden = !n; whole.disabled = !total; if (!n && few.checked) whole.checked = true;
}
function exportPanel(some) {
  const n = wantedPages().length, busy = job || !!S.exporting;
  $('exBusy').hidden = !busy; if (busy) $('exportForm').hidden = $('exDone').hidden = true;
  else {
    $('exportForm').hidden = false; $('exDone').hidden = true;
    exportWhat(); const [whole, few] = $('exWhich').querySelectorAll('input'); (n && some !== false ? few : whole).checked = true;
    $('exSome').value = ''; $('exSome').removeAttribute('aria-invalid'); $('exSome').placeholder = t('such as {n}', { n: total > 2 ? `1-${Math.max(2, Math.min(10, total - 1))}` : '1' });
    if ($('exName').dataset.of !== !few.checked + bookId) { $('exName').dataset.own = ''; $('exName').dataset.of = !few.checked + bookId; } // a name is for one file, not for the next one
    nameIt(); $('exWrong').hidden = true; exportNote();
  }
  naming(); if (!$('exporter').open) modal($('exporter'));
  if (busy) progress(S); else $('exGo').focus({ focusVisible: keyed });
}
// Whose pages these are, if another book is open by now
const naming = () => { const b = S.exporting && S.exporting.book !== bookId && S.books.find(b => b.id === S.exporting.book); $('exportName').textContent = t('Export') + (b ? t(': ') + t('“{book}”', { book: b.title }) : ''); };
function progress(old) {
  const p = S.exporting, reading = p && p.read < p.of;
  if (!p) {
    if (!job && !$('exBusy').hidden) $('exporter').open ? exportPanel() : $('exBusy').hidden = true;
    // One that began before the window was opened anew has nobody else to say so.
    if (!job && S.exported && S.exported.n > (old.exported?.n || 0) && S.exported.name !== mineOut) toast(t('Exported: {file}', { file: S.exported.name }), () => api('exported/show', {}), $('exShow').textContent);
    return;
  }
  naming(); $('exWhat').textContent = t(reading ? 'Reading text, {i} of {n}' : 'Writing pages, {i} of {n}', { i: reading ? p.read : p.written, n: p.of });
  $('exBar').max = p.of; $('exBar').value = reading ? p.read : p.written;
  if ($('exporter').open && Date.now() - saidAt > 10000) { saidAt = Date.now(); tell($('exWhat').textContent, 'export'); }
}
$('export').onclick = () => exportPanel();
$('exCheck').onclick = () => { $('exporter').close(); check(doubtful); };
$('exStop').onclick = act(() => api('exporting/stop', {}));
$('exportForm').onsubmit = async e => {
  e.preventDefault();
  const f = new FormData(e.target), some = f.get('which') !== 'all', id = bookId; if (some && !exported().length) return amiss($('exSome'), t('Type page numbers from 1 to {n}, such as 3, 5-12.', { n: total }));
  const body = { small: f.get('file') === 'small', pictures: f.get('file') === 'pictures', name: $('exName').dataset.own ? f.get('name').trim() : '', ...(some && { pages: exported().map(x => x.key) }) };
  hush(); job = true; $('exportForm').hidden = true; $('exBusy').hidden = false; $('exWhat').textContent = t('Preparing {what}…', { what: count(some ? body.pages.length : total) }); $('exBar').removeAttribute('value');
  $('exWhat').focus({ focusVisible: keyed }); tell($('exWhat').textContent); saidAt = Date.now(); // not on Cancel, which a second Enter would press
  try {
    const r = await api(`books/${id}/export`, body), name = mineOut = r.path.split(/[\\/]/).pop();
    $('exFile').textContent = body.pictures ? t('Folder “{name}”', { name }) : name;
    $('exPlace').textContent = short(r.path.slice(0, -name.length - 1));
    $('exFacts').textContent = [count(r.pages), r.bytes < 1e6 ? Math.ceil(r.bytes / 1e3) + ' KB' : (r.bytes / 1e6).toFixed(r.bytes < 1e8 ? 1 : 0) + ' MB', r.read === r.pages && t('text can be searched and copied')].filter(Boolean).join(' · ');
    const bad = [r.failed && t('{n} {n|photo|photos} failed and {n|is|are} not included.', { n: r.failed }), !body.pictures && r.read < r.pages && t('{n} {n|page has|pages have} no searchable text.', { n: r.pages - r.read })].filter(Boolean);
    $('exBad').hidden = !bad.length; $('exBad').textContent = bad.join(t(' '));
    $('exName').dataset.own = ''; $('exBusy').hidden = true; $('exDone').hidden = false; $('exportName').textContent = t('Exported'); $('exOpen').focus({ focusVisible: keyed });
    if ($('exporter').open) tell([t('Exported: {file}', { file: name }), $('exPlace').textContent, $('exFacts').textContent, $('exBad').textContent].filter(Boolean).join(t(', '))); else toast(t('Exported: {file}', { file: name }), () => api('exported/show', {}), $('exShow').textContent);
  } catch (x) {
    const ended = x.message === t(ERR['the export was stopped']);
    $('exBusy').hidden = true; $('exportForm').hidden = false; $('exWrong').hidden = ended; $('exWrong').textContent = x.message; ended || !$('exporter').open ? toast(x.message) : tell(x.message);
  }
  job = false;
};
$('exShow').textContent = t(mac ? 'Show in Finder' : 'Show in folder');
$('exFolder').onclick = act(() => api('exported/folder', {})); $('exShow').onclick = act(() => api('exported/show', {})); $('exOpen').onclick = act(() => api('exported/open', {}));
$('exporter').onclose = () => { if (!job) { $('exportForm').hidden = false; $('exDone').hidden = true; } };

// Photos from files. The app reads JPEG; whatever else the browser can show is turned into it.
const isPhoto = f => f.type.startsWith('image/') && !/svg|gif/.test(f.type);
// What a file is does not follow from its name. A JPEG with four inks is for the browser to turn into colors.
async function plain(f) {
  const d = new DataView(await f.slice(0, 1 << 20).arrayBuffer()), n = d.byteLength; if (n < 4 || d.getUint16(0) !== 0xffd8) return false;
  for (let i = 2; i + 9 < n && d.getUint8(i) === 0xff;) { const m = d.getUint8(i + 1); if (m === 0xff) { i++; continue; } if (m >= 0xc0 && m < 0xd0 && ![0xc4, 0xc8, 0xcc].includes(m)) return d.getUint8(i + 9) < 4; i += 2 + d.getUint16(i + 2); }
  return true;
}
async function toJpeg(f) {
  if (await plain(f)) return f;
  const b = await createImageBitmap(f), c = Object.assign(document.createElement('canvas'), { width: b.width, height: b.height }), g = c.getContext('2d');
  g.fillStyle = '#fff'; g.fillRect(0, 0, b.width, b.height); g.drawImage(b, 0, 0); b.close();
  const j = await new Promise(f => c.toBlob(f, 'image/jpeg', .95)); if (!j) throw Error('jpeg'); return j;
}
// Photos that are brought in together stay together: whoever brings more meanwhile gets them behind.
let line1 = Promise.resolve();
// The files that did not come in, with what is the matter with each
const showFiles = () => { modal($('files')); $('fileList').replaceChildren(...(refused.get(bookId) || []).map(([name, why]) => { const l = el('li'); l.append(el('b', '', name), el('span', 'dim', why)); return l; })); $('files').querySelector('.primary').focus({ focusVisible: keyed }); };
$('refused').onclick = showFiles;
$('filesDone').onclick = () => { refused.delete(bookId); $('refused').hidden = true; $('files').close(); };
async function importFiles(all, at) { // `at`: before which photo, where somebody has shown the place
  const fs = [...all].filter(isPhoto).sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true })), other = [...all].filter(f => !isPhoto(f)).map(f => f.name);
  if (!fs.length && !importing) return toast(t('Only photos can be imported.')); // else it is told with the others
  if (!importing++) batch = [];
  try {
    if (!bookId) await inTurn(() => bookId || newBook(''));
    const id = bookId, swap = at === undefined && fs.length === 1 && S.scanner.book === id && S.scanner.retake || '', into = at ?? slot, mine = line1.then(() => bring(id, into, fs, other, at !== undefined, swap)); line1 = mine.catch(() => {}); await mine;
  } finally { importing--; }
  await refresh().catch(() => {});
  if (!importing) { const all = batch, news = judged(); if (!news || all.some(g => !importsTold.includes(g))) tellImports(all); }
}
async function bring(id, into, fs, other, placed, swap) {
  const wrong = other.map(n => [n, t('Not a photo')]), ids = []; let told = -1e9, was = '';
  for (const [i, f] of fs.entries()) {
    if (fs.length > 1) toast(t('Importing {i} of {n}', { i: i + 1, n: fs.length }), null, '', Date.now() - told > 10000 && (told = Date.now(), 'import'));
    try { const r = await fetch(`/api/books/${id}/import?name=${encodeURIComponent(f.name)}${into && '&before=' + into}${swap && '&replace=' + swap}`, { method: 'POST', body: await toJpeg(f).catch(() => { throw Error('unreadable'); }) }); const j = await r.json(); if (!r.ok) throw Error(j.error); ids.push(j.id); was = j.was; } catch (e) { wrong.push([f.name, say(e.message)]); }
  }
  await refresh().catch(() => {});
  // One that is brought in again, and comes in this time, is no longer missing.
  const left = (refused.get(id) || []).filter(([n]) => !fs.some(f => f.name === n)); refused.set(id, [...left, ...wrong]); if (wrong.length) await refresh().catch(() => {});
  if (placed) { if (ids.length && bookId === id) arrive(ids[0]); }
  else if (swap && was) { regain = hadBefore ? ids[0] : ''; hadBefore = false; await target(false); await refresh(); }
  else if (into && ids.length && bookId === id) { slot = before = ''; if (hadBefore) regain = ids.at(-1); hadBefore = false; await target(false); several = ids; added = ids.at(-1); /* as long as the scanner waits, it would be forgotten */ await refresh(); if (!narrow.matches) cards.get(ids[0])?.scrollIntoView({ block: 'nearest' }); }
  const m = n => t('Imported {n} {n|photo|photos}.', { n });
  const u = ids.length && (was ? undoable(() => t('Retaken: {what}.', { what: called(ids[0]) }), () => restore(id, [was]), () => restore(id, ids), id) : undoable(m(ids.length), () => remove(id, ids, true), () => restore(id, ids), id));
  const sum = bad => [ids.length > bad ? m(ids.length - bad) : '', wrong.length && t('{n} {n|file was|files were} not imported', { n: wrong.length }) + t(': ') + some(wrong.map(w => w[0]))].filter(Boolean).join('\n');
  const g = { book: id, ids, sum, u }; batch.push(g); if (ids.length) brought.push(g);
}
addEventListener('beforeunload', e => { if (importing) e.preventDefault(); }); // the rest would not come
$('importBtn').onclick = () => $('file').click();
$('file').onchange = act(async e => { const fs = [...e.target.files]; e.target.value = ''; await importFiles(fs); });

// What the first half of a double click does changes what is there. The second half must not do
// something to what comes in its place, nor the same to the next one, except where one presses
// repeatedly.
const often = '#vPrev,#vNext,#vIn,#vOut,#vRot,#vUp,#vDown,#lRot,#rot,#dim,#lit,#undoBtn,#redoBtn,#sRot,#sIn,#sOut,#sUndo,.seg button,.icon[aria-expanded]';
let press1 = { t: -1e9 }, second = false;
const button = e => e.target.closest?.('button,.shot') || null;
addEventListener('pointerdown', e => {
  if (e.button) { press1 = { t: -1e9 }; second = false; return; }
  const b = button(e), p = press1; second = e.timeStamp - p.t < 400 && Math.hypot(e.clientX - p.x, e.clientY - p.y) < 8 && (b !== p.b || !!b?.matches(`button:not(${often})`));
  if (second) e.stopImmediatePropagation(); else press1 = { t: e.timeStamp, x: e.clientX, y: e.clientY, b };
}, true);
let halved = false; // whether the second half of it did nothing, so that both are no double click either
addEventListener('click', e => { halved = second; if (second && e.detail) { e.preventDefault(); e.stopImmediatePropagation(); } second = false; }, true);
addEventListener('dblclick', e => { if (halved) e.stopImmediatePropagation(); }, true);
addEventListener('keydown', () => { press1 = { t: -1e9 }; }, true); // with a key in between it is none
// The same with a key that is held down, or pressed twice. The Enter that ends the writing of a word is none.
let pressed = { t: -1e9 };
addEventListener('keydown', e => {
  if (e.isComposing || e.keyCode === 229) return;
  // Space takes a photo wherever the focus is not on something else, and Delete takes away the next page.
  const takes = e.key === ' ' && stage.hidden && !$('scan').hidden && !document.querySelector('dialog[open]') && !(keyed && e.target.matches?.('button,input,.shot')), writes = e.target.matches?.('input:not([type]),input[type=text]');
  const p = pressed, once = !writes && (takes || ['Delete', 'Backspace'].includes(e.key)) || e.target.matches?.(`button:not(${often})`) && (e.key === 'Enter' || e.key === ' ' && keyed) || e.key === 'Enter' && e.target.matches?.('input');
  if (once && e.repeat || e.key === p.key && (e.repeat || e.timeStamp - p.t < 400)) { // wherever the focus has gone meanwhile
    e.preventDefault(); e.stopImmediatePropagation(); } else pressed = { key: once ? e.key : '', t: e.timeStamp };
}, true);

function byKeys(on) { if (keyed !== on) { keyed = on; standing(); hint(); } }
// A name in the title is said once; in both places it would be said twice.
for (const b of all('.icon[aria-label],#size')) { b.title = b.getAttribute('aria-label'); b.removeAttribute('aria-label'); if (b.tagName === 'BUTTON') { const s = el('span', 'face'); s.setAttribute('aria-hidden', true); s.append(...b.childNodes); b.append(s); } }
addEventListener('pointerdown', () => { joining = false; byKeys(false); }, true);
addEventListener('keydown', e => { struck = e.timeStamp; if (e.key === 'Tab') { joining = false; byKeys(true); } }, true);
addEventListener('keyup', e => { struck = e.timeStamp; }, true);
addEventListener('click', e => { if (e.isTrusted && !e.detail && e.timeStamp - struck > 100) byKeys(true); }, true);
// When a control goes away or is switched off while it has the focus, that would fall back to the
// top of the page. The control beside it takes it.
const HEIR = { disarm: 'shoot', another: 'shoot', freshBook: 'shoot', goneBtn: 'optsBtn', sClear: 'sPen', sUndo: 'sPen' };
const usable = e => e.isConnected && !e.disabled && !e.hidden && e.getClientRects().length > 0 && !e.closest('[inert]');
let last = null, beside = [], due = false;
// Tab may lead out of the page, to the window around it. That is where one wanted to go.
let tabbed = -1e9; addEventListener('keydown', e => { tabbed = e.key === 'Tab' ? e.timeStamp : -1e9; }, true);
addEventListener('focusout', e => { if (!e.relatedTarget && e.timeStamp - tabbed < 200 && usable(e.target)) last = null; });
addEventListener('focusin', e => {
  last = e.target; const near = box => { const l = [...box.querySelectorAll('button,input,select,[tabindex="0"]')].filter(x => x === last || x.id !== 'undo'), // one does not want to undo by the next key
     i = l.indexOf(last); return l.map((x, k) => [Math.abs(k - i) * 2 + (k > i), x]).sort((a, b) => a[0] - b[0]).map(x => x[1]); };
  // Of the buttons below a page, the next one would do something else with it.
  beside = last.matches('.shot') ? [] : last.closest('#vCaps') ? [wrap] : [...near(last.parentElement), ...near(last.closest('dialog,.pop,#stage,section,header') || document.body)];
});
function mend() {
  due = false; const now = document.activeElement; if (!keyed || !last || now && now !== document.body && usable(now)) return;
  const box = all('dialog[open]').at(-1), page = !box && (last.matches('.shot') || $('picked').hidden && ($('picked').contains(last) || $('looks').contains(last))), to = [last, !page && $(HEIR[last.id]), ...page ? [] : beside, last.closest('#scan') && $('connect')].find(e => e && e !== document.body && usable(e) && (!box || box.contains(e)));
  if (to) to.focus({ focusVisible: true, preventScroll: true }); else if (box) box.querySelector('button:not(:disabled)')?.focus({ focusVisible: true }); else if (list.length && stage.hidden) focusTile(); else (stage.hidden ? $('booksBtn') : $('sClose')).focus({ focusVisible: true });
}
new MutationObserver(() => { if (!due) { due = true; requestAnimationFrame(mend); } }).observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['hidden', 'disabled', 'open'] });
// The menu of the program, which has the keys where the page does not take them. Returns whether
// this was for the page.
const COMMANDS = { n: 'new', o: 'import', e: 'export', ',': 'settings', '+': 'larger', '=': 'larger', '-': 'smaller', 0: 'fit' };
const WAYS = { new: () => $('booksBtn').click(), import: () => $('importBtn').click(), export: () => usable($('export')) && $('export').click(), settings: () => $('prefs').hidden && $('gear').click() };
function fromMenu(what) {
  const forth = what === 'redo';
  if (/^(fit|larger|smaller)$/.test(what)) {
    const b = !stage.hidden ? { fit: 'sZoom', larger: 'sIn', smaller: 'sOut' } : $('viewer').open ? { fit: 'vFit', larger: 'vIn', smaller: 'vOut' } : null; if (b) $(b[what]).click(); return !!b;
  }
  if (forth || what === 'undo') {
    if (document.activeElement.matches('input:not([type]),input[type=text],input[type=number]')) document.execCommand(what);
    else if (!stage.hidden) { if (!forth) $('sUndo').click(); }
    else if (!blind()) (forth ? takeForth : takeBack)();
  } else if (stage.hidden && !shut()) { if ($('viewer').open) $('viewer').close(); WAYS[what](); }
  return true;
}
addEventListener('keydown', e => {
  const what = (mac ? e.metaKey && !e.ctrlKey : e.ctrlKey) && !e.altKey && COMMANDS[e.key.toLowerCase()];
  if (what && (!e.shiftKey || what === 'larger') && fromMenu(what)) return e.preventDefault();
  if (!stage.hidden) {
    if ((e.metaKey || e.ctrlKey) && e.key === 'z') { e.preventDefault(); $('sUndo').click(); }
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const k = { r: turn, f: full, p: () => { $('sPen').click(); tell(t(pen ? 'Pen on' : 'Pen off')); }, ' ': () => freeze(!frozen), '+': () => zoom(1.25), '=': () => zoom(1.25), '-': () => zoom(.8), 0: () => $('sZoom').click(), arrowleft: () => slide(1, 0), arrowright: () => slide(-1, 0), arrowup: () => slide(0, 1), arrowdown: () => slide(0, -1), Escape: () => document.fullscreenElement || leave() }[e.key.toLowerCase().replace('escape', 'Escape')];
    wake();
    if (k && (!e.repeat || /^Arrow/.test(e.key)) && !(e.key === ' ' && keyed && document.activeElement.matches('#sBar *'))) { e.preventDefault(); k(); }
    return;
  }
  if (e.target.matches('input:not([type]),input[type=text],select,textarea')) return;
  const z = e.key.toLowerCase(), forth = z === 'z' && e.shiftKey || z === 'y' && e.ctrlKey && !mac;
  if ((e.metaKey || e.ctrlKey) && !e.altKey && (z === 'z' || forth) && !blind()) { e.preventDefault(); if (!e.repeat) (forth ? takeForth : takeBack)(); return; }
  // Space works the control that the keyboard has reached; else it is the shutter.
  const held = keyed && e.target.matches('button,input');
  if (/^\d$/.test(e.key) && !e.metaKey && !e.ctrlKey && !e.altKey && (digits || e.key !== '0') && !shut()) { e.preventDefault(); if (!e.repeat) dial(e.key); return; }
  if ($('viewer').open) {
    const back = S.book.options.swapLR ? -1 : 1;
    const k = e.metaKey || e.ctrlKey || e.altKey || e.key === ' ' && held ? null : { arrowleft: () => Z > 1 ? nudge(-1, 0) : step(-back), arrowright: () => Z > 1 ? nudge(1, 0) : step(back), arrowup: () => Z > 1 ? nudge(0, -1) : step(-1), arrowdown: () => Z > 1 ? nudge(0, 1) : step(1), pageup: () => step(-1), pagedown: () => step(1), home: () => goTo(0), end: () => goTo(-1), ' ': () => step(e.shiftKey ? -1 : 1), n: nextFlag, f: () => e.repeat || doing(() => { const x = mine().find(flawed); return x && isFine(x); })(), c: compare, r: () => $('vRe').click(), '+': () => enlarge(Z * 1.5), '=': () => enlarge(Z * 1.5), '-': () => enlarge(Z / 1.5), 0: () => enlarge(1), delete: () => e.repeat || $('vDel').click(), backspace: () => e.repeat || $('vDel').click() }[e.key.toLowerCase()];
    if (k) { e.preventDefault(); k(); }
    return;
  }
  if (document.querySelector('dialog[open]')) return;
  if ((e.metaKey || e.ctrlKey) && e.key === 'a' && list.length) { e.preventDefault(); chooseAll(); }
  // First back to where Space takes the photo, as it says there, then away from what the photo is for
  if (e.key === 'Escape') { const told = !$('shot').hidden && $('shot').className === 'typing'; if (band) letGo(true); else if (sel.size || picking) { if (sel.size) tell(t('Nothing is selected any more.')); clear(); if (told) toShutter(); } else if (!elsewhere() && S.scanner.status === 'on' && (S.scanner.retake || slot || added && !regain)) over(); else toShutter(); }
  if ((e.key === 'Delete' || e.key === 'Backspace') && sel.size && !e.repeat) $('pDel').click();
  if (e.code === 'Space' && !held) { e.preventDefault(); if (!$('scan').hidden && !e.repeat) $('shoot').disabled ? sound(false) : shoot(); }
  // With a page reached by the keys, that is the one meant.
  if (z === 'r' && !e.metaKey && !e.ctrlKey && !e.altKey && !e.repeat && !S.scanner.retake) { const p = keyed && e.target.closest?.('.shot'); if (p) retake(p.dataset.id); else if (!$('last').hidden && !$('lastRe').disabled) $('lastRe').click(); }
});
const es = new EventSource('/api/events'); es.onmessage = poke; es.onerror = () => setTimeout(poke, 1500);
refresh().then(() => {
  if (S.scanner.book === bookId) before = slot = S.scanner.before;
  if (S.scanner.book === bookId && S.scanner.status === 'on' && !S.scanner.auto) { if (resumed === 'had') hadBefore = !!(S.scanner.retake || slot); else if (still(resumed)) regain = resumed; }
  return bookId ? target(wanted, S.scanner.book === bookId ? S.scanner.retake : '') : S.books.length && openBook(S.books[0].id); }).catch(e => toast(e.message));
