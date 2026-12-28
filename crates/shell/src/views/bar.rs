//! The bar: the islands and the pill at rest.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_core::agents::Phase;
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::{Ai, Count, Detail, DiskShows, Island};
use smooth_core::date::{countdown, minutes, span, Date};
use smooth_core::feeds::Sky;
use smooth_core::i18n::{plural, tr, weekday_short};
use smooth_core::{rect, Rect};

pub const H: f32 = 46.0;
pub const PILL_H: f32 = 46.0;
pub const SLOT: f32 = 44.0;
/// Corners of the islands, and of the highlight that lies 3 units inside them.
pub const ROUND: f32 = 14.0;
const INNER: f32 = 11.0;
/// The slit onto the desktop, and how wide it opens under the pointer.
pub const SLIT: f32 = 16.0;
pub const SLIT_OPEN: f32 = 72.0;
pub const SLIT_ROUND: f32 = 8.0;
/// The hit target stays fixed while an app opens or closes.
const PLACE: f32 = 40.0;
const FOLDER: f32 = 33.0;
/// Leave space below running apps for the mark.
const RISE: f32 = 1.0;
/// The sprite of the mark, among those of the apps.
const START: &str = "start:";
/// The picture of a screenshot in the pill.
const SHOT_H: f32 = 34.0;
const SHOT_GAP: f32 = 6.0;
pub const SHOT_ROUND: f32 = ROUND - SHOT_GAP;
pub const CODE_SIZE: (f32, f32) = (400.0, 196.0);

/// Lays things out from left to right. Without a painter it only measures.
struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    c: Palette,
    x: f32,
    h: f32,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(self.x, 0.0, w, self.h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    fn gap(&mut self, w: f32) {
        self.x += w;
    }
    fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    /// Text in the space `like` would take, so that the island does not twitch with every digit.
    fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let w = self.sh.measure(s, size, weight, None).0.max(self.sh.measure(like, size, weight, None).0).ceil() + 1.0;
        self.add(w, |ui, r| ui.text(s, r, size, weight, col));
    }
    fn icon(&mut self, glyph: char, size: f32, col: Color) {
        self.add(size + 2.0, |ui, r| ui.icon(glyph, r, size, col));
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    let h = if i == Island::Pill { pill_height(st) } else { H };
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h };
    island(&mut f, st, ctx, i);
    (f.x.ceil(), h)
}
pub fn pill_height(st: &State) -> f32 {
    match st.pill() {
        Pill::Toast => 62.0,
        _ => PILL_H,
    }
}
pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, c, h) = (ui.st, ui.ctx, ui.c, ui.p.area().h);
    let sh = ui.p.shared();
    if let Some(whole) = whole(st, i) {
        let a = ui.p.area();
        let s = ui.spot(a, &whole.0, ROUND, whole.1);
        s.alt = Act::Open(What::Menu(Menu::Bar));
        s.detail = detail(st, i);
        s.take = st.shot.map(|s| s.id).filter(|_| i == Island::Pill && st.pill() == Pill::Shot);
    }
    island(&mut Flow { ui: Some(ui), sh, c, x: 0.0, h }, st, ctx, i);
}

/// What an island says, in words.
fn detail(st: &State, i: Island) -> String {
    let s = &st.stats;
    match i {
        Island::Memory if s.mem_total > 0 => format!("{}, {}", percent(s.mem_used as f32 / s.mem_total as f32), bytes(s.mem_used)),
        Island::Cpu => percent(s.cpu),
        Island::Disk => s.disks.first().map_or(String::new(), |d| match st.cfg.bar.disk {
            DiskShows::Free => format!("{}: {} {}", d.letter, bytes(d.free), tr("free")),
            DiskShows::Activity => format!("{}: {} {}", d.letter, percent(d.busy), tr("active")),
        }),
        Island::Network => format!("{} {}, {} {}", tr("Download"), speed(s.down), tr("Upload"), speed(s.up)),
        Island::Ai => {
            let all: Vec<_> = on_bar(st).map(|(p, w)| format!("{} {}", p.name, limit(&st.cfg.ai, &p.maker, w.used))).collect();
            all.join(", ")
        }
        Island::ScreenTime => span(st.screen.total(Date::of(st.now))),
        _ => String::new(),
    }
}

/// Islands that are one big button: what they are called and what they open.
fn whole(st: &State, i: Island) -> Option<(String, Act)> {
    let w = |s: &'static str| Some((tr(s).to_string(), Act::Toggle(What::Widget(i))));
    match i {
        Island::Pill => Some(match st.pill() {
            Pill::Toast => {
                let t = st.toast.as_ref()?;
                (
                    format!("{}: {}. {}", t.note.app, t.note.title, t.note.body),
                    match &t.to {
                        To::Sender => Act::NoteOpen(t.note.id),
                        To::Thread(id) => Act::Agent(id.clone()),
                        To::Update => Act::Open(What::Update),
                    },
                )
            }
            Pill::Agents => match st.busy_agents()[..] {
                [a] => (format!("{}: {}", a.title, doing(a.phase)), Act::Agent(a.id.clone())),
                _ => ("T3 Code".into(), st.t3().map_or(Act::Toggle(What::Home), |a| Act::App(a.id.clone()))),
            },
            Pill::Shot => (tr("Screenshot").into(), Act::Open(What::Shot)),
            Pill::Code => (format!("{}: {}", tr("Copy"), st.code.as_ref()?.digits), Act::CopyCode),
            Pill::Media => (st.track.as_ref().map(|t| format!("{} – {}", t.title, t.artist))?, Act::Toggle(What::Home)),
            _ => (tr("Home").to_string(), Act::Toggle(What::Home)),
        }),
        Island::Memory => w("Memory"),
        Island::Cpu => w("Processor"),
        Island::Disk => w("Disks"),
        Island::Network => w("Network"),
        Island::Github => w("GitHub"),
        Island::ScreenTime => w("Screen time"),
        Island::Wallpaper => w("Wallpaper"),
        Island::Status | Island::Apps | Island::Tray | Island::Ai | Island::Desktop => None,
    }
}

