//! A button keeps its ink on a small surface. Repainting the button can change the ink
//! without replacing the visual the compositor is moving.
use crate::state::{Act, Slide, What};
use crate::surface::Cx;
use crate::ui::moves::{Kind, Movement, Part, Pose, When};
use crate::ui::{g, Ink, Role, Ui};
use smooth_compose::glass::span;
use smooth_compose::parts::{edge_mask, mask};
use smooth_compose::Layer;
use smooth_core::Rect;
use smooth_motion::Motion;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub struct Button {
    spot: usize,
    kind: Kind,
    r: Rect,
    ink: Ink,
}

impl Button {
    /// The last spot wins, just as in Page::hit. A tile and its arrow are separate buttons.
    pub fn collect(ui: &mut Ui, w: &What, area: Rect) -> Vec<Self> {
        let mut buttons = vec![];
        let Some(list) = ui.ink.take() else { return buttons };
        for (r, mut ink) in list.into_inner() {
            let spot = ui.out.spots.iter().rposition(|s| s.r.contains(r.cx(), r.cy()));
            let enabled = spot.filter(|&i| !matches!((&ui.out.spots[i].act, &ui.out.spots[i].alt), (Act::None, Act::None)));
            let picture = !matches!(ink, Ink::Glyph(..));
            let Some(spot) = enabled.filter(|_| !picture || matches!(w, What::Quick(_) | What::Start)) else {
                ink.paint(ui.p, &ui.c, r);
                continue;
            };
            // An icon across two strips belongs to the one containing its centre.
            if !area.contains(r.cx(), r.cy()) {
                continue;
            }
            let s = &ui.out.spots[spot];
            let kind = match (&s.act, &mut ink) {
                (Act::Mixer, Ink::Glyph(glyph, ..)) => {
                    *glyph = g::DOWN;
                    Kind::Mixer(s.role == Role::Toggle(true))
                }
                (Act::Slide(Slide::Brightness(_)), _) => Kind::Brightness(s.value),
                (Act::Slide(Slide::Volume), _) => Kind::Volume,
                (Act::Wifi(on), _) => Kind::Wifi(!on),
                (_, Ink::Glyph(glyph, ..)) => Kind::Glyph(*glyph),
                _ => Kind::Picture,
            };
            buttons.push(Button { spot, kind, r: r.offset(-area.x, -area.y), ink });
        }
        buttons
    }
    fn replaces(&self, old: &Self) -> bool {
        self.spot == old.spot
            && self.r == old.r
            && (self.kind != Kind::Picture || self.ink.same(&old.ink))
            && (self.kind == old.kind || self.kind.change(old.kind) || matches!((self.kind, old.kind), (Kind::Brightness(_), Kind::Brightness(_))))
    }
}

#[derive(Default)]
pub struct Icons {
    items: Vec<Icon>,
    pub pictures: Vec<(usize, Rect, String)>,
}

struct Icon {
    button: Button,
    root: ContainerVisual,
    paint: Layer,
    moving: SpriteVisual,
    em: f32,
    centre: Vector2,
    until: Instant,
}

fn xy(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0. }
}

