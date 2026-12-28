'use strict';
const $ = id => document.getElementById(id), all = q => [...document.querySelectorAll(q)];
const el = (t, c, x) => { const e = document.createElement(t); if (c) e.className = c; if (x != null) e.textContent = x; return e; };
const icon = n => { const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg'), u = document.createElementNS('http://www.w3.org/2000/svg', 'use'); u.setAttribute('href', '#i-' + n); s.append(u); return s; };
// What the app remembers comes with the page and goes back to the app.
const kept = document.documentElement.dataset;
const keep = (k, v) => { kept[k] = v; return api('settings', { [k]: v }).catch(() => {}); };
const mac = /Mac/.test(navigator.platform);
let bookId = kept.book || '', S = null, live = false, told = false;

// Talking to the app
const ERR = {
  'scanner is not connected': 'The scanner is not connected.',
  'scanner disconnected': 'The scanner was disconnected. Please check the USB cable.',
  'scanner not found or held by another program': 'No scanner found, or the maker’s software is using it. Please check power and USB cable, and quit that software.',
  'pages are still being processed': 'Some pages are still in progress. Please try again once they are done.',
  'no pages to export': 'There are no pages to export.',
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
  if (!m || saying.some(s => s.m === m)) return;
  if (!saying.length) { $('say').textContent = ''; setTimeout(() => { $('say').textContent = saying.map(s => s.m).join(' '); saying = []; }, 150); }
  if (about) saying = saying.filter(s => s.about !== about);
  saying.push({ m, about });
};
// Whatever changes a book, or takes a change back, waits for what was asked before, and then sees
// what came of that.
let queue = Promise.resolve();
const inTurn = f => { const p = queue.then(f); queue = p.catch(() => {}); return p; };
// What is meant by a click is settled at once: `f` notes what is selected and open, and returns what
// to do with it when its turn comes. By then the pages may be others.
const doing = f => act(e => { const run = f(e); return run && inTurn(run); });
// What can be undone stays so after the message is gone, but only while its book is open: nobody
// expects a change elsewhere. It goes from one list to the other once that has worked.
let gone; const undone = [], redone = [];
const undoable = (what, back, again, book = bookId) => { const u = { what, back, again, book }; undone.push(u); redone.length = 0; hush(); if (undone.length > 200) undone.shift(); return u; };
const hush = () => $('toast').hidden = true; // what it offers is no longer the latest
const said = u => typeof u.what === 'string' ? u.what : u.what();
const pass = async (u, from, to, run) => {
  if (!from.includes(u)) return false;
  // What is gone for good must not stand in the way of all that was done before it.
  try { await run(); } catch (e) { if (e.gone) from.splice(from.indexOf(u), 1); throw e; }
  from.splice(from.indexOf(u), 1); to.push(u); await refresh(); return true;
};
// The order of the photos before a step and after it, with those that were taken out. Pages that
// were moved go back to that. What was taken out keeps its place by itself.
const order = u => !S.book || u?.book && u.book !== bookId ? [] : S.order;
const undo = async u => {
  const what = said(u), is = order(u); hush(); if (!await pass(u, undone, redone, () => u.back(u.was))) return;
  u.is = is;
  u.home = bookId; toast(u.undid && u.undid() || t('Undone ({what})', { what: what.replace(/[。.]$/, '') }), () => inTurn(() => redo(u)), t('Redo'));
  const e = document.activeElement; if (keyed && e?.matches('.pg')) e.scrollIntoView({ block: 'nearest' });
};
const redo = async u => { const was = order(u); hush(); if (!await pass(u, redone, undone, () => u.again(u.is))) return; u.was = was; offer(said(u), u); };
// A photo on its way is what was done last, so it is waited for.
const landed = async () => { for (let i = 1; S.scanner.taking && i < 300; i++) { await new Promise(f => setTimeout(f, 50)); if (i % 20 === 0) await refresh(); } };
const takeBack = doing(() => async () => { await landed(); const u = undone.findLast(u => !u.book || u.book === bookId); if (u) await undo(u); else toast(t('There is nothing to undo.')); });
const takeForth = doing(() => async () => { const u = redone.findLast(u => !u.book || u.home === bookId); if (u) await redo(u); else toast(t('There is nothing to redo.')); });
// Behind an open dialog everything is inert, so the message has to move in there, and out again.
const seat = () => { const home = all('dialog[open]').at(-1) || ($('stage').hidden ? document.body : $('stage')); if ($('toast').parentNode === home) return; if (!saying.length) $('say').textContent = ''; home.append($('say'), $('toast')); };
const modal = d => { d.showModal(); seat(); };
addEventListener('close', seat, true);
function toast(m, run, name, about) {
  const box = $('toast'); seat();
  $('toastMsg').textContent = m; $('undo').hidden = !run; if ($('viewer').open) $('viewer').style.setProperty('--caps', Math.max(10, innerHeight - $('vCaps').getBoundingClientRect().top + 10) + 'px'); if (!$('stage').hidden) $('stage').style.setProperty('--sbar', $('sBar').offsetHeight + 'px'); $('undo').textContent = name || t('Undo');
  $('undo').onclick = run && act(async () => { box.hidden = true; await run(); });
  // Beside an open panel, not over it
  const p = document.querySelector('.pop:not([hidden])')?.getBoundingClientRect(); box.dataset.side = !p ? '' : p.left + p.right > innerWidth ? 'left' : 'right';
  box.hidden = false; tell(m, about); fade(run ? 12000 : 6000);
}
// It stays while somebody is about to press its button.
const fade = ms => { clearTimeout(gone); gone = setTimeout(() => { if ($('undo').matches(':hover,:focus')) fade(2000); else hush(); }, ms); };
const offer = (m, u) => toast(m, u && (!u.book || u.book === bookId) && (() => inTurn(() => undo(u))));
// Does something, says so, and knows how to take it back and to do it again. What is said may
// depend on what came of it.
const change = async (what, run, back, quiet, book = bookId, undid) => {
  const was = order(); await run(); const u = Object.assign(undoable(what, back, run, book), { was, undid }); await refresh();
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
let list = [], total = 0, toCheck = [], lost = 0; // lost: photos that failed
const flawed = x => x.s.status === 'error' || !!x.p && !x.p.hidden && !x.p.fine && !!(x.p.blurred || x.p.covered || x.p.glare || x.s.error || x.gap);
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
const rtl = s => s.pages.length === 2 && s.pages[0].side === 'R';
// Where a page lies in its photo, whichever way up that is shown
const lies = x => !x.p ? undefined : x.p.side === 'S' ? 'S' : (x.p.side === 'R') !== (x.s.way >= 180) ? 'R' : 'L';
const trouble = x => x.s.status === 'error' ? say(x.s.error)
  : x.s.error ? t('This page could not be made again, so the earlier version is shown.') + t(' ') + say(x.s.error)
  : x.p?.blurred ? t('Blurred because the paper was still moving. Please retake.')
  : x.p?.covered ? t('Fingers may cover text. A retake is advised; what they hide is then filled in from the new photo.')
  : x.p?.glare ? t('A lamp reflects off the glossy paper and hides some of the print. Move the book a few centimeters and retake; both photos are then put together.')
  : !x.gap ? '' : x.gap.to > x.gap.from ? t('The printed page numbers jump from {from} to {to}. Pages may be missing before this one.', x.gap)
  : t('The printed page numbers go back from {from} to {to}. Pages may be in the book twice.', x.gap);
const flaw = xs => xs.some(x => x.s.error) ? t('could not be made again') : xs.some(x => x.p.blurred) ? t('blurred, please retake') : xs.some(x => x.p.covered) ? t('fingers over text') : xs.some(x => x.p.glare) ? t('glare on glossy paper') : t('page numbers are not continuous');
const count = n => t('{n} {n|page|pages}', { n });

function render(old) {
  const b = S.book, c = S.scanner, on = c.status === 'on', was = old?.scanner.status === 'on';
  const other = old?.book?.id !== b?.id, blank = new Set(list.filter(x => !x.p).map(x => x.key)), keys = list.map(x => x.key), sides = new Map(list.map(x => [x.key, lies(x)]));
  list = pagesOf(b); total = list.filter(x => x.no).length; toCheck = list.filter(flawed); lost = toCheck.filter(x => !x.p).length;
  const busy = (b?.shots || []).filter(s => s.status === 'queued').length;
  // Where the page is gone that the keys had reached, the one next to it is.
  if (at(focusKey) < 0) { const i = keys.indexOf(focusKey); focusKey = [...keys.slice(i + 1), ...keys.slice(0, Math.max(0, i)).reverse()].find(k => at(k) >= 0) || list[0]?.key || ''; }
  if (old && c.status !== old.scanner.status) tell(on ? t('The scanner is connected.') : c.status === 'connecting' ? t('Connecting…') : c.error ? say(c.error) : t('The scanner is not connected.'));
  if (old && c.light !== old.scanner.light) tell(`${t('Brightness')} ${c.light}`, 'light');
  // What is selected stays so when a photo is done, which then has more pages, or is taken again.
  if (sel.size) {
    const now = new Map(list.map(x => [x.key, lies(x)])), were = [...sel].filter(k => !now.has(k) || blank.has(k) || now.get(k) !== sides.get(k));
    for (const k of were) { sel.delete(k); base = base.filter(x => x !== k); }
    for (const k of were) {
      const id = k.split('/')[0], s = b?.shots.find(s => s.id === id || s.under?.includes(id)), xs = list.filter(x => s && x.s === s), same = xs.filter(x => lies(x) === sides.get(k));
      for (const x of blank.has(k) || !same.length ? xs : same) { sel.add(x.key); base.push(x.key); }
    }
  }

  if (document.activeElement !== $('title') || other) $('title').value = b ? b.title : '';
  $('title').disabled = !b;
  $('count').textContent = !b || !list.length ? '' : count(total); $('busy').textContent = busy ? '· ' + t('{n} {n|photo|photos} in progress', { n: busy }) : '';
  $('export').disabled = !S.exporting && (!total || busy > 0); $('export').textContent = t(S.exporting ? 'Exporting…' : 'Export'); $('export').title = busy ? t('Some pages are still in progress.') : '';
  $('export').classList.toggle('primary', !stageOn() && total > 0);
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
    $('optsBtn').title = $('optsSum').textContent = `${t(COLOR[o.color])} · ${t(PAGES[o.pages])} · ${t('{n} {n|correction|corrections}', { n: fixes })}`;
  }
  const out = b?.removed || []; $('goneRow').hidden = !out.length; $('goneN').textContent = t('Removed: {what}', { what: count(out.reduce((n, r) => n + (r.shot.pages.length || 1), 0)) });
  if ($('gone').open) goneList();
  $('tools').hidden = !list.length;
  // Warnings come and go while photos are worked on: neither the buttons nor the pages may move.
  const seen = other ? [] : inView(); $('warn').hidden = !toCheck.length;
  $('warnMsg').textContent = [lost && t('{n} {n|photo|photos} failed', { n: lost }), toCheck.length > lost && t('{n} {n|page|pages} to check', { n: toCheck.length - lost })].filter(Boolean).join(' · ');
  fill(); grid(); hold(seen); stick(); picked(); steps(on);
  if (other) { news.clear(); [newest, instead] = latest.get(b?.id) || ['', '']; justIn = ''; known = new Set((b?.shots || []).map(s => s.id)); missed.clear(); follow = on; if (on && !narrow.matches) toEnd(); else { scroller.scrollTop = 0; pill(); } }
  arrivals(old, on); if (!other) skipped();
  judged();
  if (on && !was && !narrow.matches) toEnd();
  if (joining && c.status !== 'connecting') { joining = false; (on ? $('shoot') : $('viewGo')).focus({ focusVisible: true }); }
  lastPane();
  if ($('viewer').open) view();
  if (old?.exporting || S.exporting) progress();
  // What the disk refuses stays in view until it is mended.
  const no = S.trouble ? say(S.trouble) + (S.trouble === 'the book was changed by another program' ? '' : t(' ') + t('As long as this lasts, the latest changes are only in memory, so please do not quit.')) : '';
  if ($('full').textContent !== no) { $('full').textContent = no; $('full').hidden = !no; if (no) { tell(no); sound(false); } }
  if ($('exporter').open && !$('exportForm').hidden) exportNote();
}
const COLOR = { color: 'Color', gray: 'Gray', bw: 'B/W', photo: 'Original' }, PAGES = { auto: 'Auto', double: 'Two pages', single: 'One page' };
function press(seg, v) { for (const b of seg.children) b.setAttribute('aria-pressed', b.dataset.v === v); }

// The capture with this name, or the one that took its place
const still = id => id && S.book?.shots.find(s => s.id === id || s.under?.includes(id));
// The nearest one that is there `before` or `after` which a capture taken out was
const beyond = (id, way) => { const all = S.order || [], i = all.indexOf(id), there = id => S.book.shots.find(s => s.id === id); return i < 0 ? undefined : (way === 'before' ? all.slice(i + 1) : all.slice(0, i).reverse()).map(there).find(Boolean); };

// What has come in since the last look. The scanner says so aloud, because one looks at the book.
let known = new Set(), news = new Map(), missed = new Set(), follow = true;
let newest = '', instead = ''; // the capture taken last, and the one it replaced
const latest = new Map(); // the same for the other books
let justIn = '', readOn = false; // the capture whose page numbers are not known yet, and whether they are being read
const quiet = new Set(); // captures that come back by an undo
function arrivals(old, on) {
  let more = false, taken = false; const put = [], were = new Set((old?.book?.shots || []).map(s => s.id));
  const mine = heardNew.filter(p => p.book === bookId && still(p.shot)); heardNew = [];
  for (const p of mine) {
    const into = !!slot && p.before === slot;
    news.set(p.shot, p.was ? p.step : null); taken ||= !!p.was || into; [newest, instead] = [p.shot, p.was]; latest.set(bookId, [newest, instead]); [justIn, readOn] = [p.shot, false]; added = into ? p.shot : ''; if (into) { slot = before = ''; put.push(p.shot); }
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
const byScanner = (p, what, back, again) => { if (!p.auto) return undoable(what, back, again, p.book); const u = { what, back, again, book: p.book }; undone.push(u); return u; };
const captured = p => byScanner(p, () => t('Captured: {what}.', { what: called(p.shot) }), () => remove(p.book, [p.shot], true), () => restore(p.book, [p.shot]));
const replaced = p => byScanner(p, () => t('Retaken: {what}.', { what: called(p.shot) }), () => restore(p.book, [p.was]), () => restore(p.book, [p.shot]));
function announce(s, u) {
  const mine = list.filter(x => x.s.id === s.id), bad = mine.filter(flawed);
  const what = !bad.length ? '' : s.status === 'error' ? trouble(bad[0]) : `${t('Page {n}', { n: span(bad.map(x => x.no)) })}${t(': ')}${flaw(bad)}`;
  if (what) { overlay('⚠ ' + what, 'bad', 4000); sound(false); } else overlay('✓ ' + (nos(s.id) || t('Left out')), '', 1500);
  const well = t('Captured: {what}.', { what: called(s.id) });
  if (stage.hidden) tell(what || !u && well); else if (what || !u) toast(what ? '⚠ ' + what : well);
  if (u && undone.includes(u)) offer(said(u), u);
}
// A page may have been skipped, which shows only when its number has been read. Say so while the
// book still lies open near that place. What comes of moving or removing pages later is in the list.
function skipped() {
  if (!justIn || S.scanner.status !== 'on') return;
  const x = list.find(x => x.gap && x.s.id === justIn && !x.p.hidden && !x.p.fine); if (S.reading) readOn = true;
  if (!x) { if (readOn && !S.reading && still(justIn)?.status !== 'queued') justIn = ''; return; }
  justIn = ''; const m = `${t('Page {n}', { n: x.no })}${t(': ')}${t('Page numbers jump: {from} → {to}', x.gap)}`; overlay('⚠ ' + m, 'bad', 5000); sound(false); tell(m);
}
// Photos from files are looked at when all of them are done.
const brought = new Map(); let spoilt = [], judging = [], importing = false, summed = null; // summed: what to say of the import, by how many came to nothing
function judged() {
  for (const s of S.book?.shots || []) if (brought.has(s.id) && s.status !== 'queued') { if (s.status === 'error') spoilt.push([s.id, brought.get(s.id)]); brought.delete(s.id); judging.push(s.id); }
  if (brought.size || importing) return;
  if (toCheck.some(x => judging.includes(x.s.id))) tell($('warnMsg').textContent); judging = [];
  const all = summed; summed = null; if (!spoilt.length) return;
  const [id] = spoilt[0], names = spoilt.map(s => s[1]); spoilt = []; sound(false);
  toast([all?.(names.length), `${t('{n} {n|photo|photos} failed', { n: names.length })}${t(': ')}${names.slice(0, 3).join(t(', '))}${names.length > 3 ? '…' : ''}`].filter(Boolean).join('\n'), () => still(id) && open(id + '/0'), t('Check pages'));
}
const quietly = (...ids) => ids.forEach(i => { quiet.add(i); known.delete(i); });
let fading;
function overlay(m, kind, ms) { if (['typing', 'lull', 'ready'].includes(kind)) tell(m); const e = $('shot'); e.textContent = m; e.className = kind; e.hidden = false; clearTimeout(fading); fading = ms && setTimeout(() => e.hidden = true, ms); }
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
$('pill').onclick = () => { const x = list.find(x => missed.has(x.s.id)); if (keyed && x) focusKey = x.key; if (missed.has(S.book.shots.at(-1).id)) toEnd(); else { cards.get(x?.s.id)?.scrollIntoView({ block: 'center' }); pill(); } if (keyed) focusTile(); };
// Only somebody scrolling up ends the following: not pages coming in below, nor the browser moving
// up because the pages were lower for a moment.
let top0 = 0, tall0 = 0, end0 = true;
// What is in view stays where it is, whatever changes above it.
const inView = any => { if (follow && end0 && !any || narrow.matches) return []; const y = scroller.getBoundingClientRect().top; return [...$('grid').children].map(b => [b, b.getBoundingClientRect()]).filter(([, r]) => r.bottom > y && r.top < innerHeight).map(([b, r]) => [b, r.top, r.top >= y]); };
// The first that is seen from its top on stays where it is; what is cut off above it may grow.
const fixed = seen => { const l = seen.filter(([b]) => b.isConnected); return l.find(([, , whole]) => whole) || l[0]; };
const hold = seen => { const b = fixed(seen); if (b) scroller.scrollTop += b[0].getBoundingClientRect().top - b[1]; };
// Nothing moves under somebody who is selecting.
const held = () => picking || sel.size > 0;
// Near the end is not at the end: there only more pages move it, or else what one is about to click
// would run away.
const noteScroll = () => { [top0, tall0] = [scroller.scrollTop, scroller.scrollHeight]; end0 = tall0 - scroller.clientHeight - top0 < 2; };
function stick(now) { if ((now || follow && (end0 || scroller.scrollHeight > tall0)) && !narrow.matches && !held()) scroller.scrollTop = scroller.scrollHeight; noteScroll(); }
// The space above that kept a page in its place is given up once it is out of view.
let closing; const drawIn = () => { clearTimeout(closing); if ($('grid').style.marginTop) closing = setTimeout(() => { const g = $('grid'), y = scroller.scrollTop, m = parseFloat(g.style.marginTop) || 0, less = Math.min(y, m); if (!less) return; g.style.marginTop = m > less ? m - less + 'px' : ''; scroller.scrollTop = y - less; noteScroll(); }, 200); };
scroller.onscroll = () => { const y = scroller.scrollTop, tall = scroller.scrollHeight; if (low()) follow = true; else if (y < top0 - 1 && tall === tall0) follow = false; noteScroll(); if (follow && missed.size && !held()) missed.clear(); if (!$('pill').hidden) pill(); drawIn(); };
new ResizeObserver(() => { fill(); stick(); }).observe(scroller);
new ResizeObserver(() => stick()).observe($('grid'));

// Pages, in pairs as they lie in the book
let picking = false; // whether a click selects, and does not open
const sel = new Set(); let anchor = '', focusKey = '', base = []; // base: what was selected when the range began
const cards = new Map(); let taking = new Set(); // the photos of what is selected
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
  taking = new Set(picks().map(x => x.s.id));
  for (const x of list) by.get(x.s.id).push(x);
  shots.forEach((s, n) => {
    let box = cards.get(s.id);
    if (!box) { box = el('div', 'shot'); box.dataset.id = s.id; box.draggable = true; cards.set(s.id, box); }
    const mine = by.get(s.id);
    box.classList.toggle('rtl', rtl(s));
    while (box.children.length > mine.length) box.lastChild.remove();
    mine.forEach((x, i) => tile(box.children[i] || box.appendChild(blank()), x));
    if (g.children[n] !== box) g.insertBefore(box, g.children[n] || null);
  });
  for (const [id, box] of cards) if (!by.has(id)) { box.remove(); cards.delete(id); }
}
function blank() {
  const e = el('div', 'pg'), im = el('div', 'im'), tick = el('span', 'tick'); e.setAttribute('role', 'option');
  tick.append(icon('check')); im.append(el('span', 'txt'), tick); e.append(im, el('span', 'cap')); return e;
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
  const notes = [x.p?.hidden && t('Left out'), st === 'queued' && src && t('In progress…'), bad && (st === 'error' || x.s.error ? t('Click to see why') : x.p.blurred ? t('Blurred, please retake') : x.p.covered ? t('Fingers over text') : x.p.glare ? t('Glare on glossy paper') : t('Page numbers jump: {from} → {to}', x.gap))].filter(Boolean);
  const words = [x.no, ...notes].filter(Boolean).map(String);
  const own = special(x);
  if (cap.dataset.now !== words + own) {
    cap.dataset.now = words + own;
    // What follows the number goes below it where both do not fit, and then without the dot.
    cap.replaceChildren(...[bad && icon('warn'), x.p?.hidden && icon('out'), own && icon('own')].filter(Boolean), ...words.map(w => el('span', '', w)));
  }
  const along = !sel.has(x.key) && taking.has(x.s.id); // it goes where the other page of its photo goes
  e.className = 'pg' + (along ? ' with' : '') + (bad ? ' bad' : '') + (x.p?.hidden ? ' out' : '') + (st === 'queued' ? ' busy' : '') + (x.p ? '' : ' wide');
  e.setAttribute('aria-selected', sel.has(x.key)); e.tabIndex = x.key === focusKey ? 0 : -1;
  const before = x.no ? 0 : list.slice(0, at(x.key)).findLast(y => y.no)?.no; // it has no number of its own
  e.setAttribute('aria-label', [x.no && t('Page {n}', { n: x.no }), !src && t(st === 'error' ? 'Failed' : 'In progress…'), ...notes, before && t('after {what}', { what: t('page {n}', { n: before }) }), own && t('own settings'), along && t('moved or removed as well')].filter(Boolean).join(', '));
}
const at = key => list.findIndex(x => x.key === key);
const picks = () => list.filter(x => sel.has(x.key));
// Whether a page looks otherwise than the book says
const special = x => { const o = x.s.override, b = S.book.options; return !!o && (['color', 'turn'].some(k => own(o, x.p?.side)[k]) || Object.keys(b).some(k => k !== 'each' && o[k] !== b[k])); };
function choose(key, how) {
  if (how === 'range' && at(anchor) >= 0) { const [a, b] = [at(anchor), at(key)].sort((p, q) => p - q); sel.clear(); base.forEach(k => sel.add(k)); list.slice(a, b + 1).forEach(x => sel.add(x.key)); }
  else { sel.has(key) ? sel.delete(key) : sel.add(key); anchor = key; base = [...sel]; }
  focusKey = key; grid(); picked();
}
const tileOf = key => $('grid').querySelector(`[data-key="${key}"]`);
function clear() { sel.clear(); anchor = ''; picking = false; follow &&= low(); grid(); picked(); }
function chooseAll() { for (const x of list) sel.add(x.key); grid(); picked(); tell($('pickedN').textContent); }
// Removing and moving go by whole photos.
const wantedPages = () => picks().filter(x => x.p && !x.p.hidden); // for the export
const shotsPicked = () => S.book.shots.map(s => s.id).filter(id => list.some(x => x.s.id === id && sel.has(x.key)));
function picked() {
  const p = picks(), n = p.length, shots = new Set(p.map(x => x.s)), whole = list.filter(x => shots.has(x.s)).length;
  if (!list.length) picking = false;
  const open = picking || n > 0;
  const turned = open !== document.body.classList.contains('picking'), seen = turned ? inView(true) : [];
  document.body.classList.toggle('picking', open); $('picked').hidden = !open; $('pick').setAttribute('aria-pressed', open);
  if (turned) { // The picture of the last capture makes room, or comes back. The page clicked at stays where it is.
    $('grid').style.marginTop = ''; hold(seen); const b = fixed(seen);
    if (open && !picking && b) $('grid').style.marginTop = Math.max(0, b[1] - b[0].getBoundingClientRect().top) + 'px';
  }
  pill(); if (!open) return;
  $('pickedN').textContent = n ? t('{n} selected', { n }) : t('Click the pages you want');
  $('pAll').disabled = n === list.length; $('pMove').disabled = $('pDel').disabled = !n;
  $('pMove').textContent = n ? t('Move {n} {n|page|pages}…', { n: whole }) : t('Move…'); $('pDel').textContent = n ? t('Remove {n} {n|page|pages}', { n: whole }) : t('Remove');
  $('pHide').textContent = t(n && p.every(x => !x.p || x.p.hidden) ? 'Include' : 'Leave out'); $('pHide').disabled = $('pLook').disabled = !p.some(x => x.p);
  const looks = new Set(p.filter(x => x.p).map(colorOf)); press($('lColor'), looks.size === 1 ? [...looks][0] : ''); $('lOwn').disabled = !p.some(x => x.s.override);
  $('pExport').disabled = !wantedPages().length || p.some(x => x.s.status === 'queued');
  $('pNote').textContent = t(whole > n ? 'The other page of the same photo is moved or removed as well.' : 'A click with the Shift key selects everything in between.');
  barred();
}
$('grid').onclick = e => {
  const p = e.target.closest('.pg'); if (!p) return;
  const k = p.dataset.key; focusKey = k;
  if (e.shiftKey) choose(k, 'range'); else if (e.metaKey || e.ctrlKey || picking || sel.size || e.target.closest('.tick')) choose(k); else open(k);
};
$('grid').onkeydown = e => {
  const k = focusKey, i = at(k), here = document.activeElement?.closest?.('.pg'); if (!here || i < 0) return;
  const go = d => { const x = list[Math.max(0, Math.min(list.length - 1, i + d))]; if (e.shiftKey) { if (!anchor) { anchor = k; base = [...sel]; } choose(x.key, 'range'); } focusKey = x.key; grid(); focusTile(); };
  const row = d => { // the nearest page in the row above or below
    const r = here.getBoundingClientRect(), all = [...$('grid').querySelectorAll('.pg')].map(p => [p, p.getBoundingClientRect()]).filter(([, q]) => d > 0 ? q.top > r.top + 9 : q.top < r.top - 9);
    if (!all.length) return 0;
    const y = d > 0 ? Math.min(...all.map(a => a[1].top)) : Math.max(...all.map(a => a[1].top));
    const best = all.filter(a => Math.abs(a[1].top - y) < 9).sort((a, b) => Math.abs(a[1].left - r.left) - Math.abs(b[1].left - r.left))[0];
    return at(best[0].dataset.key) - i;
  };
  const back = S.book.options.swapLR ? -1 : 1;
  const f = { ArrowLeft: () => go(-back), ArrowRight: () => go(back), ArrowUp: () => go(row(-1)), ArrowDown: () => go(row(1)), Home: () => go(-list.length), End: () => go(list.length), Enter: () => open(k), ' ': () => { choose(k); focusTile(); } }[e.key];
  if (!f || (e.key === ' ' && !keyed)) return;
  e.preventDefault(); e.stopPropagation(); f();
};
function focusTile() { keyed = true; const p = tileOf(focusKey); p?.focus({ focusVisible: true, preventScroll: true }); p?.scrollIntoView({ block: 'nearest' }); }
$('size').value = kept.size || 130;
$('size').oninput = e => { const seen = inView(); kept.size = e.target.value; fill(); hold(seen); };
$('size').onchange = e => keep('size', e.target.value);

// What can be done to several pages at once; each has its way back. The app says what it really
// did, or what held before, and that is what an undo sends.
const mark = (book, what) => api(`books/${book}/mark`, what);
const named = x => `${x.s.id}/${lies(x)}`; // a page by its place in the photo, which stays the same
const askHide = xs => {
  const b = bookId, hidden = !xs.every(x => x.p.hidden), pages = xs.filter(x => x.p.hidden !== hidden).map(named); let was;
  return () => change(t(hidden ? '{n} {n|page|pages} left out of the export.' : '{n} {n|page|pages} back in the export.', { n: pages.length }), async () => { ({ was } = await mark(b, { pages, hidden })); }, () => mark(b, { was }), false, b);
};
const askRemove = ids => {
  const b = bookId, n = list.filter(x => ids.includes(x.s.id) && x.p).length, what = ids.length === 1 ? called(ids[0]) : count(n); let went;
  const back = async () => { await restore(b, went); if ($('viewer').open && b === bookId) { cur = went[0]; await refresh(); } };
  return () => change(t('Removed: {what}.', { what }), async () => { ({ shots: went } = await remove(b, ids)); }, back, false, b);
};
// Where to is worked out from the order there is then: `place` finds it among the others.
const askOrder = (ids, place) => {
  const b = bookId, put = shots => api(`books/${b}/order`, { shots });
  return async () => {
    if (b !== bookId) return;
    const old = S.book.shots.map(s => s.id), moved = old.filter(i => ids.some(k => still(k)?.id === i)), rest = old.filter(i => !moved.includes(i)), i = place(rest, old), next = [...rest.slice(0, i), ...moved, ...rest.slice(i)];
    if (!moved.length || i < 0 || i > rest.length) return;
    const now = m => () => t(m, { what: moved.length > 1 ? t('pages {n}', { n: span(list.filter(x => moved.includes(x.s.id)).map(x => x.no)) || '–' }) : called(moved[0]) });
    if (next.join() === old.join()) return toast(now('Moved. Now {what}.')());
    await change(now('Moved. Now {what}.'), is => put(is || next), was => put(was), false, b, now('Moved back. Now {what}.'));
    if (!$('viewer').open && !narrow.matches) cards.get(moved[0])?.scrollIntoView({ block: 'nearest' });
  };
};
const nextTo = (to, side) => rest => { const i = rest.indexOf(still(to)?.id); return i < 0 ? i : i + (side > 0); };
const barred = () => document.documentElement.style.setProperty('--bar', $('picked').offsetHeight + 'px'); // messages stay above it
new ResizeObserver(barred).observe($('picked'));
$('pNone').onclick = clear; $('pAll').onclick = chooseAll;
$('pick').onclick = () => { if (picking || sel.size) return clear(); picking = true; picked(); };
$('pExport').onclick = () => exportPanel(true);
$('pHide').onclick = doing(() => { const xs = picks().filter(x => x.p); clear(); return xs.length && askHide(xs); });
$('pDel').onclick = doing(() => { const ids = shotsPicked(); clear(); return ids.length && askRemove(ids); });
$('pMove').onclick = () => {
  $('moveList').replaceChildren(...S.books.filter(b => b.id !== bookId).map(b => bookRow(b, () => transfer(b.id, b.title))));
  $('moverName').textContent = t('Move {what}', { what: count(list.filter(x => taking.has(x.s.id)).length) });
  $('moveTitle').value = $('moveAfter').value = ''; $('moveAfter').max = total; moveNote(); modal($('mover')); $('moveAfter').focus();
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
  const n = +$('moveAfter').value, ids = shotsPicked(), to = n > 0 ? list.find(x => x.no === n)?.s.id : undefined;
  const wrong = n && !to ? t('There is no page {n}.', { n }) : ids.includes(to) ? t('Page {n} is one of those to be moved.', { n }) : '';
  if (wrong) { moveNote(wrong); tell(wrong); $('moveAfter').select(); return; }
  $('mover').close(); clear(); return askOrder(ids, to ? nextTo(to, 1) : () => 0);
});
$('moveFirst').onclick = doing(() => { $('mover').close(); const ids = shotsPicked(); clear(); return askOrder(ids, () => 0); });
$('moveNew').onsubmit = doing(e => { e.preventDefault(); return transfer('', $('moveTitle').value.trim()); });
const transfer = (to, title) => {
  const from = bookId, ids = shotsPicked(); let into = to, went = ids, here = [], there = []; // the order of each book before they left it
  const go = async () => { const r = await api(`books/${from}/transfer`, { shots: went, to: into, title, order: there }); [into, went, here] = [r.id, r.shots, r.order]; return r.pages; };
  return ids.length && (async () => {
    const n = await go();
    $('mover').close(); clear(); await refresh();
    const book = S.books.find(b => b.id === into)?.title || title, m = t('Moved {what} to “{book}”.', { what: count(n), book });
    const u = undoable(m, async () => {
      quietly(...went); const all = went.length, r = await api(`books/${into}/transfer`, { shots: went, to: from, order: here }); [went, there] = [r.shots, r.order];
      u.undid = went.length < all && (() => t('Not all of them were in “{book}” any more. Moved back: {what}.', { book, what: count(list.filter(x => went.includes(x.s.id)).length) }));
      if (bookId === into) await openBook(from);
      if (!to) await toss(into).catch(() => {}); // unless there is more in it by now
    }, async () => { if (!to) await api(`books/${into}/untrash`, {}).catch(() => {}); await go(); }, from);
    offer(m, u);
  });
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
  renew($('goneList'), out.map((r, k) => {
    const s = r.shot, d = el('div'), i = el('img'), b = el('button', '', t('Put back')), when = new Date(s.added).toLocaleString(lang, { dateStyle: 'short', timeStyle: 'short' }); i.alt = ''; i.loading = 'lazy'; i.src = `/removed/${bookId}/${s.id}`;
    b.setAttribute('aria-label', [`${t('Put back')} ${k + 1}/${out.length}`, count(s.pages.length || 1), place(r), when].filter(Boolean).join(t(', ')));
    b.onclick = doing(() => { const b = bookId, undone = r.undone; return () => still(s.id) ? null : change(() => t('Put back: {what}.', { what: called(s.id) }), () => restore(b, [s.id]), () => remove(b, [s.id], undone), false, b); });
    d.append(i, el('span', 'dim small', [count(s.pages.length || 1), place(r), when].filter(Boolean).join(' · ')), b); return d;
  }), 'button');
}
$('goneBtn').onclick = () => { $('opts').hidden = true; $('optsBtn').setAttribute('aria-expanded', false); $('goneList').dataset.now = ''; modal($('gone')); goneList(); };

// Dragging moves the photo, or everything selected; only files from outside are imported.
let carried = null, spot = null;
const drop = (box, side) => { for (const b of all('.shot.before,.shot.after')) b.classList.remove('before', 'after'); spot = box && carried && !carried.includes(box.dataset.id) ? [box.dataset.id, side] : null; if (spot) box.classList.add((side > 0) !== !!S.book.options.swapLR ? 'after' : 'before'); };
$('grid').ondragstart = e => { const p = e.target.closest?.('.shot'); if (!p) return; carried = [...p.querySelectorAll('.pg')].some(q => sel.has(q.dataset.key)) ? shotsPicked() : [p.dataset.id]; e.dataTransfer.setData('text/plain', ''); e.dataTransfer.effectAllowed = 'move'; };
$('grid').ondragend = () => { drop(null); carried = null; };
addEventListener('dragover', e => {
  e.preventDefault();
  if (carried) { const b = e.target.closest?.('.shot'), r = b?.getBoundingClientRect(); drop(b, r && (e.clientX > r.left + r.width / 2) !== !!S.book.options.swapLR ? 1 : -1); }
  else if (e.dataTransfer.types.includes('Files')) document.body.classList.add('drop');
});
addEventListener('dragleave', e => { if (!e.relatedTarget) document.body.classList.remove('drop'); });
addEventListener('drop', doing(e => {
  e.preventDefault(); document.body.classList.remove('drop');
  const files = e.dataTransfer.files; if (!carried) { if (files.length) act(() => importFiles(files))(); return; }
  if (!spot) return;
  return askOrder(carried, nextTo(...spot));
}));

// Viewer: the pages of one photo side by side
let cur = '', curAt = 0, photo = false, Z = 1, scale = 1;
let part = { of: '', half: '' }; // whether a new look is for both pages or that in one half of the photo
const wrap = $('vWrap'), sheet = $('vMove');
const mine = () => list.filter(x => x.s.id === cur);
// Whoever looks at pages may move the book: automatic capture waits until the viewer is closed.
let looking = false, heard = '', opener = null;
function open(key) {
  const first = !$('viewer').open; if (first) opener = document.activeElement;
  cur = key.split('/')[0]; photo = false; Z = 1; heard = '';
  if (!$('viewer').open) { looking = true; $('vCaps').replaceChildren(); modal($('viewer')); if (wanted && S.scanner.status === 'on') act(() => target(true))(); }
  view(); wrap.focus({ focusVisible: keyed }); if (first) tell($('vHold').textContent);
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
  $('vHold').textContent = wanted && S.scanner.status === 'on' ? t('Automatic capture goes on when this is closed.') : '';
  // The arrows point the way the book runs, as the keys do.
  $('vPrev').disabled = ix === (swap ? last : 0); $('vNext').disabled = ix === (swap ? 0 : last);
  for (const [b, m] of [[$('vPrev'), swap ? 'Next pages' : 'Previous pages'], [$('vNext'), swap ? 'Previous pages' : 'Next pages']]) { b.title = t(m); b.setAttribute('aria-label', t(m)); }
  const figs = [...both ? [{ src: `/raw/${S.book.id}/${s.id}`, raw: true }] : [], ...bare ? [] : seen.map(x => ({ src: url(x, 'full'), x }))];
  const key = figs.map(f => f.src).join();
  if (sheet.dataset.key !== key) {
    sheet.dataset.key = key;
    sheet.replaceChildren(...figs.map(f => {
      const g = el('figure', f.raw ? 'photo' : ''), i = el('img'); i.src = f.src; i.draggable = false; i.alt = f.raw ? t('Original photo') : t('Page {n}', { n: f.x.no || '–' });
      if (f.x) { g.map = url(f.x, 'map'); g.dataset.w = f.x.p.w; g.dataset.h = f.x.p.h; g.title = f.x.p.laser ? t('Flattened by laser measurement') : ''; } else i.onload = () => { g.dataset.w = i.naturalWidth; g.dataset.h = i.naturalHeight; size(); };
      g.append(i); return g;
    }));
    for (const d of [1, -1]) for (const x of list.filter(x => x.s.id === S.book.shots[ix + d]?.id && x.p && x.s.made >= 0)) new Image().src = url(x, 'full');
  }
  figs.forEach((f, k) => sheet.children[k].classList.toggle('out', !!f.x?.p.hidden));
  if (both) for (const x of bare ? [] : seen) if (!maps.has(url(x, 'map'))) { const u = url(x, 'map'); maps.set(u, null); fetch(u).then(r => r.ok ? r.json() : null).then(m => { maps.set(u, m); if ($('viewer').open) size(); }).catch(() => maps.delete(u)); }
  sheet.classList.toggle('busy', s.status === 'queued'); $('vCaps').classList.toggle('two', !bare && xs.length > 1); $('vCaps').classList.toggle('photo', both); size();
  $('vState').textContent = s.status === 'queued' ? t('In progress…') : '';
  captions(bare ? [] : seen, s.status === 'error' ? say(s.error) : '');
  $('vCompare').setAttribute('aria-pressed', photo); $('vCompare').disabled = bare;
  $('vFlag').hidden = !toCheck.some(x => x.s.id !== cur);
  $('vScope').hidden = bare || xs.length < 2;
  if (xs.length > 1) seen.forEach((x, k) => { const b = $('vScope').children[k + 1]; b.dataset.v = lies(x); b.textContent = x.no ? t('Page {n}', { n: x.no }) : t(k ? 'Right page' : 'Left page'); });
  press($('vScope'), part.half);
  $('vOwn').classList.toggle('off', !s.override); $('vOwn').disabled = !s.override; $('vUp').disabled = ix === 0; $('vDown').disabled = ix === last;
  for (const b of [$('vRe'), $('vIns')]) b.title = S.scanner.status === 'on' ? '' : t('The scanner is connected first.');
  $('vDel').textContent = t(xs.length > 1 ? 'Remove both pages' : 'Remove');
  $('vRe').classList.toggle('primary', xs.some(x => flawed(x) && (!x.p || x.p.blurred || x.p.covered || x.p.glare)));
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
    d.append(el('strong'), el('span', 'flag'), el('button', '', t('Page is fine')), el('button'));
    d.children[2].onclick = doing(() => isFine(x())); d.children[3].onclick = doing(() => askHide([x()]));
    row.append(d);
  }
  [...row.children].forEach((d, k) => {
    const [name, flag, fine, out] = d.children, x = xs[k];
    name.textContent = !x ? '' : x.no ? t('Page {n}', { n: x.no }) : t('Left out');
    flag.textContent = wrong || trouble(x); flag.hidden = !wrong && !flawed(x); fine.hidden = !x || !flawed(x); out.hidden = !x;
    if (!x) return;
    out.textContent = t(x.p.hidden ? 'Include in export' : 'Leave out of export');
    for (const b of [fine, out]) b.setAttribute('aria-label', b.textContent + t(', ') + name.textContent);
  });
}
function isFine(x) {
  const b = bookId, id = x.s.id; let was;
  return async () => {
    await change(t('No longer marked.'), async () => { ({ was } = await mark(b, { pages: [named(x)], fine: true })); }, async () => { await mark(b, { was }); if (b === bookId) cur = id; }, false, b);
    if (cur === id && !mine().some(flawed)) nextFlag();
    if (keyed) ([...$('vCaps').children].map(d => d.children[2]).find(usable) || wrap).focus({ focusVisible: true });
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
  wrap.classList.toggle('zoomed', Z > 1); const now = Math.round(scale * 100) + '%'; $('vFit').textContent = Z > 1 ? now : t('Fit'); $('vFit').setAttribute('aria-label', Z > 1 ? now + t(', ') + t('Fit to window') : t('Fit to window'));
}
function enlarge(z, x, y) { // around a point that stays where it is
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
const step = d => { const n = S.book.shots[S.book.shots.findIndex(s => s.id === cur) + d]; if (n) { cur = n.id; view(); } };
const nextFlag = () => { const i = at(cur + '/0'), x = [...list.slice(i + 1), ...list.slice(0, i)].find(x => x.s.id !== cur && flawed(x)); if (x) { cur = x.s.id; view(); } };
const compare = () => { // enlarged, it goes on where one looks
  if ($('vCompare').disabled) return;
  const r = wrap.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2, pages = [...sheet.children].filter(g => !g.classList.contains('photo'));
  if (Z > 1 && !photo && pages.length) { const k = Math.max(0, pages.findLastIndex(g => g.getBoundingClientRect().left <= x)), q = pages[k].getBoundingClientRect(); aim(k, (x - q.left) / q.width, (y - q.top) / q.height, 1); }
  photo = !photo; view();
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
    return looks.length && setLooks(b, t(what, { what: name }), { own: looks }, quiet);
  };
};
// What held before comes back as an answer, and is what the next undo or redo sends.
const setLooks = (book, m, looks, quiet) => { const set = async () => { ({ was: looks } = await api(`books/${book}/options`, looks)); }; return change(m, set, set, quiet, book); };
const restyleAll = (what, make) => { const xs = picks().filter(x => x.p); return restyle(xs, count(xs.length), what, true, make); };
const restyleOne = (what, quiet, make) => { const x = part.half && mine().find(x => lies(x) === part.half); return restyle(x ? [x] : mine(), x?.no ? t('page {n}', { n: x.no }) : called(cur), what, quiet, make); };
$('warnGo').onclick = () => toCheck[0] && open(toCheck[0].key);
$('vPrev').onclick = () => step(S.book.options.swapLR ? 1 : -1); $('vNext').onclick = () => step(S.book.options.swapLR ? -1 : 1); $('vClose').onclick = () => $('viewer').close(); $('vFlag').onclick = nextFlag; $('vCompare').onclick = compare;
$('vIn').onclick = () => enlarge(Z * 1.5); $('vOut').onclick = () => enlarge(Z / 1.5); $('vFit').onclick = () => enlarge(1);
$('viewer').onclose = () => {
  looking = false; if (wanted && S.scanner.status === 'on') act(() => target(true))();
  const x = mine()[0]; sheet.replaceChildren(); sheet.dataset.key = '';
  if (x) { focusKey = x.key; grid(); }
  if (x && keyed && opener === $('lastPages') && x.s === newestShot() && usable(opener)) opener.focus({ focusVisible: true });
  else if (x) { const p = tileOf(x.key); p?.focus({ focusVisible: keyed, preventScroll: true }); if (keyed || S.scanner.status !== 'on' || !follow) p?.scrollIntoView({ block: 'nearest' }); }
};
let pan = null;
const shove = (from, dx, dy) => { const two = pair(), { w, h } = look(two.raw, two.pages); aim(from.k, from.u - dx / w, from.v - dy / h, two.pages.length); look(two.raw, two.pages); };
const nudge = (x, y) => { const dx = x * wrap.clientWidth / 8, dy = y * wrap.clientHeight / 8; if (wrap.classList.contains('linked')) shove({ ...eye }, -dx, -dy); else { wrap.scrollLeft += dx; wrap.scrollTop += dy; } };
wrap.onpointerdown = e => { if (e.button) return; pan = { x: e.clientX, y: e.clientY, l: wrap.scrollLeft, t: wrap.scrollTop, eye: { ...eye }, far: false }; wrap.setPointerCapture(e.pointerId); };
wrap.onpointermove = e => { if (!pan) return; const dx = e.clientX - pan.x, dy = e.clientY - pan.y; if (Math.hypot(dx, dy) > 4) pan.far = true; if (pan.far && Z > 1) { wrap.classList.add('drag'); if (wrap.classList.contains('linked')) return shove(pan.eye, dx, dy); wrap.scrollLeft = pan.l - dx; wrap.scrollTop = pan.t - dy; } };
wrap.onpointerup = e => { const p = pan; pan = null; wrap.classList.remove('drag'); if (p && !p.far) enlarge(Z > 1 ? 1 : 2.5, e.clientX, e.clientY); };
wrap.onpointercancel = () => { pan = null; wrap.classList.remove('drag'); };
wrap.addEventListener('wheel', e => { if (!e.ctrlKey && !e.metaKey) { if (wrap.classList.contains('linked')) { e.preventDefault(); shove({ ...eye }, -e.deltaX, -e.deltaY); } return; } e.preventDefault(); enlarge(Z * Math.exp(-e.deltaY / 100), e.clientX, e.clientY); }, { passive: false });
$('vScope').onclick = e => { if (e.target.dataset.v !== undefined) { part.half = e.target.dataset.v; view(); } };
$('vRot').onclick = doing(() => restyleOne('Turned: {what}.', false, quarter));
$('vColor').onclick = doing(e => { const c = e.target.dataset.v; return c && restyleOne('Colors changed: {what}.', true, paint(c)); });
$('lColor').onclick = doing(e => { const c = e.target.dataset.v; return c && restyleAll('Colors changed: {what}.', paint(c)); });
$('lRot').onclick = doing(() => restyleAll('Turned: {what}.', quarter)); $('lOwn').onclick = doing(() => restyleAll('Settings of the book used: {what}.'));
$('vOwn').onclick = doing(() => restyleOne('Settings of the book used: {what}.', false));
const shift = d => doing(() => { const id = cur; return askOrder([id], (_, old) => old.indexOf(still(id)?.id) + d); });
$('vUp').onclick = shift(-1); $('vDown').onclick = shift(1);
$('vDel').onclick = doing(() => { const ids = S.book.shots.map(s => s.id), i = ids.indexOf(cur), run = askRemove([cur]); if (ids.length < 2) return run; const next = heard = cur = ids[i + 1] || ids[i - 1]; view();
  return async () => { await run(); if ($('viewer').open && heard === next) { heard = ''; view(); } }; }); // where one is then is said when the numbers are right
let hadBefore = false, regain = ''; // automatic capture waits while a page is taken again, and until the book is back where it was
// Who wants a photo wants the scanner, too.
const online = async () => {
  if (S.scanner.status === 'on') return true;
  await connect(); await refresh();
  for (let i = 1; S.scanner.status === 'connecting' && i < 1200; i++) { await new Promise(f => setTimeout(f, 100)); if (i % 10 === 0) await refresh(); }
  return S.scanner.status === 'on';
};
// Where the next thing to do is to press Space, that has to take the photo.
const toShutter = () => { if (keyed && S.scanner.status === 'on' && !$('shoot').disabled) $('shoot').focus({ focusVisible: true }); };
const retake = act(async id => { const b = bookId; if (!await online()) return; await landed(); if (b !== bookId) return; hadBefore ||= wanted; regain = added = slot = before = ''; await target(false, id); toShutter(); });
$('vRe').onclick = () => { const id = cur; $('viewer').close(); retake(id); };
// A place that was forgotten: the next photo goes in before this one, and only that one. Whoever
// turned on would otherwise have the rest of the book in the middle.
let before = '', slot = '', added = ''; // what the scanner is told, what is waited for, and what came
const insert = act(async id => { const b = bookId; if (!await online()) return; await landed(); if (b !== bookId) return; hadBefore ||= wanted; regain = added = ''; before = slot = id; follow = false; await target(false); toShutter(); });
$('vIns').onclick = () => { const id = cur; $('viewer').close(); insert(id); };
$('another').onclick = () => { const s = S.book.shots, id = s[s.findIndex(x => x.id === added) + 1]?.id; hadBefore ||= !!regain; if (id) insert(id); };
const over = act(async () => { // cancelled, or done
  if (S.scanner.taking) { await landed(); await refresh(); } // that photo was still for it
  if (S.scanner.retake || slot) tell(t('Cancelled.'));
  const on = hadBefore || !!regain, end = !S.scanner.retake && !!(slot || added); hadBefore = false; regain = added = slot = before = '';
  await target(on); if (end && !narrow.matches) toEnd();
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
  const m = !on ? '' : wrong ? say(c.error) + (c.unsaved ? t(' ') + t('{n} {n|photo waits|photos wait} in memory until this is mended.', { n: c.unsaved }) : '') + (c.dropped ? t(' ') + t('{n} {n|photo|photos} found no room and must be taken again.', { n: c.dropped }) : '')
    : armed ? t('Retaking {what}. Open the book at this place, then press Space.', { what: called(armed) })
    : ahead ? t('The next photo goes in before {what}. Open the book at the place that is missing, then press Space.', { what: called(ahead.id) })
    : added ? t('Put in: {what}.', { what: called(added) }) + t(' ') + (back || t('The next photo goes to the end of the book.'))
    : regain ? (has(regain) ? t('Retaken: {what}.', { what: called(regain) }) + t(' ') : '') + back : '';
  // What was captured has been said already.
  if ($('armedMsg').textContent !== m) { $('armedMsg').textContent = m; if (stage.hidden) tell(wrong || waits ? m : back); }
  const place = $('armed').hidden || wrong ? [] : list.filter(x => x.s.id === (armed || ahead?.id || added || regain)), pics = place.map(x => x.p && url(x, 'thumb') || `/raw/${b.id}/${x.s.id}`);
  if ($('armedPics').dataset.now !== pics.join()) { $('armedPics').dataset.now = pics.join(); $('armedPics').replaceChildren(...(place.length && rtl(place[0].s) ? [...pics].reverse() : pics).map(u => { const i = el('img'); i.alt = ''; i.src = u; return i; })); }
  if (!asking && stage.hidden && !looking) wanted = c.auto;
  $('auto').checked = c.auto; $('auto').disabled = !on || !!waits; $('view').classList.toggle('auto', on && c.auto);
  $('shoot').disabled = !on; $('shoot').title = on ? '' : t('The scanner is not connected.'); $('sShoot').disabled = !on;
  $('shootName').textContent = t(armed ? 'Retake' : c.auto ? 'Capture now' : 'Capture');
  if (c.taking) { begun = true; overlay(t('Hold still…'), 'hold', 15000); } else if ($('shot').className === 'hold' && begun) $('shot').hidden = true;
  // Where nothing happens although pages are to be taken by themselves, say what to do.
  const lull = on && c.auto && stage.hidden && !c.taking ? `${b?.id} ${newest}` : '';
  if (lull !== waiting) { waiting = lull; clearTimeout(lulled); if ($('shot').className === 'lull') $('shot').hidden = true; if (lull) lulled = setTimeout(() => { if (waiting) overlay(t('Waiting for the page to be turned. If this one is still missing, press Space.'), 'lull', 0); }, 9000); }
  if (frames && !begun && !greeted) { greeted = true; overlay(t(c.auto ? 'Ready. Turn a page.' : 'Ready. Press Space.'), 'ready', 6000); }
  $('total').textContent = b ? count(total) : '';
  if (begun) asked = false;
  // Another window may have the scanner work for another book.
  const other = on && c.book && c.book !== b?.id && S.books.find(x => x.id === c.book);
  $('target').hidden = !b || !wrong && !$('armed').hidden; $('target').classList.toggle('ask', asked); $('freshBook').hidden = !list.length;
  $('targetMsg').textContent = !b ? '' : other ? t('New pages go to “{book}”.', { book: other.title }) : asked ? t('New pages are added to “{book}”, which has {n} already.', { book: b.title, n: count(total) }) : t('New pages go to “{book}”.', { book: b.title });
  $('light').textContent = c.light > 0 ? '+' + c.light : String(c.light).replace('-', '−');
  $('dim').disabled = !on || c.light <= -5; $('lit').disabled = !on || c.light >= 5;
  $('unplug').textContent = t(on ? 'Disconnect' : 'Close'); $('unplug').disabled = c.status === 'connecting';
}
// The capture taken last, which is not the last one of the book after a retake. Its place stays
// the same while it is worked on, so that nothing below jumps.
const newestShot = () => S.book?.shots.find(s => s.id === newest) || S.book?.shots.find(s => s.id === instead) || S.book?.shots.at(-1);
function lastPane() {
  const s = newestShot(), box = $('lastPages'); $('last').hidden = !s || $('scan').hidden; if (!s) return;
  const xs = list.filter(x => x.s === s), fail = s.status === 'error', busy = !fail && s.made < 0, bad = xs.filter(flawed), again = s.id === newest && !!instead;
  $('lastName').textContent = t(again ? 'Retaken' : s.id === newest || s.id === instead ? 'Last capture' : 'End of the book') + t(': ') + (busy ? t('In progress…') : fail ? t('Failed') : called(s.id));
  // Two lines at most, else it moves the buttons below; all of it is in the viewer.
  $('lastNote').title = $('lastNote').textContent = fail ? trouble(xs[0]) : bad.length ? `${t('Page {n}', { n: span(bad.map(x => x.no)) })}${t(': ')}${flaw(bad)}` : '';
  $('lastRe').disabled = S.scanner.status !== 'on' || S.scanner.retake === s.id;
  box.classList.toggle('busy', busy || s.status === 'queued'); 
  box.onclick = () => open(s.id);
  if (busy) return;
  const seen = rtl(s) ? [...xs].reverse() : xs, src = fail ? [`/raw/${bookId}/${s.id}`] : seen.map(x => url(x, 'full'));
  if (box.dataset.key !== src.join()) { box.dataset.key = src.join(); box.replaceChildren(...src.map(u => { const i = el('img'); i.alt = ''; i.src = u; return i; })); }
  [...box.children].forEach((i, k) => i.classList.toggle('bad', fail || flawed(seen[k])));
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
  const now = Math.round(V.z * 100) + '%'; $('sZoom').textContent = now; $('sZoom').setAttribute('aria-label', now + word('Fit to window'));
}
const mid = e => { const r = stage.getBoundingClientRect(); return [e.clientX - r.left - r.width / 2, e.clientY - r.top - r.height / 2]; };
function zoom(k, x = 0, y = 0) { // around a point that stays where it is
  const z = Math.max(1, Math.min(8, V.z * k)); k = z / V.z;
  V.x = x - (x - V.x) * k; V.y = y - (y - V.y) * k; V.z = z; fit();
}
const slide = (x, y) => { V.x += x * stage.clientWidth / 8; V.y += y * stage.clientHeight / 8; fit(); };
function turn() { V.a = (V.a + 90) % 360; keep('turn', String(V.a)); [V.x, V.y] = [-V.y, V.x]; fit(); }
function freeze(on) { frozen = on; $('sFreeze').setAttribute('aria-pressed', on); $('sHold').hidden = !on; }
function draw(c) {
  pen = c; stage.classList.toggle('pen', !!c); $('sPen').setAttribute('aria-pressed', !!c); $('sInks').hidden = !c;
  for (const b of $('sInks').querySelectorAll('[data-ink]')) b.setAttribute('aria-pressed', b.dataset.ink === c);
}
function wake() { stage.classList.remove('idle'); clearTimeout(idle); idle = setTimeout(() => { if (!keyed || !stage.contains(document.activeElement)) stage.classList.add('idle'); }, 3000); }
const behind = on => { for (const e of document.querySelectorAll('header,main')) e.inert = on; };
$('project').onclick = act(async () => {
  V.z = 1; V.x = V.y = 0; shape = '';
  $('sImg').src = ''; stage.hidden = false; seat(); behind(true); wake(); $('sFreeze').focus({ focusVisible: keyed });
  looking = true; await target(wanted, S.scanner.retake); // moving things under the camera must not fill the book
});
function leave() {
  if (document.fullscreenElement) document.exitFullscreen();
  stage.hidden = true; behind(false); freeze(false); draw(''); $('sInk').replaceChildren(); seat(); $('project').focus();
  looking = false; act(() => target(wanted, S.scanner.retake))();
}
const full = () => { if (document.fullscreenElement) document.exitFullscreen(); else stage.requestFullscreen?.().catch(() => toast(t('This window has no full-screen mode of its own. Please use the green button at its top left.'))); };
$('sRot').onclick = turn; $('sIn').onclick = () => zoom(1.25); $('sOut').onclick = () => zoom(.8); $('sZoom').onclick = () => { V.z = 1; fit(); };
$('sFreeze').onclick = () => freeze(!frozen); $('sPen').onclick = () => draw(pen ? '' : '#e5281f'); $('sFull').onclick = full; $('sClose').onclick = leave;
// Whoever comes to the front has the scanner.
addEventListener('focus', () => { if (S && bookId && S.scanner.status === 'on' && S.scanner.book !== bookId && !asking) act(() => target(wanted))(); });
// What is on the screen is what is kept, so a frozen picture goes on first.
$('sShoot').onclick = act(async () => { freeze(false); toast(t('Hold still…')); await api('scanner/shoot', { book: bookId, replace: S.scanner.retake }); });
$('sUndo').onclick = () => $('sInk').lastChild?.remove(); $('sClear').onclick = () => $('sInk').replaceChildren();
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
new ResizeObserver(() => fit()).observe(stage);

// Small panels under their button
function panel(btn, box) {
  box.tabIndex = -1;
  const shut = back => { if (box.hidden) return; box.hidden = true; btn.setAttribute('aria-expanded', false); removeEventListener('pointerdown', out, true); if (back) btn.focus(); };
  const out = e => { if (!box.contains(e.target) && !btn.contains(e.target)) shut(); };
  btn.onclick = () => {
    if (!box.hidden) return shut();
    box.hidden = false; btn.setAttribute('aria-expanded', true); hush();
    const r = btn.getBoundingClientRect(), h = box.offsetHeight, y = r.bottom + 6 + h > innerHeight - 10 && r.top > h + 16 ? r.top - 6 - h : r.bottom + 6; box.style.top = Math.max(10, Math.min(y, innerHeight - h - 10)) + 'px'; box.style.left = Math.max(10, Math.min(r.left, innerWidth - box.offsetWidth - 10)) + 'px';
    addEventListener('pointerdown', out, true); keyed ? box.querySelector('button,input,select').focus({ focusVisible: true }) : box.focus({ focusVisible: false });
  };
  box.onkeydown = e => { // Tab leads out of it at either end
    const all = [...box.querySelectorAll('button:not(:disabled),input,select,summary')];
    if (e.key === 'Escape' || e.key === 'Tab' && e.target === (e.shiftKey ? all[0] : all.at(-1))) { e.stopPropagation(); e.preventDefault(); shut(true); }
  };
  box.addEventListener('focusout', e => { const to = e.relatedTarget; if (to && !box.contains(to) && to !== btn) shut(); });
}
panel($('optsBtn'), $('opts')); panel($('gear'), $('prefs')); panel($('pLook'), $('looks'));
const setOpt = ch => {
  const b = bookId;
  return () => { if (b !== bookId) return; const o = { ...S.book.options }; ch(o); if (JSON.stringify(o) !== JSON.stringify(S.book.options)) return setLooks(b, t('Book settings changed.'), { options: o }, true); };
};
for (const s of all('#opts .seg')) s.onclick = doing(e => e.target.dataset.v && setOpt(o => o[s.dataset.key] = e.target.dataset.v));
for (const i of all('[data-opt]')) i.onchange = () => { const on = i.checked; doing(() => setOpt(o => o[i.dataset.opt] = on))(); };
$('rot').onclick = doing(() => setOpt(o => o.rotate = (o.rotate + 90) % 360));
$('sound').checked = kept.sound !== 'off'; $('sound').onchange = e => { keep('sound', e.target.checked ? 'on' : 'off'); sound(true); };
for (const [k, name] of Object.entries(LANGS)) { const o = el('option', '', name); o.value = k; $('lang').append(o); }
$('lang').value = lang; $('lang').onchange = async e => { await keep('lang', e.target.value); sessionStorage.setItem('lang', 'new'); location.reload(); };
if (sessionStorage.getItem('lang')) { sessionStorage.removeItem('lang'); $('gear').focus({ focusVisible: true }); tell(`${t('Language')}${t(': ')}${LANGS[lang]}`); } // whoever chose it goes on from there
const arrows = '← → ↑ ↓', shift1 = mac ? '⇧' : 'Shift+', ctrl = mac ? '⌘' : 'Ctrl+', enlarging = ['+ − 0', t('Larger, smaller, fit')];
for (const [name, keys] of [
  [t('Capture'), [[t('Space'), t('Take a photo')], ['R', t('Take the last pages again, or those reached with the arrows')], ['Esc', t('Cancel, or go back to capturing')], [`${ctrl}Z  ${shift1}${ctrl}Z`, t('Undo, redo')]]],
  [t('Pages'), [[arrows, t('Go to another page')], ['Enter', t('Look at it')], [t('Space'), t('Select it')], [`${shift1}${arrows}`, t('Select everything in between')], [`${ctrl}A`, t('Select all')], ['Delete', t('Remove what is selected')]]],
  [t('Looking at pages'), [['← →', t('Other pages')], enlarging, [arrows, t('Move the enlarged picture')], ['N  C  R', t('Next to check, compare, retake')], ['Delete', t('Remove these pages')]]],
  [t('Projector'), [[t('Space'), t('Freeze')], ['R  P  F', t('Turn, pen, full screen')], enlarging, [arrows, t('Move the picture')], ['Esc', t('End projection')]]],
]) $('keyList').append(el('h3', '', name), ...keys.map(([k, what]) => { const l = el('div', 'row'); l.append(el('kbd', '', k), el('span', '', what)); return l; }));

// Books
// Space writes into the title now. Whoever looks at the book has to hear that no photo is taken.
let fresh = false; // a title nobody has given yet is replaced as a whole
$('title').onclick = () => { if (fresh) $('title').select(); fresh = false; };
$('title').onfocus = () => { fresh = /^\d{4}-\d\d-\d\d \d\d:\d\d$/.test($('title').value); if (fresh && keyed) $('title').select(); if (S.scanner.status === 'on') overlay(t('You are typing the title. Press Enter to go back to capturing.'), 'typing', 0); };
$('title').onblur = () => { if ($('shot').className === 'typing') $('shot').hidden = true; };
const rename = (book, title) => inTurn(async () => { // from the list of books, it can be undone wherever one is
  const old = S.books.find(b => b.id === book)?.title, put = title => async () => { await api(`books/${book}/title`, { title }); await refresh(); if ($('books').open) bookList(); };
  if (title !== old) await change(t('Renamed to “{book}”.', { book: title }), put(title), put(old), true, book === bookId ? book : '');
});
$('title').onchange = act(async e => { const v = e.target.value.trim(); if (v) await rename(bookId, v); else e.target.value = S.book.title; });
$('title').onkeydown = e => { if (e.key === 'Escape') e.target.value = S.book.title; else if (e.key !== 'Enter' || e.isComposing) return; e.preventDefault(); /* else the key presses what gets the focus now */ e.target.blur(); if (S.scanner.status === 'on') $('shoot').focus({ focusVisible: keyed }); else if (list.length) focusTile(); };
async function openBook(id) { settle(); hush(); bookId = id; clear(); keep('book', id); $('books').close(); await target(wanted); await refresh(); if (S.book) tell(S.book.title + t(', ') + count(total), 'book'); }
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
  if (b.cover) i.src = `/page/${b.cover}/tile`; else i.style.visibility = 'hidden';
  d.append(el('b', '', b.title), el('span', 'dim small', `${count(b.pages)} · ${new Date(b.created).toLocaleDateString(lang, { dateStyle: 'medium' })}`));
  k.append(i, d); if (b.id === bookId) { k.append(icon('check')); k.setAttribute('aria-current', true); }
  k.onclick = doing(run); l.append(k); return l;
}
const backAgain = title => t('Put back: {what}.', { what: t('“{book}”', { book: title }) });
function bookList() {
  renew($('bookList'), [...S.books.map(b => {
    const l = bookRow(b, () => () => openBook(b.id)), m = el('button', 'icon'); m.append(icon('more')); m.setAttribute('aria-label', t('More for “{book}”', { book: b.title })); m.setAttribute('aria-expanded', false);
    m.onclick = () => {
      const had = l.querySelector('.acts'); all('.acts').forEach(a => a.remove()); all('#bookList [aria-expanded]').forEach(x => x.setAttribute('aria-expanded', false)); if (had) return;
      const f = el('form', 'acts'), i = el('input'), ok = el('button', '', t('Rename')), show = el('button', '', t('Show folder')), bin = el('button', '', t('Move to Trash'));
      i.value = b.title; i.setAttribute('aria-label', t('Title of the book')); show.type = bin.type = 'button'; m.setAttribute('aria-expanded', true);
      f.onsubmit = act(async e => { e.preventDefault(); if (!i.value.trim()) { i.value = b.title; return i.select(); } await rename(b.id, i.value.trim()); });
      show.onclick = act(() => api(`books/${b.id}/folder`, {}));
      bin.onclick = doing(() => async () => {
        const was = b.id === bookId, show = () => { if ($('books').open) bookList(); };
        await change(t('“{book}” goes to the Trash when Flatspread is closed.', { book: b.title }), async () => { await api(`books/${b.id}/trash`, {}); await refresh(); show(); }, async () => { await api(`books/${b.id}/untrash`, {}); if (was) await openBook(b.id); else await refresh(); show(); }, false, '', () => backAgain(b.title));
        undone.at(-1).bin = b.id;
      });
      f.append(i, ok, show, bin); l.append(f); i.select();
    };
    l.append(m); return l;
  }), ...S.binned.map(b => {
    const l = el('li', 'note'), k = el('button', '', t('Put back')); l.append(el('span', 'grow', t('“{book}” goes to the Trash when Flatspread is closed.', { book: b.title })), k); k.setAttribute('aria-label', t('Put back') + t(', ') + b.title);
    k.onclick = doing(() => async () => { const u = undone.findLast(u => u.bin === b.id); if (u) return undo(u); await api(`books/${b.id}/untrash`, {}); await refresh(); bookList(); toast(backAgain(b.title)); }); return l;
  }), ...S.broken.map(id => {
    const l = el('li', 'note'), b = el('button', '', t('Rebuild')); l.append(el('span', 'grow', t('The data file of “{book}” cannot be read. The photos are still there, and the book can be made again from them.', { book: id })), b);
    b.onclick = act(async () => { await api(`books/${id}/rescue`, {}); await refresh(); bookList(); }); return l;
  })], '.icon,button:not(.open)');
  $('booksName').textContent = t(S.books.length ? 'Books' : 'New book');
}
$('booksBtn').onclick = () => { bookList(); modal($('books')); $('newTitle').focus(); };
$('newBook').onsubmit = doing(e => { e.preventDefault(); const v = $('newTitle').value; $('newTitle').value = ''; return () => newBook(v); });
for (const d of ['books', 'gone', 'mover', 'exporter']) { let out = false; const off = e => { const r = $(d).getBoundingClientRect(); return e.target === $(d) && (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom); }; $(d).onpointerdown = e => { out = off(e); }; $(d).onclick = e => { if (out && off(e)) $(d).close(); out = false; }; $(d).querySelector('.shut').onclick = () => $(d).close(); }
function steps(on) {
  const e = $('empty'), none = !list.length; e.hidden = !none; if (!none) { e.dataset.now = ''; return; }
  const link = S.scanner.status, now = [bookId, link, S.books.length].join(); if (e.dataset.now === now) return;
  e.dataset.now = now;
  const li = (done, m, b) => { const l = el('li', done ? 'did' : ''); l.append(el('span', '', m)); if (b) l.append(b); return l; };
  const go = el('button', 'primary', t(link === 'connecting' ? 'Connecting…' : 'Connect scanner')); go.disabled = link === 'connecting'; go.onclick = join;
  const ol = el('ol'); ol.append(li(on, t('Switch the scanner on and plug in its USB cable.')), li(on, t(on ? 'The scanner is connected.' : 'Connect it to this app.'), !on && go), li(false, t('Open the book flat under it and press Space.')));
  e.replaceChildren(el('h2', '', t(bookId ? 'This book is still empty' : S.books.length ? 'No book open' : 'Scan your first book')), ol, el('p', 'dim', t('You can also drop photos here.')));
}

// Export. It runs in the app; the dialog and the button only show how far it is.
let job = false, doubtful = [], saidAt = 0; // when it was last said how far it is
// What is wrong with the pages that would go into the file
function exportNote() {
  const some = $('exWhich').querySelector('[value=picked]').checked;
  doubtful = toCheck.filter(x => !some || sel.has(x.key)); const lost = doubtful.filter(x => !x.p).length, n = doubtful.length - lost;
  $('exNote').hidden = !doubtful.length && !S.reading; $('exCheck').hidden = !doubtful.length;
  $('exWarn').textContent = [lost && t('{n} {n|photo|photos} failed. The pages will be missing.', { n: lost }), n && t('{n} {n|page still has|pages still have} a warning.', { n }), S.reading && t('Page numbers are still being checked, {n} {n|page|pages} to go.', { n: S.reading })].filter(Boolean).join('\n');
}
$('exWhich').onchange = exportNote;
function exportPanel(some) {
  const p = wantedPages(), n = p.length, busy = job || !!S.exporting;
  $('exBusy').hidden = !busy; if (busy) $('exportForm').hidden = $('exDone').hidden = true;
  else {
    $('exportForm').hidden = false; $('exDone').hidden = true;
    const less = xs => { const n = xs.filter(x => x.p?.hidden).length; return n ? t(' ({n} more left out of the export)', { n }) : ''; };
    $('exAll').textContent = t('Whole book, {what}', { what: count(total) }) + less(list); $('exPicked').textContent = n ? t('Only the selected {what}', { what: count(n) }) + less(picks()) : t('Only selected pages (none are selected)');
    const [whole, few] = $('exWhich').querySelectorAll('input'); few.disabled = !n; whole.disabled = !total; (n && some !== false ? few : whole).checked = true;
    $('exName').placeholder = S.book.title; $('exWrong').hidden = true; exportNote();
  }
  $('exportName').textContent = t('Export');
  if (!$('exporter').open) modal($('exporter'));
  if (busy) progress(); else $('exGo').focus({ focusVisible: keyed });
}
function progress() {
  const p = S.exporting, reading = p && p.read < p.of;
  if (!p) { if (!job && !$('exBusy').hidden) $('exporter').open ? exportPanel() : $('exBusy').hidden = true; return; }
  $('exWhat').textContent = t(reading ? 'Reading text, {i} of {n}' : 'Writing pages, {i} of {n}', { i: reading ? p.read : p.written, n: p.of });
  $('exBar').max = p.of; $('exBar').value = reading ? p.read : p.written;
  if ($('exporter').open && Date.now() - saidAt > 10000) { saidAt = Date.now(); tell($('exWhat').textContent, 'export'); }
}
$('export').onclick = () => exportPanel();
$('exCheck').onclick = () => { $('exporter').close(); if (doubtful[0]) open(doubtful[0].key); };
$('exStop').onclick = act(() => api('exporting/stop', {}));
$('exportForm').onsubmit = async e => {
  e.preventDefault();
  const f = new FormData(e.target), some = f.get('which') === 'picked', id = bookId, body = { small: f.get('file') === 'small', pictures: f.get('file') === 'pictures', name: f.get('name').trim(), ...(some && { pages: wantedPages().map(x => x.key) }) };
  job = true; $('exportForm').hidden = true; $('exBusy').hidden = false; $('exWhat').textContent = t('Preparing {what}…', { what: count(some ? body.pages.length : total) }); $('exBar').removeAttribute('value');
  $('exWhat').focus({ focusVisible: false }); tell($('exWhat').textContent); saidAt = Date.now(); // not on Cancel, which a second Enter would press
  try {
    const r = await api(`books/${id}/export`, body), name = r.path.split(/[\\/]/).pop();
    $('exFile').textContent = body.pictures ? t('Folder “{name}”', { name }) : name;
    $('exPlace').textContent = r.path.slice(0, -name.length - 1).replace(/^\/(Users|home)\/[^/]+/, '~');
    $('exFacts').textContent = [count(r.pages), r.bytes < 1e6 ? Math.ceil(r.bytes / 1e3) + ' KB' : (r.bytes / 1e6).toFixed(r.bytes < 1e8 ? 1 : 0) + ' MB', r.read === r.pages && t('text can be searched and copied')].filter(Boolean).join(' · ');
    const bad = [r.failed && t('{n} {n|photo|photos} failed and {n|is|are} not included.', { n: r.failed }), !body.pictures && r.read < r.pages && t('{n} {n|page has|pages have} no searchable text.', { n: r.pages - r.read })].filter(Boolean);
    $('exBad').hidden = !bad.length; $('exBad').textContent = bad.join(t(' '));
    $('exBusy').hidden = true; $('exDone').hidden = false; $('exportName').textContent = t('Exported'); $('exOpen').focus({ focusVisible: keyed });
    if ($('exporter').open) tell([t('Exported: {file}', { file: name }), $('exFacts').textContent, $('exBad').textContent].filter(Boolean).join(t(', '))); else toast(t('Exported: {file}', { file: name }), () => api('exported/show', {}), $('exShow').textContent);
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
async function toJpeg(f) {
  if (f.type === 'image/jpeg') return f;
  const b = await createImageBitmap(f), c = Object.assign(document.createElement('canvas'), { width: b.width, height: b.height }), g = c.getContext('2d');
  g.fillStyle = '#fff'; g.fillRect(0, 0, b.width, b.height); g.drawImage(b, 0, 0); b.close();
  const j = await new Promise(f => c.toBlob(f, 'image/jpeg', .95)); if (!j) throw Error('jpeg'); return j;
}
async function importFiles(all) {
  const fs = [...all].filter(isPhoto).sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true })), other = all.length - fs.length;
  if (!fs.length) return toast(t('Only photos can be imported.'));
  if (!bookId) await inTurn(() => newBook(''));
  const id = bookId, wrong = [], ids = [], into = slot; importing = true;
  for (const [i, f] of fs.entries()) {
    if (fs.length > 1) toast(t('Importing {i} of {n}', { i: i + 1, n: fs.length }), null, '', 'import');
    try { const r = await fetch(`/api/books/${id}/import${into && '?before=' + into}`, { method: 'POST', body: await toJpeg(f).catch(() => { throw Error('jpeg'); }) }); const j = await r.json(); if (!r.ok) throw Error(j.error); ids.push(j.id); brought.set(j.id, f.name); } catch (e) { wrong.push(`${f.name}${t(': ')}${say(e.message)}`); }
  }
  await refresh().catch(() => {});
  importing = false;
  if (into && ids.length && bookId === id) { slot = before = ''; if (hadBefore) regain = ids.at(-1); hadBefore = false; await target(false); added = ids.at(-1); /* as long as the scanner waits, it would be forgotten */ await refresh(); if (!narrow.matches) cards.get(ids[0])?.scrollIntoView({ block: 'nearest' }); }
  const more = wrong.length > 3 ? [...wrong.slice(0, 3), t('and {n} more', { n: wrong.length - 3 })] : wrong;
  const m = t('Imported {n} {n|photo|photos}.', { n: ids.length }), u = ids.length && undoable(m, () => remove(id, ids, true), () => restore(id, ids), id);
  summed = bad => [ids.length > bad ? t('Imported {n} {n|photo|photos}.', { n: ids.length - bad }) : '', other && t('{n} {n|file is no photo and was|files are no photos and were} skipped.', { n: other }), ...more].filter(Boolean).join('\n');
  offer(ids.length ? summed(0) : [m, summed(0)].filter(Boolean).join('\n'), u);
  judged();
}
$('importBtn').onclick = () => $('file').click();
$('file').onchange = act(async e => { const fs = [...e.target.files]; e.target.value = ''; await importFiles(fs); });

