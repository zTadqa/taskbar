//! Pictures of windows in rows. Each tile is as wide as what it shows, so none has bare edges.
use crate::{rect, Rect};

/// What is around the picture of a tile: on the left and right together, above and below it, and
/// between two tiles.
#[derive(Clone, Copy)]
pub struct Around {
    pub w: f32,
    pub h: f32,
    pub gap: f32,
}

/// A narrower picture would leave no room for a name above it.
const LEAST: f32 = 84.0;

/// Tiles for pictures of these shapes (width over height), as big as fit in `room` but with pictures
/// no higher than `tallest`. The rows are centred and about equally long. Also how much it all takes.
pub fn tiles(shapes: &[f32], a: Around, tallest: f32, room: (f32, f32)) -> (Vec<Rect>, (f32, f32)) {
    let widths = |h: f32| -> Vec<f32> { shapes.iter().map(|s| (s * h).max(LEAST).min(room.0 - a.w).round() + a.w).collect() };
    let high = |rows: usize, h: f32| rows as f32 * (h + a.h + a.gap) - a.gap;
    let mut h = tallest.round();
    while h > 8.0 && high(rows(&widths(h), a.gap, room.0).len(), h) > room.1 {
        h -= 1.0;
    }
    let w = widths(h);
    let n = rows(&w, a.gap, room.0).len();
    // As many rows as it takes, but no longer than they have to be: that shares the tiles out evenly.
    let (mut short, mut long) = (w.iter().copied().fold(0.0, f32::max), room.0);
    while long - short > 1.0 {
        let mid = (short + long) / 2.0;
        *(if rows(&w, a.gap, mid).len() > n { &mut short } else { &mut long }) = mid;
    }
    let rows = rows(&w, a.gap, long);
    let length = |r: &std::ops::Range<usize>| w[r.clone()].iter().map(|w| w + a.gap).sum::<f32>() - a.gap;
    let wide = rows.iter().map(length).fold(0.0, f32::max);
    let mut out = Vec::with_capacity(w.len());
    for (i, r) in rows.iter().enumerate() {
        let mut x = ((wide - length(r)) / 2.0).round();
        for w in &w[r.clone()] {
            out.push(rect(x, i as f32 * (h + a.h + a.gap), *w, h + a.h));
            x += w + a.gap;
        }
    }
    (out, (wide, high(rows.len(), h)))
}
fn rows(widths: &[f32], gap: f32, room: f32) -> Vec<std::ops::Range<usize>> {
    let (mut out, mut from, mut x) = (vec![], 0, 0.0);
    for (i, w) in widths.iter().enumerate() {
        if i > from && x + w > room {
            out.push(from..i);
            (from, x) = (i, 0.0);
        }
        x += w + gap;
    }
    out.push(from..widths.len());
    out
}

/// The tile above (`up`) or below this one: in the next row, the one most nearly over or under it.
pub fn beside(tiles: &[Rect], from: usize, up: bool) -> Option<usize> {
    let here = tiles.get(from)?;
    let away = |r: &Rect| if up { here.y - r.y } else { r.y - here.y };
    let next = tiles.iter().map(away).filter(|d| *d > 1.0).min_by(f32::total_cmp)?;
    let off = |r: &Rect| (r.cx() - here.cx()).abs();
    (0..tiles.len()).filter(|i| (away(&tiles[*i]) - next).abs() < 1.0).min_by(|a, b| off(&tiles[*a]).total_cmp(&off(&tiles[*b])))
}

/// Selection changes the presentation only. The same rectangles serve the pictures,
/// pointer, accessibility and arrows, even before the first frame is presented.
#[derive(Debug, PartialEq)]
pub struct SwitchGrid {
    pub tiles: Vec<Rect>,
    pub size: (f32, f32),
    pub foot: f32,
}

