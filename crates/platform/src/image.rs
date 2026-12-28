//! Pictures in and out of memory: icons, files, bitmaps.
use std::os::windows::io::AsRawHandle;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Premultiplied BGRA.
#[derive(Clone, PartialEq)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}
impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}x{}", self.w, self.h)
    }
}

/// A file seen as memory. Windows brings in what is looked at, and takes it back whenever it likes.
pub struct Mapped(MEMORY_MAPPED_VIEW_ADDRESS, usize);
impl Mapped {
    pub fn open(path: &std::path::Path) -> Result<Mapped> {
        let file = std::fs::File::open(path)?;
        let size = file.metadata()?.len() as usize;
        unsafe {
            let map = Owned::new(CreateFileMappingW(HANDLE(file.as_raw_handle()), None, PAGE_READONLY, 0, 0, None)?);
            let at = MapViewOfFile(*map, FILE_MAP_READ, 0, 0, size);
            if at.Value.is_null() {
                return Err(Error::from_thread());
            }
            // Together, not page by page as they are touched.
            let _ = PrefetchVirtualMemory(GetCurrentProcess(), &[WIN32_MEMORY_RANGE_ENTRY { VirtualAddress: at.Value, NumberOfBytes: size }], 0);
            Ok(Mapped(at, size))
        }
    }
}
impl AsRef<[u8]> for Mapped {
    fn as_ref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.0.Value as _, self.1) }
    }
}
impl Drop for Mapped {
    fn drop(&mut self) {
        let _ = unsafe { UnmapViewOfFile(self.0) };
    }
}

impl Pixels {
    pub fn rgba(&self) -> Vec<u8> {
        self.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect()
    }
    /// Sample between pixels, the way the same picture is read back from disk.
    pub fn thumbnail(&self, w: u32, h: u32) -> Pixels {
        let (w, h) = (w.clamp(1, self.w.max(1)), h.clamp(1, self.h.max(1)));
        if (w, h) == (self.w, self.h) {
            return self.clone();
        }
        let scale = || unsafe {
            let f = wic()?;
            let src = f.CreateBitmapFromMemory(self.w, self.h, &GUID_WICPixelFormat32bppPBGRA, self.w * 4, &self.bgra)?;
            let s = f.CreateBitmapScaler()?;
            s.Initialize(&src, w, h, WICBitmapInterpolationModeFant)?;
            let mut bgra = vec![0; w as usize * h as usize * 4];
            s.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
            Ok::<_, Error>(Pixels { w, h, bgra })
        };
        scale().unwrap_or_else(|_| self.shrink(w, h))
    }
    /// Shrink by averaging; used for colour extraction and blurring.
    pub fn shrink(&self, w: u32, h: u32) -> Pixels {
        let (w, h) = (w.clamp(1, self.w.max(1)), h.clamp(1, self.h.max(1)));
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let (y0, y1) = (y * self.h / h, ((y + 1) * self.h / h).max(y * self.h / h + 1));
            for x in 0..w {
                let (x0, x1) = (x * self.w / w, ((x + 1) * self.w / w).max(x * self.w / w + 1));
                let mut s = [0u32; 4];
                for yy in y0..y1 {
                    for p in self.bgra[((yy * self.w + x0) * 4) as usize..((yy * self.w + x1) * 4) as usize].as_chunks::<4>().0 {
                        for i in 0..4 {
                            s[i] += p[i] as u32;
                        }
                    }
                }
                let n = (y1 - y0) * (x1 - x0);
                out.extend(s.map(|v| (v / n) as u8));
            }
        }
        Pixels { w, h, bgra: out }
    }
    /// Three box passes: close to a Gaussian and fast.
    pub fn blur(&mut self, radius: usize) {
        let (w, h) = (self.w as usize, self.h as usize);
        if w == 0 || h == 0 || radius == 0 {
            return;
        }
        let mut tmp = vec![0u8; self.bgra.len()];
        let pass = |src: &[u8], dst: &mut [u8], n: usize, lines: usize, step: usize, line: usize| {
            for l in 0..lines {
                let at = |i: isize| l * line + (i.clamp(0, n as isize - 1) as usize) * step;
                for c in 0..4 {
                    let r = radius as isize;
                    let mut sum: u32 = (-r..=r).map(|i| src[at(i) + c] as u32).sum();
                    for i in 0..n as isize {
                        dst[at(i) + c] = (sum / (2 * r as u32 + 1)) as u8;
                        sum = sum + src[at(i + r + 1) + c] as u32 - src[at(i - r) + c] as u32;
                    }
                }
            }
        };
        for _ in 0..3 {
            pass(&self.bgra, &mut tmp, w, h, 4, w * 4);
            pass(&tmp, &mut self.bgra, h, w, w * 4, 4);
        }
    }
}

