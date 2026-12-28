//! How long the interface's thread is busy with each thing a user does, without showing anything:
//! `smooth --render bench [cores=1] [busy=2]`. The real overlay runs, in windows that stay hidden.
//! What the compositor does with it afterwards is not in here. `painting` and `ours` are parts of the last time;
//! the rest of it is Windows taking over what was painted.
use crate::helper;
use crate::overlay::{Overlay, Panel, Shown, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke, LEAP};
use crate::views::topic;
use crate::win;
use smooth_compose::{Bitmap, Gfx};
use smooth_core::config::Island;
use smooth_core::rect;
use smooth_motion::Motion;
use smooth_platform::{self as os, image::Pixels};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Bench {
    gfx: Rc<Gfx>,
    o: Overlay,
    st: State,
    motion: Motion,
    shown: Shown,
    rows: Vec<(&'static str, Vec<Took>)>,
}
/// Until the first frame could go out, the longest wait after that, and what was painted meanwhile.
#[derive(Clone, Copy)]
struct Took {
    first: f32,
    later: f32,
    painting: f32,
    own: f32,
    paints: u32,
    made: u32,
}

fn ms(t: Instant) -> f32 {
    t.elapsed().as_secs_f32() * 1000.0
}
/// What is changed goes to the compositor from inside the message loop.
fn pump() {
    unsafe {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&m);
        }
    }
    while win::next().is_some() {}
}

impl Bench {
    /// Nothing has been open for a while. Then the key or the button goes down, a moment before anything opens.
    fn rest(&mut self, what: &What) {
        self.st.icons.borrow_mut().retain(|k, _| !k.starts_with("preview:"));
        self.o.trim();
        self.gfx.trim();
        while !self.gfx.rest() {
            pump();
            std::thread::sleep(Duration::from_millis(100));
        }
        os::util::give_back();
        self.time("a key goes down after a rest", 60, |b| {
            b.o.rehearse(&b.st, what);
            b.refresh(topic::CLOCK);
        });
    }
    fn refresh(&mut self, dirty: u32) {
        self.o.refresh(&self.st, self.motion, &self.shown, dirty).expect("refresh");
    }
    /// Do something, then let the movement run for a while.
    fn time(&mut self, name: &'static str, rest: u64, f: impl FnOnce(&mut Bench)) {
        self.gfx.work.take();
        let t = Instant::now();
        f(self);
        self.o.tick(Instant::now());
        let own = ms(t);
        pump();
        let first = ms(t);
        let mut later = 0.0f32;
        let end = Instant::now() + Duration::from_millis(rest);
        while Instant::now() < end {
            std::thread::sleep(Duration::from_millis(4));
            let t = Instant::now();
            self.o.tick(t);
            pump();
            later = later.max(ms(t));
        }
        let (paints, made, painting) = self.gfx.work.get();
        let took = Took { first, later, own, painting: painting.as_secs_f32() * 1000.0, paints, made };
        match self.rows.iter_mut().find(|r| r.0 == name) {
            Some(r) => r.1.push(took),
            None => self.rows.push((name, vec![took])),
        }
    }
    fn panel(&mut self, w: Option<What>) {
        self.shown.panel = w.map(|what| Panel { what, monitor: 1, from: rect(900.0, 1000.0, 60.0, 44.0) });
    }
    /// The pictures a panel asked for arrive one by one.
    fn icons(&mut self) -> Vec<(String, Option<Rc<Bitmap>>)> {
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        wanted.into_iter().map(|k| (k.clone(), crate::icons::load(&k).map(|p| Bitmap::kept(p.w, p.h, p.bgra)))).collect()
    }
    fn fill(&mut self) {
        for (k, b) in self.icons() {
            if b.is_none() {
                self.st.bare.borrow_mut().insert(k.clone());
            }
            self.st.icons.borrow_mut().insert(k, b);
        }
    }
    fn slot(&self, w: &What) -> Slot {
        match crate::overlay::grows_from(&self.st, w) {
            Some(i) => Slot::Bar(i),
            None if crate::overlay::in_the_middle(w) => Slot::Sheet,
            None => Slot::Pop,
        }
    }
    fn open_close(&mut self, open: &'static str, close: &'static str, w: What) {
        for i in 0..4 {
            let w = w.clone();
            self.time(open, 220, |b| {
                b.panel(Some(w));
                b.refresh(topic::VIEW);
            });
            if i == 0 {
                self.fill();
                self.refresh(topic::ICONS);
            }
            self.time(close, 200, |b| {
                b.panel(None);
                b.refresh(topic::VIEW);
            });
        }
    }
}

