//! A piece of glass: backdrop, tint, rim, shadow and content that all follow one shape.
//!
//! The shape is five numbers in one property set. Springs run on those numbers inside the
//! compositor, and everything else is an expression of them, so no part can lag behind another.
use crate::effect::Effect;
use crate::gfx::Gfx;
use smooth_motion::{Animated, Spring};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub fn ui_color(c: Color) -> windows::UI::Color {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color { A: q(c.a), R: q(c.r), G: q(c.g), B: q(c.b) }
}
pub fn single(v: f32) -> Result<IReference<f32>> {
    PropertyValue::CreateSingle(v)?.cast()
}
pub fn span(d: Duration) -> TimeSpan {
    TimeSpan { Duration: (d.as_nanos() / 100) as i64 }
}

/// How the glass is made; shared by all pieces on one screen.
#[derive(Clone)]
pub enum Backdrop {
    /// What is behind the window, blurred live by the compositor.
    Live,
    /// The wallpaper, blurred once. Placed at the origin of the overlay.
    Wallpaper(CompositionBrush),
    Solid,
}

pub struct GlassStyle {
    pub backdrop: Backdrop,
    pub shadow: Option<CompositionNineGridBrush>,
    pub shadow_reach: f32,
    saturation: [OnceCell<CompositionEffectFactory>; 2],
}

impl GlassStyle {
    pub fn new(gfx: &Rc<Gfx>, backdrop: Backdrop, scale: f32, strength: f32) -> Result<GlassStyle> {
        let (reach, corner) = ((34.0 * scale).round(), (22.0 * scale).round());
        // Menus use the reach for their blur even without a shadow.
        let mut style = GlassStyle { backdrop, shadow: None, shadow_reach: reach, saturation: Default::default() };
        if strength == 0.0 {
            return Ok(style);
        }
        let inset = reach + corner;
        let n = (inset * 2.0) as u32 + 2;
        let px = shadow_pixels(n, reach, corner, strength);
        let layer = gfx.layer()?;
        layer.paint(n as f32, n as f32, 1.0, |p| p.raw(n, n, &px))?;
        layer.stretch()?;
        let nine = gfx.compositor.CreateNineGridBrush()?;
        nine.SetInsets(inset)?;
        nine.SetSource(layer.brush())?;
        style.shadow = Some(nine);
        Ok(style)
    }
}

fn shadow_pixels(n: u32, reach: f32, corner: f32, strength: f32) -> Vec<u8> {
    let half = n as f32 / 2.0;
    let edge = half - reach;
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (px, py) = ((x as f32 + 0.5 - half).abs(), (y as f32 + 0.5 - half).abs());
            let (qx, qy) = (px - edge + corner, py - edge + corner);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;
            // A wide soft fall-off plus a tight contact shadow.
            let soft = (1.0 - (d / reach + 0.12).clamp(0.0, 1.0)).powi(3) * 0.62;
            let tight = (1.0 - (d / (reach * 0.22)).clamp(0.0, 1.0)).powi(2) * 0.30;
            let a = ((soft + tight) * strength).clamp(0.0, 1.0);
            out.extend_from_slice(&[0, 0, 0, (a * 255.0).round() as u8]);
        }
    }
    out
}

/// Where a piece of glass is, in physical pixels of its overlay. `ax`/`ay` say which point of it
/// stays put while it grows: `(0.5, 1.0)` is the middle of the bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rect: Rect,
    pub radius: f32,
}

pub struct Glass {
    gfx: Rc<Gfx>,
    pub root: ContainerVisual,
    props: CompositionPropertySet,
    backdrop: SpriteVisual,
    tint: SpriteVisual,
    shadow: SpriteVisual,
    rim: ShapeVisual,
    /// Clipped to the shape; its origin is the overlay's origin.
    pub content: ContainerVisual,
    /// Not clipped; its origin is the overlay's origin too.
    pub above: ContainerVisual,
    anchor: Cell<(f32, f32)>,
    values: RefCell<[Animated; 5]>,
    visible: Cell<bool>,
    pressed: Cell<bool>,
    lifted: Cell<f32>,
    fade_until: Cell<Option<Instant>>,
    /// Blurs what other glass of the same window shows underneath.
    frost: RefCell<Option<SpriteVisual>>,
}

