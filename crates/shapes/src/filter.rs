//! Pictures in other sizes or out of focus, worked out here. Direct2D can do both, but compiles its filters for each new use:
//! 5 to 8 ms a picture on the device of the bar, and 3 MB that stay. All pictures are premultiplied BGRA.

/// `n` pixels in a row or a column. Each is as wide as `1 / k` of the old ones, and the first starts `at` old ones in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Side {
    pub n: u32,
    pub k: f32,
    pub at: f32,
}

/// For every new pixel the first old one it takes something from, and the shares of that and the next ones.
struct Taps {
    from: Vec<i32>,
    shares: Vec<f32>,
    each: usize,
}
impl Taps {
    /// `middle`: where a new pixel lies among the old ones. Nothing counts that is further away than `reach`.
    fn new(n: u32, reach: f32, middle: impl Fn(f32) -> f32, share: impl Fn(f32) -> f32) -> Self {
        let each = (2.0 * reach).floor() as usize + 1;
        let (mut from, mut shares) = (Vec::with_capacity(n as usize), Vec::with_capacity(n as usize * each));
        for i in 0..n {
            let mid = middle(i as f32);
            let first = (mid - reach).ceil();
            from.push(first as i32);
            let start = shares.len();
            shares.extend((0..each).map(|t| share((first + t as f32 - mid).abs())));
            let sum: f32 = shares[start..].iter().sum();
            shares[start..].iter_mut().for_each(|s| *s /= sum);
        }
        Self { from, shares, each }
    }
    fn iter(&self) -> impl Iterator<Item = (i32, &[f32])> {
        self.from.iter().copied().zip(self.shares.chunks_exact(self.each))
    }
}

/// First the columns, then the rows. Beyond its edges the picture goes on with its last pixels if `solid`, otherwise there is nothing.
fn run(old: &[u8], (w, h): (u32, u32), x: &Taps, y: &Taps, solid: bool, whole: bool) -> Vec<u8> {
    let place = |i: i32, len: u32| if solid { Some(i.clamp(0, len as i32 - 1) as usize) } else { (0..len as i32).contains(&i).then_some(i as usize) };
    let wide = w as usize * 4;
    let mut out = Vec::with_capacity(x.from.len() * y.from.len() * 4);
    let mut row = vec![0f32; wide];
    for (first, shares) in y.iter() {
        row.fill(0.0);
        for (i, share) in (first..).zip(shares) {
            if let Some(i) = place(i, h).filter(|_| *share != 0.0) {
                row.iter_mut().zip(&old[i * wide..][..wide]).for_each(|(sum, v)| *sum += share * *v as f32);
            }
        }
        if whole {
            row.iter_mut().for_each(|v| *v = (*v + 0.5).clamp(0.0, 255.0).floor());
        }
        for (first, shares) in x.iter() {
            let mut sum = [0f32; 4];
            for (i, share) in (first..).zip(shares) {
                if let Some(i) = place(i, w) {
                    sum.iter_mut().zip(&row[i * 4..][..4]).for_each(|(sum, v)| *sum += share * v);
                }
            }
            out.extend(sum.map(|v| (v + 0.5) as u8));
        }
    }
    out
}

/// The same pixels Direct2D makes with its best filter: a Catmull-Rom spline, as wide as the new pixels where they are the larger ones.
pub fn resize(old: &[u8], size: (u32, u32), x: Side, y: Side) -> Vec<u8> {
    let taps = |s: Side| {
        let wide = (1.0 / s.k).max(1.0);
        Taps::new(
            s.n,
            2.0 * wide,
            |i| (i + 0.5) / s.k + s.at - 0.5,
            |far| match far / wide {
                d if d < 1.0 => (1.5 * d - 2.5) * d * d + 1.0,
                d if d < 2.0 => ((2.5 - 0.5 * d) * d - 4.0) * d + 2.0,
                _ => 0.0,
            },
        )
    };
    run(old, size, &taps(x), &taps(y), true, y.k < 1.0)
}

/// Out of focus, and by how many pixels it got bigger on each side. With `solid` it stays as it is, and its edges stay full.
pub fn blur(old: &[u8], (w, h): (u32, u32), sigma: f32, solid: bool) -> (Vec<u8>, u32) {
    let reach = 3.0 * sigma;
    let more = if solid { 0 } else { reach.ceil() as u32 };
    let taps = |n: u32| Taps::new(n + 2 * more, reach, |i| i - more as f32, |far| (-far * far / (2.0 * sigma * sigma)).exp());
    (run(old, (w, h), &taps(w), &taps(h), solid, false), more)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn grey(px: &[u8]) -> Vec<u8> {
        px.iter().flat_map(|v| [*v; 4]).collect()
    }
    fn row(px: &[u8]) -> Vec<u8> {
        px.as_chunks::<4>().0.iter().map(|p| p[0]).collect()
    }

    #[test]
    fn a_plain_picture_stays_plain() {
        for (n, k, at) in [(5, 0.625, 0.0), (11, 1.375, 0.0), (3, 0.625, 1.3)] {
            let s = Side { n, k, at };
            assert!(resize(&grey(&[77; 64]), (8, 8), s, s).iter().all(|v| *v == 77));
        }
        assert!(blur(&grey(&[77; 64]), (8, 8), 1.5, true).0.iter().all(|v| *v == 77));
    }
    #[test]
    fn the_same_size_is_the_same_picture() {
        let px: Vec<u8> = (0..64).map(|i| (i * 37 % 256) as u8).collect();
        let s = Side { n: 8, k: 1.0, at: 0.0 };
        assert_eq!(row(&resize(&grey(&px), (8, 8), s, s)), px);
    }
    #[test]
    fn a_point_out_of_focus_spreads_evenly_and_keeps_its_light() {
        let mut px = [0; 25];
        px[12] = 255;
        let (out, more) = blur(&grey(&px), (5, 5), 1.0, false);
        let (out, n) = (row(&out), 5 + 2 * more as usize);
        assert_eq!((more, out.len()), (3, n * n));
        assert!(out.iter().eq(out.iter().rev()));
        assert!(out.iter().map(|v| *v as i32).sum::<i32>().abs_diff(255) < 12);
    }
}
