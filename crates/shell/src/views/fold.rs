//! The open sheet owns the keyboard and the live pictures. Its neighbours are just paint.
use crate::{helper::Look, layout::stage, state::*, ui::*};
use smooth_compose::{Align, Painter};
use smooth_core::{
    color::{rgb, Color},
    fold::{self, Fold, Leaf},
    i18n::{plural, tr},
    rect, Rect,
};
use smooth_platform::wins::Win;

pub fn layout(st: &State, ctx: Ctx, full: bool) -> Fold {
    let d = &st.desktops;
    fold::fold(stage(ctx), d.list.len().max(1), d.shown, d.hover, full)
}

fn tabs(n: usize) -> String {
    plural(n as u64, "tab", "tabs", ["karta", "karty", "kart"])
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

pub fn controls(ui: &mut Ui, gap: f32) {
    let (st, a) = (ui.st, ui.p.area());
    let d = &st.desktops;
    let f = layout(st, ui.ctx, false);
    let k = (a.h / 360.).min(1.);
    let (text, dim) = ink(ui.c.dark);
    let side = 34_f32.min(a.w * 0.08);
    let mut head = rect(side, 25. * k, a.w - 2. * side, 42. * k);
    let search = head.cut_right((head.w * 0.44).min(270.));
    frosted(ui, &f, search);
    let mut inner = search.inset(14., 0.);
    ui.icon(g::SEARCH, inner.cut_left(16.), 15., dim);
    inner.cut_left(10.);
    let hint = tr("Type to search");
    let spot = ui.spot(search, hint, 21., Act::Field(Field::Filter));
    spot.role = Role::Field;
    if st.draft(Field::Filter).is_empty() {
        ui.text(hint, inner, 14.5, 400, dim);
    }
    ui.edit(inner, Field::Filter, "", 14.5);
    head.cut_right(12.);
    let count = tabs(st.switch_windows().len());
    let label = d.name(d.shown);
    let size = if head.w < 240. { 19. } else { 26. };
    let w = ui.p.measure(&count, 14.5, 400);
    let name = ui.p.measure(&label, size, 600).ceil() + 2.;
    let renaming = st.field == Some(Field::DeskName);
    let room = (head.w - w - 14.).max(head.w * 0.52);
    let slot = head.cut_left(if renaming { room.min(280.) } else { name.min(room) });
    let around = rect(slot.x - 10., slot.cy() - 19., slot.w + 20., 38.);
    if renaming {
        frosted(ui, &f, around);
        ui.spot(around, tr("Rename desktop"), 19., Act::Field(Field::DeskName)).role = Role::Field;
        ui.edit(slot, Field::DeskName, "", size);
    } else {
        ui.text(&label, slot, size, 600, text);
        ui.spot(around, tr("Rename desktop"), 19., Act::RenameDesktop).role = Role::Field;
    }
    head.cut_left(12.);
    if head.w >= w {
        ui.text(&count, head.offset(0., 3.), 14.5, 400, dim);
    }
    // Keep window spots first for fast selection changes. The wallpaper is a fallback hit.
    ui.spot(a, tr("Open"), 0., Act::GoDesktop).glow = None;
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
        ui.center(label, a.offset(0., if next.is_some() { -26. } else { -gap }), 19., 500, text);
        if let Some(i) = next {
            button(ui, &f, a.center(a.w, 42.).offset(0., 26.), &format!("{} {}", tr("Show on"), d.name(i)), Act::NextHit(i));
        }
    }
    let local = |r: Rect| r.offset(-f.sheet.x, -f.sheet.y);
    for leaf in f.leaves {
        ui.spot(local(leaf.bounds(f.stage)), &d.name(leaf.index), 16., Act::Browse(leaf.index)).glow = None;
    }
    ui.spot(local(f.add), tr("New desktop"), 24., Act::NewDesktop).glow = None;
}

/// A pill of frosted glass: the wallpaper's own colours come through, so it belongs to any picture.
fn frosted(ui: &Ui, f: &Fold, r: Rect) {
    let st = ui.st;
    let q = r.h / 2.;
    picture(ui.p, st, f.open, Look::Soft, f.stage.offset(-f.sheet.x, -f.sheet.y), r, q);
    ui.p.fill(r, q, if ui.c.dark { rgb(0x0a1024).alpha(0.34) } else { Color::WHITE.alpha(0.55) });
    ui.p.fill(r, q, Color::WHITE.alpha(0.08));
    edge(ui.p, r, q, ui.c.dark);
}

