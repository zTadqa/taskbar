//! A small vocabulary for drawing interface: rounded boxes, text, icons, rings, charts.
//! All coordinates are device-independent pixels.
use crate::gfx::Gfx;
use crate::pack;
use smooth_shapes::color::Color;
use smooth_shapes::filter::{self, Side};
use smooth_shapes::{rect, Rect};
use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_numerics::{Matrix3x2, Vector2};

const ICONS: &str = "Segoe Fluent Icons";
const ICONS_FALLBACK: &str = "Segoe MDL2 Assets";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub weight: u16,
    pub align: Align,
    pub color: Color,
    /// Break into lines instead of ending with an ellipsis.
    pub wrap: bool,
}

type Key = (u32, u16, Align, bool, bool);

/// Fonts; the same for every device.
pub struct Shared {
    dwrite: IDWriteFactory,
    formats: RefCell<HashMap<Key, IDWriteTextFormat>>,
    family: RefCell<(HSTRING, HSTRING)>,
    round: ID2D1StrokeStyle,
    /// Figures of equal width, so clocks and percentages do not wobble.
    tabular: IDWriteTypography,
    widths: RefCell<Widths>,
    ink: RefCell<HashMap<char, (f32, f32)>>,
    emoji: RefCell<Vec<(Emoji, Rc<Bitmap>)>>,
}

type Emoji = (&'static str, TextStyle, f32, Rect);

/// The size of a line of text, by its text, size and weight.
type Widths = HashMap<(String, u32, u16), (f32, f32)>;

impl Shared {
    pub(crate) fn new(factory: &ID2D1Factory1) -> Result<Self> {
        unsafe {
            let cap = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 1.0, ..Default::default() };
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let tabular = dwrite.CreateTypography()?;
            tabular.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 })?;
            Ok(Self {
                dwrite,
                tabular,
                widths: Default::default(),
                ink: Default::default(),
                emoji: Default::default(),
                formats: Default::default(),
                family: RefCell::new(("Segoe UI Variable Text".into(), "Segoe UI Variable Display".into())),
                round: factory.cast::<ID2D1Factory>()?.CreateStrokeStyle(&cap, None)?,
            })
        }
    }
    /// Empty name: the system's own typeface.
    pub fn set_family(&self, name: &str) {
        let sys = name.is_empty() || !self.has_family(name);
        *self.family.borrow_mut() = if sys { ("Segoe UI Variable Text".into(), "Segoe UI Variable Display".into()) } else { (name.into(), name.into()) };
        self.formats.borrow_mut().clear();
        self.widths.borrow_mut().clear();
        self.emoji.borrow_mut().clear();
    }
    /// Every size of type keeps 16 KB for its three dots. The bar needs a few, the panels dozens.
    pub(crate) fn trim(&self) {
        self.formats.take();
    }
    pub fn has_family(&self, name: &str) -> bool {
        unsafe {
            let mut c = None;
            let (mut i, mut ok) = (0, BOOL(0));
            self.dwrite.GetSystemFontCollection(&mut c, false).is_ok() && c.is_some_and(|c: IDWriteFontCollection| c.FindFamilyName(&HSTRING::from(name), &mut i, &mut ok).is_ok()) && ok.as_bool()
        }
    }
    fn format(&self, size: f32, weight: u16, align: Align, wrap: bool, icon: bool) -> Result<IDWriteTextFormat> {
        let key = ((size * 100.0) as u32, weight, align, wrap, icon);
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        unsafe {
            let fam = self.family.borrow();
            let name = if icon {
                HSTRING::from(if self.has_family(ICONS) { ICONS } else { ICONS_FALLBACK })
            } else if size >= 18.0 {
                fam.1.clone()
            } else {
                fam.0.clone()
            };
            let f = self.dwrite.CreateTextFormat(&name, None, DWRITE_FONT_WEIGHT(weight as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
            f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            f.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER })?;
            f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            if !icon {
                let dots = self.dwrite.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
            }
            self.formats.borrow_mut().insert(key, f.clone());
            Ok(f)
        }
    }
    fn layout(&self, text: &str, size: f32, weight: u16, wrap: Option<f32>) -> Result<IDWriteTextLayout> {
        unsafe {
            let f = self.format(size, weight, Align::Left, wrap.is_some(), false)?;
            let l = self.dwrite.CreateTextLayout(&text.encode_utf16().collect::<Vec<_>>(), &f, wrap.unwrap_or(1e5), 1e5)?;
            l.SetTypography(&self.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: u32::MAX })?;
            Ok(l)
        }
    }
    /// Width and height of one line, or of a wrapped paragraph.
    pub fn measure(&self, text: &str, size: f32, weight: u16, wrap: Option<f32>) -> (f32, f32) {
        let key = (text.to_string(), (size * 100.0) as u32, weight);
        if let Some(m) = self.widths.borrow().get(&key).filter(|_| wrap.is_none()) {
            return *m;
        }
        let mut m = DWRITE_TEXT_METRICS::default();
        let Ok(()) = self.layout(text, size, weight, wrap).and_then(|l| unsafe { l.GetMetrics(&mut m) }) else { return (0.0, 0.0) };
        let out = (m.widthIncludingTrailingWhitespace, m.height);
        if wrap.is_none() {
            let mut w = self.widths.borrow_mut();
            if w.len() > 2000 {
                w.clear();
            }
            w.insert(key, out);
        }
        out
    }
    /// The visible edges of one centred glyph, measured once in ems. A level must
    /// keep the same origin as the full gauge, even when some of its ink is gone.
    fn icon_offset(&self, glyph: char) -> (f32, f32) {
        let full = match glyph {
            '\u{E992}'..='\u{E995}' | '\u{E74F}' => '\u{E995}',
            '\u{EB5E}' | '\u{E872}'..='\u{E874}' => '\u{E701}',
            // Anchor the battery case, excluding the bolt above its left corner.
            '\u{E850}'..='\u{E862}' | '\u{E83E}' | '\u{EA93}' => '\u{E83F}',
            _ => glyph,
        };
        *self.ink.borrow_mut().entry(full).or_insert_with(|| {
            const EM: f32 = 200.0;
            let measure = || unsafe {
                let f = self.format(EM, 400, Align::Center, false, true)?;
                let l = self.dwrite.CreateTextLayout(full.encode_utf16(&mut [0; 2]), &f, EM, EM)?;
                l.GetOverhangMetrics()
            };
            measure().map(|m| ((m.left - m.right) / (2.0 * EM), (m.top - m.bottom) / (2.0 * EM))).unwrap_or_default()
        })
    }
    /// Which character is at `x`.
    pub fn char_at(&self, text: &str, size: f32, weight: u16, x: f32) -> usize {
        unsafe {
            let (mut trail, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
            let Ok(l) = self.layout(text, size, weight, None) else { return 0 };
            if l.HitTestPoint(x, 1.0, &mut trail, &mut inside, &mut m).is_err() {
                return 0;
            }
            let u16s = m.textPosition as usize + if trail.as_bool() { m.length as usize } else { 0 };
            let mut n = 0;
            text.chars()
                .take_while(|c| {
                    n += c.len_utf16();
                    n <= u16s
                })
                .count()
        }
    }
}

