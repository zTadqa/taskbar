//! A piece of glass together with what is in it. Painting happens only here; everything that
//! moves is handed to the compositor.
use crate::animation::{Button, Icons};
use crate::state::{Act, Field, Quick, Slide, State, What};
use crate::ui::moves::When;
use crate::ui::{draw_sprite, growth, Ctx, Drawn, Live as Moving, Out, Spot, Sprite, Ui};
use crate::views;
use smooth_compose::glass::{fade, go, scale, zoom, Flow};
use smooth_compose::parts::{glide, hard_edges, slice, soft_edges, Caret, Finish, Frame, Lens, Marquee, Plate, Plates, Wave};
use smooth_compose::play;
use smooth_compose::{Gfx, Glass, GlassStyle, Layer, Shape};
use smooth_core::color::Color;
use smooth_core::config::Edge;
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Spring};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// What painting needs to know.
pub struct Cx<'a> {
    pub gfx: &'a Rc<Gfx>,
    pub st: &'a State,
    pub motion: Motion,
    pub ctx: Ctx,
    pub scale: f32,
    pub lens: &'a Lens,
}
impl Cx<'_> {
    /// The device that paints this: what is on the bar, or comes and goes beside it, is too little for the second one.
    pub fn device(&self, w: &What) -> Rc<Gfx> {
        if matches!(w, What::Island(_) | What::Tip(_) | What::Toast(_)) {
            self.gfx.clone()
        } else {
            self.gfx.big()
        }
    }
}

/// How much an icon grows right under the pointer.
const GROWTH: f32 = 1.16;

pub fn px(r: Rect, k: f32) -> Rect {
    let (x, y) = ((r.x * k).round(), (r.y * k).round());
    rect(x, y, (r.right() * k).round() - x, (r.bottom() * k).round() - y)
}

// The input region is the union of all the panels. Another panel can lie under a clear corner.
fn on_glass(r: Rect, radius: f32, x: f32, y: f32) -> bool {
    if !r.contains(x, y) {
        return false;
    }
    let q = radius.min(r.w * 0.5).min(r.h * 0.5);
    let dx = (q - (x - r.x).min(r.right() - x)).max(0.0);
    let dy = (q - (y - r.y).min(r.bottom() - y)).max(0.0);
    dx * dx + dy * dy <= q * q
}

#[test]
fn clear_corners_pass_through_to_the_lower_panel() {
    let r = rect(40.0, 60.0, 100.0, 40.0);
    assert!(!on_glass(r, 18.0, 42.0, 62.0));
    assert!(!on_glass(r, 18.0, 139.0, 99.0));
    assert!(on_glass(r, 18.0, 46.0, 66.0));
    assert!(on_glass(r, 18.0, 40.0, 80.0));
    assert!(!on_glass(r, 18.0, 140.0, 80.0));
}

/// One of the clickable places of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Chrome(usize),
    Body(usize),
}

/// What is chosen stands out from the page. The one before it shrinks back into its place, where the
/// page underneath has painted it again.
struct Raised {
    layers: [Layer; 2],
    icons: [Icons; 2],
    at: Option<Rect>,
    /// The first one is simply there when a panel opens; the ones after it rise.
    rise: bool,
}
impl Raised {
    fn new(cx: &Cx, host: &ContainerVisual) -> Result<Raised> {
        let layers = [cx.gfx.layer()?, cx.gfx.layer()?];
        for l in &layers {
            l.visual.SetOpacity(0.0)?;
            host.Children()?.InsertAtTop(&l.visual)?;
        }
        Ok(Raised { layers, icons: Default::default(), at: None, rise: false })
    }
    /// `page`: how large what `draw` paints is.
    fn show(&mut self, cx: &Cx, w: &What, to: Option<Rect>, page: (f32, f32), draw: impl FnOnce(&mut Ui)) -> Result<()> {
        let was = std::mem::replace(&mut self.at, to);
        if let Some(r) = was.filter(|_| was != to) {
            self.layers.swap(0, 1);
            self.icons.swap(0, 1);
            let v = &self.layers[1].visual;
            scale(v, None, 1.0 / growth(r), cx.motion.retreat(), Duration::ZERO)?;
            fade(v, None, 0.0, cx.motion.content_in(), Duration::ZERO)?;
        }
        let Some(r) = to else { return Ok(()) };
        let (l, g) = (&self.layers[0], growth(r));
        let mut buttons = vec![];
        l.paint(r.w, r.h, cx.scale * g, |p| {
            p.inner(rect(-r.x, -r.y, page.0, page.1), |p| {
                let mut ui = Ui { aloft: true, ..Ui::new(p, cx.st, cx.ctx) };
                ui.ink = (!cx.motion.reduced).then(Default::default);
                draw(&mut ui);
                buttons = Button::collect(&mut ui, w, r);
            });
        })?;
        self.icons[0].show(cx, &l.visual, buttons, cx.scale * g, None)?;
        if *w == What::Switcher && cx.st.switch_mode == crate::state::SwitchMode::WinTab {
            crate::rack::shadow(&l.visual, cx.scale, 32., 5., views::fold::glow(cx.st))?;
        }
        if was != to {
            let (v, size, at) = (&l.visual, l.visual.Size()?, px(r, cx.scale));
            // Not `SetOffset` alone: its rise when the page opened would keep it at the height of the first choice.
            glide(v, (at.cx() - size.X / 2.0).round(), (at.cy() - size.Y / 2.0).round(), None)?;
            v.SetCenterPoint(Vector3 { X: size.X / 2.0, Y: size.Y / 2.0, Z: 0.0 })?;
            fade(v, None, 1.0, Duration::ZERO, Duration::ZERO)?;
            let on = cx.motion.pop().filter(|_| self.rise);
            scale(v, on.map(|_| 1.0 / g), 1.0, on, Duration::ZERO)?;
            self.rise = true;
        }
        Ok(())
    }
}

/// Send plates given in units of the interface to where they belong. `jump`: all at once.
fn arrange(cx: &Cx, plates: &mut Plates, want: &[Plate], jump: bool) -> Result<()> {
    let want = want.iter().copied().map(|mut p| {
        p.r = p.r.scale(cx.scale);
        p.radius = (p.radius * cx.scale).min(p.r.w / 2.0).min(p.r.h / 2.0);
        p
    });
    // A slider stays under the finger; everything else may take a moment. Nothing leaves its track.
    let on = cx.motion.follow().filter(|_| !jump && !cx.st.sliding).map(|s| Spring::new(s.omega, 1.0));
    plates.set(want.collect(), cx.scale, on, if jump { Duration::ZERO } else { cx.motion.content_in() })
}
/// Pages with controls in pieces that move.
fn moving(w: &What, how: Moving) -> Moving {
    if matches!(w, What::Quick(_) | What::Widget(smooth_core::config::Island::Memory)) {
        how
    } else {
        Moving::None
    }
}

/// How far something may stick out of the scrolled part.
const BRIM: f32 = 8.0;

/// The handle of a scroll bar: where it begins and how long it is.
fn handle(view: f32, total: f32, scroll: f32) -> (f32, f32) {
    let h = (view * view / total.max(1.0)).max(32.0).min(view);
    ((view - h) * scroll / (total - view).max(1.0), h)
}
/// How far the list is scrolled when its handle begins at `y`.
fn scrolled(view: f32, total: f32, y: f32) -> f32 {
    let room = view - handle(view, total, 0.0).1;
    (y / room.max(1.0)).clamp(0.0, 1.0) * (total - view).max(0.0)
}

/// The scrolled part. It is painted in strips, and only the ones near the view exist.
struct Body {
    clip: ContainerVisual,
    clip_y: f32,
    scroller: ContainerVisual,
    strips: BTreeMap<i32, (Layer, Icons)>,
    plates: Plates,
    hover: Frame,
    raised: Option<Raised>,
    /// The filling of each bar, its number, and where that is.
    meters: Vec<(Frame, Layer, Rect, Option<Plate>)>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    thumb: Frame,
    /// Holds the handle. In a long list it stays, to be taken hold of; elsewhere it only shows for a moment where we are.
    rail: ContainerVisual,
    steady: bool,
    warm: bool,
    area: Rect,
    total: f32,
    scroll: f32,
    /// Where the list and its handle are on their way there, in pixels.
    at: Flow,
    mark_at: Flow,
    out: Out,
}

