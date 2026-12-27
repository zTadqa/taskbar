//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::layout::{fit_apps, grow, row, Item, Placed};
use smooth_core::{rect, Rect};
use std::cmp::Ordering;

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// Between the cards in the corner and the edges.
pub const CORNER: f32 = 12.0;
/// The strip kept free for the bar.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0 - 4.0;
const AIR: f32 = 16.0;

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    // The limits stand beside the clock, and the way to the desktop is always at the end.
    let mut order: Vec<_> = st.cfg.bar.order.iter().copied().filter(|i| !matches!(i, Island::Ai | Island::Desktop)).collect();
    order.extend(st.cfg.bar.desktop.then_some(Island::Desktop));
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 } }).collect();
    // Keep the user's position in the order even when all favourite apps are closed.
    items.retain(|i| i.kind != Island::Tray || i.w > 0.0);
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let (least, room) = (16.0 + bar::SLOT, ctx.w - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed() && i.kind != Island::Desktop).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    let mut placed = row(&items, ctx.w, GAP);
    if let Some((i, s)) = grown {
        // A panel stays over its island, and one from the side opens away from the pill.
        let at = order.iter().position(|o| *o == i).unwrap_or(mid);
        let hold = match at.cmp(&mid) {
            Ordering::Less => 1.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 0.0,
        };
        placed = grow(&placed, i, s.0, hold, ctx.w, GAP, MARGIN);
    }
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let line = if bottom { ctx.h - MARGIN - bar::PILL_H / 2.0 } else { MARGIN + bar::PILL_H / 2.0 };
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { bar::PILL_H } else { bar::H };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill => bar::pill_height(st),
            _ => bar::H,
        };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { line + rest / 2.0 - h } else { line - rest / 2.0 }, p.w, h))
    };
    let mut out: Vec<_> = placed.into_iter().map(place).collect();
    if let Some((_, r)) = out.iter_mut().find(|p| p.0 == Island::Desktop && st.slit == Some(ctx.monitor)) {
        // Only to the right: nothing else moves.
        r.w = bar::SLIT_OPEN.min(ctx.w - MARGIN - r.x).max(r.w);
    }
    out
}

