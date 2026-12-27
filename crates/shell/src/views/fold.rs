//! The open sheet owns the keyboard and the live pictures. Its neighbours are just paint.
use crate::{layout::beside_the_bar, state::*, ui::*};
use smooth_compose::Painter;
use smooth_core::{
    color::{rgb, Color},
    fold::{self, Fold, Leaf},
    i18n::{plural, tr},
    rect, Rect,
};

pub fn layout(st: &State, ctx: Ctx, full: bool) -> Fold {
    let d = &st.desktops;
    fold::fold(beside_the_bar(st, ctx), d.list.len().max(1), d.shown, d.hover, full)
}

fn windows(n: usize) -> String {
    plural(n as u64, "window", "windows", ["okno", "okna", "okien"])
}

pub fn glow(st: &State) -> Color {
    let icon = st.switch.get(st.selected).and_then(|h| st.switch_windows().iter().find(|w| w.hwnd == *h)).and_then(|w| st.icon(st.switch_icon(w)));
    icon.and_then(|b| b.accent()).unwrap_or(st.accent).alpha(if st.pal.dark { 0.72 } else { 0.45 })
}

fn field(dark: bool) -> Color {
    if dark {
        rgb(0x0b132a).alpha(0.80)
    } else {
        Color::WHITE.alpha(0.85)
    }
}

fn ink(dark: bool) -> (Color, Color) {
    if dark {
        (rgb(0xf4f7ff), rgb(0xcfd9ee))
    } else {
        (rgb(0x12203a), rgb(0x33445f))
    }
}

pub fn controls(ui: &mut Ui) {
    let (st, a) = (ui.st, ui.p.area());
    let d = &st.desktops;
    let f = layout(st, ui.ctx, false);
    let k = (a.h / 360.).min(1.);
    let (text, dim) = ink(ui.c.dark);
    let side = 34_f32.min(a.w * 0.08);
    let mut head = rect(side, 25. * k, a.w - 2. * side, 42. * k);
    let search = head.cut_right((head.w * 0.44).min(270.));
    ui.p.fill(search, search.h / 2., field(ui.c.dark));
    ui.p.stroke(search, search.h / 2., 1., dim.alpha(0.78));
    let mut inner = search.inset(14., 0.);
    ui.icon(g::SEARCH, inner.cut_left(16.), 15., dim);
    inner.cut_left(10.);
    let hint = tr("Type to search");
    let spot = ui.spot(search, hint, 21., Act::Field(Field::Filter));
    spot.role = Role::Field;
    spot.glow = None;
    if st.draft(Field::Filter).is_empty() {
        ui.text(hint, inner, 14.5, 400, dim);
    }
    ui.edit(inner, Field::Filter, "", 14.5);
    head.cut_right(12.);
    let count = windows(st.switch_windows().len());
    let label = d.name(d.shown);
    let size = if head.w < 240. { 19. } else { 26. };
    let w = ui.p.measure(&count, 14.5, 400);
    let name = ui.p.measure(&label, size, 600).ceil() + 2.;
    let slot = head.cut_left(name.min((head.w - w - 14.).max(head.w * 0.52)));
    ui.text(&label, slot, size, 600, text);
    head.cut_left(12.);
    if head.w >= w {
        ui.text(&count, head.offset(0., 3.), 14.5, 400, dim);
    }
    let foot = rect(0., a.h - 64. * k, a.w, 42. * k);
    if d.here() {
        ui.center(tr("You are on this desktop"), foot, 14., 400, dim);
    } else {
        button(ui, foot, tr("Go to this desktop"), Act::GoDesktop);
    }
    if st.switch.is_empty() {
        let q = !st.draft(Field::Filter).is_empty();
        let next = q.then(|| st.next_hit()).flatten();
        let label = if !q {
            tr("This desktop is empty")
        } else if next.is_some() {
            tr("No matches on this desktop")
        } else {
            tr("No matches on any desktop")
        };
        ui.center(label, a.offset(0., if next.is_some() { -26. } else { 0. }), 19., 500, text);
        if let Some(i) = next {
            button(ui, a.center(a.w, 42.).offset(0., 26.), &format!("{} {}", tr("Show on"), d.name(i)), Act::NextHit(i));
        }
    }
    let local = |r: Rect| r.offset(-f.sheet.x, -f.sheet.y);
    for leaf in f.leaves {
        ui.spot(local(leaf.bounds(f.stage)), &d.name(leaf.index), 16., Act::Browse(leaf.index)).glow = None;
    }
    ui.spot(local(f.add), tr("New desktop"), 24., Act::NewDesktop).glow = None;
}

fn button(ui: &mut Ui, area: Rect, label: &str, action: Act) {
    let r = area.center((ui.p.measure(label, 14.5, 600) + 48.).min(area.w - 20.), area.h);
    ui.p.fill(r, r.h / 2., ink(ui.c.dark).0);
    ui.center(label, r.inset(12., 0.), 14.5, 600, if ui.c.dark { rgb(0x0d1426) } else { rgb(0xf4f8ff) });
    ui.spot(r, label, r.h / 2., action);
}