impl Body {
    fn new(cx: &Cx, w: &What, host: &ContainerVisual, area: Rect, total: f32) -> Result<Body> {
        let c = &cx.gfx.compositor;
        let k = cx.scale;
        let a = px(area, k);
        let clip = c.CreateContainerVisual()?;
        let brim = (BRIM * k).round();
        clip.SetOffset(Vector3 { X: a.x - brim, Y: a.y - brim, Z: 0.0 })?;
        clip.SetSize(Vector2 { X: a.w + 2.0 * brim, Y: a.h + 2.0 * brim })?;
        clip.SetClip(&c.CreateInsetClip()?)?;
        let inside = c.CreateContainerVisual()?;
        inside.SetOffset(Vector3 { X: brim, Y: brim, Z: 0.0 })?;
        clip.Children()?.InsertAtTop(&inside)?;
        let scroller = c.CreateContainerVisual()?;
        inside.Children()?.InsertAtTop(&scroller)?;
        let plates = Plates::new(cx.gfx)?;
        plates.resize(a.w, total * k)?;
        if total > area.h {
            hard_edges(cx.gfx, &plates.visual.cast()?, &scroller.cast()?, area.h * k, total * k, 26.0 * k)?;
        }
        scroller.Children()?.InsertAtTop(&plates.visual)?;
        let hover = Frame::new(cx.gfx, (a.w, total * k), 0.0, cx.st.pal.glow)?;
        scroller.Children()?.InsertAtTop(&hover.visual)?;
        let steady = *w == What::Start;
        let thumb = Frame::new(cx.gfx, (a.w + brim, a.h), 0.0, cx.st.pal.faint)?;
        let rail = c.CreateContainerVisual()?;
        rail.SetOpacity(steady as u8 as f32)?;
        rail.Children()?.InsertAtTop(&thumb.visual)?;
        inside.Children()?.InsertAtTop(&rail)?;
        host.Children()?.InsertAtTop(&clip)?;
        let (at, mark_at) = (Flow::new(&scroller)?, Flow::new(&rail)?);
        Ok(Body {
            clip,
            clip_y: a.y - brim,
            scroller,
            strips: BTreeMap::new(),
            plates,
            hover,
            raised: None,
            meters: vec![],
            focus: None,
            caret: None,
            thumb,
            rail,
            steady,
            warm: false,
            area,
            total,
            scroll: 0.0,
            at,
            mark_at,
            out: Out::default(),
        })
    }
    // One strip covers most views. Whole multiples of 120 keep seams on pixels at common scales.
    fn tile(&self) -> f32 {
        ((self.area.h + BRIM) / 120.0).ceil().clamp(2.0, 5.0) * 120.0
    }
    fn paint(&mut self, cx: &Cx, w: &What, again: bool) -> Result<()> {
        let (k, tile) = (cx.scale, self.tile());
        let last = ((self.total / tile).ceil() as i32 - 1).max(0);
        // What it is still gliding past stays painted, unless it leaps.
        let seen = -self.at.value(Instant::now()) / k;
        let seen = if self.leaps(seen, self.scroll) { self.scroll } else { seen };
        let from = (((self.scroll.min(seen) - tile * 0.5) / tile).floor() as i32).clamp(0, last);
        let end = |extra: f32| (((self.scroll.max(seen) + self.area.h + extra) / tile).floor() as i32).clamp(0, last);
        // Ask for the next strip's pictures as before. Its surfaces can wait for the first scroll.
        let ahead = end(tile * 0.5);
        let to = if self.scroll == 0.0 { end(BRIM) } else { ahead };
        let kids = self.scroller.Children()?;
        self.strips.retain(|i, (l, _)| {
            let keep = (from - !again as i32..=to + !again as i32).contains(i);
            if !keep {
                let _ = kids.Remove(&l.visual);
            }
            keep
        });
        for i in from..=to {
            if self.strips.contains_key(&i) && !again {
                continue;
            }
            let y = i as f32 * tile;
            let h = tile.min(self.total - y).max(1.0);
            let fresh = !self.strips.contains_key(&i);
            if fresh {
                self.strips.insert(i, (cx.gfx.layer()?, Icons::default()));
            }
            let scroll = (self.limit() > 0.).then_some((&self.scroller, (y * k).round(), self.area.h * k, self.total * k));
            let (l, icons) = self.strips.get_mut(&i).unwrap();
            let mut buttons = vec![];
            let out = &mut self.out;
            l.paint(self.area.w, h, k, |p| {
                p.inner(rect(0.0, -y, self.area.w, self.total), |p| {
                    let mut ui = Ui::new(p, cx.st, cx.ctx);
                    ui.live = moving(w, Moving::Over);
                    ui.ink = (!cx.motion.reduced).then(Default::default);
                    if i == to && to < ahead {
                        ui.ahead = tile;
                    }
                    views::body(&mut ui, w);
                    let area = rect(0., y, self.area.w, h);
                    buttons = Button::collect(&mut ui, w, area);
                    icons.pictures = ui.pictures;
                    buttons.extend(icons.pictures(cx, area));
                    *out = ui.out;
                })
            })?;
            icons.show(cx, &l.visual, buttons, k, scroll)?;
            if fresh {
                let top = (y * k).round();
                l.visual.SetOffset(Vector3 { X: 0.0, Y: top, Z: 0.0 })?;
                if scroll.is_some() {
                    soft_edges(cx.gfx, l, &self.scroller.cast()?, top, self.area.h * k, self.total * k, 26.0 * k)?;
                }
                kids.InsertAtBottom(&l.visual)?;
            }
        }
        if again {
            if self.out.chosen.is_some() && self.raised.is_none() {
                self.raised = Some(Raised::new(cx, &self.scroller)?);
            }
            if let Some(x) = &mut self.raised {
                x.show(cx, w, self.out.chosen.map(|c| c.0), (self.area.w, self.total), |ui| views::body(ui, w))?;
            }
            self.meters(cx)?;
            arrange(cx, &mut self.plates, &self.out.plates, false)?;
        }
        match (self.out.caret, &self.caret) {
            (Some(r), Some(c)) => c.place(px(r, k))?,
            (Some(r), None) => {
                let c = Caret::new(cx.gfx, cx.st.pal.accent)?;
                kids.InsertAtTop(&c.visual)?;
                c.place(px(r, k))?;
                self.caret = Some(c);
            }
            (None, _) => {
                if let Some(c) = self.caret.take() {
                    kids.Remove(&c.visual)?;
                }
            }
        }
        Ok(())
    }
    /// Start's captions and places stay put while the pictures come in.
    fn pictures(&mut self, cx: &Cx) -> Result<()> {
        let (k, tile, scrolls) = (cx.scale, self.tile(), self.limit() > 0.);
        for (i, (l, icons)) in &mut self.strips {
            let y = *i as f32 * tile;
            let scroll = scrolls.then_some((&self.scroller, (y * k).round(), self.area.h * k, self.total * k));
            let buttons = icons.pictures(cx, rect(0., y, self.area.w, tile.min(self.total - y)));
            icons.show(cx, &l.visual, buttons, k, scroll)?;
        }
        Ok(())
    }
    fn inherit(&mut self, old: &mut Body, motion: Motion) -> Result<()> {
        for (i, (_, icons)) in &mut self.strips {
            if let Some((_, before)) = old.strips.get_mut(i) {
                icons.inherit(before, motion)?;
            }
        }
        Ok(())
    }
    /// The bars fill one after another when they appear; later they only go where they belong.
    fn meters(&mut self, cx: &Cx) -> Result<()> {
        let (k, kids) = (cx.scale, self.scroller.Children()?);
        let first = self.meters.len() != self.out.meters.len();
        if first {
            for (f, l, _, _) in self.meters.drain(..) {
                kids.Remove(&f.visual)?;
                kids.Remove(&l.visual)?;
            }
            for m in &self.out.meters {
                let f = Frame::new(cx.gfx, (self.area.w * k, self.total * k), 0.0, m.color)?;
                let l = cx.gfx.layer()?;
                kids.InsertAtTop(&f.visual)?;
                kids.InsertAtTop(&l.visual)?;
                self.meters.push((f, l, Rect::default(), None));
            }
        }
        for (i, (m, (f, l, was, face))) in self.out.meters.iter().zip(&mut self.meters).enumerate() {
            let plate = Plate::new(m.bar, m.bar.h / 2.0, Finish::Colour(m.color), &cx.st.pal);
            if *face != Some(plate) {
                f.meter(plate, k)?;
                *face = Some(plate);
            }
            match m.fill() {
                Some(r) => f.go(px(r, k), r.h / 2.0 * k, cx.motion.follow(), Duration::ZERO)?,
                None => f.hide(Duration::ZERO)?,
            }
            l.paint(m.at.w, m.at.h, k, |p| m.say(p, p.area()))?;
            let at = px(m.at, k);
            if std::mem::replace(was, at) != at {
                glide(&l.visual, at.x, at.y, None)?;
            }
            if first {
                let wait = cx.motion.content_in().mul_f32(0.4 * (i + 1) as f32);
                f.pour(cx.motion.panel(), wait)?;
                fade(&l.visual, Some(0.0), 1.0, cx.motion.content_in(), wait)?;
                go(&l.visual, h!("Offset.Y"), cx.motion.panel().map(|_| at.y + (8.0 * k).round()), at.y, cx.motion.panel(), wait)?;
            }
        }
        Ok(())
    }
    /// Scroll no further than it takes to see all of `r`.
    fn show(&mut self, cx: &Cx, w: &What, r: Rect) -> Result<()> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        // Clear of the edges, where everything fades. At the top the heading above it comes along.
        const EDGE: f32 = 24.0;
        if r.y < 60.0 {
            self.go(cx, w, 0.0, spring, false)
        } else if r.y - EDGE < self.scroll {
            self.go(cx, w, r.y - EDGE, spring, false)
        } else if r.bottom() + EDGE > self.scroll + self.area.h {
            self.go(cx, w, r.bottom() + EDGE - self.area.h, spring, false)
        } else {
            Ok(())
        }
    }
    fn limit(&self) -> f32 {
        (self.total - self.area.h).max(0.0)
    }
    /// Too far to see anything of the way.
    fn leaps(&self, from: f32, to: f32) -> bool {
        (from - to).abs() > self.tile() * 1.5
    }
    fn place(&mut self, k: f32, spring: Option<Spring>) -> Result<()> {
        self.at.go(-(self.scroll * k).round(), spring, Instant::now())
    }
    /// Put the mark on the right edge where the scrolling has got to.
    fn mark(&mut self, k: f32, spring: Option<Spring>) -> Result<()> {
        if self.limit() == 0.0 {
            return Ok(());
        }
        let (y, h) = handle(self.area.h, self.total, self.scroll);
        // Beside the list if it stays, so that it covers nothing.
        let (x, w) = match (self.steady, self.warm) {
            (true, true) => (self.area.w + 1.0, 6.0),
            (true, false) => (self.area.w + 2.0, 4.0),
            _ => (self.area.w - 4.0, 3.0),
        };
        self.thumb.go(px(rect(x, 0.0, w, h), k), w / 2.0 * k, spring, Duration::ZERO)?;
        self.mark_at.go(y * k, spring, Instant::now())
    }
    /// `held`: somebody has the handle, so that is where the pointer is at once.
    fn go(&mut self, cx: &Cx, w: &What, to: f32, spring: Option<Spring>, held: bool) -> Result<()> {
        let to = to.clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        self.scroll = to;
        self.paint(cx, w, false)?;
        self.place(cx.scale, spring)?;
        // Show for a moment where we are.
        self.mark(cx.scale, spring.filter(|_| !held))?;
        if self.steady {
            return Ok(());
        }
        let a = cx.gfx.compositor.CreateScalarKeyFrameAnimation()?;
        for (t, v) in [(0.1, 1.0), (0.6, 1.0), (1.0, 0.0)] {
            a.InsertKeyFrame(t, v)?;
        }
        a.SetDuration(smooth_compose::glass::span(Duration::from_millis(900)))?;
        self.rail.StartAnimation(h!("Opacity"), &a)
    }
    /// Begin where the page before this one had got to.
    fn resume(&mut self, cx: &Cx, w: &What, at: f32) -> Result<()> {
        self.scroll = at.clamp(0.0, self.limit());
        self.paint(cx, w, false)?;
        self.place(cx.scale, None)?;
        self.mark(cx.scale, None)
    }
}