pub(crate) fn wic() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}
fn copy_out(f: &IWICImagingFactory, src: &IWICBitmapSource, max: u32) -> Result<Pixels> {
    unsafe {
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 {
            return Err(E_FAIL.into());
        }
        let mut src = src.clone();
        if max > 0 && w.max(h) > max {
            let k = max as f64 / w.max(h) as f64;
            (w, h) = (((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1));
            let s = f.CreateBitmapScaler()?;
            s.Initialize(&src, w, h, WICBitmapInterpolationModeFant)?;
            src = s.cast()?;
        }
        let c = f.CreateFormatConverter()?;
        c.Initialize(&src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        c.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
        Ok(Pixels { w, h, bgra })
    }
}
/// Decode a picture file, scaled down so that its longer side is at most `max` (0: as it is).
pub fn load(path: &str, max: u32) -> Result<Pixels> {
    file(path, false)?(max)
}

/// For several reductions keep one decoded frame, in its original pixel format.
pub(crate) fn file(path: &str, reuse: bool) -> Result<impl Fn(u32) -> Result<Pixels>> {
    unsafe {
        let f = wic()?;
        let d = f.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        // Icon files hold several sizes; take the biggest.
        let mut best: Option<(u32, IWICBitmapFrameDecode)> = None;
        for i in 0..d.GetFrameCount()?.min(16) {
            let fr = d.GetFrame(i)?;
            let (mut w, mut h) = (0, 0);
            fr.GetSize(&mut w, &mut h)?;
            if best.as_ref().is_none_or(|b| w > b.0) {
                best = Some((w, fr));
            }
        }
        let (_, fr) = best.ok_or(Error::from(E_FAIL))?;
        let mut src: IWICBitmapSource = fr.cast()?;
        if reuse {
            if let Ok(bitmap) = f.CreateBitmapFromSource(&src, WICBitmapCacheOnLoad) {
                src = bitmap.cast()?;
            }
        }
        Ok(move |max| copy_out(&f, &src, max))
    }
}
pub fn decode(bytes: &[u8], max: u32) -> Result<Pixels> {
    unsafe {
        let f = wic()?;
        let s = f.CreateStream()?;
        s.InitializeFromMemory(bytes)?;
        let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        copy_out(&f, &d.GetFrame(0)?.cast()?, max)
    }
}
pub fn save_png(path: &std::path::Path, p: &Pixels) -> Result<()> {
    unsafe {
        let f = wic()?;
        let bmp = f.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat32bppPBGRA, p.w * 4, &p.bgra)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&bmp, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let s = f.CreateStream()?;
        s.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)?;
        let e = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        e.Initialize(&s, WICBitmapEncoderNoCache)?;
        let mut fr = None;
        e.CreateNewFrame(&mut fr, std::ptr::null_mut())?;
        let fr = fr.ok_or(Error::from(E_FAIL))?;
        fr.Initialize(None)?;
        fr.SetSize(p.w, p.h)?;
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        fr.SetPixelFormat(&mut fmt)?;
        fr.WriteSource(&c, std::ptr::null())?;
        fr.Commit()?;
        e.Commit()
    }
}

