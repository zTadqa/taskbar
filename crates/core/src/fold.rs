//! Win+Tab. The hinge positions are in stage coordinates, before projection.
use crate::{rect, tiles::SwitchGrid, Rect};

pub const EYE: f32 = 2400.;
const AWAY: f32 = 25_f32.to_radians();
const TOWARD: f32 = 40_f32.to_radians();

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leaf {
    pub index: usize,
    pub face: Rect,
    pub angle: f32,
    pub z: f32,
    pub more: usize,
}

impl Leaf {
    /// Screen coordinates after perspective about the middle of the stage.
    pub fn edge(self, stage: Rect, right: bool) -> (f32, f32) {
        let dx = if right { self.face.w } else { 0. };
        let scale = EYE / (EYE - self.z + dx * self.angle.sin());
        (stage.cx() + (self.face.x + dx * self.angle.cos() - stage.cx()) * scale, self.face.h * scale)
    }
    /// Where a point of the face is seen.
    pub fn place(self, stage: Rect, x: f32, y: f32) -> (f32, f32) {
        let scale = EYE / (EYE - self.z + x * self.angle.sin());
        (stage.cx() + (self.face.x + x * self.angle.cos() - stage.cx()) * scale, stage.cy() + (y - self.face.h / 2.) * scale)
    }
    pub fn bounds(self, stage: Rect) -> Rect {
        let (x, h) = self.edge(stage, false);
        let (end, h2) = self.edge(stage, true);
        let height = h.max(h2);
        rect(x, stage.cy() - height / 2., end - x, height)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fold {
    pub stage: Rect,
    pub open: usize,
    pub sheet: Rect,
    pub leaves: Vec<Leaf>,
    pub add: Rect,
}

pub fn fold(stage: Rect, count: usize, open: usize, hover: Option<usize>, full: bool) -> Fold {
    let (w, h) = (stage.w, stage.h);
    let pad = (h * 0.065).max(22.).min(h * 0.2);
    let ph = h - 2. * pad;
    let sw = (w * 0.105).clamp(124., 178.).min(w * 0.25);
    let step = sw * (AWAY.cos() + TOWARD.cos()) / 2.;
    let room = w - 2. * (w * 0.035).max(28.) - 66.;
    let (mut left, mut right) = (open, count.saturating_sub(open + 1));
    while left + right > 1 && room - ((left + right) as f32) * step < (w * 0.52).max(600.) {
        if left > right {
            left -= 1;
        } else {
            right -= 1;
        }
    }
    let side = (left + right) as f32 * step;
    let width = (room - side).min(ph * 1.9).max(1.);
    let x = (w - (width + side + 66.)) / 2. + left as f32 * step;
    let sheet = if full { stage } else { rect(stage.x + x, stage.y + pad, width, ph) };
    let mut leaves = Vec::with_capacity(left + right);
    let mut add = Rect::default();
    for (sign, n) in [(1, right), (-1, left)] {
        let (mut x, mut z) = (if sign > 0 { sheet.right() } else { sheet.x }, 0.);
        for k in 1..=n {
            let index = open.wrapping_add_signed(sign * k as isize);
            let angle = if full { 1.45 } else { (if k % 2 == 1 { AWAY } else { TOWARD }) * if Some(index) == hover { 0.45 } else { 1. } };
            let a = if k % 2 == 1 { angle } else { -angle };
            let (w, d) = (sw * a.cos(), -sw * a.sin());
            if sign < 0 {
                x -= w;
                z += d;
            }
            let more = if k < n {
                0
            } else if sign < 0 {
                index
            } else {
                count - index - 1
            };
            leaves.push(Leaf { index, face: rect(x + if sign > 0 { 2. } else { 1. }, sheet.y, sw - 3., sheet.h), angle: a * sign as f32, z, more });
            if sign > 0 {
                x += w;
                z += d;
            }
        }
        if sign > 0 {
            add = rect((x + 16.).min(stage.right() - 56.), stage.cy() - 24., 48., 48.);
        }
    }
    Fold { stage, open, sheet, leaves, add }
}

pub fn grid(sheet: Rect, shapes: &[f32], current: bool, search: bool) -> SwitchGrid {
    let n = shapes.len();
    let px = 38_f32.min(sheet.w * 0.09);
    let k = (sheet.h / 360.).min(1.);
    let (w, h) = (sheet.w - 2. * px, sheet.h - 174. * k);
    let foot = (40. * k).min(0.40 * (w * h / n.max(1) as f32).sqrt());
    let mut tiles = vec![Rect::default(); n];
    if n > 0 && n <= 5 && !search {
        let gap = (w * 0.03).max(26.).min(w * 0.08).min(h * 0.12);
        let mut cell = |mut i: usize, r: Rect| {
            if !current && n > 1 && i < 2 {
                i = 1 - i;
            }
            let a = shapes[i].max(0.01);
            let ph = (r.h - foot).min(r.w / a);
            tiles[i] = r.center(ph * a, ph + foot);
        };
        match n {
            1 => cell(0, rect(w * 0.17, 0., w * 0.66, h)),
            2 => {
                cell(0, rect(0., 0., w * 0.38, h));
                cell(1, rect(w * 0.38 + gap, 0., w * 0.62 - gap, h));
            }
            _ => {
                let side = w * 0.27;
                let hh = (h - gap * 0.8) / 2.;
                cell(1, rect(side + gap, 0., w - 2. * (side + gap), h));
                for (x, first, second, pair) in [(0., 0, 2, n > 3), (w - side, if n == 3 { 2 } else { 3 }, 4, n == 5)] {
                    cell(first, rect(x, 0., side, if pair { hh } else { h }));
                    if pair {
                        cell(second, rect(x, h - hh, side, hh));
                    }
                }
            }
        }
    } else if n > 0 {
        let gap = (150. / (n as f32).sqrt() - 22.).clamp(16., 32.).min(foot * 0.8);
        rows(shapes, &mut tiles, w, h, gap, foot);
    }
    for t in &mut tiles {
        *t = t.offset(px, 92. * k);
    }
    SwitchGrid { tiles, foot, size: (sheet.w, sheet.h) }
}

/// Find the narrowest wrap for each row count. Keep fewer rows for near ties.
fn rows(shapes: &[f32], tiles: &mut [Rect], w: f32, h: f32, gap: f32, foot: f32) {
    let a: Vec<_> = shapes.iter().map(|s| s.clamp(1., 2.2)).collect();
    let wrap = |limit: f32, lines: &mut Vec<_>| {
        lines.clear();
        let (mut first, mut width) = (0, 0.);
        for (i, ratio) in a.iter().enumerate() {
            if i > first && width + ratio > limit {
                lines.push((first..i, width));
                first = i;
                width = 0.;
            }
            width += ratio;
        }
        lines.push((first..a.len(), width));
        lines.len()
    };
    let largest = a.iter().copied().fold(0., f32::max);
    let total = a.iter().sum::<f32>();
    let mut out = vec![];
    let mut best = 0.;
    for count in 1..=a.len() {
        if (h + gap) / count as f32 - gap - foot <= best {
            break;
        }
        let (mut lo, mut hi) = (largest, total);
        for _ in 0..18 {
            let mid = (lo + hi) / 2.;
            if wrap(mid, &mut out) <= count {
                hi = mid
            } else {
                lo = mid
            }
        }
        wrap(hi + 1e-5, &mut out);
        let tall = (h + gap) / out.len() as f32 - gap - foot;
        let t = out.iter().map(|(q, s)| (w - gap * (q.len() - 1) as f32) / s).fold(tall.min(h * 0.62), f32::min);
        if t * 0.98 <= best {
            continue;
        }
        best = t;
        let mut y = (h + gap - out.len() as f32 * (t + foot + gap)) / 2.;
        for (q, s) in out.drain(..) {
            let mut x = (w - s * t - gap * (q.len() - 1) as f32) / 2.;
            for i in q {
                tiles[i] = rect(x, y, a[i] * t, t + foot);
                x += a[i] * t + gap;
            }
            y += t + foot + gap;
        }
    }
}

pub fn matches(query: &str, title: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let plain = q.chars().all(|c| crate::search::fold(c) == c);
    let mut text = title.to_lowercase();
    if plain {
        text = text.chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).map(crate::search::fold).collect();
    }
    q.split_whitespace().all(|word| text.split(|c: char| !c.is_alphanumeric()).any(|s| s.starts_with(word)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hinges_from_the_demo() {
        for (w, h, n, o, x, pw, l, r, plus) in [
            (1024., 600., 1, 0, 35.84, 886.32, 0, 0, 938.16),
            (1280., 720., 2, 0, 44.80, 1012.018, 0, 1, 1194.626),
            (1536., 902., 4, 1, 188.618, 957.905, 1, 2, 1432.24),
            (1920., 1000., 9, 4, 364.879, 1124.243, 2, 2, 1802.8),
            (3440., 1350., 9, 4, 715.757, 1942.485, 4, 4, 3269.6),
            (800., 400., 4, 1, 131.686, 574.314, 1, 0, 722.),
        ] {
            let f = fold(rect(0., 0., w, h), n, o, None, false);
            assert!((f.sheet.x - x).abs() < 0.002 && (f.sheet.w - pw).abs() < 0.002 && (f.add.x - plus).abs() < 0.002);
            assert_eq!(f.leaves.iter().filter(|a| a.index < o).count(), l);
            assert_eq!(f.leaves.len(), l + r);
            assert!(f.leaves.iter().all(|a| a.bounds(f.stage).y >= 0. && a.bounds(f.stage).bottom() <= h));
            if n == 4 && w == 1536. {
                let a = f.leaves[1];
                assert!((a.z + 68.16).abs() < 0.02 && (a.angle + TOWARD).abs() < 0.001);
                assert!((a.edge(f.stage, true).0 - 1425.).abs() < 1.);
                let (x, height) = a.edge(f.stage, true);
                let corner = a.place(f.stage, a.face.w, a.face.h);
                assert!((corner.0 - x).abs() < 0.01 && (corner.1 - f.stage.cy() - height / 2.).abs() < 0.01);
            }
        }
    }
    #[test]
    fn the_opening_starts_at_the_desktop_with_the_neighbours_edge_on() {
        let stage = rect(0., 72., 1536., 902.);
        let start = fold(stage, 4, 1, None, true);
        assert_eq!(start.sheet, stage);
        assert!(start.leaves.iter().all(|l| l.angle.abs() == 1.45));
        let rest = fold(stage, 9, 4, None, false);
        let hover = fold(stage, 9, 4, Some(5), false);
        assert_eq!(rest.sheet, hover.sheet);
        assert_eq!(hover.leaves[0].angle, AWAY * 0.45);
        assert!(hover.leaves[1].face.x > rest.leaves[1].face.x);
        assert_eq!(rest.leaves.len() + rest.leaves.iter().map(|l| l.more).sum::<usize>() + 1, 9);
    }
    #[test]
    fn inside_and_separate() {
        for (w, h) in [(800., 390.), (1024., 510.), (1280., 630.), (1920., 990.), (3440., 1350.)] {
            for count in [1, 2, 4, 9] {
                let sheet = fold(rect(0., 0., w, h), count, count / 2, None, false).sheet;
                for n in 1..=24 {
                    let shapes: Vec<_> = [1.77, 0.48, 2.5, 1., 1.2].into_iter().cycle().take(n).collect();
                    for search in [false, true] {
                        let g = grid(sheet, &shapes, true, search);
                        for (i, r) in g.tiles.iter().enumerate() {
                            assert!(r.w > 0. && r.h > g.foot && r.x >= 0. && r.y >= 0. && r.right() <= sheet.w && r.bottom() <= sheet.h, "{n}: {r:?} on {sheet:?}");
                            for s in &g.tiles[..i] {
                                assert!(r.x >= s.right() || s.x >= r.right() || r.y >= s.bottom() || s.y >= r.bottom());
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn word_beginnings_and_explicit_marks() {
        assert!(matches("anh ho", "Hồ — Ảnh"));
        assert!(!matches("hồ", "Ho"));
        assert!(!matches("oto", "Photos"));
    }
}