const NAMES: [&HSTRING; 5] = [h!("px"), h!("py"), h!("w"), h!("h"), h!("r")];

impl Glass {
    pub fn new(gfx: &Rc<Gfx>, overlay: (f32, f32)) -> Result<Glass> {
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for n in NAMES.iter().chain(&[h!("ax"), h!("ay")]) {
            props.InsertScalar(n, 0.0)?;
        }
        let expr = |e: &HSTRING| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(e)?;
            x.SetReferenceParameter(h!("g"), &props)?;
            Ok(x)
        };
        const POS: &str = "Vector2(g.px - g.w * g.ax, g.py - g.h * g.ay)";
        let pos2 = expr(&HSTRING::from(POS))?;
        let pos3 = expr(&HSTRING::from("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?;
        let size = expr(h!("Vector2(g.w, g.h)"))?;
        let radius = expr(h!("Vector2(Min(g.r, g.h / 2), Min(g.r, g.h / 2))"))?;

        let geo = c.CreateRoundedRectangleGeometry()?;
        geo.StartAnimation(h!("Offset"), &pos2)?;
        geo.StartAnimation(h!("Size"), &size)?;
        geo.StartAnimation(h!("CornerRadius"), &radius)?;

        let root = c.CreateContainerVisual()?;
        let shadow = c.CreateSpriteVisual()?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
        let (backdrop, tint) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        // The backdrop gets its own placement in style(), depending on the source.
        tint.StartAnimation(h!("Offset"), &pos3)?;
        tint.StartAnimation(h!("Size"), &size)?;
        body.Children()?.InsertAtTop(&backdrop)?;
        body.Children()?.InsertAtTop(&tint)?;
        let content = c.CreateContainerVisual()?;
        body.Children()?.InsertAtTop(&content)?;
        let above = c.CreateContainerVisual()?;

        let rim = c.CreateShapeVisual()?;
        rim.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        let line = c.CreateRoundedRectangleGeometry()?;
        line.StartAnimation(h!("Offset"), &expr(h!("Vector2(g.px - g.w * g.ax + 0.5, g.py - g.h * g.ay + 0.5)"))?)?;
        line.StartAnimation(h!("Size"), &expr(h!("Vector2(Max(g.w - 1, 0), Max(g.h - 1, 0))"))?)?;
        line.StartAnimation(h!("CornerRadius"), &expr(h!("Vector2(Min(g.r, g.h / 2) - 0.5, Min(g.r, g.h / 2) - 0.5)"))?)?;
        let shape = c.CreateSpriteShapeWithGeometry(&line)?;
        shape.SetStrokeThickness(1.0)?;
        rim.Shapes()?.Append(&shape)?;

        let kids = root.Children()?;
        kids.InsertAtTop(&shadow)?;
        kids.InsertAtTop(&body)?;
        kids.InsertAtTop(&rim)?;
        kids.InsertAtTop(&above)?;
        root.SetIsVisible(false)?;
        Ok(Glass {
            gfx: gfx.clone(),
            root,
            props,
            backdrop,
            tint,
            shadow,
            rim,
            content,
            above,
            anchor: Cell::new((0.0, 0.0)),
            values: RefCell::new([Animated::new(0.0); 5]),
            visible: Cell::new(false),
            pressed: Cell::new(false),
            lifted: Cell::new(0.0),
            fade_until: Cell::new(None),
            frost: RefCell::new(None),
        })
    }

    /// For glass that lies on other glass. The live backdrop only knows what is behind the window, so
    /// without this the text underneath would shine through. Call it before `style`.
    pub fn over(&self) -> Result<()> {
        let v = self.gfx.compositor.CreateSpriteVisual()?;
        v.StartAnimation(h!("Offset"), &self.expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
        v.StartAnimation(h!("Size"), &self.expr(h!("Vector2(g.w, g.h)"))?)?;
        self.backdrop.Parent()?.Children()?.InsertAbove(&v, &self.backdrop)?;
        self.frost.replace(Some(v));
        Ok(())
    }
    /// A formula in which `g` is the shape.
    fn expr(&self, e: &HSTRING) -> Result<ExpressionAnimation> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(e)?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        Ok(x)
    }

    pub fn without_edges(&self) -> Result<()> {
        self.shadow.SetIsVisible(false)?;
        self.rim.SetIsVisible(false)
    }

    /// The folding desktops supply their own wallpaper and edge behind the page.
    pub fn clear_panel(&self, clear: bool) -> Result<()> {
        self.backdrop.SetIsVisible(!clear)?;
        self.tint.SetIsVisible(!clear)?;
        self.shadow.SetIsVisible(!clear)?;
        self.rim.SetIsVisible(!clear)
    }

    /// The colour of the glass and the light on its edge. `bar`: a piece of the bar, not a panel.
    pub fn tint(&self, p: &Palette, bar: bool) -> Result<()> {
        let c = &self.gfx.compositor;
        let down = |stops: &[(f32, Color)]| -> Result<CompositionLinearGradientBrush> {
            let b = c.CreateLinearGradientBrush()?;
            b.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
            b.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
            for (at, col) in stops {
                b.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(*at, ui_color(*col))?)?;
            }
            Ok(b)
        };
        let (top, bottom) = if bar { p.bar } else { p.tint };
        let edge = self.rim.Shapes()?.GetAt(0)?.cast::<CompositionSpriteShape>()?;
        if p.sheen > 0.0 {
            // Light from above: it fades around the corners, and a tall panel is mostly side.
            let reach = if bar { 0.42 } else { 0.05 };
            self.tint.SetBrush(&down(&[(0.0, top.mix(Color::WHITE.alpha(top.a), if bar { 0.13 } else { 0.05 })), (reach, top), (1.0, bottom)])?)?;
            let sheen = if p.rim.a == 0.0 { 0.0 } else { p.sheen };
            edge.SetStrokeBrush(&down(&[(0.0, Color::WHITE.alpha(sheen)), (reach, Color::WHITE.alpha(0.0)), (1.0, Color::WHITE.alpha(0.0))])?)
        } else {
            self.tint.SetBrush(&down(&[(0.0, top), (1.0, bottom)])?)?;
            edge.SetStrokeBrush(&down(&[(0.0, p.rim), (1.0, p.rim.alpha(p.rim.a * 0.3))])?)
        }
    }
    pub fn style(&self, s: &GlassStyle, p: &Palette, bar: bool) -> Result<()> {
        let c = &self.gfx.compositor;
        match &s.backdrop {
            Backdrop::Live => {
                if let Ok(behind) = c.CreateHostBackdropBrush() {
                    // Raw blur washes colours out; put some life back.
                    let factory = &s.saturation[p.dark as usize];
                    if factory.get().is_none() {
                        let src = CompositionEffectSourceParameter::Create(h!("behind"))?;
                        let fx = Effect::saturation(src.cast::<IGraphicsEffectSource>()?, if p.dark { 1.55 } else { 1.35 });
                        let _ = factory.set(c.CreateEffectFactory(&fx)?);
                    }
                    let brush = factory.get().unwrap().CreateBrush()?;
                    brush.SetSourceParameter(h!("behind"), &behind)?;
                    self.backdrop.SetBrush(&brush)?;
                } else {
                    self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?;
                }
            }
            Backdrop::Wallpaper(b) => self.backdrop.SetBrush(b)?,
            Backdrop::Solid => self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?,
        }
        if let Some(f) = &*self.frost.borrow() {
            let live = matches!(s.backdrop, Backdrop::Live);
            if live {
                let src = CompositionEffectSourceParameter::Create(h!("below"))?;
                let brush = c.CreateEffectFactory(&Effect::blur(src.cast::<IGraphicsEffectSource>()?, s.shadow_reach * 0.6))?.CreateBrush()?;
                brush.SetSourceParameter(h!("below"), &c.CreateBackdropBrush()?)?;
                f.SetBrush(&brush)?;
            }
            f.SetIsVisible(live)?;
        }
        // The wallpaper is drawn as if the sprite were the whole screen.
        let expr = |e: &HSTRING| self.expr(e);
        if let Backdrop::Wallpaper(_) = s.backdrop {
            self.backdrop.StopAnimation(h!("Offset"))?;
            self.backdrop.StopAnimation(h!("Size"))?;
            self.backdrop.SetOffset(Vector3::default())?;
            self.backdrop.SetSize(self.rim.Size()?)?;
        } else {
            self.backdrop.StartAnimation(h!("Offset"), &expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
            self.backdrop.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w, g.h)"))?)?;
        }
        self.tint(p, bar)?;
        let Some(shadow) = &s.shadow else {
            self.shadow.StopAnimation(h!("Offset"))?;
            self.shadow.StopAnimation(h!("Size"))?;
            return self.shadow.SetBrush(None::<&CompositionBrush>);
        };
        self.shadow.SetBrush(shadow)?;
        let r = s.shadow_reach;
        self.shadow.StartAnimation(h!("Offset"), &expr(&HSTRING::from(format!("Vector3(g.px - g.w * g.ax - {r}, g.py - g.h * g.ay - {r} + {}, 0)", (r * 0.18).round())))?)?;
        self.shadow.StartAnimation(h!("Size"), &expr(&HSTRING::from(format!("Vector2(g.w + {}, g.h + {})", r * 2.0, r * 2.0)))?)
    }

