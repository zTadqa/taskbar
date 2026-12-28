//! The controls. A view is a function that draws itself and says what can be clicked;
//! anything that has to move is declared here and carried out by the compositor.
use crate::state::*;
pub use smooth_compose::parts::Finish;
use smooth_compose::parts::Plate;
use smooth_compose::{Align, Bitmap, Painter, TextStyle};
use smooth_core::color::{Color, Palette};
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub mod moves;

pub mod g {
    //! Glyphs of Segoe Fluent Icons.
    pub const CLEAN: char = '\u{E75C}';
    pub const DEEP: char = '\u{E74C}';
    pub const SETTINGS: char = '\u{E713}';
    pub const SEARCH: char = '\u{E721}';
    pub const WIFI: [char; 5] = ['\u{EB5E}', '\u{E872}', '\u{E873}', '\u{E874}', '\u{E701}'];
    pub const ETHERNET: char = '\u{E839}';
    pub const OFFLINE: char = '\u{F384}';
    pub const BLUETOOTH: char = '\u{E702}';
    pub const VOLUME: [char; 4] = ['\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}'];
    pub const MUTE: char = '\u{E74F}';
    pub const POWER: char = '\u{E7E8}';
    pub const LOCK: char = '\u{E72E}';
    pub const MOON: char = '\u{E708}';
    pub const RESTART: char = '\u{E777}';
    pub const SIGN_OUT: char = '\u{F3B1}';
    pub const PLAY: char = '\u{F5B0}';
    pub const PAUSE: char = '\u{F8AE}';
    pub const NEXT: char = '\u{F8AD}';
    pub const PREV: char = '\u{F8AC}';
    pub const BELL: char = '\u{EA8F}';
    pub const CALENDAR: char = '\u{E787}';
    pub const ADD: char = '\u{E710}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const DELETE: char = '\u{E74D}';
    pub const PIN: char = '\u{E718}';
    pub const UNPIN: char = '\u{E77A}';
    pub const CLOSE: char = '\u{E711}';
    pub const CHECK: char = '\u{E73E}';
    pub const RIGHT: char = '\u{E76C}';
    pub const LEFT: char = '\u{E76B}';
    pub const DOWN: char = '\u{E70D}';
    pub const UP: char = '\u{E70E}';
    pub const BACK: char = '\u{E72B}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const FILE: char = '\u{E8A5}';
    pub const GLOBE: char = '\u{E774}';
    pub const CALC: char = '\u{E8EF}';
    pub const COPY: char = '\u{E8C8}';
    pub const PASTE: char = '\u{E77F}';
    pub const CAMERA: char = '\u{E722}';
    pub const MIC: char = '\u{E720}';
    pub const SUN: char = '\u{E706}';
    pub const NIGHT: char = '\u{F08C}';
    pub const TIMER: char = '\u{E916}';
    pub const CLOCK: char = '\u{E823}';
    pub const CPU: char = '\u{E950}';
    pub const MEMORY: char = '\u{EEA0}';
    pub const DISK: char = '\u{EDA2}';
    pub const NETWORK: char = '\u{E968}';
    pub const HEADPHONES: char = '\u{E7F6}';
    pub const SPEAKER: char = '\u{E7F5}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const PERSON: char = '\u{E77B}';
    pub const BRUSH: char = '\u{E771}';
    pub const APPS: char = '\u{E71D}';
    pub const INFO: char = '\u{E946}';
    pub const LINK: char = '\u{E71B}';
    pub const SHIELD: char = '\u{EA18}';
    pub const PICTURE: char = '\u{E8B9}';
    pub const TEXT: char = '\u{E8D2}';
    pub const MORE: char = '\u{E712}';
    pub const LEAF: char = '\u{EC0A}';
    pub const SPEED: char = '\u{EC4A}';
    pub const CODE: char = '\u{E943}';
    pub const HOME: char = '\u{E80F}';
    pub const HIDE: char = '\u{ED1A}';
    pub const WINDOW: char = '\u{E8A7}';
    pub const FOCUS: char = '\u{F272}';
    pub const TODO: char = '\u{E9D5}';
    pub const STASH: char = '\u{F0E3}';
    pub const BOLT: char = '\u{E945}';
    pub const SCREEN: char = '\u{E7F4}';
    pub const PLACE: char = '\u{E707}';
    pub const CAST: char = '\u{EC15}';
    pub const PICKER: char = '\u{EF3C}';
    pub const ACCESS: char = '\u{E776}';
    pub const EDIT: char = '\u{E70F}';
    pub const KEY: char = '\u{E8D7}';
    pub const STOP: char = '\u{E71A}';
    pub const BATTERY: [char; 11] = ['\u{E850}', '\u{E851}', '\u{E852}', '\u{E853}', '\u{E854}', '\u{E855}', '\u{E856}', '\u{E857}', '\u{E858}', '\u{E859}', '\u{E83F}'];
    pub const CHARGING: [char; 11] = ['\u{E85A}', '\u{E85B}', '\u{E85C}', '\u{E85D}', '\u{E85E}', '\u{E85F}', '\u{E860}', '\u{E861}', '\u{E862}', '\u{E83E}', '\u{EA93}'];

