//! Draws any view into a file, without touching the screen: `smooth --render home out.png`.
//! Used to look at the interface while working on it, and for the pictures in the docs.
use crate::state::*;
use crate::ui::*;
use crate::{layout, views};
use smooth_compose::{Bitmap, Gfx, Painter};
use smooth_core::agents::{Agent, Phase};
use smooth_core::button::Button;
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::{Agents, Config, Island};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Sky, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::Event;
use smooth_core::release::{Note, Release, Version};
use smooth_core::removal::{Entry, Remove};
use smooth_core::stash::{Picture, Sort, StashKind};
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::{Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;
mod desktops;

/// How far a list is scrolled in the picture.
static SCROLL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// `what out.png [light] [pl] [scale=1.5] [scroll=300] [wall=picture.jpg] [accent=#rrggbb]`; with an accent the
/// picture is used as it is, so that several views can be put back into one scene.
pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let has = |f: &str| args.iter().any(|a| a == f);
        let val = |f: &str| args.iter().find_map(|a| a.strip_prefix(f)?.strip_prefix('='));
        smooth_core::i18n::set_polish(has("pl"));
        SCROLL.store(val("scroll").and_then(|s| s.parse().ok()).unwrap_or(0), Relaxed);
        let gfx = Gfx::new()?;
        let scale: f32 = val("scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let mut st = demo(!has("light"), val("wall"), val("accent").and_then(Color::parse));
        let name = args.first().map_or("bar", |s| s.as_str());
        if let Some(count) = match name {
            "wintab-1" => Some(1),
            "wintab-2" => Some(2),
            "wintab-4" | "wintab" => Some(4),
            _ => None,
        } {
            let out = args.get(1).map_or("out.png", String::as_str);
            return os::image::save_png(std::path::Path::new(out), &desktops::render(&gfx, &mut st, count, scale)?);
        }
        if name == "icons" {
            let out = args.get(1).map_or("out.png", String::as_str);
            return os::image::save_png(std::path::Path::new(out), &icons(&gfx, scale)?);
        }
        if name == "bench" {
            copy(&mut st);
            if let Some(glass) = val("live") {
                return crate::bench::live(&gfx, st, glass);
            }
            return crate::bench::run(&gfx, st, val("scale").map_or(1.25, |_| scale), val("cores").and_then(|n| n.parse().ok()), val("busy").and_then(|n| n.parse().ok()).unwrap_or(0));
        }
        if name == "layers" {
            let dir = std::path::PathBuf::from(args.get(1).map_or(".", |s| s.as_str()));
            let names: Vec<_> = args[2.min(args.len())..].iter().filter(|a| *a != "light" && *a != "pl" && !a.contains('=')).collect();
            // Sharp enough to be seen from up close.
            crate::icons::SIZE.store(256, Relaxed);
            let picture = |f: &str| val(f).and_then(|p| os::image::load(p, 512).ok()).map(|p| Bitmap::new(p.w, p.h, p.bgra));
            let mut icons = std::collections::HashMap::new();
            if let Some(b) = picture("icon") {
                icons.insert("Notes".to_string(), Some(b));
            }
            icons.insert(format!("{}{}", crate::icons::FACE, val("face").unwrap_or("")), picture("face"));
            let staged = || {
                let mut st = demo(!has("light"), None, val("accent").and_then(Color::parse));
                st.notes[0].face = val("face").map(|f| smooth_core::toast::Face { path: f.into(), round: true });
                if let Some(p) = val("cover").and_then(|p| os::image::load(p, 640).ok()) {
                    let tint = smooth_core::color::accent(&p.rgba());
                    st.cover = Some((Arc::new(p.clone()), Bitmap::new(p.w, p.h, p.bgra), tint));
                }
                st
            };
            return layers(&gfx, staged, icons, &dir, &names, scale);
        }
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            std::process::exit(2);
        };
        let out = args.get(1).cloned().unwrap_or("out.png".into());
        // The first pass finds out which pictures are needed.
        for pass in 0..2 {
            let button = match name {
                "button" => Some(Button::Near(None)),
                "button-ready" => Some(Button::Armed),
                "button-up" => Some(Button::Up),
                _ => None,
            };
            let (w, h, px) = paint(&gfx, &st, &list, button, scale)?;
            let wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
            if wanted.is_empty() || pass == 1 {
                os::image::save_png(std::path::Path::new(&out), &Pixels { w, h, bgra: px })?;
                break;
            }
            for k in wanted {
                let i = demo_icon(&gfx, &st, &k);
                if i.is_none() {
                    st.bare.borrow_mut().insert(k.clone());
                }
                st.icons.borrow_mut().insert(k, i);
            }
        }
        Ok(())
    }
}

// The sample Notes app is fictional and Store apps need not be installed on the render host.
fn demo_icon(gfx: &Gfx, st: &State, key: &str) -> Option<Rc<Bitmap>> {
    if let Some(p) = crate::icons::load(key).or_else(|| st.icon_target(key).and_then(crate::icons::load)) {
        return Some(Bitmap::new(p.w, p.h, p.bgra));
    }
    let glyph = match key {
        "Notes" => g::EDIT,
        "Microsoft.Paint_8wekyb3d8bbwe!App" => g::BRUSH,
        _ => return None,
    };
    let bgra = gfx.offscreen(64, 64, 1.0, |p| p.icon(glyph, p.area(), 50.0, st.pal.accent)).ok()?;
    Some(Bitmap::new(64, 64, bgra))
}

