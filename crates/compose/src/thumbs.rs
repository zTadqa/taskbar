//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
use smooth_motion::{Animated, Spring};
use smooth_shapes::{rect, Rect};
use std::ffi::c_void;
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongW, GetWindowRect, IsIconic, IsZoomed, GWL_STYLE, WS_THICKFRAME};
use windows_numerics::Matrix3x2;

#[cfg(test)]
mod compare;
mod stack;
pub use stack::{Screen, Source, Stack};

type Shared = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

/// Not in the documentation, but what the system's own window switcher is made of. Without it
/// the pictures still work, only their corners are square.
pub(crate) fn shared() -> Option<Shared> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll")).ok()?, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Shared>(f))
    }
}

struct Tree {
    dev: IDCompositionDesktopDevice,
    host: IDCompositionVisual2,
    target: IDCompositionTarget,
}

pub struct Thumbs {
    win: HWND,
    tree: Option<Tree>,
    shown: Vec<Pic>,
    /// The tile that stands out, in pixels of our window, and how much it has grown.
    raised: Option<(Rect, f32)>,
}

/// How much is left of the pictures that are not chosen.
pub const DIM: f32 = 0.72;

struct Pic {
    source: isize,
    /// The place it was given, and the visual that fills it.
    at: Rect,
    fills: Rect,
    k: f32,
    id: isize,
    /// Only with rounded corners.
    page: Option<IDCompositionVisual2>,
    /// Around the page: it grows with its tile and pales beside another.
    stage: Option<(IDCompositionVisual3, IDCompositionScaleTransform)>,
    pivot: Rect,
    size: Animated,
    light: Animated,
}