    pub fn all() -> impl Iterator<Item = char> {
        [
            CLEAN, DEEP, SETTINGS, SEARCH, ETHERNET, OFFLINE, BLUETOOTH, MUTE, POWER, LOCK, MOON, RESTART, SIGN_OUT, PLAY, PAUSE, NEXT, PREV, BELL, CALENDAR, ADD, DOWNLOAD, DELETE, PIN, UNPIN, CLOSE,
            CHECK, RIGHT, LEFT, DOWN, UP, BACK, FOLDER, FILE, GLOBE, CALC, COPY, PASTE, CAMERA, MIC, SUN, NIGHT, TIMER, CLOCK, CPU, MEMORY, DISK, NETWORK, HEADPHONES, SPEAKER, KEYBOARD, PERSON,
            BRUSH, APPS, INFO, LINK, SHIELD, PICTURE, TEXT, MORE, LEAF, SPEED, CODE, HOME, HIDE, WINDOW, FOCUS, TODO, STASH, BOLT, SCREEN, PLACE, CAST, PICKER, ACCESS, EDIT, KEY, STOP,
        ]
        .into_iter()
        .chain(WIFI)
        .chain(VOLUME)
        .chain(BATTERY)
        .chain(CHARGING)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    Toggle(bool),
    Radio(bool),
    Slider,
    Field,
}

#[derive(Clone)]
pub struct Spot {
    pub r: Rect,
    pub act: Act,
    /// Right click.
    pub alt: Act,
    /// For screen readers.
    pub label: String,
    /// What it shows at the moment, also for them; may change while the button is held.
    pub detail: String,
    pub role: Role,
    /// Corner radius of the hover highlight; `None`: no highlight.
    pub glow: Option<f32>,
    /// Keep the full hit target when the highlight fits more closely around the icon.
    pub glow_inset: f32,
    /// A slider's value.
    pub value: f32,
    /// Shown in a bubble while hovering.
    pub tip: Option<String>,
    /// Can be dragged along the bar.
    pub drag: Option<String>,
    /// Something of the stash that can be dragged into other programs.
    pub take: Option<u64>,
    /// The sprite that gives way when this is pressed.
    pub pic: Option<String>,
}

impl Spot {
    pub fn glow_rect(&self) -> Rect {
        self.r.inset(self.glow_inset, self.glow_inset)
    }
}

/// A picture that keeps its identity between redraws, so it can glide to its new place.
#[derive(Clone)]
pub struct Sprite {
    pub key: String,
    pub r: Rect,
    pub draw: Drawn,
    /// Grows when the pointer comes near.
    pub magnify: bool,
}
#[derive(Clone)]
pub enum Drawn {
    Icon(Rc<Bitmap>, f32),
    /// Name to take a letter from while there is no icon.
    Letter(String),
    Dot(Color),
    /// Misted glass over the desktop: of the apps behind it only their colours come through.
    Mist(Option<Rc<Bitmap>>, Vec<Rc<Bitmap>>),
    /// The mark of Start.
    Mark,
    /// Start as a folder of what is in it: three apps and, small, the next four.
    Folder(Vec<Rc<Bitmap>>),
}
impl Drawn {
    pub fn start(&self) -> bool {
        matches!(self, Drawn::Mark | Drawn::Folder(_))
    }
}
impl PartialEq for Drawn {
    fn eq(&self, o: &Self) -> bool {
        match (self, o) {
            (Drawn::Icon(a, x), Drawn::Icon(b, y)) => Rc::ptr_eq(a, b) && x == y,
            (Drawn::Letter(a), Drawn::Letter(b)) => a == b,
            (Drawn::Dot(a), Drawn::Dot(b)) => a == b,
            (Drawn::Mark, Drawn::Mark) => true,
            (Drawn::Mist(w, a), Drawn::Mist(v, b)) => w.as_ref().map(Rc::as_ptr) == v.as_ref().map(Rc::as_ptr) && a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Rc::ptr_eq(a, b)),
            (Drawn::Folder(a), Drawn::Folder(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Rc::ptr_eq(a, b)),
            _ => false,
        }
    }
}

/// Ink that can leave its button. The button itself keeps its place.
pub enum Ink {
    Glyph(char, f32, Color),
    Picture(Drawn),
    Tray(Rc<Bitmap>),
}
impl Ink {
    pub fn picture(st: &State, k: &str) -> Option<Self> {
        match st.icon(k) {
            Some(b) => Some(Self::Picture(Drawn::Icon(b, 1.0))),
            None if st.bare.borrow().contains(k) => Some(Self::Picture(Drawn::Letter(st.app_name(k)))),
            None => None,
        }
    }
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Glyph(a, s, c), Self::Glyph(b, t, d)) => (a, s, c) == (b, t, d),
            (Self::Picture(a), Self::Picture(b)) => a == b,
            (Self::Tray(a), Self::Tray(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
    pub fn paint(&self, p: &Painter, c: &Palette, r: Rect) {
        match self {
            Self::Glyph(g, size, col) => p.icon(*g, r, *size, *col),
            Self::Picture(d) => draw_sprite(p, c, d, r),
            Self::Tray(b) => p.image_sharp(b, r),
        }
    }
}

/// Everything a view declares besides what it paints.
#[derive(Default, Clone)]
pub struct Out {
    pub spots: Vec<Spot>,
    /// Where the scrolled part goes and how tall it is.
    pub body: Option<(Rect, f32)>,
    pub caret: Option<Rect>,
    /// What is chosen. It is painted apart, a little bigger: see `lift`.
    pub chosen: Option<(Rect, f32)>,
    /// Only in the scrolled part.
    pub meters: Vec<Meter>,
    pub sprites: Vec<Sprite>,
    pub wave: Option<(Rect, Color)>,
    pub thumbs: Vec<(isize, Rect)>,
    /// Text too long for its place: it scrolls by.
    pub marquee: Option<(Rect, String, TextStyle)>,
    /// Text fields: where the text starts, how wide it is, its size.
    pub edits: Vec<(Field, Rect, f32)>,
    /// What changes colour or place smoothly instead of being painted; see `Ui::plate`.
    pub plates: Vec<Plate>,
    /// The slider's spot and the plate that fills it.
    pub sliders: Vec<(usize, usize)>,
    pub output: (bool, Option<smooth_platform::audio::Device>),
    /// Where a new row begins: rows come in one after another when the panel opens.
    pub cuts: Vec<f32>,
}

/// Which parts of controls the compositor moves; the rest is painted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Live {
    #[default]
    None,
    /// Everything with a colour; it lies under what is painted.
    Under,
    /// Only what nothing is painted on, such as switches; it lies on top.
    Over,
}

/// Pictures of windows: their corners, what of the tile is around them, and the corners of that, which
/// have the same middle.
pub const SHOT: f32 = 14.0;
pub const EDGE: f32 = 5.0;
pub const TILE: f32 = SHOT + EDGE;

/// How much the chosen thing grows: a tile clearly, a long row by what there is room for beside it.
pub fn growth(r: Rect) -> f32 {
    1.0 + (13.0 / r.w.max(1.0)).min(0.06)
}

/// A bar that fills up when it appears, and its number.
#[derive(Clone)]
pub struct Meter {
    pub bar: Rect,
    /// 0–1.
    pub v: f32,
    pub color: Color,
    pub number: (String, Color),
    pub unit: (String, Color),
    pub at: Rect,
}
impl Meter {
    pub fn fill(&self) -> Option<Rect> {
        let b = self.bar;
        (self.v > 0.0).then(|| rect(b.x, b.y, (b.w * self.v.min(1.0)).max(b.h), b.h))
    }
    pub fn say(&self, p: &Painter, r: Rect) {
        let w = p.measure(&self.unit.0, 12.0, 400);
        // One unit lower: small letters on the same line as the big ones.
        p.text(&self.unit.0, rect(r.x, r.y + 1.0, r.w, r.h), Ui::style(12.0, 400, self.unit.1, Align::Right));
        p.text(&self.number.0, rect(r.x, r.y, r.w - w - 4.0, r.h), Ui::style(15.0, 600, self.number.1, Align::Right));
    }
}

pub struct Ui<'a, 'p> {
    pub p: &'a mut Painter<'p>,
    pub st: &'a State,
    pub c: Palette,
    pub out: Out,
    pub ctx: Ctx,
    /// This time only what is chosen is painted, everything else is clipped away.
    pub aloft: bool,
    pub live: Live,
    pub ink: Option<std::cell::RefCell<Vec<(Rect, Ink)>>>,
    /// Pictures put aside by Start, including ones still on their way.
    pub pictures: Vec<(usize, Rect, String)>,
    pub ahead: f32,
}

/// What depends on the screen the view is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ctx {
    /// How many app buttons fit in the bar.
    pub apps: usize,
    pub monitor: isize,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Normal,
    Quiet,
}