fn pick(st: &mut State, name: &str) -> Option<Vec<What>> {
    let page = |s: &str| Page::ALL.into_iter().find(|p| format!("{p:?}").to_lowercase() == s);
    let island = |s: &str| Island::ALL.iter().copied().find(|i| format!("{i:?}").to_lowercase() == s);
    Some(vec![match name {
        "bar" | "button" | "button-ready" | "button-up" => {
            st.cfg.bar.order.retain(|i| *i != Island::Memory);
            st.stats.mem_used = 984 * (1 << 30) / 100;
            st.stats.mem_total = 157 * (1 << 30) / 10;
            st.now = Date::new(2026, 12, 26).at(19 * 60 + 59);
            if let Some(b) = &mut st.battery {
                b.percent = 92;
            }
            return Some(vec![]);
        }
        "memory" | "memory-deep" | "memory-clean" => {
            memory(st, name);
            What::Widget(Island::Memory)
        }
        "settings-tidy" => {
            use os::tidy::startup::Entry;
            st.tidy.startup = Some(vec![
                Entry { name: "Notes".into(), icon: String::new(), switch: Some(smooth_core::tidy::Startup { name: "Notes".into(), folder: false, source: String::new(), bytes: None }) },
                Entry { name: "Windows Security".into(), icon: String::new(), switch: None },
            ]);
            st.tidy.sampled = true;
            st.tidy.temp = Some(1350 << 20);
            st.top = vec![os::stats::Process { exe: r"C:\Apps\Dropbox.exe".into(), cpu: 0.08, memory: 684 << 20, targets: vec![] }];
            What::Settings(Page::Tidy)
        }
        "home" => What::Home,
        "month" => {
            st.month = true;
            st.tab = Tab::Todo;
            What::Home
        }
        "notes" => {
            st.tab = Tab::Notes;
            What::Home
        }
        "start" => What::Start,
        "search" => {
            st.drafts.insert(Field::Search, TextBox::new("no"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "no");
            What::Start
        }
        "code" => What::Code,
        "update" | "updating" | "updated" | "stuck" => {
            st.update = new_version(name != "updated");
            match name {
                "updating" => st.update.stage = Stage::Fetching(0.46),
                "stuck" => st.update.stage = Stage::Failed(tr("What arrived is not what was published").into()),
                _ => {}
            }
            What::Update
        }
        "clips" | "clips-pictures" | "clips-search" | "clips-empty" | "shot" | "pill-shot" => {
            copy(st);
            if name.ends_with("pictures") {
                st.sort = Sort::Pictures;
            }
            if name.ends_with("search") {
                st.drafts.insert(Field::Clips, TextBox::new("the"));
            }
            if name.ends_with("empty") {
                st.stash = Default::default();
            }
            st.field = Some(Field::Clips);
            st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
            st.selected = st.newest();
            match name {
                "shot" => What::Shot,
                "pill-shot" => {
                    (st.track, st.code) = (None, None);
                    What::Island(Island::Pill)
                }
                _ => What::Clips,
            }
        }
        "about" => {
            st.update = new_version(true);
            What::Settings(Page::About)
        }
        "news-bar" | "news-quick" => {
            st.update = new_version(true);
            if name == "news-bar" {
                return Some(vec![]);
            }
            What::Quick(Quick::Main)
        }
        "newer" => {
            st.update = new_version(true);
            What::Home
        }
        "switcher" => What::Switcher,
        "toast" | "toast-long" | "toast-plain" | "toasts" => {
            let soon = Instant::now() + Duration::from_secs(60);
            let from = st.notes[0].clone();
            let note = |title: &str, body: &str, app: &str| os::notify::Note { app: app.into(), aumid: app.into(), title: title.into(), body: body.into(), ..from.clone() };
            // Somebody with a face, whatever picture Windows comes with.
            let ada = os::notify::Note {
                face: Some(smooth_core::toast::Face { path: r"C:\Windows\Web\Wallpaper\ThemeB\img25.jpg".into(), round: true }),
                ..note("Ngọc Ánh", "tối nay 8h vào game nha", "MSEdge")
            };
            let long = note(
                "Nhóm chụp ảnh cuối tuần ở vùng ngoại ô (kênh chung, mọi người đọc giúp)",
                "Mai cả nhóm gặp ở quán cũ lúc chín giờ, nhớ mang theo máy ảnh, chân máy và pin sạc đầy. Ai tới trễ thì nhắn trước một tiếng để còn đổi cảnh quay.",
                "MSEdge",
            );
            let plain = os::notify::Note { aumid: String::new(), ..note("Backup finished", "", "Backup") };
            for n in match name {
                "toast" => vec![ada],
                "toast-long" => vec![long],
                "toast-plain" => vec![plain],
                _ => vec![ada, long, plain],
            } {
                st.deal(n, soon);
            }
            return Some(st.cards.iter().map(|c| What::Toast(c.n)).collect());
        }
        "windows" => What::Windows("Notes".into()),
        "media-preview" | "media-paused" => {
            let id = "MSEdge";
            st.players.push(os::media::Player { key: 1, app: id.into(), playing: name == "media-preview", can_play_pause: true, can_prev: true, can_next: true });
            st.owner.insert(401, id.into());
            st.wins
                .push(os::wins::Win { hwnd: 401, title: "Northern Lights – The Quiet Hours".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: true, monitor: 1, size: (1920, 1125) });
            What::Windows(id.into())
        }
        "carried" => What::Carried(61),
        "slit" | "slit-out" | "slit-rest" => {
            st.slit = (name != "slit-rest").then_some(1);
            if name != "slit" {
                st.wins.iter_mut().for_each(|w| w.minimized = true);
                st.hidden = st.wins.iter().map(|w| w.hwnd).collect();
            }
            return Some(vec![]);
        }
        "quick" => What::Quick(Quick::Main),
        "tray-quick" | "tray-pins" | "tray-bar" => {
            for (id, label) in [
                (r"C:\Windows\explorer.exe", "Explorer"),
                (r"C:\Windows\System32\notepad.exe", "Notepad"),
                (r"C:\Windows\System32\Taskmgr.exe", "Task Manager"),
                ("MSEdge", "Microsoft Edge"),
                (r"C:\Windows\System32\SnippingTool.exe", "Snipping Tool"),
                (r"C:\Windows\System32\mstsc.exe", "Remote Desktop"),
            ] {
                let Some(p) = crate::icons::load(id) else { continue };
                let i = st.tray.len();
                // Programs send all sizes.
                let p = [p.shrink(20, 20), p.shrink(16, 16), p.shrink(24, 24)].get(i).cloned().unwrap_or(p);
                st.icons.borrow_mut().insert(format!("tray:{i}"), Some(Bitmap::new(p.w, p.h, p.bgra.clone())));
                let mut icon = os::tray::Icon::default();
                icon.tip = label.into();
                icon.pin_key = id.into();
                icon.image = Some(Arc::new(p));
                st.tray.push(icon);
                if matches!(i, 0 | 2 | 3) {
                    st.cfg.bar.toggle_tray_pin(id);
                }
            }
            match name {
                "tray-bar" => {
                    st.cfg.bar.order.retain(|i| !matches!(i, Island::Wallpaper | Island::Github | Island::Ai));
                    st.tasks.retain(|t| matches!(t.id.as_str(), "Microsoft.Windows.Explorer" | "MSEdge" | "Notes"));
                    st.code = None;
                    return Some(vec![]);
                }
                "tray-quick" => What::Quick(Quick::Main),
                _ => What::Quick(Quick::Tray),
            }
        }
        "wifi" => What::Quick(Quick::Wifi),
        "bluetooth" => What::Quick(Quick::Bluetooth),
        "mixer" | "mixer-empty" => {
            st.mixer = true;
            if name == "mixer-empty" {
                st.sound.sessions.clear();
            }
            What::Quick(Quick::Main)
        }
        "sound" => What::Quick(Quick::Sound),
        "power" => What::Quick(Quick::Power),
        "weather" => What::Weather,
        "menu" => What::Menu(Menu::App("Notes".into())),
        "menu-start" => What::Menu(Menu::StartApp("Notes".into())),
        "menu-uninstall" => What::Menu(Menu::Uninstall("Notes".into())),
        "tip" => What::Tip("Visual Studio Code".into()),
        "welcome0" => What::Welcome(0),
        "welcome1" => What::Welcome(1),
        "welcome2" => What::Welcome(2),
        _ => match name.split_once('-') {
            Some(("settings", p)) => What::Settings(page(p)?),
            Some(("widget", "tray")) => {
                pick(st, "tray-bar")?;
                What::Island(Island::Tray)
            }
            Some(("widget", i)) => match island(i)? {
                i @ (Island::Status | Island::Pill) => What::Island(i),
                i => What::Widget(i),
            },
            Some(("pill", mode)) => {
                if mode != "music" {
                    st.track = None;
                }
                let soon = Instant::now() + Duration::from_secs(60);
                match mode {
                    "toast" => st.toast = st.notes.first().map(|n| Toast { note: n.clone(), until: soon, to: To::Sender }),
                    "agent" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Question)]),
                    "agents" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Working), agent("Release notes", Phase::Working)]),
                    "code" => {}
                    "volume" => st.volume_until = Some(soon),
                    "timer" => st.timer = Some(Timer { total: 1500, ends: Instant::now() + Duration::from_secs(1112), paused: None, focus: true }),
                    _ => {}
                }
                st.cfg.alerts.agents = Agents::All;
                if mode != "code" {
                    st.code = None;
                }
                if matches!(mode, "agent" | "agents" | "idle") {
                    st.events.clear();
                }
                if mode == "next" {
                    st.events[0].start = st.now + 720;
                }
                What::Island(Island::Pill)
            }
            _ => return None,
        },
    }])
}