impl Icons {
    pub fn pictures(&self, cx: &Cx, area: Rect) -> Vec<Button> {
        let here = self.pictures.iter().filter(|(_, r, _)| area.contains(r.cx(), r.cy()));
        here.filter_map(|(spot, r, key)| Some(Button { spot: *spot, kind: Kind::Picture, r: r.offset(0., -area.y), ink: Ink::picture(cx.st, key)? })).collect()
    }
    pub fn show(&mut self, cx: &Cx, parent: &SpriteVisual, buttons: Vec<Button>, k: f32, scroll: Option<(&ContainerVisual, f32, f32, f32)>) -> Result<()> {
        let mut old = std::mem::take(&mut self.items);
        let mut row = None;
        let again = !old.is_empty();
        for b in buttons {
            let icon = if let Some(i) = old.iter().position(|i| b.replaces(&i.button)) {
                let mut icon = old.swap_remove(i);
                let changed = b.kind.change(icon.button.kind);
                let repaint = !icon.button.ink.same(&b.ink) || icon.paint.stale();
                let adjust = icon.button.kind != b.kind;
                icon.button = b;
                if repaint {
                    icon.draw(cx, k)?;
                }
                if changed && (!matches!(icon.button.kind, Kind::Glyph(_)) || Instant::now() >= icon.until) {
                    icon.play(cx.motion, When::Changed)?;
                } else if adjust {
                    icon.brightness()?;
                }
                icon
            } else {
                let connected = matches!(b.kind, Kind::Glyph(g) if g::WIFI.contains(&g))
                    && old.iter().any(|i| i.button.spot == b.spot && i.button.kind == Kind::Glyph(g::OFFLINE));
                let mut icon = Icon::new(cx, b, k, scroll, &mut row)?;
                if connected || again && icon.button.kind == Kind::Glyph(g::CHECK) {
                    icon.play(cx.motion, When::Changed)?;
                }
                parent.Children()?.InsertAtTop(&icon.root)?;
                icon
            };
            self.items.push(icon);
        }
        for icon in old {
            icon.root.Parent()?.Children()?.Remove(&icon.root)?;
        }
        Ok(())
    }
    /// The replacement already has its own pixels and scroll mask. Give it the visual
    /// in flight, leaving the other visual with the outgoing page for its fade.
    pub fn inherit(&mut self, old: &mut Self, motion: Motion) -> Result<()> {
        let now = Instant::now();
        for a in &mut old.items {
            let Some(b) = self.items.iter_mut().find(|b| b.button.replaces(&a.button) && b.em == a.em) else { continue };
            let changed = b.button.kind.change(a.button.kind);
            if now < a.until {
                let (x, y) = (a.moving.Brush()?, b.moving.Brush()?);
                a.root.Children()?.Remove(&a.moving)?;
                b.root.Children()?.Remove(&b.moving)?;
                if a.moving == a.paint.visual {
                    std::mem::swap(&mut a.paint.visual, &mut b.paint.visual);
                }
                std::mem::swap(&mut a.moving, &mut b.moving);
                std::mem::swap(&mut a.until, &mut b.until);
                a.moving.SetBrush(&x)?;
                b.moving.SetBrush(&y)?;
                a.root.Children()?.InsertAtTop(&a.moving)?;
                b.root.Children()?.InsertAtTop(&b.moving)?;
            }
            if changed {
                b.play(motion, When::Changed)?;
            }
        }
        Ok(())
    }
    pub fn play(&mut self, motion: Motion, spot: usize, when: When) -> Result<()> {
        for i in self.items.iter_mut().filter(|i| i.button.spot == spot) {
            i.play(motion, when)?;
        }
        Ok(())
    }
    pub fn slider(&mut self, cx: &Cx, spot: usize, value: f32) -> Result<()> {
        for i in self.items.iter_mut().filter(|i| i.button.spot == spot) {
            match (&mut i.button.kind, &mut i.button.ink) {
                (Kind::Brightness(v), _) if *v != value => {
                    *v = value;
                    i.brightness()?;
                }
                (Kind::Volume, Ink::Glyph(g, ..)) => {
                    let now = crate::views::bar::volume_glyph(cx.st);
                    if *g != now {
                        *g = now;
                        i.draw(cx, cx.scale)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    /// A row entering Quick settings takes its icons with it.
    pub fn row(&self, parent: &SpriteVisual, top: f32, bottom: f32, k: f32) -> Result<()> {
        for i in &self.items {
            let y = i.button.r.cy() * k;
            if y >= top && y < bottom && i.root.Parent()? != parent.cast::<ContainerVisual>()? {
                i.root.Parent()?.Children()?.Remove(&i.root)?;
                parent.Children()?.InsertAtTop(&i.root)?;
                i.root.SetOffset(i.origin(k, top))?;
            }
        }
        Ok(())
    }
}

impl Icon {
    fn origin(&self, k: f32, top: f32) -> Vector3 {
        xy((self.button.r.cx() * k - self.centre.X).round(), (self.button.r.cy() * k - self.centre.Y).round() - top)
    }
    fn new(cx: &Cx, button: Button, k: f32, scroll: Option<(&ContainerVisual, f32, f32, f32)>, row: &mut Option<(f32, CompositionLinearGradientBrush)>) -> Result<Self> {
        let c = &cx.gfx.compositor;
        let root = c.CreateContainerVisual()?;
        let paint = cx.gfx.layer()?;
        let r = button.r;
        let em = match button.ink {
            Ink::Glyph(_, size, _) => size,
            _ => r.h,
        } * k;
        let left = (r.cx() * k - em * 0.5).floor() - 2.;
        let top = (r.cy() * k - em * 0.5).floor() - 2.;
        let centre = Vector2 { X: r.cx() * k - left, Y: r.cy() * k - top };
        let moving = paint.visual.clone();
        let mut icon = Icon { button, root, paint, moving, em, centre, until: Instant::now() };
        icon.root.SetOffset(xy(left, top))?;
        icon.draw(cx, k)?;
        if let Some((host, y, view, total)) = scroll {
            // The same gradient follows every picture in a row.
            if row.as_ref().is_none_or(|(at, _)| *at != top) {
                *row = Some((top, edge_mask(cx.gfx, &host.cast()?, y + top, view, total, 26. * k)?));
            }
            mask(cx.gfx, &icon.paint, &row.as_ref().unwrap().1)?;
        }
        let base = &icon.paint.visual;
        icon.root.Children()?.InsertAtTop(base)?;
        if let Kind::Glyph(g) = icon.button.kind {
            if let Part::Top(f) = crate::ui::moves::movement(g).part {
                let cut = (centre.Y + (f - 0.5) * em).round();
                let size = base.Size()?;
                base.SetClip(&c.CreateInsetClipWithInsets(0., cut, 0., 0.)?)?;
                let v = c.CreateSpriteVisual()?;
                v.SetBrush(&base.Brush()?)?;
                v.SetSize(size)?;
                v.SetClip(&c.CreateInsetClipWithInsets(0., 0., 0., size.Y - cut)?)?;
                icon.root.Children()?.InsertAtTop(&v)?;
                icon.moving = v;
            }
        }
        icon.moving.SetCenterPoint(xy(centre.X, centre.Y))?;
        if let Kind::Mixer(true) = icon.button.kind {
            icon.moving.SetRotationAngleInDegrees(180.)?;
        }
        icon.brightness()?;
        Ok(icon)
    }
    fn brightness(&self) -> Result<()> {
        if let Kind::Brightness(v) = self.button.kind {
            let q = 0.8 + 0.3 * v;
            self.moving.SetRotationAngleInDegrees(180. * v)?;
            self.moving.SetScale(Vector3 { X: q, Y: q, Z: 1. })?;
        }
        Ok(())
    }
    fn draw(&self, cx: &Cx, k: f32) -> Result<()> {
        let side = (self.em.ceil() + 5.) / k;
        let r = self.button.r;
        let at = r.offset(self.centre.X / k - r.cx(), self.centre.Y / k - r.cy());
        self.paint.paint(side, side, k, |p| self.button.ink.paint(p, &cx.st.pal, at))
    }
    fn play(&mut self, motion: Motion, when: When) -> Result<()> {
        let now = Instant::now();
        let busy = now < self.until;
        let Some((m, time)) = self.button.kind.play(when, busy, motion) else { return Ok(()) };
        self.until = now + time;
        let v = &self.moving;
        let point = |x, y| xy(self.centre.X + (x - 0.5) * self.em, self.centre.Y + (y - 0.5) * self.em);
        v.SetCenterPoint(point(m.pivot.0, m.pivot.1))?;
        animate(v, &m, self.em, time, busy)
    }
}

pub fn animate(v: &SpriteVisual, m: &Movement, em: f32, time: Duration, busy: bool) -> Result<()> {
    let c = v.Compositor()?;
    let ease = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.3, Y: 0. }, Vector2 { X: 0.25, Y: 1. })?;
    let centre = v.CenterPoint()?;
    let duration = span(time);
    // Without a key at zero Windows starts at the value of the animation it replaces.
    let run = |o: &CompositionObject, name: &HSTRING, value: &dyn Fn(Pose) -> f32| -> Result<()> {
        let start = value(m.keys[0]);
        if m.keys.iter().all(|p| value(*p) == start) {
            return Ok(());
        }
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.SetDuration(duration)?;
        a.SetStopBehavior(AnimationStopBehavior::LeaveCurrentValue)?;
        for (i, p) in m.keys.iter().enumerate() {
            if i == 0 && busy {
                continue;
            }
            let t = m.progress(i);
            // The last turn lands on the same ink. Put zero back for the next click.
            let symmetric = name == h!("RotationAngleInDegrees") && t == 1. && p.turn != 0. && p.turn != 180.;
            if symmetric {
                a.InsertKeyFrameWithEasingFunction(0.999, p.turn, &ease)?;
                a.InsertKeyFrameWithEasingFunction(1., 0., &c.CreateStepEasingFunctionWithStepCount(1)?)?;
            } else {
                a.InsertKeyFrameWithEasingFunction(t, value(*p), &ease)?;
            }
        }
        o.StartAnimation(name, &a)
    };
    match m.part {
        Part::Circle(x, y) => {
            let circle = if busy {
                v.Clip()?.cast::<CompositionGeometricClip>()?.Geometry()?.cast::<CompositionEllipseGeometry>()?
            } else {
                let circle = c.CreateEllipseGeometry()?;
                circle.SetCenter(Vector2 { X: centre.X + (x - 0.5) * em, Y: centre.Y + (y - 0.5) * em })?;
                circle.SetRadius(Vector2 { X: em * 1.5, Y: em * 1.5 })?;
                v.SetClip(&c.CreateGeometricClipWithGeometry(&circle)?)?;
                circle
            };
            let a = c.CreateVector2KeyFrameAnimation()?;
            for (i, p) in m.keys.iter().enumerate() {
                if busy && i == 0 {
                    continue;
                }
                let r = p.reveal * em;
                a.InsertKeyFrameWithEasingFunction(m.progress(i), Vector2 { X: r, Y: r }, &ease)?;
            }
            a.SetDuration(duration)?;
            a.SetStopBehavior(AnimationStopBehavior::LeaveCurrentValue)?;
            circle.StartAnimation(h!("Radius"), &a)
        }
        Part::Across | Part::Down => {
            let clip = if busy {
                v.Clip()?.cast::<InsetClip>()?
            } else {
                let clip = c.CreateInsetClip()?;
                v.SetClip(&clip)?;
                clip
            };
            let size = v.Size()?;
            let (name, edge) = if m.part == Part::Down { (h!("BottomInset"), size.Y - centre.Y) } else { (h!("RightInset"), size.X - centre.X) };
            run(&clip.cast()?, name, &|p| if p.reveal == 1. { 0. } else { edge + (0.5 - p.reveal) * em })
        }
        _ => {
            let o = v.cast()?;
            run(&o, h!("Offset.X"), &|p| p.x * em)?;
            run(&o, h!("Offset.Y"), &|p| p.y * em)?;
            run(&o, h!("RotationAngleInDegrees"), &|p| p.turn)?;
            run(&o, h!("Scale.X"), &|p| p.scale)?;
            run(&o, h!("Scale.Y"), &|p| p.scale)?;
            run(&o, h!("Opacity"), &|p| p.opacity)
        }
    }
}

#[test]
fn only_the_incoming_wifi_icon_keeps_the_layer_for_the_reveal() {
    let wifi = |on| Button { spot: 0, kind: Kind::Wifi(on), r: Rect::default(), ink: Ink::Glyph(g::WIFI[if on { 4 } else { 0 }], 15., smooth_core::color::Color::WHITE) };
    let (off, on) = (wifi(false), wifi(true));
    assert!(on.replaces(&off) && on.kind.change(off.kind));
    assert!(on.replaces(&on) && !on.kind.change(on.kind));
    assert!(!off.replaces(&on));
    assert!(!Button { spot: 1, ..wifi(true) }.replaces(&on));
}
