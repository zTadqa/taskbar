//! Calling the bar back with a click. It can be seen as soon as the pointer is near, so it has to answer as soon as the
//! pointer is on it. Only a drag that comes along the edge stays with the app.
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Button {
    #[default]
    Away,
    Near(Option<Instant>),
    Armed,
    Dead,
    Up,
}

/// Long, so that a finger on a trackpad need not aim; the edge beyond it stays with the app.
pub const WIDTH: f32 = 140.0;
pub const HEIGHT: f32 = 14.0;
/// How far from the middle and in from the edge a button that is away hears the pointer.
pub const CALL: (f32, f32) = (WIDTH + 8.0, 10.0);
/// After a drag, so that a double click stays with the app.
const REST: Duration = Duration::from_millis(150);

/// A known game need only reach the bar, provided it is first on this screen.
pub fn wanted(covered: bool, full: bool, game_in_front: bool, d3d: bool) -> bool {
    (covered || full) && !game_in_front && !(full && d3d)
}

impl Button {
    /// Distance from the middle and in from the edge, in units of the interface.
    pub fn track(self, x: f32, y: f32, held: bool, now: Instant) -> Self {
        use Button::*;
        if self == Up {
            return Up;
        }
        let inside = |w, h| x.abs() < w * 0.5 && y >= 0.0 && y < h;
        let hit = inside(WIDTH, HEIGHT);
        if !inside(WIDTH + 26.0, 21.0) || self == Away && !inside(CALL.0, CALL.1) {
            return Away;
        }
        if !hit {
            return if self == Away && held { Away } else { Near(None) };
        }
        match self {
            Armed => self,
            _ if held => Dead,
            Near(Some(_)) => self,
            Dead => Near(Some(now + REST)),
            _ => Near(Some(now)),
        }
    }

    /// Only after processing all the presses that came in before the deadline.
    pub fn arm(self, now: Instant) -> Self {
        match self {
            Self::Near(Some(t)) if now >= t => Self::Armed,
            _ => self,
        }
    }

    pub fn click(self) -> Self {
        match self {
            Self::Armed => Self::Up,
            Self::Up => Self::Away,
            _ => self,
        }
    }

    /// The button on a screen that wants one. `called`: the bar was brought back there and not sent away since.
    pub fn back(was: Option<Self>, called: bool) -> Self {
        was.unwrap_or(if called { Self::Up } else { Self::Away })
    }
}

#[cfg(test)]
mod tests {
    use super::{Button::*, *};

    #[test]
    fn a_wider_way_out_and_a_smaller_target() {
        let t = Instant::now();
        assert_eq!(Away.track(75.0, 0.0, false, t), Away);
        assert_eq!(Away.track(0.0, 10.0, false, t), Away);
        let near = Away.track(-73.0, 9.0, false, t);
        assert_eq!(near, Near(None));
        assert_eq!(near.track(82.0, 20.0, false, t), near);
        assert_eq!(near.track(84.0, 0.0, false, t), Away);
        assert_eq!(near.track(0.0, 21.0, false, t), Away);
        assert_eq!(near.track(0.0, -1.0, false, t), Away);
        assert_eq!(near.track(69.0, 13.0, false, t).arm(t), Armed);
        assert_eq!(Armed.track(0.0, 14.0, false, t), near);
        assert_eq!(Armed.track(71.0, 0.0, false, t), near);
    }

    #[test]
    fn a_click_right_after_arriving_counts() {
        let t = Instant::now();
        for start in [Away, Near(None)] {
            // What the mouse reports first of the click itself changes nothing.
            assert_eq!(start.track(0.0, 2.0, false, t).arm(t).track(0.0, 2.0, true, t).arm(t).click(), Up);
        }
    }

    #[test]
    fn a_drag_belongs_to_the_app_and_the_button_is_ready_again_after_it() {
        let t = Instant::now();
        for start in [Away, Near(None)] {
            let dragged = start.track(0.0, 2.0, true, t).arm(t + REST);
            assert_eq!((dragged, dragged.click()), (Dead, Dead));
            assert_eq!(dragged.track(9.0, 2.0, true, t).arm(t + REST), Dead);
            // Without leaving first. A moment later, so that a double click stays with the app.
            let over = dragged.track(9.0, 2.0, false, t);
            assert_eq!(over.arm(t + REST - Duration::from_millis(1)).click(), over);
            assert_eq!(over.track(9.0, 2.0, false, t + REST).arm(t + REST), Armed);
        }
    }

    #[test]
    fn only_its_own_button_sends_the_bar_away() {
        let b = Armed.click();
        for held in [false, true] {
            assert_eq!(b.track(200.0, 400.0, held, Instant::now()), Up);
        }
        // Nothing covered it for a while, or a game did.
        assert_eq!(Button::back(None, true), Up);
        assert_eq!(Button::back(None, false), Away);
        assert_eq!(Button::back(Some(Armed), false), Armed);
        assert_eq!(b.click(), Away);
    }

    #[test]
    fn windows_and_video_but_no_games() {
        assert!(!wanted(false, false, false, false));
        assert!(wanted(true, false, false, false));
        assert!(wanted(false, true, false, false));
        assert!(!wanted(true, false, true, false));
        assert!(!wanted(false, true, true, false));
        assert!(!wanted(true, true, false, true));
    }
}