/// What was made of a picture to paint it: its copy on a graphics device, with the generation of that, and the sizes it was
/// asked for. It goes when the device rests.
#[derive(Default)]
pub(crate) struct Made {
    gpu: Option<(u64, ID2D1Bitmap1)>,
    sizes: Vec<((Side, Side), Rc<Bitmap>)>,
}

/// An image in main memory; uploaded once per device.
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    px: Px,
    accent: OnceCell<Option<Color>>,
    corners: OnceCell<bool>,
    made: Rc<RefCell<Made>>,
}
/// Premultiplied BGRA.
enum Px {
    Plain(Vec<u8>),
    Packed(Box<[u8]>),
}

impl Bitmap {
    pub fn new(w: u32, h: u32, bgra: Vec<u8>) -> Rc<Bitmap> {
        assert_eq!(bgra.len(), (w * h * 4) as usize);
        Self::of(w, h, Px::Plain(bgra))
    }
    /// One that stays for long and is rarely painted: a third of the memory, for some 15 millionths of a second each time
    /// its pixels are needed.
    pub fn kept(w: u32, h: u32, bgra: Vec<u8>) -> Rc<Bitmap> {
        // shortcut: large ones stay as they are, packing them takes milliseconds; do it on another thread once many stay.
        match (w * h <= 128 * 128).then(|| pack::pack(&bgra)).flatten() {
            Some(b) => Self::of(w, h, Px::Packed(b)),
            None => Self::new(w, h, bgra),
        }
    }
    fn of(w: u32, h: u32, px: Px) -> Rc<Bitmap> {
        Rc::new(Bitmap { w, h, px, accent: OnceCell::new(), corners: OnceCell::new(), made: Rc::default() })
    }
    fn bgra(&self) -> Cow<'_, [u8]> {
        match &self.px {
            Px::Plain(b) => b.into(),
            Px::Packed(b) => pack::unpack(b, (self.w * self.h * 4) as usize).into(),
        }
    }
    /// Sample inside the corners so a small transparent rim or a shadow does not decide the shape.
    pub fn fills_corners(&self) -> bool {
        *self.corners.get_or_init(|| {
            let (w, h) = (self.w as usize, self.h as usize);
            if w == 0 || h == 0 || w.abs_diff(h) > w.max(h) / 10 {
                return false;
            }
            let px = self.bgra();
            let (x, y) = (w / 10, h / 10);
            [y, h - 1 - y].into_iter().all(|row| [x, w - 1 - x].into_iter().all(|col| px[4 * (row * w + col) + 3] >= 192))
        })
    }
    pub fn accent(&self) -> Option<Color> {
        *self.accent.get_or_init(|| {
            let rgba: Vec<_> = self.bgra().as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
            smooth_shapes::color::accent(&rgba)
        })
    }
}