    pub fn resize_overlay(&self, w: f32, h: f32) -> Result<()> {
        let s = Vector2 { X: w, Y: h };
        self.rim.SetSize(s)?;
        self.content.Parent()?.cast::<Visual>()?.SetSize(s)
    }

    /// Pin once. Re-inserting dx on resize stops the slide at its current value.
    pub fn pin(&self, v: &ContainerVisual) -> Result<()> {
        let x = self.expr(h!("Vector3(g.px - this.Target.Size.X * g.ax + v.dx, g.py - this.Target.Size.Y * g.ay, 0)"))?;
        v.Properties()?.InsertScalar(h!("dx"), 0.0)?;
        x.SetReferenceParameter(h!("v"), &v.Properties()?)?;
        v.StartAnimation(h!("Offset"), &x)
    }
    /// Move pinned content sideways, away from where it is pinned or back to it.
    pub fn slide(v: &ContainerVisual, from: Option<f32>, to: f32, on: Option<Spring>) -> Result<()> {
        go(&v.Properties()?, h!("dx"), from, to, on, Duration::ZERO)
    }

    fn numbers(&self, s: Shape) -> [f32; 5] {
        let (ax, ay) = self.anchor.get();
        [s.rect.x + s.rect.w * ax, s.rect.y + s.rect.h * ay, s.rect.w, s.rect.h, s.radius]
    }

