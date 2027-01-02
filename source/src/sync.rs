// A subtitle is a timing envelope. A second row does not necessarily mean
// simultaneous dialogue. Only split it when there are distinct voiced turns.
use super::media::Cue;
pub fn turn(lines: &[Cue], i: usize, spans: &[(usize, usize)]) -> (usize, usize) {
    let (a, b, _) = lines[i];
    let same = |c: &&Cue| c.0 == a && c.1 == b;
    let n = lines.iter().filter(same).count();
    if !(2..=4).contains(&n) {
        return (a, b);
    }
    let which = lines[..i].iter().filter(same).count();
    let bursts = spans
        .iter()
        .map(|&(x, y)| (x.max(a), y.min(b)))
        .filter(|&(x, y)| y > x + 210)
        .collect::<Vec<_>>();
    if bursts.len() != n || bursts.windows(2).any(|p| p[0].1 + 110 > p[1].0) {
        return (a, b);
    }
    (
        if which == 0 {
            a
        } else {
            bursts[which].0.saturating_sub(30).max(a)
        },
        if which + 1 == n {
            b
        } else {
            bursts[which + 1].0.saturating_sub(65)
        },
    )
}
// A solo portion of the voice is a better enrollment source than a chorus.
pub fn reference(
    lines: &[Cue],
    i: usize,
    slot: (usize, usize),
    spans: &[(usize, usize)],
) -> (usize, usize) {
    let (a, b) = slot;
    let mut parts: Vec<_> = spans
        .iter()
        .map(|&(x, y)| (x.max(a), y.min(b)))
        .filter(|(x, y)| x < y)
        .collect();
    for (j, &(x, y, _)) in lines.iter().enumerate() {
        if i == j
            || x >= b
            || y <= a
            || (slot != (lines[i].0, lines[i].1) && x == lines[i].0 && y == lines[i].1)
        {
            continue;
        }
        parts = parts
            .into_iter()
            .flat_map(|(l, r)| [(l, r.min(x)), (l.max(y), r)])
            .filter(|(l, r)| l < r)
            .collect()
    }
    parts
        .into_iter()
        .filter(|(l, r)| r - l >= 450)
        .max_by_key(|(l, r)| r - l)
        .unwrap_or(slot)
}
// Only suppress source vocals near a cue. Preserve any uncovered dialogue,
// effects, singing and missing subtitle ranges. The mask tracks the union.
pub fn protect_gaps(
    vocals: &mut [f32],
    lines: &[Cue],
    spans: &[(usize, usize)],
    carry: usize,
) -> usize {
    let n = vocals.len() / 96;
    let mut cover = vec![0u8; n];
    let mut last = carry;
    let mut mark = |a: usize, b: usize| {
        last = last.max(b);
        for t in a.saturating_sub(8)..(b + 8).min(n) {
            let w = 8 - a.saturating_sub(t).max(t.saturating_sub(b));
            cover[t] = cover[t].max(w as u8)
        }
    };
    if carry > 0 {
        mark(0, carry)
    }
    for &(a, b, _) in lines {
        let (mut lo, mut hi) = (a, b);
        for &(x, y) in spans {
            if x >= b || y <= a {
                continue;
            }
            if x + 300 >= a {
                lo = lo.min(x)
            }
            if y <= b + 300 {
                hi = hi.max(y)
            }
        }
        mark(lo, hi);
    }
    for (part, weight) in vocals.chunks_exact_mut(96).zip(cover) {
        for v in part {
            *v *= weight as f32 / 8.
        }
    }
    last
}
#[test]
fn shared_clock() {
    let x = vec![(0, 2600, "Me?".into()), (0, 2600, "You.".into())];
    let gap = [(200, 800), (1350, 2110)];
    assert_eq!(turn(&x, 0, &gap), (0, 1285));
    assert_eq!(turn(&x, 1, &gap), (1320, 2600));
    assert_eq!(turn(&x, 1, &[(110, 2580)]), (0, 2600));
    let mut v = vec![1.; 96 * 3000];
    protect_gaps(&mut v, &x, &gap, 0);
    assert_eq!(v[96 * 1453], 1.);
    assert_eq!(v[96 * 2870], 0.);
    let mix = vec![(200, 2300, "Hello".into()), (900, 2600, "There".into())];
    assert_eq!(reference(&mix, 0, (200, 2300), &[(310, 2080)]), (310, 900));
}

// Cue start times alone are insufficient evidence of coverage. Use the
// union of caption windows (including carried cues) and preserve true overlaps.
pub fn missing(spans: &[(usize, usize)], covered: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for &(a, b) in spans {
        let mut left = a;
        let mut touched = false;
        for &(l, r) in covered {
            if r <= left || l >= b {
                continue;
            }
            touched = true;
            if l > left + 900 && b > l + 220 && r - l >= 600 {
                out.push((left, l - 100));
            }
            left = left.max(r);
            if left >= b {
                break;
            }
        }
        if !touched && b > a + 230 && !covered.iter().any(|&(l, r)| l < b + 95 && r + 95 > a) {
            out.push((a, b));
        } else if touched
            && b > left + 1000
            && covered
                .iter()
                .any(|&(l, r)| r == left && r - l >= 600 && l < a + 600)
        {
            out.push((left + 100, b));
        }
    }
    out
}
#[test]
fn coverage_preserves_overlaps_and_missing_rows() {
    let spans = [(100, 1100), (2200, 3300), (5000, 5550)];
    assert_eq!(
        missing(&spans, &[(0, 1200), (180, 980), (4900, 5700)]),
        vec![(2200, 3300)]
    );
    assert_eq!(missing(&spans, &[]), spans);
    assert!(missing(&[(200, 1200)], &[(0, 1100)]).is_empty());
    assert_eq!(missing(&[(0, 3250)], &[(0, 1300)]), vec![(1400, 3250)]);
}

// Moving a cut just to a short subtitle's end can split the same vocal into
// a second false gap. Select a nearby edge outside both clocks instead.
pub fn cut(limit: usize, raw: &[Cue], spans: &[(usize, usize)]) -> usize {
    let slots = raw.iter().map(|c| (c.0, c.1)).collect::<Vec<_>>();
    let usual = super::media::boundary(limit, &slots);
    if usual == limit
        || !spans
            .iter()
            .any(|&(l, r)| l + 140 < usual && usual + 140 < r)
    {
        return usual;
    }
    let mut all = slots;
    all.extend_from_slice(spans);
    all.sort_unstable();
    let mut union = Vec::<(usize, usize)>::new();
    for (a, b) in all {
        if let Some(last) = union.last_mut() {
            if a <= last.1 + 100 {
                last.1 = last.1.max(b);
                continue;
            }
        }
        union.push((a, b));
    }
    super::media::boundary(limit, &union)
}
#[test]
fn short_caption_is_not_a_second_unsubtitled_voice() {
    let cues = vec![(13900, 13990, "It is a very nice day.".into())];
    let spans = [(13862, 15534)];
    assert_eq!(cut(20000, &cues, &spans), 13862);
    assert_eq!(cut(20000, &cues, &[]), 14500);
    assert_eq!(cut(15000, &cues, &spans), 15000);
}
