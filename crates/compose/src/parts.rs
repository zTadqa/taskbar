//! Small things that move on top of painted content. The compositor runs all of them; once
//! started they cost the program nothing. Sizes are physical pixels.
use crate::gfx::{Gfx, Layer};
use crate::glass::{ease, fade, go, put, span, ui_color};
use crate::painter::{Painter, TextStyle};
use smooth_motion::Spring;
use smooth_shapes::color::{rgb, Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

/// Move a visual to a place, on a spring or at once.
pub fn glide(v: &impl Interface, x: f32, y: f32, on: Option<Spring>) -> Result<()> {
    let v: Visual = v.cast()?;
    match on {
        Some(s) => {
            go(&v, h!("Offset.X"), None, x, Some(s), Duration::ZERO)?;
            go(&v, h!("Offset.Y"), None, y, Some(s), Duration::ZERO)
        }
        None => {
            v.SetOffset(v3(x, y))?;
            put(&v, h!("Offset.X"), x)?;
            put(&v, h!("Offset.Y"), y)
        }
    }
}

/// A rounded outline or highlight that glides from place to place.
pub struct Frame {
    pub visual: ShapeVisual,
    geo: CompositionRoundedRectangleGeometry,
    shape: CompositionSpriteShape,
    line: f32,
    at: Cell<Option<Rect>>,
}

impl Frame {
    /// `line`: thickness of the outline; 0 for a filled highlight.
    pub fn new(gfx: &Gfx, area: (f32, f32), line: f32, col: Color) -> Result<Frame> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(area.0, area.1))?;
        visual.SetBorderMode(CompositionBorderMode::Soft)?;
        visual.SetOpacity(0.0)?;
        let geo = c.CreateRoundedRectangleGeometry()?;
        let shape = c.CreateSpriteShapeWithGeometry(&geo)?;
        if line > 0.0 {
            shape.SetStrokeThickness(line)?;
        }
        visual.Shapes()?.Append(&shape)?;
        let f = Frame { visual, geo, shape, line, at: Cell::new(None) };
        f.color(gfx, col)?;
        Ok(f)
    }
    pub fn color(&self, gfx: &Gfx, col: Color) -> Result<()> {
        let b = gfx.compositor.CreateColorBrushWithColor(ui_color(col))?;
        if self.line > 0.0 {
            self.shape.SetStrokeBrush(&b)
        } else {
            self.shape.SetFillBrush(&b)
        }
    }
    /// Light only the stroke. Moving its centre changes one compositor property,
    /// without touching the surface underneath.
    pub fn highlight(&self, gfx: &Gfx) -> Result<CompositionRadialGradientBrush> {
        let light = crate::play::light(&gfx.compositor, Color::WHITE.alpha(0.94))?;
        light.SetMappingMode(CompositionMappingMode::Absolute)?;
        self.shape.SetStrokeBrush(&light)?;
        Ok(light)
    }
    /// A level grows on the same geometry as its shadow.
    pub fn meter(&self, plate: Plate, scale: f32) -> Result<()> {
        self.visual.Shapes()?.Clear()?;
        plate.attach(&self.visual, &self.geo, &self.shape, scale)?;
        Ok(())
    }
    pub fn at(&self) -> Option<Rect> {
        self.at.get()
    }
    /// Glides when it is already showing, otherwise appears in place.
    pub fn go(&self, r: Rect, radius: f32, on: Option<Spring>, time: Duration) -> Result<()> {
        let was = self.at.replace(Some(r));
        if was == Some(r) {
            return Ok(());
        }
        let i = self.line / 2.0;
        let a = r.inset(i, i);
        let q = (radius - i).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        self.geo.SetCornerRadius(v2(q, q))?;
        match on.filter(|_| was.is_some()) {
            Some(k) => self.shape_to(a, k)?,
            None => {
                self.geo.SetOffset(v2(a.x, a.y))?;
                self.geo.SetSize(v2(a.w, a.h))?;
                Self::parts(a).into_iter().try_for_each(|(n, v)| put(&self.geo, n, v))?;
            }
        }
        if was.is_none() {
            fade(&self.visual, None, 1.0, time, Duration::ZERO)?;
        }
        Ok(())
    }
    /// Fill up from its left end to where it is.
    pub fn pour(&self, on: Option<Spring>, after: Duration) -> Result<()> {
        match self.at.get() {
            Some(r) => go(&self.geo, h!("Size.X"), on.map(|_| r.h), r.w, on, after),
            None => Ok(()),
        }
    }
    fn shape_to(&self, a: Rect, on: Spring) -> Result<()> {
        Self::parts(a).into_iter().try_for_each(|(n, v)| go(&self.geo, n, None, v, Some(on), Duration::ZERO))
    }
    fn parts(a: Rect) -> [(&'static HSTRING, f32); 4] {
        [(h!("Offset.X"), a.x), (h!("Offset.Y"), a.y), (h!("Size.X"), a.w), (h!("Size.Y"), a.h)]
    }
    /// Draw in by `by` under a finger, and out again with 0.
    pub fn squeeze(&self, by: f32, on: Option<Spring>) -> Result<()> {
        let i = self.line / 2.0 + by;
        match (self.at.get(), on) {
            (Some(r), Some(s)) => self.shape_to(r.inset(i, i), s),
            (Some(r), None) if by == 0.0 => Self::parts(r.inset(i, i)).into_iter().try_for_each(|(n, v)| put(&self.geo, n, v)),
            _ => Ok(()),
        }
    }
    pub fn hide(&self, time: Duration) -> Result<()> {
        if self.at.take().is_some() {
            fade(&self.visual, None, 0.0, time, Duration::ZERO)?;
        }
        Ok(())
    }
}

