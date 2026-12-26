//! Movements in ems, degrees and fractions of the icon. Only the distance changes on hover.
use super::g::*;
use smooth_motion::{Motion, Style};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub turn: f32,
    pub scale: f32,
    pub opacity: f32,
    pub reveal: f32,
}
pub const STILL: Pose = Pose { x: 0., y: 0., turn: 0., scale: 1., opacity: 1., reveal: 1. };
fn shift(x: f32, y: f32) -> Pose {
    Pose { x, y, ..STILL }
}
fn turn(turn: f32) -> Pose {
    Pose { turn, ..STILL }
}
fn grow(scale: f32) -> Pose {
    Pose { scale, ..STILL }
}
fn flash(scale: f32, opacity: f32) -> Pose {
    Pose { opacity, ..grow(scale) }
}
impl Pose {
    pub fn towards(self, to: Pose, q: f32) -> Self {
        let mix = |a, b| a + (b - a) * q;
        Self {
            x: mix(self.x, to.x),
            y: mix(self.y, to.y),
            turn: mix(self.turn, to.turn),
            scale: mix(self.scale, to.scale),
            opacity: mix(self.opacity, to.opacity),
            reveal: mix(self.reveal, to.reveal),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    All,
    Top(f32),
    Circle(f32, f32),
    Across,
    Down,
}
impl Part {
    pub fn reveal(self) -> bool {
        matches!(self, Self::Circle(..) | Self::Across | Self::Down)
    }
}
pub struct Movement {
    pub pivot: (f32, f32),
    pub part: Part,
    ms: f32,
    times: &'static [f32],
    pub keys: Vec<Pose>,
}
fn path(ms: f32, keys: impl IntoIterator<Item = Pose>) -> Movement {
    Movement { pivot: (0.5, 0.5), part: Part::All, ms, times: &[], keys: keys.into_iter().collect() }
}
fn swing(a: f32) -> Movement {
    path(620., [0., a, -a * 0.7, a * 0.45, -a * 0.2, 0.].map(turn))
}
fn point(x: f32, y: f32) -> Movement {
    path(380., [STILL, shift(x * 0.22, y * 0.22), shift(-x * 0.06, -y * 0.06), STILL])
}
fn open(part: Part, from: f32, to: f32, ms: f32) -> Movement {
    Movement { part, times: &[0., 0.08, 1.], ..path(ms, [to, from, to].map(|reveal| Pose { reveal, ..STILL })) }
}
fn rise(y: f32) -> Pose {
    shift(0., y)
}
fn lean(x: f32, y: f32, angle: f32) -> Pose {
    Pose { turn: angle, ..shift(x, y) }
}

pub fn movement(glyph: char) -> Movement {
    use Part::*;
    match glyph {
        g if WIFI.contains(&g) => open(Circle(0.5, 0.85), 0.12, 1.1, 620.),
        g if VOLUME.contains(&g) => open(Across, 0.45, 1., 560.),
        g if BATTERY.contains(&g) || CHARGING.contains(&g) => open(Across, 0.15, 1., 560.),
        CAST => open(Circle(0.05, 0.9), 0.18, 1.5, 680.),
        CHECK => open(Across, 0., 1., 360.),
        TODO => open(Down, 0.15, 1., 480.),
        BLUETOOTH => swing(16.),
        SPEAKER => path(560., [1., 1.16, 0.95, 1.1, 0.98, 1.].map(grow)),
        HEADPHONES => Movement { pivot: (0.5, 0.3), ..path(620., [0., 0.14, -0.05, 0.09, 0.].map(rise)) },
        SPEED => Movement { pivot: (0.5, 0.65), ..swing(24.) },
        LEAF => Movement { pivot: (0.2, 0.9), ms: 760., ..swing(16.) },
        SUN => path(700., [STILL, Pose { scale: 1.16, ..turn(60.) }, turn(90.)]),
        MUTE | OFFLINE => path(420., [0., -0.12, 0.12, -0.07, 0.].map(|x| shift(x, 0.))),
        BELL => Movement { pivot: (0.5, 0.08), ms: 820., ..swing(24.) },
        FOCUS => path(560., [STILL, Pose { scale: 0.72, ..turn(-35.) }, Pose { scale: 1.1, ..turn(8.) }, STILL]),
        BRUSH | CLEAN | DEEP => Movement { pivot: (0.1, 0.9), ..path(640., [STILL, lean(-0.12, 0.06, -16.), lean(0.12, -0.04, 14.), lean(-0.03, 0., -6.), STILL]) },
        PICTURE | CAMERA => path(460., [STILL, flash(0.82, 0.45), grow(1.08), STILL]),
        PICKER => path(600., [0., 0.14, -0.12, -0.08, 0.].map(|x| shift(x, -x))),
        NIGHT | MOON => path(760., [0., -50., 12., 0.].map(turn)),
        ACCESS => Movement { pivot: (0.5, 0.9), ..path(640., [STILL, lean(0., -0.18, -9.), STILL, lean(0., -0.09, 8.), STILL]) },
        MEMORY => path(480., [0., -0.14, 0.05, 0.].map(rise)),
        CPU | CALC => path(620., [1., 0.86, 1.1, 0.97, 1.].map(grow)),
        DOWN | PASTE | STASH => point(0., 1.),
        UP | FILE | TEXT => point(0., -1.),
        RIGHT | NEXT | SIGN_OUT => point(1., 0.),
        LEFT | PREV | BACK => point(-1., 0.),
        // Cuts are measured on the centred Fluent ink. Keep the crossbar and tray on the ground.
        LOCK => Movement { part: Top(0.36), ..path(560., [0., -0.16, -0.16, 0.03, 0.].map(rise)) },
        // This gear has six teeth. Land a third of a turn from the start.
        SETTINGS => Movement { times: &[0., 0.30, 0.60, 0.85, 1.], ..path(760., [0., 147., 131., 135., 120.].map(turn)) },
        POWER => path(520., [1., 0.8, 1.1, 1.].map(grow)),
        PIN => path(520., [STILL, lean(0.14, -0.2, 14.), shift(-0.05, 0.07), STILL]),
        UNPIN => path(460., [STILL, shift(0.16, -0.18), STILL]),
        CLOSE | ADD => path(420., [0., 104., 86., 90.].map(turn)),
        DELETE => Movement { part: Top(0.20), pivot: (0.15, 0.28), ..path(560., [STILL, lean(0., -0.12, -20.), lean(0., -0.12, -20.), STILL]) },
        SEARCH => path(640., [STILL, shift(0.12, -0.08), shift(0.02, -0.16), shift(-0.1, -0.06), STILL]),
        RESTART => path(700., [0., 384., 354., 360.].map(turn)),
        DOWNLOAD => Movement { part: Top(0.91), ..path(560., [0., 0.16, -0.07, 0.].map(rise)) },
        PLAY | PAUSE | STOP => path(380., [1., 0.78, 1.12, 1.].map(grow)),
        CALENDAR => Movement { part: Top(0.34), ..path(560., [0., -0.12, 0.03, 0.].map(rise)) },
        CLOCK => path(760., [0., 372., 356., 360.].map(turn)),
        TIMER => Movement { pivot: (0.5, 0.6), ..path(620., [0., 16., -13., 9., -4., 0.].map(turn)) },
        FOLDER => Movement { pivot: (0., 1.), ..path(480., [0., -13., 4., 0.].map(turn)) },
        GLOBE => path(760., [0., -26., 12., 0.].map(turn)),
        COPY => path(460., [STILL, shift(0.14, 0.14), shift(-0.03, -0.03), STILL]),
        MIC => path(560., [1., 1.16, 0.95, 1.08, 1.].map(grow)),
        KEYBOARD => path(420., [0., 0.12, -0.04, 0.08, 0.].map(rise)),
        PERSON => path(480., [0., -0.16, 0.04, 0.].map(rise)),
        APPS => path(520., [1., 0.82, 1.08, 1.].map(grow)),
        INFO => Movement { pivot: (0.5, 0.9), ..swing(18.) },
        LINK => swing(20.),
        SHIELD | CODE => path(if glyph == CODE { 440. } else { 520. }, [1., 1.18, 0.96, 1.].map(grow)),
        MORE => path(480., [0., 0.12, -0.12, 0.].map(|x| shift(x, 0.))),
        HOME => Movement { pivot: (0.5, 1.), ..path(480., [0., -0.18, 0.03, 0.].map(rise)) },
        HIDE => path(420., [1., 0.8, 1.08, 1.].map(grow)),
        WINDOW => path(460., [STILL, shift(0.12, -0.12), shift(-0.03, 0.03), STILL]),
        BOLT => path(480., [STILL, flash(0.95, 0.25), grow(1.18), flash(1.04, 0.6), STILL]),
        SCREEN => Movement { times: &[0., 0.08, 0.38, 0.69, 1.], ..path(460., [1., 0.25, 1., 0.6, 1.].map(|a| flash(1., a))) },
        PLACE => Movement { pivot: (0.5, 1.), ..path(560., [0., -0.26, 0., -0.1, 0.].map(rise)) },
        EDIT => Movement { pivot: (0.1, 0.9), ..path(560., [STILL, lean(0.1, 0., -9.), lean(-0.08, 0., 7.), lean(0.05, 0., -4.), STILL]) },
        KEY => path(560., [0., -42., 10., 0.].map(turn)),
        DISK => path(480., [0., 0.1, -0.1, 0.05, 0.].map(|x| shift(x, 0.))),
        ETHERNET | NETWORK => path(460., [0., 0.14, -0.04, 0.].map(rise)),
        _ => panic!("no movement for {glyph:?}"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Glyph(char),
    Picture,
    Mixer(bool),
    Volume,
    Brightness(f32),
    Wifi(bool),
}
#[derive(Clone, Copy, PartialEq)]
pub enum When {
    Enter,
    Activate,
    Changed,
}
impl Kind {
    pub fn change(self, old: Kind) -> bool {
        use Kind::*;
        matches!((old, self), (Wifi(false), Wifi(true)) | (Glyph(PLAY), Glyph(PAUSE)) | (Glyph(PAUSE), Glyph(PLAY))) || matches!((old, self), (Mixer(a), Mixer(b)) if a != b)
    }
    pub fn play(self, when: When, busy: bool, motion: Motion) -> Option<(Movement, Duration)> {
        use Kind::*;
        let gentle = when == When::Enter;
        if motion.reduced || gentle && busy {
            return None;
        }
        let mut m = match self {
            Brightness(_) => return None,
            Volume if gentle => return None,
            Volume => path(300., [1., 1.18, 1.].map(grow)),
            Mixer(on) if gentle => movement(if on { UP } else { DOWN }),
            Mixer(_) | Wifi(_) if when != When::Changed => return None,
            Mixer(on) => Movement { times: &[0., 0.6, 1.], ..path(420., if on { [0., 195., 180.] } else { [180., -15., 0.] }.map(turn)) },
            Wifi(_) => movement(WIFI[4]),
            Picture => path(520., [0., -0.18, 0., -0.03, 0.].map(rise)),
            Glyph(g) => movement(g),
        };
        if gentle && self == Glyph(SETTINGS) {
            m.keys.pop();
            m.times = &[];
        }
        let last = m.keys.last().unwrap().turn;
        if gentle {
            if m.part.reveal() {
                return None;
            }
            let q = if last != 0. { 0.1 } else { 0.38 };
            for key in &mut m.keys {
                *key = STILL.towards(*key, q);
            }
            if last != 0. {
                m.keys.push(STILL);
            }
        }
        if motion.style == Style::Calm && !m.part.reveal() {
            m.times = &[];
            let end = *m.keys.last().unwrap();
            if end.turn != 0. || matches!(self, Mixer(_)) && !gentle {
                m.keys = vec![m.keys[0], end];
            } else {
                let peak = m.keys[1];
                m.keys = vec![STILL, peak, STILL];
            }
        }
        let time = motion.time(m.ms);
        Some((m, if gentle { time.min(Duration::from_millis(460)) } else { time }))
    }
}

impl Movement {
    pub fn progress(&self, i: usize) -> f32 {
        self.times.get(i).copied().unwrap_or_else(|| i as f32 / (self.keys.len() - 1) as f32)
    }
    // The compositor uses this cubic between each pair of keys. The stills need its inverse in x.
    pub fn at(&self, t: f32) -> Pose {
        if t <= 0. || t >= 1. {
            return STILL;
        }
        let i = (1..self.keys.len()).find(|&i| self.progress(i) >= t).unwrap() - 1;
        let x = (t - self.progress(i)) / (self.progress(i + 1) - self.progress(i));
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..16 {
            let a = (lo + hi) / 2.;
            let b = 1. - a;
            if a * (3. * b * (0.3 * b + 0.25 * a) + a * a) < x {
                lo = a;
            } else {
                hi = a;
            }
        }
        self.keys[i].towards(self.keys[i + 1], lo * lo * (3. - 2. * lo))
    }
}

#[cfg(test)]
mod tests {
    use super::super::g;
    use super::*;
    use Kind::*;
    use When::*;

    #[test]
    fn every_glyph_has_a_way_back() {
        let source = include_str!("../ui.rs").split("pub mod g {").nth(1).unwrap().split("\n}").next().unwrap();
        let chars = source.split("\\u{").skip(1).map(|s| char::from_u32(u32::from_str_radix(s.split('}').next().unwrap(), 16).unwrap()).unwrap());
        assert_eq!(chars.collect::<std::collections::BTreeSet<_>>(), g::all().collect());
        for g in g::all() {
            let m = movement(g);
            let mut end = *m.keys.last().unwrap();
            let symmetry = match g {
                CLOSE | ADD | SUN => 90.,
                SETTINGS => 60.,
                _ => 360.,
            };
            assert_eq!(end.turn % symmetry, 0.);
            assert!(end.reveal >= 1.);
            assert_eq!(m.progress(0), 0.);
            assert_eq!(m.progress(m.keys.len() - 1), 1.);
            end.turn = 0.;
            end.reveal = 1.;
            assert_eq!(end, STILL);
            assert_eq!(m.at(0.), m.at(1.));
            assert!(m.keys.windows(2).any(|p| p[0] != p[1]));
        }
    }
    #[test]
    fn enter_once_and_activate_again() {
        let normal = Motion::default();
        let bell = Glyph(BELL);
        let (m, time) = bell.play(Enter, false, normal).unwrap();
        assert_eq!(time, Duration::from_millis(460));
        assert_eq!(m.keys[1].turn, 24. * 0.38);
        assert!(bell.play(Enter, true, normal).is_none());
        assert_eq!(bell.play(Activate, true, normal).unwrap().0.keys[1].turn, 24.);
        assert!(Glyph(CHECK).play(Enter, false, normal).is_none());
        assert!(Glyph(CHECK).play(Activate, false, normal).is_some());
        assert!(Wifi(true).change(Wifi(false)));
        assert!(!Wifi(false).change(Wifi(true)));
        assert!(Mixer(false).change(Mixer(true)));
        assert!(Glyph(PAUSE).change(Glyph(PLAY)));
        assert!(Wifi(false).play(Activate, false, normal).is_none());
        assert!(Wifi(true).play(Changed, false, normal).unwrap().0.part.reveal());
        assert!(Mixer(false).play(Activate, true, normal).is_none());
        let up = Mixer(true).play(Changed, true, normal).unwrap().0;
        assert_eq!(up.keys, [turn(0.), turn(195.), turn(180.)]);
        assert_eq!(up.progress(1), 0.6);
        assert_eq!(Mixer(false).play(Changed, true, normal).unwrap().0.keys, [turn(180.), turn(-15.), STILL]);
        let gear = Glyph(SETTINGS).play(Enter, false, normal).unwrap().0;
        assert_eq!(gear.keys[1].turn, 147. * 0.1);
        assert_eq!(gear.keys.last(), Some(&STILL));
        assert!(Brightness(0.5).play(Activate, false, normal).is_none());
        assert!(Volume.play(Enter, false, normal).is_none());
        assert_eq!(Volume.play(Activate, false, normal).unwrap().0.keys[1].scale, 1.18);
        assert!(Picture.play(Activate, false, Motion { reduced: true, ..normal }).is_none());
        let calm = Motion { style: Style::Calm, speed: smooth_motion::Speed::Snappy, ..normal };
        let (m, time) = Glyph(ADD).play(Activate, false, calm).unwrap();
        assert_eq!(m.keys, [STILL, turn(90.)]);
        assert!(time < normal.time(420.));
    }
}