// What the first half of a double click does changes what is there. The second half must not do
// something to what comes in its place, nor the same to the next one, except where one presses
// repeatedly.
const often = '#vPrev,#vNext,#vIn,#vOut,#vRot,#vUp,#vDown,#lRot,#rot,#dim,#lit,#sRot,#sIn,#sOut,#sUndo,.seg button,.icon[aria-expanded]';
let press1 = { t: -1e9 }, second = false;
const button = e => e.target.closest?.('button,.pg') || null;
addEventListener('pointerdown', e => {
  const b = button(e), p = press1; second = e.timeStamp - p.t < 400 && Math.hypot(e.clientX - p.x, e.clientY - p.y) < 8 && (b !== p.b || !!b?.matches(`button:not(${often})`));
  if (second) e.stopImmediatePropagation(); else press1 = { t: e.timeStamp, x: e.clientX, y: e.clientY, b };
}, true);
addEventListener('click', e => { if (second && e.detail) { e.preventDefault(); e.stopImmediatePropagation(); } second = false; }, true);
addEventListener('keydown', () => { press1 = { t: -1e9 }; }, true); // with a key in between it is none
addEventListener('keydown', e => { if (e.repeat && e.key === 'Enter' && e.target.matches?.(`button:not(${often})`)) e.preventDefault(); }, true); // the same with a key held down