/// Five sample icons from the approved sketch, independent of the apps installed here.
fn memory(st: &mut State, name: &str) {
    let after = name == "memory-clean";
    const GB: u64 = 1 << 30;
    const MB: u64 = 1 << 20;
    let before = 984 * GB / 100;
    st.stats.mem_total = 157 * GB / 10;
    st.stats.mem_used = if after { 654 * GB / 100 } else { before };
    st.memory.open = name == "memory-deep";
    st.memory.installed = true;
    st.memory.before = after.then_some(before);
    st.memory.freed = after.then_some(before - st.stats.mem_used);
    st.memory.front = "Roblox".into();
    let apps = [("Claude", 21 * GB / 10, 700 * MB), ("Microsoft Edge", GB, 300 * MB), ("Codex", 500 * MB, 200 * MB), ("Discord", 250 * MB, 100 * MB), ("Roblox", 140 * MB, 140 * MB)];
    st.top = apps.into_iter().map(|(exe, a, b)| os::stats::Process { targets: vec![], exe: exe.into(), cpu: 0.0, memory: if after { b } else { a } }).collect();
    if let Ok(sheet) = os::image::decode(include_bytes!("memory-icons.png"), 0) {
        for (app, icon) in st.top.iter().zip(sheet.bgra.as_chunks::<{ 24 * 24 * 4 }>().0) {
            st.icons.borrow_mut().insert(app.exe.clone(), Some(Bitmap::new(24, 24, icon.to_vec())));
        }
    }
}

/// Somebody has been copying for a while; the pictures are the ones Windows comes with.
fn copy(st: &mut State) {
    let utc = os::util::now();
    let mut put = |k, ago, p| {
        st.stash.push(k, utc - ago, p);
    };
    let mut at = 86400 * 3;
    for (i, name) in [
        "Screen\\img105",
        "Wallpaper\\ThemeB\\img25",
        "Wallpaper\\ThemeC\\img30",
        "Screen\\img104",
        "Wallpaper\\ThemeD\\img33",
        "Wallpaper\\ThemeA\\img21",
        "Wallpaper\\Windows\\img19",
        "Screen\\img101",
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("C:\\Windows\\Web\\{name}.jpg");
        if let Ok(Pixels { w, h, .. }) = os::image::load(&path, 4096) {
            let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
            put(StashKind::Image(path), at, Some(Picture { w, h, bytes, shot: i % 2 == 1 }));
            at /= 3;
        }
    }
    put(StashKind::Text("#2f7cf6".into()), 400, None);
    put(
        StashKind::Text("The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk.\n\nThe boat leaves from the second pier.".into()),
        200,
        None,
    );
    put(StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), r"C:\Windows\win.ini".into()]), 120, None);
    put(StashKind::Text("https://www.rust-lang.org/learn".into()), 50, None);
    if let Some(i) = st.stash.items.iter().find(|i| i.shot()) {
        st.shot = Some(Shot { id: i.id, until: Instant::now() + Duration::from_secs(60), away: false });
    }
}

/// The parts of views, each in a file of its own and without the glass, for putting them together elsewhere.
/// `layers.json` says where everything goes. A view can have a value: `pill-volume:0.4`, `search:timer 10`.
fn layers(gfx: &Rc<Gfx>, demo: impl Fn() -> State, mut icons: std::collections::HashMap<String, Option<Rc<Bitmap>>>, dir: &std::path::Path, names: &[&String], scale: f32) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    let sh = &gfx.shared;
    let four = |r: Rect| serde_json::json!([r.x, r.y, r.w, r.h]);
    let hex = |c: Color| serde_json::json!([c.r, c.g, c.b, c.a]);
    let mut all = serde_json::Map::new();
    for (n, full) in names.iter().enumerate() {
        let (name, value) = full.split_once(':').unwrap_or((full, ""));
        let mut st = demo();
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            continue;
        };
        let number = value.parse::<f32>().ok();
        match (name, number) {
            ("pill-volume", Some(v)) => st.sound.volume = v,
            ("pill-timer", Some(v)) => st.timer = Some(Timer { total: 600, ends: Instant::now(), paused: None, focus: false }).map(|t| Timer { ends: t.ends + Duration::from_secs_f32(v), ..t }),
            ("switcher", Some(v)) => {
                st.selected = v as usize;
                st.switch.truncate(6);
            }
            ("search", _) if !value.is_empty() => {
                st.drafts.insert(Field::Search, TextBox::new(value));
                st.results = crate::search::results(&st, value);
                st.selected = 0;
            }
            _ => {}
        }
        let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        if matches!(list.first(), Some(What::Widget(Island::Apps))) {
            ctx.apps = 3;
        }
        let whole = list.is_empty();
        let parts: Vec<(What, Rect)> = if whole {
            layout::islands(&st, sh, &mut ctx, None).into_iter().map(|(i, r)| (What::Island(i), r)).collect()
        } else {
            let s = views::size(&st, sh, ctx, &list[0]);
            vec![(list[0].clone(), rect(0.0, 0.0, s.0, s.1))]
        };
        for (what, r) in parts {
            let key = match &what {
                What::Island(i) if whole => format!("{full}/{}", format!("{i:?}").to_lowercase()),
                _ => full.to_string(),
            };
            let file = |k: &str| format!("{n}{}{k}.png", if whole { key.rsplit('/').next().unwrap_or("") } else { "" });
            let mut out = Out::default();
            // Twice: the first time finds out which pictures are needed.
            for _ in 0..2 {
                st.icons.borrow_mut().extend(icons.clone());
                let (w, h) = ((r.w * scale).ceil() as u32, (r.h * scale).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale, |p| {
                    p.inner(rect(0.0, 0.0, r.w, r.h), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        views::draw(&mut ui, &what);
                        out = ui.out;
                    });
                    if let Some((a, h)) = out.body {
                        p.clip(a);
                        p.inner(rect(a.x, a.y, a.w, h), |p| views::body(&mut Ui::new(p, &st, ctx), &what));
                        p.unclip();
                    }
                })?;
                os::image::save_png(&dir.join(file("")), &Pixels { w, h, bgra })?;
                for k in st.wanted.borrow_mut().drain() {
                    icons.entry(k.clone()).or_insert_with(|| demo_icon(gfx, &st, &k));
                }
            }
            let mut sprites = vec![];
            for (i, s) in out.sprites.iter().enumerate() {
                let (w, h) = ((s.r.w * scale * 1.5).ceil() as u32, (s.r.h * scale * 1.5).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale * 1.5, |p| draw_sprite(p, &st.pal, &s.draw, p.area()))?;
                let name = file(&format!("-{i}"));
                os::image::save_png(&dir.join(&name), &Pixels { w, h, bgra })?;
                sprites.push(serde_json::json!({ "key": s.key, "at": four(s.r), "file": name }));
            }
            let view = serde_json::json!({
                "file": file(""), "at": four(r), "radius": views::radius(&what, r.h), "sprites": sprites,
                "wave": out.wave.map(|(r, c)| serde_json::json!({ "at": four(r), "colour": hex(c) })),
                "caret": out.caret.map(four),
                "windows": out.thumbs.iter().map(|(h, r)| serde_json::json!({ "id": h, "at": four(*r) })).collect::<Vec<_>>(),
                "spots": out.spots.iter().map(|s| serde_json::json!({ "name": s.label, "at": four(s.r) })).collect::<Vec<_>>(),
            });
            all.insert(key, view);
        }
        let p = &st.pal;
        all.insert("palette".into(), serde_json::json!({ "accent": hex(p.accent), "text": hex(p.text), "dim": hex(p.dim), "rim": hex(p.rim), "top": hex(p.tint.0), "bottom": hex(p.tint.1) }));
    }
    let _ = std::fs::write(dir.join("layers.json"), serde_json::Value::Object(all).to_string());
    Ok(())
}