/// Panels come and go on the real screen, out of the pointer's reach, to see whether Windows keeps up:
/// `smooth --render bench live=blur|wallpaper|solid|plain|hop`. Only while nobody is at the computer.
pub fn live(gfx: &Rc<Gfx>, mut st: State, glass: &str) -> Result<()> {
    if os::util::idle_seconds() < 300 {
        println!("somebody is at the computer");
        return Ok(());
    }
    win::register()?;
    let Some(m) = os::util::monitors().into_iter().next() else { return Ok(()) };
    (st.main, st.monitor) = (m.id, m.id);
    let motion = Motion::default();
    st.cfg.look.shadow = glass != "plain";
    let mut o = Overlay::new(gfx, &st, &m)?;
    let grey = Rc::new(Bitmap::new(480, 300, vec![90; 480 * 300 * 4]));
    o.restyle(&st, motion, glass == "solid", (glass == "wallpaper" || glass == "plain").then_some(&grey))?;
    let from = rect(900.0, m.h as f32 / m.scale - 60.0, 60.0, 44.0);
    let mut b = Bench { gfx: gfx.clone(), o, st, motion, shown: Shown::default(), rows: vec![] };
    b.refresh(topic::ALL);
    b.fill();
    b.refresh(topic::ALL);
    let (over, seen) = std::sync::mpsc::channel::<()>();
    let frames = std::thread::spawn(move || {
        let (mut v, mut last) = (vec![], Instant::now());
        while seen.try_recv() == Err(std::sync::mpsc::TryRecvError::Empty) {
            let _ = unsafe { windows::Win32::Graphics::Dwm::DwmFlush() };
            v.push(ms(last));
            last = Instant::now();
        }
        v
    });
    let end = Instant::now() + Duration::from_secs(10);
    let id = b.st.tasks[0].id.clone();
    'all: while Instant::now() < end {
        if glass == "hop" {
            b.time("", 300, |b| {
                let _ = b.o.with(&b.st, b.motion, Slot::Bar(Island::Apps), |cx, s| s.page.poke(cx, &id, Poke::Hop(LEAP)));
            });
            continue;
        }
        for w in [What::Quick(Quick::Main), What::Home, What::Start, What::Clips, What::Settings(Page::Look)] {
            for w in [Some(w), None] {
                if os::util::idle_seconds() < 2 {
                    println!("somebody came back");
                    break 'all;
                }
                b.shown.panel = w.map(|what| Panel { what, monitor: m.id, from });
                b.time("", 300, |b| b.refresh(topic::VIEW));
            }
        }
    }
    drop(over);
    let mut v = frames.join().unwrap_or_default();
    v.sort_by(f32::total_cmp);
    let at = |q: f32| v[((v.len() - 1) as f32 * q) as usize];
    println!("{glass}: {} frames, ms between them: median {:.1}, 95% {:.1}, 99% {:.1}, worst {:.1}", v.len(), at(0.5), at(0.95), at(0.99), at(1.0));
    Ok(())
}

