//! The strip and the five rows describe the same working sets.
use crate::state::{Act, MemoryAct as M, State};
use crate::ui::*;
use smooth_core::i18n::{polish, tr};
use smooth_core::memory::*;
use smooth_core::{rect, Rect};

const OPTIONS: f32 = 4.0 * 50.0 + 3.0 * 36.0;

fn notice(st: &State) -> &'static str {
    let m = &st.memory;
    if !m.notice.is_empty() {
        m.notice
    } else if m.open && !m.installed {
        tr("Windows will ask for permission once.")
    } else {
        ""
    }
}

pub fn size(st: &State, max: f32) -> (f32, f32) {
    let extra = if notice(st).is_empty() { 0.0 } else { 22.0 };
    let h = if st.memory.open { 217.0 + OPTIONS } else { 209.0 + app_height(st) };
    (384.0, (h + extra).min(max))
}

fn usage(st: &State) -> (String, String) {
    let (used, total) = (st.stats.mem_used, st.stats.mem_total);
    let Some(p) = percent(used, total) else { return ("–%".into(), tr("Memory").into()) };
    let sub = match st.memory.freed {
        Some(n) => tr("{} freed").replace("{}", &if n == 0 { "0 MB".into() } else { bytes(n) }),
        None => {
            let gb = |n: u64| format!("{:.1}", n as f64 / (1u64 << 30) as f64);
            let s = tr("{used} of {total} GB in use").replace("{used}", &gb(used)).replace("{total}", &gb(total));
            if polish() {
                s.replace('.', ",")
            } else {
                s
            }
        }
    };
    (format!("{p}%"), sub)
}

/// The non-interactive parts of the panel belong to its accessible name.
pub fn summary(st: &State) -> String {
    let (p, sub) = usage(st);
    let s = &st.stats;
    let mut items = vec![tr("Memory").into(), p, sub];
    let mut rest = s.mem_used;
    for app in st.top.iter().take(5) {
        rest = rest.saturating_sub(app.memory);
        items.push(format!("{} {}", st.app_name(&app.exe), bytes(app.memory)));
        if app.exe.eq_ignore_ascii_case(&st.memory.front) {
            items.push(tr("In front, left alone").into());
        }
    }
    items.push(format!("{} {}", tr("Everything else"), bytes(rest)));
    items.push(format!("{} {}", bytes(s.mem_total.saturating_sub(s.mem_used)), tr("free")));
    if !notice(st).is_empty() {
        items.push(notice(st).into());
    }
    items.join(", ")
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let m = &st.memory;
    let mut a = ui.p.area().inset(16.0, 16.0);
    let mut head = a.cut_top(59.0);
    let (p, sub) = usage(st);
    let disabled = m.busy || m.prompting;
    let cleaned = m.freed.is_some();
    let label = if m.busy {
        tr("Cleaning…")
    } else if cleaned {
        tr("Clean again")
    } else {
        tr("Clean")
    };
    let button = head.cut_right(ui.p.measure(label, 14.0, 600) + 52.0).inset(0.0, 7.5);
    if disabled {
        ui.button(button, None, label, Kind::Normal, Act::None).glow = None;
    } else {
        ui.button(button, None, label, Kind::Primary, Act::Memory(M::Clean));
    }
    ui.text(&p, head.cut_top(42.0), 38.0, 600, c.text);
    ui.text(&sub, head, 13.0, if cleaned { 600 } else { 400 }, if cleaned { c.text } else { c.dim });
    a.cut_top(14.0);
    strip(ui, a.cut_top(44.0));
    if !notice(st).is_empty() {
        ui.text(notice(st), a.cut_top(22.0).offset(2.0, 3.0), 12.0, 400, c.dim);
    }
    if !m.open && !st.top.is_empty() {
        a.cut_top(10.0);
        let h = (a.h - 60.0).max(0.0);
        if h < app_height(st) - 10.0 {
            ui.out.body = Some((a.cut_top(h), app_height(st) - 10.0));
        } else {
            apps(ui, a.cut_top(h));
        }
    }
    a.cut_top(8.0);
    let row = a.cut_top(52.0);
    ui.card(row);
    let mut r = row.inset(14.0, 0.0);
    ui.icon(g::DEEP, r.cut_left(16.0), 16.0, c.text);
    r.cut_left(12.0);
    ui.icon(if m.open { g::UP } else { g::DOWN }, r.cut_right(14.0), 12.0, c.text);
    let n = st.cfg.memory.parts.count_ones();
    let detail = if !m.open {
        tr("Everything Mem Reduct cleans").into()
    } else if n == 6 {
        tr("Six of eight parts are on").into()
    } else {
        tr("{} of 8 enabled").replace("{}", &n.to_string())
    };
    ui.text(tr("Deep clean"), r.offset(0.0, -7.5), 13.0, 600, c.text);
    ui.text(&detail, r.offset(0.0, 8.0), 11.5, 400, c.dim);
    let s = ui.spot(row, tr("Deep clean"), 16.0, Act::Memory(M::Fold));
    s.detail = detail;
    s.role = Role::Toggle(m.open);
    if m.open {
        a.cut_top(8.0);
        if a.h < OPTIONS {
            ui.out.body = Some((a, OPTIONS));
        } else {
            options(ui, a);
        }
    }
}

