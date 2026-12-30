//! During a flight use the whole shared surface, including its invisible margins. The clip
//! lives in screen pixels, outside the fit transform.
use super::*;
use smooth_motion::lift::{self, Curve, CLOSE, OPEN};
use std::time::Duration;
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow};

/// Physical desktop pixels. Nothing here goes through the shell's UI scale.
#[derive(Clone, Copy)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Source {
    pub hwnd: isize,
    pub minimized: bool,
    pub tile: Rect,
    pub rank: usize,
}

type Raised = Option<(Rect, f32)>;
// Scale, translation, four clip edges, radius and opacity.
type Pose = [f32; 9];

struct Picture(isize);
impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.0);
        }
    }
}

struct Sheet {
    _picture: Picture,
    source: isize,
    home: Pose,
    window: RECT,
    frame: RECT,
    border: u32,
    round: f32,
    /// Its picture is no larger than its tile.
    small: bool,
    layer: Layer,
    curves: Option<[Curve; 9]>,
    start: Instant,
}

struct Layer {
    visual: IDCompositionVisual3,
    scale: IDCompositionScaleTransform3D,
    place: IDCompositionTranslateTransform3D,
    clip: IDCompositionRectangleClip,
}

fn pose(bounds: Rect, scale: f32, x: f32, y: f32, radius: f32, light: f32) -> Pose {
    [scale, x, y, bounds.x, bounds.y, bounds.right(), bounds.bottom(), radius, light]
}

fn flight_curves(start: [(f32, f32); 9], to: Pose, wait: f32, end: f32) -> [Curve; 9] {
    std::array::from_fn(|i| Curve::travel(start[i], to[i], wait, end))
}

fn cloaked(h: isize) -> bool {
    let mut on = 0u32;
    unsafe { DwmGetWindowAttribute(HWND(h as _), DWMWA_CLOAKED, &mut on as *mut _ as _, size_of::<u32>() as u32).is_ok() && on != 0 }
}

/// Whether one of these, all further up, hides it. A pixel of the frame may stick out.
fn covered(r: Rect, above: &[Rect]) -> bool {
    above.iter().any(|a| a.x <= r.x + 1.0 && a.y <= r.y + 1.0 && a.right() >= r.right() - 1.0 && a.bottom() >= r.bottom() - 1.0)
}

fn home(screen: Screen, window: RECT, frame: RECT) -> Pose {
    let bounds = rect((frame.left - screen.x) as f32, (frame.top - screen.y) as f32, (frame.right - frame.left) as f32, (frame.bottom - frame.top) as f32);
    // The live window already carries DWM's own corner mask. Do not cut into it,
    // particularly on a snapped window with square corners.
    pose(bounds, 1.0, (window.left - screen.x) as f32, (window.top - screen.y) as f32, 0.0, 1.0)
}

impl Sheet {
    fn new(tree: &Tree, win: HWND, src: isize, screen: Screen, tile: Option<Rect>, shape: Option<Shape>) -> Result<Self> {
        let source = HWND(src as _);
        let dev = &tree.dev;
        let Shape { window, frame, border, round } = shape.unwrap_or_else(|| Shape::of(win, source));
        let whole = RECT { left: 0, top: 0, right: window.right - window.left, bottom: window.bottom - window.top };
        if frame.right <= frame.left || frame.bottom <= frame.top || whole.right <= 0 || whole.bottom <= 0 {
            return Err(E_INVALIDARG.into());
        }
        // The compositor reduces it once, not in every frame.
        let k = tile.map_or(1.0, |t| picture(SIZE { cx: whole.right, cy: whole.bottom }, window, frame, border, round, t).1.min(1.0));
        let to = RECT { left: 0, top: 0, right: (whole.right as f32 * k).ceil() as i32, bottom: (whole.bottom as f32 * k).ceil() as i32 };
        let (v, id) = shared().and_then(|make| live(make, tree, win, source, whole, to)).ok_or(Error::from_hresult(E_NOTIMPL))?;
        let picture = Picture(id);
        let layer = Layer::new(dev, &v.cast()?, (whole.right as f32 / to.right as f32, whole.bottom as f32 / to.bottom as f32))?;
        Ok(Self { small: tile.is_some(), _picture: picture, source: src, home: home(screen, window, frame), window, frame, border, round, layer, curves: None, start: Instant::now() })
    }
}

