//! A fixed stage at the reference size, without the bar. Only the data and the
//! contents of the fake windows are specific to this offscreen view.
use super::*;
use crate::{desktops::Art, views::fold};
use smooth_compose::painter::Align;
use smooth_core::fold::EYE;
use windows_numerics::Matrix4x4;

pub(super) fn sample(gfx: &Rc<Gfx>, st: &mut State, n: usize) -> Result<()> {
    st.switch_mode = SwitchMode::WinTab;
    st.wins.truncate(5);
    st.switch.truncate(5);
    for (i, w) in st.wins.iter_mut().enumerate() {
        w.size = if i == 4 { (330, 460) } else { (640, 360) };
        w.title = ["Pictures", "Sunset on the lake", "switcher.rs", "cargo test", "Study group"][i].into();
        st.owner.insert(w.hwnd, st.apps[[0, 3, 1, 4, 6][i]].id.clone());
    }
    let d = &mut st.desktops;
    d.at = usize::from(n == 4);
    d.shown = d.at;
    for i in 0..n {
        let index = if n == 4 { i } else { i + 1 };
        let name = ["Study", "Code Smooth", "Music & photos", "Desktop 4"][index].to_string();
        let windows = (0..[3, 5, 4, 2][index])
            .map(|j| {
                let mut w = st.wins[j].clone();
                w.hwnd = 100 + (10 * i + j) as isize;
                w.aumid = st.apps[(index * 2 + j) % 7].id.clone();
                w
            })
            .collect();
        d.list.push(os::desktops::Desktop { id: i as u128 + 1, name, windows, ..Default::default() });
        d.art.push(index);
        let image = wallpaper(index);
        let mut blur = image.thumbnail(480, 282);
        blur.blur(11);
        d.images.insert(index, Art { sharp: Bitmap::new(image.w, image.h, image.bgra), soft: Bitmap::new(blur.w, blur.h, blur.bgra) });
    }
    for a in &st.apps {
        let icon = if let Some(b) = demo_icon(gfx, st, &a.id) {
            b
        } else {
            let data = gfx.offscreen(48, 48, 1., |p| {
                p.circle(24., 24., 22., rgb(0x237fdf));
                p.icon(g::WINDOW, p.area(), 25., Color::WHITE);
            })?;
            Bitmap::new(48, 48, data)
        };
        st.icons.borrow_mut().insert(a.id.clone(), Some(icon));
    }
    Ok(())
}

pub(super) fn render(gfx: &Rc<Gfx>, st: &mut State, n: usize, scale: f32) -> Result<Pixels> {
    sample(gfx, st, n)?;
    let ctx = Ctx { monitor: 1, apps: 0, w: 1536., h: 902. + layout::STRIP + 32. };
    let stage = rect(0., 0., ctx.w, 902.);
    let f = smooth_core::fold::fold(stage, n, st.desktops.shown, None, false);
    let mut leaves = vec![];
    for l in &f.leaves {
        let (w, h) = ((l.face.w * scale).ceil() as u32, (l.face.h * scale).ceil() as u32);
        let bgra = gfx.offscreen(w, h, scale, |p| {
            p.inner(rect(0., 0., l.face.w, l.face.h), |p| {
                fold::leaf(p, st, &f, *l);
                fold::label(&Ui::new(p, st, ctx), &f, *l);
            })
        })?;
        leaves.push(Bitmap::new(w, h, bgra));
    }
    let (w, h) = ((stage.w * scale) as u32, (stage.h * scale) as u32);
    let bgra = gfx.offscreen(w, h, scale, |p| {
        fold::background(p, st, &f);
        let shadow = |p: &Painter, r: Rect, rad: f32, blur: f32, y: f32, col: Color| {
            for i in 1..=16 {
                let t = i as f32 / 16.;
                let d = blur * t;
                p.stroke(r.offset(0., y).inset(-d, -d), rad + d, 2. * d, col.alpha(col.a * (1. - t) * 0.15));
            }
        };
        for r in f.leaves.iter().map(|l| l.bounds(stage)).chain([f.sheet]) {
            shadow(p, r, 20., 36., 18., rgb(0x010616).alpha(if st.pal.dark { 0.48 } else { 0.22 }));
        }
        for (l, b) in f.leaves.iter().zip(leaves) {
            let r = l.face;
            let (x, y) = (stage.cx() / EYE, stage.cy() / EYE);
            let (s, c) = l.angle.sin_cos();
            let m = Matrix4x4 { M11: c + s * x, M12: s * y, M14: s / EYE, M22: 1., M33: 1., M41: r.x - l.z * x, M42: r.y - l.z * y, M44: 1. - l.z / EYE, ..Default::default() };
            p.projected(&b, rect(0., 0., r.w, r.h), m);
        }
        p.inner(f.sheet, |p| fold::sheet(p, st, &f));
        for (i, r) in views::switcher::grid(st, ctx).tiles.iter().enumerate() {
            let r = r.offset(f.sheet.x, f.sheet.y);
            if i == st.selected {
                shadow(p, r.center(r.w * growth(r), r.h * growth(r)), 14., 32., 5., fold::glow(st));
            } else {
                shadow(p, r, 14., 17., 7., rgb(0x020618).alpha(0.46));
            }
        }
        view(p, st, ctx, &What::Switcher, f.sheet);
        p.inner(f.add, |p| fold::plus(p, st));
    })?;
    Ok(Pixels { w, h, bgra })
}