impl Slide {
    pub fn fill(&self, r: Rect, v: f32) -> Rect {
        let start = 2.0 * self.inset(r.h);
        rect(r.x, r.y, start + (r.w - start) * v, r.h)
    }
    /// Distance from the ends to the centre of the thumb. Leave room for the icon at zero.
    pub fn inset(&self, height: f32) -> f32 {
        match self {
            Slide::Volume | Slide::Brightness(_) => 19.0,
            Slide::App(_) => 6.0,
            Slide::Seek => 0.0,
            Slide::Tint | Slide::IconSize => height / 2.0,
        }
    }
}

impl<'a, 'p> Ui<'a, 'p> {
    pub fn new(p: &'a mut Painter<'p>, st: &'a State, ctx: Ctx) -> Self {
        Ui { p, st, c: st.pal, out: Out::default(), ctx, aloft: false, live: Live::None, ink: None, pictures: vec![], ahead: 0.0 }
    }
    pub fn glass(&self, r: Rect, radius: f32, finish: Finish) {
        Plate::new(r, radius, finish, &self.c).paint(self.p);
    }
    /// A filled shape with something painted on it, whose changes should be seen.
    pub fn plate(&mut self, r: Rect, radius: f32, finish: Finish) {
        self.piece(self.live == Live::Under, r, radius, finish)
    }
    /// The same for a part of a control with nothing on it.
    pub fn knob(&mut self, r: Rect, radius: f32, finish: Finish) {
        self.piece(self.live != Live::None, r, radius, finish)
    }
    fn piece(&mut self, live: bool, r: Rect, radius: f32, finish: Finish) {
        if live {
            self.out.plates.push(Plate::new(r, radius, finish, &self.c));
        } else {
            self.glass(r, radius, finish);
        }
    }
    /// Say that this place is the chosen one. Whether what is in it should be painted now: the page
    /// leaves it empty, and it comes again on a layer of its own that stands out.
    pub fn lift(&mut self, r: Rect, radius: f32) -> bool {
        self.out.chosen = Some((r, radius));
        // It is larger than its place, so light over the place would be a second frame inside it.
        if let Some(s) = self.out.spots.iter_mut().rfind(|s| s.r == r) {
            s.glow = None;
            let k = growth(r);
            s.r = r.center(r.w * k, r.h * k);
        }
        self.aloft
    }
    /// Lift it on a plate.
    pub fn raise(&mut self, r: Rect, radius: f32) -> bool {
        if self.lift(r, radius) {
            self.glass(r, radius, Finish::Soft);
        }
        self.aloft
    }
    pub fn style(size: f32, weight: u16, color: Color, align: Align) -> TextStyle {
        TextStyle { size, weight, align, color, wrap: false }
    }
    pub fn text(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Left));
    }
    pub fn center(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Center));
    }
    pub fn right(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Right));
    }
    /// Wrapped text. Returns its height.
    pub fn para(&self, s: &str, r: Rect, size: f32, color: Color) -> f32 {
        let h = self.p.shared().measure(s, size, 400, Some(r.w)).1;
        self.p.text(s, rect(r.x, r.y, r.w, h.min(r.h) + 1.0), TextStyle { size, weight: 400, align: Align::Left, color, wrap: true });
        h
    }
    pub fn card(&self, r: Rect) {
        self.glass(r, 16.0, Finish::Plain);
    }
    /// Make an area clickable.
    pub fn spot(&mut self, r: Rect, label: &str, glow: f32, act: Act) -> &mut Spot {
        self.out.spots.push(Spot {
            r,
            act,
            alt: Act::None,
            label: label.into(),
            detail: String::new(),
            role: Role::Button,
            glow: Some(glow),
            glow_inset: 0.0,
            value: 0.0,
            tip: None,
            drag: None,
            take: None,
            pic: None,
        });
        self.out.spots.last_mut().unwrap()
    }
    pub fn icon(&self, glyph: char, r: Rect, size: f32, color: Color) {
        self.ink(r, Ink::Glyph(glyph, size, color));
    }
    pub fn ink(&self, r: Rect, ink: Ink) {
        if let Some(list) = &self.ink {
            if self.p.sees(r) {
                list.borrow_mut().push((r, ink));
            }
        } else {
            ink.paint(self.p, &self.c, r);
        }
    }
    /// There is a new version this way.
    pub fn news(&self, x: f32, y: f32) {
        if self.st.update.newer().is_some() {
            self.p.circle(x, y, 3.5, smooth_core::color::rgb(0xff3b30));
        }
    }
    pub fn icon_button(&mut self, r: Rect, glyph: char, label: &str, act: Act) -> &mut Spot {
        self.icon(glyph, r, 15.0, self.c.dim);
        self.spot(r, label, r.h / 2.0, act)
    }
    pub fn button(&mut self, r: Rect, glyph: Option<char>, label: &str, kind: Kind, act: Act) -> &mut Spot {
        let (bg, fg) = match kind {
            Kind::Primary => (Some(Finish::Tint), self.c.on_accent),
            Kind::Normal => (Some(Finish::Plain), self.c.text),
            Kind::Quiet => (None, self.c.dim),
        };
        let q = (r.h / 2.0).min(14.0);
        if let Some(bg) = bg {
            self.glass(r, q, bg);
        }
        match glyph {
            Some(gl) if label.is_empty() => self.icon(gl, r, 14.0, fg),
            Some(gl) => {
                let w = self.p.measure(label, 13.0, 600) + 22.0;
                let mut row = r.center(w.min(r.w - 12.0), r.h);
                self.icon(gl, row.cut_left(16.0), 14.0, fg);
                row.cut_left(6.0);
                self.text(label, row, 13.0, 600, fg);
            }
            None => self.center(label, r.inset(8.0, 0.0), 13.0, 600, fg),
        }
        self.spot(r, label, q, act)
    }
    /// The whole row is interactive. Padding positions only the switch itself.
    pub fn toggle(&mut self, r: Rect, pad: f32, radius: f32, on: bool, label: &str, act: Act) {
        self.draw_toggle(r, pad, on);
        self.spot(r, label, radius, act).role = Role::Toggle(on);
    }
    fn draw_toggle(&mut self, r: Rect, pad: f32, on: bool) {
        let t = rect(r.right() - pad - 42.0, r.cy() - 12.0, 42.0, 24.0);
        self.knob(t, 12.0, if on { Finish::Tint } else { Finish::Plain });
        let x = if on { t.right() - 12.0 } else { t.x + 12.0 };
        self.knob(rect(x - 8.5, t.cy() - 8.5, 17.0, 17.0), 8.5, Finish::Colour(if on { self.c.on_accent } else { self.c.dim }));
    }
    /// A thick slider with an icon inside.
    pub fn slider(&mut self, r: Rect, value: f32, glyph: Option<char>, label: &str, slide: Slide) {
        let v = value.clamp(0.0, 1.0);
        let q = r.h / 2.0;
        self.plate(r, q, Finish::Well);
        if self.live == Live::Under {
            self.out.sliders.push((self.out.spots.len(), self.out.plates.len()));
        }
        self.plate(slide.fill(r, v), q, Finish::Tint);
        if let Some(gl) = glyph {
            self.icon(gl, rect(r.x, r.y, r.h, r.h), (r.h * 0.5).min(17.0), self.c.on_accent);
        }
        let s = self.spot(r, label, q, Act::Slide(slide));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
    }
    pub fn segments(&mut self, r: Rect, items: &[(String, bool, Act)]) {
        self.plate(r, 12.0, Finish::Well);
        let cells = r.inset(3.0, 3.0).columns(items.len(), 3.0);
        for ((label, on, act), cell) in items.iter().zip(cells) {
            if *on {
                self.plate(cell, 9.5, Finish::Plain);
            }
            self.center(label, cell.inset(4.0, 0.0), 12.5, if *on { 600 } else { 400 }, if *on { self.c.text } else { self.c.dim });
            let s = self.spot(cell, label, 9.5, act.clone());
            s.role = Role::Radio(*on);
        }
    }
    pub fn field(&mut self, r: Rect, f: Field, placeholder: &str, glyph: Option<char>, size: f32) {
        self.glass(r, (r.h / 2.0).min(14.0), Finish::Well);
        let mut a = r.inset(14.0, 0.0);
        if let Some(gl) = glyph {
            self.icon(gl, a.cut_left(18.0), 15.0, self.c.dim);
            a.cut_left(8.0);
        }
        let s = self.spot(r, placeholder, 14.0, Act::Field(f));
        s.role = Role::Field;
        s.glow = None;
        self.edit(a, f, placeholder, size);
    }
    /// The text of a field, its selection and caret.
    pub fn edit(&mut self, a: Rect, f: Field, placeholder: &str, size: f32) {
        let empty = Default::default();
        let t = self.st.drafts.get(&f).unwrap_or(&empty);
        let on = self.st.field == Some(f);
        let secret = f == Field::WifiPassword;
        let mask = |s: String| if secret { "•".repeat(s.chars().count()) } else { s };
        let shown = mask(t.text.clone());
        if shown.is_empty() {
            self.text(placeholder, a, size, 400, self.c.faint);
        }
        let x = |at: usize| self.p.measure(&mask(t.before(at)), size, 400);
        let caret = x(t.caret);
        let marked = t.selection();
        let marked = (marked.0 != marked.1).then(|| (x(marked.0), x(marked.1)));
        // Keep the caret in view.
        let shift = (caret - a.w + 4.0).max(0.0);
        self.out.edits.push((f, rect(a.x - shift, a.y, a.w + shift, a.h), size));
        self.p.clip(a.inset(-1.0, 0.0));
        if let Some((l, r)) = marked.filter(|_| on) {
            self.p.fill(rect(a.x + l - shift, a.cy() - size * 0.75, r - l, size * 1.5), 4.0, self.c.accent.alpha(0.35));
        }
        if !shown.is_empty() {
            self.text(&shown, rect(a.x - shift, a.y, a.w + shift + 1000.0, a.h), size, 400, self.c.text);
        }
        self.p.unclip();
        if on {
            self.out.caret = Some(rect(a.x + caret - shift, a.cy() - size * 0.7, 1.6, size * 1.4));
        }
    }
    /// Draw an app or file picture: nothing until it arrives, or its first letter if there is none.
    pub fn picture(&self, i: &IconRef, r: Rect) {
        match i {
            IconRef::Glyph(gl) => self.icon(*gl, r, r.h * 0.56, self.c.text),
            IconRef::App(k) | IconRef::File(k) => self.picture_key(k, r),
        }
    }
    pub fn picture_key(&self, k: &str, r: Rect) {
        // Out of sight there is no need to load anything either.
        if !self.p.sees(r) {
            return;
        }
        if let Some(ink) = Ink::picture(self.st, k) {
            self.ink(r, ink);
        }
    }
    /// Who a notification is from: their picture with the app in the corner, or just the app.
    pub fn sender(&self, n: &smooth_platform::notify::Note, r: Rect) {
        let app = if n.aumid.is_empty() { IconRef::Glyph(g::BELL) } else { IconRef::App(self.st.sender(n)) };
        match n.face.as_ref().filter(|_| self.p.sees(r)).and_then(|f| Some((self.st.icon(&format!("{}{}", crate::icons::FACE, f.path))?, f.round))) {
            Some((b, round)) => {
                self.p.image(&b, r, if round { r.h / 2.0 } else { r.h * 0.26 }, 1.0);
                if !n.aumid.is_empty() {
                    let s = (r.h * 0.5).round();
                    self.picture(&app, rect(r.right() - s + 3.0, r.bottom() - s + 3.0, s, s));
                }
            }
            None => self.picture(&app, r),
        }
    }
    pub fn empty(&self, r: Rect, glyph: char, title: &str, sub: &str) {
        let a = r.center(r.w - 40.0, 78.0);
        self.icon(glyph, rect(a.x, a.y, a.w, 26.0), 22.0, self.c.faint);
        self.center(title, rect(a.x, a.y + 32.0, a.w, 20.0), 13.0, 600, self.c.dim);
        self.center(sub, rect(a.x, a.y + 52.0, a.w, 18.0), 12.0, 400, self.c.faint);
    }
}