/// A sprite on screen. A picture has two parts: the outer one glides to its place and grows under
/// the pointer, the picture inside gives way and hops.
struct Live {
    sprite: Sprite,
    pic: Option<(ContainerVisual, Layer)>,
    target: Option<(f32, f32)>,
    dot: Option<Frame>,
}

/// What can happen to a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Poke {
    Down,
    Up,
    /// So many units high.
    Hop(f32),
    Dip,
}
/// How far a hop goes when something opens, and when it only comes to the front.
pub const LEAP: f32 = 15.0;
pub const STEP: f32 = 6.0;

/// One content of the glass. Another panel is a new page fading in; another list under the
/// same chrome keeps this page and cross-fades only the list.
pub struct Page {
    root: ContainerVisual,
    above: ContainerVisual,
    chrome: Layer,
    icons: Icons,
    plates: Plates,
    /// The rows while they come in, standing in for `chrome`, and until when.
    dealt: Option<(Vec<SpriteVisual>, Instant, f32)>,
    /// One final placement even if the compositor never finishes the entrance.
    arriving: Option<Instant>,
    size: Rect,
    body: Option<Body>,
    hover: Option<Frame>,
    tiles: Vec<SpriteVisual>,
    fold_key: Option<u64>,
    glint: Option<(Frame, CompositionRadialGradientBrush, Rect)>,
    raised: Option<Raised>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    wave: Option<(Rect, Color, Wave)>,
    marquee: Option<(Rect, String, Marquee)>,
    sprites: HashMap<String, Live>,
    /// On their way out: from where to take them, and when.
    gone: Vec<(ContainerVisual, Visual, Instant)>,
    turned: bool,
    pressed: Option<String>,
    /// Follows the pointer, so it is not told where to be.
    pub held: Option<String>,
    pub out: Out,
}

// The sheet itself is on a separate layer. Its hit targets still extend
// across the full page. Only the header, tiles and empty state need pixels.
fn fold_ink_height(height: f32, tiles: &[Rect]) -> f32 {
    let bottom = if tiles.is_empty() {
        height / 2. + 56. // centred message and optional next-result button
    } else {
        tiles.iter().map(|t| t.bottom()).fold(0., f32::max) + 2.
    };
    height.min(bottom.max(96.))
}

// Store the first row directly below the header. Integer physical pixels
// keep the antialiased edges in the same place at fractional scales.
fn fold_gap(tiles: &[Rect], scale: f32) -> f32 {
    let top = tiles.iter().map(|t| t.y).reduce(f32::min).unwrap_or(0.);
    ((top * scale).floor() - (96. * scale).ceil() - 2.).max(0.)
}

#[test]
fn fold_tiles_skip_only_the_empty_rows() {
    assert_eq!(fold_gap(&[], 1.25), 0.);
    assert_eq!(fold_gap(&[rect(0., 210.75, 390., 250.), rect(0., 180.5, 400., 320.)], 1.25), 103.);
    for scale in [1., 1.25, 1.5, 1.75, 2.] {
        for count in [1, 2, 3, 4, 5, 8, 24] {
            let page = rect(0., 0., 1032. / scale, 1008. / scale);
            let grid = smooth_core::fold::grid(page, &vec![1.6; count], true, false);
            let gap = fold_gap(&grid.tiles, scale);
            assert_eq!(gap.fract(), 0.);
            if count <= 2 {
                assert!(gap > 0.);
            }
            let height = fold_ink_height(page.h, &grid.tiles) - gap / scale;
            for t in grid.tiles {
                assert!(gap == 0. || (t.y * scale).floor() - gap >= (96. * scale).ceil() + 2.);
                assert!((t.bottom() * scale).ceil() - gap <= (height * scale).ceil());
            }
        }
    }
}

#[test]
fn fold_ink_keeps_the_header_last_tile_and_empty_state() {
    assert_eq!(fold_ink_height(800., &[]), 456.);
    assert_eq!(fold_ink_height(72., &[]), 72.);
    for scale in [1., 1.25, 1.5, 1.75, 2.] {
        for count in [1, 2, 3, 4, 5, 6, 24] {
            let page = rect(0., 0., 1032. / scale, 1008. / scale);
            for search in [false, true] {
                let grid = smooth_core::fold::grid(page, &vec![1.6; count], true, search);
                let ink = fold_ink_height(page.h, &grid.tiles);
                assert!(ink >= 96. && ink < page.h);
                assert!(grid.tiles.iter().all(|t| (t.bottom() * scale).ceil() <= (ink * scale).ceil()));
            }
        }
    }
}

impl Page {
    fn new(cx: &Cx, glass: &Glass) -> Result<Page> {
        let c = &cx.gfx.compositor;
        let (root, above) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        glass.pin(&root)?;
        glass.pin(&above)?;
        let chrome = cx.gfx.layer()?;
        let plates = Plates::new(cx.gfx)?;
        root.Children()?.InsertAtTop(&plates.visual)?;
        root.Children()?.InsertAtTop(&chrome.visual)?;
        glass.content.Children()?.InsertAtTop(&root)?;
        glass.above.Children()?.InsertAtTop(&above)?;
        Ok(Page {
            root,
            above,
            chrome,
            icons: Icons::default(),
            plates,
            dealt: None,
            arriving: None,
            size: Rect::default(),
            body: None,
            hover: None,
            tiles: vec![],
            fold_key: None,
            glint: None,
            raised: None,
            focus: None,
            caret: None,
            wave: None,
            marquee: None,
            sprites: HashMap::new(),
            gone: vec![],
            turned: false,
            pressed: None,
            held: None,
            out: Out::default(),
        })
    }

    fn drop_part(&self, v: &impl Interface) {
        if let Ok(v) = v.cast::<Visual>() {
            let _ = self.root.Children().and_then(|c| c.Remove(&v));
        }
    }

    pub fn can_wait(&self) -> bool {
        self.held.is_none() && self.pressed.is_none() && !self.turned
    }
    pub fn clear_highlights(&mut self) {
        if let Some((f, _, _)) = self.glint.take() {
            self.drop_part(&f.visual);
        }
        for f in [self.hover.take(), self.focus.take()].into_iter().flatten() {
            self.drop_part(&f.visual);
        }
    }

    /// With the output tile unchanged, the fill and the icon are already on their own layers.
    fn sliders(&mut self, cx: &Cx) -> Result<bool> {
        let out = &mut self.out;
        let screen = views::quick::brightness(cx.st, cx.ctx);
        if out.sliders.len() != 1 + screen.is_some() as usize || views::quick::output(cx.st) != (out.output.0, out.output.1.as_ref()) {
            return Ok(false);
        }
        for &(i, plate) in &out.sliders {
            let s = &mut out.spots[i];
            let Act::Slide(slide) = &s.act else { return Ok(false) };
            let value = match slide {
                Slide::Volume if cx.st.sound.muted => 0.0,
                Slide::Volume => cx.st.sound.volume,
                Slide::Brightness(m) => match screen {
                    Some(b) if b.monitor == *m => b.level,
                    _ => return Ok(false),
                },
                _ => return Ok(false),
            };
            s.value = value.clamp(0., 1.);
            out.plates[plate].r = slide.fill(s.r, s.value);
            self.icons.slider(cx, i, s.value)?;
        }
        arrange(cx, &mut self.plates, &out.plates, false)?;
        Ok(true)
    }

    /// The list that was there fades out under the new one, then goes.
    fn retire(&mut self, cx: &Cx, old: Body) -> Result<()> {
        let out = cx.motion.content_out();
        fade(&old.clip, None, 0.0, out, Duration::ZERO)?;
        self.gone.push((self.root.clone(), old.clip.cast()?, Instant::now() + out));
        Ok(())
    }

