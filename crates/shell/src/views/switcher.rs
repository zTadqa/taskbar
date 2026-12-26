//! Alt+Tab: live pictures of every window, numbered, filtered by typing.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::tiles::{tiles, Around};
use smooth_core::{rect, Rect};

const PAD: f32 = 12.0;
const HEAD: f32 = 31.0;
const TALLEST: f32 = 190.0;

fn grid(st: &State, ctx: Ctx) -> (Vec<Rect>, (f32, f32)) {
    let shapes: Vec<f32> = st.switch.iter().map(|h| st.wins.iter().find(|w| w.hwnd == *h).map_or(1.6, |w| w.shape())).collect();
    tiles(&shapes, Around { w: 2.0 * EDGE, h: HEAD + EDGE, gap: 6.0 }, TALLEST, (ctx.w * 0.86 - 2.0 * PAD, ctx.h * 0.74 - 2.0 * PAD))
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let n = st.switch.len();
    let filter = if st.draft(Field::Filter).is_empty() { 0.0 } else { 40.0 };
    if n == 0 {
        return (380.0, 130.0 + filter);
    }
    let (w, h) = grid(st, ctx).1;
    ((w + 2.0 * PAD).max(if filter > 0.0 { 260.0 } else { 0.0 }), h + 2.0 * PAD + filter)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    if !st.draft(Field::Filter).is_empty() {
        let mut f = a.cut_top(34.0);
        a.cut_top(6.0);
        ui.icon(g::SEARCH, f.cut_left(28.0), 14.0, c.dim);
        ui.edit(f, Field::Filter, "", 14.0);
    }
    if st.switch.is_empty() {
        return ui.empty(a, g::WINDOW, tr("No windows"), if st.draft(Field::Filter).is_empty() { "" } else { tr("Nothing matches") });
    }
    let (all, (w, _)) = grid(st, ui.ctx);
    let left = (a.cx() - w / 2.0).round();
    for (i, (hwnd, r)) in st.switch.iter().zip(all).enumerate() {
        let Some(win) = st.wins.iter().find(|x| x.hwnd == *hwnd) else { continue };
        let id = st.owner.get(hwnd).map_or("", String::as_str);
        let r = r.offset(left, a.y);
        let on = i == st.selected;
        let s = ui.spot(r, &win.title, TILE, Act::Window(*hwnd));
        s.role = Role::Radio(on);
        s.glow = None;
        let shot = rect(r.x + EDGE, r.y + HEAD, r.w - 2.0 * EDGE, r.h - HEAD - EDGE);
        if !win.minimized {
            ui.out.thumbs.push((*hwnd, shot));
        }
        if on && !ui.lift(r, TILE) {
            continue;
        }
        // In line with the edges of the picture below, and halfway between it and the top.
        let mut t = rect(shot.x + 5.0, r.y, shot.w - 10.0, HEAD);
        ui.picture_key(id, t.cut_left(18.0).center(18.0, 18.0));
        t.cut_left(8.0);
        if i < 9 {
            ui.right(&(i + 1).to_string(), t.cut_right(18.0), 11.5, 600, c.faint);
        }
        ui.text(&win.title, t, 12.5, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
        if win.minimized {
            ui.p.fill(shot, SHOT, c.card);
            ui.picture_key(id, shot.center(48.0f32.min(shot.h - 4.0), 48.0f32.min(shot.h - 4.0)));
        }
    }
}