/// Pixels of a GDI bitmap. Frees nothing.
pub fn from_hbitmap(b: HBITMAP) -> Option<Pixels> {
    unsafe {
        let mut m = BITMAP::default();
        if GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut m as *mut _ as _)) == 0 || m.bmWidth <= 0 || m.bmHeight == 0 {
            return None;
        }
        let (w, h) = (m.bmWidth, m.bmHeight.abs());
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        let dc = GetDC(None);
        let n = GetDIBits(dc, b, 0, h as u32, Some(bgra.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        (n != 0).then_some(Pixels { w: w as u32, h: h as u32, bgra })
    }
}
fn premultiply(p: &mut Pixels) {
    for q in p.bgra.as_chunks_mut::<4>().0 {
        let a = q[3] as u32;
        for c in &mut q[..3] {
            *c = (*c as u32 * a / 255) as u8;
        }
    }
}
pub fn from_hicon(icon: HICON) -> Option<Pixels> {
    unsafe {
        let mut i = ICONINFO::default();
        GetIconInfo(icon, &mut i).ok()?;
        let color = (!i.hbmColor.is_invalid()).then(|| from_hbitmap(i.hbmColor)).flatten();
        let mask = from_hbitmap(i.hbmMask);
        let _ = DeleteObject(i.hbmColor.into());
        let _ = DeleteObject(i.hbmMask.into());
        let mut p = color?;
        if p.bgra.as_chunks::<4>().0.iter().all(|q| q[3] == 0) {
            // An old icon without alpha: the mask says what is transparent.
            let m = mask?;
            for (q, m) in p.bgra.as_chunks_mut::<4>().0.iter_mut().zip(m.bgra.as_chunks::<4>().0) {
                q[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
        premultiply(&mut p);
        Some(p)
    }
}
/// The icon in a program or library in `px` pixels: number `index`, or the one with the id `-index`.
/// Nothing if it is only there in one size, because that would be stretched.
pub(crate) fn from_file(path: &str, index: i32, px: i32) -> Option<Pixels> {
    unsafe {
        let mut name = [0u16; 260];
        let n = path.encode_utf16().count();
        name.get_mut(..n).filter(|_| n < 260)?.copy_from_slice(&path.encode_utf16().collect::<Vec<_>>());
        let get = |px: i32| {
            let (mut h, mut id) = ([HICON::default()], 0);
            let found = PrivateExtractIconsW(&name, index, px, px, Some(&mut h), Some(&mut id), 0);
            let p = (found == 1 && !h[0].is_invalid()).then(|| from_hicon(h[0])).flatten();
            let _ = DestroyIcon(h[0]);
            Some((p?, id))
        };
        let (big, a) = get(px)?;
        let (_, b) = get(16)?;
        (a != b).then_some(big)
    }
}
/// Whether two icons show the same thing, whatever their sizes. A small sign on one of them, such as
/// the dot that says there is news, makes them different.
pub(crate) fn same_drawing(a: &Pixels, b: &Pixels) -> bool {
    let small = |p: &Pixels| p.shrink(8, 8);
    let off = |(p, q): (&[u8; 4], &[u8; 4])| p.iter().zip(q).map(|(x, y)| x.abs_diff(*y) as u32).max().unwrap_or(0);
    if a.w.min(a.h).min(b.w).min(b.h) < 16 {
        return false;
    }
    let (a, b) = (small(a), small(b));
    let all: Vec<u32> = a.bgra.as_chunks::<4>().0.iter().zip(b.bgra.as_chunks::<4>().0).map(off).collect();
    all.iter().all(|v| *v < 90) && all.iter().sum::<u32>() < 20 * all.len() as u32
}
/// Windows puts a thin grey frame around an icon that is smaller than what was asked for. Take it off.
fn unframe(p: &mut Pixels) {
    let (w, h) = (p.w as usize, p.h as usize);
    if w < 24 || h < 24 {
        return;
    }
    let ring = |d: usize| (d..w - d).flat_map(move |x| [(x, d), (x, h - 1 - d)]).chain((d..h - d).flat_map(move |y| [(d, y), (w - 1 - d, y)]));
    let at = |(x, y): (usize, usize)| -> &[u8] { &p.bgra[(y * w + x) * 4..][..4] };
    // How thick it is depends on the size; it is always faint and without a colour.
    let faint = |q: &[u8]| q[3] < 110 && q[0].abs_diff(q[1]).max(q[1].abs_diff(q[2])) < 12;
    let whole = (0..2).any(|d| ring(d).all(|i| at(i)[3] > 12));
    let gap = (2..=w.min(h) / 16).find(|d| ring(*d).all(|i| at(i)[3] <= 12));
    let Some(gap) = gap.filter(|g| whole && (0..*g).flat_map(ring).all(|i| faint(at(i)))) else { return };
    for (x, y) in (0..gap).flat_map(ring) {
        p.bgra[(y * w + x) * 4..][..4].fill(0);
    }
}
/// Trim transparent margins, so icons from different sources end up the same size.
pub fn trim(mut p: Pixels) -> Pixels {
    unframe(&mut p);
    let (w, h) = (p.w as usize, p.h as usize);
    let on = |x: usize, y: usize| p.bgra[(y * w + x) * 4 + 3] > 12;
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if on(x, y) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    if x1 <= x0 {
        return p;
    }
    // Keep it square and centred.
    let s = (x1 - x0).max(y1 - y0);
    if s * 100 >= w.max(h) * 92 {
        return p;
    }
    let (cx, cy) = (x0 + x1, y0 + y1);
    let mut out = vec![0u8; s * s * 4];
    for y in 0..s {
        for x in 0..s {
            let (sx, sy) = ((cx + 2 * x) as isize - s as isize, (cy + 2 * y) as isize - s as isize);
            let (sx, sy) = (sx / 2, sy / 2);
            if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                let i = (sy as usize * w + sx as usize) * 4;
                out[(y * s + x) * 4..][..4].copy_from_slice(&p.bgra[i..i + 4]);
            }
        }
    }
    Pixels { w: s as u32, h: s as u32, bgra: out }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_frame_around_a_small_icon_is_no_part_of_it() {
        let icon = |edge: [u8; 4], gap: bool| {
            let mut p = Pixels { w: 64, h: 64, bgra: vec![0; 64 * 64 * 4] };
            for (i, q) in p.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (i % 64, i / 64);
                let d = x.min(y).min(63 - x).min(63 - y);
                *q = if d == 0 {
                    edge
                } else if d >= 14 || !gap {
                    [40, 200, 40, 255]
                } else {
                    [0; 4]
                };
            }
            trim(p)
        };
        assert_eq!(icon([51, 51, 51, 51], true).w, 36, "only the icon is left");
        assert_eq!(icon([10, 10, 10, 51], true).w, 36, "however bright it is");
        assert_eq!(icon([0, 0, 200, 255], true).w, 64, "a coloured outline was drawn on purpose");
        assert_eq!(icon([255; 4], false).w, 64, "and so was a border with something right inside");
    }
    #[test]
    fn a_sign_on_an_icon_makes_it_another_one() {
        let disc = |n: u32, dot: bool| {
            let mut p = Pixels { w: n, h: n, bgra: vec![0; (n * n * 4) as usize] };
            for (i, q) in p.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (((i as u32 % n) as f32 + 0.5) / n as f32, ((i as u32 / n) as f32 + 0.5) / n as f32);
                let edge = ((0.45 - (x - 0.5).hypot(y - 0.5)) * n as f32 + 0.5).clamp(0.0, 1.0);
                if dot && x > 0.68 && y < 0.32 {
                    *q = [60, 60, 240, 255];
                } else {
                    *q = [240.0, 100.0, 90.0, 255.0].map(|v| (v * edge) as u8);
                }
            }
            p
        };
        for n in [16, 20, 24, 32] {
            assert!(same_drawing(&disc(n, false), &disc(48, false)), "{n}");
            assert!(!same_drawing(&disc(n, true), &disc(48, false)), "{n}: the dot must stay");
        }
        assert!(!same_drawing(&disc(8, false), &disc(48, false)), "too small to tell");
    }
    #[test]
    fn icons_come_from_files_in_the_size_asked_for() {
        let exe = r"C:\Windows\System32\Taskmgr.exe";
        let big = from_file(exe, 0, 48).expect("it has an icon in several sizes");
        assert_eq!((big.w, big.h), (48, 48));
        assert!(from_file(r"C:\Windows\win.ini", 0, 48).is_none());
    }
    #[test]
    fn trimming_keeps_the_drawing() {
        let mut p = Pixels { w: 32, h: 32, bgra: vec![0; 32 * 32 * 4] };
        for y in 12..20 {
            for x in 8..24 {
                p.bgra[(y * 32 + x) * 4 + 3] = 255;
            }
        }
        let t = trim(p);
        assert_eq!((t.w, t.h), (16, 16));
        assert_eq!(t.bgra.as_chunks::<4>().0.iter().filter(|q| q[3] == 255).count(), 8 * 16);
    }
    #[test]
    fn screenshot_stripes() {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
        // Eight source pixels cover three output pixels, as in a 1920-wide shot shown at 720.
        let p = Pixels { w: 8, h: 8, bgra: [0, 0, 0, 255, 255, 255, 255, 255].repeat(32) };
        let small = p.thumbnail(3, 3);
        let error = |p: &Pixels| [96u8, 128, 159].into_iter().zip(p.bgra.as_chunks::<4>().0.iter()).map(|(a, b)| a.abs_diff(b[0]) as u32).sum::<u32>();
        assert!(error(&small) < error(&p.shrink(3, 3)));
        unsafe { CoUninitialize() };
    }
    #[test]
    fn blur_keeps_brightness() {
        let mut p = Pixels { w: 40, h: 20, bgra: vec![100; 40 * 20 * 4] };
        p.blur(6);
        assert!(p.bgra.iter().all(|v| *v == 100));
        assert_eq!(p.shrink(4, 4).bgra, vec![100; 64]);
    }
}