pub fn run(gfx: &Rc<Gfx>, mut st: State, scale: f32, cores: Option<u32>, busy: usize) -> Result<()> {
    if let Some(n) = cores {
        unsafe { SetProcessAffinityMask(GetCurrentProcess(), (1usize << n) - 1)? };
    }
    for _ in 0..busy {
        os::util::thread("busy", || loop {
            std::hint::black_box(0u64.wrapping_add(1));
        });
    }
    win::UNSEEN.set(true);
    os::util::go_first();
    win::register()?;
    let mut lister = vec![];
    let l = os::wins::Lister::default();
    for _ in 0..6 {
        let t = Instant::now();
        std::hint::black_box(l.list());
        lister.push(ms(t));
    }
    let real = l.list();
    // As many apps and copied things as on a computer in use.
    for i in 0..220 {
        st.apps.push(os::apps::App { id: format!("Extra{i}"), name: format!("Another app {i}"), ..Default::default() });
    }
    (st.main, st.monitor) = (1, 1);
    let m = os::util::Monitor { id: 1, x: 0, y: 0, w: 1920, h: 1200, scale, name: String::new(), primary: true };
    let motion = Motion::default();
    let mut o = Overlay::new(gfx, &st, &m)?;
    let start = Instant::now();
    o.restyle(&st, motion, false, None)?;
    let mut b = Bench { gfx: gfx.clone(), o, st, motion, shown: Shown::default(), rows: vec![] };
    b.refresh(topic::ALL);
    pump();
    println!("effects are fast: {:?}, the screen keeps up: {}, seen from elsewhere: {}", crate::app::effects(), os::util::keeps_up(Duration::from_millis(300)), os::util::remote());
    println!("cores {cores:?}, busy {busy}, the bar at the start {:.1} ms", ms(start));
    b.fill();
    b.refresh(topic::ALL);
    b.time("(rest)", 600, |_| {});

    for (open, close, w) in [
        ("open Quick settings", "close Quick settings", What::Quick(Quick::Main)),
        ("open Home", "close Home", What::Home),
        ("open Start", "close Start", What::Start),
        ("open Clips", "close Clips", What::Clips),
        ("open Settings", "close Settings", What::Settings(Page::Look)),
        ("open Memory", "close Memory", What::Widget(Island::Memory)),
        ("open Limits", "close Limits", What::Widget(Island::Ai)),
        ("open Weather", "close Weather", What::Weather),
        ("open previews", "close previews", What::Windows("Notes".into())),
        ("open a tip", "close a tip", What::Tip("Visual Studio Code".into())),
    ] {
        if let What::Clips = w {
            b.st.field = Some(Field::Clips);
            b.st.clips = b.st.stash.find("", b.st.sort);
        }
        b.open_close(open, close, w);
    }
    // Pressed again before it is gone.
    for _ in 0..4 {
        for (name, rest, w) in [("(rest)", 250, Some(What::Start)), ("(rest)", 50, None), ("call Start back", 250, Some(What::Start)), ("(rest)", 250, None)] {
            b.time(name, rest, |b| {
                b.panel(w);
                b.refresh(topic::VIEW);
            });
        }
    }
    // A minute after the last panel has closed, memory is given back.
    for (open, close, w) in [
        ("after a rest: Quick settings", "(rest)", What::Quick(Quick::Main)),
        ("after a rest: Start", "(rest)", What::Start),
        ("after a rest: Clips", "(rest)", What::Clips),
        ("after a rest: Settings", "(rest)", What::Settings(Page::Look)),
        ("after a rest: Weather", "(rest)", What::Weather),
    ] {
        for _ in 0..3 {
            // A button knows what it opens, the Windows key does not.
            b.rest(if w == What::Clips { &What::Start } else { &w });
            b.time(open, 200, |b| {
                b.panel(Some(w.clone()));
                b.refresh(topic::VIEW);
            });
            b.time(close, 200, |b| {
                b.panel(None);
                b.refresh(topic::VIEW);
            });
        }
    }
    // Start with nothing loaded yet: every picture is a message of its own.
    b.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
    b.st.bare.borrow_mut().clear();
    b.time("open Start, no pictures yet", 30, |b| {
        b.panel(Some(What::Start));
        b.refresh(topic::VIEW);
    });
    for (k, i) in b.icons() {
        b.time("one picture arrives", 0, |b| {
            if i.is_none() {
                b.st.bare.borrow_mut().insert(k.clone());
            }
            b.st.icons.borrow_mut().insert(k, i);
            b.refresh(topic::ICONS);
        });
    }
    b.time("(rest)", 400, |_| {});
    for _ in 0..12 {
        b.time("scroll Start", 60, |b| {
            let slot = b.slot(&What::Start);
            let _ = b.o.with(&b.st, b.motion, slot, |cx, s| s.page.scroll(cx, &What::Start, 92.0));
        });
    }
    for q in ["n", "no", "not", "note", "notep"] {
        b.time("type in Start", 200, |b| {
            b.st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new(q));
            b.st.results = crate::search::results(&b.st, q);
            b.refresh(topic::SEARCH | topic::EDIT);
        });
    }
    b.st.drafts.insert(Field::Search, Default::default());
    b.panel(None);
    b.time("(rest)", 400, |b| b.refresh(topic::VIEW));

    for i in 0..3 {
        for q in [Quick::Main, Quick::Sound, Quick::Main, Quick::Wifi, Quick::Main, Quick::Power] {
            b.time(if i == 0 && q == Quick::Main { "(rest)" } else { "change page" }, 200, |b| {
                b.panel(Some(What::Quick(q)));
                b.refresh(topic::VIEW);
            });
        }
    }
    b.panel(Some(What::Quick(Quick::Main)));
    b.time("(rest)", 400, |b| b.refresh(topic::VIEW));
    for on in [true, false, true, false] {
        b.time("open the mixer", 350, |b| {
            b.st.mixer = on;
            b.refresh(topic::VIEW);
        });
    }
    b.st.sliding = true;
    for i in 0..40 {
        b.time("drag a slider", 0, |b| {
            b.st.sound.volume = i as f32 / 40.0;
            b.refresh(topic::SOUND);
        });
    }
    b.st.sliding = false;
    for _ in 0..4 {
        b.time("new load numbers", 60, |b| {
            b.st.stats.cpu += 0.03;
            b.refresh(topic::STATS);
        });
    }
    let slot = b.slot(&What::Quick(Quick::Main));
    for i in 0..12 {
        b.time("point at the next place", 40, |b| {
            let _ = b.o.with(&b.st, b.motion, slot, |cx, s| s.page.hover(cx, Some(Place::Chrome(i))));
        });
        b.time("press and let go", 40, |b| {
            let _ = b.o.with(&b.st, b.motion, slot, |cx, s| {
                s.page.press(cx, Place::Chrome(i), Some((20.0, 20.0)))?;
                s.page.press(cx, Place::Chrome(i), None)
            });
        });
        b.time("flip a switch", 60, |b| {
            b.st.sound.muted = !b.st.sound.muted;
            b.refresh(topic::SOUND);
        });
    }
    b.panel(None);
    b.time("(rest)", 400, |b| b.refresh(topic::VIEW));

    let id = b.st.tasks[0].id.clone();
    for i in 0..8 {
        b.time("point along the apps", 20, |b| {
            let _ = b.o.with(&b.st, b.motion, Slot::Bar(Island::Apps), |cx, s| s.page.hover(cx, Some(Place::Chrome(i))));
            b.o.magnify(Some(800.0 + i as f32 * 20.0), b.motion);
        });
        b.time("an icon hops", 40, |b| {
            let _ = b.o.with(&b.st, b.motion, Slot::Bar(Island::Apps), |cx, s| s.page.poke(cx, &id, Poke::Hop(LEAP)));
        });
        b.time("another window in front", 100, |b| {
            b.st.active = if i % 2 == 0 { 41 } else { 21 };
            b.refresh(topic::APPS);
        });
    }
    for i in 0..6 {
        b.time("the pill changes", 350, |b| {
            b.st.volume_until = (i % 2 == 0).then(|| Instant::now() + Duration::from_secs(5));
            b.refresh(topic::SOUND | topic::PILL);
        });
    }
    b.st.volume_until = None;
    for i in 0..6 {
        b.time("the bar leaves or comes", 400, |b| {
            b.o.step_aside(&b.st, b.motion, if i % 2 == 0 { Side::Gone } else { Side::Here }, Some(900.0));
            b.refresh(topic::CLOCK);
        });
    }
    // The windows that are really open, for their live pictures.
    b.st.wins = real;
    b.st.switch = b.st.wins.iter().map(|w| w.hwnd).collect();
    // Each desktop with a wallpaper of its own.
    let picture = |w: u32, h: u32, n: u32| Pixels { w, h, bgra: (0..w * h).flat_map(|i| [(i % w / 8 + n * 30) as u8, (i / w / 4) as u8, 120, 255]).collect() };
    for n in 0..7 {
        let art = helper::Art::new(Box::new(helper::pack(&(picture(1536, 864, n), picture(960, 540, n), picture(480, 270, n)))));
        let d = &mut b.st.desktops;
        d.list.push(os::desktops::Desktop { id: n as u128 + 1, windows: b.st.wins.clone(), ..Default::default() });
        d.art.push(n as u64);
        d.images.insert(n as u64, art.into());
    }
    for (name, mode) in [("after a rest: Alt+Tab", SwitchMode::AltTab), ("after a rest: Win+Tab", SwitchMode::WinTab)] {
        b.st.switch_mode = mode;
        for _ in 0..4 {
            b.rest(&What::Start);
            if mode == SwitchMode::WinTab {
                b.time("and Win+Tab is prepared", 60, |b| b.o.prepare_fold(&b.st, b.motion));
            }
            b.time(name, 300, |b| {
                b.st.selected = 0;
                b.panel(Some(What::Switcher));
                b.refresh(topic::VIEW);
            });
            b.time("(rest)", 300, |b| {
                b.panel(None);
                b.refresh(topic::VIEW);
            });
        }
    }
    for mode in [SwitchMode::AltTab, SwitchMode::WinTab] {
        b.st.switch_mode = mode;
        let name = if mode == SwitchMode::AltTab { "Alt+Tab" } else { "Win+Tab" };
        for i in 0..4 {
            b.time(name, 300, |b| {
                b.st.selected = 0;
                b.panel(Some(What::Switcher));
                b.refresh(topic::VIEW);
            });
            if i == 0 {
                b.fill();
                b.refresh(topic::ICONS);
            }
            for _ in 0..4 {
                b.time("next window in the switcher", 80, |b| {
                    b.st.selected = (b.st.selected + 1) % b.st.switch.len().max(1);
                    b.refresh(topic::VIEW);
                });
            }
            b.time("close the switcher", 250, |b| {
                b.panel(None);
                b.refresh(topic::VIEW);
            });
        }
    }
    for _ in 0..4 {
        b.time("new colours everywhere", 60, |b| {
            let _ = b.o.restyle(&b.st, b.motion, false, None);
            b.refresh(topic::ALL);
        });
    }

    println!(
        "{:<30}{:>7}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>9}{:>8}{:>8}{:>8}{:>8}",
        "ms on the interface's thread", "first", "median", "worst", "later", "times", "paints", "new", "painting", "ours", "pump50", "pump1", "sumDraw"
    );
    for (name, v) in &b.rows {
        let mut s: Vec<f32> = v.iter().skip((v.len() > 1) as usize).map(|t| t.first).collect();
        s.sort_by(f32::total_cmp);
        let max = |f: fn(&Took) -> f32| v.iter().map(f).fold(0.0, f32::max);
        let last = v.last().unwrap();
        let mut hand: Vec<_> = v.iter().skip((v.len() > 1) as usize).map(|t| t.first - t.own).collect();
        hand.sort_by(f32::total_cmp);
        println!(
            "{name:<30}{:>7.1}{:>8.1}{:>8.1}{:>8.1}{:>8}{:>8}{:>8}{:>9.1}{:>8.1}{:>8.1}{:>8.1}{:>8}",
            v[0].first,
            s[s.len() / 2],
            s[s.len() - 1],
            max(|t| t.later),
            v.len(),
            last.paints,
            last.made,
            last.painting,
            last.own,
            hand[hand.len() / 2],
            v[0].first - v[0].own,
            v.iter().map(|t| t.paints).sum::<u32>()
        );
    }

    println!("\nms for what is asked of Windows and the disk there: first, median, worst of 6");
    let ask = |name: &str, f: &mut dyn FnMut()| {
        let mut v: Vec<f32> = (0..6)
            .map(|_| {
                let t = Instant::now();
                f();
                ms(t)
            })
            .collect();
        let first = v[0];
        v.sort_by(f32::total_cmp);
        println!("{name:<30}{first:>8.1}{:>8.1}{:>8.1}", v[3], v[5]);
    };
    lister[1..].sort_by(f32::total_cmp);
    println!("{:<30}{:>8.1}{:>8.1}{:>8.1}", "list of windows", lister[0], lister[3], lister[5]);
    let wins = &b.st.wins;
    ask("what covers the screen", &mut || wins.iter().for_each(|w| _ = std::hint::black_box((os::wins::coverage(w.hwnd), os::wins::reaches(w.hwnd, w.monitor, (0, 1100, 1920, 1200))))));
    ask("is a game running", &mut || _ = std::hint::black_box(os::wins::game_running()));
    ask("power mode and plans", &mut || _ = std::hint::black_box((os::power::mode(), os::power::plans())));
    ask("before Settings", &mut || _ = std::hint::black_box((crate::install::autostart(), crate::install::claude_ready())));
    let tmp = std::env::temp_dir().join(format!("smooth-bench-{}.json", std::process::id()));
    ask("save the stash", &mut || drop(smooth_core::store::save(&tmp, &b.st.stash)));
    ask("save the settings", &mut || drop(b.st.cfg.save(&tmp)));
    let _ = std::fs::remove_file(&tmp);
    gfx.trim();
    unsafe {
        use windows::Win32::System::ProcessStatus::*;
        let mut c = PROCESS_MEMORY_COUNTERS_EX2::default();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as _, size).is_ok() && c.cb >= size {
            println!("private working set after trim {:.1} MiB", c.PrivateWorkingSetSize as f32 / 1048576.0);
        }
    }
    Ok(())
}