pub struct Painter<'a> {
    dc: &'a ID2D1DeviceContext,
    gfx: &'a Gfx,
    base: Matrix3x2,
    pub scale: f32,
    pub size: (f32, f32),
    /// What can be seen of the area; anything outside is not worth drawing.
    seen: Rect,
    clips: Vec<Rect>,
}

fn c(v: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: v.r, g: v.g, b: v.b, a: v.a }
}
fn r(v: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: v.x, top: v.y, right: v.right(), bottom: v.bottom() }
}
fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

impl<'a> Painter<'a> {
    pub(crate) fn new(dc: &'a ID2D1DeviceContext, gfx: &'a Gfx, base: Matrix3x2, scale: f32, size: (f32, f32)) -> Self {
        unsafe {
            dc.SetTransform(&base);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
        Self { dc, gfx, base, scale, size, seen: rect(0.0, 0.0, size.0, size.1), clips: vec![] }
    }
    pub fn shared(&self) -> &'a Shared {
        &self.gfx.shared
    }
    pub fn area(&self) -> Rect {
        rect(0.0, 0.0, self.size.0, self.size.1)
    }
    /// Whether any of `a` shows.
    pub fn sees(&self, a: Rect) -> bool {
        a.x < self.seen.right() && a.right() > self.seen.x && a.y < self.seen.bottom() && a.bottom() > self.seen.y
    }
    fn brush(&self, col: Color) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.dc.CreateSolidColorBrush(&c(col), None).ok() }
    }
    fn gradient(&self, stops: &[(f32, Color)], a: (f32, f32), b: (f32, f32)) -> Option<ID2D1LinearGradientBrush> {
        unsafe {
            let s: Vec<_> = stops.iter().map(|s| D2D1_GRADIENT_STOP { position: s.0, color: c(s.1) }).collect();
            let col = self.dc.cast::<ID2D1RenderTarget>().ok()?.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            self.dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v2(a.0, a.1), endPoint: v2(b.0, b.1) }, None, &col).ok()
        }
    }
    pub fn fill(&self, a: Rect, radius: f32, col: Color) {
        if col.a <= 0.0 || a.w <= 0.0 || a.h <= 0.0 || !self.sees(a) {
            return;
        }
        let q = radius.min(a.w / 2.0).min(a.h / 2.0);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
    }
    pub fn fill_gradient(&self, a: Rect, radius: f32, stops: &[(f32, Color)], horizontal: bool) {
        let q = radius.min(a.w / 2.0).min(a.h / 2.0);
        let end = if horizontal { (a.right(), a.y) } else { (a.x, a.bottom()) };
        if let Some(b) = self.gradient(stops, (a.x, a.y), end) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
    }
    pub fn stroke(&self, a: Rect, radius: f32, width: f32, col: Color) {
        let a = a.inset(width / 2.0, width / 2.0);
        let q = (radius - width / 2.0).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b, width, None) }
        }
    }
    pub fn hatch(&mut self, a: Rect, col: Color) {
        let Some(b) = self.brush(col) else { return };
        self.clip(a);
        let mut x = a.x - a.h / 2.0;
        while x < a.right() {
            unsafe { self.dc.DrawLine(v2(x, a.bottom()), v2(x + a.h / 2.0, a.y), &b, 3.0, None) }
            x += 9.0;
        }
        self.unclip();
    }
    pub fn circle(&self, x: f32, y: f32, radius: f32, col: Color) {
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.FillEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: radius, radiusY: radius }, &b) }
        }
    }
    fn path(&self, build: impl FnOnce(&ID2D1GeometrySink)) -> Option<ID2D1PathGeometry1> {
        unsafe {
            let g = self.gfx.factory.CreatePathGeometry().ok()?;
            let s = g.Open().ok()?;
            build(&s);
            s.Close().ok()?;
            Some(g)
        }
    }
    /// An arc from twelve o'clock, clockwise; `from` and `to` in 0..=1.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&self, x: f32, y: f32, radius: f32, width: f32, from: f32, to: f32, col: Color) {
        let len = (to - from).clamp(0.0, 1.0);
        if len <= 0.002 {
            return;
        }
        if len >= 0.999 {
            if let Some(b) = self.brush(col) {
                unsafe { self.dc.DrawEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: radius, radiusY: radius }, &b, width, None) }
            }
            return;
        }
        let at = |t: f32| {
            let (s, c) = (t * std::f32::consts::TAU).sin_cos();
            v2(x + radius * s, y - radius * c)
        };
        let g = self.path(|s| unsafe {
            s.BeginFigure(at(from), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: at(from + len),
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if len > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn ring(&self, x: f32, y: f32, radius: f32, width: f32, value: f32, col: Color, track: Color) {
        self.arc(x, y, radius, width, 0.0, 1.0, track);
        self.arc(x, y, radius, width, 0.0, value.clamp(0.0, 1.0), col);
    }
    /// A smooth line through `values` (0..=1, left to right), optionally with a soft fill below.
    pub fn chart(&self, a: Rect, values: &[f32], width: f32, col: Color, fill: bool) {
        if values.len() < 2 {
            return;
        }
        let step = a.w / (values.len() - 1) as f32;
        let p = |i: usize| (a.x + i as f32 * step, a.bottom() - values[i].clamp(0.0, 1.0) * a.h);
        let curve = |s: &ID2D1GeometrySink| unsafe {
            for i in 1..values.len() {
                let (p0, p1) = (p(i - 1), p(i));
                let mx = (p0.0 + p1.0) / 2.0;
                s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v2(mx, p0.1), point2: v2(mx, p1.1), point3: v2(p1.0, p1.1) });
            }
        };
        if fill {
            let g = self.path(|s| unsafe {
                s.BeginFigure(v2(a.x, a.bottom()), D2D1_FIGURE_BEGIN_FILLED);
                s.AddLine(v2(p(0).0, p(0).1));
                curve(s);
                s.AddLine(v2(a.right(), a.bottom()));
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
            });
            if let (Some(g), Some(b)) = (g, self.gradient(&[(0.0, col.alpha(col.a * 0.35)), (1.0, col.alpha(0.0))], (a.x, a.y), (a.x, a.bottom()))) {
                unsafe { self.dc.FillGeometry(&g, &b, None) }
            }
        }
        let g = self.path(|s| unsafe {
            s.BeginFigure(v2(p(0).0, p(0).1), D2D1_FIGURE_BEGIN_HOLLOW);
            curve(s);
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    /// One line, vertically centred in `a`, ending with an ellipsis when it does not fit.
    pub fn text(&self, s: &str, a: Rect, t: TextStyle) {
        if s.is_empty() || a.w <= 0.0 || !self.sees(a) {
            return;
        }
        let Some(b) = self.brush(t.color) else { return };
        unsafe {
            let sh = &self.gfx.shared;
            let Ok(f) = sh.format(t.size, t.weight, t.align, t.wrap, false) else { return };
            let utf: Vec<u16> = s.encode_utf16().collect();
            let Ok(l) = sh.dwrite.CreateTextLayout(&utf, &f, a.w, a.h) else { return };
            let _ = l.SetTypography(&sh.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: utf.len() as u32 });
            // The line leaves more room above the letters than below, so letters sat lower than
            // the icons beside them. Capitals belong in the middle.
            self.dc.DrawTextLayout(v2(a.x, a.y - t.size * 0.064), &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
    }
    /// Colour glyphs can have hundreds of paths. Keep the small finished picture, on whole pixels.
    pub fn emoji(&self, s: &'static str, a: Rect, t: TextStyle) {
        if !self.sees(a) {
            return;
        }
        let k = self.scale;
        let (w, h) = ((a.w * k).ceil(), (a.h * k).ceil());
        // Half a MiB of pixels at most, even across screens at different scales.
        const LIMIT: u32 = 128 * 1024;
        let pixels = (w * h) as u32;
        if pixels > LIMIT {
            return self.text(s, a, t);
        }
        // Put the finished glyph on whole pixels. Every forecast column can share it.
        let at = rect(0., 0., a.w, a.h);
        let key = (s, t, k, at);
        let mut cache = self.gfx.shared.emoji.borrow_mut();
        let picture = if let Some((_, b)) = cache.iter().find(|e| e.0 == key) {
            b
        } else {
            let Ok(b) = self.gfx.offscreen(w as u32, h as u32, k, |p| p.text(s, at, t)) else { return self.text(s, a, t) };
            let mut used = pixels + cache.iter().map(|e| e.1.w * e.1.h).sum::<u32>();
            while cache.len() >= 32 || used > LIMIT {
                let b = cache.remove(0).1;
                used -= b.w * b.h;
            }
            cache.push((key, Bitmap::new(w as u32, h as u32, b)));
            &cache.last().unwrap().1
        };
        let Some(bitmap) = self.upload(picture) else { return };
        let to = self.snap(rect(a.x, a.y, w / k, h / k));
        unsafe { self.dc.DrawBitmap(&bitmap, Some(&r(to)), 1., D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None) }
    }
    pub fn measure(&self, s: &str, size: f32, weight: u16) -> f32 {
        self.gfx.shared.measure(s, size, weight, None).0
    }
    /// How high the text gets when it is broken into lines of this width.
    pub fn height(&self, s: &str, size: f32, weight: u16, w: f32) -> f32 {
        self.gfx.shared.measure(s, size, weight, Some(w)).1
    }
    /// A glyph from the system icon font, centred in `a`.
    pub fn icon(&self, glyph: char, a: Rect, size: f32, col: Color) {
        if !self.sees(a) {
            return;
        }
        let Some(b) = self.brush(col) else { return };
        unsafe {
            let Ok(f) = self.gfx.shared.format(size, 400, Align::Center, false, true) else { return };
            let mut buf = [0u16; 2];
            let (dx, dy) = self.gfx.shared.icon_offset(glyph);
            let grow = a.inset(-size, -size).offset(dx * size, dy * size);
            self.dc.DrawText(glyph.encode_utf16(&mut buf), &f, &r(grow), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
    fn upload(&self, b: &Bitmap) -> Option<ID2D1Bitmap1> {
        let gen = self.gfx.device_id();
        if let Some((_, x)) = b.made.borrow().gpu.as_ref().filter(|x| x.0 == gen) {
            return Some(x.clone());
        }
        let made = unsafe {
            self.dc.CreateBitmap(
                D2D_SIZE_U { width: b.w, height: b.h },
                Some(b.bgra().as_ptr() as _),
                b.w * 4,
                &D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                },
            )
        }
        .ok()?;
        b.made.borrow_mut().gpu = Some((gen, made.clone()));
        self.gfx.lend(&b.made);
        Some(made)
    }
    /// `b` in other pixels. The last few are kept, because the same places ask again and again.
    fn sized(&self, b: &Bitmap, x: Side, y: Side) -> Rc<Bitmap> {
        let mut made = b.made.borrow_mut();
        if let Some((_, b)) = made.sizes.iter().find(|s| s.0 == (x, y)) {
            return b.clone();
        }
        let new = Bitmap::new(x.n, y.n, filter::resize(&b.bgra(), (b.w, b.h), x, y));
        if made.sizes.len() == 4 {
            made.sizes.remove(0);
        }
        made.sizes.push(((x, y), new.clone()));
        self.gfx.lend(&b.made);
        new
    }
    /// Whether `b` is brought to its size here. The large ones are left to the device that paints with every core.
    fn small(&self, b: &Bitmap) -> bool {
        self.gfx.alone() || b.w * b.h <= 128 * 128
    }
    /// `b` made `k` times as large and put at `to`, in the very pixels of the surface, as far as `a` shows it. With it comes
    /// where its first pixel goes.
    fn fitted(&self, b: &Bitmap, k: f32, to: Rect, a: Rect) -> Option<(Rc<Bitmap>, Rect)> {
        let s = self.scale;
        let side = |from: f32, end: f32, o: f32, start: f32| {
            let first = (from * s + o).floor();
            let n = ((end * s + o).ceil() - first).max(0.0) as u32;
            let at = (first - o) / s;
            (at, Side { n, k: k * s, at: (at - start) / k })
        };
        let (left, x) = side(a.x.max(self.seen.x), a.right().min(self.seen.right()), self.base.M31, to.x);
        let (top, y) = side(a.y.max(self.seen.y), a.bottom().min(self.seen.bottom()), self.base.M32, to.y);
        (x.n > 0 && y.n > 0).then(|| {
            let b = self.sized(b, x, y);
            let at = rect(left, top, b.w as f32 / s, b.h as f32 / s);
            (b, at)
        })
    }
    /// The image covering `a` (cropped, never stretched), with rounded corners.
    pub fn image(&self, b: &Bitmap, a: Rect, radius: f32, opacity: f32) {
        if !self.sees(a) {
            return;
        }
        let k = (a.w / b.w as f32).max(a.h / b.h as f32);
        let (w, h) = (b.w as f32 * k, b.h as f32 * k);
        let to = a.center(w, h);
        // At 1:1 a half-pixel margin turns alternating lines into solid grey. Keep the clip where it is.
        let same = (k * self.scale - 1.0).abs() < 1e-6;
        let (made, k, to) = if same {
            (None, k, self.snap(to))
        } else if self.small(b) {
            let Some((b, at)) = self.fitted(b, k, to, a) else { return };
            (Some(b), 1.0 / self.scale, at)
        } else {
            (None, k, to)
        };
        let exact = same || made.is_some();
        let Some(img) = self.upload(made.as_deref().unwrap_or(b)) else { return };
        let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: to.x, M32: to.y };
        unsafe {
            let how = if exact { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
            let props = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: how };
            let bp = D2D1_BRUSH_PROPERTIES { opacity, transform: m };
            if let Ok(br) = self.dc.CreateBitmapBrush(&img, Some(&props), Some(&bp)) {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: radius, radiusY: radius }, &br);
            }
        }
    }
    /// A large picture covering `a`, as far as it shows through the rounded rectangle `through`. Only that much goes to the
    /// device, and none of it is kept for the next time.
    /// Out of focus it needs no better filter than the plainest.
    pub fn image_part<'img>(&self, (w, h): (u32, u32), sharp: bool, a: Rect, through: Rect, radius: f32, crop: impl FnOnce([u32; 4]) -> Option<(u32, Cow<'img, [u8]>)>) -> bool {
        let k = (a.w / w as f32).max(a.h / h as f32);
        let to = a.center(w as f32 * k, h as f32 * k);
        // What lies just outside counts as well where it is made larger or smaller.
        let rim = 4.0 + 4.0 / (k * self.scale);
        let cut = |from: f32, end: f32, o: f32, all: u32| (((from - o) / k - rim).max(0.0) as u32, (((end - o) / k + rim).max(0.0).ceil() as u32).min(all));
        let (x, right) = cut(self.seen.x.max(through.x), self.seen.right().min(through.right()), to.x, w);
        let (y, bottom) = cut(self.seen.y.max(through.y), self.seen.bottom().min(through.bottom()), to.y, h);
        if x >= right || y >= bottom {
            return true;
        }
        let Some((pitch, pixels)) = crop([x, y, right, bottom]) else { return false };
        let Some(pitch) = pitch.checked_mul(4) else { return false };
        let row = u64::from(right - x) * 4;
        if u64::from(pitch) < row || u64::from(bottom - y - 1) * u64::from(pitch) + row > pixels.len() as u64 {
            return false;
        }
        unsafe {
            let from = pixels.as_ptr();
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let Ok(img) = self.dc.CreateBitmap(D2D_SIZE_U { width: right - x, height: bottom - y }, Some(from as _), pitch, &props) else { return false };
            let how = if sharp { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC } else { D2D1_INTERPOLATION_MODE_LINEAR };
            let props = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: how };
            let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: to.x + x as f32 * k, M32: to.y + y as f32 * k };
            if let Ok(br) = self.dc.CreateBitmapBrush(&img, Some(&props), Some(&D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: m })) {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(through), radiusX: radius, radiusY: radius }, &br);
                return true;
            }
        }
        false
    }
    /// The whole image inside `a`, keeping its shape.
    pub fn image_fit(&self, b: &Bitmap, a: Rect, opacity: f32) {
        if !self.sees(a) {
            return;
        }
        let k = (a.w / b.w as f32).min(a.h / b.h as f32);
        let to = self.snap(a.center(b.w as f32 * k, b.h as f32 * k));
        let side = |len: f32, old: u32| {
            let n = (len * self.scale).round();
            Side { n: n as u32, k: n / old as f32, at: 0.0 }
        };
        let (x, y) = (side(to.w, b.w), side(to.h, b.h));
        let same = (x.n, y.n) == (b.w, b.h);
        let made = (!same && self.small(b)).then(|| self.sized(b, x, y));
        let how = if same || made.is_some() { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
        let Some(img) = self.upload(made.as_deref().unwrap_or(b)) else { return };
        unsafe { self.dc.DrawBitmap(&img, Some(&r(to)), opacity, how, None, None) }
    }
    /// A still of a painted visual, with the same perspective as the compositor.
    pub fn projected(&self, b: &Bitmap, area: Rect, matrix: windows_numerics::Matrix4x4) {
        let Some(img) = self.upload(b) else { return };
        unsafe { self.dc.DrawBitmap(&img, Some(&r(area)), 1., D2D1_INTERPOLATION_MODE_LINEAR, None, Some(&matrix)) }
    }
    /// A small picture that must not go soft: a bigger one is shrunk to fit, a smaller one is shown
    /// in its own pixels, or in whole multiples of them, never stretched.
    pub fn image_sharp(&self, b: &Bitmap, a: Rect) {
        let (room, own) = ((a.w.min(a.h) * self.scale).round(), b.w.max(b.h).max(1) as f32);
        if own >= room {
            return self.image_fit(b, a, 1.0);
        }
        let Some(img) = self.upload(b).filter(|_| self.sees(a)) else { return };
        let k = (room / own).floor() / self.scale;
        let to = r(self.snap(a.center(b.w as f32 * k, b.h as f32 * k)));
        unsafe { self.dc.DrawBitmap(&img, Some(&to), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None) }
    }
    /// The same place on whole pixels of the screen: between two of them everything is blurred.
    fn snap(&self, a: Rect) -> Rect {
        on_pixels(a, (self.base.M31, self.base.M32), self.scale)
    }
    /// The whole image inside `a`, out of focus. `solid`: its edges stay full instead of fading out.
    pub fn image_soft(&self, b: &Bitmap, a: Rect, sigma: f32, solid: bool) {
        let k = (a.w / b.w as f32).min(a.h / b.h as f32);
        let to = a.center(b.w as f32 * k, b.h as f32 * k);
        let Some((b, at)) = self.fitted(b, k, to, to) else { return };
        let (px, more) = filter::blur(&b.bgra(), (b.w, b.h), sigma * self.scale, solid);
        let b = Bitmap::new(b.w + 2 * more, b.h + 2 * more, px);
        let rim = more as f32 / self.scale;
        if let Some(img) = self.upload(&b) {
            unsafe { self.dc.DrawBitmap(&img, Some(&r(rect(at.x - rim, at.y - rim, b.w as f32 / self.scale, b.h as f32 / self.scale))), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None) }
        }
    }
    /// Draw only inside a rounded rectangle.
    pub fn rounded(&self, a: Rect, radius: f32, draw: impl FnOnce()) {
        unsafe {
            let shape = self.gfx.factory.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: radius, radiusY: radius });
            let Some(mask) = shape.ok().and_then(|g| g.cast::<ID2D1Geometry>().ok()) else { return };
            let mut layer =
                D2D1_LAYER_PARAMETERS1 { contentBounds: r(a), maskTransform: Matrix3x2::identity(), geometricMask: std::mem::ManuallyDrop::new(Some(mask)), opacity: 1., ..Default::default() };
            self.dc.PushLayer(&layer, None);
            std::mem::ManuallyDrop::drop(&mut layer.geometricMask);
            draw();
            self.dc.PopLayer();
        }
    }
    /// A still of a compositor transform. The optional mask turns with the drawing.
    pub fn transformed(&self, matrix: Matrix3x2, mask: Option<(Rect, bool)>, draw: impl FnOnce()) {
        unsafe {
            let mask = mask.and_then(|(a, circle)| -> Option<ID2D1Geometry> {
                if circle {
                    self.gfx.factory.CreateEllipseGeometry(&D2D1_ELLIPSE { point: v2(a.cx(), a.cy()), radiusX: a.w / 2., radiusY: a.h / 2. }).ok()?.cast().ok()
                } else {
                    self.gfx.factory.CreateRectangleGeometry(&r(a)).ok()?.cast().ok()
                }
            });
            self.dc.SetTransform(&(matrix * self.base));
            let clipped = mask.is_some();
            if clipped {
                let mut layer =
                    D2D1_LAYER_PARAMETERS1 { contentBounds: r(self.area()), maskTransform: Matrix3x2::identity(), geometricMask: std::mem::ManuallyDrop::new(mask), opacity: 1., ..Default::default() };
                self.dc.PushLayer(&layer, None);
                std::mem::ManuallyDrop::drop(&mut layer.geometricMask);
            }
            draw();
            if clipped {
                self.dc.PopLayer();
            }
            self.dc.SetTransform(&self.base);
        }
    }
    /// Draw inside `r` as if it were a painter of its own.
    pub fn inner(&mut self, r: Rect, draw: impl FnOnce(&mut Painter)) {
        let base = Matrix3x2 { M31: self.base.M31 + r.x * self.scale, M32: self.base.M32 + r.y * self.scale, ..self.base };
        let mut p = Painter::new(self.dc, self.gfx, base, self.scale, (r.w, r.h));
        // Things may stick out of `r`, so only the outer limits count.
        p.seen = self.seen.offset(-r.x, -r.y);
        draw(&mut p);
        drop(p);
        unsafe { self.dc.SetTransform(&self.base) }
    }
    /// Only what is in `r`, `k` times as big around its middle.
    pub fn grown(&mut self, r: Rect, k: f32, draw: impl FnOnce(&mut Painter)) {
        let at = |o: f32, mid: f32| o + mid * (1.0 - k) * self.scale;
        let scale = self.scale * k;
        let base = Matrix3x2 { M11: scale, M22: scale, M31: at(self.base.M31, r.cx()), M32: at(self.base.M32, r.cy()), ..self.base };
        let mut p = Painter::new(self.dc, self.gfx, base, scale, self.size);
        p.clip(r);
        draw(&mut p);
        p.unclip();
        drop(p);
        unsafe { self.dc.SetTransform(&self.base) }
    }
    pub fn clip(&mut self, a: Rect) {
        unsafe { self.dc.PushAxisAlignedClip(&r(a), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) }
        self.clips.push(self.seen);
        let s = self.seen;
        let (x, y) = (s.x.max(a.x), s.y.max(a.y));
        self.seen = rect(x, y, (s.right().min(a.right()) - x).max(0.0), (s.bottom().min(a.bottom()) - y).max(0.0));
    }
    pub fn unclip(&mut self) {
        if let Some(s) = self.clips.pop() {
            self.seen = s;
            unsafe { self.dc.PopAxisAlignedClip() }
        }
    }
    /// Black pixels of a rounded, blurred box: the shadow texture.
    pub(crate) fn raw(&self, w: u32, h: u32, bgra: &[u8]) {
        if let Some(img) = self.upload(&Bitmap::new(w, h, bgra.to_vec())) {
            unsafe { self.dc.DrawBitmap(&img, Some(&r(rect(0.0, 0.0, w as f32 / self.scale, h as f32 / self.scale))), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None) }
        }
    }
}