/// The AI accounts on the bar, each with the limit that stands for it.
fn on_bar(st: &State) -> impl Iterator<Item = (&smooth_core::usage::Plan, smooth_core::usage::Window)> {
    let seats = smooth_core::usage::seats(&st.cfg.ai, &st.accounts);
    st.accounts.iter().zip(seats).filter(|x| x.1 == smooth_core::config::Seat::Bar).filter_map(|(p, _)| Some((p, p.main(st.cfg.ai.number, utc(st))?)))
}

pub fn percent(v: f32) -> String {
    format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as u32)
}
pub fn load_color(c: &Palette, v: f32) -> Color {
    if v > 0.92 {
        c.bad
    } else if v > 0.8 {
        c.warn
    } else {
        c.accent
    }
}
/// The colour a service is known by.
pub fn brand(maker: &str) -> Option<Color> {
    match maker.to_lowercase().as_str() {
        "claude" | "anthropic" => Some(rgb(0xe8825a)),
        "codex" | "openai" => Some(rgb(0x4f8dff)),
        _ => None,
    }
}
/// A limit: in the colour of its service until it is nearly used up. The second is for the empty part.
pub fn limit_colors(c: &Palette, maker: &str, v: f32) -> (Color, Color) {
    match brand(maker).filter(|_| v <= 0.92) {
        Some(b) => (b, b.alpha(0.24)),
        None => (load_color(c, v), load_track(c, v)),
    }
}
/// How long a limit lasts: `5h`, `7d`.
fn lasts(seconds: i64) -> String {
    match seconds {
        s if s >= 86400 => format!("{}d", s / 86400),
        s => format!("{}h", s / 3600),
    }
}
/// The empty part next to it. That is all there is to see of a limit with nothing left, so it has to say so.
pub fn load_track(c: &Palette, v: f32) -> Color {
    if v > 0.8 {
        load_color(c, v).alpha(0.3)
    } else {
        c.track
    }
}
/// How far a limit is used, in words.
pub fn limit(ai: &Ai, maker: &str, used: f32) -> String {
    let p = percent(ai.shown(maker, used / 100.0));
    match ai.counts(maker) {
        Count::Left => tr("{} left").replace("{}", &p),
        Count::Used => tr("{} used").replace("{}", &p),
    }
}
pub fn speed(v: f64) -> String {
    format!("{}/s", bytes(v as u64))
}

fn gauge(f: &mut Flow, v: f32, glyph: char) {
    let c = f.c;
    f.add(24.0, |ui, r| {
        ui.p.ring(r.cx(), r.cy(), 11.0, 2.4, v, load_color(&c, v), c.track);
        ui.icon(glyph, r, 10.0, c.dim);
    });
}

pub fn sky_glyph(s: Sky, day: bool) -> &'static str {
    match s {
        Sky::Clear if day => "☀️",
        Sky::Clear => "🌙",
        Sky::Partly if day => "⛅",
        Sky::Partly | Sky::Cloudy => "☁️",
        Sky::Fog => "🌫️",
        Sky::Rain => "🌧️",
        Sky::Snow => "🌨️",
        Sky::Storm => "⛈️",
    }
}
pub fn degrees(st: &State, t: f32) -> String {
    let t = if st.cfg.weather.units == smooth_core::config::Units::Fahrenheit { t * 1.8 + 32.0 } else { t };
    format!("{}°", t.round() as i32)
}
pub fn net_glyph(st: &State) -> char {
    let n = &st.net;
    if n.name.is_empty() {
        g::OFFLINE
    } else if n.wireless {
        g::WIFI[n.bars.min(4) as usize]
    } else {
        g::ETHERNET
    }
}
pub fn volume_glyph(st: &State) -> char {
    let s = &st.sound;
    match (s.volume * 100.0) as u32 {
        _ if s.muted => g::MUTE,
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    }
}
pub fn battery_indicator(b: &smooth_platform::power::Battery, c: &Palette) -> (char, Option<Color>) {
    let i = ((b.percent as usize + 5) / 10).min(10);
    // Windows can pause charging at a battery limit while the laptop still runs on AC.
    if b.plugged || b.charging {
        let green = if c.dark { c.good } else { rgb(0x005d31) };
        (g::CHARGING[i], Some(green))
    } else {
        (g::BATTERY[i], None)
    }
}

fn pinned_tray(st: &State) -> impl Iterator<Item = usize> + '_ {
    st.cfg.bar.tray_pins.iter().filter_map(|key| st.tray.iter().position(|t| t.available() && t.pin_key == *key))
}

