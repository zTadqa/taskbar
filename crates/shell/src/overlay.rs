//! One screen: its two windows, the islands and whatever is open above them.
use crate::button::{self, Handle};
use crate::clips::Flight;
use crate::desktops::Landing as DesktopLanding;
use crate::layout;
use crate::state::*;
use crate::surface::{px, Cx, Place, Surface};
use crate::ui::{Ctx, Spot};
use crate::views;
use crate::win;
use smooth_compose::parts::{Frame, Lens};
use smooth_compose::play::{Away, Carrier, Held, Touch};
use smooth_compose::thumbs::{Screen, Source, Stack};
use smooth_compose::veil::Veil;
use smooth_compose::{Backdrop, Bitmap, Gfx, GlassStyle, Layer, Thumbs};
use smooth_core::button::Button;
use smooth_core::config::{Edge, Hide, Island};
use smooth_core::{rect, Rect};
use smooth_motion::Motion;
use smooth_platform::taskbar::Strip;
use smooth_platform::util::Monitor;
use smooth_platform::wins::Landing;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;

/// Overlap the two 33 ms samples a little, including on a coarse system clock.
pub const WAVE_TIME: Duration = Duration::from_millis(90);

/// Something open on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub what: What,
    pub monitor: isize,
    /// What it belongs to: an island, a button, the point of a click.
    pub from: Rect,
}

/// A window taken from the bar by its picture, on its way to another place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cargo {
    pub win: isize,
    /// The pointer, on the desktop, and where on the picture it holds it, in units of the interface.
    pub at: (i32, i32),
    pub grip: (f32, f32),
    pub size: (f32, f32),
    /// The part of the desktop where letting go puts it back.
    pub home: Rect,
    /// Where it goes when it is let go now, if anywhere.
    pub to: Option<Landing>,
}

/// Which island a panel grows out of, if it does.
pub fn grows_from(st: &State, w: &What) -> Option<Island> {
    if st.cfg.bar.floating_panels {
        None
    } else {
        panel_owner(w)
    }
}

/// The island that normally expands, even when the panel is set to float.
pub fn panel_owner(w: &What) -> Option<Island> {
    match w {
        What::Home | What::Start | What::Code | What::Clips | What::Shot | What::Update => Some(Island::Pill),
        What::Quick(_) => Some(Island::Status),
        _ => None,
    }
}
pub fn in_the_middle(w: &What) -> bool {
    matches!(w, What::Settings(_) | What::Welcome(_) | What::Switcher)
}

/// How much of the bar a screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Here,
    /// Only the pill, because it has something to say.
    Pill,
    /// Nothing of it, but there is a panel in the middle of the screen.
    Panel,
    /// Nothing at all, and the window is gone too.
    Gone,
}

/// What decides about that.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    /// The bar is not wanted right now.
    pub away: bool,
    /// The pointer called it back.
    pub revealed: bool,
    /// Something belonging to the bar is open.
    pub used: bool,
    pub middle: bool,
    pub news: bool,
}
impl Side {
    pub fn of(s: Scene) -> Side {
        match s {
            _ if !s.away || s.revealed || s.used => Side::Here,
            _ if s.news => Side::Pill,
            _ if s.middle => Side::Panel,
            _ => Side::Gone,
        }
    }
    pub fn shows(self, i: Island) -> bool {
        match self {
            Side::Here => true,
            Side::Pill => i == Island::Pill,
            Side::Panel | Side::Gone => false,
        }
    }
}

#[derive(Default, Clone)]
pub struct Shown {
    pub panel: Option<Panel>,
    pub menu: Option<Panel>,
    pub tip: Option<Panel>,
    /// The colour preview outlives hover and the bar itself.
    pub picker: Option<Panel>,
    /// An island under the pointer while it is being dragged, and the pointer's place.
    pub held: Option<(Island, f32)>,
    pub cargo: Option<Cargo>,
}

/// The layers of a screen, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Menu,
    Sheet,
    Pop,
    Bar(Island),
    /// A notification in the corner.
    Toast(u8),
}

/// Start as small as its button.
const SMALL: f32 = 0.06;

pub struct Overlay {
    pub m: Monitor,
    pub scale: f32,
    pub ctx: Ctx,
    pub show: isize,
    pub input: isize,
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    /// The islands, and what opens above them.
    bars: ContainerVisual,
    panels: ContainerVisual,
    touch: Touch,
    style: GlassStyle,
    wall: Option<Layer>,
    lens: Lens,
    thumbs: Thumbs,
    stack: Option<Stack>,
    /// Hold the last live pictures while Windows removes the cover.
    landing_frame: Option<(std::thread::JoinHandle<()>, Instant)>,
    rack: Option<crate::rack::Rack>,
    pub ready: Option<crate::rack::Rack>,
    /// Painted during the tap interval, outside the visual tree, hit testing and live pictures.
    pub staged_switcher: Option<Box<Surface>>,
    pub landing: Option<DesktopLanding>,
    pending_thumbs: Option<(Instant, Vec<(isize, Rect)>)>,
    strip: Option<Strip>,
    pub bar: Vec<(Island, Surface)>,
    /// What takes each of them over the edge and back.
    carriers: Vec<(Island, Carrier)>,
    pop: Option<Surface>,
    sheet: Option<Surface>,
    menu: Option<Surface>,
    tip: Option<Surface>,
    /// The notifications in the corner, and what brings each of them in from the side.
    cards: Vec<(u8, Surface, Carrier)>,
    /// The picture under the pointer, and the outline and the shade of the place the window goes to.
    cargo: Option<Surface>,
    target: Option<[Frame; 2]>,
    leaving: Vec<(Surface, Option<Carrier>)>,
    /// Islands crowded out by the open panel, and what changed while they were away.
    aside: Vec<(Surface, Carrier, u32)>,
    /// Drag previews fading out after a drop, cards that slide away, and when to remove them.
    fading_drags: Vec<(ContainerVisual, Instant)>,
    /// Only one screenshot can own the pill. Fading clipboard drags are independent.
    shot_flight: Option<ContainerVisual>,
    /// What is being dragged out of the stash.
    held: Option<Held>,
    tab: Option<Tab>,
    region: Vec<(i32, i32, i32, i32, i32)>,
    pub side: Side,
    pub button: Option<Button>,
    pub button_hot: bool,
    pub button_lift: f32,
    /// Its button brought the bar back and has not sent it away since, not even while nothing covered it.
    pub called: bool,
    pub game: bool,
    handle: Option<Handle>,
    /// The pill is out without the others, so it takes the middle of the screen.
    alone: bool,
    /// What was out of sight goes to its new place unseen.
    unseen: bool,
    /// Something is full screen here, and the edge belongs to it.
    kept_off: bool,
    hide_at: Option<Instant>,
    /// The desktop over everything but the bar, and the window it is in.
    veil: Option<(Veil, isize)>,
    /// Reuse only the empty, hidden window. Pictures and targets go with the veil.
    spare_veil: Option<isize>,
}

/// A window on the pointer in Win+Tab. Live pictures cover everything in the window that shows, so it hangs in the one that
/// listens, which is above them. It is there only during the drag.
struct Tab {
    target: DesktopWindowTarget,
    visual: ContainerVisual,
    card: Layer,
    /// Only the tilt trails the pointer. The grip stays under it.
    lead: CompositionPropertySet,
    bin: Layer,
    over: Over,
    from: (f32, f32),
    until: Option<Instant>,
}
/// What the carried window would be dropped on.
#[derive(Clone, Copy, PartialEq)]
pub enum Over {
    Nothing,
    Desktop,
    Bin,
}
/// The pointer holds it by its icon.
const GRIP: (f32, f32) = (27.0, 26.0);
impl Drop for Tab {
    fn drop(&mut self) {
        let _ = self.target.Close();
    }
}

