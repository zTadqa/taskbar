//! cargo test -p smooth-compose --profile fast --target-dir target compare_live -- --ignored --nocapture
use super::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// The binding lives in Win32_Storage_Xps, otherwise unused here.
#[link(name = "user32")]
unsafe extern "system" {
    fn PrintWindow(hwnd: HWND, dc: HDC, flags: u32) -> BOOL;
}

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

unsafe fn window(w: i32, h: i32) -> Result<Window> {
    let style = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT;
    let win = Window(CreateWindowExW(style, w!("Static"), None, WS_POPUP, 0, 0, w, h, None, None, None, None)?);
    SetWindowPos(win.0, Some(HWND_BOTTOM), 0, 0, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
    let _ = UpdateWindow(win.0);
    Ok(win)
}

unsafe fn pixels(w: i32, h: i32, draw: impl FnOnce(HDC)) -> Result<Vec<u8>> {
    let dc = CreateCompatibleDC(None);
    let mut ptr = std::ptr::null_mut();
    let info = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let bmp = CreateDIBSection(Some(dc), &BITMAPINFO { bmiHeader: info, ..Default::default() }, DIB_RGB_COLORS, &mut ptr, None, 0)?;
    let old = SelectObject(dc, bmp.into());
    draw(dc);
    let _ = GdiFlush();
    let result = std::slice::from_raw_parts(ptr as *const u8, (4 * w * h) as usize).as_chunks::<4>().0.iter().map(|p| p[1]).collect();
    SelectObject(dc, old);
    let _ = DeleteObject(bmp.into());
    let _ = DeleteDC(dc);
    Ok(result)
}

// Fractional coverage at both ends of each scan, including a fractional source crop.
fn reference(src: &[u8], stride: usize, part: Rect, w: usize, h: usize) -> Vec<u8> {
    let span = |start: f32, step: f32, i: usize| {
        let a = start + i as f32 * step;
        let b = a + step;
        (a.floor() as usize..b.ceil() as usize).map(move |j| (j, ((j + 1) as f32).min(b) - (j as f32).max(a)))
    };
    let (dx, dy) = (part.w / w as f32, part.h / h as f32);
    let mut out = vec![];
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0.;
            for (j, wy) in span(part.y, dy, y) {
                for (i, wx) in span(part.x, dx, x) {
                    sum += src[j * stride + i] as f32 * wx * wy;
                }
            }
            out.push((sum / (dx * dy)).round() as u8);
        }
    }
    out
}

fn save(w: usize, h: usize, pictures: &[Vec<u8>]) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/net");
    std::fs::create_dir_all(&dir).unwrap();
    let width = w * pictures.len();
    let mut bytes = b"BM".to_vec();
    for n in [54 + width * h * 4, 0, 54, 40, width, h, 1 + (32 << 16), 0, 0, 0, 0, 0, 0] {
        bytes.extend((n as u32).to_le_bytes());
    }
    for y in (0..h).rev() {
        for p in pictures {
            for &a in &p[y * w..(y + 1) * w] {
                bytes.extend([a, a, a, 255]);
            }
        }
    }
    std::fs::write(dir.join(format!("{w}x{h}.bmp")), bytes).unwrap();
}

unsafe fn capture(t: &Tree, win: HWND, r: Rect) -> Result<Vec<u8>> {
    t.dev.WaitForCommitCompletion()?;
    let frame = pixels(480, 320, |dc| assert!(PrintWindow(win, dc, PW_RENDERFULLCONTENT).as_bool()))?;
    let rows = frame.as_chunks::<480>().0.iter().skip(r.y as usize).take(r.h as usize);
    // The corners should still show the background of the host.
    let pic: Vec<_> = rows.flat_map(|line| &line[r.x as usize..r.right() as usize]).copied().collect();
    assert_eq!(pic[0], frame[0]);
    Ok(pic)
}

fn error(pic: &[u8], ideal: &[u8], w: usize, h: usize) -> f64 {
    let (mut sum, mut count) = (0., 0);
    for (i, (&a, &b)) in pic.iter().zip(ideal).enumerate() {
        if (i % w < 20 || i % w >= w - 20) && (i / w < 20 || i / w >= h - 20) {
            continue;
        }
        sum += (a as f64 - b as f64).powi(2);
        count += 1;
    }
    (sum / count as f64).sqrt()
}