fn tray(f: &mut Flow, st: &State, ctx: Ctx) {
    let pins: Vec<_> = pinned_tray(st).collect();
    if pins.is_empty() {
        return;
    }
    let slots = ((ctx.w * 0.18 / 32.0) as usize).max(2);
    let visible = if pins.len() > slots { slots - 1 } else { pins.len() };
    f.gap(7.0);
    for &i in &pins[..visible] {
        f.add(32.0, |ui, r| super::quick::tray_icon(ui, i, r.center(32.0, 32.0)));
    }
    if visible < pins.len() {
        f.add(36.0, |ui, r| {
            let q = r.center(36.0, 32.0);
            ui.center(&format!("+{}", pins.len() - visible), q, 12.0, 600, ui.c.dim);
            ui.spot(q, tr("In the background"), 11.0, Act::Open(What::Quick(Quick::Main)));
        });
    }
    f.gap(7.0);
}

/// The limits of the AI accounts, beside the clock.
fn limits(f: &mut Flow, st: &State) {
    let c = f.c;
    let mut any = false;
    let cfg = &st.cfg.ai;
    if cfg.detail == Detail::Rings && on_bar(st).next().is_some() {
        // One small thing, quiet until a limit is nearly used up. The rest is a click away.
        f.add(30.0, |ui, r| {
            // The first one is innermost: Claude inside, Codex around it.
            let all: Vec<_> = on_bar(st).take(3).collect();
            for (i, (p, w)) in all.iter().rev().enumerate() {
                let v = w.used / 100.0;
                let (full, empty) = limit_colors(&c, &p.maker, v);
                ui.p.ring(r.cx(), r.cy(), 13.4 - 4.7 * i as f32, 2.9, cfg.shown(&p.maker, v), full, empty);
            }
        });
        return;
    }
    let mut last = 0;
    for (p, w) in on_bar(st) {
        let v = w.used / 100.0;
        let shown = cfg.shown(&p.maker, v);
        f.gap(if any { 12.0 } else { 0.0 });
        any = true;
        // Said once when it is the same for all of them.
        if w.length != last && w.length > 0 {
            f.text(&lasts(w.length), 12.5, 400, c.dim);
            f.gap(8.0);
            last = w.length;
        }
        let (full, empty) = limit_colors(&c, &p.maker, v);
        f.add(20.0, |ui, r| ui.p.ring(r.cx(), r.cy(), 8.5, 3.0, shown, full, empty));
        f.gap(7.0);
        if cfg.detail == Detail::Names {
            f.text(&p.name, 12.5, 400, c.dim);
            f.gap(5.0);
        }
        f.sized(&percent(shown), "88%", 13.0, 600, c.text);
    }
    if !any {
        f.icon(g::BOLT, 14.0, c.dim);
        f.gap(7.0);
        f.text(tr("AI limits"), 12.5, 400, c.dim);
    }
}

/// From one app in the open slit to the next.
const STEP: f32 = 22.0;