impl Thumbs {
    pub fn new(win: isize) -> Thumbs {
        Thumbs { win: HWND(win as _), tree: None, shown: vec![], raised: None }
    }
    fn tree(&mut self) -> Option<&Tree> {
        if self.tree.is_none() {
            self.tree = unsafe {
                (|| -> Result<Tree> {
                    let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
                    let target = dev.CreateTargetForHwnd(self.win, true)?;
                    let host = dev.CreateVisual()?;
                    target.SetRoot(&host)?;
                    Ok(Tree { dev, host, target })
                })()
                .ok()
            };
        }
        self.tree.as_ref()
    }
    pub fn showing(&self, list: &[(isize, Rect)]) -> bool {
        self.shown.len() == list.len() && self.shown.iter().zip(list).all(|(a, b)| a.source == b.0 && a.at == b.1)
    }
    /// Show exactly these windows at these places, in pixels of our window. Each fills its place.
    /// `radius`: of the upper corners and of the lower ones, which are square above a caption.
    pub fn show(&mut self, list: &[(isize, Rect)], radius: (f32, f32)) {
        if self.showing(list) {
            return;
        }
        self.replace(list, radius);
        self.commit();
    }
    fn replace(&mut self, list: &[(isize, Rect)], radius: (f32, f32)) {
        let mut old = std::mem::take(&mut self.shown);
        for (source, at) in list {
            // Starting over makes it blink, so one that has only moved is moved. Rounding to whole
            // pixels may have changed its size by one.
            let same = |p: &Pic| p.source == *source && (p.at.w - at.w).abs() < 1.5 && (p.at.h - at.h).abs() < 1.5;
            let pic = match old.iter().position(same) {
                Some(i) => Some(old.remove(i).moved(*at)),
                None => self.add(*source, *at, radius),
            };
            self.shown.extend(pic);
        }
        for p in old {
            self.drop_pic(p);
        }
        self.settle(None);
    }
    /// Let the picture in this tile grow with it, and the others pale.
    pub fn raise(&mut self, tile: Option<(Rect, f32)>, on: Option<Spring>) {
        if self.shown.is_empty() {
            self.raised = tile;
            return;
        }
        let now = Instant::now();
        if self.raised != tile || on.is_none() && self.shown.iter().any(|p| !p.size.settled(now) || !p.light.settled(now)) {
            self.raised = tile;
            self.settle(on);
            self.commit();
        }
    }
    fn settle(&mut self, on: Option<Spring>) {
        let (Some(t), now) = (&self.tree, Instant::now()) else { return };
        for p in &mut self.shown {
            let Some((stage, by)) = &p.stage else { continue };
            let tile = self.raised.filter(|r| r.0.contains(p.at.cx(), p.at.cy()));
            let (size, light) = (tile.map_or(1.0, |r| r.1), if tile.is_some() || self.raised.is_none() { 1.0 } else { DIM });
            unsafe {
                if let Some((r, _)) = tile {
                    p.pivot = r;
                    let _ = by.SetCenterX2(r.cx()).and_then(|_| by.SetCenterY2(r.cy()));
                }
                let _ = send(&t.dev, &mut p.size, now, size, on, |a| by.SetScaleX(a).and_then(|_| by.SetScaleY(a)), |v| by.SetScaleX2(v).and_then(|_| by.SetScaleY2(v)));
                // Light must not swing past full.
                let calm = on.map(|s| Spring::new(s.omega, 1.0));
                let _ = send(&t.dev, &mut p.light, now, light, calm, |a| stage.SetOpacity(a), |v| stage.SetOpacity2(v));
            }
        }
    }
    fn commit(&self) {
        if let Some(t) = &self.tree {
            unsafe {
                let _ = t.dev.Commit();
            }
        }
    }
    pub fn clear(&mut self) {
        if self.shown.is_empty() {
            return;
        }
        for p in std::mem::take(&mut self.shown) {
            self.drop_pic(p);
        }
        self.commit();
    }
    fn drop_pic(&self, p: Pic) {
        unsafe {
            let _ = DwmUnregisterThumbnail(p.id);
            if let (Some((v, _)), Some(t)) = (p.stage, &self.tree) {
                let _ = t.host.RemoveVisual(&v);
            }
        }
    }
    fn add(&mut self, src: isize, at: Rect, radius: (f32, f32)) -> Option<Pic> {
        let win = self.win;
        let source = HWND(src as _);
        unsafe {
            let Shape { window, frame, border, round } = Shape::of(win, source);
            let cut = |part: Rect| RECT { left: part.x.floor() as i32, top: part.y as i32, right: part.right().ceil() as i32, bottom: part.bottom().ceil() as i32 };
            let size = SIZE { cx: window.right - window.left, cy: window.bottom - window.top };
            if let (Some(f), Some(t), true) = (shared(), self.tree(), size.cx > 0 && size.cy > 0) {
                // A shared visual, unlike the plain thumbnail, includes invisible resize
                // edges even when DwmQueryThumbnailSourceSize leaves them out (see veil).
                let (q, k, part) = picture(size, window, frame, border, round, at);
                // DWM filters a reduction. Shrinking a full-size shared visual loses fine lines.
                let (from, to, q, k, clip) = if k < 1.0 {
                    let to = RECT { left: 0, top: 0, right: at.w as i32, bottom: at.h as i32 };
                    (cut(part), to, at, 1.0, rect(0.0, 0.0, at.w, at.h))
                } else {
                    // A tiny window can need magnification and a crop narrower than a pixel.
                    let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
                    (whole, whole, q, k, part)
                };
                if let Some((v, id)) = live(f, t, win, source, from, to) {
                    if let Ok((page, stage)) = place(t, &v, q, k, clip, radius) {
                        return Some(Pic { source: src, at, fills: q, k, id, page: Some(page), stage: Some(stage), pivot: at, size: Animated::new(1.0), light: Animated::new(1.0) });
                    }
                    let _ = DwmUnregisterThumbnail(id);
                }
            }
            let plain = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(plain).unwrap_or_default();
            if size.cx <= 0 || size.cy <= 0 {
                let _ = DwmUnregisterThumbnail(plain);
                return None;
            }
            let (_, k, part) = picture(size, window, frame, border, round, at);
            if DwmUpdateThumbnailProperties(plain, &DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_RECTSOURCE, rcSource: cut(part), ..Default::default() }).is_err() {
                let _ = DwmUnregisterThumbnail(plain);
                return None;
            }
            let p = Pic { source: src, at, fills: at, k, id: plain, page: None, stage: None, pivot: at, size: Animated::new(1.0), light: Animated::new(1.0) };
            p.put();
            Some(p)
        }
    }
}

/// How large the picture is that DWM has of a window.
fn kept(win: HWND, source: HWND) -> SIZE {
    unsafe {
        let Ok(id) = DwmRegisterThumbnail(win, source) else { return SIZE::default() };
        let size = DwmQueryThumbnailSourceSize(id).unwrap_or_default();
        let _ = DwmUnregisterThumbnail(id);
        size
    }
}