#[test]
#[ignore = "briefly shows non-activating windows at the back of the desktop"]
fn compare_live() -> Result<()> {
    unsafe {
        let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let start = Instant::now();
        let source = window(sw, sh)?;
        let src = pixels(sw, sh, |dc| {
            let _ = PatBlt(dc, 0, 0, sw, sh, WHITENESS);
            let text: Vec<_> = "Smooth 1234  AaBb  Windows  11".encode_utf16().collect();
            for y in (0..sh).step_by(110) {
                for x in (0..sw).step_by(260) {
                    for dy in [0, 20, 40] {
                        let _ = TextOutW(dc, x, y + dy, &text);
                    }
                    for j in 0..32 {
                        let _ = PatBlt(dc, x + j * 4, y + 64, 1, 38, BLACKNESS);
                        let _ = PatBlt(dc, x + 136, y + 64 + j, 104, 1, if j % 3 == 0 { BLACKNESS } else { WHITENESS });
                    }
                }
            }
            for x in [24, sw - 184] {
                for y in [24, sh - 124] {
                    for i in 0..40 {
                        let _ = PatBlt(dc, x + 4 * i, y, 1, 100, BLACKNESS);
                    }
                }
            }
            let to = GetDC(Some(source.0));
            BitBlt(to, 0, 0, sw, sh, Some(dc), 0, 0, SRCCOPY).unwrap();
            ReleaseDC(Some(source.0), to);
        })?;
        let dest = window(480, 320)?;
        let (win, src_win) = (dest.0, source.0);
        let mut thumbs = Thumbs::new(win.0 as isize);
        let mut border = 0u32;
        DwmGetWindowAttribute(src_win, DWMWA_VISIBLE_FRAME_BORDER_THICKNESS, &mut border as *mut _ as _, 4)?;
        let whole = RECT { left: 0, top: 0, right: sw, bottom: sh };
        let mut rows = vec![];
        // 1.6:1 at 125%, 190 and 131 logical pixels high, plus an eightfold reduction.
        for (w, h, up) in [(380., 238., false), (262., 164., false), (240., 150., false), (380., 238., true), (240., 150., true)] {
            let at = rect(34., 36., w, h);
            let tile = rect(28., -3., w + 12., h + 45.);
            let g = if up { 1. + (16.25 / (w + 12.5)).min(0.06) } else { 1. };
            let x = |v: f32| (tile.cx() + (v - tile.cx()) * g).round();
            let y = |v: f32| (tile.cy() + (v - tile.cy()) * g).round();
            let shown = rect(x(at.x), y(at.y), x(at.right()) - x(at.x), y(at.bottom()) - y(at.y));
            let (q, k, part) = picture(SIZE { cx: sw, cy: sh }, RECT::default(), RECT::default(), border, 0.0, at);
            let mut pics = vec![];
            let t = thumbs.tree().unwrap();
            let modes = ["old", "linear", "border", "snap", "halves"];
            for &mode in if up || w == 262. { &modes[..1] } else { &modes[..] } {
                assert!(start.elapsed().as_millis() < 2500);
                let (v, id) = live(shared().unwrap(), t, win, src_win, whole, whole).unwrap();
                let mut q = q;
                let (mut k, mut clip, radius) = (k, part, 17.5);
                let mut v: IDCompositionVisual2 = v.cast()?;
                if mode == "snap" {
                    q.x = q.x.round();
                    q.y = q.y.round();
                }
                if mode == "halves" {
                    while k < 0.5 {
                        let half = t.dev.CreateVisual()?;
                        half.SetTransform2(&Matrix3x2 { M11: 0.5, M22: 0.5, ..Default::default() })?;
                        half.AddVisual(&v, false, None)?;
                        v = half;
                        k *= 2.;
                        clip = clip.scale(0.5);
                    }
                }
                let (page, (stage, by)) = place(t, &v.cast()?, q, k, clip, (radius, radius))?;
                if mode == "linear" {
                    page.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
                }
                if mode == "border" {
                    page.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
                }
                by.SetCenterX2(tile.cx())?;
                by.SetCenterY2(tile.cy())?;
                by.SetScaleX2(g)?;
                by.SetScaleY2(g)?;
                t.dev.Commit()?;
                pics.push((mode, capture(t, win, shown)?));
                t.host.RemoveVisual(&stage)?;
                DwmUnregisterThumbnail(id)?;
            }
            thumbs.raise(up.then_some((tile, g)), None);
            let since = Instant::now();
            thumbs.show(&[(src_win.0 as isize, at)], (17.5, 17.5));
            let took = since.elapsed();
            assert!(thumbs.shown[0].page.is_some());
            pics.push(("new", capture(thumbs.tree().unwrap(), win, shown)?));
            let id = thumbs.shown[0].id;
            thumbs.show(&[(src_win.0 as isize, at.offset(4., 3.))], (17.5, 17.5));
            assert_eq!(thumbs.shown[0].id, id);
            if !up {
                let moved = capture(thumbs.tree().unwrap(), win, at.offset(4., 3.))?;
                assert!(error(&moved, &pics.last().unwrap().1, w as usize, h as usize) < 1.);
            }
            thumbs.clear();
            if up {
                thumbs.raise(None, None);
                thumbs.show(&[(src_win.0 as isize, shown)], (17.5 * g, 17.5 * g));
                pics.push(("grown", capture(thumbs.tree().unwrap(), win, shown)?));
                thumbs.clear();
            }
            rows.push((shown, part, pics, took));
        }
        let at = rect(34., 36., 380., 238.);
        thumbs.show(&[(src_win.0 as isize, at)], (17.5, 17.5));
        let t = thumbs.tree().unwrap();
        let before = capture(t, win, at)?;
        let dc = GetDC(Some(src_win));
        let _ = PatBlt(dc, sw / 4, sh / 4, sw / 2, sh / 2, BLACKNESS);
        ReleaseDC(Some(src_win), dc);
        DwmFlush()?;
        let after = capture(t, win, at)?;
        let mid = 119 * 380 + 180;
        assert!(before[mid..mid + 20].iter().any(|&p| p > 50) && after[mid..mid + 20].iter().all(|&p| p < 10), "source change did not reach the picture");
        thumbs.clear();
        drop(source);
        // Visible centres of all four sides, with a tall source, a wide one and a virtualised one.
        for (w, h, unaware) in [(180, 1000, false), (1600, 260, false), (1000, 625, true)] {
            assert!(start.elapsed().as_millis() < 2500);
            if unaware {
                let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
            }
            let src = window(w, h)?;
            let dc = GetDC(Some(src.0));
            PatBlt(dc, 0, 0, w, h, BLACKNESS).ok()?;
            ReleaseDC(Some(src.0), dc);
            let _ = GdiFlush();
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            thumbs.show(&[(src.0 .0 as isize, at)], (17.5, 17.5));
            let pic = capture(thumbs.tree().unwrap(), win, at)?;
            println!("{w}x{h}, {} dpi to {} dpi", GetDpiForWindow(src.0), GetDpiForWindow(win));
            for i in [190, 237 * 380 + 190, 119 * 380, 120 * 380 - 1] {
                assert!(pic[i] < 10, "missing edge at {i}: {}", pic[i]);
            }
            thumbs.clear();
        }
        drop(thumbs);
        drop(dest);
        let _ = SetThreadDpiAwarenessContext(previous);
        println!("{sw}x{sh}, {} ms, border {border}", start.elapsed().as_millis());
        for (r, part, pics, took) in rows {
            let (w, h) = (r.w as usize, r.h as usize);
            let ideal = reference(&src, sw as usize, part, w, h);
            let scores: Vec<_> = pics.iter().map(|(name, p)| (*name, error(p, &ideal, w, h))).collect();
            println!("{w}x{h} {took:?} {scores:.2?}");
            let [old, new] = ["old", "new"].map(|m| pics.iter().find(|p| p.0 == m).unwrap().1.clone());
            assert!(new.iter().any(|&p| p < 180) && new.iter().any(|&p| p > 245));
            assert!(error(&new, &ideal, w, h) < error(&old, &ideal, w, h));
            save(w, h, &[old, new, ideal]);
        }
        Ok(())
    }
}