/// The slit at the end: a slice of the desktop, or the apps that wait while the desktop is out.
/// Always painted as wide as it opens; the glass shows the middle of it.
fn slit(ui: &mut Ui) {
    let (st, a) = (ui.st, ui.p.area());
    let (out, open) = (st.away(), st.slit == Some(ui.ctx.monitor));
    let black = rgb(0x05070b);
    match &st.wallpaper {
        Some(b) => ui.p.image(b, a, 0.0, 1.0),
        None => ui.p.fill(a, 0.0, ui.c.track),
    }
    if out {
        // The same pictures in both places: a column at rest, dealt out in a row as the slit opens.
        let ids = st.waiting();
        let n = ids.len() as f32;
        let size = if open { 16.0 } else { 12.0 };
        for (i, id) in ids.into_iter().enumerate() {
            let from = i as f32 - (n - 1.0) / 2.0;
            let (x, y) = if open { (a.cx() + from * STEP, a.cy() + 1.0) } else { (a.cx(), a.cy() + from * 14.0) };
            let draw = st.icon(id).map_or_else(|| Drawn::Letter(st.app_name(id)), |b| Drawn::Icon(b, 1.0));
            ui.out.sprites.push(Sprite { key: id.into(), r: rect(x - size / 2.0, y - size / 2.0, size, size), draw, magnify: false });
        }
        if !open {
            // The apps wait behind it. Last, so it is over the others.
            let apps = st.waiting().into_iter().filter_map(|id| st.icon(id)).collect();
            ui.out.sprites.push(Sprite { key: "mist".into(), r: rect(a.cx() - SLIT / 2.0, a.y, SLIT, a.h), draw: Drawn::Mist(st.wallpaper.clone(), apps), magnify: false });
        }
    }
    // It lies deeper than the bar.
    ui.p.fill_gradient(rect(a.x, a.y, a.w, 11.0), 0.0, &[(0.0, black.alpha(0.55)), (1.0, black.alpha(0.0))], false);
    let label = tr(if out { "Bring windows back" } else { "Show desktop" });
    let tip = if out { label } else { tr("Show desktop, hold to peek") };
    let s = ui.spot(a, label, SLIT_ROUND, Act::Desktop);
    s.glow = None;
    s.alt = Act::Open(What::Menu(Menu::Bar));
    s.tip = Some(tip.into());
    if out && open {
        // Only the icon itself: above, below and beside it everything comes back.
        let ids = st.waiting();
        let mid = (ids.len() as f32 - 1.0) / 2.0;
        for (i, id) in ids.into_iter().enumerate() {
            let name = st.app_name(id);
            let s = ui.spot(rect(a.cx() + (i as f32 - mid) * STEP - STEP / 2.0, a.cy() - STEP / 2.0, STEP, STEP), &name, SLIT_ROUND, Act::Bring(id.into()));
            s.glow = None;
            s.alt = Act::Open(What::Menu(Menu::Bar));
            s.tip = Some(name);
        }
    }
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    let day = Date::of(st.now);
    match i {
        Island::Pill => return pill(f, st),
        Island::Apps => return apps(f, st, ctx),
        Island::Tray => return tray(f, st, ctx),
        Island::Desktop => {
            match &mut f.ui {
                Some(ui) => slit(ui),
                None => f.x = SLIT,
            }
            return;
        }
        Island::Status => {
            f.gap(3.0);
            let chunk = |f: &mut Flow, label: &str, detail: String, act: Act, draw: &mut dyn FnMut(&mut Flow)| {
                let from = f.x;
                // As much room beside what is drawn as above and below it: 12, and icons and text bring one of it.
                f.gap(11.0);
                draw(f);
                f.gap(11.0);
                let r = rect(from, 3.0, f.x - from, f.h - 6.0);
                if let Some(ui) = &mut f.ui {
                    let s = ui.spot(r, label, INNER, act);
                    s.alt = Act::Open(What::Menu(Menu::Bar));
                    s.detail = detail;
                }
            };
            if let Some(w) = &st.weather {
                chunk(f, tr("Weather"), degrees(st, w.temp), Act::Toggle(What::Weather), &mut |f| {
                    let sky = sky_glyph(w.sky, w.day);
                    let width = f.sh.measure(sky, 14.0, 400, None).0.ceil() + 1.0;
                    f.add(width, |ui, r| ui.p.emoji(sky, r, Ui::style(14.0, 400, c.text, Align::Left)));
                    f.gap(5.0);
                    f.text(&degrees(st, w.temp), 13.0, 600, c.text);
                });
            }
            let mut now = format!("{}, {}", if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name }, percent(st.sound.volume));
            if let Some(r) = st.update.newer() {
                now += &format!(", {}", tr("Smooth {} is here").replace("{}", &r.version.to_string()));
            }
            chunk(f, tr("Quick settings"), now, Act::Toggle(What::Quick(Quick::Main)), &mut |f| {
                if !st.in_use.microphone.is_empty() {
                    f.icon(g::MIC, 13.0, c.warn);
                    f.gap(7.0);
                }
                if !st.in_use.camera.is_empty() {
                    f.icon(g::CAMERA, 13.0, c.good);
                    f.gap(7.0);
                }
                f.icon(net_glyph(st), 15.0, if st.net.online { c.text } else { c.dim });
                let (x, y) = (f.x + 1.0, f.h / 2.0 - 7.0);
                if let Some(ui) = &f.ui {
                    ui.news(x, y);
                }
                f.gap(8.0);
                f.icon(volume_glyph(st), 15.0, if st.sound.muted { c.dim } else { c.text });
                if let Some(b) = &st.battery {
                    f.gap(8.0);
                    let (glyph, tint) = battery_indicator(b, &c);
                    f.icon(glyph, 17.0, tint.unwrap_or(if b.percent <= 10 { c.bad } else { c.text }));
                    f.gap(3.0);
                    f.sized(&format!("{}%", b.percent), "88%", 12.5, 400, tint.unwrap_or(c.dim));
                }
            });
            if st.cfg.bar.memory {
                let p = smooth_core::memory::percent(st.stats.mem_used, st.stats.mem_total);
                let value = p.map_or_else(|| "–%".into(), |v| format!("{v}%"));
                let col = p.filter(|v| *v > 80).map_or(c.text, |v| load_color(&c, v as f32 / 100.0));
                chunk(f, tr("Memory"), value.clone(), Act::Toggle(What::Widget(Island::Memory)), &mut |f| {
                    f.icon(g::MEMORY, 16.0, col);
                    f.gap(5.0);
                    let width = f.sh.measure("88%", 13.0, 600, None).0.ceil() + 1.0;
                    f.add(width, |ui, r| ui.center(&value, r, if p == Some(100) { 11.0 } else { 13.0 }, 600, col));
                });
            }
            let now = smooth_core::i18n::long_date(day) + ", " + &st.clock(minutes(st.now));
            chunk(f, tr("Home"), now, Act::Toggle(What::Home), &mut |f| {
                f.text(&format!("{} {}", weekday_short(day.weekday()), day.d), 13.0, 400, c.dim);
                f.gap(7.0);
                f.sized(&st.clock(minutes(st.now)), &st.clock(20 * 60), 13.5, 600, c.text);
            });
            if st.cfg.bar.order.contains(&Island::Ai) {
                chunk(f, tr("AI limits"), detail(st, Island::Ai), Act::Toggle(What::Widget(Island::Ai)), &mut |f| limits(f, st));
                if let Some(s) = f.ui.as_mut().and_then(|ui| ui.out.spots.last_mut()).filter(|_| st.cfg.ai.detail == Detail::Rings) {
                    // Without words on it, it says them when pointed at.
                    s.tip = Some(s.detail.clone());
                }
            }
            f.gap(3.0);
            return;
        }
        _ => {}
    }
    f.gap(12.0);
    match i {
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            gauge(f, v, g::MEMORY);
            f.gap(8.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(6.0);
            f.sized(&bytes(s.mem_used), &bytes(s.mem_total), 12.5, 400, c.dim);
        }
        Island::Cpu => {
            let v = st.stats.cpu;
            f.icon(g::CPU, 15.0, c.dim);
            f.gap(7.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(8.0);
            f.add(52.0, |ui, r| {
                let mut h: Vec<f32> = st.cpu.iter().copied().collect();
                while h.len() < 30 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(rect(r.x, 11.0, r.w, r.h - 22.0), &h[h.len() - 30..], 1.6, load_color(&c, v), true);
            });
        }
        Island::Disk => {
            let d = st.stats.disks.first().cloned().unwrap_or_default();
            match st.cfg.bar.disk {
                DiskShows::Free => {
                    let v = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
                    gauge(f, v, g::DISK);
                    f.gap(8.0);
                    f.text(&bytes(d.free), 13.0, 600, c.text);
                    f.gap(5.0);
                    f.text(tr("free"), 12.5, 400, c.dim);
                }
                DiskShows::Activity => {
                    gauge(f, d.busy, g::DISK);
                    f.gap(8.0);
                    f.sized(&percent(d.busy), "88%", 13.0, 600, c.text);
                }
            }
        }
        Island::Network => {
            for (glyph, v) in [('↓', st.stats.down), ('↑', st.stats.up)] {
                f.text(&glyph.to_string(), 13.0, 600, c.accent);
                f.gap(4.0);
                f.sized(&speed(v), "88.8 MB/s", 12.5, 400, c.text);
                f.gap(if glyph == '↓' { 8.0 } else { 0.0 });
            }
        }
        Island::Github => {
            let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
            f.icon(g::CODE, 14.0, c.dim);
            f.gap(8.0);
            f.text(&today.to_string(), 13.0, 600, c.text);
            f.gap(5.0);
            f.text(tr("today"), 12.5, 400, c.dim);
            f.gap(9.0);
            for i in (0..7).rev() {
                let level = st.github.iter().find(|d| d.0 == day.add(-i)).map_or(0, |d| d.1);
                f.add(10.0, |ui, r| ui.p.fill(r.center(10.0, 10.0), 3.0, level_color(&c, level)));
                f.gap(if i > 0 { 3.0 } else { 0.0 });
            }
        }
        Island::ScreenTime => {
            for (id, _) in st.screen.top(day, 3) {
                f.add(20.0, |ui, r| ui.picture(&IconRef::App(id), r.center(20.0, 20.0)));
                f.gap(3.0);
            }
            f.gap(5.0);
            f.text(&span(st.screen.total(day)), 13.0, 600, c.text);
        }
        Island::Wallpaper => {
            f.x = 5.0;
            f.add(74.0, |ui, r| {
                let r = r.inset(0.0, 5.0);
                match &st.wallpaper {
                    Some(b) => ui.p.image(b, r, ROUND - 5.0, 1.0),
                    None => ui.p.fill(r, ROUND - 5.0, c.track),
                }
            });
            f.gap(5.0);
            return;
        }
        _ => {}
    }
    f.gap(12.0);
}