pub fn letter(p: &Painter, c: &Palette, name: &str, r: Rect) {
    p.fill(r, r.h * 0.26, c.track);
    let l: String = name.chars().next().unwrap_or('?').to_uppercase().collect();
    p.text(&l, r, Ui::style(r.h * 0.5, 600, c.dim, Align::Center));
}

pub fn draw_sprite(p: &Painter, c: &Palette, d: &Drawn, r: Rect) {
    match d {
        Drawn::Icon(b, o) => p.image_fit(b, r, *o),
        Drawn::Letter(n) => letter(p, c, n, r),
        Drawn::Dot(col) => p.fill(r, r.h / 2.0, *col),
        Drawn::Mist(wall, apps) => p.rounded(r, r.w / 2.0, || {
            let night = smooth_core::color::rgb(0x0b141c);
            p.fill(r, 0.0, night);
            if let Some(b) = wall {
                // As wide as the whole little desktop, of which this is the middle.
                p.image_soft(b, r.center(r.h * b.w as f32 / b.h as f32, r.h).inset(-4.0, -4.0), 1.6, true);
            }
            p.fill(r, 0.0, night.alpha(0.34));
            let step = 13.5;
            for (i, b) in apps.iter().enumerate() {
                let y = (i as f32 - (apps.len() as f32 - 1.0) / 2.0) * step;
                p.image_soft(b, r.center(16.0, 16.0).offset(0.0, y), 3.2, false);
            }
            p.fill_gradient(rect(r.x, r.y, r.w, 11.0), 0.0, &[(0.0, night.alpha(0.55)), (1.0, night.alpha(0.0))], false);
        }),
        Drawn::Folder(apps) => {
            p.fill(r, r.h * 0.27, c.text.alpha(0.17));
            let place = |a: Rect, i: usize, gap: f32| {
                let s = (a.w - gap) / 2.0;
                rect(a.x + (i % 2) as f32 * (s + gap), a.y + (i / 2) as f32 * (s + gap), s, s)
            };
            let inside = r.inset(r.w * 0.125, r.w * 0.125);
            for (i, b) in apps.iter().enumerate().take(7) {
                let q = if i < 3 { place(inside, i, r.w * 0.085) } else { place(place(inside, 3, r.w * 0.085), i - 3, r.w * 0.045) };
                p.image_fit(b, q, 1.0);
            }
        }
        // Four drops around a point.
        Drawn::Mark => {
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let s = r.h * 0.285;
                let q = rect(r.cx() + if dx < 0.0 { -s - 1.0 } else { 1.0 }, r.cy() + if dy < 0.0 { -s - 1.0 } else { 1.0 }, s, s);
                p.fill(q, s * 0.38, if dx * dy > 0.0 { c.accent } else { c.accent.mix(c.text, 0.55) });
            }
        }
    }
}

/// `1,5 GB` style, short.
pub fn bytes(n: u64) -> String {
    let n = n as f64;
    let (v, u) = match n {
        n if n >= 1e12 => (n / 1099511627776.0, "TB"),
        n if n >= 1e9 => (n / 1073741824.0, "GB"),
        n if n >= 1e6 => (n / 1048576.0, "MB"),
        _ => (n / 1024.0, "KB"),
    };
    let s = if v >= 100.0 || u == "KB" { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{} {u}", if smooth_core::i18n::polish() { s.replace('.', ",") } else { s })
}
