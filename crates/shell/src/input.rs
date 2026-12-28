//! The mouse and the keyboard.
use crate::acts::At;
use crate::app::{App, Tick};
use crate::overlay::{Cargo, Panel, Side, Slot};
use crate::state::*;
use crate::surface::Place;
use crate::ui::{moves::When, Role};
use crate::uia::Ask;
use crate::views::topic;
use crate::win::{self, Button, Ev};
use smooth_core::config::{Bar, Hide, Island};
use smooth_core::edit::{Move, TextBox};
use smooth_core::i18n::tr;
use smooth_core::layout::{drop_index, move_item};
use smooth_core::{rect, Rect};
use smooth_platform::{audio, clipboard, keys, util, wins};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

fn slider_value(s: &Slide, r: Rect, x: f32) -> f32 {
    let inset = s.inset(r.h);
    ((x - r.x - inset) / (r.w - 2.0 * inset)).clamp(0.0, 1.0)
}

/// What the held mouse button is doing. Screens are given by their input window.
pub enum Grab {
    None,
    /// Pressed on a place; it counts when released on the same one.
    Press {
        win: isize,
        slot: Slot,
        place: Place,
        label: String,
        button: Button,
        x: f32,
        y: f32,
        drag: Option<String>,
        take: Option<u64>,
    },
    /// The slider and its box.
    Slide(Slide, Rect, Slot, Place),
    Text(Field, Slot),
    /// A scroll bar, and how far below the top of its handle.
    Scroll(Slot, f32),
    /// An app being moved along the bar.
    App(String, isize),
    Island(Island),
    /// A window hanging on the pointer by its picture.
    Window,
    /// A window on its way from one desktop to another: which, from where, and the window that listens.
    Tab(isize, usize, isize),
}

/// Pointer travel that turns a click into a drag.
const APP_DRAG: f32 = 5.0;
const ISLAND_DRAG: f32 = 9.0;
const TAKE_DRAG: f32 = 6.0;
/// A click on a preview may be a hurried one.
const WINDOW_DRAG: f32 = 14.0;
const TAB_DRAG: f32 = 8.0;
/// How far one notch of the wheel scrolls.
const NOTCH: f32 = 92.0;

impl App {
    fn index(&self, win: isize) -> Option<usize> {
        self.screens.iter().position(|s| s.input == win)
    }

    pub fn input(&mut self, e: Ev) {
        match e {
            Ev::Move(h, x, y) => self.moved(h, x, y),
            Ev::Mouse(down) => self.edge_button(down),
            Ev::Leave(h) => {
                self.warm_button(h, None);
                if matches!(self.grab, Grab::None) {
                    self.warm_rail(None);
                }
                // Automatic checks only pretend to have a pointer, so Windows says it is not here.
                if matches!(self.grab, Grab::None) && !self.run.hands_off {
                    if let Some(n) = self.index(h) {
                        self.point(n, None);
                    }
                }
            }
            Ev::Press(h, b, x, y) => self.press(h, b, x, y),
            Ev::Release(h, b, x, y) => self.release(h, b, x, y),
            // Letting go ourselves also reports this, perhaps after the next press.
            Ev::Lost if !win::captured() => self.let_go(),
            Ev::Wheel(h, d, x, y) => self.wheel(h, d, x, y),
            Ev::Key(k, held) => self.key_down(k, held),
            Ev::Char(c) => self.typed(c),
            Ev::Word(s, done) => self.write(|t| if done { t.commit(&s) } else { t.compose(&s) }),
            _ => {}
        }
    }

    // The mouse.

    /// The pointer moved on screen `n`; if the bar is away, see whether it is being called.
    fn at_the_edge(&mut self, n: usize) {
        // What is full screen has the edge to itself: a video has buttons there, and in a game the
        // pointer goes anywhere without being seen.
        if self.st.cfg.bar.hide == Hide::Button || self.screens[n].side == Side::Here || self.waiting(Tick::Reveal) || self.covered.contains(&self.screens[n].m.id) || !self.at_edge(&self.screens[n]) {
            return;
        }
        let x = self.screens[n].point(self.last.0 - self.screens[n].m.x, 0).0;
        self.screens[n].touched(&self.st, self.motion, x);
        self.after(Tick::Reveal, 30);
    }
    /// The button that has come up with the bar answers to the pointer.
    fn warm_button(&mut self, h: isize, at: Option<(i32, i32)>) {
        let Some(n) = self.index(h) else { return };
        let hot = at.is_some_and(|(x, y)| self.on_button(n, x, y));
        if self.screens[n].button_hot != hot {
            self.screens[n].button_hot = hot;
            self.dirty |= topic::BUTTON;
        }
    }
    fn on_button(&self, n: usize, x: i32, y: i32) -> bool {
        self.screens[n].button_box(&self.st).is_some_and(|r| r.contains(x as f32, y as f32))
    }
    fn moved(&mut self, h: isize, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        let pos = (self.screens[n].m.x + x, self.screens[n].m.y + y);
        self.last = pos;
        if self.switch_cursor.is_some() && pointer_moved(&mut self.switch_cursor, pos) && matches!(self.hover, Some((_, Slot::Sheet, _))) {
            // Re-evaluate hover if a synthetic move already cached the spot under the still cursor.
            self.hover = None;
        }
        if matches!(self.grab, Grab::Window) {
            return self.haul();
        }
        self.at_the_edge(n);
        self.warm_button(h, Some((x, y)));
        let (x, y) = self.screens[n].point(x, y);
        match &self.grab {
            Grab::None => {
                self.point(n, Some((x, y)));
                self.point_clip();
                let rail = self.rail_at(n, x, y).map(|(slot, _)| (h, slot));
                self.warm_rail(rail);
            }
            Grab::Press { slot, place, x: px, y: py, take: Some(id), button: Button::Left, .. } => {
                if (x - px).hypot(y - py) > TAKE_DRAG {
                    let (id, slot, place, scale) = (*id, *slot, *place, self.screens[n].scale);
                    self.grab = Grab::None;
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                    self.point(n, None);
                    self.take_out(id, scale);
                }
            }
            Grab::Press { slot, place, x: px, y: py, drag, button, .. } => {
                let far = (x - px).hypot(y - py);
                if *button != Button::Left {
                    return;
                }
                match (slot, drag.clone()) {
                    (Slot::Bar(Island::Apps), Some(key)) if far > APP_DRAG => {
                        let place = *place;
                        self.hide_tip();
                        self.feel(n, Slot::Bar(Island::Apps), place, None);
                        self.grab = Grab::App(key, h);
                        self.drag_app(n, x);
                    }
                    (Slot::Bar(i), None) if far > ISLAND_DRAG && !matches!(i, Island::Pill | Island::Desktop) && self.shown.panel.is_none() => {
                        let i = *i;
                        let place = *place;
                        self.hide_tip();
                        self.squeeze(n, Slot::Bar(i), false);
                        self.feel(n, Slot::Bar(i), place, None);
                        self.grab = Grab::Island(i);
                        self.drag_island(n, i, x);
                    }
                    (Slot::Pop, None) if far > WINDOW_DRAG && matches!(self.panel(), Some(What::Windows(_))) => {
                        let (place, px, py) = (*place, *px, *py);
                        let Some((Act::Window(win), r)) = self.screens[n].spot(Slot::Pop, place).map(|(s, r)| (s.act.clone(), r)) else { return };
                        let home = self.screens[n].nest(&self.st).unwrap_or_default();
                        self.feel(n, Slot::Pop, place, None);
                        self.close(false);
                        self.point(n, None);
                        // An earlier press does not count.
                        util::pressed(VK_ESCAPE);
                        self.grab = Grab::Window;
                        self.shown.cargo = Some(Cargo { win, at: self.last, grip: (px - r.x, py - r.y), size: (r.w, r.h), home, to: None });
                        self.haul();
                    }
                    (Slot::Sheet, None) if far > TAB_DRAG && self.st.switch_mode == SwitchMode::WinTab && self.st.desktops.pending.is_none() && self.st.desktops.list.len() > 1 => {
                        let (place, px, py) = (*place, *px, *py);
                        let taken = match self.screens[n].spot(Slot::Sheet, place).map(|(s, _)| &s.act) {
                            Some(Act::Window(w)) => Some((*w, self.st.desktops.shown)),
                            Some(Act::Browse(_)) => crate::views::fold::icon_at(&self.st, self.screens[n].ctx, px, py),
                            _ => None,
                        };
                        let Some((win, from)) = taken else { return };
                        let Some(w) = self.st.desk_windows(from).iter().find(|w| w.hwnd == win) else { return };
                        let _ = self.screens[n].pick_tab(&self.st, self.motion, w, px, py);
                        self.feel(n, Slot::Sheet, place, None);
                        self.point(n, None);
                        self.grab = Grab::Tab(win, from, h);
                        self.drag_tab(n, x, y);
                    }
                    _ => {}
                }
            }
            Grab::Slide(s, r, ..) => {
                let (s, r) = (s.clone(), *r);
                self.st.sliding = true;
                self.slide(&s, r, x);
            }
            Grab::Text(f, slot) => {
                let (f, slot) = (*f, *slot);
                self.place_caret(n, slot, f, x, true);
            }
            Grab::Scroll(slot, grip) => {
                let (slot, grip) = (*slot, *grip);
                self.scroll_to(n, slot, grip, y);
            }
            Grab::App(..) => self.drag_app(n, x),
            Grab::Island(i) => {
                let i = *i;
                self.drag_island(n, i, x);
            }
            Grab::Window => {}
            Grab::Tab(..) => self.drag_tab(n, x, y),
        }
    }