impl Layer {
    fn new(dev: &IDCompositionDesktopDevice, page: &IDCompositionVisual3, whole: (f32, f32)) -> Result<Self> {
        unsafe {
            let (scale, place) = (dev.CreateScaleTransform3D()?, dev.CreateTranslateTransform3D()?);
            let size = dev.CreateScaleTransform3D()?;
            size.SetScaleX2(whole.0)?;
            size.SetScaleY2(whole.1)?;
            page.SetTransform(&dev.CreateTransform3DGroup(&[Some(size.cast()?), Some(scale.cast()?), Some(place.cast()?)])?)?;
            let visual: IDCompositionVisual3 = dev.CreateVisual()?.cast()?;
            let clip = dev.CreateRectangleClip()?;
            visual.SetClip(&clip)?;
            visual.AddVisual(page, false, None)?;
            Ok(Self { visual, scale, place, clip })
        }
    }
}

impl Sheet {
    fn tile(&self, at: Rect, radius: f32, raised: Raised, growth: Option<(Rect, f32, f32)>) -> Pose {
        let (q, k, _) = picture(SIZE { cx: self.window.right - self.window.left, cy: self.window.bottom - self.window.top }, self.window, self.frame, self.border, self.round, at);
        let chosen = raised.filter(|(r, _)| r.contains(at.cx(), at.cy()));
        let (r, g, light) = growth.unwrap_or_else(|| chosen.map_or((at, 1.0, if raised.is_some() { DIM } else { 1.0 }), |(r, g)| (r, g, 1.0)));
        let grow = |a: Rect| a.offset(-r.cx(), -r.cy()).scale(g).offset(r.cx(), r.cy());
        let whole = grow(q);
        pose(grow(at), k * g, whole.x, whole.y, radius * g, light)
    }

    fn animate(&mut self, dev: &IDCompositionDesktopDevice, curves: [Curve; 9]) -> Result<()> {
        self.layer.animate(dev, &curves)?;
        self.curves = Some(curves);
        Ok(())
    }
}

impl Layer {
    fn animate(&self, dev: &IDCompositionDesktopDevice, curves: &[Curve; 9]) -> Result<()> {
        let curve = |i: usize| -> Result<IDCompositionAnimation> {
            let path = &curves[i];
            animation(dev, &path.pieces, path.end.max(0.001), path.target)
        };
        unsafe {
            // Constants are common on a turn. Set them explicitly so a reversal
            // also cancels any old animation attached to that property.
            let fixed = |i: usize| {
                let p = &curves[i];
                (p.pieces.len() == 1 && p.pieces[0].1 == [p.target, 0., 0., 0.]).then_some(p.target)
            };
            if let Some(k) = fixed(0) {
                self.scale.SetScaleX2(k)?;
                self.scale.SetScaleY2(k)?;
            } else {
                let k = curve(0)?;
                self.scale.SetScaleX(&k)?;
                self.scale.SetScaleY(&k)?;
            }
            let clip = &self.clip;
            macro_rules! channel {
                ($slot:expr, $obj:expr, $value:ident, $path:ident) => {
                    if let Some(x) = fixed($slot) {
                        $obj.$value(x)?;
                    } else {
                        $obj.$path(&curve($slot)?)?;
                    }
                };
            }
            channel!(1, self.place, SetOffsetX2, SetOffsetX);
            channel!(2, self.place, SetOffsetY2, SetOffsetY);
            channel!(3, clip, SetLeft2, SetLeft);
            channel!(4, clip, SetTop2, SetTop);
            channel!(5, clip, SetRight2, SetRight);
            channel!(6, clip, SetBottom2, SetBottom);
            if let Some(q) = fixed(7) {
                clip.SetTopLeftRadiusX2(q)?;
                clip.SetTopLeftRadiusY2(q)?;
                clip.SetTopRightRadiusX2(q)?;
                clip.SetTopRightRadiusY2(q)?;
            } else {
                let q = curve(7)?;
                clip.SetTopLeftRadiusX(&q)?;
                clip.SetTopLeftRadiusY(&q)?;
                clip.SetTopRightRadiusX(&q)?;
                clip.SetTopRightRadiusY(&q)?;
            }
            channel!(8, self.visual, SetOpacity2, SetOpacity);
        }
        Ok(())
    }
}