/// Keep the whole row clear, even when a notification makes the pill taller.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let gap = if st.cfg.bar.magnify { 16.0 } else { 10.0 };
    let inset = MARGIN + bar::pill_height(st) + gap;
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let bottom = ctx.h - MARGIN - bar::PILL_H;
    let y = if st.cfg.bar.edge == Edge::Bottom { from.y.min(bottom + 3.0) - gap - s.1 } else { from.bottom().max(MARGIN + bar::PILL_H - 3.0) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    if if bottom { y > ctx.h - STRIP } else { y < STRIP } {
        return above(st, ctx, rect(x, if bottom { ctx.h - STRIP } else { STRIP }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// Cards of these sizes in the upper right corner, one below the other and clear of the bar.
pub fn corner(edge: Edge, w: f32, sizes: impl Iterator<Item = (f32, f32)>) -> Vec<Rect> {
    let mut y = if edge == Edge::Top { STRIP + GAP } else { CORNER };
    let place = |s: (f32, f32)| {
        let r = rect(w - CORNER - s.0, y, s.0, s.1);
        y += s.1 + GAP;
        r
    };
    sizes.map(place).collect()
}
/// Where the switcher may stand: as far from the bar as from the opposite edge. Also while the bar is hidden,
/// because it can come back with the switcher open.
pub fn beside_the_bar(st: &State, ctx: Ctx) -> Rect {
    let top = if st.cfg.bar.edge == Edge::Top { STRIP } else { 0.0 };
    rect(0.0, top + AIR, ctx.w, (ctx.h - STRIP - 2.0 * AIR).max(1.0))
}
/// Win+Tab has the screen to itself. The bar steps aside for it.
pub fn stage(ctx: Ctx) -> Rect {
    rect(0.0, AIR, ctx.w, (ctx.h - 2.0 * AIR).max(1.0))
}
pub fn switcher(st: &State, ctx: Ctx, s: (f32, f32)) -> Rect {
    if st.switch_mode == crate::state::SwitchMode::WinTab {
        return crate::views::fold::layout(st, ctx, false).sheet;
    }
    let a = beside_the_bar(st, ctx);
    rect(((ctx.w - s.0) / 2.0).round(), (a.y + (a.h - s.1) / 2.0).round(), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    #[test]
    fn every_fold_stays_on_the_screen_even_with_a_leaf_open_under_the_pointer() {
        for (w, h) in [(800., 480.), (1280., 720.), (1536., 960.), (1920., 1080.), (3440., 1440.)] {
            let (ctx, mut st) = screen(w, h);
            st.switch_mode = crate::state::SwitchMode::WinTab;
            for edge in [Edge::Top, Edge::Bottom] {
                st.cfg.bar.edge = edge;
                let stage = stage(ctx);
                for n in [1, 2, 4, 9] {
                    st.desktops.list.resize_with(n, Default::default);
                    for i in 0..n {
                        st.desktops.shown = i;
                        for hover in (0..n).map(Some).chain([None]) {
                            st.desktops.hover = hover;
                            let f = crate::views::fold::layout(&st, ctx, false);
                            let r = switcher(&st, ctx, crate::views::switcher::size(&st, ctx));
                            assert_eq!(r, f.sheet);
                            for b in f.leaves.iter().map(|l| l.bounds(stage)).chain([r, f.add]) {
                                assert!(b.y >= stage.y && b.bottom() <= stage.bottom(), "{edge:?} {stage:?} {b:?}");
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn the_switcher_never_meets_the_bar() {
        for edge in [Edge::Bottom, Edge::Top] {
            for (w, h) in [(1536.0, 960.0), (1920.0, 1080.0), (3440.0, 1440.0), (1280.0, 720.0), (1024.0, 600.0), (800.0, 480.0)] {
                for filter in ["", "a"] {
                    for n in 1..=24 {
                        let (ctx, mut st) = screen(w, h);
                        st.cfg.bar.edge = edge;
                        st.drafts.insert(crate::state::Field::Filter, smooth_core::edit::TextBox { text: filter.into(), ..Default::default() });
                        st.switch = (1..=n).collect();
                        let s = crate::views::switcher::size(&st, ctx);
                        let r = switcher(&st, ctx, s);
                        let (top, bottom) = if edge == Edge::Top { (STRIP, h) } else { (0.0, h - STRIP) };
                        assert!(r.y >= top + AIR - 1.0 && r.bottom() <= bottom - AIR + 1.0, "{n} windows, {edge:?}, {w}x{h}: {r:?}");
                    }
                }
            }
        }
    }
    #[test]
    fn cards_stand_clear_of_the_bar_and_of_each_other() {
        for (edge, top) in [(Edge::Bottom, CORNER), (Edge::Top, STRIP + GAP)] {
            let v = corner(edge, 1536.0, [(364.0, 70.0), (364.0, 84.0), (364.0, 70.0)].into_iter());
            assert_eq!((v[0].y, v[0].right()), (top, 1536.0 - CORNER));
            assert!(v.windows(2).all(|p| p[1].y == p[0].bottom() + GAP && p[1].x == p[0].x));
        }
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.iter().any(|(i, r)| *i == Island::Tray && r.w > 0.0));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn the_slit_stands_last_and_opens_without_moving_anything() {
        let sh = shared();
        for w in [1920.0, 1536.0, 800.0, 540.0] {
            let (mut ctx, mut st) = screen(w, 900.0);
            st.cfg.bar.order = vec![Island::Desktop, Island::Ai, Island::Status, Island::Pill, Island::Apps];
            let rest = islands(&st, &sh, &mut ctx, None);
            assert!(!rest.iter().any(|i| i.0 == Island::Ai));
            let slit = rest[rest.len() - 1];
            assert_eq!((slit.0, slit.1.w, slit.1.y, slit.1.h), (Island::Desktop, bar::SLIT, rest[0].1.y, rest[0].1.h));
            st.slit = Some(ctx.monitor);
            let open = islands(&st, &sh, &mut ctx, None);
            assert_eq!(open[..open.len() - 1], rest[..rest.len() - 1]);
            let r = open[open.len() - 1].1;
            assert!(r.x == slit.1.x && r.w >= slit.1.w && r.right() <= (w - MARGIN).max(slit.1.right()));
            st.cfg.bar.desktop = false;
            assert!(!islands(&st, &sh, &mut ctx, None).iter().any(|i| i.0 == Island::Desktop));
        }
    }
    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.magnify = false;
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - MARGIN - bar::PILL_H - 10.0);
        }
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        st.cfg.bar.order = Island::ALL.to_vec();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
}