/// What shows through a control. Level colours and the little moving thumbs keep their own ink.
#[derive(Clone, Copy)]
pub enum Finish {
    Plain,
    Tint,
    Soft,
    Well,
    Colour(Color),
    Wash(Color),
}

/// The very same stops and shadow for Direct2D and the moving shapes. Only the first
/// unit catches the light, so it runs out around a corner without tracing the sides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plate {
    pub r: Rect,
    pub radius: f32,
    stops: [(f32, Color); 4],
    shade: f32,
}

impl Plate {
    pub fn new(r: Rect, radius: f32, finish: Finish, c: &Palette) -> Self {
        let night = rgb(0x060e1a);
        let white = Color::WHITE;
        let edge = (1.0 / r.h.max(1.0)).min(0.25);
        let (top, bottom) = match finish {
            Finish::Well => {
                let base = night.alpha(if c.dark { 0.26 } else { 0.10 });
                let inset = (3.5 * edge).min(0.8);
                let stops = [(0.0, night.alpha(if c.dark { 0.51 } else { 0.24 })), (inset * 0.4, night.alpha(base.a * 1.35)), (inset, base), (1.0, base)];
                return Self { r, radius, stops, shade: 0.0 };
            }
            Finish::Plain if c.dark => (white.alpha(0.26), white.alpha(0.13)),
            Finish::Plain => (white.alpha(0.64), white.alpha(0.33)),
            Finish::Tint => c.control,
            Finish::Soft => (c.control.0.alpha(0.46), c.control.1.alpha(0.32)),
            Finish::Wash(col) if c.dark => (col.alpha(0.26), col.alpha(0.16)),
            Finish::Wash(col) => (col.mix(white, 0.25).alpha(0.30), col.alpha(0.13)),
            Finish::Colour(col) => (col.mix(white, 0.22).alpha(col.a * 0.95), col.alpha(col.a * 0.85)),
        };
        let over = |ink: Color, a: f32, base: Color| {
            let alpha = a + (1.0 - a) * base.a;
            base.mix(ink, a / alpha).alpha(alpha)
        };
        let stops = [(0.0, over(white, 0.20, top)), (edge, top), (1.0 - edge, bottom), (1.0, over(Color::BLACK, 0.14, bottom))];
        Self { r, radius, stops, shade: if c.dark { 0.15 } else { 0.10 } }
    }
    // Faint copies of the same shape, closer together near the foot. No blur or extra surface.
    fn shadow(&self) -> impl Iterator<Item = (f32, Color)> {
        let a = self.shade;
        [(3.5, 0.16), (1.9, 0.32), (0.9, 0.52)].into_iter().filter(move |_| a > 0.0).map(move |(dy, k)| (dy, rgb(0x040a14).alpha(a * k)))
    }
    fn attach(
        &self,
        visual: &ShapeVisual,
        geo: &CompositionRoundedRectangleGeometry,
        shape: &CompositionSpriteShape,
        scale: f32,
    ) -> Result<(Vec<CompositionColorGradientStop>, Vec<CompositionColorBrush>)> {
        let c = visual.Compositor()?;
        let mut shadows = vec![];
        for (dy, col) in self.shadow() {
            let b = c.CreateColorBrushWithColor(ui_color(col))?;
            let shadow = c.CreateSpriteShapeWithGeometry(geo)?;
            shadow.SetOffset(v2(0.0, dy * scale))?;
            shadow.SetFillBrush(&b)?;
            visual.Shapes()?.Append(&shadow)?;
            shadows.push(b);
        }
        let brush = c.CreateLinearGradientBrush()?;
        brush.SetInterpolationSpace(CompositionColorSpace::Rgb)?;
        brush.SetStartPoint(v2(0.0, 0.0))?;
        brush.SetEndPoint(v2(0.0, 1.0))?;
        let mut stops = vec![];
        for (at, col) in self.stops {
            let stop = c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(col))?;
            brush.ColorStops()?.Append(&stop)?;
            stops.push(stop);
        }
        shape.SetFillBrush(&brush)?;
        visual.Shapes()?.Append(shape)?;
        Ok((stops, shadows))
    }
    pub fn paint(&self, p: &Painter) {
        if self.r.w <= 0.0 || self.r.h <= 0.0 || !p.sees(self.r.inset(0.0, -4.0)) {
            return;
        }
        for (dy, col) in self.shadow() {
            p.fill(self.r.offset(0.0, dy), self.radius, col);
        }
        p.fill_gradient(self.r, self.radius, &self.stops, false);
    }
}