/// The outline of a window. A minimised one is parked far away as a small bar, but DWM keeps its last picture.
struct Shape {
    window: RECT,
    frame: RECT,
    border: u32,
    /// How far its own rounded corners reach into the picture.
    round: f32,
}
impl Shape {
    fn of(win: HWND, source: HWND) -> Shape {
        unsafe {
            let (mut window, mut border) = (RECT::default(), 0u32);
            let _ = GetWindowRect(source, &mut window);
            let _ = DwmGetWindowAttribute(source, DWMWA_VISIBLE_FRAME_BORDER_THICKNESS, &mut border as *mut _ as _, size_of::<u32>() as u32);
            // DWM rounds what has a frame that can be sized, unless it fills the screen.
            let framed = GetWindowLongW(source, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0;
            let round = if !framed || IsZoomed(source).as_bool() { 0.0 } else { (GetDpiForWindow(source) as f32 / 12.0).ceil() };
            if IsIconic(source).as_bool() {
                let kept = kept(win, source);
                let whole = RECT { left: 0, top: 0, right: kept.cx, bottom: kept.cy };
                return Shape { window: whole, frame: whole, border, round };
            }
            let mut frame = window;
            let _ = DwmGetWindowAttribute(source, DWMWA_EXTENDED_FRAME_BOUNDS, &mut frame as *mut _ as _, size_of::<RECT>() as u32);
            Shape { window, frame, border, round }
        }
    }
}

fn live(f: Shared, t: &Tree, win: HWND, source: HWND, from: RECT, to: RECT) -> Option<(IUnknown, isize)> {
    const ENABLE_3D: u32 = 0x400_0000;
    let p = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
        rcDestination: to,
        rcSource: from,
        opacity: 255,
        fVisible: true.into(),
        ..Default::default()
    };
    let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
    unsafe {
        if f(win, source, 2, &p, t.dev.as_raw(), &mut v, &mut id).is_err() {
            return None;
        }
        if v.is_null() {
            let _ = DwmUnregisterThumbnail(id);
            return None;
        }
        Some((IUnknown::from_raw(v), id))
    }
}

/// Where the whole window goes, at what scale, and the part to show in source pixels.
fn picture(size: SIZE, window: RECT, frame: RECT, border: u32, round: f32, at: Rect) -> (Rect, f32, Rect) {
    let (w, h) = (size.cx as f32, size.cy as f32);
    let mut seen = rect(0.0, 0.0, w, h);
    // Only a picture as large as the window includes its invisible resize edges.
    if window.right - window.left == size.cx && window.bottom - window.top == size.cy {
        let (x, y) = (frame.left - window.left, frame.top - window.top);
        if x >= 0 && y >= 0 && frame.right <= window.right && frame.bottom <= window.bottom && frame.right > frame.left && frame.bottom > frame.top {
            seen = rect(x as f32, y as f32, (frame.right - frame.left) as f32, (frame.bottom - frame.top) as f32);
        }
    }
    // Leave one pixel inside the border for sampling when scaled.
    let edge = (border as f32 + 1.0).min(((seen.w.min(seen.h) - 1.0) / 2.0).floor());
    // Its own round corners would leave holes in those of the tile. Nothing is lost at the top but at the very sides.
    let side = edge.max(round.min(seen.w * 0.02));
    let foot = edge.max(round.min(seen.h * 0.02));
    let src = rect(seen.x + side, seen.y + edge, seen.w - 2.0 * side, seen.h - edge - foot);
    // Fill the tile, keeping the title bar even when the shapes differ.
    let k = (at.w / src.w).max(at.h / src.h);
    let part = rect(src.x + (src.w - at.w / k) / 2.0, src.y, at.w / k, at.h / k);
    (rect(at.x - part.x * k, at.y - part.y * k, w * k, h * k), k, part)
}

impl Pic {
    fn moved(mut self, at: Rect) -> Pic {
        self.fills = self.fills.offset(at.x - self.at.x, at.y - self.at.y);
        self.at = at;
        self.put();
        self
    }
    fn put(&self) {
        let q = self.fills;
        unsafe {
            let _ = match &self.page {
                Some(v) => v.SetTransform2(&Matrix3x2 { M11: self.k, M12: 0.0, M21: 0.0, M22: self.k, M31: q.x, M32: q.y }),
                None => {
                    let to = RECT { left: q.x as i32, top: q.y as i32, right: q.right() as i32, bottom: q.bottom() as i32 };
                    let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION, rcDestination: to, fVisible: true.into(), ..Default::default() };
                    DwmUpdateThumbnailProperties(self.id, &p)
                }
            };
        }
    }
}