// Whether the focus is where it is because somebody put it there, or came along with the mouse.
// A screen reader moves it and presses without any key or mouse that the page could see.
let keyed = true, struck = -1e9;
for (const b of all('.icon[aria-label],#size')) b.title = b.getAttribute('aria-label');
addEventListener('pointerdown', () => { keyed = joining = false; }, true);
addEventListener('keydown', e => { struck = e.timeStamp; if (e.key === 'Tab') { keyed = true; joining = false; } }, true);
addEventListener('keyup', e => { struck = e.timeStamp; }, true);
addEventListener('click', e => { if (e.isTrusted && !e.detail && e.timeStamp - struck > 100) keyed = true; }, true);
// When a control goes away or is switched off while it has the focus, that would fall back to the
// top of the page. The control beside it takes it.
const HEIR = { disarm: 'shoot', another: 'shoot', freshBook: 'shoot', goneBtn: 'optsBtn' };
const usable = e => e.isConnected && !e.disabled && e.getClientRects().length > 0 && !e.closest('[inert]');
let last = null, beside = [], due = false;
addEventListener('focusin', e => {
  last = e.target; const near = box => { const l = [...box.querySelectorAll('button,input,select,[tabindex="0"]')].filter(x => x === last || x.id !== 'undo'), // one does not want to undo by the next key
     i = l.indexOf(last); return l.map((x, k) => [Math.abs(k - i) * 2 + (k > i), x]).sort((a, b) => a[0] - b[0]).map(x => x[1]); };
  // Of the buttons below a page, the next one would do something else with it.
  beside = last.matches('.pg') ? [] : last.closest('#vCaps') ? [wrap] : [...near(last.parentElement), ...near(last.closest('dialog,.pop,#stage,section,header') || document.body)];
});
function mend() {
  due = false; const now = document.activeElement; if (!keyed || !last || now && now !== document.body && usable(now)) return;
  const box = all('dialog[open]').at(-1), page = !box && (last.matches('.pg') || $('picked').hidden && ($('picked').contains(last) || $('looks').contains(last))), to = [last, !page && $(HEIR[last.id]), ...page ? [] : beside, last.closest('#scan') && $('connect')].find(e => e && e !== document.body && usable(e) && (!box || box.contains(e)));
  if (to) to.focus({ focusVisible: true, preventScroll: true }); else if (box) box.querySelector('button:not(:disabled)')?.focus({ focusVisible: true }); else if (list.length && stage.hidden) focusTile(); else (stage.hidden ? $('booksBtn') : $('sClose')).focus({ focusVisible: true });
}
new MutationObserver(() => { if (!due) { due = true; requestAnimationFrame(mend); } }).observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['hidden', 'disabled', 'open'] });
// The menu of the program, which has the keys where the page does not take them
function fromMenu(forth) {
  if (document.activeElement.matches('input')) document.execCommand(forth ? 'redo' : 'undo');
  else if (!stage.hidden) { if (!forth) $('sUndo').click(); }
  else if (!document.querySelector('dialog[open]:not(#viewer)')) (forth ? takeForth : takeBack)();
}
addEventListener('keydown', e => {
  if (!stage.hidden) {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const k = { r: turn, f: full, p: () => $('sPen').click(), ' ': () => freeze(!frozen), '+': () => zoom(1.25), '=': () => zoom(1.25), '-': () => zoom(.8), 0: () => $('sZoom').click(), arrowleft: () => slide(1, 0), arrowright: () => slide(-1, 0), arrowup: () => slide(0, 1), arrowdown: () => slide(0, -1), Escape: () => document.fullscreenElement || leave() }[e.key.toLowerCase().replace('escape', 'Escape')];
    wake();
    if (k && (!e.repeat || /^Arrow/.test(e.key)) && !(e.key === ' ' && keyed && document.activeElement.matches('#sBar *'))) { e.preventDefault(); k(); }
    return;
  }
  if (e.target.matches('input:not([type]),input[type=text],select,textarea')) return;
  const z = e.key.toLowerCase(), forth = z === 'z' && e.shiftKey || z === 'y' && e.ctrlKey && !mac;
  if ((e.metaKey || e.ctrlKey) && !e.altKey && (z === 'z' || forth) && !document.querySelector('dialog[open]:not(#viewer)')) { e.preventDefault(); if (!e.repeat) (forth ? takeForth : takeBack)(); return; }
  // Space works the control that the keyboard has reached; else it is the shutter.
  const held = keyed && e.target.matches('button,input');
  if ($('viewer').open) {
    const back = S.book.options.swapLR ? -1 : 1;
    const k = e.metaKey || e.ctrlKey || e.altKey || e.key === ' ' && held ? null : { arrowleft: () => Z > 1 ? nudge(-1, 0) : step(-back), arrowright: () => Z > 1 ? nudge(1, 0) : step(back), ...Z > 1 && { arrowup: () => nudge(0, -1), arrowdown: () => nudge(0, 1) }, pageup: () => step(-1), pagedown: () => step(1), ' ': () => step(1), n: nextFlag, c: compare, r: () => $('vRe').click(), '+': () => enlarge(Z * 1.5), '=': () => enlarge(Z * 1.5), '-': () => enlarge(Z / 1.5), 0: () => enlarge(1), delete: () => e.repeat || $('vDel').click(), backspace: () => e.repeat || $('vDel').click() }[e.key.toLowerCase()];
    if (k) { e.preventDefault(); k(); }
    return;
  }
  if (document.querySelector('dialog[open]')) return;
  if ((e.metaKey || e.ctrlKey) && e.key === 'a' && list.length) { e.preventDefault(); chooseAll(); }
  if (e.key === 'Escape') { if (sel.size || picking) clear(); else if (S.scanner.status === 'on' && (S.scanner.retake || slot || added && !regain)) over(); else toShutter(); }
  if ((e.key === 'Delete' || e.key === 'Backspace') && sel.size && !e.repeat) $('pDel').click();
  if (e.code === 'Space' && !held) { e.preventDefault(); if (!$('scan').hidden && !e.repeat) $('shoot').disabled ? sound(false) : shoot(); }
  // With a page reached by the keys, that is the one meant.
  if (z === 'r' && !e.metaKey && !e.ctrlKey && !e.altKey && !e.repeat && !S.scanner.retake) { const p = keyed && e.target.closest?.('.pg'); if (p) retake(p.dataset.key.split('/')[0]); else if (!$('last').hidden && !$('lastRe').disabled) $('lastRe').click(); }
});
const es = new EventSource('/api/events'); es.onmessage = poke; es.onerror = () => setTimeout(poke, 1500);
refresh().then(() => { if (S.scanner.book === bookId) before = slot = S.scanner.before; return bookId ? target(wanted) : S.books.length && openBook(S.books[0].id); }).catch(e => toast(e.message));