struct MovingPlate {
    geo: CompositionRoundedRectangleGeometry,
    stops: Vec<CompositionColorGradientStop>,
    shadows: Vec<CompositionColorBrush>,
    plate: Plate,
}

impl MovingPlate {
    fn colors(&self, from: f32, time: Duration, wait: Duration) -> Result<()> {
        for (brush, (_, col)) in self.shadows.iter().zip(self.plate.shadow()) {
            tint(brush, Some(col.alpha(col.a * from)), col, time, wait)?;
        }
        for (stop, (_, col)) in self.stops.iter().zip(self.plate.stops) {
            tint(stop, Some(col.alpha(col.a * from)), col, time, wait)?;
        }
        Ok(())
    }
}

/// All the plates of a page. They keep their identity by their order, so a new colour or place is
/// blended or glided to. One visual for all of them.
pub struct Plates {
    pub visual: ShapeVisual,
    all: Vec<MovingPlate>,
    scale: f32,
}
impl Plates {
    pub fn new(gfx: &Gfx) -> Result<Plates> {
        let visual = gfx.compositor.CreateShapeVisual()?;
        // Without this, round corners come out as steps.
        visual.SetBorderMode(CompositionBorderMode::Soft)?;
        Ok(Plates { visual, all: vec![], scale: 1.0 })
    }
    pub fn resize(&self, w: f32, h: f32) -> Result<()> {
        self.visual.SetSize(v2(w, h))
    }
    /// Another number of plates is another page: they are simply there.
    pub fn set(&mut self, want: Vec<Plate>, scale: f32, on: Option<Spring>, time: Duration) -> Result<()> {
        let c = self.visual.Compositor()?;
        if self.scale != scale || want.len() != self.all.len() || self.all.iter().zip(&want).any(|(m, p)| (m.plate.shade == 0.0) != (p.shade == 0.0)) {
            self.scale = scale;
            self.visual.Shapes()?.Clear()?;
            self.all.clear();
            for p in want {
                let geo = c.CreateRoundedRectangleGeometry()?;
                geo.SetOffset(v2(p.r.x, p.r.y))?;
                geo.SetSize(v2(p.r.w, p.r.h))?;
                geo.SetCornerRadius(v2(p.radius, p.radius))?;
                let shape = c.CreateSpriteShapeWithGeometry(&geo)?;
                let (stops, shadows) = p.attach(&self.visual, &geo, &shape, scale)?;
                self.all.push(MovingPlate { geo, stops, shadows, plate: p });
            }
            return Ok(());
        }
        for (m, p) in self.all.iter_mut().zip(want) {
            let was = m.plate;
            for ((name, v), (_, old)) in Frame::parts(p.r).into_iter().zip(Frame::parts(was.r)) {
                if v != old {
                    go(&m.geo, name, None, v, on, Duration::ZERO)?;
                }
            }
            if p.radius != was.radius {
                m.geo.SetCornerRadius(v2(p.radius, p.radius))?;
            }
            if p.shade != was.shade {
                for (b, (_, col)) in m.shadows.iter().zip(p.shadow()) {
                    tint(b, None, col, time, Duration::ZERO)?;
                }
            }
            for ((stop, (at, col)), (old, color)) in m.stops.iter().zip(p.stops).zip(was.stops) {
                if at != old {
                    stop.SetOffset(at)?;
                }
                if col != color {
                    tint(stop, None, col, time, Duration::ZERO)?;
                }
            }
            m.plate = p;
        }
        Ok(())
    }
    /// Come in from `rise` away, each when `after` says; `None`: that one stays as it is.
    pub fn enter(&self, rise: f32, on: Option<Spring>, time: Duration, after: impl Fn(Rect) -> Option<Duration>) -> Result<()> {
        for m in &self.all {
            let p = m.plate;
            if let Some(wait) = after(p.r) {
                go(&m.geo, h!("Offset.Y"), Some(p.r.y + rise), p.r.y, on, wait)?;
                m.colors(0.0, time, wait)?;
            }
        }
        Ok(())
    }
    /// Hand the rows back to the painting at their latest positions and colours.
    pub fn settle(&self) -> Result<()> {
        for m in &self.all {
            let p = m.plate;
            put(&m.geo, h!("Offset.Y"), p.r.y)?;
            m.colors(1.0, Duration::ZERO, Duration::ZERO)?;
        }
        Ok(())
    }
}