/// The first two share the top row. Try each possible number of shorter rows, keeping
/// their populations within one of each other. A sparse last row needn't stretch to fill.
pub fn switcher(shapes: &[f32], room: (f32, f32)) -> SwitchGrid {
    let n = shapes.len();
    if n == 0 {
        return SwitchGrid { tiles: vec![], size: (0.0, 0.0), foot: 0.0 };
    }
    let (w, h) = room;
    let foot = (0.28 * (w * h / n as f32).sqrt()).clamp(1.0, 38.0).floor();
    let gap = (foot * 0.42).round().max(1.0);
    let ratios: Vec<_> = shapes.iter().enumerate().map(|(i, s)| s.clamp(if i < 2 { 0.7 } else { 0.8 }, 1.9)).collect();
    let top = n.min(2);
    let low = n - top;
    let range = |row: usize, count: usize| {
        let boundary = |i: usize| top + (low * i).div_ceil(count);
        if row == 0 {
            0..top
        } else {
            boundary(row - 1)..boundary(row)
        }
    };
    let width = |row: std::ops::Range<usize>| (ratios[row.clone()].iter().sum::<f32>(), (row.len() - 1) as f32 * gap);
    let (sum, space) = width(0..top);
    let max_top = ((w - space) / sum).min(330.0);
    let mut best = (0.0, 0, 0.0, 0.0);
    for rows in usize::from(low > 0)..=low {
        let free = h - foot - rows as f32 * (foot + gap);
        if free <= 0.0 {
            break;
        }
        let mut small = 0.56 * max_top;
        for i in 1..=rows {
            let (sum, space) = width(range(i, rows));
            small = small.min((w - space) / sum);
        }
        if small <= 0.0 {
            continue;
        }
        small = small.min(free / (rows as f32 + 1.0 / 0.56));
        let big = max_top.min(free - small * rows as f32);
        let score = small + big * 0.4;
        if score > best.0 {
            best = (score, rows, big, small);
        }
    }
    let (_, rows, big, small) = best;
    // Hug the fullest row. Even a lone portrait window needs no extra panel around it.
    let mut wide = sum * big + space;
    for row in 1..=rows {
        let (sum, space) = width(range(row, rows));
        wide = wide.max(sum * small + space);
    }
    let wide = wide.min(w).floor();
    // Under a wider row the two grow, rather than keep empty sides.
    let left = h - foot - rows as f32 * (foot + gap + small);
    let big = big.max(((wide - space) / sum).min(big * 1.15).min(left));
    let (mut tiles, mut y) = (Vec::with_capacity(n), 0.0);
    for row in 0..=rows {
        let ids = range(row, rows);
        let (sum, space) = width(ids.clone());
        let height = if row == 0 { big } else { small };
        let unit = ((wide - space) / sum).min(height * 1.12);
        let mut x = (wide - sum * unit - space) / 2.0;
        for i in ids {
            let right = x + ratios[i] * unit;
            tiles.push(rect(x.round(), y, right.round() - x.round(), height.floor() + foot));
            x = right + gap;
        }
        y += height.floor() + foot + gap;
    }
    SwitchGrid { tiles, size: (wide, y - gap), foot }
}

