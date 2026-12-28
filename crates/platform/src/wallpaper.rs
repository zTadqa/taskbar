//! The desktop picture: which it is, what it looks like, and changing it.
use crate::image::{self, Pixels};
use crate::util::take;
use crate::Post;
use windows::core::*;
use windows::Win32::Foundation::{RECT, WAIT_OBJECT_0};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::{RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::*;

fn desktop() -> Result<IDesktopWallpaper> {
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
}

/// The picture shown at a point of the desktop, or a plain colour if there is none.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Picture {
    File(String),
    Colour(u8, u8, u8),
}
pub fn current(x: i32, y: i32) -> Picture {
    let read = || -> Result<Picture> {
        unsafe {
            let d = desktop()?;
            let mut path = String::new();
            for i in 0..d.GetMonitorDevicePathCount()? {
                let m = d.GetMonitorDevicePathAt(i)?;
                let r: RECT = d.GetMonitorRECT(PCWSTR(m.0)).unwrap_or_default();
                let here = x >= r.left && x < r.right && y >= r.top && y < r.bottom;
                let p = if here { d.GetWallpaper(PCWSTR(m.0)).map(take).unwrap_or_default() } else { String::new() };
                CoTaskMemFree(Some(m.0 as _));
                if here {
                    path = p;
                    break;
                }
            }
            if path.is_empty() {
                path = d.GetWallpaper(PCWSTR::null()).map(take).unwrap_or_default();
            }
            if !path.is_empty() && std::path::Path::new(&path).is_file() {
                return Ok(Picture::File(path));
            }
            // Live wallpapers leave a copy of a frame here, and so does Windows itself.
            if let Some(a) = std::env::var_os("APPDATA") {
                let p = std::path::Path::new(&a).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
                if !path.is_empty() && p.is_file() {
                    return Ok(Picture::File(p.to_string_lossy().into_owned()));
                }
            }
            let c = d.GetBackgroundColor()?.0;
            Ok(Picture::Colour(c as u8, (c >> 8) as u8, (c >> 16) as u8))
        }
    };
    read().unwrap_or(Picture::Colour(20, 22, 30))
}

/// The desktop at `w`×`h`, cropped the way Windows fills the screen.
pub fn pixels(p: &Picture, w: u32, h: u32) -> Pixels {
    reductions(p, false)(w, h)
}

pub fn reductions(p: &Picture, reuse: bool) -> impl Fn(u32, u32) -> Pixels {
    let (source, [r, g, b]) = match p {
        Picture::Colour(r, g, b) => (None, [*r, *g, *b]),
        Picture::File(f) => (image::file(f, reuse).ok(), [20, 22, 30]),
    };
    move |w, h| match source.as_ref().and_then(|load| load(w.max(h) * 2).ok()) {
        Some(i) => crop(&i, w, h),
        None => Pixels { w, h, bgra: [b, g, r, 255].repeat((w * h) as usize) },
    }
}
fn crop(i: &Pixels, w: u32, h: u32) -> Pixels {
    let k = (w as f32 / i.w as f32).max(h as f32 / i.h as f32);
    // Filter before cutting out the middle. Taking every other column loses fine patterns.
    let smaller;
    let (i, k) = if k < 1.0 {
        smaller = i.thumbnail((i.w as f32 * k).round() as u32, (i.h as f32 * k).round() as u32);
        if (smaller.w, smaller.h) == (w, h) {
            return smaller;
        }
        (&smaller, 1.0)
    } else {
        (i, k)
    };
    let (sw, sh) = ((w as f32 / k) as u32, (h as f32 / k) as u32);
    let (x, y) = ((i.w - sw.min(i.w)) / 2, (i.h - sh.min(i.h)) / 2);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for r in 0..h {
        let sy = (y + (r as f32 / k) as u32).min(i.h - 1);
        for c in 0..w {
            let sx = (x + (c as f32 / k) as u32).min(i.w - 1);
            let at = ((sy * i.w + sx) * 4) as usize;
            out.extend_from_slice(&i.bgra[at..at + 4]);
        }
    }
    Pixels { w, h, bgra: out }
}

#[test]
fn a_shared_frame_keeps_each_crops_pixels() {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
    let path = std::env::temp_dir().join(format!("smooth-wall-{}.png", std::process::id()));
    let bgra = (0..801 * 451).flat_map(|i| [i as u8, (i / 4) as u8, (i / 801) as u8, 255]).collect();
    image::save_png(&path, &Pixels { w: 801, h: 451, bgra }).unwrap();
    let picture = Picture::File(path.to_string_lossy().into_owned());
    {
        let render = reductions(&picture, true);
        for (w, h) in [(320, 180), (240, 135), (150, 240)] {
            assert_eq!(render(w, h), pixels(&picture, w, h));
        }
    }
    std::fs::remove_file(path).unwrap();
    unsafe { CoUninitialize() };
}

#[test]
fn the_slit_keeps_both_halves_of_a_stripe() {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
    let p = Pixels { w: 640, h: 360, bgra: [0, 0, 0, 255, 255, 255, 255, 255].repeat(320 * 360) };
    let small = crop(&p, 320, 180);
    unsafe { CoUninitialize() };
    assert!(small.bgra.as_chunks::<4>().0.iter().all(|p| (127..=128).contains(&p[0]) && p[3] == 255));
}

pub fn set(path: &str) -> bool {
    unsafe { desktop().and_then(|d| d.SetWallpaper(PCWSTR::null(), &HSTRING::from(path))).is_ok() }
}

/// Reports every change; sleeps in between. Windows sends no message when Settings or File Explorer sets a picture, but
/// it always writes down which one. Several values are written each time.
pub fn watch(post: Post<()>) {
    crate::util::thread("wallpaper watch", move || unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!(r"Control Panel\Desktop"), None, KEY_NOTIFY, &mut k).is_err() {
            return;
        }
        let Ok(e) = CreateEventW(None, false, false, None) else { return };
        while RegNotifyChangeKeyValue(k, false, REG_NOTIFY_CHANGE_LAST_SET, Some(e), true).is_ok() && WaitForSingleObject(e, INFINITE) == WAIT_OBJECT_0 {
            post(());
        }
    });
}

/// Pictures to choose from: next to the current one, in Pictures\Wallpapers, and the ones that come with Windows.
pub fn choices(max: usize) -> Vec<String> {
    let mut dirs = vec![];
    if let Picture::File(f) = current(0, 0) {
        dirs.extend(std::path::Path::new(&f).parent().filter(|p| !p.ends_with("Themes")).map(|p| p.to_path_buf()));
    }
    if let Some(h) = std::env::var_os("USERPROFILE") {
        dirs.push(std::path::Path::new(&h).join(r"Pictures\Wallpapers"));
    }
    if let Some(w) = std::env::var_os("WINDIR") {
        let web = std::path::Path::new(&w).join(r"Web\Wallpaper");
        dirs.extend(std::fs::read_dir(web).into_iter().flatten().flatten().map(|d| d.path()));
    }
    let mut out: Vec<String> = vec![];
    for d in dirs {
        let mut v: Vec<_> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|f| f.path())
            .filter(|p| p.extension().is_some_and(|e| ["jpg", "jpeg", "png", "bmp", "webp", "jxl"].contains(&e.to_string_lossy().to_lowercase().as_str())))
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        v.sort();
        for p in v {
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out.truncate(max);
    out
}