fn new_version(newer: bool) -> Update {
    let own = Version::own();
    let item = |t: &str| Note::Item(t.into());
    let notes = vec![
        Note::Head("New".into()),
        item("Smooth updates itself: the pill tells when there is a new version, one click brings it."),
        item("Windows can be moved to another screen by dragging their preview."),
        Note::Head("Better".into()),
        item("Alt+Tab lays windows out wider than tall."),
        item("Notifications show the picture of whoever wrote."),
    ];
    let version = if newer { Version(own.0, own.1 + 1, 0) } else { own };
    let release = Release { version, notes, url: String::new(), api: String::new(), size: 1, sum: String::new(), page: String::new() };
    Update { release: Some(release), stage: Stage::Rest, looked: Some(Date::new(2026, 5, 14).at(16 * 60)) }
}

fn agent(title: &str, phase: Phase) -> Agent {
    Agent { id: title.into(), title: title.into(), project: "Notes".into(), run: String::new(), phase }
}

fn glass(p: &mut Painter, st: &State, r: Rect, w: &What) {
    let radius = views::radius(w, r.h);
    let pal = views::glass_palette(st, w);
    if st.cfg.look.shadow {
        for i in (1..=14).rev() {
            let g = i as f32 * 1.6;
            p.fill(rect(r.x - g, r.y - g + 5.0, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(if st.pal.dark { 0.018 } else { 0.007 }));
        }
    }
    p.fill_gradient(r, radius, &[(0.0, pal.tint.0), (1.0, pal.tint.1)], false);
    if st.cfg.look.rim {
        p.stroke(r, radius, 1.0, pal.rim);
    }
}

/// One view the way the compositor would show it.
pub fn view(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect) -> Out {
    let mut out = Out::default();
    p.inner(r, |p| {
        let mut ui = Ui::new(p, st, ctx);
        if matches!(w, What::Quick(_)) {
            // What moves lies under the painting, as it does on screen: learn first what that is.
            ui.live = Live::Under;
            ui.p.clip(Rect::default());
            views::draw(&mut ui, w);
            ui.p.unclip();
            for q in std::mem::take(&mut ui.out).plates {
                q.paint(ui.p);
            }
        }
        views::draw(&mut ui, w);
        out = ui.out;
        if let Some((r, _)) = out.chosen {
            p.grown(r, growth(r), |p| views::draw(&mut Ui { aloft: true, ..Ui::new(p, st, ctx) }, w));
        }
        for s in &out.sprites {
            draw_sprite(p, &st.pal, &s.draw, s.r);
        }
        if let Some((r, c)) = out.wave {
            for i in 0..5 {
                let h = r.h * [0.45, 0.8, 1.0, 0.6, 0.3][i];
                p.fill(rect(r.x + i as f32 * 5.6, r.cy() - h / 2.0, 3.4, h), 1.7, c);
            }
        }
        if let Some((r, t, s)) = &out.marquee {
            p.text(t, *r, *s);
        }
        if let Some(r) = out.caret {
            p.fill(r, 0.8, st.pal.accent);
        }
        for (i, (_, r)) in out.thumbs.iter().enumerate() {
            // The picture of the chosen window grows with its tile.
            let k = out.chosen.map(|c| c.0).filter(|c| c.contains(r.cx(), r.cy()));
            let r = &k.map_or(*r, |c| rect(c.cx() + (r.x - c.cx()) * growth(c), c.cy() + (r.y - c.cy()) * growth(c), r.w * growth(c), r.h * growth(c)));
            let a = if out.chosen.is_some() && k.is_none() { smooth_compose::thumbs::DIM } else { 1.0 };
            if st.switch_mode == SwitchMode::WinTab {
                desktops::picture(p, *r, i, a);
            } else {
                p.fill_gradient(*r, crate::ui::SHOT * k.map_or(1.0, growth), &[(0.0, rgb(0x2b3350).alpha(a)), (1.0, rgb(0x10131f).alpha(a))], false);
            }
        }
        if let Some((r, h)) = out.body {
            p.clip(r.inset(-8.0, if h > r.h { 0.0 } else { -8.0 }));
            p.inner(rect(r.x, r.y - (SCROLL.load(Relaxed) as f32).min((h - r.h).max(0.0)), r.w, h), |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::body(&mut ui, w);
                let o = ui.out;
                if let Some((r, _)) = o.chosen {
                    p.grown(r, growth(r), |p| views::body(&mut Ui { aloft: true, ..Ui::new(p, st, ctx) }, w));
                }
                for m in &o.meters {
                    if let Some(r) = m.fill() {
                        smooth_compose::parts::Plate::new(r, r.h / 2.0, Finish::Colour(m.color), &st.pal).paint(p);
                    }
                    m.say(p, m.at);
                }
                if let Some(c) = o.caret {
                    p.fill(c, 0.8, st.pal.accent);
                }
            });
            p.unclip();
        }
    });
    out
}
fn paint(gfx: &Rc<Gfx>, st: &State, list: &[What], button: Option<Button>, scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    let sh = &gfx.shared;
    let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    if matches!(list.first(), Some(What::Widget(Island::Apps))) {
        ctx.apps = 3;
    }
    const WIDE: f32 = 440.0;
    let cards = layout::corner(st.cfg.bar.edge, WIDE, list.iter().map(|x| views::size(st, sh, ctx, x)));
    let (w, h) = match list.first() {
        None => (1920.0, 130.0),
        // The corner they are in.
        Some(What::Toast(_)) => (WIDE, cards.last().map_or(0.0, |r| r.bottom()) + 40.0),
        Some(x) => {
            let s = views::size(st, sh, ctx, x);
            (s.0 + 80.0, s.1 + 80.0)
        }
    };
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let px = gfx.offscreen(pw, ph, scale, |p| {
        match &st.wallpaper {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
        }
        match list.first() {
            None => {
                let all = layout::islands(st, sh, &mut ctx, None);
                if let Some(b) = button {
                    crate::button::preview(p, st, Ctx { h, ..ctx }, b);
                }
                for (i, r) in all.into_iter().filter(|_| button.is_none_or(|b| b == Button::Up)) {
                    let r = r.offset(0.0, h - ctx.h);
                    let what = What::Island(i);
                    glass(p, st, r, &what);
                    view(p, st, ctx, &what, r);
                }
            }
            Some(What::Toast(_)) => {
                for (x, r) in list.iter().zip(&cards) {
                    glass(p, st, *r, x);
                    view(p, st, ctx, x, *r);
                }
            }
            Some(x) => {
                let r = rect(40.0, 40.0, w - 80.0, h - 80.0);
                glass(p, st, r, x);
                view(p, st, ctx, x, r);
            }
        }
    })?;
    Ok((pw, ph, px))
}