    /// `at`: the glass' target in units of the interface. `swap`: another list under the same
    /// chrome, so the list cross-fades and starts at its top, however alike the two lists are.
    /// Cache only an unfiltered local desktop. A title or icon can change
    /// while the chooser is hidden even when all window handles stay the same.
    fn fold_key(st: &State, motion: Motion) -> Option<u64> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let d = &st.desktops;
        if st.switch_mode != crate::state::SwitchMode::WinTab || !d.here() || d.renaming.is_some() || st.field == Some(Field::DeskName) || !st.draft(Field::Filter).is_empty() || st.switch.is_empty() {
            return None;
        }
        let mut key = DefaultHasher::new();
        (d.at, &d.art, st.field == Some(Field::Filter), st.pal.dark, motion.reduced).hash(&mut key);
        for desktop in &d.list {
            (desktop.id, &desktop.name).hash(&mut key);
        }
        st.switch.hash(&mut key);
        for w in &st.wins {
            let name = st.switch_icon(w);
            (w.hwnd, w.pid, &w.title, w.size, w.minimized, name, st.icon(name).as_ref().map(Rc::as_ptr)).hash(&mut key);
        }
        Some(key.finish())
    }

    pub fn reopen_fold(&self, st: &State, motion: Motion, dirty: u32) -> u32 {
        if dirty & views::topic::ICONS == 0 && self.can_wait() && !self.chrome.stale() && self.fold_key.is_some() && self.fold_key == Self::fold_key(st, motion) {
            views::topic::VIEW
        } else {
            views::topic::ALL
        }
    }

    fn paint(&mut self, cx: &Cx, w: &What, at: Rect, swap: bool) -> Result<()> {
        self.fold_key = if *w == What::Switcher { Self::fold_key(cx.st, cx.motion) } else { None };
        let k = cx.scale;
        let at = views::page(w, at);
        let p = px(at, k);
        let (quick, fresh) = (matches!(w, What::Quick(_)), self.size == Rect::default());
        let resized = (p.w, p.h) != (self.size.w, self.size.h);
        let new_choice = *w == What::Switcher
            && self.dealt.is_some()
            && self.out.spots.iter().any(|s| s.role == crate::ui::Role::Radio(true) && matches!(s.act, Act::Window(h) if Some(&h) != cx.st.switch.get(cx.st.selected)));
        if resized || swap || new_choice {
            self.settle()?;
        }
        if resized {
            self.size = p;
            self.plates.resize(p.w, p.h)?;
            let size = Vector2 { X: p.w, Y: p.h };
            self.root.SetSize(size)?;
            self.above.SetSize(size)?;
            // These are as large as the page.
            self.clear_highlights();
        }
        let mut out = Out::default();
        let mut buttons = vec![];
        let fold = *w == What::Switcher && cx.st.switch_mode == crate::state::SwitchMode::WinTab;
        let grid = fold.then(|| views::switcher::grid(cx.st, cx.ctx));
        let gap = grid.as_ref().map_or(0., |g| {
            if g.tiles.is_empty() && cx.st.draft(Field::Filter).is_empty() {
                // Only the centred empty message sits below the title.
                fold_gap(&[rect(0., at.h * 0.5 - 56., at.w, 112.)], k)
            } else {
                fold_gap(&g.tiles, k)
            }
        });
        let height = grid.as_ref().map_or(at.h, |g| fold_ink_height(at.h, &g.tiles) - gap / k);
        let draw = |p: &mut smooth_compose::Painter| {
            let mut ui = Ui::new(p, cx.st, cx.ctx);
            ui.live = moving(w, Moving::Under);
            ui.ink = (!cx.motion.reduced && !fold).then(Default::default);
            if *w == What::Switcher {
                views::switcher::paint(&mut ui, true, grid, gap / k);
            } else {
                views::draw(&mut ui, w);
            }
            buttons = Button::collect(&mut ui, w, rect(0., 0., at.w, at.h));
            out = ui.out;
        };
        self.chrome.paint(at.w, height, k, |p| {
            if height < at.h {
                p.inner(rect(0., 0., at.w, at.h), draw);
            } else {
                draw(p);
            }
        })?;
        self.icons.show(cx, &self.chrome.visual, buttons, k, None)?;
        // An icon that appeared during the entrance also belongs to its row.
        if let Some((rows, _, _)) = &self.dealt {
            let mut top = 0.;
            for (v, bottom) in rows.iter().zip(out.cuts.iter().copied().chain([at.h])) {
                let bottom = (bottom * k).round();
                self.icons.row(v, top, bottom, k)?;
                top = bottom;
            }
        }
        self.out = out;
        if *w == What::Switcher {
            self.tile_slices(cx, gap)?;
        }
        arrange(cx, &mut self.plates, &self.out.plates, resized)?;
        if self.out.chosen.is_some() && self.raised.is_none() {
            self.raised = Some(Raised::new(cx, &self.root)?);
        }
        if let Some(x) = &mut self.raised {
            if *w == What::Switcher && cx.st.switch_mode == crate::state::SwitchMode::WinTab && x.at.is_none() {
                // The incoming page already animates the caption and picture as a pair.
                x.rise = false;
            }
            x.show(cx, w, self.out.chosen.map(|c| c.0), (at.w, at.h), |ui| views::draw(ui, w))?;
        }
        self.parts(cx)?;
        self.sprites(cx)?;
        let list = self.body.as_ref().map(|b| b.area).or(self.out.body.map(|b| b.0));
        match self.out.body {
            Some((area, total)) => {
                if swap || self.body.as_ref().is_none_or(|b| b.area != area || b.total != total) {
                    let was = self.body.take();
                    let mut b = Body::new(cx, w, &self.root, area, total)?;
                    if swap {
                        b.scroll = 0.0;
                        fade(&b.clip, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    } else if let Some(old) = &was {
                        self.drop_part(&old.clip);
                        b.scroll = old.scroll.clamp(0.0, b.limit());
                        b.place(k, None)?;
                    } else if quick && !fresh {
                        fade(&b.clip, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    }
                    // It must be in its place before it is seen for the first time.
                    b.mark(k, None)?;
                    b.paint(cx, w, true)?;
                    if let Some(mut old) = was {
                        b.inherit(&mut old, cx.motion)?;
                        if swap {
                            self.retire(cx, old)?;
                        }
                    }
                    self.body = Some(b);
                } else {
                    self.body.as_mut().unwrap().paint(cx, w, true)?;
                }
            }
            None => {
                if let Some(b) = self.body.take() {
                    if swap || quick {
                        self.retire(cx, b)?;
                    } else {
                        self.drop_part(&b.clip);
                    }
                }
            }
        }
        if swap {
            // Places have new numbers: no frame may stay on the place it had.
            self.hover(cx, None)?;
            self.focus(cx, w, None)?;
            if quick {
                self.deal(cx, list)?;
            }
        }
        Ok(())
    }

    /// Keep the filter on the original visual and show each tile from the same surface.
    /// Round outwards so the antialiased edge survives fractional screen scales.
    fn tile_slices(&mut self, cx: &Cx, gap: f32) -> Result<()> {
        let kids = self.chrome.visual.Children()?;
        for tile in self.tiles.drain(..) {
            kids.Remove(&tile)?;
        }
        if gap > 0. && cx.st.switch.is_empty() {
            let size = self.chrome.visual.Size()?;
            let y = (96. * cx.scale).ceil();
            let message = slice(cx.gfx, &self.chrome, rect(0., y, size.X, size.Y - y))?;
            message.SetOffset(Vector3 { X: 0., Y: y + gap, Z: 0. })?;
            self.chrome.visual.SetSize(Vector2 { X: size.X, Y: y })?;
            kids.InsertAtBottom(&message)?;
            self.tiles.push(message);
            return Ok(());
        }
        let Some((chosen, _)) = self.out.chosen else { return Ok(()) };
        let fold = cx.st.switch_mode == crate::state::SwitchMode::WinTab;
        if fold {
            let h = self.size.h;
            let band = (82. * cx.scale).min(h * 82. / 360.).floor();
            self.chrome.visual.SetSize(Vector2 { X: self.size.w, Y: (band * 92. / 82.).floor() })?;
        }
        for spot in &self.out.spots {
            if !matches!(spot.act, Act::Window(_)) {
                continue;
            }
            let selected = spot.role == crate::ui::Role::Radio(true);
            let r = if selected { chosen } else { spot.r }.scale(cx.scale);
            let (x, y) = (r.x.floor(), r.y.floor());
            if !fold && self.tiles.is_empty() {
                self.chrome.visual.SetSize(Vector2 { X: self.chrome.visual.Size()?.X, Y: y })?;
            }
            let tile = slice(cx.gfx, &self.chrome, rect(x, y - gap, r.right().ceil() - x, r.bottom().ceil() - y))?;
            if gap > 0. {
                tile.SetOffset(Vector3 { X: x, Y: y, Z: 0. })?;
            }
            if fold {
                crate::rack::shadow(&tile, cx.scale, 17., 7., smooth_core::color::rgb(0x020618).alpha(0.46))?;
            }
            tile.SetIsVisible(!selected)?;
            kids.InsertAtBottom(&tile)?;
            self.tiles.push(tile);
        }
        Ok(())
    }

    fn choose(&mut self, cx: &Cx, at: Rect) -> Result<bool> {
        use crate::ui::Role;
        let Some((old, _)) = self.out.chosen else { return Ok(false) };
        if cx.st.switch_mode == crate::state::SwitchMode::WinTab {
            let f = views::fold::layout(cx.st, cx.ctx, false);
            for s in &mut self.out.spots {
                let r = match s.act {
                    Act::Browse(i) => f.leaves.iter().find(|l| l.index == i).map(|l| l.bounds(f.stage)),
                    Act::NewDesktop => Some(f.add),
                    _ => continue,
                };
                let Some(r) = r else { return Ok(false) };
                s.r = r.offset(-f.sheet.x, -f.sheet.y);
            }
        }
        let spots = &self.out.spots;
        let n = cx.st.selected;
        if self.chrome.stale() || n >= self.tiles.len() || self.tiles.len() != cx.st.switch.len() || !spots.iter().zip(&cx.st.switch).all(|(s, h)| matches!(s.act, Act::Window(w) if w == *h)) {
            return Ok(false);
        }
        let Some(was) = spots.iter().position(|s| s.role == Role::Radio(true)) else { return Ok(false) };
        if was == n {
            return Ok(true);
        }
        let next = spots[n].r;
        self.settle()?;
        self.tiles[was].SetIsVisible(true)?;
        self.tiles[n].SetIsVisible(false)?;
        let out = &mut self.out;
        self.raised.as_mut().unwrap().show(cx, &What::Switcher, Some(next), (at.w, at.h), |ui| {
            views::switcher::draw(ui);
            out.chosen = ui.out.chosen;
            out.spots[was].r = old;
            out.spots[was].role = Role::Radio(false);
            out.spots[n] = ui.out.spots[0].clone();
            let mut close = ui.out.spots[1].clone();
            close.r = views::switcher::close_hit(next, close.r);
            close.glow = Some(close.r.h / 2.);
            *out.spots.last_mut().unwrap() = close;
        })?;
        Ok(true)
    }

    /// The captions and live pictures come up together, in the same order.
    pub fn land(&self, st: &State, k: f32, turn: bool) -> Result<()> {
        for (i, (&hwnd, tile)) in st.switch.iter().zip(&self.tiles).enumerate() {
            let v = if i == st.selected { self.raised.as_ref().map_or(tile, |r| &r.layers[0].visual) } else { tile };
            let minimized = st.switch_windows().iter().any(|w| w.hwnd == hwnd && w.minimized);
            if turn || minimized {
                let (delay, distance) = if turn { (smooth_motion::lift::stagger(i), smooth_motion::lift::RISE_PX) } else { (0.06, 14.) };
                let time = Duration::from_secs_f32(if turn { smooth_motion::lift::RISE } else { smooth_motion::lift::OPEN - delay });
                let wait = Duration::from_secs_f32(delay);
                let y = v.Offset()?.Y;
                crate::rack::glide(v, h!("Opacity"), Some(0.), 1., time, wait)?;
                crate::rack::glide(v, h!("Offset.Y"), Some(y + distance * k), y, time, wait)?;
            } else {
                fade(v, Some(0.), 1., Duration::from_millis(120), Duration::from_millis(80))?;
            }
        }
        Ok(())
    }

    /// The rows of the page come in one after another, beginning at the bar. `only`: just those in
    /// there. Each is a slice of the painted page; the page itself is back when all have arrived.
    fn deal(&mut self, cx: &Cx, only: Option<Rect>) -> Result<()> {
        self.settle()?;
        let Some(on) = cx.motion.panel().filter(|_| !self.out.cuts.is_empty()) else { return Ok(()) };
        let (k, time) = (cx.scale, cx.motion.content_in());
        let bottom = cx.st.cfg.bar.edge == Edge::Bottom;
        // Rows that come in between others must not run into them: that is how far apart rows are.
        let rise = (if only.is_some() { 8.0 } else { 14.0 } * if bottom { k } else { -k }).round();
        let mut ends = self.out.cuts.clone();
        ends.push(self.size.h / k);
        let part = only.unwrap_or(rect(0.0, 0.0, self.size.w / k, self.size.h / k));
        // Everything in a row sets out together.
        let wait = |y: f32| {
            let i = ends.iter().position(|e| y < *e).unwrap_or(ends.len() - 1);
            let mid = (ends[i] + if i > 0 { ends[i - 1] } else { 0.0 }) / 2.0;
            let far = if bottom { part.bottom() - mid } else { mid - part.y };
            (mid > part.y && mid < part.bottom()).then(|| cx.motion.wave(far * 1.3))
        };
        let kids = self.root.Children()?;
        let (mut rows, mut top) = (vec![], 0.0);
        for end in &ends {
            let r = px(rect(0.0, top, self.size.w / k, end - top), k);
            let v = slice(cx.gfx, &self.chrome, r)?;
            self.icons.row(&v, r.y, r.bottom(), k)?;
            kids.InsertAbove(&v, &self.plates.visual)?;
            if let Some(t) = wait((top + end) / 2.0) {
                fade(&v, Some(0.0), 1.0, time, t)?;
                go(&v, h!("Offset.Y"), Some(r.y + rise), r.y, Some(on), t)?;
            }
            rows.push(v);
            top = *end;
        }
        self.plates.enter(rise, Some(on), time, |r| wait(r.cy() / k))?;
        if let Some(b) = &self.body {
            if let Some(t) = wait(b.area.cy()) {
                let y = b.clip_y;
                fade(&b.clip, Some(0.0), 1.0, time, t)?;
                go(&b.clip, h!("Offset.Y"), Some(y + rise), y, Some(on), t)?;
            }
        }
        self.chrome.visual.SetOpacity(0.0)?;
        self.dealt = Some((rows, Instant::now() + cx.motion.wave(f32::MAX) + Duration::from_secs_f32(on.settle(0.005)), k));
        Ok(())
    }
    fn settle(&mut self) -> Result<()> {
        if let Some((rows, _, k)) = self.dealt.take() {
            self.icons.row(&self.chrome.visual, 0., f32::INFINITY, k)?;
            self.chrome.visual.SetOpacity(1.0)?;
            rows.iter().for_each(|v| self.drop_part(v));
            if let Some(b) = &self.body {
                go(&b.clip, h!("Offset.Y"), None, b.clip_y, None, Duration::ZERO)?;
                fade(&b.clip, None, 1.0, Duration::ZERO, Duration::ZERO)?;
            }
            self.plates.settle()?;
        }
        Ok(())
    }

    fn arrive(&mut self) -> Result<()> {
        if self.arriving.take().is_some() {
            for v in [&self.root, &self.above] {
                Glass::slide(v, None, 0.0, None)?;
                scale(v, None, 1.0, None, Duration::ZERO)?;
                fade(v, None, 1.0, Duration::ZERO, Duration::ZERO)?;
            }
        }
        Ok(())
    }

    fn parts(&mut self, cx: &Cx) -> Result<()> {
        let (k, pal, kids) = (cx.scale, &cx.st.pal, self.root.Children()?);
        match self.out.wave {
            Some((r, c)) => {
                let r = px(r, k);
                match &mut self.wave {
                    Some((at, col, w)) if *at == r => {
                        if *col != c {
                            *col = c;
                            w.color(cx.gfx, c)?;
                        }
                    }
                    _ => {
                        if let Some(w) = self.wave.take() {
                            self.drop_part(&w.2.visual);
                        }
                        let w = Wave::new(cx.gfx, r, c)?;
                        kids.InsertAtTop(&w.visual)?;
                        self.wave = Some((r, c, w));
                    }
                }
            }
            None => {
                if let Some(w) = self.wave.take() {
                    self.drop_part(&w.2.visual);
                }
            }
        }
        match self.out.marquee.clone() {
            Some((r, t, s)) => {
                let r = px(r, k);
                if self.marquee.as_ref().is_none_or(|m| m.0 != r || m.1 != t) {
                    if let Some(m) = self.marquee.take() {
                        self.drop_part(&m.2.visual);
                    }
                    let m = Marquee::new(cx.gfx, r, k, &t, s)?;
                    kids.InsertAtTop(&m.visual)?;
                    self.marquee = Some((r, t, m));
                }
            }
            None => {
                if let Some(m) = self.marquee.take() {
                    self.drop_part(&m.2.visual);
                }
            }
        }
        match self.out.caret {
            Some(r) => {
                if self.caret.is_none() {
                    let c = Caret::new(cx.gfx, pal.accent)?;
                    kids.InsertAtTop(&c.visual)?;
                    self.caret = Some(c);
                }
                self.caret.as_ref().unwrap().place(px(r, k))?;
            }
            None => {
                if let Some(c) = self.caret.take() {
                    self.drop_part(&c.visual);
                }
            }
        }
        Ok(())
    }

    /// Match the sprites on screen with the ones the view declared: move, change, add, remove.
    fn sprites(&mut self, cx: &Cx) -> Result<()> {
        if self.sprites.is_empty() && self.out.sprites.is_empty() {
            return Ok(());
        }
        let k = cx.scale;
        let kids = self.above.Children()?;
        let list = std::mem::take(&mut self.out.sprites);
        let first = self.sprites.is_empty();
        let mut old = std::mem::take(&mut self.sprites);
        self.sprites.reserve(list.len());
        for s in list {
            let r = px(s.r, k);
            let was = old.remove(&s.key);
            let fresh = was.is_none();
            let mut live = was.unwrap_or_else(|| Live { sprite: s.clone(), pic: None, target: None, dot: None });
            let q = r.h / 2.0;
            match &s.draw {
                Drawn::Dot(col) => {
                    if live.dot.is_none() {
                        let f = Frame::new(cx.gfx, (self.size.w * 4.0, self.size.h * 2.0), 0.0, *col)?;
                        kids.InsertAtBottom(&f.visual)?;
                        live.dot = Some(f);
                    }
                    let d = live.dot.as_ref().unwrap();
                    if live.sprite.draw != s.draw {
                        d.color(cx.gfx, *col)?;
                    }
                    d.go(r, q, cx.motion.follow(), cx.motion.content_in())?;
                }
                _ => {
                    let resized = fresh || live.sprite.r.w != s.r.w || live.sprite.r.h != s.r.h;
                    if live.pic.is_none() {
                        let (holder, l) = (cx.gfx.compositor.CreateContainerVisual()?, cx.gfx.layer()?);
                        holder.Children()?.InsertAtTop(&l.visual)?;
                        kids.InsertAtTop(&holder)?;
                        live.pic = Some((holder, l));
                    }
                    let (holder, l) = live.pic.as_ref().unwrap();
                    if self.turned && live.sprite.draw.start() && std::mem::discriminant(&live.sprite.draw) != std::mem::discriminant(&s.draw) {
                        // The folder and the mark use different properties while Start is open.
                        go(&l.visual, h!("RotationAngleInDegrees"), None, 0.0, None, Duration::ZERO)?;
                        fade(&l.visual, None, 1.0, Duration::ZERO, Duration::ZERO)?;
                        scale(&l.visual, None, 1.0, None, Duration::ZERO)?;
                        self.turned = false;
                    }
                    if resized || live.sprite.draw != s.draw || l.stale() {
                        // Twice the pixels where the picture may grow.
                        let more = if s.magnify { 2.0 } else { 1.0 };
                        l.paint(s.r.w, s.r.h, k * more, |p| {
                            let a = p.area();
                            draw_sprite(p, &cx.st.pal, &s.draw, a)
                        })?;
                        l.stretch()?;
                        l.visual.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        holder.SetSize(Vector2 { X: r.w, Y: r.h })?;
                    }
                    if resized {
                        // It stands on the edge of the screen; the mark turns around its middle.
                        let ground = if s.draw.start() { r.h / 2.0 } else { self.ground(cx, r.h) };
                        l.visual.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: ground, Z: 0.0 })?;
                    }
                    if resized && s.magnify {
                        // It fills the highlight behind it and never leaves it.
                        holder.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: r.h / 2.0, Z: 0.0 })?;
                        if fresh && cx.st.cfg.bar.magnify && !cx.motion.reduced {
                            cx.lens.attach(&holder.cast()?, 92.0 * k, GROWTH)?;
                        }
                    }
                    if self.held.as_deref() != Some(&s.key) && live.target != Some((r.x, r.y)) {
                        glide(holder, r.x, r.y, cx.motion.follow().filter(|_| !fresh))?;
                        live.target = Some((r.x, r.y));
                    }
                    if fresh && !first {
                        // The glass opens first: an app that comes at the end of the row would stand beside it.
                        let after = if s.magnify { cx.motion.content_in() } else { Duration::ZERO };
                        fade(holder, Some(0.0), 1.0, cx.motion.content_in(), after)?;
                        if !matches!(s.draw, Drawn::Mist(..)) {
                            scale(&l.visual, Some(0.35), 1.0, cx.motion.bounce(), after)?;
                        }
                    }
                }
            }
            live.sprite = s;
            self.sprites.insert(live.sprite.key.clone(), live);
        }
        let out = cx.motion.popover();
        for (_, l) in old {
            // Mist clears where it stands.
            let mist = matches!(l.sprite.draw, Drawn::Mist(..));
            let mut host = &self.above;
            let v: Visual = match (&l.pic, &l.dot) {
                (Some((holder, l)), _) => {
                    if !mist {
                        zoom(&l.visual, None, 0.4, out)?;
                        // The row closes over it, so from here on the glass cuts it off.
                        kids.Remove(holder)?;
                        self.root.Children()?.InsertAtTop(holder)?;
                        host = &self.root;
                    }
                    holder.cast()?
                }
                (_, Some(d)) => d.visual.cast()?,
                _ => continue,
            };
            fade(&v, None, 0.0, out, Duration::ZERO)?;
            self.gone.push((host.clone(), v, Instant::now() + out));
        }
        Ok(())
    }
    /// Put a held sprite under the pointer.
    pub fn carry(&mut self, key: &str, x: f32, k: f32) -> Result<()> {
        let Some(l) = self.sprites.get_mut(key) else { return Ok(()) };
        let Some((holder, _)) = &l.pic else { return Ok(()) };
        // Even a drop in the original slot must glide back from the pointer.
        l.target = None;
        let r = l.sprite.r;
        glide(holder, ((x - r.w / 2.0) * k).round(), (r.y * k).round(), None)?;
        Ok(())
    }

    /// The side of a picture that is towards the edge of the screen.
    fn ground(&self, cx: &Cx, h: f32) -> f32 {
        if cx.st.cfg.bar.edge == Edge::Bottom {
            h
        } else {
            0.0
        }
    }
    /// Let a picture feel what happened to it.
    pub fn poke(&self, cx: &Cx, key: &str, p: Poke) -> Result<()> {
        let Some((_, l)) = self.sprites.get(key).and_then(|l| l.pic.as_ref()) else { return Ok(()) };
        let up = if cx.st.cfg.bar.edge == Edge::Bottom { cx.scale } else { -cx.scale };
        let v: Visual = l.visual.cast()?;
        match p {
            Poke::Up => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            _ if cx.motion.reduced => Ok(()),
            Poke::Down => scale(&v, None, 0.8, cx.motion.feedback(), Duration::ZERO),
            Poke::Hop(_) if cx.motion.hop().is_zero() => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            // A smaller hop takes less time.
            Poke::Hop(high) => play::hop(&v, high * up, cx.motion.hop().mul_f32((high / LEAP).sqrt().min(1.0))),
            Poke::Dip => play::dip(&v, 7.0 * up, cx.motion.bounce()),
        }
    }
    /// The pictures come out one after another, starting at the pointer. `x` is where that is on the page.
    pub fn emerge(&self, cx: &Cx, x: f32, after: Duration) -> Result<()> {
        let down = if cx.st.cfg.bar.edge == Edge::Bottom { 30.0 } else { -30.0 } * cx.scale;
        for l in self.sprites.values().filter(|l| l.sprite.magnify) {
            let Some((_, p)) = &l.pic else { continue };
            let far = (l.sprite.r.cx() - x).abs();
            let after = after + cx.motion.wave(far * 2.2);
            let on = cx.motion.emerge((1.0 - far / 400.0).max(0.0));
            go(&p.visual, h!("Offset.Y"), on.map(|_| down), 0.0, on, after)?;
            scale(&p.visual, on.map(|_| 0.3), 1.0, on, after)?;
        }
        Ok(())
    }
    /// The mark lies on its side while Start is open. A folder has opened: it swells and pales, and springs back.
    pub fn turn(&mut self, cx: &Cx, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.turned, on) == on {
            return Ok(());
        }
        match self.sprites.values().find(|l| l.sprite.draw.start()).and_then(|l| Some((&l.sprite.draw, l.pic.as_ref()?))) {
            Some((Drawn::Folder(_), (_, l))) => {
                fade(&l.visual, None, if on { 0.45 } else { 1.0 }, cx.motion.popover(), Duration::ZERO)?;
                scale(&l.visual, None, if on { 1.1 } else { 1.0 }, if on { cx.motion.panel() } else { cx.motion.bounce() }, Duration::ZERO)
            }
            Some((_, (_, l))) => go(&l.visual, h!("RotationAngleInDegrees"), None, if on { 90.0 } else { 0.0 }, cx.motion.panel(), Duration::ZERO),
            None => Ok(()),
        }
    }

    /// A place gives way under the finger and lights up from there; `None` when it is let go.
    pub fn press(&mut self, cx: &Cx, p: Place, at: Option<(f32, f32)>) -> Result<()> {
        // The place may belong to a different app by the time the button comes up.
        if let Some(key) = self.pressed.take() {
            self.poke(cx, &key, Poke::Up)?;
        }
        if at.is_some() {
            self.pressed = self.spot(p).and_then(|s| s.pic.clone());
            if let Some(key) = &self.pressed {
                self.poke(cx, key, Poke::Down)?;
            }
        }
        let k = cx.scale;
        let frame = match p {
            Place::Chrome(_) => self.hover.as_ref(),
            Place::Body(_) => self.body.as_ref().map(|b| &b.hover),
        };
        if let Some(f) = frame {
            let (by, on) = if at.is_some() { (2.0 * k, cx.motion.feedback()) } else { (0.0, cx.motion.bounce()) };
            f.squeeze(by, on)?;
        }
        let time = cx.motion.bloom();
        let Some(((x, y), (r, q))) = at.zip(self.spot(p).and_then(|s| Some((s.glow_rect(), s.glow?)))).filter(|_| !time.is_zero()) else { return Ok(()) };
        let c = cx.st.pal.glow;
        let light = c.alpha((c.a * 3.2).min(0.5));
        // Above what is painted, below what moves.
        let (host, above, x, y): (_, Visual, _, _) = match (p, &self.body) {
            (Place::Body(_), Some(b)) => (b.scroller.clone(), b.hover.visual.cast()?, x - b.area.x, y - b.area.y + b.scroll),
            _ => (self.root.clone(), self.chrome.visual.cast()?, x, y),
        };
        let v = play::bloom(cx.gfx, px(r, k), q * k, (x * k, y * k), light, time)?;
        host.Children()?.InsertAbove(&v, &above)?;
        self.gone.push((host, v.cast()?, Instant::now() + time));
        Ok(())
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        if let Some(w) = &self.wave {
            let _ = w.2.set(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.wave.is_some()
    }

    /// What is at a point of the page. Later spots lie on top of earlier ones.
    pub fn hit(&self, x: f32, y: f32) -> Option<Place> {
        if let Some(b) = self.body.as_ref().filter(|b| b.area.inset(-BRIM, -BRIM).contains(x, y)) {
            let (bx, by) = (x - b.area.x, y - b.area.y + b.scroll);
            let inside = b.area.contains(x, y);
            let hit = b.out.spots.iter().rposition(|s| s.r.contains(bx, by) && (inside || b.out.chosen.is_some_and(|(r, _)| s.r.center_point() == r.center_point())));
            if inside || hit.is_some() {
                return hit.map(Place::Body);
            }
        }
        let mut wallpaper = None;
        for (i, s) in self.out.spots.iter().enumerate().rev() {
            if s.r.contains(x, y) {
                if !matches!(s.act, Act::GoDesktop) {
                    return Some(Place::Chrome(i));
                }
                wallpaper = Some(Place::Chrome(i));
            }
        }
        wallpaper
    }
    pub fn spot(&self, p: Place) -> Option<&Spot> {
        match p {
            Place::Chrome(i) => self.out.spots.get(i),
            Place::Body(i) => self.body.as_ref()?.out.spots.get(i),
        }
    }
    /// Where a spot is on the page, scrolling included.
    pub fn place(&self, p: Place) -> Option<Rect> {
        let r = self.spot(p)?.r;
        Some(match (p, &self.body) {
            (Place::Body(_), Some(b)) => r.offset(b.area.x, b.area.y - b.scroll),
            _ => r,
        })
    }
    /// Whether something in the scrolled part can be seen.
    pub fn in_view(&self, r: Rect) -> bool {
        self.body.as_ref().is_none_or(|b| r.bottom() > b.area.y + 2.0 && r.y < b.area.bottom() - 2.0)
    }
    /// All places in reading order: what is above the scrolled part, the part itself, the rest.
    pub fn order(&self) -> Vec<Place> {
        let chrome = (0..self.out.spots.len()).map(Place::Chrome);
        let Some(b) = &self.body else { return chrome.collect() };
        let (top, bottom): (Vec<_>, Vec<_>) = chrome.partition(|p| matches!(p, Place::Chrome(i) if self.out.spots[*i].r.y < b.area.y));
        top.into_iter().chain((0..b.out.spots.len()).map(Place::Body)).chain(bottom).collect()
    }
    /// The place of a field's text on the page and the size of its letters.
    pub fn edit(&self, f: Field) -> Option<(Rect, f32)> {
        let find = |o: &Out| o.edits.iter().find(|e| e.0 == f).map(|e| (e.1, e.2));
        find(&self.out).or_else(|| {
            let b = self.body.as_ref()?;
            find(&b.out).map(|(r, s)| (r.offset(b.area.x, b.area.y - b.scroll), s))
        })
    }
    /// The caret on the page, for input methods.
    pub fn caret(&self) -> Option<Rect> {
        self.out.caret.or_else(|| {
            let b = self.body.as_ref()?;
            b.out.caret.map(|r| r.offset(b.area.x, b.area.y - b.scroll))
        })
    }

    pub fn play(&mut self, cx: &Cx, place: Place, when: When) -> Result<()> {
        let (raised, i) = match place {
            Place::Chrome(i) => {
                self.icons.play(cx.motion, i, when)?;
                (&mut self.raised, i)
            }
            Place::Body(i) => {
                let Some(b) = &mut self.body else { return Ok(()) };
                for (_, icons) in b.strips.values_mut() {
                    icons.play(cx.motion, i, when)?;
                }
                (&mut b.raised, i)
            }
        };
        if let Some(r) = raised.as_mut().filter(|r| r.at.is_some()) {
            r.icons[0].play(cx.motion, i, when)?;
        }
        Ok(())
    }

    pub fn glint(&mut self, cx: &Cx, at: Option<(f32, f32)>) -> Result<()> {
        let over = at.and_then(|(x, y)| {
            let spot = self.out.spots.iter().find(|s| matches!(s.act, Act::Window(_) | Act::Field(Field::Filter)) && s.r.contains(x, y))?;
            // A pill has round ends; a picture of a window has its own corners.
            let q = if matches!(spot.act, Act::Window(_)) { crate::ui::SHOT + 2.0 } else { spot.r.h / 2.0 };
            Some((spot.r, q, x, y))
        });
        let Some((r, q, x, y)) = over else {
            if let Some((f, _, _)) = &self.glint {
                f.hide(cx.motion.content_out())?;
            }
            return Ok(());
        };
        let k = cx.scale;
        if self.glint.is_none() {
            let f = Frame::new(cx.gfx, (self.size.w, self.size.h), 1.4 * k, Color::WHITE)?;
            let light = f.highlight(cx.gfx)?;
            self.root.Children()?.InsertAtTop(&f.visual)?;
            self.glint = Some((f, light, Rect::default()));
        }
        let (f, light, last) = self.glint.as_mut().unwrap();
        let r = px(r, k);
        if r != *last || f.at().is_none() {
            // Even at the centre of a large tile the light should still touch the rim.
            let reach = (r.w.min(r.h) * 0.86).max(95.0 * k);
            light.SetEllipseRadius(Vector2 { X: reach, Y: reach })?;
            f.visual.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0.0 })?;
            f.go(rect(0., 0., r.w, r.h), q * k, None, cx.motion.content_out())?;
            *last = r;
        }
        light.SetEllipseCenter(Vector2 { X: x * k - r.x, Y: y * k - r.y })
    }

    pub fn hover(&mut self, cx: &Cx, p: Option<Place>) -> Result<()> {
        let k = cx.scale;
        let spot = p.and_then(|p| self.spot(p));
        let app = spot.is_some_and(|s| s.drag.is_some());
        let glow = p.and_then(|p| spot.and_then(|s| Some((p, s.glow_rect(), s.glow?))));
        let (time, spring) = (cx.motion.content_in().mul_f32(0.6), cx.motion.feedback());
        // Within a list the highlight slides, across the page it does not.
        let near = |f: &Frame, r: Rect| {
            spring.filter(|_| {
                f.at().is_some_and(|a| (app || (a.w - r.w).abs() < 1.0) && (a.cx() - r.cx()).abs().min((a.cy() - r.cy()).abs()) < 1.0 && (a.cx() - r.cx()).hypot(a.cy() - r.cy()) < r.w.max(r.h) * 1.6)
            })
        };
        let mut done = [false; 2];
        match glow {
            Some((Place::Chrome(_), r, q)) => {
                if self.hover.is_none() {
                    let f = Frame::new(cx.gfx, (self.size.w, self.size.h), 0.0, cx.st.pal.glow)?;
                    self.root.Children()?.InsertAbove(&f.visual, &self.chrome.visual)?;
                    self.hover = Some(f);
                }
                let f = self.hover.as_ref().unwrap();
                let r = px(r, k);
                f.go(r, q * k, near(f, r), time)?;
                done[0] = true;
            }
            Some((Place::Body(_), r, q)) => {
                if let Some(b) = &self.body {
                    let r = px(r, k);
                    b.hover.go(r, q * k, near(&b.hover, r), time)?;
                    done[1] = true;
                }
            }
            None => {}
        }
        if let Some(f) = self.hover.as_ref().filter(|_| !done[0]) {
            f.hide(time)?;
        }
        if let Some(b) = self.body.as_ref().filter(|_| !done[1]) {
            b.hover.hide(time)?;
        }
        Ok(())
    }

    /// The frame that shows where the keyboard is.
    pub fn focus(&mut self, cx: &Cx, w: &What, p: Option<Place>) -> Result<()> {
        if let Some(f) = &self.focus {
            f.hide(Duration::ZERO)?;
        }
        if let Some(f) = self.body.as_ref().and_then(|b| b.focus.as_ref()) {
            f.hide(Duration::ZERO)?;
        }
        if *w == What::Switcher {
            return Ok(());
        }
        let Some((p, r, q)) = p.and_then(|p| self.spot(p).map(|s| (p, s.glow_rect(), s.glow.unwrap_or(10.0)))) else { return Ok(()) };
        let k = cx.scale;
        let (line, col) = if matches!(w, What::Windows(_) | What::Carried(_)) { (0.0, cx.st.pal.accent.alpha(0.22)) } else { ((2.0 * k).round(), cx.st.pal.accent) };
        let make = |w: f32, h: f32| Frame::new(cx.gfx, (w, h), line, col);
        match p {
            Place::Chrome(_) => {
                if self.focus.is_none() {
                    let f = make(self.size.w, self.size.h)?;
                    self.root.Children()?.InsertAtTop(&f.visual)?;
                    self.focus = Some(f);
                }
                self.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)
            }
            Place::Body(_) => {
                let Some(b) = &mut self.body else { return Ok(()) };
                if b.focus.is_none() {
                    let f = make(b.area.w * k, b.total * k)?;
                    b.scroller.Children()?.InsertAtTop(&f.visual)?;
                    b.focus = Some(f);
                }
                b.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)?;
                b.show(cx, w, r)
            }
        }
    }

    /// Bring what is selected in the scrolled part into view.
    pub fn reveal(&mut self, cx: &Cx, w: &What) -> Result<()> {
        match self.body.as_mut().and_then(|b| Some((b.out.chosen?.0, b))) {
            Some((r, b)) => b.show(cx, w, r),
            None => Ok(()),
        }
    }
    /// Returns whether there was anything to scroll. The pointer may be anywhere on the page.
    pub fn scroll(&mut self, cx: &Cx, w: &What, by: f32) -> Result<bool> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        match self.body.as_mut().filter(|b| b.limit() > 0.0) {
            Some(b) => b.go(cx, w, b.scroll + by, spring, false).map(|_| true),
            None => Ok(false),
        }
    }

    /// Where a scroll bar that stays is taken hold of, measured from the top of its handle. All the way to the edge of the
    /// glass counts. Beside the handle it is taken by its middle, and comes to the pointer.
    pub fn grip(&self, x: f32, y: f32) -> Option<f32> {
        let b = self.body.as_ref().filter(|b| b.steady && b.limit() > 0.0 && x >= b.area.right() && y >= b.area.y && y < b.area.bottom())?;
        let (top, h) = handle(b.area.h, b.total, b.scroll);
        let at = y - b.area.y - top;
        Some(if (0.0..h).contains(&at) { at } else { h / 2.0 })
    }
    /// The handle follows the pointer that holds it.
    pub fn drag(&mut self, cx: &Cx, w: &What, y: f32, grip: f32) -> Result<()> {
        let Some(b) = &mut self.body else { return Ok(()) };
        let to = scrolled(b.area.h, b.total, y - b.area.y - grip);
        // A pixel of the handle is many of the list: a short glide takes the steps out of it.
        let seen = -b.at.value(Instant::now()) / cx.scale;
        let spring = cx.motion.feedback().map(|s| Spring::new(s.omega * 1.5, 1.0)).filter(|_| !b.leaps(seen, to));
        b.go(cx, w, to, spring, true)
    }
    /// The scroll bar answers to the pointer.
    pub fn warm(&mut self, cx: &Cx, on: bool) -> Result<()> {
        let Some(b) = self.body.as_mut().filter(|b| b.steady && b.warm != on) else { return Ok(()) };
        b.warm = on;
        b.thumb.color(cx.gfx, if on { cx.st.pal.dim } else { cx.st.pal.faint })?;
        b.mark(cx.scale, cx.motion.feedback())
    }

    fn inherit(&mut self, old: &mut Page, motion: Motion) -> Result<()> {
        self.icons.inherit(&mut old.icons, motion)?;
        if let (Some(b), Some(o)) = (&mut self.body, &mut old.body) {
            b.inherit(o, motion)?;
        }
        Ok(())
    }
    fn leave(&self, time: Duration) -> Result<()> {
        fade(&self.root, None, 0.0, time, Duration::ZERO)?;
        fade(&self.above, None, 0.0, time, Duration::ZERO)
    }
    fn remove(&self, glass: &Glass) {
        let _ = glass.content.Children().and_then(|c| c.Remove(&self.root));
        let _ = glass.above.Children().and_then(|c| c.Remove(&self.above));
    }
    fn tick(&mut self, now: Instant) -> Option<Instant> {
        // Touching the compositor without need would wake this thread again, forever.
        self.gone.retain(|(host, v, t)| {
            if now >= *t {
                let _ = host.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        if self.dealt.as_ref().is_some_and(|d| now >= d.1) {
            let _ = self.settle();
        }
        if self.arriving.is_some_and(|t| now >= t) {
            let _ = self.arrive();
        }
        self.gone.iter().map(|g| g.2).chain(self.dealt.as_ref().map(|d| d.1)).chain(self.arriving).min()
    }
}

pub struct Surface {
    pub what: What,
    key: views::Key,
    /// The list under the chrome changed since anyone asked: places have new numbers.
    pub swapped: bool,
    pub glass: Glass,
    pub page: Page,
    old: Vec<(Page, Instant)>,
    restyled: bool,
    /// Where it is or is heading, in units of the interface.
    pub rect: Rect,
}

impl Surface {
    /// `anchor`: the point that stays while the glass grows.
    pub fn new(cx: &Cx, style: &GlassStyle, overlay: (f32, f32), what: &What, r: Rect, anchor: (f32, f32)) -> Result<Surface> {
        let gfx = cx.device(what);
        let cx = &Cx { gfx: &gfx, ..*cx };
        let mut s = Self::blank(cx, style, overlay, what, r, anchor)?;
        s.page.paint(cx, what, r, false)?;
        s.page.deal(cx, None)?;
        Ok(s)
    }

    /// Allocate the visual tree without drawing any window titles or pictures.
    pub fn blank(cx: &Cx, style: &GlassStyle, overlay: (f32, f32), what: &What, r: Rect, anchor: (f32, f32)) -> Result<Surface> {
        let gfx = cx.device(what);
        let cx = &Cx { gfx: &gfx, ..*cx };
        let glass = Glass::new(cx.gfx, overlay)?;
        if matches!(what, What::Menu(_)) {
            glass.over()?;
        }
        glass.style(style, &views::glass_palette(cx.st, what), matches!(what, What::Island(_)))?;
        if *what == What::Switcher && cx.st.switch_mode == crate::state::SwitchMode::WinTab {
            glass.clear_panel(true)?;
        }
        glass.set_anchor(anchor.0, anchor.1)?;
        let s = Surface { what: what.clone(), key: views::key(cx.st, what), swapped: false, page: Page::new(cx, &glass)?, glass, old: vec![], restyled: false, rect: r };
        s.glass.move_to(s.shape(cx, r), None)?;
        Ok(s)
    }
    fn shape(&self, cx: &Cx, r: Rect) -> Shape {
        Shape { rect: px(r, cx.scale), radius: views::radius(&self.what, r.h) * cx.scale }
    }
    /// Show `what` at `r`. Paints only when `dirty` touches what is shown.
    pub fn update(&mut self, cx: &Cx, what: &What, r: Rect, dirty: u32, spring: Option<Spring>) -> Result<()> {
        let gfx = cx.device(what);
        let cx = &Cx { gfx: &gfx, ..*cx };
        if cx.motion.reduced {
            self.page.arrive()?;
            self.page.settle()?;
        }
        let key = views::key(cx.st, what);
        let mut change = views::change(&self.key, &key);
        let other = self.what != *what;
        if *what == What::Switcher || self.what == What::Switcher {
            self.glass.clear_panel(*what == What::Switcher && cx.st.switch_mode == crate::state::SwitchMode::WinTab)?;
        }
        if change == views::Change::InPlace && other && !views::flows(&self.what, what) {
            change = views::Change::Page;
        }
        let restyled = std::mem::take(&mut self.restyled);
        if restyled {
            self.rebuild(cx, if change == views::Change::InPlace && !other { r } else { self.rect })?;
        }
        let bar = |w: &What| matches!(w, What::Island(_));
        if bar(&self.what) != bar(what) {
            self.glass.tint(&views::glass_palette(cx.st, what), bar(what))?;
        }
        // Deeper pages of Quick settings come from the right, and leave the way they came.
        let way = match (&self.what, what) {
            (What::Quick(_), What::Quick(Quick::Main)) => -1.0,
            (What::Quick(_), What::Quick(_)) => 1.0,
            _ => 0.0,
        } * (20.0 * cx.scale).round();
        self.what = what.clone();
        let p = px(views::page(what, r), cx.scale);
        let sized = (p.w, p.h) != (self.page.size.w, self.page.size.h);
        if change == views::Change::Content {
            // The chrome is painted again where it stands; only the list cross-fades.
            self.key = key;
            self.swapped = true;
            self.page.paint(cx, what, r, true)?;
        } else if change == views::Change::Page {
            self.key = key;
            let mut next = Page::new(cx, &self.glass)?;
            if self.page.out.chosen.is_some() {
                next.raised = Some(Raised { rise: true, ..Raised::new(cx, &next.root)? });
            }
            next.paint(cx, what, r, false)?;
            next.inherit(&mut self.page, cx.motion)?;
            let (out, into) = (cx.motion.content_out(), cx.motion.content_in());
            if !into.is_zero() {
                let duration = cx.motion.panel().filter(|_| way != 0.0).map_or(into * 3, |s| Duration::from_secs_f32(s.settle(0.0005)));
                next.arriving = Some(Instant::now() + duration);
                let (ax, ay) = self.glass.anchor();
                for v in [&next.root, &next.above] {
                    fade(v, Some(0.0), 1.0, into, out.mul_f32(0.5))?;
                    if way != 0.0 {
                        Glass::slide(v, Some(way), 0.0, cx.motion.panel())?;
                        continue;
                    }
                    // It opens up together with the glass.
                    v.SetCenterPoint(Vector3 { X: next.size.w * ax, Y: next.size.h * ay, Z: 0.0 })?;
                    zoom(v, Some(0.95), 1.0, into * 3)?;
                }
                if way != 0.0 {
                    for v in [&self.page.root, &self.page.above] {
                        Glass::slide(v, None, -way, cx.motion.retreat())?;
                    }
                } else {
                    next.deal(cx, None)?;
                }
            }
            let was = std::mem::replace(&mut self.page, next);
            was.leave(out)?;
            self.old.push((was, Instant::now() + out));
        } else if sized || other {
            self.page.paint(cx, what, r, false)?;
        } else if !restyled {
            match (what, dirty & views::topics(cx.st, what), &mut self.page.body) {
                (_, 0, _) => {}
                (What::Switcher, views::topic::VIEW, _) => {
                    if !self.page.choose(cx, r)? {
                        self.page.paint(cx, what, r, false)?;
                    }
                }
                (What::Start, views::topic::ICONS, Some(b)) if !cx.motion.reduced => b.pictures(cx)?,
                (What::Quick(Quick::Main), views::topic::SOUND, None) if cx.st.sliding && !cx.motion.reduced => {
                    if !self.page.sliders(cx)? {
                        self.page.paint(cx, what, r, false)?;
                    }
                }
                _ => self.page.paint(cx, what, r, false)?,
            }
        }
        self.rect = r;
        self.glass.move_to(self.shape(cx, r), spring)
    }
    /// Colours or sizes changed: start over, without a transition.
    pub fn redo(&mut self, cx: &Cx, style: &GlassStyle) -> Result<()> {
        self.glass.style(style, &views::glass_palette(cx.st, &self.what), matches!(self.what, What::Island(_)))?;
        if self.what == What::Switcher && cx.st.switch_mode == crate::state::SwitchMode::WinTab {
            self.glass.clear_panel(true)?;
        }
        if cx.motion.reduced && self.glass.visible() {
            self.glass.show()?;
        }
        for (p, _) in self.old.drain(..) {
            p.remove(&self.glass);
        }
        // The refresh that follows has the new sizes. Paint once, at those sizes.
        self.restyled = true;
        Ok(())
    }
    fn rebuild(&mut self, cx: &Cx, r: Rect) -> Result<()> {
        let mut next = Page::new(cx, &self.glass)?;
        next.paint(cx, &self.what, r, false)?;
        if let (Some(b), Some(old)) = (&mut next.body, &self.page.body) {
            b.resume(cx, &self.what, old.scroll)?;
        }
        next.inherit(&mut self.page, cx.motion)?;
        std::mem::replace(&mut self.page, next).remove(&self.glass);
        Ok(())
    }
    /// A point of the overlay as a point of the page, if it is on this glass.
    pub fn local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        on_glass(self.rect, views::radius(&self.what, self.rect.h), x, y).then_some((x - self.rect.x, y - self.rect.y))
    }
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let glass = &self.glass;
        self.old.retain(|(p, t)| {
            if now >= *t {
                p.remove(glass);
            }
            now < *t
        });
        let a = self.glass.tick(now).ok().flatten();
        let b = self.page.tick(now);
        self.old.iter().map(|o| o.1).chain(a).chain(b).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_list_goes_where_its_handle_is_dragged() {
        let (view, total) = (560.0, 2400.0);
        for scroll in [0.0, 700.0, total - view] {
            let (y, h) = handle(view, total, scroll);
            assert!(y >= 0.0 && y + h <= view + 0.01);
            assert!((scrolled(view, total, y) - scroll).abs() < 0.1);
        }
        assert_eq!((scrolled(view, total, -50.0), scrolled(view, total, 9999.0)), (0.0, total - view));
        // Never too short to take hold of, and nothing to scroll is no accident.
        assert_eq!(handle(view, 90_000.0, 0.0).1, 32.0);
        assert_eq!(scrolled(view, 300.0, 40.0), 0.0);
    }
}