/// Seconds since 1970 in UTC; the state keeps local time.
pub fn utc(_: &State) -> i64 {
    smooth_platform::util::now()
}
pub fn level_color(c: &Palette, level: u8) -> Color {
    match level {
        0 => c.track,
        n => c.accent.alpha([0.35, 0.55, 0.78, 1.0][(n as usize - 1).min(3)]),
    }
}

fn app_icon_size(size: f32, image: &smooth_compose::Bitmap) -> f32 {
    // Full tiles need a gutter even at the peak of the hover zoom, above the running mark.
    if image.fills_corners() {
        (size * 0.9).round().clamp(smooth_core::config::Bar::ICON_SIZE_MIN, 24.0)
    } else {
        size
    }
}

fn task_icon(slot: Rect, size: f32, running: bool) -> (Rect, f32) {
    let icon = slot.center(size, size);
    if running {
        (icon.offset(0.0, -RISE), 0.0)
    } else {
        // Keep a margin for the largest zoomed icons without changing the clickable area.
        (icon, ((30.0 - size) / 2.0).clamp(1.0, 2.0))
    }
}

fn apps(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    let icon = st.cfg.bar.icon_size;
    f.gap(1.0);
    // The folder is bigger than the icons, so it needs a little more room to look evenly spaced.
    f.add(SLOT + 3.0, |ui, r| {
        // As far from the end of the island as from its edges.
        let a = rect(r.x + 2.0, r.y, PLACE, r.h).center(PLACE, PLACE);
        let inside: Vec<_> = super::start::pinned(st).iter().take(7).filter_map(|id| st.icon(st.cfg.bar.icons.get(id).unwrap_or(id))).collect();
        let (draw, size) = if inside.is_empty() { (Drawn::Mark, icon) } else { (Drawn::Folder(inside), FOLDER) };
        ui.out.sprites.push(Sprite { key: START.into(), r: a.center(size, size).offset(0.0, -RISE), draw, magnify: true });
        let s = ui.spot(a, tr("Start"), INNER, Act::Toggle(What::Start));
        s.alt = Act::Open(What::Menu(Menu::Power));
        s.pic = Some(START.into());
    });
    let tasks = st.tasks_on(ctx.monitor);
    let n = tasks.len().min(ctx.apps);
    for t in &tasks[..n] {
        f.add(SLOT, |ui, r| {
            let name = st.app_name(&t.id);
            let on = t.windows.contains(&st.active);
            let alert = st.alert(t);
            let open = if t.windows.is_empty() { String::new() } else { format!(", {}", plural(t.windows.len() as u64, "tab", "tabs", ["karta", "karty", "kart"])) };
            let key = st.cfg.bar.icons.get(&t.id).unwrap_or(&t.id);
            let (size, draw) = match ui.st.icon(key) {
                Some(b) => (app_icon_size(icon, &b), Drawn::Icon(b, 1.0)),
                None => (icon, Drawn::Letter(name.clone())),
            };
            let running = !t.windows.is_empty();
            let (icon, inset) = task_icon(r, size, running);
            let s = ui.spot(r.center(PLACE, PLACE), &format!("{name}{open}"), INNER, Act::App(t.id.clone()));
            s.glow_inset = inset;
            s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            s.tip = Some(name);
            s.drag = Some(t.id.clone());
            s.pic = s.drag.clone();
            ui.out.sprites.push(Sprite { key: t.id.clone(), r: icon, draw, magnify: true });
            if running {
                let w = if on {
                    16.0
                } else if t.windows.len() > 1 {
                    9.0
                } else {
                    4.0
                };
                let col = if alert {
                    c.warn
                } else if on {
                    c.accent
                } else {
                    c.faint
                };
                ui.out.sprites.push(Sprite { key: format!("dot:{}", t.id), r: rect(r.cx() - w / 2.0, r.bottom() - 7.4, w, 3.0), draw: Drawn::Dot(col), magnify: false });
            }
        });
    }
    if n < tasks.len() {
        f.add(SLOT, |ui, r| {
            let alert = tasks[n..].iter().any(|t| st.alert(t));
            ui.icon(g::MORE, r, 16.0, if alert { c.warn } else { c.dim });
            ui.spot(r.center(PLACE, PLACE), tr("More apps"), INNER, Act::Toggle(What::Widget(Island::Apps)));
        });
    }
    f.gap(1.0);
}