/// A made-up day, so that every view has something to show.
fn demo(dark: bool, wall: Option<&str>, accent: Option<Color>) -> State {
    let mut cfg = Config::default();
    cfg.general.name = "Ada".into();
    cfg.bar.order = vec![Island::Wallpaper, Island::Github, Island::Cpu, Island::Memory, Island::Status, Island::Pill, Island::Apps, Island::Ai, Island::Disk];
    cfg.weather.on = true;
    cfg.weather.town = Some(Town { name: "Kraków".into(), region: "Małopolskie, Polska".into(), lat: 50.0, lon: 20.0 });
    cfg.feeds.github = "ada".into();
    cfg.bar.hidden_apps = vec!["Hidden".into()];
    cfg.alerts.discord = smooth_core::config::Discord { only: true, servers: vec!["Night Riders".into()], always: true };
    let mut st = State::new(cfg, os::util::SystemLook { dark, transparency: true, animations: true, h24: true, polish: false, accent: None });
    let day = Date::new(2026, 5, 14);
    (st.now, st.day) = (day.at(16 * 60 + 29), day);
    st.user = "Ada Nowak".into();
    let picture = match wall {
        Some(f) => os::image::load(f, if accent.is_some() { 4096 } else { 480 }).ok(),
        None => None,
    };
    if let (None, Some(a)) = (&picture, accent) {
        st.accent = a;
        st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
    }
    if let Some(mut p) = picture {
        match accent {
            Some(a) => {
                st.accent = a;
                st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
            }
            None => {
                st.accent = smooth_core::color::accent(&p.rgba()).unwrap_or(st.accent);
                p.blur(9);
            }
        }
        st.wallpaper = Some(Bitmap::new(p.w, p.h, p.bgra));
    }
    st.pal = Palette::new(dark, st.accent, st.cfg.look.tint);
    let app = |id: &str, name: &str, t: &str| os::apps::App { id: id.into(), name: name.into(), target: t.into(), ..Default::default() };
    st.apps = vec![
        app("Microsoft.Windows.Explorer", "Explorer", r"C:\Windows\explorer.exe"),
        app("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad", r"C:\Windows\notepad.exe"),
        app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculator", r"C:\Windows\System32\calc.exe"),
        app("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint", ""),
        app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", r"C:\Windows\System32\cmd.exe"),
        app("MSEdge", "Microsoft Edge", ""),
        app("Notes", "Notes", ""),
        app("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", ""),
    ];
    let notes = &mut st.apps[6];
    (notes.target, notes.remove) = (r"C:\Program Files\Notes\notes.exe".into(), Remove::Entry(Entry { name: "Notes".into(), ..Default::default() }));
    let ids: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
    st.taskbar_pins = ids[..5].to_vec();
    st.tasks = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Task { id: id.clone(), windows: if i % 2 == 0 { (0..1 + i as isize / 3).map(|k| (i * 10) as isize + k + 1).collect() } else { vec![] }, pinned: i < 5 })
        .collect();
    for t in &st.tasks {
        for w in &t.windows {
            st.owner.insert(*w, t.id.clone());
            let title = match w {
                1 => "Pictures",
                21 => "Calculator",
                41 => "cargo build",
                42 => "~/projects",
                61 => "Packing list",
                62 => "Recipes",
                _ => "Ideas for the garden",
            };
            st.wins.push(os::wins::Win {
                hwnd: *w,
                title: title.into(),
                aumid: t.id.clone(),
                exe: String::new(),
                pid: 1,
                minimized: w % 4 == 3,
                monitor: 1,
                size: [(1920, 1125), (394, 492), (1154, 877), (460, 1000)][st.wins.len() % 4],
            });
        }
    }
    st.active = 21;
    st.attention.insert(61);
    st.switch = st.wins.iter().map(|w| w.hwnd).collect();
    st.selected = 1;
    let mut cover = vec![];
    for y in 0..96u32 {
        for x in 0..96u32 {
            let d = ((x as f32 - 60.0).hypot(y as f32 - 38.0) / 26.0).min(1.0);
            cover.extend_from_slice(&[(150.0 - 70.0 * d) as u8, (120.0 + 60.0 * (1.0 - d)) as u8, (240.0 - 60.0 * d - y as f32 * 0.6) as u8, 255]);
        }
    }
    let cover = Arc::new(Pixels { w: 96, h: 96, bgra: cover });
    let tint = smooth_core::color::accent(&cover.rgba());
    st.cover = Some((cover.clone(), Bitmap::new(96, 96, cover.bgra.clone()), tint));
    st.track = Some(os::media::Track {
        app: "MSEdge".into(),
        title: "Northern Lights".into(),
        artist: "The Quiet Hours".into(),
        cover: Some(cover),
        playing: true,
        position: 83.0,
        duration: 214.0,
        at: Instant::now(),
        can_next: true,
        can_prev: true,
        can_seek: true,
        sources: 2,
    });
    let dev = |id: &str, name: &str, h| os::audio::Device { id: id.into(), name: name.into(), headphones: h };
    let ses = |exe: &str, volume, muted| os::audio::Session { exe: exe.into(), volume, muted, playing: true };
    st.sound = os::audio::Sound {
        volume: 0.62,
        muted: false,
        device: "a".into(),
        devices: vec![dev("a", "Headphones", true), dev("b", "Desk speakers", false)],
        sessions: vec![ses(r"C:\Windows\explorer.exe", 0.8, false), ses(r"C:\Windows\notepad.exe", 0.4, true), ses("", 0.5, false)],
    };
    let wifi = |s: &str, signal, secure, known, connected| os::net::Wifi { ssid: s.into(), signal, secure, known, connected, profile: String::new() };
    let bt = |n: &str, connected, battery| os::net::Bluetooth { name: n.into(), connected, battery };
    st.net = os::net::Net {
        online: true,
        name: "Lighthouse".into(),
        wireless: true,
        bars: 3,
        wifi: Some(true),
        bluetooth: Some(true),
        networks: vec![wifi("Lighthouse", 90, true, true, true), wifi("Harbour Guest", 70, false, false, false), wifi("Library", 40, true, false, false)],
        blocked: false,
        failed: Some("Harbour Guest".into()),
        devices: vec![bt("Headphones", true, Some(80)), bt("Keyboard", false, None)],
    };
    st.wifi_ask = Some("Library".into());
    st.battery = Some(os::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(312) });
    st.screens = vec![os::power::Screen { monitor: 1, level: 0.7 }];
    st.mode = Some(os::power::Mode::Balanced);
    st.plans = vec![os::power::Plan { id: 1, name: "Balanced".into(), active: true }, os::power::Plan { id: 2, name: "High performance".into(), active: false }];
    const GB: u64 = 1 << 30;
    let disk = |letter, label: &str, free, total, busy| os::stats::Disk { letter, label: label.into(), free: free * GB, total: total * GB, busy };
    st.stats = os::stats::Stats { cpu: 0.41, mem_used: 27 * GB, mem_total: 32 * GB, disks: vec![disk('C', "", 296, 953, 0.23), disk('D', "Games", 120, 1862, 0.04)], down: 1.4e6, up: 9.2e4 };
    st.cpu = (0..60).map(|i| 0.25 + 0.2 * (i as f32 * 0.35).sin().abs() + if i % 13 == 0 { 0.25 } else { 0.0 }).collect();
    st.traffic = (0..60).map(|i| (6e5 + 5e5 * (i as f32 * 0.3).sin(), 1e5 + 8e4 * (i as f32 * 0.5).cos())).collect();
    st.top = [("explorer", 0.12, 900), ("notepad", 0.06, 420), ("regedit", 0.02, 300), (r"System32\Taskmgr", 0.01, 210), ("hh", 0.01, 120), ("splwow64", 0.0, 80)]
        .iter()
        .map(|p| os::stats::Process { targets: vec![], exe: format!(r"C:\Windows\{}.exe", p.0), cpu: p.1, memory: p.2 << 20 })
        .collect();
    let utc = os::util::now();
    let note = |id, app: &str, aumid: &str, title: &str, body: &str, ago| os::notify::Note {
        id,
        app: app.into(),
        aumid: aumid.into(),
        title: title.into(),
        body: body.into(),
        at: utc - ago,
        face: None,
        link: None,
    };
    st.notes = vec![
        note(1, "Mail", "MSEdge", "Olek Kowal", "Are we still on for tomorrow? I can bring the prints.", 240),
        note(2, "Calendar", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Design review", "Starts in 15 minutes in the small room", 3000),
    ];
    st.code = Some(Code { digits: "482913".into(), from: "Messages".into(), copied: false, until: Instant::now() + Duration::from_secs(60) });
    for (t, k) in [
        (500, StashKind::Text("https://www.rust-lang.org/learn".into())),
        (90, StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), "b".into()])),
        (40, StashKind::Text("Meet at the north entrance, 13:00".into())),
        (5, StashKind::Code { code: "482913".into(), from: "Messages".into() }),
    ] {
        st.stash.push(k, utc - t, None);
    }
    st.stash.items[1].pinned = true;
    st.todos = [("Send the invoice", false), ("Water the plants", false), ("Book train tickets", true)].iter().map(|t| Todo { text: t.0.into(), done: t.1, day }).collect();
    let ev = |t: &str, place: &str, d: i64, m: i64, len: i64| Event { title: t.into(), place: place.into(), start: day.add(d).at(m), end: day.add(d).at(m + len), all_day: false };
    st.events = vec![ev("Design review", "Small room", 0, 990, 45), ev("Dinner with Ola", "", 0, 1140, 90), ev("Dentist", "", 2, 600, 30), ev("Release day", "", 4, 540, 60)];
    st.own = vec![OwnEvent { title: "Call the bank".into(), start: day.at(17 * 60 + 30) }];
    st.weather = Some(Weather {
        temp: 17.0,
        feels: 15.4,
        wind: 14.0,
        humidity: 62.0,
        sky: Sky::Partly,
        day: true,
        hours: (0..24).map(|i| (((16 + i) % 24) as u8, 17.0 - i as f32 * 0.4, if i % 5 == 3 { Sky::Rain } else { Sky::Partly }, i as f32 * 7.0 % 60.0)).collect(),
        days: (0..7).map(|i| (day.add(i), 6.0 + i as f32, 15.0 + (i % 3) as f32 * 2.0, [Sky::Partly, Sky::Rain, Sky::Clear][i as usize % 3])).collect(),
    });
    let win = |label: &str, used, left, length| Window { label: label.into(), used, resets_at: utc + left, length };
    let plan = |id: &str, name: &str, maker: &str, windows, ago| Plan { id: id.into(), name: name.into(), maker: maker.into(), windows, seen: utc - ago, spare: 0 };
    st.accounts = vec![
        plan("claude", "Claude", "Claude", vec![win("", 58.0, 7200, 18000), win("", 34.0, 4 * 86400, 7 * 86400)], 0),
        plan("codex", "Codex", "Codex", vec![win("", 81.0, 9000, 18000), win("", 61.0, 2 * 86400, 7 * 86400)], 4000),
    ];
    st.servers = ["Ada's Workshop", "Night Riders", "Study Hall", "Trading Floor"].map(Into::into).to_vec();
    st.found = crate::jobs::Found { t3: Some(2), own: vec![], signed_out: false };
    st.github = (0..200).map(|i| (day.add(i - 199), [0, 2, 1, 3, 4, 0, 1][(i * i) as usize % 7], (i * i) as u32 % 7 * 2)).map(|(d, l, n)| (d, l, if l == 0 { 0 } else { n.max(1) })).collect();
    for d in 0..7 {
        for (i, a) in ids.iter().enumerate().take(5) {
            st.screen.add(day.add(-d), a, 900 * (5 - i as i64) + d * 700);
        }
    }
    st.recent = vec![("notepad.exe".into(), r"C:\Windows\notepad.exe".into()), ("win.ini".into(), r"C:\Windows\win.ini".into())];
    st.wallpapers = os::wallpaper::choices(12);
    st.towns = vec![];
    st
}