    /// Change the resting point without moving anything.
    pub fn set_anchor(&self, ax: f32, ay: f32) -> Result<()> {
        if self.anchor.get() == (ax, ay) {
            return Ok(());
        }
        let now = Instant::now();
        let shape = self.shape(now);
        self.anchor.set((ax, ay));
        self.props.InsertScalar(h!("ax"), ax)?;
        self.props.InsertScalar(h!("ay"), ay)?;
        self.move_to(shape, None)
    }

    /// Head for a shape. `None` jumps there.
    pub fn move_to(&self, s: Shape, spring: Option<Spring>) -> Result<()> {
        let now = Instant::now();
        let target = self.numbers(s);
        let mut vals = self.values.borrow_mut();
        for (i, a) in vals.iter_mut().enumerate() {
            if a.target() == target[i] && (spring.is_some() || a.settled(now)) {
                continue;
            }
            drive(&self.gfx.compositor, &self.props, NAMES[i], a, target[i], spring, now)?;
        }
        Ok(())
    }
    /// Where it is on screen right now.
    pub fn shape(&self, now: Instant) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].value(now));
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn target(&self) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].target());
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.values.borrow().iter().all(|v| v.settled(now))
    }
    pub fn visible(&self) -> bool {
        self.visible.get()
    }
    pub fn show(&self) -> Result<()> {
        self.visible.set(true);
        self.fade_until.set(None);
        self.pressed.set(false);
        self.lifted.set(0.0);
        put(&self.root, h!("Offset.Y"), 0.0)?;
        self.root.SetIsVisible(true)?;
        fade(&self.root, None, 1.0, Duration::ZERO, Duration::ZERO)?;
        scale(&self.root, None, 1.0, None, Duration::ZERO)
    }
    pub fn hide(&self) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(None);
        self.root.SetIsVisible(false)
    }
    /// Give way a little under the finger.
    pub fn press(&self, down: bool, on: Option<Spring>) -> Result<()> {
        if self.pressed.replace(down) == down {
            return Ok(());
        }
        let r = self.target().rect;
        self.root.SetCenterPoint(Vector3 { X: r.cx(), Y: r.cy(), Z: 0.0 })?;
        scale(&self.root, None, if down { 0.955 } else { 1.0 }, on, Duration::ZERO)
    }
    /// Rise towards the pointer by `dy` pixels; 0 to lie down again.
    pub fn lift(&self, dy: f32, on: Option<Spring>) -> Result<()> {
        if self.lifted.replace(dy) == dy {
            return Ok(());
        }
        go(&self.root, h!("Offset.Y"), None, dy, on, Duration::ZERO)
    }
    /// The point that stays while the glass grows, for expressions about it.
    pub(crate) fn rest(&self, v: &Visual) -> Result<()> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(h!("Vector3(g.px, g.py, 0)"))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("CenterPoint"), &x)
    }
    pub fn anchor(&self) -> (f32, f32) {
        self.anchor.get()
    }
    /// Fade and scale in from the point nearest its owner.
    pub fn pop_in(&self, from: (f32, f32), time: Duration) -> Result<()> {
        self.show()?;
        if time.is_zero() {
            return Ok(());
        }
        self.fade_until.set(Some(Instant::now() + time));
        self.root.SetCenterPoint(Vector3 { X: from.0, Y: from.1, Z: 0.0 })?;
        fade(&self.root, Some(0.0), 1.0, time, Duration::ZERO)?;
        zoom(&self.root, Some(0.93), 1.0, time)
    }
    /// Reverse an unfinished fade without jumping to full opacity first.
    pub fn recall(&self, time: Duration) -> Result<()> {
        self.visible.set(true);
        self.fade_until.set(None);
        fade(&self.root, None, 1., time, Duration::ZERO)
    }
    pub fn fade_out(&self, time: Duration) -> Result<()> {
        self.pale(time).map(|_| ())
    }
    pub fn pop_out(&self, time: Duration) -> Result<()> {
        if self.pale(time)? {
            zoom(&self.root, None, 0.96, time)?;
        }
        Ok(())
    }
    /// Go out evenly. On the curve of the entrances two thirds would be gone in the first picture, and all there is to
    /// be seen is a jump.
    fn pale(&self, time: Duration) -> Result<bool> {
        if time.is_zero() || !self.visible() {
            self.hide()?;
            return Ok(false);
        }
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
        let c = &self.gfx.compositor;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(1.0, 0.0, &c.CreateLinearEasingFunction()?)?;
        a.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
        a.SetDuration(span(time))?;
        self.root.StartAnimation(h!("Opacity"), &a)?;
        Ok(true)
    }
    /// Open out of something small, `from`, the way a folder does. Called back on its way out, it turns round where it is.
    pub fn unfold(&self, from: (f32, f32), small: f32, spring: Option<Spring>, time: Duration) -> Result<()> {
        let anew = !self.leaving();
        if anew || spring.is_none() {
            self.show()?;
        }
        let Some(s) = spring else { return Ok(()) };
        self.visible.set(true);
        self.fade_until.set(Some(Instant::now() + time.max(Duration::from_secs_f32(s.settle(0.0005)))));
        self.root.SetCenterPoint(Vector3 { X: from.0, Y: from.1, Z: 0.0 })?;
        fade(&self.root, anew.then_some(0.0), 1.0, time, Duration::ZERO)?;
        scale(&self.root, anew.then_some(small), 1.0, spring, Duration::ZERO)
    }
    /// And back into it.
    pub fn fold(&self, small: f32, spring: Option<Spring>, time: Duration) -> Result<()> {
        if self.pale(time)? {
            scale(&self.root, None, small, spring, Duration::ZERO)?;
        }
        Ok(())
    }
    /// On its way out, but still to be seen.
    pub fn leaving(&self) -> bool {
        !self.visible() && self.fade_until.get().is_some()
    }
    /// Finish the current entrance or exit, unless it was replaced.
    pub fn tick(&self, now: Instant) -> Result<Option<Instant>> {
        match self.fade_until.get() {
            Some(t) if now >= t && self.visible() => {
                self.fade_until.set(None);
                fade(&self.root, None, 1.0, Duration::ZERO, Duration::ZERO)?;
                if !self.pressed.get() {
                    scale(&self.root, None, 1.0, None, Duration::ZERO)?;
                }
                Ok(None)
            }
            Some(t) if now >= t => self.hide().map(|_| None),
            other => Ok(other),
        }
    }
}