/// Blend a brush into another colour, from the one it has or from `from`.
fn tint(b: &impl Interface, from: Option<Color>, to: Color, time: Duration, after: Duration) -> Result<()> {
    let b: CompositionObject = b.cast()?;
    let c = b.Compositor()?;
    let a = c.CreateColorKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, ui_color(f))?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, ui_color(to), &ease(&c)?)?;
    a.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
    a.SetDuration(span(time.max(Duration::from_millis(1))))?;
    if !after.is_zero() {
        a.SetDelayTime(span(after))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    b.StartAnimation(h!("Color"), &a)
}

/// A part of a painted layer as a visual of its own. It shows the same pixels, so it can take the
/// layer's place without anything to be seen.
pub fn slice(gfx: &Gfx, l: &Layer, r: Rect) -> Result<SpriteVisual> {
    let c = &gfx.compositor;
    let b = c.CreateSurfaceBrushWithSurface(&l.brush().Surface()?)?;
    b.SetStretch(CompositionStretch::None)?;
    b.SetHorizontalAlignmentRatio(0.0)?;
    b.SetVerticalAlignmentRatio(0.0)?;
    b.SetOffset(v2(-r.x, -r.y))?;
    let v = c.CreateSpriteVisual()?;
    v.SetSize(v2(r.w, r.h))?;
    v.SetOffset(v3(r.x, r.y))?;
    v.SetBrush(&b)?;
    Ok(v)
}