/// The same keys as the live visual. Each row begins and ends with the unmodified ink.
fn icons(gfx: &Gfx, scale: f32) -> Result<Pixels> {
    use moves::Part;
    use windows_numerics::{Matrix3x2 as Matrix, Vector2};
    const COLS: usize = 4;
    const EM: f32 = 24.;
    let rows = g::all().count().div_ceil(COLS);
    let (w, h) = ((COLS as f32 * 248. * scale).ceil() as u32, ((rows + 1) as f32 * 40. * scale).ceil() as u32);
    let bgra = gfx.offscreen(w, h, scale, |p| {
        p.fill(p.area(), 0., rgb(0x172237));
        let label = |p: &Painter, s: &str, a| p.text(s, a, Ui::style(12., 500, rgb(0xb6c9ed), smooth_compose::Align::Center));
        for (i, glyph) in g::all().enumerate() {
            let row = rect((i / rows) as f32 * 248., (i % rows + 1) as f32 * 40., 248., 40.);
            if (i % rows).is_multiple_of(2) {
                p.fill(row.inset(3., 0.), 8., rgb(0x21304a));
            }
            label(p, &format!("{:04X}", glyph as u32), rect(row.x, row.y, 56., row.h));
            let m = moves::movement(glyph);
            for (n, t) in [0., 0.3, 0.6, 1.].into_iter().enumerate() {
                let cell = rect(row.x + 56. + n as f32 * 48., row.y, 48., row.h);
                if i % rows == 0 {
                    label(p, &format!("{:.0}%", t * 100.), cell.offset(0., -40.));
                }
                let a = cell.center(EM, EM);
                let v = m.at(t);
                if v == moves::STILL {
                    p.icon(glyph, a, EM, Color::WHITE);
                    continue;
                }
                let pivot = Vector2 { X: a.x + m.pivot.0 * EM, Y: a.y + m.pivot.1 * EM };
                let matrix = Matrix::scale_around(v.scale, v.scale, pivot) * Matrix::rotation_around(v.turn, pivot) * Matrix::translation(v.x * EM, v.y * EM);
                let mask = match m.part {
                    Part::All => None,
                    Part::Circle(x, y) => Some((a.offset((x - 0.5) * EM, (y - 0.5) * EM).center(2. * EM * v.reveal, 2. * EM * v.reveal), true)),
                    Part::Across => Some((rect(a.x, a.y, EM * v.reveal, EM), false)),
                    Part::Down => Some((rect(a.x, a.y, EM, EM * v.reveal), false)),
                    Part::Top(f) => {
                        let mut bottom = cell;
                        let top = bottom.cut_top((scale * (a.y + f * EM)).round() / scale - cell.y);
                        p.clip(bottom);
                        p.icon(glyph, a, EM, Color::WHITE);
                        p.unclip();
                        Some((top, false))
                    }
                };
                p.transformed(matrix, mask, || p.icon(glyph, a, EM, Color::WHITE.alpha(v.opacity)));
            }
        }
    })?;
    Ok(Pixels { w, h, bgra })
}