impl Overlay {
    pub fn pick_tab(&mut self, st: &State, motion: Motion, w: &smooth_platform::wins::Win, x: f32, y: f32) -> Result<()> {
        // One window has room for one target.
        self.tab = None;
        let k = self.scale;
        let wide = views::fold::held_width(self.gfx.shared.measure(&w.title, 14.5, 600, None).0.ceil() + 2.0);
        let c = &self.gfx.compositor;
        let gfx = self.gfx.big();
        let (visual, card) = (c.CreateContainerVisual()?, gfx.layer()?);
        card.paint(wide, views::fold::HELD, k, |p| views::fold::held(&crate::ui::Ui::new(p, st, self.ctx), w))?;
        crate::rack::shadow(&card.visual, k, 18.0, 8.0, smooth_core::color::rgb(0x020618).alpha(0.5))?;
        card.visual.SetCenterPoint(windows_numerics::Vector3 { X: GRIP.0 * k, Y: GRIP.1 * k, Z: 0.0 })?;
        visual.Children()?.InsertAtTop(&card.visual)?;
        let (root, bin, place) = (c.CreateContainerVisual()?, gfx.layer()?, views::fold::bin(st, self.ctx));
        bin.paint(place.w, place.h, k, |p| views::fold::draw_bin(p, st, false))?;
        crate::rack::shadow(&bin.visual, k, 18.0, 8.0, smooth_core::color::rgb(0x020618).alpha(0.4))?;
        bin.visual.SetCenterPoint(windows_numerics::Vector3 { X: place.w * k / 2.0, Y: place.h * k / 2.0, Z: 0.0 })?;
        let (bx, by) = ((place.x * k).round(), (place.y * k).round());
        bin.visual.SetOffset(windows_numerics::Vector3 { X: bx, Y: by, Z: 0.0 })?;
        root.Children()?.InsertAtTop(&bin.visual)?;
        root.Children()?.InsertAtTop(&visual)?;
        if !motion.reduced {
            smooth_compose::glass::go(&bin.visual, h!("Offset.Y"), Some(by + 60.0 * k), by, motion.panel(), Duration::ZERO)?;
            smooth_compose::glass::fade(&bin.visual, Some(0.0), 1.0, motion.popover(), Duration::ZERO)?;
        }
        let (px, py) = (((x - GRIP.0) * k).round(), ((y - GRIP.1) * k).round());
        visual.SetOffset(windows_numerics::Vector3 { X: px, Y: py, Z: 0.0 })?;
        let lead = c.CreatePropertySet()?;
        lead.InsertScalar(h!("x"), px)?;
        lead.InsertScalar(h!("y"), py)?;
        if !motion.reduced {
            let lean = c.CreateExpressionAnimationWithExpression(h!("Clamp((p.y - v.Offset.Y + (v.Offset.X - p.x) * 0.7) * s, -0.13, 0.13)"))?;
            lean.SetReferenceParameter(h!("v"), &visual)?;
            lean.SetReferenceParameter(h!("p"), &lead)?;
            lean.SetScalarParameter(h!("s"), 0.006 / k)?;
            card.visual.StartAnimation(h!("RotationAngle"), &lean)?;
        }
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(self.input), true)? };
        target.SetRoot(&root)?;
        smooth_compose::glass::scale(&card.visual, Some(0.78), 1.0, motion.pop(), Duration::ZERO)?;
        self.tab = Some(Tab { target, visual, card, lead, bin, over: Over::Nothing, from: (x, y), until: None });
        Ok(())
    }
    pub fn carry_tab(&mut self, st: &State, motion: Motion, x: f32, y: f32, over: Over) -> Result<()> {
        let k = self.scale;
        let Some(t) = &mut self.tab else {
            return Ok(());
        };
        let (px, py) = (((x - GRIP.0) * k).round(), ((y - GRIP.1) * k).round());
        t.visual.SetOffset(windows_numerics::Vector3 { X: px, Y: py, Z: 0.0 })?;
        if !motion.reduced {
            smooth_compose::glass::go(&t.lead, h!("x"), None, px, motion.carry(), Duration::ZERO)?;
            smooth_compose::glass::go(&t.lead, h!("y"), None, py, motion.carry(), Duration::ZERO)?;
        }
        if t.over != over {
            let (hot, was) = (over == Over::Bin, t.over == Over::Bin);
            t.over = over;
            let size = match over {
                Over::Nothing => 1.0,
                Over::Desktop => 0.88,
                Over::Bin => 0.5,
            };
            smooth_compose::glass::scale(&t.card.visual, None, size, motion.pop(), Duration::ZERO)?;
            if hot != was {
                let place = views::fold::bin(st, self.ctx);
                t.bin.paint(place.w, place.h, k, |p| views::fold::draw_bin(p, st, hot))?;
                smooth_compose::glass::scale(&t.bin.visual, None, if hot { 1.12 } else { 1.0 }, motion.pop(), Duration::ZERO)?;
            }
        }
        Ok(())
    }
    /// It shrinks into the desktop it goes to, or back to where it came from.
    pub fn land_tab(&mut self, motion: Motion, to: Option<(f32, f32)>) -> Result<()> {
        let k = self.scale;
        let Some(t) = &mut self.tab else {
            return Ok(());
        };
        let (x, y) = to.unwrap_or(t.from);
        let time = motion.content_in();
        smooth_compose::glass::go(&t.card.visual, h!("RotationAngle"), None, 0., motion.feedback(), Duration::ZERO)?;
        smooth_compose::parts::glide(&t.visual, ((x - GRIP.0) * k).round(), ((y - GRIP.1) * k).round(), motion.follow())?;
        smooth_compose::glass::zoom(&t.card.visual, None, 0.4, time)?;
        smooth_compose::glass::fade(&t.visual, None, 0.0, motion.content_out(), time.saturating_sub(motion.content_out()))?;
        smooth_compose::glass::fade(&t.bin.visual, None, 0.0, time, Duration::ZERO)?;
        t.until = Some(Instant::now() + time);
        Ok(())
    }

    pub fn new(gfx: &Rc<Gfx>, st: &State, m: &Monitor) -> Result<Overlay> {
        let (show, input) = win::pair(m.x, m.y, m.w, m.h)?;
        Self::inside(gfx, st, m, show, input).inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }
    fn inside(gfx: &Rc<Gfx>, st: &State, m: &Monitor, show: isize, input: isize) -> Result<Overlay> {
        let scale = m.scale * st.cfg.general.size.factor();
        let c = &gfx.compositor;
        // Not the topmost layer: live pictures of windows go above it.
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(show), false)? };
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let (bars, panels) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let glow = st.pal.accent;
        let touch = Touch::new(gfx, (620.0 * scale, 150.0 * scale), glow.alpha(0.55))?;
        root.Children()?.InsertAtTop(&touch.visual)?;
        root.Children()?.InsertAtTop(&bars)?;
        root.Children()?.InsertAtTop(&panels)?;
        let o = Overlay {
            ctx: Ctx { apps: 0, monitor: m.id, w: m.w as f32 / scale, h: m.h as f32 / scale },
            m: m.clone(),
            scale,
            show,
            input,
            gfx: gfx.clone(),
            _target: target,
            bars,
            panels,
            touch,
            style: GlassStyle::new(gfx, Backdrop::Solid, scale, Self::shadow(st))?,
            wall: None,
            lens: Lens::new(gfx)?,
            thumbs: Thumbs::new(show),
            stack: None,
            landing_frame: None,
            rack: None,
            ready: None,
            staged_switcher: None,
            landing: None,
            pending_thumbs: None,
            strip: None,
            bar: vec![],
            carriers: vec![],
            pop: None,
            sheet: None,
            menu: None,
            tip: None,
            cards: vec![],
            cargo: None,
            target: None,
            leaving: vec![],
            aside: vec![],
            fading_drags: vec![],
            shot_flight: None,
            held: None,
            tab: None,
            region: vec![],
            side: Side::Here,
            button: None,
            button_hot: false,
            button_lift: 0.0,
            called: false,
            game: false,
            handle: None,
            alone: false,
            unseen: false,
            kept_off: false,
            hide_at: None,
            veil: None,
            spare_veil: None,
        };
        win::visible(show, true);
        win::visible(input, true);
        Ok(o)
    }
    fn shadow(st: &State) -> f32 {
        if !st.cfg.look.shadow {
            0.0
        } else if st.pal.dark {
            1.0
        } else {
            0.55
        }
    }
    /// Pixels of the window as units of the interface.
    pub fn point(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }

    /// Glass made of a blurred picture of the wallpaper; `None` for live blur or a plain colour.
    pub fn restyle(&mut self, st: &State, motion: Motion, solid: bool, wall: Option<&Rc<Bitmap>>) -> Result<()> {
        self.forget_aside();
        self.wall = None;
        let backdrop = match wall {
            _ if solid => Backdrop::Solid,
            Some(b) => {
                let l = self.gfx.layer()?;
                l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0))?;
                l.stretch()?;
                let brush = l.brush().cast()?;
                self.wall = Some(l);
                Backdrop::Wallpaper(brush)
            }
            None => Backdrop::Live,
        };
        self.style = GlassStyle::new(&self.gfx, backdrop, self.scale, Self::shadow(st))?;
        self.ready = None;
        self.staged_switcher = None;
        if let Some(h) = self.handle.take() {
            self.bars.Children()?.Remove(&h.glass.root)?;
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        for s in self
            .bar
            .iter_mut()
            .map(|b| &mut b.1)
            .chain(self.cards.iter_mut().map(|c| &mut c.1))
            .chain([&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten())
        {
            s.redo(&cx, &self.style)?;
        }
        if motion.reduced {
            self.carry(st, motion, None, |i| Some(self.side.shows(i)));
            for (_, _, c) in &self.cards {
                c.enter(Away { x: 0.0, y: 0.0, scale: 1.0 }, None, Duration::ZERO, Duration::ZERO)?;
            }
        }
        if let Some(frames) = self.target.take() {
            for frame in frames {
                self.panels.Children()?.Remove(&frame.visual)?;
            }
        }
        Ok(())
    }

    pub fn rehearse(&self, st: &State, what: &What) {
        let (w, h) = views::size(st, &self.gfx.shared, self.ctx, what);
        self.gfx.rehearse(w, h, self.scale, |p| drop(crate::render::view(p, st, self.ctx, what, p.area())));
    }
    pub fn prepare_alt_tab(&mut self, st: &State, motion: Motion) {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let r = layout::switcher(st, self.ctx, views::switcher::size(st, self.ctx));
        self.staged_switcher = Surface::new(&cx, &self.style, size, &What::Switcher, r, (0.5, 0.5)).ok().map(Box::new);
    }
    pub fn prepare_fold(&mut self, st: &State, motion: Motion) {
        self.ready = None;
        if self.rack.is_none() && st.cfg.general.win_tab {
            let cx = Cx { gfx: &self.gfx.big(), st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
            self.ready = crate::rack::Rack::prepare(&cx).ok();
            if let Some(rack) = &mut self.ready {
                let size = (self.m.w as f32, self.m.h as f32);
                // A changed list, icon or title forces a repaint in reopen_fold.
                let build = if st.switch_mode == SwitchMode::WinTab && st.desktops.here() && !st.switch.is_empty() && st.draft(Field::Filter).is_empty() { Surface::new } else { Surface::blank };
                rack.controls = build(&cx, &self.style, size, &What::Switcher, rack.layout.sheet, (0.5, 0.5)).ok().map(Box::new);
            }
        }
    }

    /// Keep maximised windows off the bar.
    pub fn reserve(&mut self, st: &State, on: bool) {
        if !on {
            self.strip = None;
            return;
        }
        let height = (layout::STRIP * self.scale).round() as i32;
        self.strip.get_or_insert_with(|| Strip::new(self.show, win::STRIP)).set(&self.m, st.cfg.bar.edge == Edge::Top, height);
    }
    /// The part of the monitor the bar needs, down to the edge: `left, top, right, bottom`.
    pub fn area(&self, st: &State) -> (i32, i32, i32, i32) {
        let (m, h) = (&self.m, ((layout::STRIP + 4.0 - layout::MARGIN) * self.scale).round() as i32);
        match st.cfg.bar.edge {
            Edge::Bottom => (m.x, m.y + m.h - h, m.x + m.w, m.y + m.h),
            Edge::Top => (m.x, m.y, m.x + m.w, m.y + h),
        }
    }
    pub fn forget_strip(&mut self) {
        self.strip = None;
    }

    /// Bring everything on this screen in line with the state.
    pub fn refresh(&mut self, st: &State, motion: Motion, shown: &Shown, dirty: u32) -> Result<()> {
        let sh = self.gfx.shared.clone();
        let mine = |p: &Option<Panel>| p.clone().filter(|p| p.monitor == self.m.id);
        let (panel, menu, tip) = (mine(&shown.panel), mine(&shown.menu), mine(&shown.picker).or_else(|| mine(&shown.tip)));
        let grown = panel.as_ref().and_then(|p| Some((grows_from(st, &p.what)?, views::size(st, &sh, self.ctx, &p.what))));
        let mut places = layout::islands(st, &sh, &mut self.ctx, grown);
        // Adding a pin changes the width of the whole bar. Keep the switches under the pointer.
        if matches!(panel.as_ref().map(|p| &p.what), Some(What::Quick(Quick::Tray))) {
            let old = self.surface(Slot::Bar(Island::Status)).filter(|s| s.what == What::Quick(Quick::Tray));
            if let (Some(old), Some((_, new))) = (old, places.iter().find(|p| p.0 == Island::Status)) {
                let dx = old.rect.x - new.x;
                places.retain_mut(|(i, r)| {
                    r.x += dx;
                    *i == Island::Status || (r.x >= layout::MARGIN && r.right() <= self.ctx.w - layout::MARGIN)
                });
            }
        }
        if self.alone {
            if let Some(p) = places.iter_mut().find(|p| p.0 == Island::Pill) {
                p.1.x = ((self.ctx.w - p.1.w) / 2.0).round();
            }
        }
        if let Some((i, x)) = shown.held {
            if let Some(p) = places.iter_mut().find(|p| p.0 == i) {
                p.1.x = x - p.1.w / 2.0;
            }
        }
        let bottom = st.cfg.bar.edge == Edge::Bottom;
        let edge = if bottom { (0.5, 1.0) } else { (0.5, 0.0) };
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let first = self.bar.is_empty();
        let unseen = std::mem::take(&mut self.unseen);

        let mut old = std::mem::take(&mut self.bar);
        for (_, _, missed) in &mut self.aside {
            *missed |= dirty;
        }
        for (i, r) in &places {
            let what = panel.as_ref().map(|p| &p.what).filter(|_| grown.is_some_and(|(owner, _)| owner == *i)).cloned().unwrap_or(What::Island(*i));
            match old.iter().position(|b| b.0 == *i) {
                Some(k) => {
                    let (_, mut s) = old.remove(k);
                    let held = shown.held.is_some_and(|h| h.0 == *i);
                    let opens = matches!(s.what, What::Island(_)) && !matches!(what, What::Island(_));
                    // Growing swings a little, going back does not.
                    let spring = match panel {
                        _ if held || unseen => None,
                        None if r.w <= s.rect.w && r.h <= s.rect.h => motion.retreat(),
                        _ => motion.panel(),
                    };
                    s.update(&cx, &what, *r, dirty, spring)?;
                    if opens || held {
                        s.glass.lift(0.0, motion.feedback())?;
                        // Panels lie above the other islands.
                        if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == *i) {
                            self.bars.Children()?.Remove(&c.visual)?;
                            self.bars.Children()?.InsertAtTop(&c.visual)?;
                        }
                    }
                    if *i == Island::Apps {
                        s.page.turn(&cx, panel.as_ref().is_some_and(|p| p.what == What::Start))?;
                    }
                    self.bar.push((*i, s));
                }
                None => {
                    let saved = self.aside.iter().position(|(s, _, _)| s.what == what).and_then(|n| {
                        let (s, c, missed) = self.aside.swap_remove(n);
                        if s.glass.leaving() {
                            self.leaving.push((s, Some(c)));
                            None
                        } else {
                            Some((s, c, missed))
                        }
                    });
                    let s = if let Some((mut s, c, missed)) = saved {
                        self.bars.Children()?.Remove(&c.visual)?;
                        c.visual.Children()?.Remove(&s.glass.root)?;
                        s.page.clear_highlights();
                        s.update(&cx, &what, *r, missed, None)?;
                        s
                    } else {
                        Surface::new(&cx, &self.style, size, &what, *r, edge)?
                    };
                    let c = Carrier::new(&self.gfx, &s.glass)?;
                    self.bars.Children()?.InsertAtTop(&c.visual)?;
                    if first || !self.side.shows(*i) {
                        c.stow()?;
                        s.glass.show()?;
                    } else {
                        s.glass.pop_in(px(*r, self.scale).center_point(), motion.popover())?;
                    }
                    self.carriers.push((*i, c));
                    self.bar.push((*i, s));
                }
            }
        }
        for (i, s) in old {
            s.glass.pop_out(motion.popover())?;
            let c = self.carriers.iter().position(|c| c.0 == i).map(|k| self.carriers.remove(k).1);
            match c {
                Some(c) if grown.is_some() && s.what == What::Island(i) && s.page.can_wait() => self.aside.push((s, c, dirty)),
                c => self.leaving.push((s, c)),
            }
        }
        if grown.is_none() {
            self.forget_aside();
        }

        if first {
            self.carry(st, motion, None, |i| self.side.shows(i).then_some(true));
        }
        // A new or returning pill may not get another report during a steady note.
        if self.side.shows(Island::Pill) {
            self.levels(&st.levels, WAVE_TIME);
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };

        // What floats: at most one popover, one sheet, one menu, one tooltip.
        let floating = |p: &Option<Panel>, sheet: bool| p.clone().filter(|p| grown.is_none() && in_the_middle(&p.what) == sheet);
        let rect_of = |p: &Panel| {
            let s = views::size(st, &sh, cx.ctx, &p.what);
            match &p.what {
                What::Switcher => layout::switcher(st, cx.ctx, s),
                w if in_the_middle(w) => layout::middle(cx.ctx, s),
                What::Menu(_) => layout::at(st, cx.ctx, p.from.x, p.from.y, s),
                What::Tip(_) => layout::above(st, cx.ctx, p.from, s, 9.0),
                w if st.cfg.bar.floating_panels && panel_owner(w).is_some() => layout::popover(st, cx.ctx, p.from, s),
                _ => layout::above(st, cx.ctx, p.from, s, 10.0),
            }
        };
        let win_tab = st.switch_mode == SwitchMode::WinTab && panel.as_ref().is_some_and(|p| p.what == What::Switcher);
        // Discard a stale draft, including one on a monitor the pointer has since left.
        if st.switch_mode != SwitchMode::AltTab || dirty & (views::topic::APPS | views::topic::ICONS | views::topic::EDIT) != 0 {
            self.staged_switcher = None;
        }
        let mut staged = shown.panel.as_ref().filter(|p| p.what == What::Switcher).and_then(|_| self.staged_switcher.take());
        let entering = win_tab && self.rack.as_ref().is_none_or(|r| r.closing.is_some());
        let turning = win_tab && self.rack.as_ref().is_some_and(|r| r.layout.open != st.desktops.shown);
        if win_tab {
            let cx = Cx { gfx: &self.gfx.big(), ..cx };
            if self.rack.is_none() {
                let rack = match self.ready.take() {
                    Some(r) => r,
                    None => crate::rack::Rack::new(&cx)?,
                };
                // Under the bar, which stays in sight.
                self.bars.Parent()?.Children()?.InsertAtBottom(&rack.root)?;
                self.rack = Some(rack);
            }
            self.rack.as_mut().unwrap().place(&cx, dirty, entering, false)?;
        } else if let Some(rack) = &mut self.rack {
            let (wait, time) = match self.landing {
                // Windows puts its own picture over everything while it makes a desktop. Coming back after that would only flicker.
                Some(DesktopLanding::New) => (0, 0),
                // It changes the wallpaper a little after the desktop. Until then the sheet stands in for it.
                Some(_) if !st.desktops.here() => (170, 95),
                _ => (0, (smooth_motion::lift::CLOSE * 1000.).round() as u64),
            };
            let unfold = match self.landing {
                Some(DesktopLanding::New) => false,
                Some(_) => true,
                None => rack.layout.open == st.desktops.at,
            };
            rack.close(self.scale, unfold, Duration::from_millis(wait), Duration::from_millis(time))?;
        }
        let mut recalled = false;
        let slots = [(&mut self.pop, floating(&panel, false), edge), (&mut self.sheet, floating(&panel, true), (0.5, 0.5)), (&mut self.menu, menu, (0.0, 0.0)), (&mut self.tip, tip, edge)];
        for (slot, want, anchor) in slots {
            match (slot.as_mut(), want) {
                (Some(s), Some(p)) => {
                    let r = rect_of(&p);
                    let jump = p.what == What::Switcher || matches!(p.what, What::Menu(_)) && s.what != p.what;
                    s.update(&cx, &p.what, r, dirty, if jump { None } else { motion.follow().filter(|_| s.what == p.what).or(motion.panel()) })?;
                }
                (None, Some(p)) => {
                    let r = rect_of(&p);
                    // Start called back while it is still on its way out.
                    let back = self.leaving.iter().position(|(s, _)| (p.what == What::Start || win_tab && p.what == What::Switcher) && s.what == p.what);
                    let s = if let Some(n) = back {
                        let mut s = self.leaving.remove(n).0;
                        s.page.clear_highlights();
                        s.update(&cx, &p.what, r, dirty, None)?;
                        s
                    } else {
                        let prepared = if win_tab && p.what == What::Switcher {
                            self.rack.as_mut().and_then(|rack| rack.controls.take())
                        } else if p.what == What::Switcher {
                            staged.take()
                        } else {
                            None
                        };
                        let s = if let Some(mut s) = prepared {
                            s.page.clear_highlights();
                            let update = if win_tab { s.page.reopen_fold(st, motion, dirty) } else { dirty };
                            s.update(&cx, &p.what, r, update, None)?;
                            *s
                        } else {
                            Surface::new(&cx, &self.style, size, &p.what, r, anchor)?
                        };
                        self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                        s
                    };
                    let at = match &p.what {
                        What::Menu(_) => (p.from.x, p.from.y),
                        _ if anchor == (0.5, 0.5) => (r.cx(), r.cy()),
                        _ => (p.from.cx(), if bottom { r.bottom() } else { r.y }),
                    };
                    if win_tab && p.what == What::Switcher && back.is_some() && !turning {
                        s.glass.recall(Duration::from_millis(if motion.reduced { 65 } else { 95 }))?;
                        recalled = true;
                    } else if p.what == What::Switcher && st.switch_mode == SwitchMode::AltTab {
                        // Pictures are separate visuals. Start the sheet at their final size and already legible.
                        s.glass.show()?;
                        smooth_compose::glass::fade(&s.glass.root, Some(0.75), 1.0, alt_tab_fade(motion), Duration::ZERO)?;
                    } else if p.what == What::Switcher && (win_tab || motion.reduced) {
                        s.glass.show()?;
                        if motion.reduced {
                            smooth_compose::glass::fade(&s.glass.root, Some(0.0), 1.0, Duration::from_millis(65), Duration::ZERO)?;
                        }
                    } else if p.what == What::Start {
                        s.glass.unfold((p.from.cx() * self.scale, p.from.cy() * self.scale), SMALL, motion.panel(), motion.content_in())?;
                    } else {
                        s.glass.pop_in((at.0 * self.scale, at.1 * self.scale), motion.popover())?;
                    }
                    *slot = Some(s);
                }
                (Some(_), None) => {
                    let s = slot.take().unwrap();
                    if s.what == What::Switcher && (self.rack.is_some() || motion.reduced) {
                        s.glass.fade_out(if self.landing == Some(DesktopLanding::New) { Duration::ZERO } else { Duration::from_millis(95) })?;
                    } else if s.what == What::Start {
                        s.glass.fold(SMALL, motion.retreat(), motion.popover())?;
                    } else {
                        s.glass.pop_out(motion.popover().mul_f32(0.8))?;
                    }
                    self.leaving.push((s, None));
                }
                (None, None) => {}
            }
        }
        self.corner(st, motion, dirty)?;
        self.haul(st, motion, shown.cargo.as_ref(), dirty)?;
        if self.cargo.is_none() {
            // The picture of the chosen window grows with its tile.
            let up = self.sheet.as_ref().filter(|s| s.what == What::Switcher).and_then(|s| {
                let r = s.page.out.chosen?.0;
                Some((px(r.offset(s.rect.x, s.rect.y), self.scale), crate::ui::growth(r)))
            });
            if (entering || turning) && !recalled {
                let s = self.sheet.as_ref().unwrap();
                if !motion.reduced {
                    crate::rack::glide(&s.glass.root, h!("Opacity"), Some(0.), 1., Duration::from_millis(if turning { 86 } else { 112 }), Duration::from_millis(if turning { 36 } else { 20 }))?;
                    s.page.land(st, self.scale, turning)?;
                } else if turning {
                    smooth_compose::glass::fade(&s.glass.root, Some(0.), 1., Duration::from_millis(65), Duration::ZERO)?;
                }
            }
            if !self.layers(st, motion, win_tab && !motion.reduced, entering && !motion.reduced, turning, up)? {
                // An immediate first show needs the selection before the first commit.
                let first = motion.reduced || st.switch_mode == SwitchMode::AltTab && self.thumbs.showing(&[]);
                if first {
                    self.thumbs.raise(up, None);
                }
                self.pictures(motion, st.switch_mode);
                if !first {
                    self.thumbs.raise(up, motion.pop());
                }
            }
        }
        if dirty & views::topic::BUTTON != 0 {
            self.button_lift = if self.button == Some(Button::Up) && st.cfg.bar.edge == Edge::Bottom && !st.cfg.general.media_keys && st.switch_mode != SwitchMode::WinTab {
                let r = button::target(st, self.ctx, Button::Up);
                let screen_x = self.m.x + (r.cx() * self.scale) as i32;
                flyout_lift(r, |y| smooth_platform::wins::flyout_at(screen_x, self.m.y + (y * self.scale) as i32))
            } else {
                0.0
            };
        }
        self.button_view(st, motion)?;
        self.mask(st);
        Ok(())
    }

    fn forget_aside(&mut self) {
        self.leaving.extend(self.aside.drain(..).map(|(s, c, _)| (s, Some(c))));
    }

    // Share the same available height between the arrow, input region and click test.
    fn button_ctx(&self, b: Button) -> Ctx {
        let lift = if b == Button::Up { self.button_lift } else { 0.0 };
        Ctx { h: self.ctx.h - lift, ..self.ctx }
    }

    fn button_view(&mut self, st: &State, motion: Motion) -> Result<()> {
        // Win+Tab has the screen to itself.
        let alone = st.switch_mode == SwitchMode::WinTab && st.monitor == self.m.id;
        let b = self.button.filter(|_| !alone).unwrap_or_default();
        let out = b != Button::Away;
        if out && self.handle.is_none() {
            let h = Handle::new(&self.gfx, st, self.ctx, self.scale, &self.style)?;
            self.bars.Children()?.InsertAtBottom(&h.glass.root)?;
            self.handle = Some(h);
        }
        let ctx = self.button_ctx(b);
        if let Some(h) = &mut self.handle {
            let was = h.out();
            h.move_to(st, ctx, self.scale, motion, b, self.button_hot)?;
            if self.side == Side::Gone {
                if out && (!was || self.hide_at.is_some()) {
                    self.wake();
                } else if !out && was && self.hide_at.is_none() {
                    self.hide_at = Some(Instant::now() + if motion.reduced || self.game { Duration::ZERO } else { Duration::from_millis(360) });
                }
            }
        }
        Ok(())
    }

    /// Where the pointer calls the button, on the desktop.
    pub fn button_call(&self, st: &State) -> Rect {
        let (w, h) = (smooth_core::button::CALL.0 * self.scale, smooth_core::button::CALL.1 * self.scale);
        let y = if st.cfg.bar.edge == Edge::Bottom { self.m.h as f32 - h } else { 0.0 };
        rect(self.m.x as f32 + (self.m.w as f32 - w) / 2.0, self.m.y as f32 + y, w, h)
    }
    pub fn button_box(&self, st: &State) -> Option<Rect> {
        self.button.filter(|b| matches!(b, Button::Armed | Button::Up)).map(|b| px(button::target(st, self.button_ctx(b), b), self.scale))
    }

    /// Whether notifications are to be seen here.
    pub fn has_cards(&self, st: &State) -> bool {
        self.m.id == st.main && !self.kept_off && !st.cards.is_empty()
    }
    /// The notifications in the corner. They come in over the side of the screen and leave the same way.
    fn corner(&mut self, st: &State, motion: Motion, dirty: u32) -> Result<()> {
        let cards = if self.has_cards(st) { &st.cards[..] } else { &[] };
        if cards.is_empty() && self.cards.is_empty() {
            return Ok(());
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let outside = Away { x: (views::toast::W + layout::CORNER) * self.scale, y: 0.0, scale: 1.0 };
        let places = layout::corner(st.cfg.bar.edge, self.ctx.w, cards.iter().map(|c| views::toast::size(st, &self.gfx.shared, c.n)));
        let mut old = std::mem::take(&mut self.cards);
        let mut fresh = false;
        for (card, r) in cards.iter().zip(places) {
            let what = What::Toast(card.n);
            if let Some(k) = old.iter().position(|o| o.0 == card.n) {
                let (n, mut s, c) = old.remove(k);
                s.update(&cx, &what, r, dirty, motion.follow())?;
                self.cards.push((n, s, c));
            } else {
                let s = Surface::new(&cx, &self.style, size, &what, r, (1.0, 0.0))?;
                let c = Carrier::new(&self.gfx, &s.glass)?;
                self.panels.Children()?.InsertAtTop(&c.visual)?;
                c.stow()?;
                s.glass.show()?;
                c.enter(outside, motion.emerge(0.0), Duration::ZERO, motion.content_out())?;
                self.cards.push((card.n, s, c));
                fresh = true;
            }
        }
        // Shorter than what `step_aside` waits before it hides the window.
        let time = motion.popover().mul_f32(1.4);
        for (_, _, c) in old {
            c.leave(outside, motion.sink(), Duration::ZERO, time)?;
            self.fading_drags.push((c.visual, Instant::now() + time));
        }
        if fresh {
            self.raise();
        }
        Ok(())
    }
    /// The picture of a carried window, if any of it is on this screen.
    fn card(&self, c: &Cargo) -> Option<Rect> {
        let (x, y) = self.point(c.at.0 - self.m.x, c.at.1 - self.m.y);
        let r = rect(x - c.grip.0, y - c.grip.1, c.size.0, c.size.1);
        (r.right() > 0.0 && r.x < self.ctx.w && r.bottom() > 0.0 && r.y < self.ctx.h).then_some(r)
    }
    pub fn concerns(&self, c: &Cargo) -> bool {
        c.to.is_some_and(|l| l.monitor == self.m.id) || self.card(c).is_some()
    }
    /// The pointer moves with a window, or without one again. Screens next to each other each show
    /// their part of the picture.
    pub fn haul(&mut self, st: &State, motion: Motion, cargo: Option<&Cargo>, dirty: u32) -> Result<()> {
        if cargo.is_none() && self.cargo.is_none() && self.target.is_none() {
            return Ok(());
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let card = cargo.and_then(|c| Some((What::Carried(c.win), self.card(c)?)));
        match (self.cargo.as_mut(), &card) {
            (Some(s), Some((what, r))) => s.update(&cx, what, *r, dirty, None)?,
            (None, Some((what, r))) => {
                // At once: it takes the place of what the pointer was on.
                let s = Surface::new(&cx, &self.style, size, what, *r, (0.0, 0.0))?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                s.glass.show()?;
                self.cargo = Some(s);
            }
            (Some(_), None) => {
                let s = self.cargo.take().unwrap();
                s.glass.pop_out(motion.popover())?;
                self.leaving.push((s, None));
                self.thumbs.clear();
            }
            (None, None) => {}
        }
        if self.cargo.is_some() {
            self.pending_thumbs = None;
            let list = self.wanted_pictures();
            self.thumbs.show(&list, self.corners());
        }

        let k = self.scale;
        let to = cargo.and_then(|c| c.to).filter(|l| l.monitor == self.m.id).map(|l| l.seen.offset(-self.m.x as f32, -self.m.y as f32).inset(3.0 * k, 3.0 * k));
        match (to, &self.target) {
            (Some(to), t) => {
                if t.is_none() {
                    let accent = st.pal.accent;
                    let f = [Frame::new(&self.gfx, size, (2.0 * k).round(), accent)?, Frame::new(&self.gfx, size, 0.0, accent.alpha(0.12))?];
                    for f in &f {
                        self.panels.Children()?.InsertAtBottom(&f.visual)?;
                    }
                    self.target = Some(f);
                }
                for f in self.target.iter().flatten() {
                    // It opens out of the picture.
                    if let (None, Some((_, r))) = (f.at(), &card) {
                        f.go(px(*r, k), 15.0 * k, None, motion.popover())?;
                    }
                    f.go(to, 11.0 * k, motion.follow(), motion.popover())?;
                }
            }
            (None, Some(t)) => {
                for f in t {
                    f.hide(motion.popover())?;
                }
            }
            (None, None) => {}
        }
        Ok(())
    }
    /// The open popover and what is between it and the edge, on the desktop.
    pub fn nest(&self, st: &State) -> Option<Rect> {
        let r = self.pop.as_ref()?.rect;
        let r = if st.cfg.bar.edge == Edge::Bottom { rect(r.x, r.y, r.w, self.ctx.h - r.y) } else { rect(r.x, 0.0, r.w, r.bottom()) };
        Some(px(r, self.scale).offset(self.m.x as f32, self.m.y as f32))
    }
    /// Keep the input surface at its final size. Only the desktop and live pictures
    /// outlive dismissal, until the selected window has come forward underneath.
    fn layers(&mut self, st: &State, motion: Motion, active: bool, entering: bool, turning: bool, up: Option<(Rect, f32)>) -> Result<bool> {
        // The last return hid the cover and a worker is waiting for that frame.
        // A new opening can replace the old pictures in one commit, without
        // reversing a finished flight or waiting a second time on the UI thread.
        let reopening = active && self.landing_frame.is_some();
        let landing = self.landing.take();
        let chosen = if let Some(DesktopLanding::Window(h)) = landing { Some(h) } else { None };
        // A turn and a close can arrive together. Only fly home from the page actually drawn.
        let cancelled = landing.is_none() && self.rack.as_ref().is_some_and(|rack| rack.layout.open != st.desktops.at);
        let dismiss = landing == Some(DesktopLanding::New) || cancelled;
        let order = || {
            let s = self.sheet.as_ref().unwrap();
            st.switch_windows()
                .iter()
                .map(|w| {
                    let place = s.page.out.thumbs.iter().enumerate().find(|(_, v)| v.0 == w.hwnd);
                    let (rank, tile) = place.map_or_else(Default::default, |(i, (_, r))| (i, px(r.offset(s.rect.x, s.rect.y), self.scale)));
                    Source { hwnd: w.hwnd, minimized: w.minimized, tile, rank }
                })
                .collect::<Vec<_>>()
        };
        if let Some(stack) = self.stack.as_mut().filter(|_| !reopening) {
            let result = if active && turning {
                stack.turn(&mut self.thumbs, order(), up)
            } else if active {
                let s = self.sheet.as_ref().unwrap();
                let place = |(h, r): &(isize, Rect)| (*h, px(r.offset(s.rect.x, s.rect.y), self.scale));
                let list: Vec<_> = s.page.out.thumbs.iter().map(place).collect();
                stack.update(&mut self.thumbs, &list, up, motion.pop())
            } else if motion.reduced || self.sheet.is_some() || self.pop.is_some() || st.switch_mode == SwitchMode::AltTab || dismiss && !stack.returning() {
                let discard = cancelled && stack.previewing();
                self.finish_layers(discard);
                return Ok(false);
            } else if stack.returning() {
                return Ok(true);
            } else if landing.is_none() || st.desktops.here() && chosen.is_none() {
                stack.cancel(&mut self.thumbs)
            } else {
                stack.close(&mut self.thumbs, chosen)
            };
            if result.is_err() {
                self.end_layers();
                return Ok(false);
            }
        } else if reopening || entering && self.veil.is_none() {
            // A filter may already have arrived with the opening key. Even windows
            // without a matching tile are still part of the initial desktop.
            let order = order();
            if order.is_empty() && st.desktops.list.len() <= 1 {
                if reopening {
                    self.end_layers();
                }
                return Ok(false);
            }
            let screen = Screen { x: self.m.x, y: self.m.y, width: self.m.w, height: self.m.h, scale: self.scale };
            // Prepare the desktop out of sight. Reveal it only once every sheet
            // is ready, so failure leaves the ordinary switcher and desktop intact.
            let all = rect(0., 0., screen.width as f32, screen.height as f32);
            let Some(veil) = self.veil.take().or_else(|| self.prepare_veil(&[], all, 0.0)) else {
                return Ok(false);
            };
            let Ok(stack) = Stack::open(&mut self.thumbs, screen, order, up, crate::ui::SHOT * self.scale) else {
                if reopening {
                    self.veil = Some(veil);
                    self.end_layers();
                } else {
                    drop(veil.0);
                    win::destroy(veil.1);
                    let _ = self.thumbs.restore_tree();
                }
                return Ok(false);
            };
            // The worker only waits for DWM. It owns no windows or visuals.
            self.landing_frame = None;
            self.present_veil(veil);
            self.stack = Some(stack);
        }
        if self.stack.is_some() {
            self.pending_thumbs = None;
        }
        Ok(self.stack.is_some())
    }

    /// Submit the return before handing keyboard focus back to a potentially busy app.
    pub fn return_here(&mut self, at: usize) {
        let Some(rack) = self.rack.as_mut().filter(|r| r.layout.open == at && r.closing.is_none()) else {
            return;
        };
        let _ = rack.close(self.scale, true, Duration::ZERO, Duration::from_secs_f32(smooth_motion::lift::CLOSE));
        if let Some(stack) = self.stack.as_mut().filter(|s| !s.returning()) {
            if stack.cancel(&mut self.thumbs).is_err() {
                self.end_layers();
            }
        }
    }

    pub fn begin_open(&mut self) {
        if let Some(rack) = &mut self.rack {
            let _ = rack.begin_open(self.scale);
        }
    }

    /// Leave only the wallpaper of this desktop, ahead of a new one.
    pub fn step_back(&mut self, time: Duration) {
        if let (Some(rack), Some(s)) = (&mut self.rack, &self.sheet) {
            self.thumbs.clear();
            let _ = smooth_compose::glass::fade(&s.glass.root, None, 0., time, Duration::ZERO);
            let _ = rack.step_back(time);
        }
    }
    pub fn stepped_back(&self) -> bool {
        self.rack.as_ref().is_some_and(|r| r.away)
    }

    fn end_layers(&mut self) {
        self.finish_layers(false);
    }

    fn finish_layers(&mut self, discarded_tiles: bool) {
        let pending = self.landing_frame.take();
        if self.stack.is_some() {
            // The cover goes first, and is gone from the screen before the pictures over it are.
            // The other way round the bare desktop flashes up between them and the real windows.
            if let Some((v, win)) = self.veil.take() {
                if pending.is_none() {
                    win::visible(win, false);
                }
                // An interruption before the worker finishes still needs the original ordering.
                if !discarded_tiles && pending.as_ref().is_none_or(|(job, until)| !job.is_finished() && Instant::now() < *until) {
                    smooth_platform::util::next_frame();
                }
                drop(v);
                self.spare_veil = Some(win);
            }
            self.thumbs.clear();
            let _ = self.thumbs.restore_tree();
            self.stack = None;
        }
    }

    /// Live pictures of windows belong to the compositor, not to our glass, so they are placed by hand.
    fn pictures(&mut self, motion: Motion, mode: SwitchMode) {
        let list = self.wanted_pictures();
        let delay = picture_delay(motion, mode, self.sheet.as_ref().map(|s| &s.what));
        if list.is_empty() {
            self.thumbs.clear();
            self.pending_thumbs = None;
        } else if self.thumbs.showing(&list) {
            self.pending_thumbs = None;
        } else if delay.is_zero() || !self.thumbs.showing(&[]) {
            // Delay only the first appearance. Old pictures would cover the new hit targets.
            self.pending_thumbs = None;
            self.thumbs.show(&list, self.corners());
        } else if self.pending_thumbs.as_ref().is_none_or(|(_, old)| *old != list) {
            // An icon arriving or the selection moving must not postpone the first live picture.
            self.pending_thumbs = Some((Instant::now() + delay, list));
        }
    }
    /// In the switcher a picture stands on its caption, anywhere else it stands alone.
    fn corners(&self) -> (f32, f32) {
        let r = crate::ui::SHOT * self.scale;
        (r, if self.sheet.as_ref().is_some_and(|s| s.what == What::Switcher) { 0.0 } else { r })
    }
    fn wanted_pictures(&self) -> Vec<(isize, Rect)> {
        let k = self.scale;
        [&self.sheet, &self.pop, &self.cargo].into_iter().flatten().flat_map(|s| s.page.out.thumbs.iter().map(move |(h, r)| (*h, px(r.offset(s.rect.x, s.rect.y), k)))).collect()
    }

    /// Win+Tab takes the outside click too, so it can dismiss without activating another window.
    fn mask(&mut self, st: &State) {
        let k = self.scale;
        let mut v: Vec<_> = vec![];
        if st.switch_mode == SwitchMode::WinTab {
            v.push((0, 0, self.m.w, self.m.h, 0));
        }
        if let Some(r) = self.button_box(st) {
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        if self.side != Side::Here && !self.kept_off && st.cfg.bar.hide != Hide::Button {
            // A thread at the edge brings the bar back.
            let strip = (2.0 * k).round().max(2.0) as i32;
            let y = if st.cfg.bar.edge == Edge::Bottom { self.m.h - strip } else { 0 };
            v.push((0, y, self.m.w, y + strip, 0));
        }
        let resting = self.bar.iter().filter(|b| self.side.shows(b.0) && matches!(b.1.what, What::Island(_))).map(|b| b.1.rect);
        for r in resting {
            let r = px(self.to_the_edge(st, r), k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        for s in self.bar.iter().filter(|b| self.side.shows(b.0)).map(|b| &b.1).chain(self.cards.iter().map(|c| &c.1)).chain([&self.pop, &self.sheet, &self.menu].into_iter().flatten()) {
            let r = px(s.rect, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (views::radius(&s.what, s.rect.h) * k) as i32));
        }
        if v != self.region {
            win::region(self.input, &v);
            self.region = v;
        }
    }

    /// The part between the middle of an island and the edge of the screen. It belongs to the island
    /// too: the edge is easy to hit, and the pointer is there when it has called the bar.
    fn to_the_edge(&self, st: &State, r: Rect) -> Rect {
        match st.cfg.bar.edge {
            Edge::Bottom => rect(r.x, r.cy(), r.w, self.ctx.h - r.cy()),
            Edge::Top => rect(r.x, 0.0, r.w, r.cy()),
        }
    }

    /// The places whose list changed under its chrome since anyone asked.
    pub fn swapped(&mut self) -> Vec<Slot> {
        let mut out = vec![];
        for (i, s) in &mut self.bar {
            if std::mem::take(&mut s.swapped) {
                out.push(Slot::Bar(*i));
            }
        }
        for (slot, s) in [(Slot::Pop, &mut self.pop), (Slot::Sheet, &mut self.sheet), (Slot::Menu, &mut self.menu)] {
            if let Some(s) = s {
                if std::mem::take(&mut s.swapped) {
                    out.push(slot);
                }
            }
        }
        for s in [&mut self.tip, &mut self.cargo].into_iter().flatten() {
            s.swapped = false;
        }
        out
    }
    pub fn surface(&self, s: Slot) -> Option<&Surface> {
        match s {
            Slot::Menu => self.menu.as_ref(),
            Slot::Sheet => self.sheet.as_ref(),
            Slot::Pop => self.pop.as_ref(),
            Slot::Bar(i) => self.bar.iter().find(|b| b.0 == i).map(|b| &b.1),
            Slot::Toast(n) => self.cards.iter().find(|c| c.0 == n).map(|c| &c.1),
        }
    }
    /// Do something to a surface that may paint.
    pub fn with<R>(&mut self, st: &State, motion: Motion, s: Slot, f: impl FnOnce(&Cx, &mut Surface) -> R) -> Option<R> {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let surface = match s {
            Slot::Menu => self.menu.as_mut(),
            Slot::Sheet => self.sheet.as_mut(),
            Slot::Pop => self.pop.as_mut(),
            Slot::Bar(i) => self.bar.iter_mut().find(|b| b.0 == i).map(|b| &mut b.1),
            Slot::Toast(n) => self.cards.iter_mut().find(|c| c.0 == n).map(|c| &mut c.1),
        }?;
        let gfx = cx.device(&surface.what);
        Some(f(&Cx { gfx: &gfx, ..cx }, surface))
    }
    /// What is at a point, from the top layer down.
    pub fn hit(&self, st: &State, x: f32, y: f32) -> Option<(Slot, Option<Place>)> {
        if st.switch_mode == SwitchMode::WinTab {
            if let Some(f) = self.sheet.as_ref().filter(|f| f.what == What::Switcher) {
                return Some((Slot::Sheet, f.page.hit(x - f.rect.x, y - f.rect.y)));
            }
        }
        let cards = self.cards.iter().map(|c| Slot::Toast(c.0));
        let floating = [Slot::Menu].into_iter().chain(cards).chain([Slot::Sheet, Slot::Pop]).filter_map(|s| Some((s, self.surface(s)?)));
        // An open panel covers its neighbours.
        let bar = |rest| self.bar.iter().filter(move |b| self.side.shows(b.0) && matches!(b.1.what, What::Island(_)) == rest).map(|(i, f)| (Slot::Bar(*i), f));
        floating.chain(bar(false)).chain(bar(true)).find_map(|(s, f)| {
            // The pill's extended edge target must not take a click meant for the arrow.
            if s == Slot::Bar(Island::Pill) && self.button == Some(Button::Armed) && button::target(st, self.ctx, Button::Armed).contains(x, y) {
                return None;
            }
            let below = || matches!(f.what, What::Island(_)).then(|| self.to_the_edge(st, f.rect)).filter(|e| e.contains(x, y)).map(|_| (x - f.rect.x, f.rect.h / 2.0));
            let (lx, ly) = f.local(x, y).or_else(below)?;
            Some((s, f.page.hit(lx, ly)))
        })
    }
    pub fn spot(&self, s: Slot, p: Place) -> Option<(&Spot, Rect)> {
        let f = self.surface(s)?;
        Some((f.page.spot(p)?, f.page.place(p)?.offset(f.rect.x, f.rect.y)))
    }
    pub fn island(&self, i: Island) -> Option<Rect> {
        self.bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)
    }

    /// The pointer is over the apps, at `x` in units of the interface, or no longer there.
    pub fn magnify(&self, x: Option<f32>, motion: Motion) {
        let _ = match x {
            Some(x) => {
                let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
                self.lens.follow((x - left) * self.scale)
            }
            None => Ok(()),
        }
        .and_then(|_| self.lens.strength(x.is_some() as u8 as f32, motion.popover()));
    }
    pub fn lens_to(&self, x: f32) {
        let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
        let _ = self.lens.follow((x - left) * self.scale);
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        if let Some(s) = self.surface(Slot::Bar(Island::Pill)) {
            s.page.levels(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.side.shows(Island::Pill) && self.surface(Slot::Bar(Island::Pill)).is_some_and(|s| s.page.has_wave())
    }

    /// Send islands over the edge (`false`) or bring them back (`true`), in a wave that starts at
    /// `from`, a place along the bar, or ends there. Returns how long the last one is on its way.
    fn carry(&self, st: &State, motion: Motion, from: Option<f32>, which: impl Fn(Island) -> Option<bool>) -> Duration {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let x = from.unwrap_or(self.ctx.w / 2.0);
        let dy = if st.cfg.bar.edge == Edge::Bottom { 76.0 } else { -76.0 } * self.scale;
        // The pill alone comes out from below itself.
        let far = |r: Rect| {
            if self.alone {
                0.0
            } else {
                (r.x - x).max(x - r.right()).max(0.0)
            }
        };
        let list: Vec<_> = self.bar.iter().filter_map(|(i, s)| Some((*i, s, &self.carriers.iter().find(|c| c.0 == *i)?.1, which(*i)?))).collect();
        let (first, last) = list.iter().map(|l| far(l.1.rect)).fold((f32::MAX, 0.0f32), |a, f| (a.0.min(f), a.1.max(f)));
        let mut longest = Duration::ZERO;
        for (i, s, c, on) in list {
            let f = far(s.rect);
            // Gathered under the pointer, from where they spread out.
            let pull = if self.alone { 0.0 } else { ((x - s.rect.cx()) * 0.24).clamp(-150.0, 150.0) * self.scale };
            let _ = if on {
                let after = motion.wave(f - first);
                if i == Island::Apps {
                    let _ = s.page.emerge(&cx, x - s.rect.x, after);
                }
                // What grows from less swings further, so the place of the pointer stands out.
                let near = (1.0 - f / 600.0).max(0.0);
                c.enter(Away { x: pull, y: dy, scale: 0.66 - 0.36 * near }, motion.emerge(near), after, motion.content_out())
            } else {
                // The furthest go first, the last one is where the pointer was.
                let after = motion.wave((last - f) * 0.4);
                longest = longest.max(after);
                c.leave(Away { x: pull * 0.6, y: dy, scale: 0.72 }, motion.sink(), after, motion.popover())
            };
        }
        longest + motion.popover()
    }

    /// Step aside, or come back. `from`: where along the bar the pointer is, if it is on this screen.
    pub fn step_aside(&mut self, st: &State, motion: Motion, side: Side, from: Option<f32>) {
        let was = std::mem::replace(&mut self.side, side);
        if was == side {
            return;
        }
        if side.shows(Island::Pill) {
            let alone = side == Side::Pill;
            self.unseen |= !was.shows(Island::Pill) && self.alone != alone;
            self.alone = alone;
        }
        let time = self.carry(st, motion, from, |i| Some(side.shows(i)).filter(|on| *on != was.shows(i)));
        if side == Side::Gone {
            // Gone from the screen altogether, so the system can hand it to the video or the game.
            self.hide_at = Some(Instant::now() + time + Duration::from_millis(60));
            if !self.kept_off {
                win::raise(self.input);
            }
        } else if was == Side::Gone {
            self.wake();
        }
        self.mask(st);
    }
    fn wake(&mut self) {
        self.hide_at = None;
        win::visible(self.show, true);
        win::raise(self.show);
        win::raise(self.input);
    }
    /// Leave the edge to what is full screen: neither the pointer nor clicks end up with us there.
    /// Says whether that is a change.
    pub fn keep_off(&mut self, st: &State, on: bool) -> bool {
        let change = std::mem::replace(&mut self.kept_off, on) != on;
        if change {
            self.mask(st);
        }
        change
    }
    /// The pointer touches the edge where the bar is hidden: answer at once.
    pub fn touched(&mut self, st: &State, motion: Motion, x: f32) {
        let time = motion.bloom();
        if time.is_zero() || self.side == Side::Here {
            return;
        }
        if self.side == Side::Gone {
            self.wake();
            self.hide_at = Some(Instant::now() + time);
        }
        let _ = self.touch.at(x * self.scale, if st.cfg.bar.edge == Edge::Bottom { self.m.h as f32 } else { 0.0 }, time);
    }
    /// An island rises to meet the pointer.
    pub fn lift(&self, st: &State, i: Island, up: bool, motion: Motion) {
        let Some(s) = self.surface(Slot::Bar(i)).filter(|s| !matches!(i, Island::Apps | Island::Desktop) && (!up || matches!(s.what, What::Island(_)))) else {
            return;
        };
        let dy = if st.cfg.bar.edge == Edge::Bottom { -3.0 } else { 3.0 } * self.scale;
        let _ = s.glass.lift(if up && !motion.reduced { dy.round() } else { 0.0 }, motion.follow());
    }
    /// Would something of this size show here, with the pointer there on the desktop?
    pub fn touches(&self, (w, h): (f32, f32), at: (i32, i32)) -> bool {
        // As it leans, it takes a little more.
        let (x, y, r) = (at.0 - self.m.x, at.1 - self.m.y, (w.max(h) * self.scale) as i32 + 40);
        x > -r && x < self.m.w + r && y > -r && y < self.m.h + r
    }
    /// Something of the stash hangs on the pointer. Screens next to each other show their part of it.
    pub fn hold(&mut self, motion: Motion, b: &Bitmap, size: (f32, f32), at: (i32, i32), lean: f32) -> Result<()> {
        let k = self.scale;
        if self.held.is_none() {
            if !self.touches(size, at) {
                return Ok(());
            }
            let (w, h) = ((size.0 * k).round(), (size.1 * k).round());
            // By its lower part, so that the place it goes to can be seen.
            let v = Held::new(&self.gfx.big(), b, (w, h), ((w / 2.0).round(), (h * 0.86).round()), k, motion.follow())?;
            self.panels.Children()?.InsertAtTop(&v.root)?;
            self.held = Some(v);
            // Over windows that stay on top as well.
            self.raise();
        }
        let v = self.held.as_ref().unwrap();
        v.at((at.0 - self.m.x) as f32, (at.1 - self.m.y) as f32)?;
        v.lean(lean, motion.swing())
    }
    /// The button is up. What was held goes into the program below, or is gone at once.
    pub fn let_go(&mut self, motion: Motion, gently: bool) {
        let Some(v) = self.held.take() else { return };
        let time = if gently { motion.popover() } else { Duration::ZERO };
        if !time.is_zero() {
            let _ = v.leave(motion.retreat(), time);
        }
        self.fading_drags.push((v.root, Instant::now() + time));
    }
    pub fn end_flight(&mut self) -> bool {
        let Some(v) = self.shot_flight.take() else {
            return false;
        };
        let _ = self.panels.Children().and_then(|c| c.Remove(&v));
        true
    }
    /// The picture of a screenshot flies from the pointer into the pill. Says when it is there; `None`
    /// if it cannot go.
    pub fn fly(&mut self, st: &State, motion: Motion, f: &Flight) -> Option<Duration> {
        if st.pill() != Pill::Shot {
            return None;
        }
        let (b, at) = (&f.picture, f.at);
        let time = motion.flight();
        let k = self.scale;
        let pill = self.surface(Slot::Bar(Island::Pill)).filter(|s| !time.is_zero() && self.side.shows(Island::Pill) && matches!(s.what, What::Island(_)))?.rect;
        let to = px(views::bar::shot_place(st)?.offset(pill.x, pill.y), k);
        // As large as the pointer can hold, and all of it on the screen.
        let w = (f.width * k).min(self.m.w as f32 / 3.0);
        let h = w * to.h / to.w;
        let on = |at: i32, size: f32, all: i32| (at as f32 - size / 2.0).clamp(12.0 * k, (all as f32 - size - 12.0 * k).max(12.0 * k));
        let from = rect(on(at.0 - self.m.x, w, self.m.w), on(at.1 - self.m.y, h, self.m.h), w, h);
        let v = smooth_compose::play::fly(&self.gfx, b, k, from, to, views::bar::SHOT_ROUND * k, f.fresh, time).ok()?;
        self.panels.Children().and_then(|c| c.InsertAtTop(&v)).ok()?;
        self.shot_flight = Some(v);
        Some(time)
    }
    /// Something has landed in an island: it gives way for a moment.
    pub fn land(&self, i: Island, motion: Motion) {
        if let Some(s) = self.surface(Slot::Bar(i)).filter(|_| !motion.reduced && self.side.shows(i)) {
            let _ = s.glass.press(true, None).and_then(|_| s.glass.press(false, motion.bounce()));
        }
    }
    /// For games: not even the thread at the edge stays.
    pub fn vanish(&self, gone: bool) {
        win::visible(self.input, !gone);
    }

    /// Finish what was scheduled. Returns when to look again.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut soon = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        if let Some(until) = self.rack.as_ref().and_then(|r| r.closing) {
            if now >= until {
                let mut rack = self.rack.take().unwrap();
                rack.closing = None;
                rack.drop_previous();
                let _ = rack.root.Parent().and_then(|p| p.Children()).and_then(|kids| kids.Remove(&rack.root));
                self.ready = Some(rack);
            } else {
                soon(Some(until));
            }
        }
        for s in self
            .bar
            .iter_mut()
            .map(|b| &mut b.1)
            .chain(self.cards.iter_mut().map(|c| &mut c.1))
            .chain([&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten())
        {
            soon(s.tick(now));
        }
        for c in self.carriers.iter().map(|c| &c.1).chain(self.cards.iter().map(|c| &c.2)) {
            soon(c.tick(now));
        }
        for (s, _, _) in &mut self.aside {
            soon(s.tick(now));
        }
        let mut i = 0;
        while i < self.leaving.len() {
            let s = &mut self.leaving[i].0;
            let t = s.tick(now);
            // A surface on its way out lives until its glass is hidden.
            if s.glass.leaving() {
                soon(t);
                i += 1;
                continue;
            }
            let (s, c) = self.leaving.remove(i);
            let _ = match c {
                Some(c) => self.bars.Children().and_then(|k| k.Remove(&c.visual)),
                None => self.panels.Children().and_then(|k| k.Remove(&s.glass.root)),
            };
            if s.what == What::Switcher && s.page.out.spots.iter().any(|p| matches!(p.act, Act::NewDesktop)) {
                if let Some(rack) = self.rack.as_mut().or(self.ready.as_mut()) {
                    rack.controls = Some(Box::new(s));
                }
            }
        }
        if let Some(stack) = &mut self.stack {
            let finished = if self.landing_frame.is_some() {
                true
            } else {
                match stack.tick(&mut self.thumbs, now) {
                    Ok(Some(t)) => {
                        soon(Some(t));
                        false
                    }
                    Ok(None) if !stack.returning() => false,
                    Ok(None) => {
                        if let Some((_, win)) = &self.veil {
                            win::visible(*win, false);
                            self.landing_frame = std::thread::Builder::new()
                                .name("landing".into())
                                .stack_size(256 * 1024)
                                .spawn(smooth_platform::util::next_frame)
                                .ok()
                                .map(|job| (job, now + Duration::from_millis(250)));
                        }
                        true
                    }
                    Err(_) => true,
                }
            };
            if finished {
                if let Some(t) = landing_retry(self.landing_frame.as_ref(), now) {
                    soon(Some(t));
                } else {
                    self.end_layers();
                    let list = self.wanted_pictures();
                    self.thumbs.show(&list, self.corners());
                }
            }
        }
        let corners = self.corners();
        if let Some((t, list)) = &self.pending_thumbs {
            if now >= *t {
                self.thumbs.show(list, corners);
                self.pending_thumbs = None;
            } else {
                soon(Some(*t));
            }
        }
        let panels = &self.panels;
        self.fading_drags.retain(|(v, t)| {
            if now >= *t {
                let _ = panels.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        soon(self.fading_drags.iter().map(|f| f.1).min());
        self.tab.take_if(|t| t.until.is_some_and(|t| now >= t));
        soon(self.tab.as_ref().and_then(|t| t.until));
        if self.stack.is_none() && self.hide_at.is_some_and(|t| now >= t) {
            self.hide_at = None;
            win::visible(self.show, false);
        }
        if self.stack.is_none() {
            soon(self.hide_at);
        }
        next
    }
    /// Where the desktop comes out of, in pixels: the slit, or the middle of the edge without one.
    fn slit(&self) -> Rect {
        px(self.island(Island::Desktop).unwrap_or_else(|| rect(self.ctx.w / 2.0, self.ctx.h - views::bar::H, 0.0, views::bar::H)), self.scale)
    }
    fn prepare_veil(&mut self, over: &[isize], open: Rect, radius: f32) -> Option<(Veil, isize)> {
        let win = self.spare_veil.take().or_else(|| win::veil(self.m.x, self.m.y, self.m.w, self.m.h).ok())?;
        let shows: Vec<isize> = std::iter::once(smooth_platform::wins::desktop()).chain(over.iter().copied()).collect();
        let v = Veil::new(win, &shows, (self.m.x, self.m.y), open, radius).inspect_err(|_| win::destroy(win)).ok()?;
        Some((v, win))
    }
    fn present_veil(&mut self, (v, win): (Veil, isize)) {
        self.veil = Some((v, win));
        win::visible(win, true);
        win::raise(win);
        self.raise();
    }
    fn hang(&mut self, over: &[isize], open: Rect, radius: f32) {
        self.end_layers();
        self.uncover();
        if let Some(veil) = self.prepare_veil(over, open, radius) {
            self.present_veil(veil);
        }
    }
    /// The desktop opens out of the slit, or closes into it.
    pub fn unveil(&mut self, open: bool, motion: Motion) {
        let (slit, round) = (self.slit(), views::bar::SLIT_ROUND * self.scale);
        if open && self.veil.is_none() {
            self.hang(&[], slit, round);
        }
        let all = rect(0.0, 0.0, self.m.w as f32, self.m.h as f32);
        let (to, radius) = if open { (all, 0.0) } else { (slit, round) };
        if let Some((v, _)) = &mut self.veil {
            let _ = v.go(to, radius, motion.sink());
        }
    }
    /// Everything stays as it looks now, the desktop with these windows over it, the front one last, whatever happens behind it.
    pub fn cover(&mut self, over: &[isize]) {
        self.hang(over, rect(0.0, 0.0, self.m.w as f32, self.m.h as f32), 0.0);
    }
    pub fn uncover(&mut self) {
        if let Some((v, win)) = self.veil.take() {
            drop(v);
            win::destroy(win);
        }
    }
    pub fn trim(&mut self) {
        self.ready = None;
        self.staged_switcher = None;
        if let Some(win) = self.spare_veil.take() {
            win::destroy(win);
        }
    }
    pub fn raise(&self) {
        if self.side != Side::Gone || self.button.is_some_and(|b| b != Button::Away) {
            win::raise(self.show);
            win::raise(self.input);
        } else if !self.kept_off {
            win::raise(self.input);
        }
    }
}

// A flyout may include a transparent border. Stop at the first free row above
// it, with room for the entire button. Ignore overlays that cover the screen.
fn flyout_lift(r: Rect, blocked: impl Fn(f32) -> bool) -> f32 {
    if !blocked(r.cy()) && !blocked(r.y) && !blocked(r.bottom() - 1.0) {
        return 0.0;
    }
    (1..=10).map(|n| n as f32 * 16.0).find(|dy| r.y > *dy && !blocked(r.bottom() + 4.0 - dy)).unwrap_or_default()
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.end_layers();
        self.thumbs.clear();
        self.uncover();
        self.trim();
        self.strip = None;
        crate::uia::forget(self.input);
        crate::drop::refuse(self.input);
        win::destroy(self.input);
        win::destroy(self.show);
    }
}

fn landing_retry(frame: Option<&(std::thread::JoinHandle<()>, Instant)>, now: Instant) -> Option<Instant> {
    let (worker, limit) = frame?;
    (now < *limit && !worker.is_finished()).then(|| (now + Duration::from_millis(8)).min(*limit))
}

fn alt_tab_fade(motion: Motion) -> Duration {
    motion.content_out() / 2
}

fn picture_delay(motion: Motion, mode: SwitchMode, sheet: Option<&What>) -> Duration {
    match sheet {
        Some(What::Switcher) if mode == SwitchMode::AltTab => Duration::ZERO,
        Some(_) => motion.content_out() / 2,
        None => motion.popover(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landing_wait_is_bounded_and_ends_without_an_idle_timer() {
        let now = Instant::now();
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let limit = now + Duration::from_millis(250);
        let frame = (
            std::thread::spawn(move || {
                let _ = rx.recv();
            }),
            limit,
        );
        assert_eq!(landing_retry(None, now), None);
        assert_eq!(landing_retry(Some(&frame), now), Some(now + Duration::from_millis(8)));
        assert_eq!(landing_retry(Some(&frame), limit), None);
        tx.send(()).unwrap();
        frame.0.join().unwrap();
    }

    #[test]
    #[ignore = "uses the Windows compositor on an interactive desktop"]
    fn reopen_during_landing_replaces_the_flight_without_another_wait() -> Result<()> {
        use windows::Win32::System::WinRT::*;
        let _queue = unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
        };
        win::UNSEEN.set(true);
        win::register()?;
        let gfx = Gfx::new()?;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        let mut st = State::new(Default::default(), look);
        st.main = 1;
        st.monitor = 1;
        for id in [1, 2] {
            st.desktops.list.push(smooth_platform::desktops::Desktop { id, ..Default::default() });
            st.desktops.art.push(0);
        }
        let m = Monitor { id: 1, x: 0, y: 0, w: 1920, h: 1200, scale: 1.25, name: String::new(), primary: true };
        let mut o = Overlay::new(&gfx, &st, &m)?;
        let motion = Motion::default();
        let open = Shown { panel: Some(Panel { what: What::Switcher, monitor: 1, from: rect(900., 1000., 60., 44.) }), ..Default::default() };
        st.switch_mode = SwitchMode::WinTab;
        o.refresh(&st, motion, &open, views::topic::ALL)?;
        let cover = o.veil.as_ref().unwrap().1;
        st.switch_mode = SwitchMode::Idle;
        o.refresh(&st, motion, &Shown::default(), views::topic::VIEW)?;
        assert!(o.stack.as_ref().unwrap().returning());
        // Hold the worker at the exact point after the cover went away.
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let now = Instant::now() + Duration::from_secs(1);
        win::visible(cover, false);
        o.landing_frame = Some((
            std::thread::spawn(move || {
                let _ = rx.recv();
            }),
            now + Duration::from_millis(250),
        ));
        o.tick(now);
        assert!(o.landing_frame.is_some());
        st.switch_mode = SwitchMode::WinTab;
        o.refresh(&st, motion, &open, views::topic::VIEW)?;
        tx.send(()).unwrap();
        assert!(o.landing_frame.is_none());
        assert_eq!(o.veil.as_ref().unwrap().1, cover);
        assert!(!o.stack.as_ref().unwrap().returning());
        assert!(o.spare_veil.is_none());
        Ok(())
    }

    #[test]
    fn native_volume_flyout_leaves_a_clickable_arrow() {
        let r = rect(730.0, 880.0, 140.0, 14.0);
        assert_eq!(flyout_lift(r, |_| false), 0.0);
        for top in [824.0, 870.0, 882.0, 892.0] {
            let dy = flyout_lift(r, |y| y >= top && y < 920.0);
            assert!(r.bottom() - dy < top);
        }
        assert_eq!(flyout_lift(r, |_| true), 0.0);
    }

    #[test]
    #[ignore = "uses the Windows compositor on an interactive desktop"]
    fn volume_does_not_take_the_edge_arrow() -> Result<()> {
        use windows::Win32::System::WinRT::*;
        let _queue = unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
        };
        win::UNSEEN.set(true);
        win::register()?;
        let gfx = Gfx::new()?;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.hide = Hide::Button;
        st.main = 1;
        st.monitor = 1;
        let motion = Motion::default();
        for edge in [Edge::Bottom, Edge::Top] {
            st.cfg.bar.edge = edge;
            for scale in [1.0, 1.25, 1.5] {
                let m = Monitor { id: 1, x: 0, y: 0, w: 1920, h: 1200, scale, name: String::new(), primary: true };
                let mut o = Overlay::new(&gfx, &st, &m)?;
                o.restyle(&st, motion, false, None)?;
                st.volume_until = Some(Instant::now() + Duration::from_secs(5));
                o.step_aside(&st, motion, Side::Pill, None);
                o.button = Some(Button::Armed);
                o.refresh(&st, motion, &Shown::default(), views::topic::ALL)?;
                let x = m.w / 2;
                let y = if edge == Edge::Bottom { m.h - 1 } else { 0 };
                assert!(o.button_box(&st).unwrap().contains(x as f32, y as f32));
                let (cx, cy) = o.point(x, y);
                assert!(o.hit(&st, cx, cy).is_none(), "edge click routed to the volume pill at {edge:?}, scale {scale}");
                let r = o.island(Island::Pill).unwrap();
                assert!(matches!(o.hit(&st, r.cx(), r.cy()), Some((Slot::Bar(Island::Pill), _))));
                o.button = Some(Button::Away);
                assert!(matches!(o.hit(&st, cx, cy), Some((Slot::Bar(Island::Pill), _))));
            }
        }
        Ok(())
    }

    #[test]
    fn alt_tab_finishes_within_the_previous_hold_time() {
        for speed in [smooth_motion::Speed::Normal, smooth_motion::Speed::Snappy, smooth_motion::Speed::Relaxed] {
            let motion = Motion { speed, ..Motion::default() };
            let previous = Duration::from_millis(60) + motion.popover().mul_f32(0.6);
            assert!(Duration::from_millis(90) + alt_tab_fade(motion) <= previous);
        }
        assert_eq!(alt_tab_fade(Motion { reduced: true, ..Motion::default() }), Duration::ZERO);
    }

    #[test]
    fn alt_tab_shows_pictures_with_the_sheet_at_every_speed() {
        let motion = Motion::default();
        for speed in [smooth_motion::Speed::Normal, smooth_motion::Speed::Snappy, smooth_motion::Speed::Relaxed] {
            let motion = Motion { speed, ..motion };
            assert_eq!(picture_delay(motion, SwitchMode::AltTab, Some(&What::Switcher)), Duration::ZERO);
        }
        assert_eq!(picture_delay(motion, SwitchMode::WinTab, Some(&What::Switcher)), motion.content_out() / 2);
        assert_eq!(picture_delay(motion, SwitchMode::AltTab, Some(&What::Start)), motion.content_out() / 2);
        assert_eq!(picture_delay(motion, SwitchMode::Idle, None), motion.popover());
        assert_eq!(picture_delay(Motion { reduced: true, ..motion }, SwitchMode::AltTab, Some(&What::Switcher)), Duration::ZERO);
    }

    #[test]
    fn floating_panels_leave_their_islands_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        let mut st = State::new(Default::default(), look);
        for floating in [false, true, false] {
            st.cfg.bar.floating_panels = floating;
            for what in [What::Start, What::Home, What::Clips, What::Code, What::Shot, What::Update] {
                assert_eq!(grows_from(&st, &what), (!floating).then_some(Island::Pill));
            }
            assert_eq!(grows_from(&st, &What::Quick(Quick::Main)), (!floating).then_some(Island::Status));
            assert_eq!(grows_from(&st, &What::Widget(Island::Github)), None);
        }
    }
    #[test]
    fn the_bar_leaves_only_when_nobody_needs_it() {
        let away = Scene { away: true, ..Default::default() };
        assert_eq!(Side::of(Scene { news: true, middle: true, ..Default::default() }), Side::Here);
        assert_eq!(Side::of(away), Side::Gone);
        assert_eq!(Side::of(Scene { revealed: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { used: true, news: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { news: true, middle: true, ..away }), Side::Pill);
        assert_eq!(Side::of(Scene { middle: true, ..away }), Side::Panel);
        assert!(Side::Pill.shows(Island::Pill) && !Side::Pill.shows(Island::Apps));
    }
}
