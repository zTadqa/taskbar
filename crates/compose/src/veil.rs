//! The desktop itself, or what has been over it, live, above everything on a screen and seen only through an opening that grows and shrinks.
use crate::thumbs::{send, shared};
use smooth_motion::{Animated, Spring};
use smooth_shapes::Rect;
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows_numerics::Matrix3x2;

pub struct Veil {
    dev: IDCompositionDesktopDevice,
    _target: IDCompositionTarget,
    clip: IDCompositionRectangleClip,
    ids: Vec<isize>,
    /// Left, top, right, bottom and the radius of the opening, in pixels of our window.
    at: [Animated; 5],
}

fn numbers(r: Rect, radius: f32) -> [f32; 5] {
    [r.x, r.y, r.right(), r.bottom(), radius]
}

impl Veil {
    /// `shows`: the window that draws the desktop, then those over it, the front one last. The corner of ours, `win`, is at
    /// `corner` on the desktop.
    pub fn new(win: isize, shows: &[isize], corner: (i32, i32), open: Rect, radius: f32) -> Result<Veil> {
        let win = HWND(win as _);
        let make = shared().ok_or(Error::from_hresult(E_NOTIMPL))?;
        unsafe {
            let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
            let target = dev.CreateTargetForHwnd(win, true)?;
            let (page, clip) = (dev.CreateVisual()?, dev.CreateRectangleClip()?);
            page.SetClip(&clip)?;
            target.SetRoot(&page)?;
            // From here on dropping it lets the pictures go.
            let mut veil = Veil { dev, _target: target, clip, ids: vec![], at: numbers(open, radius).map(Animated::new) };
            for source in shows.iter().map(|h| HWND(*h as _)) {
                // The shared picture is of the whole window with its invisible edges, though the size DWM tells leaves them out.
                let mut at = RECT::default();
                GetWindowRect(source, &mut at)?;
                let whole = RECT { left: 0, top: 0, right: at.right - at.left, bottom: at.bottom - at.top };
                let p = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY,
                    rcDestination: whole,
                    rcSource: whole,
                    opacity: 255,
                    fVisible: true.into(),
                    ..Default::default()
                };
                let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
                make(win, source, 2, &p, veil.dev.as_raw(), &mut v, &mut id).ok()?;
                veil.ids.push(id);
                if v.is_null() {
                    return Err(E_POINTER.into());
                }
                let picture: IDCompositionVisual2 = IUnknown::from_raw(v).cast()?;
                picture.SetTransform2(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: (at.left - corner.0) as f32, M32: (at.top - corner.1) as f32 })?;
                // Without another to go by, `false` puts it above those that are there.
                page.AddVisual(&picture, false, None)?;
            }
            veil.put(open, radius)?;
            Ok(veil)
        }
    }
    fn put(&mut self, r: Rect, radius: f32) -> Result<()> {
        self.at = numbers(r, radius).map(Animated::new);
        unsafe {
            self.clip.SetLeft2(r.x)?;
            self.clip.SetTop2(r.y)?;
            self.clip.SetRight2(r.right())?;
            self.clip.SetBottom2(r.bottom())?;
            self.round(radius)?;
            self.dev.Commit()
        }
    }
    fn round(&self, q: f32) -> Result<()> {
        let c = &self.clip;
        unsafe {
            c.SetTopLeftRadiusX2(q)?;
            c.SetTopLeftRadiusY2(q)?;
            c.SetTopRightRadiusX2(q)?;
            c.SetTopRightRadiusY2(q)?;
            c.SetBottomLeftRadiusX2(q)?;
            c.SetBottomLeftRadiusY2(q)?;
            c.SetBottomRightRadiusX2(q)?;
            c.SetBottomRightRadiusY2(q)
        }
    }
    /// Open to `r`, or close to it, from wherever the opening is now.
    pub fn go(&mut self, r: Rect, radius: f32, on: Option<Spring>) -> Result<()> {
        if on.is_none() {
            return self.put(r, radius);
        }
        let (now, to, c) = (Instant::now(), numbers(r, radius), self.clip.clone());
        let [left, top, right, bottom, q] = &mut self.at;
        unsafe {
            send(&self.dev, left, now, to[0], on, |a| c.SetLeft(a), |v| c.SetLeft2(v))?;
            send(&self.dev, top, now, to[1], on, |a| c.SetTop(a), |v| c.SetTop2(v))?;
            send(&self.dev, right, now, to[2], on, |a| c.SetRight(a), |v| c.SetRight2(v))?;
            send(&self.dev, bottom, now, to[3], on, |a| c.SetBottom(a), |v| c.SetBottom2(v))?;
            let corners = |a: &IDCompositionAnimation| {
                c.SetTopLeftRadiusX(a)?;
                c.SetTopLeftRadiusY(a)?;
                c.SetTopRightRadiusX(a)?;
                c.SetTopRightRadiusY(a)?;
                c.SetBottomLeftRadiusX(a)?;
                c.SetBottomLeftRadiusY(a)?;
                c.SetBottomRightRadiusX(a)?;
                c.SetBottomRightRadiusY(a)
            };
            send(&self.dev, q, now, to[4], on, corners, |_| Ok(()))?;
            self.dev.Commit()
        }
    }
}

impl Drop for Veil {
    fn drop(&mut self) {
        unsafe {
            for id in &self.ids {
                let _ = DwmUnregisterThumbnail(*id);
            }
        }
    }
}
