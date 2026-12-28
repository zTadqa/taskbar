//! Pictures and hinges can change direction at any time. Keep the actual pieces sent to Windows so that
//! even a reversal between two keys inherits exactly the position and speed on the screen.
use crate::Spring;

pub const OPEN: f32 = 0.240;
pub const CLOSE: f32 = 0.180;
pub const TURN: f32 = 0.230;
pub const RISE: f32 = 0.165;

pub fn stagger(index: usize) -> f32 {
    0.012 + 0.008 * index.min(6) as f32
}

#[derive(Clone, Debug)]
pub struct Curve {
    pub pieces: Vec<(f32, [f32; 4])>,
    pub end: f32,
    pub target: f32,
}

impl Curve {
    /// Seconds, pixels (or radians), units per second. Hold the ends exactly, even on a
    /// four-thousand-pixel journey.
    pub fn travel(from: (f32, f32), to: f32, delay: f32, end: f32) -> Self {
        if end <= delay || from == (to, 0.0) {
            return Self { pieces: vec![(0.0, [to, 0.0, 0.0, 0.0])], end, target: to };
        }
        let mut curve = Self { pieces: Vec::with_capacity(17), end, target: to };
        if delay > 0.0 {
            curve.pieces.push((0.0, [from.0, 0.0, 0.0, 0.0]));
        }
        curve.segment(from, to, delay, end);
        curve
    }

    fn segment(&mut self, from: (f32, f32), to: f32, start: f32, end: f32) {
        let span = end - start;
        let spring = Spring::new(6.8 / span, 1.0);
        let (mut a, mut u) = from;
        let mut t = start;
        for i in 0..16 {
            let p = (i + 1) as f32 / 16.;
            let (next, b, w) = if i == 15 {
                (end, to, 0.)
            } else if from.1 == 0. {
                // Sample both axes of cubic-bezier(.2,.8,.2,1). Time is the x axis.
                let x = p * (0.6 + p * (p - 0.6));
                let y = p * (2.4 + p * (0.4 * p - 1.8));
                let slope = (2.4 + p * (1.2 * p - 3.6)) / (0.6 + p * (3. * p - 1.2));
                (start + x * span, from.0 + (to - from.0) * y, (to - from.0) * slope / span)
            } else {
                // A reversal has an initial speed of its own. Ease the residual to zero.
                let (x, v) = spring.sample(from.0, from.1, to, p * span);
                let q = (2. * p - 1.).max(0.);
                let weight = 1. - q * q * (3. - 2. * q);
                (start + p * span, to + (x - to) * weight, v * weight - (x - to) * 12. * q * (1. - q) / span)
            };
            let h = next - t;
            self.pieces.push((t, [a, u, (3.0 * (b - a) / h - 2.0 * u - w) / h, (2.0 * (a - b) / h + u + w) / (h * h)]));
            (a, u) = (b, w);
            t = next;
        }
    }

    /// A selection or filter change can move the landing point. Unchanged channels
    /// (including a delayed entrance) keep the rest of their original curve and deadline.
    pub fn retarget(&self, t: f32, to: f32) -> Self {
        let t = t.clamp(0.0, self.end);
        let end = self.end - t;
        if end == 0.0 {
            return Self::travel((to, 0.0), to, 0.0, 0.0);
        }
        let (x, v) = self.at(t);
        if to != self.target {
            let hold = self.pieces.get(1).filter(|_| self.pieces[0].1[1..] == [0.0; 3]).map_or(0.0, |p| (p.0 - t).max(0.0));
            return Self::travel((x, v), to, hold, end);
        }
        let next = self.pieces.partition_point(|p| p.0 <= t);
        let (start, [_, _, c, d]) = self.pieces[next - 1];
        let mut pieces = Vec::with_capacity(self.pieces.len() + 1 - next);
        pieces.push((0.0, [x, v, c + 3.0 * d * (t - start), d]));
        pieces.extend(self.pieces[next..].iter().map(|(s, piece)| (s - t, *piece)));
        Self { pieces, end, target: to }
    }

    pub fn at(&self, t: f32) -> (f32, f32) {
        if t >= self.end {
            return (self.target, 0.0);
        }
        let (start, [a, b, c, d]) = self.pieces[self.pieces.partition_point(|p| p.0 <= t).saturating_sub(1)];
        let h = (t - start).max(0.0);
        (a + h * (b + h * (c + h * d)), b + h * (2.0 * c + h * 3.0 * d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_delays_only_the_new_windows() {
        assert_eq!(stagger(0), 0.012);
        assert!(stagger(100) + RISE <= TURN);
        assert_eq!(stagger(7), stagger(100));
        let wait = stagger(3);
        let x = Curve::travel((16., 0.), 0., wait, wait + RISE);
        assert_eq!(x.at(wait), (16., 0.));
        let tail = x.retarget(0.047, 0.);
        for ms in 0..310 {
            let t = ms as f32 / 1000.;
            assert!((tail.at(t).0 - x.at(t + 0.047).0).abs() < 0.001);
        }
    }

    #[test]
    fn reversing_mid_piece_keeps_both_position_and_velocity() {
        for out in [Curve::travel((0.0, 0.0), 1.0, 0., OPEN), Curve::travel((1.45, 0.), 0.436, 0., TURN)] {
            for ms in [0, 37, 104, 110, 141, 225, 319, 500] {
                let at = out.at(ms as f32 * 0.001);
                let back = Curve::travel(at, 0.0, 0.0, CLOSE);
                assert_eq!(back.at(0.0), at);
                assert_eq!(back.at(CLOSE), (0.0, 0.0));
                let again = Curve::travel(back.at(0.047), out.target, 0.0, OPEN);
                assert_eq!(again.at(0.0), back.at(0.047));
            }
        }
    }
}
