//! The way to the desktop: it opens out of the slit over the whole screen, the windows go behind it,
//! and on the way back they are in place before it closes.
use crate::app::{App, Tick};
use crate::views::topic;
use smooth_core::config::Island;
use smooth_platform::wins;
use std::time::Duration;

/// Holding the slit this long only shows the desktop, until it is let go.
pub const HOLD: u64 = 220;
/// What the windows need to be out of sight behind the open desktop.
const SETTLE: u64 = 180;
/// What they need to be painted again. Large programs take a quarter of a second, and are black until then.
const PAINT: u64 = 280;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Desk {
    #[default]
    Rest,
    /// Held open, with nothing changed behind it.
    Peek,
    /// Opening. Then the windows are put away.
    Opening,
    /// The windows have just gone, and the real desktop is behind it.
    Away,
    /// The windows are coming back behind it.
    Return,
    Closing,
}

impl App {
    fn veils(&mut self, open: bool) {
        for s in &mut self.screens {
            s.unveil(open, self.motion);
        }
    }
    /// How long it is on its way, in milliseconds.
    fn sweep(&self) -> u64 {
        self.motion.sink().map_or(0, |s| Duration::from_secs_f32(s.settle(0.001)).as_millis() as u64)
    }
    fn desk_to(&mut self, d: Desk, ms: u64) {
        self.desk = d;
        self.later(Tick::Desk, ms);
    }

    /// A click on the slit: out onto the desktop, or back.
    pub fn desktop(&mut self) {
        // Automatic checks must not touch the windows of whoever is at the computer.
        if self.run.hands_off || !matches!(self.desk, Desk::Rest | Desk::Closing) {
            return;
        }
        self.close(false);
        // Not everything that has happened to them has been reported yet.
        self.windows();
        let out: Vec<isize> = self.st.wins.iter().rev().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        if self.st.called && self.st.away() {
            // An app is already back over the desktop: the others only join it.
            let back = self.st.all_back();
            self.come_back(&back, &out);
        } else if !out.is_empty() {
            self.st.put_away(out);
            self.veils(true);
            self.desk_to(Desk::Opening, self.sweep());
        } else if !self.st.hidden.is_empty() {
            let back = self.st.all_back();
            self.come_back(&back, &[]);
        }
    }
    /// These windows come back, out of sight until they are painted: a window that has just been called is black at first.
    /// `seen` are those that are there already, the front one last.
    fn come_back(&mut self, back: &[isize], seen: &[isize]) {
        for s in &mut self.screens {
            s.cover(seen);
        }
        wins::bring_back(back);
        self.dirty |= topic::APPS | topic::ICONS;
        self.desk_to(Desk::Return, PAINT);
    }
    /// A click on one of the apps in the slit. It comes over the desktop as from the bar; the others stay put away.
    pub fn bring(&mut self, id: &str) {
        if self.run.hands_off || !matches!(self.desk, Desk::Rest | Desk::Closing) || !self.st.away() {
            return;
        }
        self.windows();
        let seen: Vec<isize> = self.st.wins.iter().rev().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let back = self.st.call_back(id);
        self.come_back(&back, &seen);
    }
    /// The slit has been held long enough.
    pub fn peek(&mut self) {
        let held = matches!(&self.grab, crate::input::Grab::Press { slot: crate::overlay::Slot::Bar(Island::Desktop), button: crate::win::Button::Left, .. });
        if held && self.desk == Desk::Rest && !self.st.on_desktop() {
            self.desk = Desk::Peek;
            self.close(false);
            self.veils(true);
        }
    }
    /// The slit was let go. Says whether that was the end of a look at the desktop.
    pub fn peeked(&mut self) -> bool {
        self.cancel(Tick::Peek);
        let on = self.desk == Desk::Peek;
        if on {
            self.veils(false);
            self.desk_to(Desk::Closing, self.sweep());
        }
        on
    }
    pub fn desk_tick(&mut self) {
        match self.desk {
            Desk::Opening => {
                // From the back, so that the keyboard does not wander through all of them.
                for h in &self.st.hidden {
                    wins::minimize(*h);
                }
                self.after(Tick::Windows, 60);
                self.desk_to(Desk::Away, SETTLE);
            }
            Desk::Return => {
                self.windows();
                self.veils(false);
                self.desk_to(Desk::Closing, self.sweep());
            }
            Desk::Away | Desk::Closing => {
                self.desk = Desk::Rest;
                for s in &mut self.screens {
                    s.uncover();
                }
                self.windows();
                self.look_around();
            }
            Desk::Rest | Desk::Peek => {}
        }
    }
}