/// `a` moved and sized to whole pixels, when its painter starts at `o` pixels and has `k` of them per unit.
fn on_pixels(a: Rect, o: (f32, f32), k: f32) -> Rect {
    let at = |v: f32, o: f32| ((v * k + o).round() - o) / k;
    let size = |v: f32| (v * k).round().max(1.0) / k;
    rect(at(a.x, o.0), at(a.y, o.1), size(a.w), size(a.h))
}

impl Drop for Painter<'_> {
    fn drop(&mut self) {
        while !self.clips.is_empty() {
            self.unclip();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn charging_bolt_does_not_move_the_battery_case() -> Result<()> {
        let fonts = Gfx::fonts()?;
        let case = fonts.icon_offset('\u{E83F}');
        for glyph in ['\u{E85A}', '\u{E83E}', '\u{EA93}'] {
            assert_eq!(fonts.icon_offset(glyph), case);
        }
        Ok(())
    }
    #[test]
    fn screenshot_at_125_percent() -> Result<()> {
        use windows::Win32::System::WinRT::*;
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            let _queue =
                CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
            let gfx = Gfx::new()?;
            let b = Bitmap::new(450, 250, [0, 0, 0, 255, 255, 255, 255, 255].repeat(225 * 250));
            let out = gfx.offscreen(480, 280, 1.25, |p| p.image(&b, rect(10., 10., 360., 200.), 18., 1.))?;
            let row = &out.as_chunks::<4>().0[480 * 100 + 100..][..100];
            assert!(row.windows(2).all(|p| p[0][0].abs_diff(p[1][0]) > 250));
            Ok(())
        }
    }
    #[test]
    fn pictures_lie_on_whole_pixels() {
        for (x, o, k) in [(10.3, 0.0, 1.25), (7.0, 3.75, 1.5), (0.4, 11.2, 1.0)] {
            let r = on_pixels(rect(x, x, 16.0, 12.8), (o, o), k);
            for v in [r.x * k + o, r.y * k + o, r.w * k, r.h * k] {
                assert!((v - v.round()).abs() < 1e-3, "{v}");
            }
            assert!((r.x - x).abs() * k < 0.51);
        }
    }
}