/// Take a number of the tree to `to`, from where it is and as fast as it moves.
pub(crate) fn send(
    dev: &IDCompositionDesktopDevice,
    a: &mut Animated,
    now: Instant,
    to: f32,
    on: Option<Spring>,
    run: impl FnOnce(&IDCompositionAnimation) -> Result<()>,
    put: impl FnOnce(f32) -> Result<()>,
) -> Result<()> {
    if a.target() == to && (on.is_some() || a.settled(now)) {
        return Ok(());
    }
    let (x, v) = a.at(now);
    a.go(now, to, on);
    let Some(s) = on else { return put(to) };
    let (pieces, end) = s.cubics(x, v, to);
    run(&animation(dev, &pieces, end, to)?)
}

fn animation(dev: &IDCompositionDesktopDevice, pieces: &[(f32, [f32; 4])], end: f32, to: f32) -> Result<IDCompositionAnimation> {
    unsafe {
        let curve = dev.CreateAnimation()?;
        for &(t, [x, v, b, c]) in pieces {
            curve.AddCubic(t as f64, x, v, b, c)?;
        }
        curve.End(end as f64, to)?;
        Ok(curve)
    }
}

type Placed = (IDCompositionVisual2, (IDCompositionVisual3, IDCompositionScaleTransform));
fn place(t: &Tree, v: &IUnknown, at: Rect, k: f32, part: Rect, radius: (f32, f32)) -> Result<Placed> {
    unsafe {
        let v: IDCompositionVisual2 = v.cast()?;
        let clip = t.dev.CreateRectangleClip()?;
        clip.SetLeft2(part.x)?;
        clip.SetTop2(part.y)?;
        clip.SetRight2(part.right())?;
        clip.SetBottom2(part.bottom())?;
        let (q, foot) = (radius.0 / k, radius.1 / k);
        clip.SetTopLeftRadiusX2(q)?;
        clip.SetTopLeftRadiusY2(q)?;
        clip.SetTopRightRadiusX2(q)?;
        clip.SetTopRightRadiusY2(q)?;
        clip.SetBottomLeftRadiusX2(foot)?;
        clip.SetBottomLeftRadiusY2(foot)?;
        clip.SetBottomRightRadiusX2(foot)?;
        clip.SetBottomRightRadiusY2(foot)?;
        let page = t.dev.CreateVisual()?;
        page.SetTransform2(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: at.x, M32: at.y })?;
        page.SetClip(&clip)?;
        page.AddVisual(&v, false, None)?;
        let (stage, by) = (t.dev.CreateVisual()?, t.dev.CreateScaleTransform()?);
        by.SetScaleX2(1.0)?;
        by.SetScaleY2(1.0)?;
        stage.SetTransform(&by)?;
        stage.AddVisual(&page, false, None)?;
        let stage3 = stage.cast()?;
        t.host.AddVisual(&stage, false, None)?;
        Ok((page, (stage3, by)))
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.clear();
    }
}

#[test]
fn picture_fills_the_card_without_the_window_frame() {
    let window = RECT { left: -10, top: -10, right: 1930, bottom: 1135 };
    let frame = RECT { left: 0, top: 0, right: 1920, bottom: 1125 };
    for (cx, cy, edge) in [(1940, 1145, 12.0), (1920, 1125, 2.0), (96, 320, 2.0), (320, 96, 2.0), (2, 1, 0.0)] {
        for scale in [1.0, 1.25, 1.5] {
            let card = rect(17.0, 43.0, 324.0, 190.0).scale(scale);
            let (whole, k, part) = picture(SIZE { cx, cy }, window, frame, 1, 0.0, card);
            assert_eq!(part.y, edge);
            assert!(part.x >= edge - 0.001 && part.right() <= cx as f32 - edge + 0.001 && part.bottom() <= cy as f32 - edge + 0.001);
            let shown = part.scale(k).offset(whole.x, whole.y);
            assert!((shown.x - card.x).abs() < 0.001 && (shown.y - card.y).abs() < 0.001);
            assert!((shown.w - card.w).abs() < 0.001 && (shown.h - card.h).abs() < 0.001);
        }
    }
}