fn button(ui: &mut Ui, f: &Fold, area: Rect, label: &str, action: Act) {
    let r = area.center((ui.p.measure(label, 14.5, 600) + 56.).min(area.w - 20.), area.h);
    frosted(ui, f, r);
    ui.center(label, r.inset(12., 0.), 14.5, 600, ink(ui.c.dark).0);
    ui.spot(r, label, r.h / 2., action);
}

/// The wallpaper of a desktop at `to`, as far as `a` shows it. `false` if there is none yet.
fn picture(p: &Painter, st: &State, index: usize, look: Look, to: Rect, a: Rect, radius: f32) -> bool {
    let sharp = matches!(look, Look::Sharp);
    let mut drawn = false;
    st.desktops.paint_image(index, sharp, |art| {
        drawn = p.image_part(art.size(look), sharp, to, a, radius, |area| art.crop(look, area));
    });
    if drawn {
        return true;
    }
    if let Some(b) = &st.wallpaper {
        p.rounded(a, radius, || p.image(b, to, 0., 1.));
    } else {
        return false;
    }
    true
}

pub fn wall(p: &Painter, st: &State, f: &Fold, face: Rect, look: Look, index: usize, radius: f32) {
    let a = p.area();
    if !picture(p, st, index, look, f.stage.offset(-face.x, -face.y), a, radius) {
        p.fill(a, radius, if st.pal.dark { rgb(0x293967) } else { rgb(0x9ebdec) });
    }
}

pub fn background(p: &Painter, st: &State, f: &Fold) {
    let whole = Fold { stage: p.area(), ..f.clone() };
    wall(p, st, &whole, whole.stage, Look::Soft, f.open, 0.);
    p.fill(p.area(), 0., if st.pal.dark { rgb(0x060a19).alpha(0.66) } else { rgb(0xe3edfa).alpha(0.65) });
}

pub fn sheet(p: &Painter, st: &State, f: &Fold) {
    let a = p.area();
    wall(p, st, f, f.sheet, Look::Clear, f.open, 24.);
    // The picture shows; only the lines of text above and below get a calmer ground.
    let (shade, mid, end) = if st.pal.dark { (rgb(0x0a1024), 0.20, 0.52) } else { (rgb(0xf3f7ff), 0.26, 0.66) };
    p.fill_gradient(a, 24., &[(0., shade.alpha(end)), (0.24, shade.alpha(mid)), (0.76, shade.alpha(mid)), (1., shade.alpha(end))], false);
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
    wall(p, st, f, l.face, Look::Sharp, l.index, 16.);
    let shade = if dark { rgb(0x02061a) } else { Color::WHITE };
    let (top, bottom) = if dark { (0.60, 0.5) } else { (0.82, 0.55) };
    p.fill_gradient(a, 16., &[(0., shade.alpha(top)), (0.30, shade.alpha(0.)), (0.62, shade.alpha(0.)), (1., shade.alpha(bottom))], false);
    let (wash, left, right) = match (dark, l.angle > 0.) {
        (true, true) => (shade, 0.50, 0.32),
        (true, false) => (Color::WHITE, 0.12, 0.02),
        (false, true) => (rgb(0x0a1f4a), 0.24, 0.12),
        (false, false) => (Color::WHITE, 0.12, 0.12),
    };
    p.fill_gradient(a, 16., &[(0., wash.alpha(left)), (1., wash.alpha(right))], true);
    edge(p, a, 16., dark);
}

