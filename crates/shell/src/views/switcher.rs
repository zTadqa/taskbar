//! The current and previous windows stay in reach. Only the choice grows.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::tiles::{switcher, SwitchGrid};
use smooth_core::{rect, Rect};

const PAD: f32 = 16.0;
const RIM: f32 = 2.0;
const ROUND: f32 = SHOT + RIM;

fn filter(st: &State) -> f32 {
    if st.draft(Field::Filter).is_empty() {
        0.0
    } else {
        40.0
    }
}

pub fn grid(st: &State, ctx: Ctx) -> SwitchGrid {
    let shapes: Vec<_> = st.switch.iter().map(|h| st.switch_windows().iter().find(|w| w.hwnd == *h).map_or(1.6, |w| w.shape())).collect();
    if st.switch_mode == SwitchMode::WinTab {
        return smooth_core::fold::grid(super::fold::layout(st, ctx, false).sheet, &shapes, st.desktops.here(), !st.draft(Field::Filter).is_empty());
    }
    let w = (ctx.w - 2.0 * PAD - 24.0).min((ctx.w * 0.62).max(1130.0));
    switcher(&shapes, (w.max(1.0), (crate::layout::beside_the_bar(st, ctx).h - 2.0 * PAD - filter(st)).max(1.0)))
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if st.switch_mode == SwitchMode::WinTab {
        let r = super::fold::layout(st, ctx, false).sheet;
        return (r.w, r.h);
    }
    if st.switch.is_empty() {
        return (380.0f32.min(ctx.w - 16.0), 130.0 + filter(st));
    }
    let (w, h) = grid(st, ctx).size;
    (w + 2.0 * PAD, h + 2.0 * PAD + filter(st))
}

pub fn draw(ui: &mut Ui) {
    paint(ui, false, None, 0.);
}

/// The live page can hide any one tile, so keep its unselected ink too.
pub fn paint(ui: &mut Ui, background: bool, prepared: Option<SwitchGrid>, gap: f32) {
    let (st, c) = (ui.st, ui.c);
    let folded = st.switch_mode == SwitchMode::WinTab;
    let mut a = if folded { ui.p.area() } else { ui.p.area().inset(PAD, PAD) };
    if !folded && filter(st) > 0.0 {
        let mut f = a.cut_top(34.0);
        a.cut_top(6.0);
        if !ui.aloft {
            ui.icon(g::SEARCH, f.cut_left(28.0), 14.0, c.dim);
            ui.edit(f, Field::Filter, "", 14.0);
        }
    }
    if !folded && st.switch.is_empty() {
        return ui.empty(a, g::WINDOW, tr("No windows"), if filter(st) == 0.0 { "" } else { tr("Nothing matches") });
    }
    let grid = prepared.unwrap_or_else(|| grid(st, ui.ctx));
    let mut close = None;
    for (i, (hwnd, r)) in st.switch.iter().zip(grid.tiles).enumerate() {
        let on = i == st.selected;
        if ui.aloft && !on {
            continue;
        }
        let Some(win) = st.switch_windows().iter().find(|x| x.hwnd == *hwnd) else { continue };
        let id = if folded { st.switch_icon(win) } else { st.owner.get(hwnd).map_or("", |id| st.cfg.bar.icons.get(id).unwrap_or(id).as_str()) };
        let r = r.offset(a.x, a.y);
        let s = ui.spot(r, &win.title, ROUND, Act::Window(*hwnd));
        s.role = Role::Radio(on);
        s.glow = None;
        let mut card = r.inset(RIM, RIM);
        let mut t = card.cut_bottom((grid.foot - RIM).min(card.h * 0.6));
        // A window of nearly this shape fills its tile. Of a phone-shaped or ultrawide one the whole picture stays.
        let h = card.h.min(card.w / win.shape());
        let near = (0.8..=1.25).contains(&(card.w / card.h.max(1.0) / win.shape()));
        // Either way it stands on the caption, so its lower corners need no rounding.
        let shot = if near {
            card
        } else {
            let (w, h) = ((h * win.shape()).max(1.0), h.max(1.0));
            rect(card.cx() - w / 2.0, card.bottom() - h, w, h)
        };
        ui.out.thumbs.push((*hwnd, shot));
        let em = (t.h * 0.56).min(20.0).min(t.w * 0.24);
        t.cut_left((em * 0.45).min(t.w * 0.07));
        t.cut_right(3.0);
        if on {
            let x = (t.h - 2.0).min(26.0).min(t.w * 0.38);
            let mut caption = t;
            close = Some((r, caption.cut_right(x).center(x, x), win));
            if ui.lift(r, ROUND) {
                t = caption;
            } else if !background {
                continue;
            }
        }
        // Pack only the pixels. Clicks, live thumbnails, and the selected
        // window above this layer all keep their original coordinates.
        let r = r.offset(0., -gap);
        let card = card.offset(0., -gap);
        let mut t = t.offset(0., -gap);
        let on = on && !background;
        let hue = st.icon(id).and_then(|b| b.accent()).unwrap_or_else(|| c.text.mix(c.solid, 0.35));
        let edge = hue.mix(
            c.text,
            if folded {
                0.8
            } else if c.dark {
                0.30
            } else {
                0.22
            },
        );
        let base = c.solid.alpha(0.78);
        let wash = |strength| base.mix(hue, strength);
        // The live visual covers the middle. Keep all ink, including the X, below its last pixel.
        ui.p.fill_gradient(r, ROUND, &[(0., wash(0.21)), (0.65, wash(0.07)), (1., wash(0.15))], false);
        let band = rect(r.x, card.bottom() - SHOT, r.w, r.bottom() - card.bottom() + SHOT);
        ui.p.clip(rect(r.x, card.bottom(), r.w, r.bottom() - card.bottom()));
        ui.p.fill_gradient(band, ROUND, &[(0., wash(if on { 0.36 } else { 0.23 })), (0.56, wash(0.13)), (1., wash(0.055))], true);
        ui.p.unclip();
        ui.p.stroke(r, ROUND, if on { 1.55 } else { 0.85 }, if on { edge } else { c.text.alpha(0.19) });
        ui.picture_key(id, t.cut_left(em).center(em, em));
        t.cut_left(em * 0.4);
        if !on && i < 9 && t.w >= 54.0 {
            ui.center(&(i + 1).to_string(), t.cut_right(22.0), if folded { 14. } else { 12. }, 500, c.dim);
        }
        if t.w > 3.0 {
            ui.text(
                &win.title,
                t,
                (grid.foot * 0.48).min(if folded { 14.5 } else { 13. }),
                if on {
                    600
                } else if folded {
                    500
                } else {
                    400
                },
                c.text,
            );
        }
    }
    if folded && !ui.aloft {
        super::fold::controls(ui, gap);
    }
    // Last on both layers so moving the choice keeps all the spot numbers.
    if let Some((r, button, win)) = close {
        let label = format!("{} {}", tr("Close"), win.title);
        let act = Act::CloseWindow(win.hwnd);
        if ui.aloft {
            ui.icon_button(button, g::CLOSE, &label, act);
        } else {
            let hit = close_hit(r, button);
            ui.spot(hit, &label, hit.h / 2.0, act);
        }
    }
}

pub fn close_hit(r: Rect, button: Rect) -> Rect {
    button.offset(-r.cx(), -r.cy()).scale(growth(r)).offset(r.cx(), r.cy())
}