fn strip(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let (total, used) = (st.stats.mem_total, st.stats.mem_used);
    let fractions = shares(total, used, st.top.iter().map(|p| p.memory));
    let mut a = r;
    ui.plate(r, 14.0, Finish::Well);
    // Keep the same number of plates even if an app disappears, so each boundary glides.
    let first = fractions.iter().position(|f| *f > 0.0).unwrap_or(0);
    for (i, f) in fractions.into_iter().enumerate() {
        let mut slice = a.cut_left(f * r.w);
        let show_icon = slice.w > 21.0;
        slice.cut_right(2.0f32.min(slice.w * 0.45));
        let icon = st.top.get(i).filter(|_| i < 5).and_then(|p| st.icon(&p.exe));
        let color = if i == 5 { c.solid.mix(c.text, 0.31) } else { c.solid.mix(icon.as_ref().and_then(|b| b.accent()).unwrap_or(c.accent), 0.42) };
        if i == first {
            ui.plate(slice, 14.0, Finish::Colour(color));
            let mut end = slice;
            end.cut_left(slice.w / 2.0);
            ui.plate(end, 0.0, Finish::Colour(color));
        } else {
            ui.plate(slice, 0.0, Finish::Colour(color));
        }
        if i == 5 {
            let label = tr("Everything else");
            if slice.w >= ui.p.measure(label, 11.5, 600) + 4.0 {
                ui.center(label, slice, 11.5, 600, c.text);
            }
        } else if let Some(b) = icon.filter(|_| show_icon) {
            ui.p.image_fit(&b, slice.center(20.0, 20.0), 1.0);
        }
    }
    if let Some(before) = st.memory.before.filter(|n| *n > used && total > 0) {
        let end = r.x + r.w * before.min(total) as f32 / total as f32;
        ui.p.hatch(rect(a.x, a.y, end - a.x, a.h), c.text.alpha(0.16));
        ui.p.fill(rect(end - 2.0, a.y, 2.0, a.h), 0.0, c.dim);
    }
}

fn app_height(st: &State) -> f32 {
    if st.top.is_empty() {
        0.0
    } else {
        10.0 + 38.0 * st.top.len().min(5) as f32
    }
}

pub fn apps(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    for app in st.top.iter().take(5) {
        let mut r = a.cut_top(38.0).inset(6.0, 0.0);
        let icon = r.cut_left(22.0).center(22.0, 22.0);
        if let Some(b) = st.icon(&app.exe) {
            ui.p.image_fit(&b, icon, 1.0);
        } else {
            ui.icon(g::WINDOW, icon, 16.0, c.dim);
        }
        r.cut_left(10.0);
        let name = st.app_name(&app.exe);
        let amount = bytes(app.memory);
        ui.right(&amount, r.cut_right(58.0), 13.0, 600, c.text);
        if app.exe.eq_ignore_ascii_case(&st.memory.front) {
            r.cut_right(10.0);
            let label = tr("In front, left alone");
            ui.right(label, r.cut_right(ui.p.measure(label, 12.0, 400) + 2.0), 12.0, 400, c.dim);
        } else {
            let button = r.cut_right(36.0).center(34.0, 34.0);
            let act = if st.memory.busy || st.memory.prompting { Act::None } else { Act::Memory(M::App(app.exe.clone())) };
            ui.icon_button(button, g::CLEAN, &format!("{} {name}", tr("Clean")), act).detail = amount;
        }
        ui.text(&name, r.inset(0.0, 0.0), 13.0, 400, c.text);
    }
}

pub fn options(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let m = st.cfg.memory;
    let parts = [
        (APPS, tr("Apps")),
        (FILE_CACHE, tr("File cache")),
        (WRITES, tr("Waiting disk writes")),
        (REGISTRY, tr("Registry cache")),
        (COMBINE, tr("Identical pages")),
        (LOW, tr("Low priority cache")),
        (STANDBY, tr("All standby cache")),
        (MODIFIED, tr("Modified pages")),
    ];
    for pair in parts.as_chunks::<2>().0 {
        for (&(bit, name), r) in pair.iter().zip(a.cut_top(42.0).columns(2, 8.0)) {
            let on = m.parts & bit != 0;
            let warn = bit == MODIFIED || bit == STANDBY;
            ui.plate(r, 13.0, if on { Finish::Soft } else { Finish::Plain });
            let mut q = r.inset(13.0, 0.0);
            if on {
                ui.icon(g::CHECK, q.cut_right(14.0), 14.0, c.on_accent);
            }
            ui.text(name, q.offset(0.0, if warn { -7.5 } else { 0.0 }), 12.5, 600, c.text);
            if warn {
                ui.text(tr("May stutter"), q.offset(0.0, 7.5), 11.5, 400, c.dim);
            }
            let act = if st.memory.prompting { Act::None } else { Act::Memory(M::Part(bit)) };
            let spot = ui.spot(r, name, 13.0, act);
            spot.role = Role::Toggle(on);
            if warn {
                spot.detail = tr("May stutter").into();
            }
        }
        a.cut_top(8.0);
    }
    for (label, value, act, switch) in [
        (tr("When memory is above"), format!("{}%", m.percent), M::Percent, Some((m.above, M::Above))),
        (tr("Every"), format!("{} min", m.minutes), M::Minutes, Some((m.every, M::Every))),
        (tr("Shortcut"), if m.shortcut { "Ctrl+F1" } else { tr("None") }.into(), M::Shortcut, None),
    ] {
        let mut r = a.cut_top(36.0).inset(6.0, 0.0);
        let toggle = switch.map(|(on, act)| (r.cut_right(54.0), on, act));
        let q = r.cut_right(ui.p.measure(&value, 13.0, 600) + 22.0).inset(0.0, 5.0);
        ui.text(label, r, 13.0, 400, c.text);
        ui.plate(q, 9.0, Finish::Plain);
        ui.center(&value, q, 13.0, 600, c.text);
        ui.spot(q, label, 9.0, Act::Memory(act)).detail = value;
        if let Some((r, on, act)) = toggle {
            ui.toggle(r, 0.0, 12.0, on, label, Act::Memory(act));
        }
    }
}
