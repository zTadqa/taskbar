//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const COLS: usize = 6;
const TILE: f32 = 92.0;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;

/// What is pinned in Start: the user's choice, or else the taskbar's pins.
pub fn pinned(st: &State) -> &[String] {
    st.cfg.bar.start_pins.as_deref().unwrap_or_else(|| st.pins())
}
/// Keep secondary shortcuts searchable and pinnable without crowding the app grid.
pub fn primary(app: &smooth_platform::apps::App) -> bool {
    let name = app.name.as_str();
    let path = std::path::Path::new(&app.target);
    if path.extension().is_some_and(|ext| ["msc", "cmd", "bat", "ps1", "vbs", "py", "pyw", "url", "chm", "html", "txt", "pdf"].iter().any(|x| ext.eq_ignore_ascii_case(x))) {
        return false;
    }
    if matches!(
        name,
        "Resource Monitor"
            | "Event Viewer"
            | "iSCSI Initiator"
            | "Windows Tools"
            | "Performance Monitor"
            | "Computer Management"
            | "Debuggable Package Manager"
            | "Local Security Policy"
            | "Task Scheduler"
            | "Services"
            | "Telemetry Log for Office"
            | "Windows Defender Firewall with Advanced Security"
            | "Windows Memory Diagnostic"
            | "System Configuration"
            | "System Information"
            | "Disk Cleanup"
            | "Defragment and Optimize Drives"
            | "Windows App Cert Kit"
            | "Windows Software Development Kit"
            | "Get Help"
            | "Get Started"
            | "Feedback Hub"
            | "Steam Support Center"
            | "Git CMD"
            | "Git GUI"
    ) {
        return false;
    }
    if ["Install Additional Tools", "Uninstall ", "IDLE (Python", "Application Verifier (", "ODBC Data Sources", "Git FAQs", "Sample ", "Documentation for "].iter().any(|p| name.starts_with(p))
        || name.contains(" Module Docs")
        || name.ends_with(" documentation")
        || name.ends_with(" website")
        || name.contains("Command Prompt for VS")
        || name.starts_with("Developer PowerShell for VS")
        || name.ends_with(" command prompt")
    {
        return false;
    }
    true
}

fn listed(st: &State) -> impl Iterator<Item = &smooth_platform::apps::App> {
    // Keep PowerShell's search ranking intact by filtering only the grid.
    st.apps.iter().take(if st.cfg.search.all_apps { st.apps.len() } else { 0 }).filter(|app| {
        if !primary(app) {
            return false;
        }
        let mut words = app.name.split_whitespace();
        let first = words.next().unwrap_or_default();
        let tool = if first.eq_ignore_ascii_case("Windows") { words.next().unwrap_or_default() } else { first };
        let exe = std::path::Path::new(&app.target).file_name().unwrap_or_default();
        !["powershell", "powershell_ise", "pwsh"].iter().any(|n| tool.eq_ignore_ascii_case(n)) && !["powershell.exe", "powershell_ise.exe", "pwsh.exe"].iter().any(|n| exe.eq_ignore_ascii_case(n))
    })
}

#[test]
fn app_grid_keeps_launchers_and_skips_tool_shortcuts() {
    for (name, target, show) in [
        ("Excel", "EXCEL.EXE", true),
        ("ChatGPT", "", true),
        ("File Explorer", "", true),
        ("Git Bash", "git-bash.exe", true),
        ("Install Additional Tools for Node.js", "", false),
        ("IDLE (Python 3.12 64-bit)", "pythonw.exe", false),
        ("Resource Monitor", "perfmon.exe", false),
        ("Services", "services.msc", false),
        ("Instructions", "manual.pdf", false),
    ] {
        assert_eq!(primary(&smooth_platform::apps::App { name: name.into(), target: target.into(), ..Default::default() }), show, "{name}");
    }
}

