//! Finds pages that were skipped or taken twice, by the numbers printed on them.

use crate::text::Line;

/// What the printed numbers say about the way from one page to the next.
#[derive(Debug, PartialEq)]
pub struct Gap {
    pub at: usize, // the page after it, counting from 0
    pub from: i64, // the last number before it
    pub to: i64,   // the number on that page
    /// Every place in between where the numbers do not go on, pages left out included. So it is known
    /// again whichever of the pages beside it are left out. Each comes with the page it leads to: the
    /// same two numbers may meet at another place, and that is another gap.
    pub steps: Vec<(usize, String)>,
}

impl Gap {
    /// Whether somebody has looked at all of it before
    pub fn fine(&self, known: impl Fn(usize, &str) -> bool) -> bool {
        self.steps.iter().all(|(at, step)| known(*at, step))
    }
}

/// Numbers in the head or the foot of a page, one of which may be its own. Of a page that was
/// `turned`, for a table that lies on its side, any edge may be the foot.
pub fn printed(lines: &[Line], (w, h): (f64, f64), turned: bool) -> Vec<i64> {
    let mut out = Vec::new();
    let outside = |v: f64, long: f64| v < 0.11 * long || v > 0.89 * long;
    for l in lines.iter().filter(|l| outside(l.y, h) || turned && outside(l.x, w)) {
        let t = l.text.trim_matches(|c: char| !c.is_alphanumeric());
        // One digit alone is taller than wide, and may pass for a line that runs down.
        if !turned && l.dy.abs() > 0.3 && t.chars().count() > 1 {
            continue;
        }
        let digits = |c: &char| c.is_ascii_digit();
        let first: String = t.chars().take_while(digits).collect();
        let last: String = t.chars().rev().take_while(digits).collect::<Vec<_>>().into_iter().rev().collect();
        // A number that runs into a word is not one of a page.
        let apart = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        let ends = [(apart(t[first.len()..].chars().next()), &first), (apart(t[..t.len() - last.len()].chars().last()), &last)];
        out.extend(ends.into_iter().filter(|(apart, d)| *apart && (1..=4).contains(&d.len())).filter_map(|(_, d)| d.parse::<i64>().ok()));
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Which of the numbers seen on each page is its own, and where these do not go on as they should.
///
/// Pages in their order: whether each is left out of the export, and the numbers seen on it, or
/// nothing if it is still to be read. What lies between two pages is told when all of it was read,
/// or else it would be told of the wrong page first. A page that is left out is no gap, but its
/// number is as good as any to show that there is one beside it.
///
/// If no page is missing, all numbers are ahead of the place in the book by the same amount.
/// The most likely amount for every page is found by following all of them through the book,
/// where a change of the amount costs more than two pages that do not fit. Two in a row that
/// agree are no accident, though: they are worth the way there and back, as when one photo is in
/// the wrong place.
pub fn follow(pages: &[(bool, Option<Vec<i64>>)]) -> (Vec<Option<i64>>, Vec<Gap>) {
    let seen = |i: usize| pages[i].1.as_deref().unwrap_or_default();
    const CHANGE: i32 = 5; // in halves of a page
    const PAIR: i32 = 7;
    const FAR: i64 = 40; // further away, it is another part of the book, or another book
    let mut amounts: Vec<i64> = pages.iter().enumerate().flat_map(|(i, p)| p.1.iter().flatten().map(move |n| n - i as i64)).collect();
    amounts.sort_unstable();
    // One page alone proves nothing.
    let amounts: Vec<i64> = amounts.chunk_by(|a, b| a == b).filter(|c| c.len() > 1).map(|c| c[0]).collect();
    let mut own = vec![None; pages.len()];
    if amounts.is_empty() {
        return (own, Vec::new());
    }
    let mut score = vec![0; amounts.len()];
    let mut from: Vec<Vec<usize>> = Vec::with_capacity(pages.len());
    let best = |s: &[i32]| (0..s.len()).rev().max_by_key(|&k| s[k]).unwrap();
    for i in 0..pages.len() {
        let top = best(&score);
        let jump = score[top] - CHANGE;
        let mut back: Vec<usize> = (0..amounts.len()).collect();
        for k in 0..amounts.len() {
            if score[k] < jump {
                (score[k], back[k]) = (jump, top);
            }
        }
        for n in seen(i) {
            if let Ok(k) = amounts.binary_search(&(n - i as i64)) {
                score[k] += if i > 0 && back[k] == k && seen(i - 1).contains(&(n - 1)) { 2 + PAIR } else { 2 };
            }
        }
        from.push(back);
    }
    let mut way = vec![best(&score); pages.len()];
    for i in (1..pages.len()).rev() {
        way[i - 1] = from[i][way[i]];
    }
    let all: Vec<(usize, i64)> = (0..pages.len()).map(|i| (i, i as i64 + amounts[way[i]])).filter(|(i, n)| seen(*i).contains(n)).collect();
    let fits: Vec<(usize, i64)> = all.iter().copied().filter(|f| !pages[f.0].0).collect();
    for &(i, n) in &fits {
        own[i] = Some(n);
    }
    let step = |a: i64, b: i64| format!("{a}>{b}");
    let mut out = Vec::new();
    for (k, w) in fits.windows(2).enumerate() {
        let ((i, a), (j, b)) = (w[0], w[1]);
        if a - i as i64 == b - j as i64 {
            continue;
        }
        // Two pages that agree on either side make it certain, also if one of them is left out.
        let [p, q] = [i, j].map(|x| all.partition_point(|f| f.0 < x));
        let agree = |f: &(usize, i64), n: i64, x: usize| f.1 - f.0 as i64 == n - x as i64;
        let sure = (p > 0 && agree(&all[p - 1], a, i) || all[p + 1..q].iter().any(|f| agree(f, a, i))) && (all[p + 1..q].iter().any(|f| agree(f, b, j)) || all.get(q + 1).is_some_and(|f| agree(f, b, j)));
        // The last one before it may be left out as well.
        let last = all[p..q].iter().rev().find(|f| agree(f, a, i)).map_or(a, |f| f.1);
        // Far ahead, it may be back from such a part to where the book was before, with nothing missing.
        let before = all[..q].iter().filter(|f| f.1 < b).max_by_key(|f| f.1);
        let near = (a - FAR..=a + FAR).contains(&b) || b > a && before.is_some_and(|f| b - f.1 > (j - f.0) as i64);
        // An extra page between them has no number, like a plate.
        if sure && near && pages[i..j].iter().all(|p| p.1.is_some()) && (b <= a || b - a > (j - i) as i64) {
            // A single page between them that shows one of the numbers before it is there twice.
            let again = (i + 1..j).filter(|&m| !pages[m].0).find_map(|m| Some((m, fits[..=k].iter().rev().map(|f| f.1).find(|n| seen(m).contains(n))?)));
            let from = again.map_or(a, |(at, to)| {
                out.push(Gap { at, from: a, to, steps: vec![(at, step(last, to))] });
                to
            });
            let from = if from == a && b > last { last } else { from };
            let ways = all[p..=q].windows(2).map(|w| (w[0], w[1]));
            let steps = ways.filter(|(f, g)| g.1 <= f.1 || g.1 - f.1 > (g.0 - f.0) as i64).map(|(f, g)| (g.0, step(f.1, g.1))).collect();
            out.push(Gap { at: j, from, to: b, steps });
        }
    }
    (own, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page after each gap, and the numbers beside it
    fn gaps(pages: &[(bool, Option<Vec<i64>>)]) -> Vec<(usize, i64, i64)> {
        follow(pages).1.iter().map(|g| (g.at, g.from, g.to)).collect()
    }

    fn book(n: impl IntoIterator<Item = i64>) -> Vec<(bool, Option<Vec<i64>>)> {
        n.into_iter().map(|n| (false, Some(if n > 0 { vec![n] } else { vec![] }))).collect()
    }

    /// Every page whose number was read gets that one, also where there are others on it.
    #[test]
    fn the_own_number_of_a_page() {
        let mut b = book((1..=10).chain(13..20));
        b[2].1 = Some(vec![3, 1984]);
        b[4].1 = Some(vec![77]);
        let want: Vec<_> = (1..=10).chain(13..20).map(|n| (n != 5).then_some(n)).collect();
        assert_eq!(follow(&b).0, want);
        assert_eq!(follow(&book([0, 0, 7])).0, [None, None, None], "one page alone proves nothing");
        assert_eq!(follow(&book(5..9)).0, [Some(5), Some(6), Some(7), Some(8)]);
    }

    #[test]
    fn numbers_are_taken_from_head_and_foot() {
        let line = |text: &str, y| Line { text: text.into(), cut: vec![], x: 0.0, y, dx: 1.0, dy: 0.0, high: 9.0 };
        let page = [line("12 TEST 1", 40.0), line("PART 7 | 345", 950.0), line("- 8 -", 960.0), line("99", 500.0), line("B2 4th 2nd", 30.0), line("20245", 20.0), line("第 31 頁", 970.0)];
        assert_eq!(printed(&page, (700.0, 1000.0), false), [1, 8, 12, 345]);
        let down = |text| Line { dx: 0.0, dy: 1.0, ..line(text, 950.0) };
        assert_eq!(printed(&[down("7"), down("88")], (700.0, 1000.0), false), [7], "a single digit has no direction");
        // A page that was turned has its foot at one side.
        let side = [Line { x: 20.0, ..down("88") }, Line { y: 500.0, x: 680.0, ..down("12") }, Line { y: 500.0, x: 350.0, ..down("55") }];
        assert_eq!(printed(&side, (700.0, 1000.0), true), [12, 88]);
    }

    #[test]
    fn skipped_and_doubled_pages_are_found() {
        let gap = |at, from, to| [(at, from, to)];
        assert_eq!(gaps(&book(1..60)), []);
        assert_eq!(gaps(&book((1..=20).chain(23..40))), gap(20, 20, 23));
        assert_eq!(gaps(&book((1..=20).chain(19..40))), gap(20, 20, 19));
        // Pages without a number, or with a wrong one, change nothing.
        let mut b = book((1..=20).chain([0, 0, 0]).chain(24..40));
        (b[7].1, b[8].1, b[30].1) = (Some(vec![88]), Some(vec![]), Some(vec![3, 2024]));
        b.iter_mut().for_each(|p| p.1.as_mut().unwrap().push(2024));
        assert_eq!(gaps(&b), []);
        b.drain(20..22);
        assert_eq!(gaps(&b), gap(21, 20, 24));
        // One photo in the wrong place, at the end or between others
        assert_eq!(gaps(&book((1..=20).chain(23..40).chain([21, 22]))).last(), gap(37, 39, 21).last());
        assert_eq!(gaps(&book([10, 11, 8, 9, 12, 13])), [(2, 11, 8), (4, 9, 12)]);
        assert_eq!(gaps(&book((1..=8).chain([11, 12, 9, 10]).chain(13..30))), [(8, 8, 11), (10, 12, 9), (12, 10, 13)]);
        // Two mistakes in a row: 10 and 11 taken twice, the first of them blurred, and then 8 and 9
        assert_eq!(gaps(&book([4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 0, 11, 8, 9])), [(11, 13, 11), (12, 11, 8)]);
        // Another chapter that counts from one is no gap.
        assert_eq!(gaps(&book((101..160).chain(1..20))), []);
        // Nor is it when the book goes on after such a part, but it is if some of it is missing there.
        assert_eq!(gaps(&book((1..=212).chain([1, 2, 0]).chain(214..230))), []);
        assert_eq!(gaps(&book((100..=150).chain(1..=5).chain(151..170))), []);
        assert_eq!(gaps(&book((100..=150).chain(1..=5).chain(170..190))), [(56, 5, 170)]);
        assert_eq!(gaps(&book([5, 9])), []);
        assert_eq!(gaps(&[]), []);
    }

    /// However many pages are missing, and wherever: it is told, with the numbers beside the gap.
    #[test]
    fn no_gap_is_too_large() {
        for n in [12, 90, 200] {
            for (a, b) in (2..n - 2).flat_map(|a| (a + 1..=n - 2).map(move |b| (a, b))) {
                assert_eq!(gaps(&book((1..=a).chain(b + 1..=n))), [(a as usize, a, b + 1)], "{a} to {b} of {n}");
            }
        }
    }

    /// While pages are still read, in whatever order, nothing is told that is not so in the end.
    #[test]
    fn nothing_is_told_too_early() {
        for all in [book((1..=8).chain(13..=20)), book((1..=8).chain([11, 12, 9, 10]).chain(13..20)), book(1..=16)] {
            let end = gaps(&all);
            for some in 0..1u32 << all.len() {
                let b: Vec<_> = all.iter().enumerate().map(|(i, p)| (false, p.1.clone().filter(|_| some >> i & 1 == 1))).collect();
                assert!(gaps(&b).iter().all(|g| end.contains(g)), "{:?} is told of {b:?}, not {end:?}", gaps(&b));
            }
        }
    }

    /// Whichever pages are left out of the export: that some are missing is told as long as there
    /// is a page before them and one behind, of the first one behind. Where none is missing, nothing is told.
    #[test]
    fn leaving_pages_out_hides_no_gap() {
        let whole = book(1..=14);
        for cut in 2..=12usize {
            let mut b = whole.clone();
            b.drain(cut..(cut + 2).min(12));
            for out in 0..1u32 << b.len() {
                b.iter_mut().enumerate().for_each(|(i, p)| p.0 = out >> i & 1 == 1);
                let next = (cut..b.len()).find(|&i| !b[i].0).filter(|_| cut < 12 && b[..cut].iter().any(|p| !p.0));
                let want: Vec<_> = next.map(|at| (at, cut as i64, b[at].1.as_ref().unwrap()[0])).into_iter().collect();
                assert_eq!(gaps(&b), want, "{cut} {out:b}");
            }
        }
    }

    /// What somebody looked at and found fine is not told again, whichever pages are left out then or
    /// later. Whatever else is missing always is.
    #[test]
    fn only_the_gap_that_was_seen_is_fine() {
        // Missing are 4 and 5, and 9 and 10. Each page may be left out both times.
        let there: Vec<i64> = (1..=3).chain(6..=8).chain(11..=13).collect();
        every_gap_is_its_own(&there);
        // The same numbers may be missing twice, in a book that is there twice or begins again.
        every_gap_is_its_own(&[1, 2, 5, 6, 1, 2, 5, 6]);
        every_gap_is_its_own(&[7, 8, 11, 12, 13, 11, 12, 13, 11, 12]);
        // A page that is there twice, and what follows it, are two things.
        let twice = follow(&book([4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 0, 11, 8, 9])).1;
        assert!(!twice[1].fine(|at, s| twice[0].steps.contains(&(at, s.to_string()))));
    }

    /// Leaves out every choice of these pages, and compares every gap told of then with every other.
    fn every_gap_is_its_own(there: &[i64]) {
        let told = |out: u32| {
            let mut b = book(there.iter().copied());
            b.iter_mut().enumerate().for_each(|(i, p)| p.0 = out >> i & 1 == 1);
            follow(&b).1
        };
        // The places where the numbers do not go on, between the page a gap is told of and the last one before it that is not left out
        let holes = |out: u32, g: &Gap| {
            let before = (0..g.at).rev().find(|i| out >> i & 1 == 0).unwrap();
            (before + 1..=g.at).filter(|&i| there[i] != there[i - 1] + 1).collect::<Vec<_>>()
        };
        let all: Vec<(Vec<usize>, Gap)> = (0..1 << there.len()).flat_map(|out| told(out).into_iter().map(move |g| (holes(out, &g), g))).collect();
        assert!(all.len() > 100);
        for (seen, known) in &all {
            for (now, g) in &all {
                assert_eq!(g.fine(|at, s| known.steps.contains(&(at, s.to_string()))), now.iter().all(|h| seen.contains(h)), "{g:?} after {known:?} in {there:?}");
            }
        }
    }

    #[test]
    fn pages_left_out_count_either_way() {
        let mut b = book((1..=20).chain(19..40));
        (b[18].0, b[19].0) = (true, true); // the first of the doubles
        assert_eq!(gaps(&b), []);
        let mut b = book((1..=20).chain([0]).chain(21..40)); // a plate
        assert_eq!(gaps(&b), []);
        b[20].0 = true;
        assert_eq!(gaps(&b), []);
        let mut b = book(1..40);
        (b[20].0, b[21].0) = (true, true);
        assert_eq!(gaps(&b), []);
    }
}