/// What an agent is up to.
pub fn doing(p: Phase) -> &'static str {
    match p {
        Phase::Question => tr("Waiting for your answer"),
        Phase::Approval => tr("Waiting for your permission"),
        Phase::Failed => tr("Stopped by an error"),
        Phase::Done => tr("Finished"),
        Phase::Working | Phase::Idle => tr("At work"),
    }
}
pub fn greeting(st: &State) -> String {
    let hello = match minutes(st.now) / 60 {
        5..=11 => tr("Good morning"),
        12..=17 => tr("Good afternoon"),
        18..=22 => tr("Good evening"),
        _ => tr("Good night"),
    };
    let name = if st.cfg.general.name.is_empty() { st.user.split(' ').next().unwrap_or("") } else { &st.cfg.general.name };
    if name.is_empty() {
        hello.into()
    } else {
        format!("{hello}, {name}")
    }
}
/// The colour of the album cover, if that is wanted and there is one.
pub fn music_color(st: &State) -> Color {
    st.cover.as_ref().and_then(|c| c.2).filter(|_| st.cfg.look.album_colour).unwrap_or(st.pal.accent)
}

/// Where the picture of a screenshot sits in the pill.
pub fn shot_place(st: &State) -> Option<Rect> {
    let p = st.stash.get(st.shot?.id)?.picture?;
    let w = (SHOT_H * p.w as f32 / p.h.max(1) as f32).clamp(SHOT_H, 64.0).round();
    Some(rect(SHOT_GAP, (PILL_H - SHOT_H) / 2.0, w, SHOT_H))
}