#[test]
fn app_grid_hides_powershell_but_search_can_launch_it() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
    let mut st = State::new(Default::default(), look);
    st.cfg.search.all_apps = true;
    for (name, target) in [
        ("Windows PowerShell", ""),
        ("Windows PowerShell (x86)", ""),
        ("Windows PowerShell ISE", ""),
        ("Windows PowerShell ISE 5.1 (x86)", ""),
        ("PowerShell 7 (x64)", ""),
        ("pwsh", ""),
        ("Shell", r"C:\Tools\PWSH.EXE"),
        ("Editor", "powershell_ise.exe"),
        ("Console", "powershell.exe"),
        ("Windows Terminal", "wt.exe"),
    ] {
        st.apps.push(smooth_platform::apps::App { id: name.into(), name: name.into(), target: target.into(), ..Default::default() });
    }
    assert_eq!(listed(&st).map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Windows Terminal"]);
    for q in ["powershell", "pwsh"] {
        let hits = crate::search::results(&st, q);
        for app in st.apps.iter().filter(|a| a.name.to_lowercase().contains(q)) {
            assert!(hits.iter().any(|h| matches!(&h.act, Act::Launch(id) if id == &app.id)), "{}", app.name);
        }
    }
}

fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().take(ROWS).map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    let pins = pinned(st).len().div_ceil(COLS).clamp(1, 3) as f32;
    let recent = if st.cfg.search.recent { st.recent.len().min(6).div_ceil(2) as f32 } else { 0.0 };
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let apps = if listed(st).next().is_none() { 0.0 } else { 34.0 + 2.4 * TILE };
    let list = 30.0 + pins * TILE + if recent > 0.0 { 34.0 + recent * 48.0 } else { 0.0 } + apps;
    (640.0, (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let top = a.cut_top(48.0);
    ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    let apps = listed(st).count();
    let list = 30.0
        + pinned(st).len().div_ceil(COLS).max(1) as f32 * TILE
        + if recent(st) > 0 { 34.0 + recent(st).div_ceil(2) as f32 * 48.0 } else { 0.0 }
        + if apps == 0 { 0.0 } else { 34.0 + apps.div_ceil(COLS) as f32 * TILE };
    ui.out.body = Some((a, list));

    let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
    let me = foot.cut_left((ui.p.measure(name, 13.0, 600).ceil() + 51.0).min(260.0));
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    match st.portrait.as_ref().and_then(|p| st.icon(p)) {
        Some(b) => ui.p.image(&b, pic, 15.0, 1.0),
        None => {
            ui.glass(pic, 15.0, Finish::Tint);
            let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
            ui.center(&initial, pic, 13.5, 600, c.on_accent);
        }
    }
    ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), 13.0, 600, c.text);
    ui.spot(me.inset(-4.0, 1.0), tr("Account settings"), 19.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in [
        // Behind a menu, so that no single click turns the computer off.
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
        (g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
        (g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
    ] {
        let b = foot.cut_right(40.0);
        ui.icon_button(b.center(36.0, 36.0), gl, l, act).tip = Some(l.into());
    }
}
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}

/// A tile or recent file has just declared its spot. Its picture can arrive on its own.
fn picture(ui: &mut Ui, key: &str, r: Rect) {
    if !ui.p.sees(r) {
        if ui.ahead > 0.0 && ui.p.sees(r.offset(0.0, -ui.ahead)) {
            ui.st.icon(key);
        }
    } else if ui.ink.is_some() {
        ui.pictures.push((ui.out.spots.len() - 1, r, key.into()));
    } else {
        ui.picture_key(key, r);
    }
}

fn tile(ui: &mut Ui, r: Rect, id: &str, name: &str) {
    let q = r.inset(4.0, 3.0);
    ui.spot(q, name, 16.0, Act::Launch(id.into())).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    if !ui.p.sees(q) && (ui.ahead == 0.0 || !ui.p.sees(q.offset(0.0, -ui.ahead))) {
        return;
    }
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    picture(ui, key, rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    ui.center(name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    ui.text(tr("Pinned"), a.cut_top(30.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    let pins = pinned(st);
    if pins.is_empty() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    for row in pins.chunks(COLS) {
        for (id, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, id, &st.app_name(id));
        }
    }
    if recent(st) > 0 {
        ui.text(tr("Recent"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in st.recent[..recent(st)].chunks(2) {
            for ((name, path), mut r) in row.iter().zip(a.cut_top(48.0).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                ui.spot(r, name, 12.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                r.cut_left(8.0);
                picture(ui, path, r.cut_left(28.0).center(26.0, 26.0));
                r.cut_left(10.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }
    // The list takes a moment after the start.
    let apps: Vec<_> = listed(st).collect();
    if !apps.is_empty() {
        ui.text(tr("All apps"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    }
    for row in apps.chunks(COLS) {
        for (app, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, &app.id, &app.name);
        }
    }
}

// Only the search card needs more pixels than the tiles. Keep the usual icon until they arrive.
fn preview(ui: &Ui, id: &str, r: Rect) {
    if !ui.p.sees(r) {
        return;
    }
    let side = ui.st.icon(id).map_or_else(|| crate::icons::SIZE.load(std::sync::atomic::Ordering::Relaxed) as u32, |b| b.w.max(b.h));
    if side < (r.w * ui.p.scale).round() as u32 {
        let key = if ui.st.bare.borrow().contains(id) { ui.st.icon_target(id).unwrap_or(id) } else { id };
        if let Some(big) = ui.st.icon(&format!("preview:app:{key}")).filter(|p| p.w.max(p.h) > side) {
            return ui.ink(r, Ink::Picture(Drawn::Icon(big, 1.0)));
        }
    }
    ui.picture_key(id, r);
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut foot = a.cut_bottom(20.0);
    for (key, what) in [("Enter", tr("Open")), ("Ctrl + Enter", tr("As administrator")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close"))] {
        let w = ui.p.measure(key, 11.0, 600) + 12.0;
        let k = foot.cut_left(w);
        ui.glass(k, 6.0, Finish::Plain);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }
    a.cut_bottom(12.0);
    let mut side = a.cut_right(a.w * 0.4);
    a.cut_right(14.0);
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Search));
        return;
    }
    for (i, h) in st.results.iter().take(ROWS).enumerate() {
        let r = a.cut_top(ROW);
        let q = r.inset(0.0, 1.5);
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), 13.0, Act::Result(i));
        s.role = Role::Radio(i == st.selected);
        s.alt = match (&h.act, &h.icon) {
            (Act::Launch(id), _) => Act::Open(What::Menu(Menu::StartApp(id.clone()))),
            (_, IconRef::File(p)) => Act::Open(What::Menu(Menu::File(p.clone()))),
            _ => Act::None,
        };
        if i == st.selected && !ui.raise(q, 13.0) {
            continue;
        }
        let mut r = q.inset(10.0, 0.0);
        ui.picture(&h.icon, r.cut_left(30.0).center(28.0, 28.0));
        r.cut_left(12.0);
        let w = ui.p.measure(h.kind, 11.5, 400) + 4.0;
        ui.right(h.kind, r.cut_right(w), 11.5, 400, if i == st.selected { c.on_accent } else { c.faint });
        r.cut_right(8.0);
        if h.sub.is_empty() {
            ui.text(&h.title, r, 13.5, 600, c.text);
        } else {
            ui.text(&h.title, rect(r.x, r.y + 5.0, r.w, 20.0), 13.5, 600, c.text);
            ui.text(&h.sub, rect(r.x, r.y + 24.0, r.w, 17.0), 11.5, 400, if i == st.selected { c.on_accent } else { c.dim });
        }
    }
    let Some(h) = st.results.get(st.selected) else { return };
    ui.card(side);
    side = side.inset(14.0, 16.0);
    let file = matches!(h.icon, IconRef::File(_));
    let pic = side.cut_top(if file { 76.0 } else { 62.0 });
    match &h.icon {
        IconRef::File(p) => ui.picture(&IconRef::File(format!("preview:{p}")), pic.center(110.0, 72.0)),
        IconRef::App(id) => preview(ui, id, pic.center(58.0, 58.0)),
        i => ui.picture(i, pic.center(58.0, 58.0)),
    }
    side.cut_top(10.0);
    ui.center(&h.title, side.cut_top(24.0), 16.0, 600, c.text);
    ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, side.cut_top(20.0), 12.0, 400, c.dim);
    side.cut_top(12.0);
    ui.button(side.cut_top(36.0), None, tr("Open"), Kind::Primary, Act::Result(st.selected));
    for (gl, l, act) in &h.more {
        if side.h < LINE {
            break;
        }
        side.cut_top(2.0);
        let mut r = side.cut_top(32.0);
        let bad = *gl == g::DELETE;
        ui.spot(r, l, 10.0, act.clone());
        r.cut_left(10.0);
        ui.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}