    /// The window on the pointer follows it, and where it would go is marked.
    pub fn haul(&mut self) {
        let Some(mut c) = self.shown.cargo else { return };
        // The keyboard belongs to another program, so nobody tells us about its keys.
        self.later(Tick::Haul, 60);
        if util::pressed(VK_ESCAPE) || !wins::exists(c.win) {
            win::capture(None);
            return self.let_go();
        }
        c.at = self.last;
        let (x, y) = c.at;
        let glass = |s: &crate::overlay::Overlay| {
            let (x, y) = s.point(x - s.m.x, y - s.m.y);
            s.hit(&self.st, x, y).is_some()
        };
        let back = c.home.contains(x as f32, y as f32) || self.screens.iter().any(glass);
        c.to = if back { None } else { wins::landing(c.win, x, y) };
        self.shown.cargo = Some(c);
        if self.dirty == 0 {
            // Nothing else has changed, so there is no need to look at everything.
            self.aside();
            for s in &mut self.screens {
                if s.haul(&self.st, self.motion, Some(&c), 0).is_err() {
                    self.dirty |= topic::VIEW;
                }
            }
        }
    }
    fn drop_window(&mut self) {
        self.dirty |= topic::VIEW;
        let Some((win, to)) = self.shown.cargo.take().and_then(|c| Some((c.win, c.to?))) else { return };
        if wins::move_to(win, &to) {
            if !self.run.hands_off {
                wins::front(win);
            }
            self.after(Tick::Windows, 200);
        } else {
            self.say(tr("This window stays where it is"), tr("It runs as administrator, so Windows does not let others move it."));
        }
    }