/// Cut what lies on a scrolled list off where the list has faded by half; see `soft_edges`.
pub fn hard_edges(gfx: &Gfx, v: &Visual, scroller: &Visual, view: f32, total: f32, soft: f32) -> Result<()> {
    let clip = gfx.compositor.CreateInsetClip()?;
    for (name, e) in [
        (h!("TopInset"), format!("-s.Offset.Y + Clamp(-s.Offset.Y, 0, {soft}) / 2")),
        (h!("BottomInset"), format!("{total} - {view} + s.Offset.Y + Clamp({total} - {view} + s.Offset.Y, 0, {soft}) / 2")),
    ] {
        let e = gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
        e.SetReferenceParameter(h!("s"), scroller)?;
        clip.StartAnimation(name, &e)?;
    }
    v.SetClip(&clip)
}

/// Bars that dance to the music.
pub struct Wave {
    pub visual: ShapeVisual,
    props: CompositionPropertySet,
    shapes: Vec<CompositionSpriteShape>,
    low: Vector3KeyFrameAnimation,
    high: Vector2KeyFrameAnimation,
    linear: LinearEasingFunction,
    last: Cell<[f32; 5]>,
}
const BAR: [&str; 5] = ["low.X", "low.Y", "low.Z", "high.X", "high.Y"];

impl Wave {
    pub fn new(gfx: &Gfx, r: Rect, col: Color) -> Result<Wave> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetBorderMode(CompositionBorderMode::Soft)?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        let props = c.CreatePropertySet()?;
        props.InsertVector3(h!("low"), Vector3::default())?;
        props.InsertVector2(h!("high"), Vector2::default())?;
        let step = r.w / BAR.len() as f32;
        let w = (step * 0.62).round().max(2.0);
        let mut shapes = vec![];
        for (i, n) in BAR.iter().enumerate() {
            let geo = c.CreateRoundedRectangleGeometry()?;
            geo.SetCornerRadius(v2(w / 2.0, w / 2.0))?;
            let x = (i as f32 * step + (step - w) / 2.0).round();
            let tall = format!("({w} + ({} - {w}) * p.{n})", r.h);
            for (name, e) in [(h!("Size"), format!("Vector2({w}, {tall})")), (h!("Offset"), format!("Vector2({x}, ({} - {tall}) / 2)", r.h))] {
                let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
                e.SetReferenceParameter(h!("p"), &props)?;
                geo.StartAnimation(name, &e)?;
            }
            let s = c.CreateSpriteShapeWithGeometry(&geo)?;
            visual.Shapes()?.Append(&s)?;
            shapes.push(s);
        }
        let w = Wave { visual, props, shapes, low: c.CreateVector3KeyFrameAnimation()?, high: c.CreateVector2KeyFrameAnimation()?, linear: c.CreateLinearEasingFunction()?, last: Cell::default() };
        w.color(gfx, col)?;
        Ok(w)
    }
    pub fn color(&self, gfx: &Gfx, col: Color) -> Result<()> {
        let b = gfx.compositor.CreateColorBrushWithColor(ui_color(col))?;
        self.shapes.iter().try_for_each(|s| s.SetFillBrush(&b))
    }
    /// Loudness of each bar, 0–1; it is reached in `time`.
    pub fn set(&self, levels: &[f32; 5], time: Duration) -> Result<()> {
        // Replacing the end key leaves the starting value to the compositor, even mid-flight.
        let next = levels.map(|v| v.clamp(0.0, 1.0));
        let last = self.last.get();
        if next[..3] != last[..3] {
            self.low.InsertKeyFrameWithEasingFunction(1.0, Vector3 { X: next[0], Y: next[1], Z: next[2] }, &self.linear)?;
            self.low.SetDuration(span(time))?;
            self.props.StartAnimation(h!("low"), &self.low)?;
        }
        if next[3..] != last[3..] {
            self.high.InsertKeyFrameWithEasingFunction(1.0, v2(next[3], next[4]), &self.linear)?;
            self.high.SetDuration(span(time))?;
            self.props.StartAnimation(h!("high"), &self.high)?;
        }
        self.last.set(next);
        Ok(())
    }
}