#[test]
fn folding_sheets_keep_only_the_shown_windows_and_reverse_without_a_window() -> Result<()> {
    use crate::{
        rack::Rack,
        surface::{Cx, Surface},
    };
    use smooth_compose::{parts::Lens, Backdrop, GlassStyle};
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let ctx = Ctx { w: 1536., h: 960., monitor: 1, apps: 0 };
    let scale = 1.25;
    let lens = Lens::new(&gfx)?;
    let style = GlassStyle::new(&gfx, Backdrop::Solid, scale, 0.)?;
    let mut st = demo(true, None, None);
    desktops::sample(&gfx, &mut st, 4)?;
    let local = st.wins.clone();
    // Reopening a clean sheet must not paint all the controls again.
    {
        let motion = smooth_motion::Motion::default();
        let rect = views::fold::layout(&st, ctx, false).sheet;
        let mut sheet = {
            let cx = Cx { gfx: &gfx, st: &st, motion, ctx, scale, lens: &lens };
            Surface::new(&cx, &style, (1920., 1200.), &What::Switcher, rect, (0.5, 0.5))?
        };
        assert_eq!(sheet.page.reopen_fold(&st, motion, views::topic::VIEW), views::topic::VIEW);
        assert_eq!(sheet.page.reopen_fold(&st, motion, views::topic::ICONS), views::topic::ALL);
        let before = gfx.work.get().0;
        let cx = Cx { gfx: &gfx, st: &st, motion, ctx, scale, lens: &lens };
        sheet.update(&cx, &What::Switcher, rect, views::topic::VIEW, None)?;
        assert_eq!(gfx.work.get().0, before);
        st.wins[0].title.push('!');
        assert_eq!(sheet.page.reopen_fold(&st, motion, views::topic::VIEW), views::topic::ALL);
        st.wins[0].title.pop();
        st.desktops.shown = 2;
        assert_eq!(sheet.page.reopen_fold(&st, motion, views::topic::VIEW), views::topic::ALL);
        st.desktops.shown = 1;
    }
    crate::win::register()?;
    let monitor = smooth_platform::util::Monitor { id: 1, x: 0, y: 0, w: 1920, h: 1200, scale, name: String::new(), primary: true };
    let mut overlay = crate::overlay::Overlay::new(&gfx, &st, &monitor)?;
    let original = (st.switch_mode, st.selected, st.field, st.desktops.shown, st.desktops.hover, st.switch.clone());
    let first = local[1].hwnd;
    st.with_fold_preview(&[first], |preview| {
        assert_eq!(preview.switch[0], first);
        assert_eq!(preview.switch.len(), local.len());
        assert_eq!(preview.selected, 1);
        assert_eq!(preview.field, Some(Field::Filter));
        let motion = smooth_motion::Motion::default();
        overlay.prepare_fold(preview, motion);
        let controls = overlay.ready.as_ref().unwrap().controls.as_ref().unwrap();
        assert_eq!(controls.page.reopen_fold(preview, motion, views::topic::VIEW), views::topic::VIEW);
    });
    assert_eq!((st.switch_mode, st.selected, st.field, st.desktops.shown, st.desktops.hover, st.switch.clone()), original);
    overlay.ready = None;
    for reduced in [false, true] {
        use crate::overlay::Over;
        let motion = smooth_motion::Motion { reduced, ..Default::default() };
        for destination in [Some((1100., 400.)), None] {
            overlay.pick_tab(&st, motion, &local[0], 400., 300.)?;
            for (x, over) in [(420., Over::Nothing), (1200., Over::Desktop), (600., Over::Nothing), (1200., Over::Desktop)] {
                overlay.carry_tab(&st, motion, x, 400., over)?;
            }
            overlay.land_tab(motion, destination)?;
        }
        let mut rack = None::<Rack>;
        let mut surface = None::<Surface>;
        for (i, hover) in [(1, None), (1, Some(2)), (1, Some(3)), (1, Some(2)), (1, None), (2, None), (1, None), (2, None), (3, None), (1, None)] {
            st.desktops.shown = i;
            st.desktops.hover = hover;
            st.switch = st.switch_windows().iter().map(|w| w.hwnd).collect();
            st.selected = usize::from(st.desktops.here());
            let cx = Cx { gfx: &gfx, st: &st, motion: smooth_motion::Motion { reduced, ..Default::default() }, ctx, scale, lens: &lens };
            let start = rack.is_none();
            if start {
                rack = Some(Rack::prepare(&cx)?);
            }
            let rack = rack.as_mut().unwrap();
            let returning = !start && rack.layout.open == 2 && i == 1;
            let before = gfx.work.get().0;
            rack.place(&cx, views::topic::EDIT, start, false)?;
            if reduced {
                assert_eq!(rack.blending(), 0);
            }
            if returning {
                assert_eq!(rack.blending(), if reduced { 0 } else { 2 });
                // The backdrop and three labels can change. None of the four wallpapers need repainting.
                assert!(gfx.work.get().0 - before <= 4);
            }
            let r = rack.layout.sheet;
            if start && !reduced {
                surface = Some(Surface::blank(&cx, &style, (1920., 1200.), &What::Switcher, r, (0.5, 0.5))?);
            }
            if let Some(s) = &mut surface {
                s.update(&cx, &What::Switcher, r, views::topic::EDIT, None)?;
            } else {
                surface = Some(Surface::new(&cx, &style, (1920., 1200.), &What::Switcher, r, (0.5, 0.5))?);
            }
            let page = &surface.as_ref().unwrap().page;
            if !reduced {
                page.land(&st, scale, !start)?;
            }
            assert_eq!(page.out.thumbs.iter().map(|p| p.0).collect::<Vec<_>>(), st.switch);
            assert_eq!(page.out.spots.iter().filter(|s| matches!(s.act, Act::Browse(_))).count(), 3);
            let at = |area: Rect| &page.spot(page.hit(area.cx() - r.x, area.cy() - r.y).unwrap()).unwrap().act;
            assert!(matches!(at(rack.layout.add), Act::NewDesktop));
            for leaf in &rack.layout.leaves {
                assert!(matches!(at(leaf.bounds(rack.layout.stage)), Act::Browse(i) if *i == leaf.index));
                let stage = rack.layout.stage;
                let (x, y) = leaf.bounds(stage).center_point();
                assert_eq!(views::fold::desktop_at(&st, ctx, x, y).unwrap().0, leaf.index);
                // Its lowest icon is the last window, and can be taken by it.
                let (x, y) = leaf.place(stage, leaf.face.w / 2., leaf.face.h - 38.);
                assert_eq!(views::fold::icon_at(&st, ctx, x, y), st.desk_windows(leaf.index).last().map(|w| (w.hwnd, leaf.index)));
            }
            assert!(matches!(at(rect(r.cx(), r.bottom() - 15., 2., 2.)), Act::GoDesktop));
            for spot in &page.out.spots {
                if matches!(spot.act, Act::Window(_) | Act::Field(Field::Filter) | Act::RenameDesktop) {
                    assert!(std::ptr::eq(at(spot.r.offset(r.x, r.y)), &spot.act));
                }
            }
            if start {
                // A rejected switch keeps the chooser interactive. A second click can still land.
                rack.begin_open(scale)?;
                rack.place(&cx, views::topic::VIEW, false, false)?;
                assert!(rack.closing.is_none());
                rack.begin_open(scale)?;
                rack.close(scale, true, Duration::ZERO, Duration::from_secs_f32(smooth_motion::lift::CLOSE))?;
                rack.place(&cx, views::topic::VIEW, true, false)?;
                assert!(rack.closing.is_none());
            } else if returning {
                // Activate a preview before its rise completes, then re-open without a pause.
                let started = std::time::Instant::now();
                rack.close(scale, true, Duration::from_millis(170), Duration::from_millis(95))?;
                let remaining = rack.closing.unwrap().saturating_duration_since(started);
                if reduced {
                    assert!(remaining < Duration::from_millis(170));
                } else {
                    assert!(remaining >= Duration::from_secs_f32(smooth_motion::lift::CLOSE));
                }
                rack.place(&cx, views::topic::VIEW, true, false)?;
                assert!(rack.closing.is_none());
                assert_eq!(rack.blending(), 0);
            }
        }
    }
    assert_eq!(local, st.wins);
    // A search can point to a different desktop without supplying any of its live pictures.
    st.desktops.shown = 3;
    st.switch.clear();
    for (query, next) in [("cargo", Some(1)), ("absent", None)] {
        st.drafts.insert(Field::Filter, TextBox { text: query.into(), ..Default::default() });
        assert_eq!(st.next_hit(), next);
        let cx = Cx { gfx: &gfx, st: &st, motion: Default::default(), ctx, scale, lens: &lens };
        let r = views::fold::layout(&st, ctx, false).sheet;
        let s = Surface::new(&cx, &style, (1920., 1200.), &What::Switcher, r, (0.5, 0.5))?;
        assert!(s.page.out.thumbs.is_empty());
        assert_eq!(s.page.out.spots.iter().find_map(|s| if let Act::NextHit(i) = s.act { Some(i) } else { None }), next);
    }
    st.desktops.shown = 2;
    st.switch_mode = SwitchMode::AltTab;
    assert_eq!(st.switch_windows(), local);

    // One wallpaper, empty neighbouring desktops. Reversing a turn can
    // reuse the entire rack until one of the visible names changes.
    st.switch_mode = SwitchMode::WinTab;
    st.drafts.remove(&Field::Filter);
    st.desktops.art.fill(1);
    for d in &mut st.desktops.list {
        d.windows.clear();
    }
    st.wins.clear();
    st.desktops.shown = 1;
    let mut rack = Rack::prepare(&Cx { gfx: &gfx, st: &st, motion: Default::default(), ctx, scale, lens: &lens })?;
    for (i, rename) in [(1, false), (2, false), (1, false), (2, true)] {
        st.desktops.shown = i;
        if rename {
            st.desktops.list[0].name.push('!');
        }
        let before = gfx.work.get().0;
        let cx = Cx { gfx: &gfx, st: &st, motion: Default::default(), ctx, scale, lens: &lens };
        let opening = rack.layout.open == i;
        rack.place(&cx, views::topic::VIEW, opening, false)?;
        if !opening && (i == 1 || rename) {
            assert_eq!(gfx.work.get().0 - before, if rename { 1 } else { 0 });
        }
        let r = rack.layout.sheet;
        let s = Surface::new(&cx, &style, (1920., 1200.), &What::Switcher, r, (0.5, 0.5))?;
        let index = s.page.hit(r.w / 2., r.h / 2.).unwrap();
        assert!(matches!(s.page.spot(index).unwrap().act, Act::GoDesktop));
        assert!(s.page.out.thumbs.is_empty());
    }
    Ok(())
}