struct Flight {
    root: IDCompositionVisual2,
    sheets: Vec<Sheet>,
    until: Instant,
}

/// The initial order survives selection, filtering and foreground changes. Only moving
/// sheets own full-size pictures. At rest the ordinary DWM reductions take their place.
pub struct Stack {
    screen: Screen,
    order: Vec<Source>,
    tiles: Vec<(isize, Rect)>,
    raised: Raised,
    radius: f32,
    flight: Option<Flight>,
    returning: bool,
    chosen: Option<isize>,
    waiting: Option<Instant>,
    browsing: bool,
    /// When the real windows of another desktop have surely been drawn.
    drawn: Option<Instant>,
}

impl Stack {
    pub fn open(thumbs: &mut Thumbs, screen: Screen, order: Vec<Source>, raised: Raised, radius: f32) -> Result<Self> {
        let tiles = order.iter().filter(|s| s.tile.w > 0.0).map(|s| (s.hwnd, s.tile)).collect();
        let mut stack = Self { screen, order, tiles, raised, radius, flight: None, returning: false, chosen: None, waiting: None, browsing: false, drawn: None };
        stack.fly(thumbs, true)?;
        Ok(stack)
    }

    /// Commit the new pictures in place of the old desktop in one transaction.
    pub fn turn(&mut self, thumbs: &mut Thumbs, order: Vec<Source>, raised: Raised) -> Result<()> {
        self.tiles = order.iter().filter(|s| s.tile.w > 0.).map(|s| (s.hwnd, s.tile)).collect();
        self.order = order;
        self.raised = raised;
        self.returning = false;
        self.waiting = None;
        self.chosen = None;
        self.browsing = true;
        self.drawn = None;
        self.flight = None;
        self.fly(thumbs, true)
    }

    pub fn returning(&self) -> bool {
        self.returning
    }

    pub fn update(&mut self, thumbs: &mut Thumbs, tiles: &[(isize, Rect)], raised: Raised, spring: Option<Spring>) -> Result<()> {
        if !self.returning && self.tiles == tiles && self.raised == raised {
            return Ok(());
        }
        let reverse = self.returning && self.waiting.is_none();
        if reverse {
            self.browsing = false;
        }
        self.returning = false;
        self.chosen = None;
        self.waiting = None;
        self.raised = raised;
        self.tiles.clear();
        self.tiles.extend_from_slice(tiles);
        for src in &mut self.order {
            if let Some((_, tile)) = tiles.iter().find(|t| t.0 == src.hwnd) {
                src.tile = *tile;
                src.minimized = unsafe { IsIconic(HWND(src.hwnd as _)).as_bool() };
            }
        }
        if reverse {
            self.fly(thumbs, false)?;
        } else if let Some(flight) = &mut self.flight {
            // Aim only changed sheets again. Keyboard repeats never postpone the landing.
            let now = Instant::now();
            let left = flight.until.saturating_duration_since(now).as_secs_f32();
            if left < 0.016 {
                return self.land(thumbs);
            }
            let tree = thumbs.tree().ok_or(Error::from_hresult(E_FAIL))?;
            for sheet in &mut flight.sheets {
                let Some(old) = &sheet.curves else { continue };
                let elapsed = now.duration_since(sheet.start).as_secs_f32();
                let mut to = old.each_ref().map(|c| c.target);
                if let Some((_, at)) = tiles.iter().find(|t| t.0 == sheet.source) {
                    to = sheet.tile(*at, self.radius, raised, None);
                } else {
                    to[8] = 0.0;
                }
                if to != old.each_ref().map(|c| c.target) {
                    let paths = std::array::from_fn(|i| old[i].retarget(elapsed, to[i]));
                    sheet.animate(&tree.dev, paths)?;
                    sheet.start = now;
                }
            }
            unsafe { tree.dev.Commit()? };
        } else {
            thumbs.show(tiles, (self.radius, 0.0));
            thumbs.raise(raised, spring);
        }
        Ok(())
    }

    pub fn previewing(&self) -> bool {
        self.browsing && !self.returning
    }