/// A line of text too long for its place, passing by with soft edges.
pub struct Marquee {
    pub visual: SpriteVisual,
    _text: Layer,
    _mask: Layer,
}
impl Marquee {
    pub fn new(gfx: &Rc<Gfx>, r: Rect, scale: f32, text: &str, style: TextStyle) -> Result<Marquee> {
        let c = &gfx.compositor;
        // The edge on the left lies before the text, so its first letter is whole at rest.
        const SOFT: f32 = 8.0;
        let r = rect(r.x - SOFT * scale, r.y, r.w + SOFT * scale, r.h);
        let one = gfx.shared.measure(text, style.size, style.weight, None).0.ceil() + 36.0;
        let (w, h) = (r.w / scale, r.h / scale);
        let line = gfx.layer()?;
        line.paint(one + w, h, scale, |p| {
            p.text(text, rect(SOFT, 0.0, one, h), style);
            p.text(text, rect(SOFT + one, 0.0, one, h), style);
        })?;
        let mask = gfx.layer()?;
        mask.paint(w, h, scale, |p| {
            let white = Color::WHITE;
            p.fill_gradient(p.area(), 0.0, &[(0.0, white.alpha(0.0)), (SOFT / w, white), (0.9, white), (1.0, white.alpha(0.0))], true)
        })?;
        let b = c.CreateMaskBrush()?;
        b.SetSource(line.brush())?;
        b.SetMask(mask.brush())?;
        let visual = c.CreateSpriteVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        visual.SetBrush(&b)?;
        // Rest, pass by, rest again.
        let a = c.CreateScalarKeyFrameAnimation()?;
        let linear = c.CreateLinearEasingFunction()?;
        let (rest, go) = (3.0, one / 32.0);
        a.InsertKeyFrame(0.0, 0.0)?;
        a.InsertKeyFrame(rest / (rest + go), 0.0)?;
        a.InsertKeyFrameWithEasingFunction(1.0, -(one * scale).round(), &linear)?;
        a.SetDuration(span(Duration::from_secs_f32(rest + go)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        line.brush().StartAnimation(h!("Offset.X"), &a)?;
        Ok(Marquee { visual, _text: line, _mask: mask })
    }
}

/// Let a strip of scrolled content fade out at the edges of its view instead of being cut off.
/// `scroller` moves the strips, `y` is the strip's place on it, `view` and `total` are heights.
pub fn soft_edges(gfx: &Gfx, strip: &Layer, scroller: &Visual, y: f32, view: f32, total: f32, soft: f32) -> Result<()> {
    mask(gfx, strip, &edge_mask(gfx, scroller, y, view, total, soft)?)
}

pub fn edge_mask(gfx: &Gfx, scroller: &Visual, y: f32, view: f32, total: f32, soft: f32) -> Result<CompositionLinearGradientBrush> {
    let c = &gfx.compositor;
    let g = c.CreateLinearGradientBrush()?;
    g.SetMappingMode(CompositionMappingMode::Absolute)?;
    g.SetStartPoint(v2(0.0, 0.0))?;
    g.SetEndPoint(v2(0.0, view))?;
    let expr = |e: String| -> Result<ExpressionAnimation> {
        let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
        e.SetReferenceParameter(h!("s"), scroller)?;
        Ok(e)
    };
    // Nothing fades at an end that has been reached.
    let top = format!("Clamp(-s.Offset.Y, 0, {soft}) / {view}");
    let bottom = format!("1 - Clamp({total} - {view} + s.Offset.Y, 0, {soft}) / {view}");
    for (a, at) in [(0.0, None), (1.0, Some(top)), (1.0, Some(bottom)), (0.0, None)] {
        let last = g.ColorStops()?.Size()? == 3;
        let s = c.CreateColorGradientStopWithOffsetAndColor(last as u8 as f32, ui_color(Color::WHITE.alpha(a)))?;
        if let Some(e) = at {
            s.StartAnimation(h!("Offset"), &expr(e)?)?;
        }
        g.ColorStops()?.Append(&s)?;
    }
    g.StartAnimation(h!("Offset"), &expr(format!("Vector2(0, -s.Offset.Y - {y})"))?)?;
    Ok(g)
}

pub fn mask(gfx: &Gfx, strip: &Layer, g: &CompositionLinearGradientBrush) -> Result<()> {
    let b = gfx.compositor.CreateMaskBrush()?;
    b.SetSource(strip.brush())?;
    b.SetMask(g)?;
    strip.visual.SetBrush(&b)
}

/// The blinking line in a text field.
pub struct Caret {
    pub visual: SpriteVisual,
}
impl Caret {
    pub fn new(gfx: &Gfx, col: Color) -> Result<Caret> {
        let visual = gfx.compositor.CreateSpriteVisual()?;
        visual.SetBrush(&gfx.compositor.CreateColorBrushWithColor(ui_color(col))?)?;
        Ok(Caret { visual })
    }
    /// Every move starts the blink over, so it is always visible while typing.
    pub fn place(&self, r: Rect) -> Result<()> {
        self.visual.SetOffset(v3(r.x.round(), r.y.round()))?;
        self.visual.SetSize(v2(r.w.max(1.0).round(), r.h.round()))?;
        let c = self.visual.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        let step = c.CreateStepEasingFunctionWithStepCount(1)?;
        a.InsertKeyFrame(0.0, 1.0)?;
        a.InsertKeyFrameWithEasingFunction(0.5, 0.0, &step)?;
        a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &step)?;
        a.SetDuration(span(Duration::from_millis(1060)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        self.visual.StartAnimation(h!("Opacity"), &a)
    }
}

/// How far the pointer reaches: icons near it grow. One per bar.
pub struct Lens {
    pub props: CompositionPropertySet,
    x: Cell<f32>,
}
impl Lens {
    pub fn new(gfx: &Gfx) -> Result<Lens> {
        let props = gfx.compositor.CreatePropertySet()?;
        props.InsertScalar(h!("x"), 0.0)?;
        props.InsertScalar(h!("k"), 0.0)?;
        Ok(Lens { props, x: Cell::new(0.0) })
    }
    /// Let a visual centred at `x` (in the lens' coordinates) grow up to `max` times.
    pub fn attach(&self, v: &Visual, reach: f32, max: f32) -> Result<()> {
        let c = v.Compositor()?;
        let near = "Max(0, 1 - Abs(this.Target.Offset.X + this.Target.Size.X / 2 - l.x) / r)";
        let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(1 + l.k * m * {near} * {near} * (3 - 2 * {near}), 1 + l.k * m * {near} * {near} * (3 - 2 * {near}), 1)")))?;
        e.SetReferenceParameter(h!("l"), &self.props)?;
        e.SetScalarParameter(h!("r"), reach)?;
        e.SetScalarParameter(h!("m"), max - 1.0)?;
        v.StartAnimation(h!("Scale"), &e)
    }
    pub fn follow(&self, x: f32) -> Result<()> {
        if self.x.get() != x {
            self.props.InsertScalar(h!("x"), x)?;
            self.x.set(x);
        }
        Ok(())
    }
    /// 1 while the pointer is over the bar, 0 otherwise.
    pub fn strength(&self, k: f32, time: Duration) -> Result<()> {
        let c = self.props.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, k)?;
        a.SetDuration(span(time.max(Duration::from_millis(1))))?;
        self.props.StartAnimation(h!("k"), &a)
    }
}
