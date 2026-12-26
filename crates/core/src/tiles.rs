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

#[cfg(test)]
mod tests {
    use super::*;
    const A: Around = Around { w: 10.0, h: 36.0, gap: 6.0 };
    const SHAPES: [f32; 7] = [1.78, 0.8, 1.6, 0.46, 3.55, 1.0, 1.33];

    fn mixed(n: usize, skip: usize) -> Vec<f32> {
        SHAPES.iter().cycle().skip(skip).step_by(1 + skip % 3).take(n).copied().collect()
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