fn pill(f: &mut Flow, st: &State) {
    let c = f.c;
    match st.pill() {
        Pill::Idle => {
            f.gap(18.0);
            f.add(8.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.5, c.accent));
            f.gap(9.0);
            f.text(&greeting(st), 13.5, 600, c.text);
            f.gap(18.0);
        }
        Pill::Agents => {
            let list = st.busy_agents();
            let Some(a) = list.first() else { return };
            let waits = a.phase.waits();
            f.gap(10.0);
            f.add(26.0, |ui, r| match st.t3() {
                Some(a) => ui.picture(&IconRef::App(a.id.clone()), r.center(26.0, 26.0)),
                None => ui.icon(g::CODE, r, 16.0, c.dim),
            });
            f.gap(10.0);
            let n = list.len() as u64;
            let title = match n {
                1 => a.title.clone(),
                _ if waits => plural(n, "agent waits for you", "agents wait for you", ["agent czeka na Ciebie", "agenci czekają na Ciebie", "agentów czeka na Ciebie"]),
                _ => plural(n, "agent at work", "agents at work", ["agent pracuje", "agenci pracują", "agentów pracuje"]),
            };
            let w = f.sh.measure(&title, 13.0, 600, None).0.ceil() + 2.0;
            f.add(w.clamp(60.0, 230.0), |ui, r| {
                if n > 1 {
                    return ui.text(&title, r, 13.0, 600, if waits { c.warn } else { c.text });
                }
                ui.text(&title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(doing(a.phase), rect(r.x, 23.0, r.w, 16.0), 11.5, 400, if waits { c.warn } else { c.dim });
            });
            f.gap(13.0);
        }
        Pill::Media => {
            let Some(t) = &st.track else { return };
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                match &st.cover {
                    Some(k) => ui.p.image(&k.1, r, 9.0, 1.0),
                    None => ui.picture(&IconRef::App(t.app.clone()), r),
                }
            });
            f.gap(10.0);
            let w = f.sh.measure(&t.title, 13.0, 600, None).0.max(f.sh.measure(&t.artist, 11.5, 400, None).0).ceil() + 2.0;
            let shown = w.clamp(60.0, 210.0);
            f.add(shown, |ui, r| {
                let full = ui.p.measure(&t.title, 13.0, 600);
                let (title, artist) = if t.artist.is_empty() { (r, None) } else { (rect(r.x, 6.0, r.w, 18.0), Some(rect(r.x, 23.0, r.w, 16.0))) };
                let style = Ui::style(13.0, 600, c.text, Align::Left);
                if full > r.w && st.cfg.look.marquee && st.moves() {
                    ui.out.marquee = Some((title, t.title.clone(), style));
                } else {
                    ui.p.text(&t.title, title, style);
                }
                if let Some(a) = artist {
                    ui.text(&t.artist, a, 11.5, 400, c.dim);
                }
            });
            f.gap(14.0);
            f.add(26.0, |ui, r| ui.out.wave = Some((r.center(26.0, 20.0), music_color(st))));
            f.gap(13.0);
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            f.gap(10.0);
            f.add(28.0, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0, 3.0, left / t.total.max(1) as f32, c.accent, c.track);
                ui.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0, c.dim);
            });
            f.gap(10.0);
            f.sized(&countdown(left.ceil() as i64), &countdown(t.total), 15.0, 600, c.text);
            f.gap(8.0);
            f.text(
                if t.paused.is_some() {
                    tr("Paused")
                } else if t.focus {
                    tr("Focus")
                } else {
                    tr("Timer")
                },
                12.5,
                400,
                c.dim,
            );
            f.gap(10.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
                ui.icon_button(r, gl, l, Act::TimerPause);
            });
            f.gap(8.0);
        }
        Pill::Toast => {
            let Some(Toast { note: n, .. }) = &st.toast else { return };
            f.gap(16.0);
            f.add(32.0, |ui, r| match smooth_core::color::Color::parse(&n.body) {
                _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center(34.0, 34.0)),
                Some(picked) => ui.p.fill(r.center(30.0, 30.0), 9.0, picked),
                None if n.app == smooth_core::APP => super::welcome::mark(ui, r.center(26.0, 26.0)),
                None => ui.icon(g::BELL, r, 20.0, c.dim),
            });
            f.gap(13.0);
            let body = n.body.replace('\n', " · ");
            let w = f.sh.measure(&n.title, 13.5, 600, None).0.max(f.sh.measure(&body, 12.5, 400, None).0).clamp(150.0, 330.0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(if n.title.is_empty() { &n.app } else { &n.title }, rect(r.x, 11.0, r.w, 20.0), 13.5, 600, c.text);
                ui.text(if body.is_empty() { &n.app } else { &body }, rect(r.x, 31.0, r.w, 18.0), 12.5, 400, c.dim);
            });
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                ui.icon_button(r.center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
            });
            f.gap(12.0);
        }
        Pill::Shot => {
            let Some((shot, item, place)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?, shot_place(st)?))) else { return };
            f.gap(SHOT_GAP);
            f.add(place.w, |ui, r| {
                let r = r.center(place.w, place.h);
                match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
                    Some(b) if !shot.away => {
                        ui.p.image(&b, r, SHOT_ROUND, 1.0);
                        ui.p.stroke(r, SHOT_ROUND, 1.0, c.line);
                    }
                    // Its place, until it is there.
                    _ => ui.p.fill(r, SHOT_ROUND, c.track),
                }
            });
            f.gap(11.0);
            let (title, sub) = (tr("Screenshot"), tr("Drag it anywhere"));
            let w = f.sh.measure(title, 13.0, 600, None).0.max(f.sh.measure(sub, 11.5, 400, None).0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(sub, rect(r.x, 23.0, r.w, 16.0), 11.5, 400, c.dim);
            });
            f.gap(13.0);
        }
        Pill::Code => {
            let Some(k) = &st.code else { return };
            f.gap(18.0);
            f.icon(g::KEY, 14.0, c.dim);
            f.gap(9.0);
            f.text(&spaced(&k.digits), 16.0, 600, c.text);
            f.gap(10.0);
            f.icon(if k.copied { g::CHECK } else { g::COPY }, 14.0, if k.copied { c.good } else { c.dim });
            f.gap(18.0);
        }
        Pill::Volume => {
            let v = if st.sound.muted { 0.0 } else { st.sound.volume };
            f.gap(16.0);
            f.icon(volume_glyph(st), 16.0, c.text);
            f.gap(12.0);
            f.add(130.0, |ui, r| {
                let b = rect(r.x, r.cy() - 3.0, r.w, 6.0);
                ui.p.fill(b, 3.0, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * v).max(if v > 0.0 { 6.0 } else { 0.0 }), b.h), 3.0, c.accent);
            });
            f.gap(12.0);
            f.sized(&percent(v), "100%", 13.0, 600, c.text);
            f.gap(16.0);
        }
        Pill::Next(i) => {
            let e = &st.events[i];
            let min = (e.start - st.now + 59) / 60;
            f.gap(16.0);
            f.icon(g::CALENDAR, 15.0, c.accent);
            f.gap(10.0);
            let w = f.sh.measure(&e.title, 13.0, 600, None).0.min(210.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&e.title, r, 13.0, 600, c.text));
            f.gap(8.0);
            f.text(&if min > 0 { format!("{} {min} min", tr("in")) } else { tr("now").to_string() }, 12.5, 400, c.dim);
            f.gap(18.0);
        }
    }
}