    /// Opening the current desktop requires no Explorer handoff, even after browsing.
    pub fn cancel(&mut self, thumbs: &mut Thumbs) -> Result<()> {
        self.browsing = false;
        self.close(thumbs, None)
    }

    pub fn close(&mut self, thumbs: &mut Thumbs, chosen: Option<isize>) -> Result<()> {
        self.returning = true;
        self.chosen = chosen;
        // ShowWindowAsync may still be restoring a minimised window. Do not register
        // a picture of its parking place at -32000, or let it block input.
        if chosen.is_some_and(|h| unsafe { IsIconic(HWND(h as _)).as_bool() }) {
            self.waiting = Some(Instant::now() + Duration::from_millis(450));
            return Ok(());
        }
        self.fly(thumbs, false)
    }

    fn fly(&mut self, thumbs: &mut Thumbs, first: bool) -> Result<()> {
        let win = thumbs.win;
        let tree = thumbs.tree().ok_or(Error::from_hresult(E_FAIL))?;
        let mut flight = match self.flight.take() {
            Some(f) => f,
            None => Flight { root: unsafe { tree.dev.CreateVisual()? }, sheets: vec![], until: Instant::now() },
        };
        // Every full-size picture on its way costs the compositor a screenful in each frame. What lies
        // wholly behind another window would only be seen in passing, so it stays with its tile.
        let turn = first && self.browsing;
        let (mut seen, mut behind) = (vec![], vec![]);
        // Query each window at most once per flight. A parked window needs no coverage test.
        let mut shapes: Vec<_> = self.order.iter().map(|_| None).collect();
        let top = self.order.iter().position(|s| self.chosen == Some(s.hwnd));
        for i in top.into_iter().chain((0..self.order.len()).filter(|i| Some(*i) != top)) {
            let s = &self.order[i];
            if turn || s.minimized && Some(i) != top {
                behind.push(s.hwnd);
                continue;
            }
            let shape = Shape::of(win, HWND(s.hwnd as _));
            let f = shape.frame;
            shapes[i] = Some(shape);
            let r = rect(f.left as f32, f.top as f32, (f.right - f.left) as f32, (f.bottom - f.top) as f32);
            if covered(r, &seen) {
                behind.push(s.hwnd);
            } else {
                seen.push(r);
            }
        }
        for (src, shape) in self.order.iter().zip(shapes) {
            let previous = flight.sheets.iter().position(|s| s.source == src.hwnd);
            let small = behind.contains(&src.hwnd) && src.tile.w > 0.;
            let restored = self.chosen == Some(src.hwnd) && src.minimized;
            if let Some(i) = previous {
                if !restored && (!flight.sheets[i].small || small) {
                    continue;
                }
            }
            if src.minimized && src.tile.w <= 0.0 || unsafe { !IsWindow(Some(HWND(src.hwnd as _))).as_bool() } {
                continue;
            }
            // A quick click may promote a preview while it is still rising. The transform
            // and clip use screen pixels at either resolution. Keep their original clock.
            if let Ok(mut sheet) = Sheet::new(tree, win, src.hwnd, self.screen, small.then_some(src.tile), shape) {
                if let Some(i) = previous {
                    let old = &mut flight.sheets[i];
                    sheet.curves = old.curves.take();
                    sheet.start = old.start;
                    *old = sheet;
                } else {
                    flight.sheets.push(sheet);
                }
            } else if let Some(i) = previous.filter(|_| restored) {
                // Do not retain the parking coordinates of a minimised window.
                flight.sheets.remove(i);
            }
        }
        if flight.sheets.is_empty() && !self.order.is_empty() && !self.browsing {
            return Err(E_FAIL.into());
        }
        let dev = tree.dev.clone();
        let target = tree.target.clone();
        let now = Instant::now();
        let mut duration = if self.returning {
            CLOSE
        } else if turn {
            lift::RISE
        } else {
            OPEN
        };
        unsafe { flight.root.RemoveAllVisuals()? };
        // With no reference visual, TRUE puts the next sheet behind all its siblings.
        for sheet in &mut flight.sheets {
            let src = self.order.iter().find(|s| s.hwnd == sheet.source).unwrap();
            let chosen = self.chosen == Some(src.hwnd);
            unsafe { flight.root.AddVisual(&sheet.layer.visual, !chosen, None)? };
            let pic = thumbs.shown.iter().find(|p| p.source == src.hwnd);
            let growth = pic.map(|p| (p.pivot, p.size.value(now), p.light.value(now)));
            let mut tile = if src.tile.w > 0.0 { sheet.tile(src.tile, self.radius, self.raised, growth) } else { sheet.home };
            if !self.tiles.iter().any(|t| t.0 == src.hwnd) {
                tile[8] = 0.0;
            }
            let mut home = sheet.home;
            let still = behind.contains(&src.hwnd);
            if still {
                home = tile;
                home[8] = 0.0;
            }
            if turn || src.minimized && !chosen {
                home = tile;
                home[8] = 0.0;
                // It has no place on the screen, so it comes up with its tile.
                for i in [2, 4, 6] {
                    home[i] += self.screen.scale * if turn { lift::RISE_PX } else { 14.0 };
                }
            }
            let (from, to) = if self.returning { (tile, home) } else { (home, tile) };
            // A selection spring may still be running when Enter arrives. Its speed
            // contributes to the clip as well as to the picture inside.
            let mut velocity = [0.0; 9];
            if let Some(p) = pic.filter(|_| self.returning) {
                let (scale, speed) = p.size.at(now);
                let (x, y) = p.pivot.center_point();
                let pivot = [0.0, x, y, x, y, x, y, 0.0];
                for i in 0..pivot.len() {
                    velocity[i] = (from[i] - pivot[i]) * speed / scale;
                }
                velocity[8] = p.light.at(now).1;
            }
            let elapsed = now.saturating_duration_since(sheet.start).as_secs_f32();
            let (wait, end) = if turn {
                let wait = lift::stagger(src.rank);
                (wait, wait + lift::RISE)
            } else {
                (
                    if first && src.minimized {
                        0.06
                    } else if first && still {
                        0.08
                    } else {
                        0.
                    },
                    duration,
                )
            };
            duration = duration.max(end);
            let start = std::array::from_fn(|i| sheet.curves.as_ref().map_or((from[i], velocity[i]), |c| c[i].at(elapsed)));
            sheet.animate(&dev, flight_curves(start, to, wait, end))?;
        }
        unsafe {
            target.SetRoot(&flight.root)?;
            dev.Commit()?;
        }
        let start = Instant::now();
        for sheet in &mut flight.sheets {
            sheet.start = start;
        }
        flight.until = start + Duration::from_secs_f32(duration);
        self.flight = Some(flight);
        thumbs.clear();
        Ok(())
    }