pub fn wall(p: &Painter, st: &State, f: &Fold, face: Rect, index: usize, sharp: bool, radius: f32) {
    let a = p.area();
    let image = st.desktops.image(index).map(|art| if sharp { &art.sharp } else { &art.soft }).or(st.wallpaper.as_ref());
    if let Some(b) = image {
        p.rounded(a, radius, || p.image(b, f.stage.offset(-face.x, -face.y), 0., 1.));
    } else {
        p.fill(a, radius, if st.pal.dark { rgb(0x293967) } else { rgb(0x9ebdec) });
    }
}

pub fn background(p: &Painter, st: &State, f: &Fold) {
    let whole = Fold { stage: p.area(), ..f.clone() };
    wall(p, st, &whole, whole.stage, f.open, false, 0.);
    p.fill(p.area(), 0., if st.pal.dark { rgb(0x060a19).alpha(0.66) } else { rgb(0xe3edfa).alpha(0.65) });
}

pub fn sheet(p: &Painter, st: &State, f: &Fold) {
    let a = p.area();
    wall(p, st, f, f.sheet, f.open, false, 24.);
    p.fill(a, 24., if st.pal.dark { rgb(0x0a1024).alpha(0.46) } else { rgb(0xf3f7ff).alpha(0.62) });
    edge(p, a, 24., st.pal.dark);
}

fn edge(p: &Painter, a: Rect, radius: f32, dark: bool) {
    p.stroke(a.inset(0.5, 0.5), radius - 0.5, 1., if dark { Color::WHITE.alpha(0.26) } else { rgb(0x12305a).alpha(0.22) });
}

pub fn plus(p: &Painter, st: &State) {
    let a = p.area().inset(0.5, 0.5);
    p.fill(a, a.h / 2., field(st.pal.dark));
    edge(p, a, a.h / 2., st.pal.dark);
    p.icon(g::ADD, a, 16., ink(st.pal.dark).0);
}

pub fn leaf(p: &Painter, st: &State, f: &Fold, l: Leaf) {
    let a = p.area();
    let dark = st.pal.dark;
    wall(p, st, f, l.face, l.index, true, 16.);
    let shade = if dark { rgb(0x02061a) } else { Color::WHITE };
    let k = if st.desktops.hover == Some(l.index) { 0.55 } else { 1. };
    let (top, bottom) = if dark { (0.60, 0.5) } else { (0.82, 0.55) };
    p.fill_gradient(a, 16., &[(0., shade.alpha(k * top)), (0.30, shade.alpha(0.)), (0.62, shade.alpha(0.)), (1., shade.alpha(k * bottom))], false);
    let (wash, left, right) = match (dark, l.angle > 0.) {
        (true, true) => (shade, 0.50, 0.32),
        (true, false) => (Color::WHITE, 0.12, 0.02),
        (false, true) => (rgb(0x0a1f4a), 0.24, 0.12),
        (false, false) => (Color::WHITE, 0.12, 0.12),
    };
    p.fill_gradient(a, 16., &[(0., wash.alpha(left * k)), (1., wash.alpha(right * k))], true);
    edge(p, a, 16., dark);
}

pub fn label(ui: &Ui, f: &Fold, l: Leaf) {
    let (p, st) = (&ui.p, ui.st);
    let a = p.area();
    let dark = st.pal.dark;
    let (text, dim) = ink(dark);
    let query = st.draft(Field::Filter);
    let hits: Vec<_> = st.desk_windows(l.index).iter().filter(|w| fold::matches(query, &w.title)).collect();
    let n = hits.len();
    let name = st.desktops.name(l.index);
    let label = match (query.is_empty(), n) {
        (true, 0) => tr("Empty").to_string(),
        (true, _) => windows(n),
        (false, 0) => tr("No matches").to_string(),
        (false, _) => plural(n as u64, "match", "matches", ["wynik", "wyniki", "wyników"]),
    };
    let title = rect(6., 25., a.w - 12., 22.);
    ui.center(&name, title, 15.5, 600, text);
    let count = title.offset(0., 24.);
    if !query.is_empty() && n > 0 {
        p.fill(count, 11., field(dark));
    }
    ui.center(&label, count, 14., 400, dim);
    if l.more > 0 {
        ui.center(&format!("{} {}", l.more, tr("more")), title.offset(0., 59.), 13., 400, text);
    }
    let max = (((f.stage.h - 242.) / 60.).floor().clamp(2., 6.) as usize).min(n);
    let mut y = a.h - 24.;
    if max < n {
        y -= 30.;
        ui.center(&format!("+{}", n - max), rect(0., y, a.w, 20.), 14., 600, text);
    }
    for win in hits[..max].iter().rev() {
        y -= 27.;
        ui.picture_key(st.switch_icon(win), rect(a.cx() - 13.5, y, 27., 27.));
        y -= 13.;
    }
    if !query.is_empty() && n == 0 {
        p.fill(a, 16., if dark { rgb(0x101217).alpha(0.52) } else { rgb(0x92979f).alpha(0.45) });
    }
}