fn moving(c: &Compositor, s: Spring, from: f32, v: f32, target: f32) -> Result<SpringScalarNaturalMotionAnimation> {
    let x = c.CreateSpringScalarAnimation()?;
    x.SetDampingRatio(s.zeta)?;
    x.SetPeriod(span(s.period()))?;
    x.SetInitialValue(&single(from)?)?;
    x.SetInitialVelocity(v)?;
    x.SetFinalValue(&single(target)?)?;
    x.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
    Ok(x)
}
/// The height of a visual that is sent on again while it is still on its way, as by a turning wheel. Every step is a spring
/// of its own and they add up: starting one spring over, even with its speed, stands still for a part of a frame each time.
pub struct Flow {
    props: CompositionPropertySet,
    to: f32,
    /// What is left of each step.
    steps: [(HSTRING, Animated); 16],
    next: usize,
}
impl Flow {
    pub fn new(v: &impl Interface) -> Result<Flow> {
        let v: Visual = v.cast()?;
        let c = v.Compositor()?;
        let props = c.CreatePropertySet()?;
        props.InsertScalar(h!("to"), 0.0)?;
        let steps = std::array::from_fn(|i| (HSTRING::from(format!("s{i}")), Animated::new(0.0)));
        let mut sum = "p.to".to_string();
        for (n, _) in &steps {
            props.InsertScalar(n, 0.0)?;
            sum += &format!("+p.{n}");
        }
        let x = c.CreateExpressionAnimationWithExpression(&HSTRING::from(sum))?;
        x.SetReferenceParameter(h!("p"), &props)?;
        v.StartAnimation(h!("Offset.Y"), &x)?;
        Ok(Flow { props, to: 0.0, steps, next: 0 })
    }
    pub fn value(&self, now: Instant) -> f32 {
        self.to + self.steps.iter().map(|s| s.1.value(now)).sum::<f32>()
    }
    pub fn go(&mut self, y: f32, spring: Option<Spring>, now: Instant) -> Result<()> {
        let by = self.to - y;
        self.to = y;
        self.props.InsertScalar(h!("to"), y)?;
        match spring {
            Some(_) if by == 0.0 => {}
            Some(s) => {
                // The oldest one has as good as arrived.
                let (name, a) = &mut self.steps[self.next];
                let (from, v) = a.push(now, by, s);
                self.props.StartAnimation(&*name, &moving(&self.props.Compositor()?, s, from, v, 0.0)?)?;
                self.next = (self.next + 1) % self.steps.len();
            }
            None => {
                for (name, a) in self.steps.iter_mut().filter(|s| !s.1.settled(now)) {
                    self.props.InsertScalar(&*name, 0.0)?;
                    put(&self.props, name, 0.0)?;
                    a.set(0.0);
                }
            }
        }
        Ok(())
    }
}