pub fn arrow(tiles: &[Rect], from: usize, dx: i32, dy: i32) -> Option<usize> {
    if dy != 0 {
        return beside(tiles, from, dy < 0);
    }
    let here = tiles.get(from)?;
    let next = from.checked_add_signed(dx as isize)?;
    ((tiles.get(next)?.cy() - here.cy()).abs() < 1.0).then_some(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Around = Around { w: 10.0, h: 36.0, gap: 6.0 };
    const SHAPES: [f32; 7] = [1.78, 0.8, 1.6, 0.46, 3.55, 1.0, 1.33];

    fn mixed(n: usize, skip: usize) -> Vec<f32> {
        SHAPES.iter().cycle().skip(skip).step_by(1 + skip % 3).take(n).copied().collect()
    }

    #[test]
    fn there_and_back_fits_and_never_reorders() {
        for room in [(296., 420.), (430., 880.), (630., 310.), (1130., 620.), (1680., 1200.)] {
            for n in 1..=24 {
                for skip in 0..7 {
                    let mut shapes = mixed(n, skip);
                    shapes[0] = if skip == 0 { 0.01 } else { 23.0 };
                    let g = switcher(&shapes, room);
                    assert_eq!(g.tiles.len(), n);
                    assert!(g.size.0 <= room.0 && g.size.1 <= room.1);
                    assert_eq!(g.tiles.iter().filter(|t| t.y == 0.0).count(), n.min(2));
                    for (i, a) in g.tiles.iter().enumerate() {
                        assert!(a.x >= 0.0 && a.y >= 0.0 && a.w > 0.0 && a.h > g.foot && a.right() <= g.size.0 && a.bottom() <= g.size.1, "{g:?}");
                        assert!(g.tiles[i + 1..].iter().all(|b| a.right() < b.x || a.bottom() < b.y));
                        if i >= 2 {
                            assert!(a.h < g.tiles[0].h);
                        }
                        let mut selected = g.tiles.clone();
                        selected[i] = a.center(a.w * 1.05, a.h * 1.05);
                        let centres: Vec<_> = selected.iter().map(|r| r.center(0., 0.)).collect();
                        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            assert_eq!(arrow(&g.tiles, i, dx, dy), arrow(&centres, i, dx, dy));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn arrows_do_not_wrap_to_a_different_row() {
        let g = switcher(&[1.6; 6], (1120., 690.));
        assert_eq!(arrow(&g.tiles, 1, 1, 0), None);
        assert_eq!(arrow(&g.tiles, 2, -1, 0), None);
        assert_eq!(arrow(&g.tiles, 1, -1, 0), Some(0));
        assert_eq!(arrow(&g.tiles, 2, 0, -1), Some(0));
        assert_eq!(arrow(&g.tiles, 5, 0, -1), Some(1));
        assert_eq!(arrow(&g.tiles, 0, 0, -1), None);
    }

    #[test]
    fn any_windows_fit_any_screen() {
        for (w, h) in [(1920.0, 1080.0), (1536.0, 960.0), (1366.0, 768.0), (1080.0, 1920.0), (2560.0, 1440.0)] {
            let room = (w * 0.86, h * 0.74);
            for n in 1..=60 {
                for skip in 0..SHAPES.len() {
                    let (t, size) = tiles(&mixed(n, skip), A, 190.0, room);
                    assert_eq!(t.len(), n);
                    assert!(size.0 <= room.0 && size.1 <= room.1, "{n} on {w}x{h}: {size:?}");
                    assert!(t.iter().all(|r| r.x >= 0.0 && r.right() <= size.0 + 1.0 && r.bottom() <= size.1 + 0.1), "{n} on {w}x{h}");
                    for (i, a) in t.iter().enumerate() {
                        assert!(t[i + 1..].iter().all(|b| a.right() < b.x || a.bottom() < b.y), "{n} on {w}x{h}: {i} is covered");
                    }
                }
            }
        }
    }

    #[test]
    fn a_tile_has_the_shape_of_its_window() {
        let shapes = [1.78, 0.8, 1.0, 1.6];
        let (t, _) = tiles(&shapes, A, 190.0, (1400.0, 700.0));
        for (r, s) in t.iter().zip(shapes) {
            assert!(((r.w - A.w) - s * (r.h - A.h)).abs() <= 0.5, "{r:?} for {s}");
        }
    }

    #[test]
    fn nobody_is_left_alone_in_the_last_row() {
        let (t, _) = tiles(&[1.6; 5], A, 190.0, (1300.0, 700.0));
        assert_eq!(t.iter().filter(|r| r.y == 0.0).count(), 3);
        let (t, _) = tiles(&[1.6; 4], A, 190.0, (1000.0, 700.0));
        assert_eq!(t.iter().filter(|r| r.y == 0.0).count(), 2);
    }

    #[test]
    fn up_and_down_go_one_row_whatever_is_in_it() {
        for n in 1..=60 {
            let (t, _) = tiles(&mixed(n, n % 7), A, 190.0, (1174.0, 548.0));
            let mut tops: Vec<f32> = t.iter().map(|r| r.y).collect();
            tops.dedup();
            let row = |i: usize| tops.iter().position(|y| *y == t[i].y).unwrap();
            for i in 0..n {
                assert_eq!(beside(&t, i, false).map(row), (row(i) + 1 < tops.len()).then_some(row(i) + 1));
                assert_eq!(beside(&t, i, true).map(row), row(i).checked_sub(1));
            }
        }
        assert_eq!(beside(&[], 0, true), None);
    }
}
