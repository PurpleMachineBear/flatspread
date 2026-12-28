//! Finds pages that were skipped or taken twice, by the numbers printed on them.

use crate::text::Line;

/// What the printed numbers say about the way from one page to the next.
#[derive(Debug, PartialEq)]
pub struct Gap {
    pub at: usize, // the page after it, counting from 0
    pub from: i64, // the last number before it
    pub to: i64,   // the number on that page
}

/// Numbers in the head or the foot of a page, one of which may be its own.
pub fn printed(lines: &[Line], h: f64) -> Vec<i64> {
    let mut out = Vec::new();
    for l in lines.iter().filter(|l| l.y < 0.11 * h || l.y > 0.89 * h) {
        let t = l.text.trim_matches(|c: char| !c.is_alphanumeric());
        // One digit alone is taller than wide, and may pass for a line that runs down.
        if l.dy.abs() > 0.3 && t.chars().count() > 1 {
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

/// Pages in their order: whether each is left out of the export, and the numbers seen on it, or
/// nothing if it is still to be read. What lies between two pages is told when all of it was read,
/// or else it would be told of the wrong page first.
///
/// If no page is missing, all numbers are ahead of the place in the book by the same amount.
/// The most likely amount for every page is found by following all of them through the book,
/// where a change of the amount costs more than two pages that do not fit. Two in a row that
/// agree are no accident, though: they are worth the way there and back, as when one photo is in
/// the wrong place.
pub fn gaps(pages: &[(bool, Option<Vec<i64>>)]) -> Vec<Gap> {
    let seen = |i: usize| pages[i].1.as_deref().unwrap_or_default();
    const CHANGE: i32 = 5; // in halves of a page
    const PAIR: i32 = 7;
    const FAR: i64 = 40; // further on, it is another part of the book, or another book
    let mut amounts: Vec<i64> = pages.iter().enumerate().flat_map(|(i, p)| p.1.iter().flatten().map(move |n| n - i as i64)).collect();
    amounts.sort_unstable();
    // One page alone proves nothing.
    let amounts: Vec<i64> = amounts.chunk_by(|a, b| a == b).filter(|c| c.len() > 1).map(|c| c[0]).collect();
    if amounts.len() < 2 {
        return Vec::new();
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
    let fits: Vec<(usize, i64)> = (0..pages.len()).map(|i| (i, i as i64 + amounts[way[i]])).filter(|(i, n)| !pages[*i].0 && seen(*i).contains(n)).collect();
    let mut out = Vec::new();
    for (k, w) in fits.windows(2).enumerate() {
        let ((i, a), (j, b)) = (w[0], w[1]);
        if a - i as i64 == b - j as i64 {
            continue;
        }
        // Two pages that agree on either side make it certain.
        let sure = k > 0 && fits[k - 1].1 - fits[k - 1].0 as i64 == a - i as i64 && fits.get(k + 2).is_some_and(|c| c.1 - c.0 as i64 == b - j as i64);
        // An extra page between them has no number, like a plate.
        if sure && pages[i..j].iter().all(|p| p.1.is_some()) && (b <= a || b - a > (j - i) as i64) && (a - FAR..=a + FAR).contains(&b) {
            // A single page between them that shows one of the numbers before it is there twice.
            let again = (i + 1..j).filter(|&m| !pages[m].0).find_map(|m| Some((m, fits[..=k].iter().rev().map(|f| f.1).find(|n| seen(m).contains(n))?)));
            let from = again.map_or(a, |(at, to)| {
                out.push(Gap { at, from: a, to });
                to
            });
            out.push(Gap { at: j, from, to: b });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(n: impl IntoIterator<Item = i64>) -> Vec<(bool, Option<Vec<i64>>)> {
        n.into_iter().map(|n| (false, Some(if n > 0 { vec![n] } else { vec![] }))).collect()
    }

    #[test]
    fn numbers_are_taken_from_head_and_foot() {
        let line = |text: &str, y| Line { text: text.into(), cut: vec![], x: 0.0, y, dx: 1.0, dy: 0.0, high: 9.0 };
        let page = [line("12 TEST 1", 40.0), line("PART 7 | 345", 950.0), line("- 8 -", 960.0), line("99", 500.0), line("B2 4th 2nd", 30.0), line("20245", 20.0), line("第 31 頁", 970.0)];
        assert_eq!(printed(&page, 1000.0), [1, 8, 12, 345]);
        let down = |text| Line { dx: 0.0, dy: 1.0, ..line(text, 950.0) };
        assert_eq!(printed(&[down("7"), down("88")], 1000.0), [7], "a single digit has no direction");
    }

    #[test]
    fn skipped_and_doubled_pages_are_found() {
        let some = |v: &[(usize, i64, i64)]| v.iter().map(|&(at, from, to)| Gap { at, from, to }).collect::<Vec<_>>();
        let gap = |at, from, to| some(&[(at, from, to)]);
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
        assert_eq!(gaps(&book([10, 11, 8, 9, 12, 13])), some(&[(2, 11, 8), (4, 9, 12)]));
        assert_eq!(gaps(&book((1..=8).chain([11, 12, 9, 10]).chain(13..30))), some(&[(8, 8, 11), (10, 12, 9), (12, 10, 13)]));
        // Two mistakes in a row: 10 and 11 taken twice, the first of them blurred, and then 8 and 9
        assert_eq!(gaps(&book([4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 0, 11, 8, 9])), some(&[(11, 13, 11), (12, 11, 8)]));
        // Another chapter that counts from one, or another book, is no gap.
        assert_eq!(gaps(&book((101..160).chain(1..20))), []);
        assert_eq!(gaps(&book([5, 9])), []);
        assert_eq!(gaps(&[]), []);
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