    /// The pointer is at a point of screen `n`, or has left it.
    pub fn point(&mut self, n: usize, at: Option<(f32, f32)>) {
        let win = self.screens[n].input;
        let hit = at.and_then(|(x, y)| self.screens[n].hit(&self.st, x, y)).map(|(s, p)| (win, s, p));
        self.pointer = at.map(|(x, y)| (win, x, y));
        if self.panel() == Some(&What::Switcher) {
            let _ = self.screens[n].with(&self.st, self.motion, Slot::Sheet, |cx, s| {
                let local = at.and_then(|(x, y)| s.local(x, y));
                s.page.glint(cx, local)
            });
        }
        let over_apps = matches!(hit, Some((_, Slot::Bar(Island::Apps), _)));
        if hit == self.hover {
            if let (true, Some((x, _))) = (over_apps, at) {
                self.screens[n].lens_to(x);
            }
            return;
        }
        let was = std::mem::replace(&mut self.hover, hit);
        // The slit opens under the pointer.
        let slit = matches!(hit, Some((_, Slot::Bar(Island::Desktop), _))).then(|| self.screens[n].m.id);
        if self.st.slit != slit {
            self.st.slit = slit;
            self.dirty |= topic::SLIT;
        }
        // Another surface than before: that one loses its highlight.
        if let Some((w, slot, _)) = was.filter(|w| hit.is_none_or(|h| (h.0, h.1) != (w.0, w.1))) {
            if let Some(k) = self.index(w) {
                let _ = self.screens[k].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, None));
                if let Slot::Bar(i) = slot {
                    self.screens[k].lift(&self.st, i, false, self.motion);
                }
                if slot == Slot::Bar(Island::Apps) {
                    self.screens[k].magnify(None, self.motion);
                }
            }
        }
        if let Some((_, slot, place)) = hit {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                s.page.hover(cx, place)?;
                if let Some(p) = place {
                    s.page.play(cx, p, When::Enter)?;
                }
                windows::core::Result::Ok(())
            });
            if let (Slot::Bar(i), true) = (slot, was.is_none_or(|w| (w.0, w.1) != (win, slot))) {
                self.screens[n].lift(&self.st, i, true, self.motion);
            }
            if over_apps && !matches!(was, Some((w, Slot::Bar(Island::Apps), _)) if w == win) {
                self.screens[n].magnify(at.map(|a| a.0), self.motion);
            }
        }
        self.hide_tip();
        let spot = hit.and_then(|(_, s, p)| self.screens[n].surface(s)?.page.spot(p?));
        win::text_cursor(spot.is_some_and(|s| s.role == Role::Field));
        let act = spot.map(|s| &s.act);
        if self.st.switch_mode == SwitchMode::WinTab {
            let hover = match act {
                Some(Act::Browse(i)) => Some(*i),
                _ => None,
            };
            if self.st.desktops.hover != hover {
                self.st.desktops.hover = hover;
                self.dirty |= topic::VIEW;
            }
        }
        // Pointing chooses in the switcher only after the cursor has moved.
        if let (Some(What::Switcher), Some(Act::Window(w) | Act::CloseWindow(w))) = (self.panel(), act) {
            if self.switch_cursor.is_none() {
                if let Some(i) = self.st.switch.iter().position(|x| x == w).filter(|i| *i != self.st.selected) {
                    self.st.selected = i;
                    self.dirty |= topic::VIEW;
                }
            }
        }
        // Whoever has just called the bar is still looking for something, not pointing at it.
        let calling = self.revealed.is_some() && self.screens.iter().any(|s| self.at_edge(s));
        let rest = if calling { 1000 } else { 450 };
        let windows = match act {
            Some(Act::App(id)) if matches!(hit, Some((_, Slot::Bar(_), _))) => self.st.tasks.iter().find(|t| t.id == *id).filter(|t| !t.windows.is_empty()).map(|t| &t.id),
            _ => None,
        };
        let tip = windows.is_none() && spot.is_some_and(|s| s.tip.is_some());
        if self.soft {
            let over_it = matches!(hit, Some((_, s, _)) if s == Slot::Pop || matches!(s, Slot::Bar(i) if self.panel().and_then(crate::overlay::panel_owner) == Some(i)));
            match (windows, self.panel()) {
                (Some(a), Some(What::Windows(b))) if a == b => self.cancel(Tick::Unhover),
                // From one app to the next without waiting.
                (Some(_), Some(What::Windows(_))) => {
                    self.cancel(Tick::Unhover);
                    self.after(Tick::Tip, 60);
                }
                _ if over_it => self.cancel(Tick::Unhover),
                _ => self.after(Tick::Unhover, 260),
            }
            if tip {
                self.after(Tick::Tip, rest);
            }
        } else if self.shown.panel.is_none() && matches!(act, Some(Act::Open(What::Shot))) {
            // Long enough for a pointer that only passes by.
            self.after(Tick::Tip, 140);
        } else if windows.is_some() && self.shown.panel.is_none() || tip {
            self.after(Tick::Tip, rest);
        }
    }
    fn hide_tip(&mut self) {
        self.cancel(Tick::Tip);
        if self.shown.tip.take().is_some() {
            self.dirty |= topic::VIEW;
        }
    }
    /// The pointer has rested on something long enough.
    pub fn show_tip(&mut self) {
        let Some((win, slot, Some(place))) = self.hover else { return };
        let Some(n) = self.index(win) else { return };
        if !matches!(self.grab, Grab::None) || self.shown.menu.is_some() {
            return;
        }
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        let mon = self.screens[n].m.id;
        if let (Act::App(id), Slot::Bar(_)) = (&s.act, slot) {
            if self.st.tasks.iter().any(|t| t.id == *id && !t.windows.is_empty()) {
                if self.soft || self.shown.panel.is_none() {
                    self.open_soft(What::Windows(id.clone()), mon, r);
                }
                return;
            }
        }
        if matches!(s.act, Act::Open(What::Shot)) && self.shown.panel.is_none() {
            return self.open_soft(What::Shot, mon, r);
        }
        if let Some(t) = s.tip.filter(|t| !t.is_empty()) {
            if self.soft {
                self.close(false);
            }
            self.shown.tip = Some(Panel { what: What::Tip(t), monitor: mon, from: r });
            self.dirty |= topic::VIEW;
        }
    }

    fn press(&mut self, h: isize, button: Button, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::Window) {
            // Any other button means "never mind".
            win::capture(None);
            return self.let_go();
        }
        let on_button = self.on_button(n, x, y);
        let (x, y) = self.screens[n].point(x, y);
        self.point(n, Some((x, y)));
        self.hide_tip();
        self.show_focus(None);
        let hit = self.screens[n].hit(&self.st, x, y);
        if self.st.switch_mode == SwitchMode::WinTab && !matches!(hit, Some((Slot::Sheet, Some(_)))) {
            if self.screens[n].surface(Slot::Sheet).is_some_and(|s| s.rect.contains(x, y)) {
                return;
            }
            return self.close(true);
        }
        if self.shown.menu.is_some() && !matches!(hit, Some((Slot::Menu, _))) {
            self.close_menu();
            // The menu was in the way of whatever is under it: this click only closed it.
            return;
        }
        if let (Button::Left, Some((slot, grip))) = (button, self.rail_at(n, x, y)) {
            win::capture(Some(h));
            self.grab = Grab::Scroll(slot, grip);
            return self.scroll_to(n, slot, grip, y);
        }
        let Some((slot, place)) = hit else {
            if let (true, Button::Left, Some(b)) = (on_button, button, self.screens[n].button) {
                self.close(true);
                self.put_button(n, b.click());
            }
            return;
        };
        let Some((spot, r)) = place.and_then(|p| self.screens[n].spot(slot, p)).map(|(s, r)| (s.clone(), r)) else {
            // On an empty part of the bar the right button still means the bar's menu.
            if self.is_island(n, slot) && button == Button::Right {
                self.open_menu(What::Menu(Menu::Bar), self.screens[n].m.id, x, y);
            } else {
                self.set_field(self.home_field());
            }
            return;
        };
        let place = place.unwrap();
        // A tray right-click hands focus over on release, after the click is confirmed.
        if button != Button::Right || !matches!(spot.alt, Act::TrayMenu(_)) {
            self.resume_tray_input(h);
        }
        // Using a panel that opened by itself makes it stay, and gives it the keyboard.
        if self.soft && button == Button::Left && matches!(spot.act, Act::Field(_)) {
            self.keep_open(h);
        }
        win::capture(Some(h));
        self.grab = match (&spot.act, button) {
            (Act::Slide(s), Button::Left) => {
                self.slide(s, r, x);
                Grab::Slide(s.clone(), r, slot, place)
            }
            (Act::Field(f), Button::Left) => {
                self.activate_icon(n, slot, place);
                self.set_field(Some(*f));
                self.place_caret(n, slot, *f, x, win::held(VK_SHIFT));
                Grab::Text(*f, slot)
            }
            _ => {
                if button == Button::Left && slot == Slot::Bar(Island::Desktop) {
                    self.after(Tick::Peek, crate::desk::HOLD);
                } else if button == Button::Left && matches!(slot, Slot::Bar(_)) {
                    self.squeeze(n, slot, true);
                }
                self.feel(n, slot, place, Some((x, y)));
                let opens = |a: &Act| if let Act::Open(w) | Act::Toggle(w) = a { Some(w.clone()) } else { None };
                self.next = (button == Button::Right).then_some(&spot.alt).and_then(opens).or_else(|| opens(&spot.act));
                if self.next.is_some() {
                    self.after(Tick::Ready, 0);
                }
                Grab::Press { win: h, slot, place, label: spot.label.clone(), button, x, y, drag: spot.drag.clone(), take: spot.take }
            }
        };
    }
    /// What was pressed gives way and lights up at that point; `None` when it is let go.
    fn feel(&mut self, n: usize, slot: Slot, place: Place, at: Option<(f32, f32)>) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.press(cx, place, at.map(|(x, y)| (x - s.rect.x, y - s.rect.y))));
    }
    /// A panel that has grown out of an island takes its place, but is not the bar.
    fn is_island(&self, n: usize, slot: Slot) -> bool {
        matches!(slot, Slot::Bar(_)) && matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(_)))
    }
    /// The glass gives way a little under the finger.
    fn squeeze(&mut self, n: usize, slot: Slot, down: bool) {
        let on = if down { self.motion.feedback() } else { self.motion.bounce() };
        let island = matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(i)) if *i != Island::Apps);
        // Letting go always counts, whatever the island has become since.
        if !down || island && !self.motion.reduced {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| s.glass.press(down, on));
        }
    }

    fn activate_icon(&mut self, n: usize, slot: Slot, place: Place) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.play(cx, place, When::Activate));
    }

    fn release(&mut self, h: isize, button: Button, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::Window) {
            self.moved(h, x, y);
        }
        let (x, y) = self.screens[n].point(x, y);
        let monitor = self.screens[n].m.id;
        let mut grab = std::mem::replace(&mut self.grab, Grab::None);
        win::capture(None);
        if self.peeked() {
            if let Grab::Press { slot, place, .. } = std::mem::replace(&mut grab, Grab::None) {
                self.feel(n, slot, place, None);
            }
        }
        match grab {
            Grab::Press { win, slot, place, label, button: b, .. } if win == h && b == button => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
                let hit = self.screens[n].hit(&self.st, x, y);
                let Some((spot, from)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
                // The page may have changed in the meantime; then this is a different button.
                if hit != Some((slot, Some(place))) || spot.label != label {
                    return;
                }
                if button == Button::Left || button == Button::Right && !matches!(spot.alt, Act::None) {
                    self.activate_icon(n, slot, place);
                }
                let at = At { monitor, slot, from, x, y };
                match button {
                    Button::Left => self.act(spot.act, at),
                    Button::Right => {
                        // The menu is about this one, so the card next to the results should be too.
                        if let Act::Result(i) = spot.act {
                            self.st.selected = i;
                            self.dirty |= topic::SEARCH;
                        }
                        let act = match (&spot.alt, slot) {
                            (Act::None, _) if self.is_island(n, slot) => Act::Open(What::Menu(Menu::Bar)),
                            (Act::TrayMenu(i), _) if win::held(VK_SHIFT) => {
                                let Some(icon) = self.st.tray.get(*i) else { return };
                                let pid = smooth_platform::tray::owner_pid(icon);
                                let end = (pid != 0 && !wins::is_shell(pid)).then_some(pid);
                                Act::Open(What::Menu(Menu::Tray(end, icon.pin_key.clone())))
                            }
                            _ => spot.alt,
                        };
                        self.act(act, at);
                    }
                    Button::Middle => match spot.act {
                        Act::App(id) if slot == Slot::Bar(Island::Apps) && self.st.cfg.bar.middle_click_closes => self.act(Act::CloseApp(id), at),
                        Act::App(id) => self.act(Act::NewWindow(id), at),
                        Act::Window(w) => self.act(Act::CloseWindow(w), at),
                        Act::CloseWindow(w) if self.panel() == Some(&What::Switcher) => self.act(Act::CloseWindow(w), at),
                        _ => {}
                    },
                }
            }
            Grab::Press { slot, place, .. } => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
            }
            Grab::Slide(s, _, slot, place) => {
                self.slide_end(&s);
                if matches!(s, Slide::Volume) {
                    self.activate_icon(n, slot, place);
                }
            }
            Grab::App(id, _) => self.drop_app(n, &id),
            Grab::Island(..) => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Window => self.drop_window(),
            Grab::Tab(win, from, _) => self.drop_tab(n, win, from, Some((x, y))),
            _ => {}
        }
        // What was pressed may have taken the bar off this screen.
        if let Some(n) = self.screens.iter().position(|s| s.m.id == monitor) {
            self.point(n, Some((x, y)));
        }
    }
    /// The button was released where we could not see it.
    pub fn let_go(&mut self) {
        self.peeked();
        match std::mem::replace(&mut self.grab, Grab::None) {
            Grab::None => {}
            Grab::Press { win, slot, place, .. } => {
                if let Some(n) = self.index(win) {
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                }
            }
            Grab::Slide(s, ..) => self.slide_end(&s),
            Grab::App(id, win) => {
                if let Some(n) = self.index(win) {
                    self.drop_app(n, &id);
                }
            }
            Grab::Island(..) => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Window => {
                self.shown.cargo = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Tab(win, from, h) => {
                if let Some(n) = self.index(h) {
                    self.drop_tab(n, win, from, None);
                }
            }
            Grab::Text(..) | Grab::Scroll(..) => {}
        }
    }

    fn slide(&mut self, s: &Slide, r: Rect, x: f32) {
        self.slide_to(s, slider_value(s, r, x));
    }
    pub fn slide_to(&mut self, s: &Slide, v: f32) {
        match s {
            Slide::Volume => {
                if self.st.sound.muted && v > 0.0 {
                    let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                }
                (self.st.sound.volume, self.st.sound.muted) = (v, false);
                let _ = self.to.audio.send(audio::Cmd::Volume(v));
                self.dirty |= topic::SOUND;
            }
            Slide::App(exe) => {
                for x in self.st.sound.sessions.iter_mut().filter(|x| x.exe == *exe) {
                    x.volume = v;
                }
                let _ = self.to.audio.send(audio::Cmd::Session(exe.clone(), v));
                self.dirty |= topic::SOUND;
            }
            Slide::Brightness(m) => {
                for x in self.st.screens.iter_mut().filter(|x| x.monitor == *m) {
                    x.level = v;
                }
                let _ = self.to.light.send(smooth_platform::power::Cmd::Set(*m, v));
                self.dirty |= topic::SOUND;
            }
            Slide::Seek => {
                if let Some(t) = &mut self.st.track {
                    (t.position, t.at) = (t.duration * v as f64, Instant::now());
                    self.dirty |= topic::MEDIA;
                }
            }
            Slide::Tint => self.set(|c| c.look.tint = 0.3 + 0.65 * v),
            Slide::IconSize => self.set(|c| c.bar.icon_size = (Bar::ICON_SIZE_MIN + (Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN) * v).round()),
        }
    }
    fn slide_end(&mut self, s: &Slide) {
        self.st.sliding = false;
        // A song is moved once, when the finger lifts.
        if let (Slide::Seek, Some(t)) = (s, &self.st.track) {
            let _ = self.to.media.send(smooth_platform::media::Cmd::Seek(t.position));
        }
    }

    fn drag_app(&mut self, n: usize, x: f32) {
        let Grab::App(id, _) = &self.grab else { return };
        let id = id.clone();
        let scale = self.screens[n].scale;
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |_, s| {
            s.page.held = Some(id.clone());
            s.page.carry(&id, x - s.rect.x, scale)
        });
        // The others make room.
        let Some(s) = self.screens[n].surface(Slot::Bar(Island::Apps)) else { return };
        let centres: Vec<(String, f32)> = s.page.out.spots.iter().filter_map(|p| Some((p.drag.clone()?, p.r.cx() + s.rect.x))).collect();
        let Some(from) = centres.iter().position(|c| c.0 == id) else { return };
        let to = drop_index(&centres.iter().map(|c| c.1).collect::<Vec<_>>(), from, x);
        if to != from {
            let place = |st: &State, k: &str| st.order.iter().position(|o| o == k);
            if let (Some(a), Some(b)) = (place(&self.st, &id), place(&self.st, &centres[to].0)) {
                move_item(&mut self.st.order, a, b);
                self.windows();
            }
        }
    }
    fn drop_app(&mut self, n: usize, _id: &str) {
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |_, s| s.page.held = None);
        self.dirty |= topic::APPS;
        let pins: Vec<String> = self.st.order.iter().filter(|o| self.st.pins().contains(o)).cloned().collect();
        if pins != self.st.pins() {
            self.set(|c| c.bar.pins = Some(pins));
        }
    }
    fn drag_island(&mut self, n: usize, i: Island, x: f32) {
        self.shown.held = Some((i, x));
        self.dirty |= topic::VIEW;
        // The first island to the right of the pointer comes after it.
        let next = self.screens[n].bar.iter().filter(|b| b.0 != i && b.1.rect.cx() > x).min_by(|a, b| a.1.rect.x.total_cmp(&b.1.rect.x)).map(|b| b.0);
        let mut order = self.st.cfg.bar.order.clone();
        order.retain(|o| *o != i);
        let at = next.and_then(|k| order.iter().position(|o| *o == k)).unwrap_or(order.len());
        order.insert(at, i);
        if order != self.st.cfg.bar.order {
            self.set(|c| c.bar.order = order);
        }
    }

    fn wheel(&mut self, h: isize, delta: i32, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        let (x, y) = self.screens[n].point(x, y);
        let Some((slot, _)) = self.screens[n].hit(&self.st, x, y) else { return };
        let bar = matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(Island::Pill | Island::Status)));
        if bar {
            // Fine wheels send many small steps.
            self.turned += delta;
            let steps = self.turned / 60;
            if steps != 0 {
                self.turned -= steps * 60;
                self.volume(steps);
            }
            return;
        }
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let what = s.what.clone();
            s.page.scroll(cx, &what, -delta as f32 / 120.0 * NOTCH)
        });
        self.hover = None;
        self.point(n, Some((x, y)));
        self.point_clip();
    }
    /// The scroll bar at a point, and where on its handle that is.
    fn rail_at(&self, n: usize, x: f32, y: f32) -> Option<(Slot, f32)> {
        let (slot, _) = self.screens[n].hit(&self.st, x, y).filter(|h| h.1.is_none())?;
        let s = self.screens[n].surface(slot)?;
        Some((slot, s.page.grip(x - s.rect.x, y - s.rect.y)?))
    }
    fn scroll_to(&mut self, n: usize, slot: Slot, grip: f32, y: f32) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let what = s.what.clone();
            s.page.drag(cx, &what, y - s.rect.y, grip)
        });
        self.hover = None;
    }
    fn warm_rail(&mut self, at: Option<(isize, Slot)>) {
        let was = std::mem::replace(&mut self.rail, at);
        for (on, (win, slot)) in [(false, was.filter(|w| at != Some(*w))), (true, at)].into_iter().filter_map(|(on, r)| Some((on, r?))) {
            if let Some(n) = self.index(win) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.warm(cx, on));
            }
        }
    }
    /// Louder or quieter, and show how much.
    pub fn volume(&mut self, steps: i32) {
        let _ = self.to.audio.send(audio::Cmd::Step(steps));
        self.st.sound.volume = (self.st.sound.volume + steps as f32 / 100.0).clamp(0.0, 1.0);
        if steps > 0 {
            self.st.sound.muted = false;
        }
        self.volume_shown();
    }
    fn volume_shown(&mut self) {
        self.st.volume_until = Some(Instant::now() + Duration::from_millis(1500));
        self.dirty |= topic::SOUND | topic::PILL;
    }

    // Text.

    /// The field that has the caret when nothing else does.
    fn home_field(&self) -> Option<Field> {
        match self.panel()? {
            What::Switcher if self.st.switch_mode == SwitchMode::WinTab => Some(Field::Filter),
            What::Start => Some(Field::Search),
            What::Clips => Some(Field::Clips),
            _ => None,
        }
    }
    pub fn set_field(&mut self, f: Option<Field>) {
        if self.st.field == f {
            return;
        }
        self.commit_field();
        self.end_word();
        self.st.field = f;
        if let Some(f) = f {
            self.st.drafts.entry(f).or_default();
        }
        self.dirty |= topic::EDIT;
    }
    /// What an input method was working on stays where it is, and must not come back in another field.
    fn end_word(&mut self) {
        if let Some(t) = self.st.field.and_then(|f| self.st.drafts.get_mut(&f)).filter(|t| t.loose.is_some()) {
            t.loose = None;
            if let Some(s) = self.screen(self.st.monitor) {
                win::end_word(s.input, false);
            }
        }
    }
    fn place_caret(&mut self, n: usize, slot: Slot, f: Field, x: f32, select: bool) {
        let Some((left, size)) = self.screens[n].surface(slot).and_then(|s| s.page.edit(f).map(|(r, q)| (r.x + s.rect.x, q))) else { return };
        let sh = self.gfx.shared.clone();
        let Some(t) = self.st.drafts.get_mut(&f) else { return };
        let shown = if f == Field::WifiPassword { "•".repeat(t.len()) } else { t.text.clone() };
        t.place(sh.char_at(&shown, size, 400, x - left), select);
        self.dirty |= topic::EDIT;
    }
    /// Typing into a field; `true` when it changed the text.
    fn edit_key(&mut self, f: Field, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        let host = self.link_host();
        let t = self.st.drafts.entry(f).or_default();
        let before = t.text.clone();
        match k {
            VK_LEFT => t.go(if ctrl { Move::WordLeft } else { Move::Left }, shift),
            VK_RIGHT => t.go(if ctrl { Move::WordRight } else { Move::Right }, shift),
            VK_HOME => t.go(Move::Start, shift),
            VK_END => t.go(Move::End, shift),
            VK_BACK => t.delete(if ctrl { Move::WordLeft } else { Move::Left }),
            VK_DELETE => t.delete(if ctrl { Move::WordRight } else { Move::Right }),
            VK_A if ctrl => t.select_all(),
            VK_C | VK_X | VK_INSERT if ctrl && !(k == VK_INSERT && shift) => {
                let s = t.selected();
                // A password is never copied out.
                if !s.is_empty() && f != Field::WifiPassword {
                    clipboard::write(host, &clipboard::Clip::Text(s));
                    if k == VK_X {
                        t.insert("");
                    }
                }
            }
            // Shift+Insert is how some input methods hand over a word.
            _ if (k == VK_V && ctrl) || (k == VK_INSERT && shift) => {
                if let Some(clipboard::Clip::Text(s)) = clipboard::read(host) {
                    t.insert(&s);
                }
            }
            _ => return false,
        }
        self.dirty |= topic::EDIT;
        self.st.drafts[&f].text != before
    }
    pub fn typed(&mut self, c: char) {
        if !c.is_control() {
            self.write(|t| t.insert(c.encode_utf8(&mut [0; 4])));
        }
    }
    fn write(&mut self, how: impl FnOnce(&mut TextBox)) {
        if self.shown.menu.is_some() {
            return;
        }
        if self.st.field.is_none() {
            self.set_field(self.home_field());
        }
        let Some(f) = self.st.field else { return };
        let t = self.st.drafts.entry(f).or_default();
        let before = t.text.clone();
        how(t);
        if t.text == before {
            return;
        }
        self.show_focus(None);
        self.dirty |= topic::EDIT;
        self.edited(f);
    }
    /// The text of a field is different now.
    pub fn edited(&mut self, f: Field) {
        match f {
            Field::Search => {
                (self.st.results, self.st.selected) = (crate::search::results(&self.st, self.st.draft(f)), 0);
                self.later(Tick::Files, 120);
                self.dirty |= topic::SEARCH;
            }
            Field::Town => self.later(Tick::Towns, 350),
            Field::Filter => self.filter_switcher(),
            Field::Clips => self.first_clip(),
            _ => {}
        }
    }

    // The keyboard.

    fn key_down(&mut self, k: u16, held: win::Held) {
        let k = VIRTUAL_KEY(k);
        if self.st.switch_mode == SwitchMode::WinTab {
            if self.st.desktops.pending.is_some() && k != VK_ESCAPE {
                return;
            }
            if matches!(self.grab, Grab::Tab(..)) {
                if k == VK_ESCAPE {
                    win::capture(None);
                    self.let_go();
                }
                return;
            }
            let i = self.st.desktops.shown;
            // While a name is typed the keys belong to it.
            if self.st.field == Some(Field::DeskName) {
                match k {
                    VK_RETURN | VK_TAB | VK_ESCAPE => {
                        if k == VK_ESCAPE {
                            self.st.desktops.renaming = None;
                        }
                        self.set_field(Some(Field::Filter));
                        self.dirty |= topic::VIEW;
                    }
                    _ => {
                        self.edit_key(Field::DeskName, k, held.ctrl, held.shift);
                    }
                }
                return;
            }
            return match k {
                VK_RETURN if held.ctrl => self.go_desktop(None, false),
                VK_LEFT if held.ctrl => self.browse(i.saturating_sub(1)),
                VK_RIGHT if held.ctrl => self.browse(i + 1),
                VK_PRIOR => self.browse(i.saturating_sub(1)),
                VK_NEXT => self.browse(i + 1),
                VK_ESCAPE | VK_TAB | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_RETURN | VK_DELETE => self.switch_key(k, held.shift),
                VIRTUAL_KEY(0x31..=0x39) if self.st.draft(Field::Filter).is_empty() => self.switch_key(k, held.shift),
                _ => {
                    if self.edit_key(Field::Filter, k, held.ctrl, held.shift) {
                        self.filter_switcher()
                    }
                }
            };
        }
        let win::Held { ctrl, shift, .. } = held;
        if self.shown.panel.is_none() && self.shown.menu.is_none() {
            return;
        }
        let menu = self.shown.menu.is_some();
        let searching = self.panel() == Some(&What::Start) && !self.st.draft(Field::Search).trim().is_empty();
        match k {
            VK_ESCAPE if menu => return self.close_menu(),
            VK_ESCAPE => {
                match self.st.field {
                    Some(f) if !self.st.draft(f).is_empty() && matches!(f, Field::Search | Field::Filter | Field::Clips) => {
                        self.end_word();
                        self.st.drafts.insert(f, TextBox::default());
                        self.dirty |= topic::EDIT;
                        self.edited(f);
                    }
                    Some(Field::WifiPassword) => {
                        self.set_field(None);
                        self.forget_password();
                        self.dirty |= topic::VIEW;
                    }
                    _ => self.close(true),
                }
                return;
            }
            _ if self.clips_key(k, ctrl) => return,
            VK_TAB => return self.step(if shift { -1 } else { 1 }),
            VK_UP | VK_DOWN if menu => return self.step(if k == VK_UP { -1 } else { 1 }),
            VK_UP | VK_DOWN if searching && self.focus.is_none() => {
                let n = self.st.results.len().min(crate::views::start::ROWS);
                if n > 0 {
                    self.st.selected = (self.st.selected + if k == VK_UP { n - 1 } else { 1 }) % n;
                    self.dirty |= topic::SEARCH;
                }
                return;
            }
            VK_RETURN if self.focus.is_none() => {
                if searching {
                    let hit = self.st.results.get(self.st.selected).cloned();
                    if let Some(h) = hit {
                        let admin = h.more.iter().find(|m| ctrl && matches!(m.2, Act::Admin(_))).map(|m| m.2.clone());
                        if let Some((n, slot)) = self.front() {
                            if let Some(i) = self.screens[n].surface(slot).and_then(|s| s.page.out.spots.iter().position(|s| matches!(s.act, Act::Result(i) if i == self.st.selected))) {
                                self.activate_icon(n, slot, Place::Chrome(i));
                            }
                        }
                        self.act(admin.unwrap_or(h.act), self.keyboard());
                    }
                } else if let Some(f) = self.st.field {
                    self.submit(f);
                } else if let Some(What::Welcome(n)) = self.panel() {
                    let next = if *n < 2 { Act::Open(What::Welcome(n + 1)) } else { Act::Close };
                    self.act(next, self.keyboard());
                }
                return;
            }
            VK_RETURN | VK_SPACE if self.focus.is_some() => return self.press_focus(false),
            VK_APPS | VK_F10 if (k == VK_APPS || shift) && !menu => return self.press_focus(true),
            _ => {}
        }
        if let (Some(f), None) = (self.st.field, self.focus) {
            if self.edit_key(f, k, ctrl, shift) {
                self.edited(f);
            }
            if !matches!(k, VK_UP | VK_DOWN) {
                return;
            }
        }
        match k {
            VK_LEFT | VK_RIGHT if self.nudge(if k == VK_LEFT { -0.05 } else { 0.05 }) => {}
            VK_LEFT => self.go(-1.0, 0.0),
            VK_RIGHT => self.go(1.0, 0.0),
            VK_UP => self.go(0.0, -1.0),
            VK_DOWN => self.go(0.0, 1.0),
            _ => {}
        }
    }
    /// An action started from the keyboard happens on the open panel.
    pub fn keyboard(&self) -> At {
        let monitor = self.shown.panel.as_ref().map_or(self.st.monitor, |p| p.monitor);
        let r = self.screens.iter().find(|s| s.m.id == monitor).and_then(|s| s.island(Island::Pill)).unwrap_or_default();
        At { monitor, slot: Slot::Pop, from: r, x: r.cx(), y: r.y }
    }
    /// The surface that has the keyboard.
    pub fn front(&self) -> Option<(usize, Slot)> {
        let p = self.shown.menu.as_ref().or(self.shown.panel.as_ref())?;
        let n = self.screens.iter().position(|s| s.m.id == p.monitor)?;
        let slot = [Slot::Menu, Slot::Sheet, Slot::Pop].into_iter().find(|s| self.screens[n].surface(*s).is_some());
        Some((n, slot.or_else(|| crate::overlay::grows_from(&self.st, &p.what).map(Slot::Bar))?))
    }
    /// Move the focus along the reading order.
    fn step(&mut self, by: isize) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all = s.page.order();
        if all.is_empty() {
            return;
        }
        let now = self.focus.filter(|f| f.1 == slot).and_then(|f| all.iter().position(|p| *p == f.2));
        let next = match now {
            Some(i) => (i as isize + by).rem_euclid(all.len() as isize) as usize,
            None if by < 0 => all.len() - 1,
            // From a field to what comes after it.
            None => {
                let field = self.st.field.and_then(|f| all.iter().position(|p| matches!(s.page.spot(*p).map(|s| &s.act), Some(Act::Field(g)) if *g == f)));
                field.map_or(0, |i| (i + 1) % all.len())
            }
        };
        self.focus_on(n, slot, all[next]);
    }
    /// Move the focus to the nearest place in a direction.
    fn go(&mut self, dx: f32, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all: Vec<(Place, Rect)> = s.page.order().into_iter().filter_map(|p| Some((p, s.page.place(p)?))).collect();
        let here = match self.focus.filter(|f| f.1 == slot).and_then(|f| s.page.place(f.2)) {
            Some(r) => r,
            None => match self.st.field.and_then(|f| s.page.edit(f)) {
                Some((r, _)) => r,
                None => return self.step(1),
            },
        };
        let best = all
            .into_iter()
            .filter_map(|(p, r)| {
                let (ox, oy) = (r.cx() - here.cx(), r.cy() - here.cy());
                let (along, across) = if dx != 0.0 { (ox * dx, (oy.abs() - (r.h + here.h) / 2.0).max(0.0)) } else { (oy * dy, (ox.abs() - (r.w + here.w) / 2.0).max(0.0)) };
                let edge = if dx != 0.0 { along - (r.w + here.w) / 2.0 } else { along - (r.h + here.h) / 2.0 };
                (edge > -4.0 && along > 1.0).then(|| (p, edge.max(0.0) + across * 3.0 + if dx != 0.0 { oy.abs() } else { ox.abs() } * 0.2))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((p, _)) = best {
            self.focus_on(n, slot, p);
        }
    }
    fn focus_on(&mut self, n: usize, slot: Slot, p: Place) {
        let act = self.screens[n].spot(slot, p).map(|s| s.0.act.clone());
        if let Some(Act::Field(f)) = act {
            // A field shows its own caret.
            self.show_focus(None);
            self.set_field(Some(f));
            return;
        }
        if self.st.field.is_some() && self.st.field != self.home_field() {
            self.set_field(None);
        }
        self.show_focus(Some((self.screens[n].input, slot, p)));
    }
    pub fn show_focus(&mut self, f: Option<(isize, Slot, Place)>) {
        if f.is_none() && self.focus.is_none() {
            return;
        }
        if let Some((w, slot, _)) = self.focus.filter(|o| f.is_none_or(|n| (n.0, n.1) != (o.0, o.1))) {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), None));
            }
        }
        self.focus = f;
        if let Some((w, slot, p)) = f {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), Some(p)));
                self.focus_name = self.screens[n].spot(slot, p).map(|s| s.0.label.clone()).unwrap_or_default();
            }
        }
        crate::uia::focused(self);
    }
    fn press_focus(&mut self, menu: bool) {
        let Some((w, slot, p)) = self.focus else { return };
        let Some(n) = self.index(w) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, p).map(|(s, r)| (s.clone(), r)) else { return };
        // Shift+F10 opens the normal menu, never the Shift+right click action (End task).
        let act = if menu { s.alt } else { s.act };
        if !matches!(act, Act::None) {
            self.activate_icon(n, slot, p);
        }
        let (x, y) = if matches!(act, Act::Tray(_) | Act::TrayMenu(_)) { r.center_point() } else { (r.x, r.bottom()) };
        self.act(act, At { monitor: self.screens[n].m.id, slot, from: r, x, y });
    }
    /// Arrow keys on a slider change it.
    fn nudge(&mut self, by: f32) -> bool {
        let Some((w, slot, p)) = self.focus else { return false };
        let Some(n) = self.index(w) else { return false };
        let Some((Act::Slide(s), v)) = self.screens[n].spot(slot, p).map(|(s, _)| (s.act.clone(), s.value)) else { return false };
        self.slide_to(&s, (v + by).clamp(0.0, 1.0));
        self.slide_end(&s);
        self.activate_icon(n, slot, p);
        true
    }
    /// After repainting: places have new numbers or are gone, and pages may be new.
    pub fn check_focus(&mut self) {
        // A list changed under its chrome: a place kept by number would be another control.
        let swapped: Vec<(isize, Slot)> = self.screens.iter_mut().flat_map(|s| s.swapped().into_iter().map(move |slot| (s.input, slot))).collect();
        if let Some((w, slot, p)) = self.focus.filter(|f| swapped.contains(&(f.0, f.1))) {
            // The tab that was pressed is still there, and the keyboard goes on from it.
            let name = self.index(w).and_then(|n| self.screens[n].spot(slot, p)).map(|s| s.0.label.as_str());
            if name != Some(self.focus_name.as_str()) {
                self.show_focus(None);
            }
        }
        if self.hover.is_some_and(|h| swapped.contains(&(h.0, h.1))) {
            self.hover = None;
        }
        if std::mem::take(&mut self.focus_tray) && self.panel() == Some(&What::Quick(Quick::Main)) && self.shown.menu.is_none() {
            if let Some((n, slot)) = self.front() {
                let p = self.screens[n].surface(slot).and_then(|s| first_tray(s.page.order().into_iter().filter_map(|p| Some((p, &s.page.spot(p)?.act)))));
                if let Some(p) = p {
                    self.focus_on(n, slot, p);
                }
            }
        } else if let Some((w, slot, p)) = self.focus {
            let there = self.index(w).is_some_and(|n| self.screens[n].spot(slot, p).is_some());
            self.show_focus(there.then_some((w, slot, p)));
        }
        if let (Some((w, x, y)), Grab::None) = (self.pointer, &self.grab) {
            if let Some(n) = self.index(w) {
                let over = self.hover;
                let hit = self.screens[n].hit(&self.st, x, y).map(|(s, p)| (w, s, p));
                if hit == over {
                    if let Some((_, slot, place)) = over {
                        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                            if s.what == What::Switcher {
                                s.page.glint(cx, s.local(x, y))?;
                            }
                            s.page.hover(cx, place)
                        });
                    }
                } else {
                    self.point(n, Some((x, y)));
                }
            }
        }
        if self.st.field.is_some() {
            if let Some((n, slot)) = self.front() {
                let s = &self.screens[n];
                if let Some(r) = s.surface(slot).and_then(|f| Some(f.page.caret()?.offset(f.rect.x, f.rect.y))) {
                    let r = crate::surface::px(r, s.scale);
                    win::caret(s.input, r.x as i32, r.y as i32, r.h as i32);
                }
            }
        }
    }

    // Keys pressed anywhere, from the hook.

    pub fn key(&mut self, k: keys::Key) {
        use keys::Key;
        let toggle = |a: &mut App, w: What| {
            if a.panel() == Some(&w) && !a.soft {
                a.close(true)
            } else {
                a.open(w, Some(a.here()), None)
            }
        };
        match k {
            Key::Ready => {
                self.get_ready();
                if self.folds {
                    self.after(Tick::Fold, 0);
                }
            }
            Key::Lock => smooth_platform::util::session::lock(),
            Key::Win => {
                if self.shown.panel.is_some() && !self.soft && self.panel() != Some(&What::Start) && self.st.switch_mode != SwitchMode::WinTab {
                    self.close(true)
                } else {
                    toggle(self, What::Start)
                }
            }
            Key::Search => toggle(self, What::Start),
            Key::Refused(vk, shift) => {
                // What Windows would have done, asked for in another way.
                let to = match (vk, shift) {
                    (0x45, false) => "shell:MyComputerFolder",
                    (0x49, false) => "ms-settings:",
                    (0x53, true) => "ms-screenclip:",
                    (0x44, false) => "shell:::{3080F90D-D7AD-11D9-BD95-0000947B0257}",
                    (0x52, false) => "shell:::{2559a1f3-21d7-11d4-bdaf-00c04f60b9f0}",
                    (0x09, false) => "shell:::{3080F90E-D7AD-11D9-BD95-0000947B0257}",
                    _ => return,
                };
                smooth_platform::util::open(to);
            }
            Key::Clips => toggle(self, What::Clips),
            Key::Clean => self.clean_memory(false, None, false),
            Key::Quick => toggle(self, What::Quick(Quick::Main)),
            Key::Tray => {
                self.open(What::Quick(Quick::Main), Some(self.here()), None);
                // The icons only have places once Quick settings has been painted.
                self.focus_tray = true;
            }
            Key::App(n, new) => {
                // Counted along the bar of the main screen, whatever the others show.
                let at = At { monitor: self.st.main, ..self.keyboard() };
                if let Some(id) = self.st.tasks_on(at.monitor).get(n).map(|t| t.id.clone()) {
                    self.act(if new { Act::NewWindow(id) } else { Act::App(id) }, at);
                }
            }
            Key::VolumeUp => self.volume(2),
            Key::VolumeDown => self.volume(-2),
            Key::Mute => {
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.st.sound.muted ^= true;
                self.volume_shown();
            }
            Key::WinTab => {
                if self.st.switch_mode == SwitchMode::WinTab {
                    self.close(true);
                    return self.catch_up();
                }
                if self.game || self.run.trial || !self.st.cfg.general.win_tab {
                    return self.catch_up();
                }
                if self.st.switch_mode == SwitchMode::AltTab {
                    self.reset_switch();
                }
                self.folds = true;
                self.begin_switch(SwitchMode::WinTab);
                self.choose(1);
                self.open(What::Switcher, Some(self.here()), None);
                self.set_field(Some(Field::Filter));
                self.refresh_desktops();
            }
            Key::Switch(back) => {
                // A previous SwitchDone can have been queued ahead of this press.
                keys::SWITCHING.store(true, Relaxed);
                let first = self.st.switch_mode != SwitchMode::AltTab;
                // Count window enumeration towards the tap interval. Board has its own handoff timer.
                if self.board.is_none() {
                    if let Some((when, reveal)) = switch_plan(self.st.switch_mode, self.panel() == Some(&What::Switcher), Instant::now()) {
                        self.switch_reveal = reveal;
                        self.at(Tick::Switcher, when);
                    }
                }
                if first {
                    self.begin_switch(SwitchMode::AltTab);
                }
                self.choose(if back { -1 } else { 1 });
                if first && !self.st.switch.is_empty() && keys::alt_held() {
                    self.get_ready();
                }
            }
            Key::SwitchKey(k) if self.st.switch_mode == SwitchMode::AltTab => self.switch_key(VIRTUAL_KEY(k), win::held(VK_SHIFT)),
            Key::SwitchDone if self.st.switch_mode == SwitchMode::AltTab => self.accept_switch(),
            Key::SwitchKey(_) | Key::SwitchDone => {}
        }
        if matches!(k, Key::Win | Key::Search | Key::Clips | Key::WinTab) {
            self.catch_up();
        }
    }
    /// Give the panel what was typed while it was on its way. If Windows has not handed over the keyboard yet, ask again:
    /// a menu that is open somewhere else can hold it for a moment.
    pub fn catch_up(&mut self) {
        let front = wins::foreground();
        let ours = self.screen(self.st.monitor).map(|s| s.input).filter(|_| self.shown.panel.is_some() && !self.soft);
        if let Some(h) = ours.filter(|h| *h != front && keys::catching() && !self.run.hands_off) {
            win::focus(h);
            if wins::foreground() != h {
                return self.after(Tick::Early, 15);
            }
        }
        let early = keys::caught_up();
        if ours.is_none_or(|h| wins::foreground() != h) {
            return keys::pass_on(&early);
        }
        for k in early {
            self.key_down(k.vk, win::Held { ctrl: k.ctrl, shift: k.shift, alt: false });
            if let Some(c) = win::letter(&k) {
                self.typed(c);
            }
        }
    }
    fn begin_switch(&mut self, mode: SwitchMode) {
        self.windows();
        self.st.desktops.shown = self.st.desktops.at;
        self.st.desktops.hover = None;
        self.st.switch_mode = mode;
        // The compositor still needs the original Z order, including always-on-top windows.
        self.switch_all.clone_from(&self.recent);
        self.switch_all.extend(self.st.wins.iter().map(|w| w.hwnd).filter(|h| !self.recent.contains(h)));
        self.st.switch.clone_from(&self.switch_all);
        self.st.selected = 0;
        self.st.drafts.remove(&Field::Filter);
        self.dirty |= topic::VIEW;
    }
    fn accept_switch(&mut self) {
        if self.st.switch_mode == SwitchMode::WinTab && self.st.switch.is_empty() {
            if self.st.draft(Field::Filter).is_empty() {
                return self.go_desktop(None, false);
            }
            if let Some(i) = self.st.next_hit() {
                self.browse(i);
            }
            return;
        }
        let Some(h) = self.st.switch.get(self.st.selected).copied() else { return self.cancel_switch() };
        self.pick_window(h);
    }
    pub fn pick_window(&mut self, h: isize) {
        if self.st.switch_mode == SwitchMode::WinTab {
            if !self.st.desktops.here() {
                return self.go_desktop(Some(h), false);
            }
            if let Some(s) = self.screens.iter_mut().find(|s| s.m.id == self.st.monitor) {
                s.landing = Some(crate::desktops::Landing::Window(h));
            }
        }
        self.end_switch();
        wins::activate(h);
    }
    fn cancel_switch(&mut self) {
        // Keep the original focus target even if Alt+Tab took over from Win+Tab.
        if self.panel() == Some(&What::Switcher) && self.before() != 0 {
            return self.close(true);
        }
        self.end_switch();
        // When replacing the Windows switcher we took the keyboard before opening the panel.
        let front = wins::foreground();
        if self.last_front != 0 && self.screens.iter().any(|s| s.input == front) {
            wins::activate(self.last_front);
        }
    }
    fn choose(&mut self, by: isize) {
        let n = self.st.switch.len();
        if n > 0 {
            self.choose_window((self.st.selected as isize + by).rem_euclid(n as isize) as usize);
        }
    }
    fn choose_window(&mut self, i: usize) {
        // Losing the close button under a still pointer must not undo the key.
        self.switch_cursor.get_or_insert(self.last);
        self.st.selected = i;
        self.dirty |= topic::VIEW;
    }
    pub fn open_switcher(&mut self) {
        if self.st.switch_mode != SwitchMode::AltTab || !keys::SWITCHING.load(Relaxed) || self.board.is_some() {
            return;
        }
        // A key-up can go to another desktop. Recheck Alt before both preparation and presentation.
        match switch_step(self.switch_reveal, keys::alt_held(), Instant::now()) {
            SwitchStep::Accept => return self.key(keys::Key::SwitchDone),
            SwitchStep::Prepare(at) => {
                self.at(Tick::Switcher, at);
                if !self.switch_all.is_empty() {
                    let id = self.here();
                    if let Some(screen) = self.screens.iter_mut().find(|s| s.m.id == id) {
                        screen.prepare_alt_tab(&self.st, self.motion);
                    }
                }
                return;
            }
            SwitchStep::Show => self.switch_reveal = None,
        }
        if !self.switch_all.is_empty() && self.panel() != Some(&What::Switcher) {
            self.open(What::Switcher, Some(self.here()), None);
        }
        self.after(Tick::Switcher, 120);
    }
    pub fn end_switch(&mut self) {
        if self.panel() == Some(&What::Switcher) {
            self.close(false);
        } else {
            self.reset_switch();
        }
    }
    pub fn reset_switch(&mut self) {
        if matches!(self.grab, Grab::Tab(..)) {
            win::capture(None);
            self.let_go();
        }
        if let Some(ticket) = self.st.desktops.pending.take() {
            ticket.store(true, Relaxed);
        }
        self.cancel(Tick::Switcher);
        self.switch_reveal = None;
        for screen in &mut self.screens {
            screen.staged_switcher = None;
        }
        self.cancel(Tick::Board);
        self.board = None;
        if self.st.switch_mode == SwitchMode::AltTab {
            keys::SWITCHING.store(false, Relaxed);
        }
        self.st.switch_mode = SwitchMode::Idle;
        self.st.switch.clear();
        self.switch_all.clear();
    }
    fn switch_key(&mut self, k: VIRTUAL_KEY, shift: bool) {
        if matches!(k, VK_TAB | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_DELETE) && self.switch_reveal.take().is_some() {
            self.later(Tick::Switcher, 0);
        }
        let filter = !self.st.draft(Field::Filter).is_empty();
        match k {
            VK_ESCAPE => return self.cancel_switch(),
            VK_TAB => return self.choose(if shift { -1 } else { 1 }),
            VK_LEFT => return self.go_switcher(-1, 0),
            VK_RIGHT => return self.go_switcher(1, 0),
            VK_UP => return self.go_switcher(0, -1),
            VK_DOWN => return self.go_switcher(0, 1),
            VK_DELETE => {
                if let Some(h) = self.st.switch.get(self.st.selected).copied() {
                    self.close_switch_window(h);
                }
                return;
            }
            VK_RETURN => return self.accept_switch(),
            VIRTUAL_KEY(0x31..=0x39) if !filter => {
                let i = (k.0 - VK_1.0) as usize;
                if i < self.st.switch.len() {
                    self.st.selected = i;
                    self.accept_switch();
                }
                return;
            }
            VK_BACK => self.st.drafts.entry(Field::Filter).or_default().delete(Move::Left),
            _ => {
                let c = unsafe { char::from_u32(MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_CHAR) & 0xffff) };
                let Some(c) = c.filter(|c| c.is_alphanumeric() || *c == ' ') else { return };
                self.st.drafts.entry(Field::Filter).or_default().insert(&c.to_lowercase().to_string());
            }
        }
        self.filter_switcher();
    }
    pub fn close_switch_window(&mut self, h: isize) {
        wins::close(h);
        if self.st.switch_mode == SwitchMode::WinTab && !self.st.desktops.here() {
            self.st.desktops.list[self.st.desktops.shown].windows.retain(|w| w.hwnd != h);
        }
        self.st.switch.retain(|x| *x != h);
        self.switch_all.retain(|x| *x != h);
        self.st.selected = self.st.selected.min(self.st.switch.len().saturating_sub(1));
        self.dirty |= topic::VIEW;
    }
    fn go_switcher(&mut self, dx: i32, dy: i32) {
        let Some(screen) = self.screen(self.st.monitor) else { return };
        // Several keys can be waiting before the very first paint, or after a filter change.
        let tiles = match screen.surface(Slot::Sheet).filter(|s| s.what == What::Switcher && self.dirty & (topic::EDIT | topic::VIEW | topic::APPS) == 0) {
            Some(s) => switch_tiles(s.page.out.spots.iter().map(|s| (s.r, &s.act))),
            None => crate::views::switcher::grid(&self.st, screen.ctx).tiles,
        };
        if let Some(i) = smooth_core::tiles::arrow(&tiles, self.st.selected, dx, dy) {
            self.choose_window(i);
        }
    }
    pub fn filter_switcher(&mut self) {
        let q = self.st.draft(Field::Filter).trim().to_string();
        let score = smooth_core::search::scorer(&q);
        let st = &self.st;
        let fits = |h: &isize| {
            let Some(w) = st.switch_windows().iter().find(|w| w.hwnd == *h) else { return false };
            if st.switch_mode == SwitchMode::WinTab {
                return smooth_core::fold::matches(&q, &w.title);
            }
            q.is_empty() || score(&w.title).is_some() || st.owner.get(h).is_some_and(|o| score(&st.app_name(o)).is_some())
        };
        let v: Vec<isize> = self.switch_all.iter().filter(|h| fits(h)).copied().collect();
        self.st.switch = v;
        self.st.selected = 0;
        self.dirty |= topic::VIEW | topic::EDIT;
        if self.waiting(Tick::Switcher) {
            self.switch_reveal = None;
            self.later(Tick::Switcher, 0);
        }
    }

    /// Put a panel that opened by itself under the user's control.
    fn keep_open(&mut self, h: isize) {
        self.soft = false;
        self.cancel(Tick::Unhover);
        let front = wins::foreground();
        if !self.run.hands_off && front != h {
            self.protect_front(h, front);
            win::focus(h);
        }
    }

    // Dragging from other programs.

    pub fn dragged(&mut self, h: isize, at: Option<(i32, i32)>) {
        let Some(n) = self.index(h) else { return };
        match at {
            Some((x, y)) => {
                self.at_the_edge(n);
                let (x, y) = self.screens[n].point(x, y);
                let on_pill = matches!(self.screens[n].hit(&self.st, x, y), Some((Slot::Bar(Island::Pill), _)));
                if on_pill && self.shown.panel.is_none() && self.st.cfg.home.stash {
                    (self.st.tab, self.st.day) = (Tab::Stash, self.st.today());
                    if let (m, Some(r)) = (self.screens[n].m.id, self.screens[n].island(Island::Pill)) {
                        self.open_soft(What::Home, m, r);
                    }
                }
                self.cancel(Tick::Unhover);
            }
            None => self.after(Tick::Unhover, 350),
        }
    }
    pub fn dropped(&mut self, _h: isize, files: Vec<String>, text: Option<String>) {
        use smooth_core::stash::StashKind;
        if !files.is_empty() {
            self.keep(StashKind::Files(files));
        } else if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
            self.keep(StashKind::Text(t));
        }
        self.after(Tick::Unhover, 1200);
    }
    /// Asked for by a screen reader.
    pub fn asked(&mut self, h: isize, id: usize, what: Ask) {
        let Some((slot, place)) = crate::uia::decode(id) else { return };
        let Some(n) = self.index(h) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        match (what, &s.act) {
            (Ask::Focus, _) => self.focus_on(n, slot, place),
            (Ask::Value(v), Act::Slide(x)) => {
                self.slide_to(x, v);
                self.slide_end(x);
                self.activate_icon(n, slot, place);
            }
            (Ask::Text(t), Act::Field(f)) => {
                self.set_field(Some(*f));
                self.st.drafts.insert(*f, TextBox::new(&t));
                self.dirty |= topic::EDIT;
                self.edited(*f);
            }
            _ => {
                self.activate_icon(n, slot, place);
                self.act(s.act, At { monitor: self.screens[n].m.id, slot, from: r, x: r.x, y: r.bottom() });
            }
        }
    }

    /// Beside the pointer, far enough for its shadow not to change the colour being picked.
    pub fn cursor_tip(&mut self, text: String, x: i32, y: i32) {
        let id = util::monitor_at(x, y);
        let Some(s) = self.screens.iter().find(|s| s.m.id == id) else { return };
        let (ux, uy) = s.point(x - s.m.x, y - s.m.y);
        let side = if ux + 180.0 > s.ctx.w { -90.0 } else { 90.0 };
        self.shown.picker = Some(Panel { what: What::Tip(text), monitor: id, from: rect(ux + side - 20.0, uy + 10.0, 40.0, 20.0) });
        self.dirty |= topic::VIEW;
    }
}