fn wallpaper(i: usize) -> Pixels {
    let (w, h) = (1536, 902);
    let mut bgra = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let v = y as f32 / h as f32;
        for x in 0..w {
            let u = x as f32 / w as f32;
            let wave = v + 1.1 * u - 0.15 * (u * 3.).sin();
            let color = match i {
                0 => rgb(0xffaa79).mix(rgb(0xed7251), v),
                1 if v > 0.34 + u * 0.6 => rgb(0x73adf8).mix(rgb(0x192c7c), u),
                1 if u + v * 0.36 > 0.71 => rgb(0x5986ff).mix(rgb(0x253599), v),
                1 => rgb(0x0b1834).mix(rgb(0x1c2482), u),
                2 => rgb(0x098688).mix(rgb(0x05304d), v),
                _ => rgb(0x56327d).mix(rgb(0x9f53bc), v),
            };
            let t = if i == 0 { v - 0.4 * u - 1.1 * u * u } else { wave };
            let lines = match i {
                0 => (0.44..0.64).contains(&t),
                2 => t < 1.12 || t > 1.68,
                3 => t < 1.35,
                _ => false,
            };
            let line = if lines { (1. - ((t * 16.).fract() - 0.5).abs() * 42.).max(0.) * 0.36 } else { 0. };
            let c = color.mix(Color::WHITE, line);
            bgra.extend_from_slice(&[(c.b * 255.) as u8, (c.g * 255.) as u8, (c.r * 255.) as u8, 255]);
        }
    }
    Pixels { w: w as u32, h: h as u32, bgra }
}