/// The icons on a folded desktop, from the lowest up, and how many windows there are in all.
fn icons<'a>(st: &'a State, f: &Fold, l: Leaf) -> (Vec<(&'a Win, Rect)>, usize) {
    let query = st.draft(Field::Filter);
    let hits: Vec<_> = st.desk_windows(l.index).iter().filter(|w| fold::matches(query, &w.title)).collect();
    let n = hits.len();
    let max = (((f.stage.h - 242.) / 60.).floor().clamp(2., 6.) as usize).min(n);
    let low = l.face.h - 24. - if max < n { 30. } else { 0. };
    (hits[..max].iter().rev().enumerate().map(|(i, w)| (*w, rect(l.face.w / 2. - 13.5, low - 27. - 40. * i as f32, 27., 27.))).collect(), n)
}

/// The window whose icon is at a point of the screen, and its desktop.
pub fn icon_at(st: &State, ctx: Ctx, x: f32, y: f32) -> Option<(isize, usize)> {
    let f = layout(st, ctx, false);
    f.leaves.iter().find_map(|l| {
        icons(st, &f, *l).0.into_iter().find_map(|(w, r)| {
            let (cx, cy) = l.place(f.stage, r.cx(), r.cy());
            ((x - cx).abs() < 24. && (y - cy).abs() < 20.).then_some((w.hwnd, l.index))
        })
    })
}

/// Which desktop is at a point of the screen, and the middle of what is seen of it.
pub fn desktop_at(st: &State, ctx: Ctx, x: f32, y: f32) -> Option<(usize, (f32, f32))> {
    let f = layout(st, ctx, false);
    let leaf = f.leaves.iter().map(|l| (l.index, l.bounds(f.stage))).find(|(_, r)| r.contains(x, y));
    leaf.or_else(|| f.sheet.contains(x, y).then_some((f.open, f.sheet))).map(|(i, r)| (i, r.center_point()))
}

/// A window on its way to another desktop: its icon and its name on a small card.
pub const HELD: f32 = 52.;
pub fn held_width(text: f32) -> f32 {
    text.min(190.) + 72.
}
pub fn held(ui: &Ui, w: &Win) {
    let a = ui.p.area();
    let dark = ui.c.dark;
    ui.p.fill(a, 16., if dark { rgb(0x141a2c).alpha(0.94) } else { rgb(0xf7f9ff).alpha(0.96) });
    edge(ui.p, a, 16., dark);
    ui.picture_key(ui.st.switch_icon(w), rect(12., 11., 30., 30.));
    ui.text(&w.title, rect(52., 0., a.w - 66., a.h), 14.5, 600, ink(dark).0);
}

/// Where a window is dropped to close it. It is there only while one is carried, and covers the foot of the sheet.
pub fn bin(st: &State, ctx: Ctx) -> Rect {
    let r = layout(st, ctx, false).sheet;
    rect(r.x, r.bottom() - 70., r.w, 54.).center(216_f32.min(r.w - 20.), 50.)
}
pub fn draw_bin(p: &Painter, st: &State, hot: bool) {
    let (a, dark) = (p.area(), st.pal.dark);
    let q = a.h / 2.;
    p.fill(
        a,
        q,
        if hot {
            rgb(0xc93545)
        } else if dark {
            rgb(0x141a2c).alpha(0.94)
        } else {
            rgb(0xf7f9ff).alpha(0.96)
        },
    );
    edge(p, a, q, dark || hot);
    let ink = if hot { Color::WHITE } else { ink(dark).0 };
    let wide = p.measure(tr("Close"), 15., 600).ceil() + 2.;
    let mut row = a.center(wide + 26., a.h);
    p.icon(g::DELETE, row.cut_left(18.), 16., ink);
    p.text(tr("Close"), rect(row.x + 8., row.y, wide, row.h), Ui::style(15., 600, ink, Align::Left));
}

pub fn label(ui: &Ui, f: &Fold, l: Leaf) {
    let (p, st) = (&ui.p, ui.st);
    let a = p.area();
    let dark = st.pal.dark;
    let (text, dim) = ink(dark);
    let query = st.draft(Field::Filter);
    let (shown, n) = icons(st, f, l);
    let name = st.desktops.name(l.index);
    let label = match (query.is_empty(), n) {
        (true, 0) => tr("Empty").to_string(),
        (true, _) => tabs(n),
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
    if shown.len() < n {
        ui.center(&format!("+{}", n - shown.len()), rect(0., a.h - 54., a.w, 20.), 14., 600, text);
    }
    for (win, r) in shown {
        ui.picture_key(st.switch_icon(win), r);
    }
    if !query.is_empty() && n == 0 {
        p.fill(a, 16., if dark { rgb(0x101217).alpha(0.52) } else { rgb(0x92979f).alpha(0.45) });
    }
}