fn first_tray<'a>(mut spots: impl Iterator<Item = (Place, &'a Act)>) -> Option<Place> {
    spots.find_map(|(p, a)| matches!(a, Act::Tray(_)).then_some(p))
}

// Both appointments count from the first Tab. Never add another wait after a slow enumeration or paint.
fn switch_plan(mode: SwitchMode, visible: bool, now: Instant) -> Option<(Instant, Option<Instant>)> {
    match mode {
        SwitchMode::AltTab if visible => None,
        SwitchMode::AltTab => Some((now, None)),
        _ => Some((now + Duration::from_millis(60), (!visible).then_some(now + Duration::from_millis(90)))),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum SwitchStep {
    Accept,
    Prepare(Instant),
    Show,
}

fn switch_step(reveal: Option<Instant>, held: bool, now: Instant) -> SwitchStep {
    match reveal {
        _ if !held => SwitchStep::Accept,
        Some(at) if now < at => SwitchStep::Prepare(at),
        _ => SwitchStep::Show,
    }
}

fn switch_tiles<'a>(spots: impl Iterator<Item = (Rect, &'a Act)>) -> Vec<Rect> {
    // The chosen tile grows, but its centre stays in the row.
    spots.filter(|s| matches!(s.1, Act::Window(_))).map(|s| s.0.center(0.0, 0.0)).collect()
}