#[test]
fn moving_the_choice_only_paints_the_raised_tile_and_its_button() -> Result<()> {
    use crate::surface::{Cx, Surface};
    use smooth_compose::{parts::Lens, Backdrop, GlassStyle};
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let lens = Lens::new(&gfx)?;
    let mut st = demo(true, None, None);
    let ctx = Ctx { w: 1440., h: 900., apps: 0, monitor: 1 };
    let scale = 1.25;
    let style = GlassStyle::new(&gfx, Backdrop::Solid, scale, 0.)?;
    for reduced in [false, true] {
        let motion = smooth_motion::Motion { reduced, ..Default::default() };
        let (w, h) = views::switcher::size(&st, ctx);
        let area = rect(0., 0., w, h);
        let mut surface = None::<Surface>;
        for i in (0..st.switch.len()).chain([0, 0]) {
            st.selected = i;
            let cx = Cx { gfx: &gfx, st: &st, motion, ctx, scale, lens: &lens };
            let fresh = Surface::new(&cx, &style, (1800., 1125.), &What::Switcher, area, (0.5, 0.5))?;
            let Some(s) = &mut surface else {
                surface = Some(fresh);
                continue;
            };
            gfx.work.take();
            s.update(&cx, &What::Switcher, area, views::topic::VIEW, None)?;
            assert!(gfx.work.get().0 <= if reduced { 1 } else { 2 });
            let (a, b) = (&s.page.out, &fresh.page.out);
            assert_eq!((a.chosen, &a.thumbs), (b.chosen, &b.thumbs));
            assert_eq!(a.spots.len(), b.spots.len());
            for (got, want) in a.spots.iter().zip(&b.spots) {
                assert_eq!((got.role, got.r, &got.label, got.glow), (want.role, want.r, &want.label, want.glow));
                assert!(matches!((&got.act, &want.act), (Act::Window(x), Act::Window(y)) | (Act::CloseWindow(x), Act::CloseWindow(y)) if x == y));
            }
        }
        st.drafts.insert(Field::Filter, TextBox::new("a"));
    }
    Ok(())
}

#[test]
fn switcher_keeps_live_pictures_out_of_buttons() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    for (dark, width, scale) in [(true, 1440., 1.), (false, 480., 1.25)] {
        let mut st = demo(dark, None, None);
        let ctx = Ctx { w: width, h: 900., apps: 0, monitor: 1 };
        for (i, key) in st.owner.values().enumerate() {
            let bgra = [40, (45 + i * 25) as u8, 230, 255].repeat(64);
            st.icons.borrow_mut().insert(key.clone(), Some(Bitmap::new(8, 8, bgra)));
        }
        let (w, h) = views::switcher::size(&st, ctx);
        let (pw, ph) = ((w * scale).ceil() as u32, (h * scale).ceil() as u32);
        let mut first = None;
        for i in 0..st.switch.len() {
            st.selected = i;
            let mut out = Out::default();
            gfx.offscreen(pw, ph, scale, |p| {
                let panel = rect(0., 0., w, h);
                glass(p, &st, panel, &What::Switcher);
                out = view(p, &st, ctx, &What::Switcher, panel);
            })?;
            let spots = &out.spots;
            assert_eq!(spots.len(), st.switch.len() + 1);
            assert_eq!(spots[i].role, Role::Radio(true));
            assert!(matches!(spots.last().unwrap().act, Act::CloseWindow(h) if h == st.switch[i]));
            assert_eq!(out.thumbs.len(), st.switch.len());
            assert_eq!(first.get_or_insert_with(|| out.thumbs.clone()), &out.thumbs);
            let (tile, _) = out.chosen.unwrap();
            let close = spots.last().unwrap().r;
            let k = growth(tile);
            for (_, pic) in &out.thumbs {
                if tile.contains(pic.cx(), pic.cy()) {
                    assert!(tile.cy() + (pic.bottom() - tile.cy()) * k <= close.y);
                }
            }
        }
    }
    Ok(())
}