pub(super) fn picture(p: &mut Painter, r: Rect, i: usize, opacity: f32) {
    p.clip(r);
    p.rounded(rect(r.x, r.y, r.w, r.h + SHOT), SHOT, || {
        let at = |x: f32, y: f32, w: f32, h: f32| rect(r.x + x * r.w, r.y + y * r.h, w * r.w, h * r.h);
        let text = |s: &str, x, y, color| p.text(s, at(x, y, 1. - x, 0.05), Ui::style(r.h * 0.036, 500, rgb(color), Align::Left));
        let sunset = |a: Rect| {
            p.fill_gradient(a, 0., &[(0., rgb(0x4b578f)), (0.42, rgb(0xff9e8b)), (0.64, rgb(0xffdcab)), (0.66, rgb(0xd9938a)), (1., rgb(0x1d2041))], false);
            p.circle(a.cx() + a.w * 0.1, a.y + a.h * 0.41, a.h * 0.072, rgb(0xffefc3));
            for j in 0..3 {
                let col = rgb([0xa6607c, 0x654365, 0x292a51][j]);
                for x in 0..a.w.ceil() as usize {
                    let u = x as f32 / a.w;
                    let y = 0.68 - (u - 0.5).abs() * 0.85 + 0.08 * j as f32 + 0.045 * (u * 36. + j as f32 * 1.7).sin() + 0.019 * (u * 127.).sin();
                    if y < 0.65 {
                        p.fill(rect(a.x + x as f32, a.y + y * a.h, 1.1, (0.65 - y) * a.h), 0., col);
                    }
                }
            }
            for j in 0..34 {
                let t = j as f32 / 34.;
                let w = a.w * (0.15 - 0.12 * t) * (1. + (j as f32 * 5.).sin());
                p.fill(rect(a.x + a.w * 0.59 - w / 2., a.y + a.h * (0.66 + 0.32 * t), w, 0.65), 0., rgb(0xffdbb5).alpha(0.47 - 0.39 * t));
                let side = 0.38 * (1. - t).powi(2);
                for x in [0., 1. - side] {
                    p.fill(rect(a.x + a.w * x, a.bottom() - (t * 0.23 + 0.01) * a.h, a.w * side, a.h * 0.012), 0., rgb(0x151b36));
                }
            }
        };
        match i {
            0 => {
                p.fill(r, 0., rgb(0xf5f8ff));
                p.fill(at(0., 0., 1., 0.15), 0., rgb(0xd4e2f4));
                p.fill(at(0., 0.15, 0.20, 0.85), 0., rgb(0xe0ebfa));
                text("Pictures     ›     Landscapes", 0.04, 0.05, 0x283b58);
                text("Landscapes", 0.24, 0.17, 0x243950);
                for (j, name) in ["Alpine", "Lake", "Sunset", "Dusk", "Coast", "River"].iter().enumerate() {
                    let (x, y) = (0.24 + 0.25 * (j % 3) as f32, 0.27 + 0.36 * (j / 3) as f32);
                    let thumb = at(x, y, 0.22, 0.23);
                    sunset(thumb);
                    p.fill(thumb, 0., rgb([0x006d95, 0x107665, 0x901637, 0x49257b, 0xc25732, 0xc01c55][j]).alpha(if j == 2 { 0.05 } else { 0.4 }));
                    text(name, x + 0.065, y + 0.24, 0x20344c);
                }
                for (j, name) in ["Home", "Desktop", "Pictures", "Downloads", "Music", "Videos", "This PC"].iter().enumerate() {
                    let y = 0.23 + 0.11 * j as f32;
                    p.fill(at(0.025, y + 0.01, 0.017, 0.03), 1., rgb(0x348acf));
                    text(name, 0.056, y, 0x233750);
                }
            }
            1 => sunset(r),
            4 => {
                p.fill(r, 0., rgb(0xeaf4f4));
                p.fill(at(0., 0., 1., 0.15), 0., rgb(0xc1e8ea));
                p.circle(r.x + r.w * 0.1, r.y + r.h * 0.08, r.w * 0.043, rgb(0x1ba691));
                text("Study group", 0.19, 0.055, 0x173444);
                for j in 0..6 {
                    let me = j % 2 == 1;
                    let q = at(if me { 0.42 } else { 0.05 }, 0.19 + j as f32 * 0.12, 0.53, 0.088);
                    p.fill(q, 8., if me { rgb(0x1ba691) } else { Color::WHITE });
                    p.text(["Are you free?", "Yes, at 7", "See you then", "By the lake?", "Sounds good", "See you!"][j], q, Ui::style(9., 400, rgb(0x142735), Align::Center));
                }
            }
            _ => {
                p.fill(r, 0., rgb(0x0c1120));
                p.fill(at(0., 0., 1., 0.08), 0., rgb(0x202637));
                if i == 2 {
                    text("switcher.rs   •   Smooth", 0.05, 0.016, 0xf2f4fd);
                    p.fill(at(0., 0.08, 0.23, 0.87), 0., rgb(0x171e2d));
                    for (j, name) in ["EXPLORER", "   src", "      views", "         fold.rs", "         home.rs", "         switcher.rs", "      app.rs", "      input.rs", "      overlay.rs", "      rack.rs"].iter().enumerate() {
                        text(name, 0.025, 0.115 + j as f32 * 0.065, 0xb4c3df);
                    }
                    let code = "use crate::ui::*;\nuse smooth_core::fold;\n\npub fn grid(st: &State, ctx: Ctx) -> SwitchGrid {\n    let shapes = windows(st);\n    let f = layout(st, ctx, false);\n    fold::grid(f.sheet, &shapes, true, false)\n}\n\npub fn draw(ui: &mut Ui) {\n    paint(ui, false);\n}\n\nfn filter(st: &State) -> f32 {\n    st.draft(Field::Filter).len() as f32\n}";
                    for (j, line) in code.lines().enumerate() {
                        text(line, 0.28, 0.1 + j as f32 * 0.052, if line.starts_with(' ') { 0xa8d6dc } else { 0xd6a3ef });
                    }
                    p.fill(at(0., 0.95, 1., 0.05), 0., rgb(0x157ccb));
                } else {
                    text("Terminal", 0.045, 0.012, 0xe1e9ff);
                    text("› cargo test --offline --locked", 0.03, 0.10, 0x8af9e0);
                    for (j, name) in ["hinges_from_the_demo", "inside_and_separate", "word_beginnings_and_explicit_marks", "turning_delays_only_the_new_windows", "the_switcher_never_meets_the_bar", "reversing_mid_piece_keeps_both_position_and_velocity"].iter().enumerate() {
                        let y = 0.22 + 0.08 * j as f32;
                        text(&format!("test   {name}   ..."), 0.03, y, 0xcecee0);
                        text("ok", 0.76, y, 0x74e6ac);
                    }
                    text("test result: ok.   6 passed, 0 failed", 0.03, 0.77, 0x7de7b3);
                    text("›  ▏", 0.03, 0.86, 0xf4f9ff);
                }
            }
        }
        p.fill(r, 0., rgb(0x060b18).alpha(1. - opacity));
    });
    p.unclip();
}