/// Run one number on a spring in the compositor, starting from where it is and how fast it moves.
pub fn drive(c: &Compositor, props: &CompositionPropertySet, name: &HSTRING, a: &mut Animated, target: f32, spring: Option<Spring>, now: Instant) -> Result<()> {
    let from = a.value(now);
    let v = a.go(now, target, spring);
    match spring {
        Some(s) if !a.settled(now) => props.StartAnimation(name, &moving(c, s, from, v, target)?),
        _ => {
            props.InsertScalar(name, target)?;
            put(props, name, target)
        }
    }
}

pub fn fade(v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    if time.is_zero() {
        v.SetOpacity(to)?;
        return put(&v, h!("Opacity"), to);
    }
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
    a.SetDuration(span(time))?;
    if !delay.is_zero() {
        a.SetDelayTime(span(delay))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    v.StartAnimation(h!("Opacity"), &a)
}

/// Both sides of a visual's size, each animated on its own: other movements touch only one of them.
const SIDES: [&HSTRING; 2] = [h!("Scale.X"), h!("Scale.Y")];

pub fn zoom(v: &impl Interface, from: Option<f32>, to: f32, time: Duration) -> Result<()> {
    if time.is_zero() {
        return scale(v, None, to, None, Duration::ZERO);
    }
    let v: Visual = v.cast()?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
    a.SetDuration(span(time))?;
    SIDES.iter().try_for_each(|n| v.StartAnimation(n, &a))
}

/// Set one number of something that may be moving, at once. An animation surely takes the place of
/// the one before. A value set after stopping that one can get lost, because the compositor skips
/// what it believes to be there already and does not know where the animation has got to.
pub fn put(o: &impl Interface, name: &HSTRING, v: f32) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let a = o.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(span(Duration::from_millis(1)))?;
    o.StartAnimation(name, &a)
}

/// Send one number of something to a value: on a spring that starts from where it is, as fast as it
/// moves, or from `from`; without a spring at once. It sets out `after` a while.
pub fn go(o: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let c = o.Compositor()?;
    // A spring without a way to go would not even start, and leave everything as it is.
    let Some(s) = on.filter(|_| from != Some(to)) else {
        return put(&o, name, to);
    };
    let a = c.CreateSpringScalarAnimation()?;
    a.SetDampingRatio(s.zeta)?;
    a.SetPeriod(span(s.period()))?;
    a.SetFinalValue(&single(to)?)?;
    a.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
    if let Some(f) = from {
        a.SetInitialValue(&single(f)?)?;
    }
    if !after.is_zero() {
        a.SetDelayTime(span(after))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    o.StartAnimation(name, &a)
}
pub fn scale(v: &impl Interface, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    SIDES.iter().try_for_each(|n| go(v, n, from, to, on, after))
}

/// Quick start, long soft landing.
pub fn ease(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1.0 }, Vector2 { X: 0.3, Y: 1.0 })
}