    fn land(&mut self, thumbs: &mut Thumbs) -> Result<()> {
        thumbs.raised = self.raised;
        thumbs.replace(&self.tiles, (self.radius, 0.0));
        // Swap whole subtrees in one transaction, then release the full-size registrations.
        thumbs.restore_tree()?;
        self.flight = None;
        Ok(())
    }

    /// Only landing and a slow foreground handoff need a wake-up, never a frame timer.
    pub fn tick(&mut self, thumbs: &mut Thumbs, now: Instant) -> Result<Option<Instant>> {
        let retry = now + Duration::from_millis(16);
        if let Some(limit) = self.waiting {
            if self.chosen.is_some_and(|h| unsafe { IsIconic(HWND(h as _)).as_bool() }) {
                if now < limit {
                    return Ok(Some(retry));
                }
                return Err(E_FAIL.into());
            }
            self.waiting = None;
            self.fly(thumbs, false)?;
        }
        let Some(f) = &self.flight else { return Ok(None) };
        if now < f.until {
            return Ok(Some(f.until));
        }
        if self.returning {
            // Windows shows the windows of another desktop a good while after it has gone there.
            if self.browsing && now < f.until + Duration::from_millis(450) {
                if self.order.iter().any(|s| !s.minimized && cloaked(s.hwnd)) {
                    self.drawn = None;
                    return Ok(Some(retry));
                }
                if now < *self.drawn.get_or_insert(now + Duration::from_millis(50)) {
                    return Ok(Some(retry));
                }
            }
            if let Some(h) = self.chosen {
                use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetLastActivePopup};
                let h = HWND(h as _);
                let up = unsafe { !IsWindow(Some(h)).as_bool() || (!IsIconic(h).as_bool() && [h, GetLastActivePopup(h)].contains(&GetForegroundWindow())) };
                if !up && now < f.until + Duration::from_millis(450) {
                    return Ok(Some(retry));
                }
            }
        } else {
            self.land(thumbs)?;
        }
        Ok(None)
    }
}