/// `482913` → `482 913`.
pub fn spaced(d: &str) -> String {
    let n = d.chars().count();
    if n < 5 || d.contains(['-', ' ']) {
        return d.into();
    }
    d.chars().take(n / 2).chain([' ']).chain(d.chars().skip(n / 2)).collect()
}

/// A one-time code from a notification.
pub fn code(ui: &mut Ui) {
    let Some(k) = &ui.st.code else { return };
    let c = ui.c;
    let mut a = ui.p.area().inset(22.0, 20.0);
    let mut head = a.cut_top(22.0);
    ui.icon_button(head.cut_right(24.0).center(24.0, 24.0), g::CLOSE, tr("Close"), Act::Close);
    ui.icon(g::KEY, head.cut_left(18.0), 14.0, c.dim);
    head.cut_left(8.0);
    ui.text(&format!("{} {}", tr("Code from"), k.from), head, 13.0, 400, c.dim);
    a.cut_top(16.0);
    let row = a.cut_top(60.0);
    let n = k.digits.chars().count();
    let half = if n >= 5 { n / 2 } else { n };
    let (w, gap, mid) = (((row.w - 16.0) / n as f32 - 6.0).min(48.0), 6.0, 14.0);
    let total = n as f32 * w + (n as f32 - 1.0) * gap + if half < n { mid - gap } else { 0.0 };
    let mut x = row.cx() - total / 2.0;
    for (i, ch) in k.digits.chars().enumerate() {
        let r = rect(x, row.y, w, row.h);
        ui.glass(r, 13.0, if k.copied { Finish::Wash(c.good) } else { Finish::Plain });
        ui.center(&ch.to_string(), r, 28.0, 600, if k.copied { c.good } else { c.text });
        x += w + if i + 1 == half { mid } else { gap };
    }
    let b = a.cut_bottom(38.0);
    let (gl, l) = if k.copied { (g::CHECK, tr("Copied")) } else { (g::COPY, tr("Copy")) };
    ui.button(b, Some(gl), l, if k.copied { Kind::Normal } else { Kind::Primary }, Act::CopyCode);
}

#[cfg(test)]
mod tests {
    #[test]
    fn unopened_icons_are_centered_until_the_running_mark_appears() {
        use super::*;
        let slot = rect(48., 0., SLOT, H);
        for size in 16..=32 {
            let (icon, inset) = task_icon(slot, size as f32, false);
            let glow = slot.center(PLACE, PLACE).inset(inset, inset);
            assert_eq!(icon.center_point(), glow.center_point());
            assert_eq!(glow.w, glow.h);
            assert!(glow.w >= icon.w * 1.16 && glow.w < PLACE);
            let (open, expanded) = task_icon(slot, size as f32, true);
            assert_eq!(open, icon.offset(0., -RISE));
            assert_eq!(expanded, 0.);
            if size <= 26 {
                assert_eq!(glow.w, 36.);
            }
        }
    }

    #[test]
    fn square_tiles_leave_room_for_the_running_mark_on_hover() {
        use super::*;
        use smooth_compose::Bitmap;
        let tile = Bitmap::kept(32, 32, vec![255; 32 * 32 * 4]);
        let mut inset = vec![255; 32 * 32 * 4];
        for y in [3, 28] {
            for x in [3, 28] {
                inset[4 * (y * 32 + x) + 3] = 0;
            }
        }
        let logo = Bitmap::new(32, 32, inset);
        let wide = Bitmap::new(32, 16, vec![255; 32 * 16 * 4]);
        for size in 16..=32 {
            let size = size as f32;
            let side = app_icon_size(size, &tile);
            assert!(side <= size && H / 2.0 - RISE + side * 1.16 / 2.0 <= H - 7.4 - 2.5);
            assert_eq!(app_icon_size(size, &logo), size);
            assert_eq!(app_icon_size(size, &wide), size);
        }
    }

    #[test]
    fn power_tint_follows_external_power_even_at_a_charge_limit() {
        use super::*;
        for (dark, background) in [(true, rgb(0x414458)), (false, rgb(0xcdd0dd))] {
            let c = Palette::new(dark, rgb(0x7aa2f7), 0.62);
            for percent in 0..=100 {
                let mut b = smooth_platform::power::Battery { percent, plugged: false, charging: false, saver: false, minutes: None };
                let i = (percent as usize + 5) / 10;
                assert_eq!(battery_indicator(&b, &c), (g::BATTERY[i], None));
                for (plugged, charging) in [(true, true), (true, false), (false, true)] {
                    (b.plugged, b.charging) = (plugged, charging);
                    let (glyph, tint) = battery_indicator(&b, &c);
                    assert_eq!(glyph, g::CHARGING[i]);
                    let green = tint.unwrap();
                    assert!(green.g > green.r && green.g > green.b && green.contrast(background) >= 4.5);
                }
            }
        }
    }
    #[test]
    fn codes_are_split_in_half() {
        assert_eq!(super::spaced("482913"), "482 913");
        assert_eq!(super::spaced("1234"), "1234");
        assert_eq!(super::spaced("AB-12-CD"), "AB-12-CD");
    }
}
