//! Pictures and hinges can change direction at any time. Keep the actual pieces sent to Windows so that
//! even a reversal between two keys inherits exactly the position and speed on the screen.

pub const OPEN: f32 = 0.240;
pub const CLOSE: f32 = 0.240;
pub const TURN: f32 = 0.280;
pub const RISE: f32 = 0.190;
pub const RISE_PX: f32 = 12.;

pub fn stagger(index: usize) -> f32 {
    0.054 + 0.006 * index.min(6) as f32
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
        let (mut x, mut v) = from;
        let mut start = delay;
        let delta = to - x;
        let brake = v != 0. && v * delta <= 0.;
        let mut pieces = Vec::with_capacity(1 + usize::from(brake) + usize::from(delay > 0.));
        if delay > 0. {
            pieces.push((0., [x, 0., 0., 0.]));
        }
        if brake {
            // Reverse from the visible tangent. Stop in about one frame before heading back.
            let h = ((end - start) * 0.1).min(0.020);
            pieces.push((start, [x, v, -v / (2. * h), 0.]));
            x += v * h * 0.5;
            start += h;
            v = 0.;
        }
        // Cubic Hermite in seconds. At rest this is 3p² - 2p³. A fast approach to a
        // nearby target can finish early instead of passing it and turning back.
        let mut h = end - start;
        if v.abs() * h > 3. * (to - x).abs() {
            h = 2. * (to - x) / v;
        }
        let slope = (to - x) / h;
        pieces.push((start, [x, v, (3. * slope - 2. * v) / h, (v - 2. * slope) / (h * h)]));
        Self { pieces, end: (start + h).min(end), target: to }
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
    fn a_desktop_leaves_rest_gently_and_lands_without_bounce() {
        for duration in [OPEN, TURN, CLOSE] {
            let c = Curve::travel((0., 0.), 1., 0., duration);
            assert!(c.at(1. / 60.).0 < 0.025);
            assert!(c.at(0.05).0 < 0.16);
            assert!((c.at(duration / 2.).0 - 0.5).abs() < 0.001);
            for hz in [60., 120., 144.] {
                for ms in 0..=320 {
                    let t = ms as f32 * 0.001;
                    let step = c.at(t + 1. / hz).0 - c.at(t).0;
                    assert!((0.0..=0.11).contains(&step), "{duration} at {t} advanced {step}");
                }
            }
            assert_eq!(c.at(duration), (1., 0.));
            assert_eq!(c.pieces.len(), 1);
        }
    }

    #[test]
    fn rapid_alternation_brakes_without_restarting_or_accelerating() {
        for ms in [8, 16, 38, 70, 100, 155, 240] {
            let mut c = Curve::travel((0., 0.), 1., 0., TURN);
            for n in 0..24 {
                let at = c.at(ms as f32 * 0.001);
                let to = (n % 2) as f32;
                c = Curve::travel(at, to, 0., TURN);
                assert_eq!(c.at(0.), at);
                assert_eq!(c.at(TURN), (to, 0.));
                for k in 0..=300 {
                    let (x, speed) = c.at(k as f32 * 0.001);
                    assert!((-0.01..=1.01).contains(&x) && speed.abs() < 6.0, "ms {ms}, turn {n}, {x} at {speed}");
                }
            }
        }
    }

    #[test]
    fn turning_delays_only_the_new_windows() {
        assert_eq!(stagger(0), 0.054);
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