fn pointer_moved(origin: &mut Option<(i32, i32)>, at: (i32, i32)) -> bool {
    match *origin {
        Some(start) if (at.0 - start.0).abs().max((at.1 - start.1).abs()) <= 4 => false,
        Some(_) => {
            *origin = None;
            true
        }
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressing_the_knob_keeps_its_value() {
        let r = rect(50.0, 0.0, 212.0, 32.0);
        for v in [0.0, 0.25, 0.5, 1.0] {
            assert_eq!(slider_value(&Slide::App(String::new()), r, 56.0 + 200.0 * v), v);
            assert_eq!(slider_value(&Slide::Seek, r, 50.0 + 212.0 * v), v);
            assert_eq!(slider_value(&Slide::Volume, r, 69.0 + 174.0 * v), v);
        }
    }

    #[test]
    fn win_b_skips_controls_and_hidden_icons() {
        let controls = [(Place::Chrome(0), &Act::Wifi(true))];
        assert_eq!(first_tray(controls.into_iter()), None);
        let icons = [(Place::Chrome(1), &Act::Tray(3)), (Place::Chrome(2), &Act::Tray(6))];
        assert_eq!(first_tray(controls.into_iter().chain(icons)), Some(Place::Chrome(1)));
    }

    #[test]
    fn alt_tab_prepares_at_60_but_does_not_present_a_tap() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let (prepare, reveal) = switch_plan(SwitchMode::Idle, false, start).unwrap();
        assert_eq!(prepare, at(60));
        for ms in [0, 35, 59, 60, 75, 89, 90, 125] {
            assert_eq!(switch_step(reveal, false, at(ms)), SwitchStep::Accept);
        }
        for ms in [60, 75, 89] {
            assert_eq!(switch_step(reveal, true, at(ms)), SwitchStep::Prepare(at(90)));
        }
        for ms in [90, 140] {
            assert_eq!(switch_step(reveal, true, at(ms)), SwitchStep::Show);
        }
    }

    #[test]
    fn alt_tab_repeat_and_windows_handoff_skip_the_tap_interval() {
        let now = Instant::now();
        assert_eq!(switch_plan(SwitchMode::AltTab, false, now), Some((now, None)));
        assert_eq!(switch_plan(SwitchMode::AltTab, true, now), None);
        assert_eq!(switch_plan(SwitchMode::WinTab, true, now).unwrap().1, None);
        assert_eq!(switch_step(None, true, now), SwitchStep::Show);
        assert_eq!(switch_step(None, false, now), SwitchStep::Accept);
    }

    #[test]
    fn switcher_arrows_skip_the_close_button_and_stay_in_column() {
        let tile = rect(0.0, 0.0, 200.0, 100.0);
        let spots = [
            (tile.center(212.0, 106.0), &Act::Window(1)),
            (tile.offset(206.0, 0.0), &Act::Window(2)),
            (tile.offset(0.0, 106.0), &Act::Window(3)),
            (rect(175.0, 2.0, 22.0, 22.0), &Act::CloseWindow(1)),
        ];
        let tiles = switch_tiles(spots.into_iter());
        assert_eq!(tiles.len(), 3);
        assert_eq!(smooth_core::tiles::beside(&tiles, 0, false), Some(2));
        assert_eq!(smooth_core::tiles::beside(&tiles, 2, true), Some(0));
    }

    #[test]
    fn switcher_ignores_still_cursor_until_it_moves() {
        let mut origin = Some((500, 300));
        assert!(!pointer_moved(&mut origin, (500, 300)));
        assert!(!pointer_moved(&mut origin, (504, 297)));
        assert_eq!(origin, Some((500, 300)));
        assert!(pointer_moved(&mut origin, (505, 300)));
        assert_eq!(origin, None);
        assert!(pointer_moved(&mut origin, (500, 300)));
    }
}