impl Thumbs {
    pub fn restore_tree(&mut self) -> Result<()> {
        if let Some(t) = &self.tree {
            unsafe {
                t.target.SetRoot(&t.host)?;
                t.dev.Commit()?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_window_wholly_behind_another_stays_with_its_tile() {
        let screen = rect(0., 0., 1920., 1140.);
        assert!(covered(rect(100., 100., 800., 600.), &[screen]));
        assert!(covered(rect(-1., 0., 1921., 1141.), &[screen]));
        assert!(!covered(rect(1700., 100., 800., 600.), &[screen]));
        assert!(!covered(screen, &[rect(0., 0., 960., 1140.), rect(960., 0., 960., 1140.)]));
        assert!(!covered(screen, &[]));
    }

    #[test]
    fn maximised_and_snapped_start_on_their_exact_frame() {
        let screen = Screen { x: -2560, y: -300, width: 2560, height: 1440, scale: 1.5 };
        for width in [1280, 2560] {
            let window = RECT { left: -2572, top: -312, right: -2560 + width + 12, bottom: 1080 };
            let frame = RECT { left: -2560, top: -300, right: -2560 + width, bottom: 1068 };
            let start = home(screen, window, frame);
            assert_eq!(start, [1., -12., -12., 0., 0., width as f32, 1368., 0., 1.]);
        }
    }

    #[test]
    fn opening_a_rising_preview_keeps_the_clip_and_opacity_in_phase() {
        let tile = pose(rect(32., 87., 480., 255.), 0.25, 32., 87., 14., 1.);
        let full = pose(rect(0., 0., 1920., 1020.), 1., 0., 0., 0., 1.);
        let mut start = tile;
        start[8] = 0.;
        for i in [2, 4, 6] {
            start[i] += lift::RISE_PX;
        }
        let wait = lift::stagger(0);
        let rise = flight_curves(start.map(|x| (x, 0.)), tile, wait, wait + lift::RISE);
        for t in [0.01, wait, 0.105, 0.18, 0.26] {
            let at = rise.each_ref().map(|c| c.at(t));
            let paths = flight_curves(at, full, 0., CLOSE);
            assert_eq!(paths.each_ref().map(|c| c.at(0.)), at);
            assert_eq!(paths.each_ref().map(|c| c.at(CLOSE).0), full);
            for ms in 0..=240 {
                let p = paths.each_ref().map(|c| c.at(ms as f32 / 1000.).0);
                assert!((p[2] - p[4]).abs() < 0.001);
                assert!((0.0..=1.001).contains(&p[8]));
            }
        }
    }

    #[test]
    fn compositor_accepts_the_clip_and_curves_without_a_window() -> Result<()> {
        unsafe {
            let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
            let layer = Layer::new(&dev, &dev.CreateVisual()?.cast()?, (1., 1.))?;
            let start = pose(rect(0., 0., 1920., 1020.), 1., 0., 0., 0., 1.);
            let end = pose(rect(32., 87., 480., 255.), 0.25, 32., 87., 14., DIM);
            let paths = flight_curves(start.map(|x| (x, 0.)), end, 0., OPEN);
            layer.animate(&dev, &paths)?;
            dev.Commit()?;
            assert_eq!(paths.each_ref().map(|c| c.at(0.).0), start);
            assert_eq!(paths.each_ref().map(|c| c.at(OPEN).0), end);
            let now = paths.each_ref().map(|c| c.at(0.152));
            let back = flight_curves(now, start, 0., CLOSE);
            assert_eq!(back.each_ref().map(|c| c.at(0.)), now);
            assert_eq!(back.each_ref().map(|c| c.at(CLOSE).0), start);
            layer.animate(&dev, &back)?;
            dev.Commit()?;
            let fixed = flight_curves(end.map(|v| (v, 0.)), end, 0., CLOSE);
            layer.animate(&dev, &fixed)?;
            dev.Commit()
        }
    }
}
