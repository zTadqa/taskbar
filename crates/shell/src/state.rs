//! Everything the interface can show, and everything it can ask for.
use smooth_compose::Bitmap;
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Agents, AppsOn, Config, Island};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Town, Weather};
use smooth_core::ics::Event;
use smooth_core::release::{Release, Version};
use smooth_core::stash::{Sort, Stash};
use smooth_core::store::{OwnEvent, ScreenTime, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::Plan;
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Island(Island),
    Home,
    Start,
    Code,
    /// What was copied, to choose from.
    Clips,
    /// The screenshot that was just taken.
    Shot,
    /// A new version, and what is new in it.
    Update,
    /// A notification in the corner, by the number of its card.
    Toast(u8),
    Switcher,
    Quick(Quick),
    Widget(Island),
    Weather,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    Menu(Menu),
    Tip(String),
    Settings(Page),
    Welcome(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    Tray,
    Wifi,
    Bluetooth,
    Sound,
    Power,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    App(String),
    StartApp(String),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    End(String, Vec<smooth_core::tidy::Id>),
    ClearTemp,
    File(String),
    Bar,
    Power,
    Stash(u64),
    /// A program that may have nothing but its icon in the notification area.
    Tray(Option<u32>, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Look,
    Bar,
    Home,
    Search,
    Alerts,
    Keys,
    Ai,
    Feeds,
    Privacy,
    Tidy,
    About,
}
impl Page {
    pub const ALL: [Page; 12] = [Page::General, Page::Look, Page::Bar, Page::Home, Page::Search, Page::Alerts, Page::Keys, Page::Ai, Page::Feeds, Page::Privacy, Page::Tidy, Page::About];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stash,
    Todo,
    Notes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Search,
    Todo,
    Agenda,
    Timer,
    WifiPassword,
    Town,
    Github,
    Calendar,
    /// A file or address with limits.
    Limits,
    Name,
    Font,
    Filter,
    /// The search in what was copied.
    Clips,
    DeskName,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Volume,
    Brightness(isize),
    App(String),
    Seek,
    Tint,
    IconSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

#[derive(Clone)]
pub enum MemoryAct {
    Fold,
    Clean,
    App(String),
    Part(u8),
    Above,
    Percent,
    Every,
    Minutes,
    Shortcut,
    Remove,
}

#[derive(Default)]
pub struct MemoryPanel {
    pub open: bool,
    pub installed: bool,
    pub busy: bool,
    pub prompting: bool,
    pub before: Option<u64>,
    pub freed: Option<u64>,
    pub notice: &'static str,
    pub front: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EndTarget {
    Tray(u32),
    Background(String, Vec<smooth_core::tidy::Id>),
}

#[derive(Default)]
pub struct Tidy {
    pub session: u64,
    pub sampled: bool,
    pub startup: Option<Vec<os::tidy::startup::Entry>>,
    pub saving: bool,
    pub measuring: bool,
    pub clearing: bool,
    pub temp: Option<u64>,
    pub removed: Option<u64>,
}

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    Browse(usize),
    NextHit(usize),
    GoDesktop,
    RenameDesktop,
    NewDesktop,
    Memory(MemoryAct),
    None,
    Open(What),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    Admin(String),
    NewWindow(String),
    Pin(String),
    Unpin(String),
    StartPin(String, bool),
    Uninstall(String),
    HideApp(String),
    ChooseIcon(String),
    ResetIcon(String),
    CloseApp(String),
    EndTask(String),
    EndProcess(EndTarget),
    Startup(smooth_core::tidy::Startup),
    ClearTemp,
    PutBack,
    Window(isize),
    CloseWindow(isize),
    Media(os::media::Cmd),
    Timer(i64),
    Focus,
    TimerPause,
    TimerStop,
    Tab(Tab),
    /// Copy it and put it where the user was writing.
    Paste(u64),
    StashCopy(u64),
    StashPin(u64),
    StashDelete(u64),
    StashClear,
    Sort(Sort),
    /// Draw on a picture.
    Edit(String),
    TodoDone(usize),
    TodoDelete(usize),
    NoteOpen(u32),
    /// Show a thread of T3 Code.
    Agent(String),
    NoteDismiss(u32),
    ToastOpen(u8),
    ToastClose(u8),
    NotesClear,
    CopyCode,
    Day(Date),
    Month,
    EventDelete(usize),
    Field(Field),
    Submit(Field),
    Slide(Slide),
    Result(usize),
    Session(Session),
    Wifi(bool),
    Bluetooth(bool),
    Connect(String, bool),
    Disconnect,
    Output(String),
    Mixer,
    Mute,
    MuteApp(String, bool),
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    TrayMenu(usize),
    Wallpaper(String),
    ScreenDay(i64),
    Url(String),
    Reveal(String),
    Copy(String),
    Town(Town),
    Set(Change),
    Autostart(bool),
    ClaudeSetup,
    ClaudeSignIn,
    /// Ask for a new version now.
    LookForUpdate,
    /// Asks first, in a program of its own that outlives this one.
    RemoveSmooth,
    Update,
    ColorPicker,
    /// Out onto the desktop, or back from it.
    Desktop,
    /// Only this app comes back from behind the desktop.
    Bring(String),
    Quit,
    RestartExplorer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    File(String),
}

impl State {
    /// Smooth has its own motion preference, independent of Windows effects.
    pub fn moves(&self) -> bool {
        self.cfg.look.animate
    }
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    /// Further things to do: glyph, name, action.
    pub more: Vec<(char, &'static str, Act)>,
    pub score: i32,
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub total: i64,
    pub ends: Instant,
    pub paused: Option<Duration>,
    pub focus: bool,
}
impl Timer {
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.ends.saturating_duration_since(Instant::now()))
    }
}

/// A notification in the corner of the screen.
#[derive(Clone, Debug)]
pub struct Card {
    /// Its own number: many notifications have none, or the same.
    pub n: u8,
    pub note: os::notify::Note,
    pub until: Instant,
}
/// So many of them at once; the oldest makes room.
pub const CARDS: usize = 3;
/// Something the pill says for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub note: os::notify::Note,
    pub until: Instant,
    /// Where a click leads.
    pub to: To,
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// Whoever sent it.
    Sender,
    /// A thread of T3 Code.
    Thread(String),
    Update,
}

/// What is known about new versions.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// The newest one, which may be the one that is running.
    pub release: Option<Release>,
    pub stage: Stage,
    /// When GitHub answered last, in local time.
    pub looked: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Rest,
    Looking,
    Fetching(f32),
    /// In place; this copy is about to end.
    Ready,
    Failed(String),
}
impl Update {
    /// A version newer than this one.
    pub fn newer(&self) -> Option<&Release> {
        self.release.as_ref().filter(|r| r.version > Version::own())
    }
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Fetching(_) | Stage::Ready)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub digits: String,
    pub from: String,
    pub copied: bool,
    pub until: Instant,
}

/// A screenshot the pill has on offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    pub until: Instant,
    /// Its picture is still on the way there.
    pub away: bool,
}

/// What the pill is showing while closed; the first that applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// Agents that wait or work, when there is nothing else to tell.
    Agents,
    Volume,
    Toast,
    Shot,
    Code,
    Timer,
    Media,
    Next(usize),
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SwitchMode {
    Idle,
    AltTab,
    WinTab,
}

pub struct State {
    pub cfg: Config,
    pub look: os::util::SystemLook,
    pub pal: Palette,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// Local time in seconds.
    pub now: i64,
    pub user: String,
    /// The key of the picture of this account.
    pub portrait: Option<String>,

    pub apps: Vec<os::apps::App>,
    pub wins: Vec<os::wins::Win>,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    pub names: HashMap<String, String>,
    pub active: isize,
    /// What the way to the desktop has put away, from the back to the front.
    pub hidden: Vec<isize>,
    /// One app was called back alone; the others still wait.
    pub called: bool,
    /// The screen where the pointer has opened the slit.
    pub slit: Option<isize>,
    pub attention: HashSet<isize>,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<smooth_core::tasks::Shortcut>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    /// Those that turned out to have none, so a letter stands for them. The others are on their way.
    pub bare: RefCell<std::collections::HashSet<String>>,
    pub wanted: RefCell<HashSet<String>>,

    pub track: Option<os::media::Track>,
    pub players: Vec<os::media::Player>,
    pub cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    pub levels: [f32; os::audio::BANDS],
    pub sound: os::audio::Sound,
    pub mixer: bool,
    /// The pointer is dragging a slider.
    pub sliding: bool,
    pub net: os::net::Net,
    pub battery: Option<os::power::Battery>,
    pub screens: Vec<os::power::Screen>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub in_use: os::privacy::InUse,

    pub stats: os::stats::Stats,
    pub memory: MemoryPanel,
    pub cpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub top: Vec<os::stats::Process>,
    pub tidy: Tidy,

    pub notes: Vec<os::notify::Note>,
    pub notes_denied: bool,
    pub toast: Option<Toast>,
    /// The oldest first.
    pub cards: Vec<Card>,
    /// The number of the next one.
    pub card_no: u8,
    /// The threads of T3 Code, once they are known.
    pub agents: Option<Vec<Agent>>,
    pub code: Option<Code>,
    pub shot: Option<Shot>,
    pub volume_until: Option<Instant>,
    pub tray: Vec<os::tray::Icon>,

    pub weather: Option<Weather>,
    pub towns: Vec<Town>,
    pub events: Vec<Event>,
    pub own: Vec<OwnEvent>,
    pub todos: Vec<Todo>,
    pub stash: Stash,
    pub screen: ScreenTime,
    pub accounts: Vec<Plan>,
    pub found: crate::jobs::Found,
    /// Discord servers the user is on.
    pub servers: Vec<String>,
    pub github: Vec<(Date, u8, u32)>,
    pub update: Update,
    pub wallpaper: Option<Rc<Bitmap>>,
    pub wallpapers: Vec<String>,
    pub recent: Vec<(String, String)>,
    pub timer: Option<Timer>,

    // The interface itself.
    pub tab: Tab,
    pub day: Date,
    pub month: bool,
    pub drafts: BTreeMap<Field, TextBox>,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    pub sort: Sort,
    /// Which of them, in search, in that list and in the switcher.
    pub selected: usize,
    pub screen_day: i64,
    pub wifi_ask: Option<String>,
    pub switch_mode: SwitchMode,
    pub desktops: crate::desktops::Desktops,
    pub switch: Vec<isize>,
    pub monitor: isize,
    /// The main one of the screens with a bar.
    pub main: isize,
    pub claude_ready: bool,
    pub autostart: bool,
}

impl State {
    pub fn new(cfg: Config, look: os::util::SystemLook) -> State {
        let accent = smooth_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            pal: Palette::new(true, accent, cfg.look.tint),
            cfg,
            look,
            accent,
            now,
            user: String::new(),
            portrait: None,
            apps: vec![],
            wins: vec![],
            owner: Default::default(),
            names: Default::default(),
            active: 0,
            hidden: vec![],
            called: false,
            slit: None,
            attention: Default::default(),
            agents: None,
            tasks: vec![],
            order: vec![],
            taskbar_pins: vec![],
            shortcuts: vec![],
            icons: Default::default(),
            bare: Default::default(),
            wanted: Default::default(),
            track: None,
            players: vec![],
            cover: None,
            levels: Default::default(),
            sound: Default::default(),
            mixer: false,
            sliding: false,
            net: Default::default(),
            battery: None,
            screens: vec![],
            mode: None,
            plans: vec![],
            in_use: Default::default(),
            stats: Default::default(),
            memory: Default::default(),
            cpu: Default::default(),
            traffic: Default::default(),
            top: vec![],
            tidy: Tidy::default(),
            notes: vec![],
            notes_denied: false,
            toast: None,
            cards: vec![],
            card_no: 0,
            code: None,
            shot: None,
            volume_until: None,
            tray: vec![],
            weather: None,
            towns: vec![],
            events: vec![],
            own: vec![],
            todos: vec![],
            stash: Default::default(),
            screen: Default::default(),
            accounts: vec![],
            found: Default::default(),
            servers: vec![],
            github: vec![],
            update: Update::default(),
            wallpaper: None,
            wallpapers: vec![],
            recent: vec![],
            timer: None,
            tab: Tab::Stash,
            day: Date::of(now),
            month: false,
            drafts: Default::default(),
            field: None,
            results: vec![],
            clips: vec![],
            sort: Sort::All,
            selected: 0,
            screen_day: 0,
            wifi_ask: None,
            switch_mode: SwitchMode::Idle,
            desktops: Default::default(),
            switch: vec![],
            monitor: 0,
            main: 0,
            claude_ready: false,
            autostart: false,
        }
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn h24(&self) -> bool {
        use smooth_core::config::Clock;
        match self.cfg.general.clock {
            Clock::Auto => self.look.h24,
            Clock::H24 => true,
            Clock::H12 => false,
        }
    }
    pub fn clock(&self, minutes: i64) -> String {
        smooth_core::date::clock(minutes, self.h24())
    }
    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    /// Which of the listed clips to begin with: the one copied last. Those kept for good stand above
    /// it. In a search the best is always the first.
    pub fn newest(&self) -> usize {
        let kept = |id: &u64| self.stash.get(*id).is_some_and(|i| i.pinned);
        self.clips.iter().position(|id| !kept(id)).filter(|_| self.draft(Field::Clips).trim().is_empty()).unwrap_or(0)
    }
    pub fn icon_target(&self, key: &str) -> Option<&str> {
        let p = &self.app(key)?.target;
        (p.contains(":\\") && p.to_ascii_lowercase().ends_with(".exe")).then_some(p)
    }
    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let icons = self.icons.borrow();
        // AppsFolder may have no image for a shortcut even when its executable does.
        let key = if matches!(icons.get(key), Some(None)) && self.bare.borrow().contains(key) { self.icon_target(key).unwrap_or(key) } else { key };
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        let (id, name) = (&n.aumid, &n.app);
        let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
        let app = self.apps.iter().find(|a| a.id == *id).or_else(|| self.apps.iter().filter(|a| under(&a.id)).max_by_key(|a| a.id.len()));
        app.or_else(|| self.apps.iter().find(|a| !name.is_empty() && a.name == *name)).map_or(id, |a| &a.id).clone()
    }
    pub fn app_name(&self, id: &str) -> String {
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        self.names.get(id).cloned().unwrap_or_else(|| os::util::file_stem(id))
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    /// Whether the bar of a screen leaves out what is on the others.
    fn own_only(&self, monitor: isize) -> bool {
        let b = &self.cfg.bar;
        b.all_screens && (b.apps_on == AppsOn::Own || b.apps_on == AppsOn::MainAndOwn && monitor != self.main)
    }
    /// The app buttons of one screen.
    pub fn tasks_on(&self, monitor: isize) -> Cow<'_, [Task]> {
        if !self.own_only(monitor) {
            return Cow::Borrowed(&self.tasks);
        }
        Cow::Owned(smooth_core::tasks::only(&self.tasks, monitor == self.main, |h| self.wins.iter().any(|w| w.hwnd == h && w.monitor == monitor)))
    }
    /// The windows an app button of that screen stands for, front to back. If they are all elsewhere, those.
    pub fn windows_on(&self, id: &str, monitor: isize) -> Vec<&os::wins::Win> {
        let all: Vec<_> = self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id)).collect();
        let own: Vec<_> = all.iter().copied().filter(|w| w.monitor == monitor).collect();
        if own.is_empty() || !self.own_only(monitor) {
            all
        } else {
            own
        }
    }
    /// Everything was put away, and nothing has come since.
    pub fn on_desktop(&self) -> bool {
        !self.hidden.is_empty() && self.wins.iter().all(|w| w.minimized)
    }
    /// These go behind the desktop.
    pub fn put_away(&mut self, out: Vec<isize>) {
        (self.hidden, self.called) = (out, false);
    }
    /// The last windows went some other way, as with Win+D: they wait in the slit too.
    pub fn gone_quiet(&mut self, seen: &[isize]) {
        if seen.is_empty() || !self.wins.iter().all(|w| w.minimized) {
            return;
        }
        let gone: Vec<isize> = seen.iter().copied().filter(|h| self.still(h)).collect();
        self.hidden.retain(|h| !gone.contains(h));
        self.hidden.extend(gone);
        self.called = false;
    }
    fn still(&self, h: &isize) -> bool {
        self.wins.iter().any(|w| w.hwnd == *h && w.minimized)
    }
    /// Apps wait behind the desktop, and the slit brings them back.
    pub fn away(&self) -> bool {
        self.on_desktop() || self.called && self.hidden.iter().any(|h| self.still(h))
    }
    /// Everything that still waits comes back.
    pub fn all_back(&mut self) -> Vec<isize> {
        self.called = false;
        std::mem::take(&mut self.hidden)
    }
    /// The windows of one app come back alone.
    pub fn call_back(&mut self, id: &str) -> Vec<isize> {
        let (back, left) = std::mem::take(&mut self.hidden).into_iter().partition(|h| self.owner.get(h).is_some_and(|o| o == id));
        (self.hidden, self.called) = (left, true);
        back
    }
    /// The apps that come back, the last used first.
    pub fn waiting(&self) -> Vec<&str> {
        let mut out: Vec<&str> = vec![];
        for id in self.hidden.iter().rev().filter(|h| self.still(h)).filter_map(|h| self.owner.get(h)) {
            if out.len() < 3 && !out.contains(&id.as_str()) {
                out.push(id);
            }
        }
        out
    }
    pub fn pill(&self) -> Pill {
        let now = Instant::now();
        let toast = self.toast.as_ref().map(|t| t.until).filter(|t| *t > now);
        let shot = self.shot.map(|s| s.until).filter(|t| *t > now);
        if self.volume_until.is_some_and(|t| t > now) {
            Pill::Volume
        } else if shot.is_some() && shot > toast {
            // Of these two whichever came last.
            Pill::Shot
        } else if toast.is_some() {
            Pill::Toast
        } else if self.code.as_ref().is_some_and(|c| c.until > now) {
            Pill::Code
        } else if self.timer.is_some() {
            Pill::Timer
        } else if self.track.as_ref().is_some_and(|t| t.playing) {
            Pill::Media
        } else if let Some(i) = self.next_event() {
            Pill::Next(i)
        } else if !self.busy_agents().is_empty() {
            Pill::Agents
        } else if self.track.is_some() {
            Pill::Media
        } else {
            Pill::Idle
        }
    }
    /// T3 Code, if it is installed.
    pub fn t3(&self) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.name.starts_with("T3 Code"))
    }
    /// The agents that wait for the user, or else those at work, if that is of interest.
    pub fn busy_agents(&self) -> Vec<&Agent> {
        let all = || self.agents.iter().flatten();
        let waiting: Vec<_> = all().filter(|a| a.phase.waits()).collect();
        if waiting.is_empty() && self.cfg.alerts.agents == Agents::All {
            all().filter(|a| a.phase == Phase::Working).collect()
        } else {
            waiting
        }
    }
    /// Does a program want the user?
    pub fn alert(&self, t: &Task) -> bool {
        t.windows.iter().any(|w| self.attention.contains(w)) || !t.windows.is_empty() && self.agents.iter().flatten().any(|a| a.phase.waits()) && self.t3().is_some_and(|a| a.id == t.id)
    }
    /// An event starting within the hour.
    fn next_event(&self) -> Option<usize> {
        self.events.iter().position(|e| !e.all_day && e.start >= self.now - 300 && e.start <= self.now + 3600)
    }
    /// Events of one day, own ones included, in order: start, end, title, place, index of an own event.
    pub fn agenda(&self, day: Date) -> Vec<(i64, i64, String, String, Option<usize>)> {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.start < b && e.end.max(e.start + 1) > a)
            .map(|e| (if e.all_day { a } else { e.start }, if e.all_day { b } else { e.end }, e.title.clone(), e.place.clone(), None))
            .collect();
        v.extend(self.own.iter().enumerate().filter(|(_, e)| e.start >= a && e.start < b).map(|(i, e)| (e.start, e.start, e.title.clone(), String::new(), Some(i))));
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        v
    }
    pub fn card(&self, n: u8) -> Option<&Card> {
        self.cards.iter().find(|c| c.n == n)
    }
    pub fn deal(&mut self, note: os::notify::Note, until: Instant) {
        self.cards.push(Card { n: self.card_no, note, until });
        self.card_no = self.card_no.wrapping_add(1);
        let over = self.cards.len().saturating_sub(CARDS);
        self.cards.drain(..over);
    }
    /// Take away those whose time is up. While one is pointed at all of them wait, or they would move
    /// under the pointer.
    pub fn collect(&mut self, now: Instant, pointed: bool) {
        if pointed {
            let least = now + Duration::from_millis(1500);
            self.cards.iter_mut().for_each(|c| c.until = c.until.max(least));
        }
        self.cards.retain(|c| c.until > now);
    }
    pub fn unread(&self) -> usize {
        self.notes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn motion_does_not_follow_windows_effects() {
        let look = os::util::SystemLook { dark: true, transparency: true, animations: false, h24: true, polish: false, accent: None };
        let mut st = State::new(Default::default(), look);
        assert!(st.moves());
        st.look.animations = true;
        assert!(st.moves());
        st.cfg.look.animate = false;
        assert!(!st.moves());
    }
    #[test]
    fn one_app_comes_back_and_the_others_stay_behind_the_glass() {
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        let mut st = State::new(Default::default(), look);
        for (hwnd, app) in [(1, "a"), (2, "b"), (3, "a"), (4, "c")] {
            st.owner.insert(hwnd, app.into());
            st.wins.push(os::wins::Win { hwnd, title: app.into(), aumid: app.into(), exe: String::new(), pid: 1, minimized: true, monitor: 1, size: (800, 600) });
        }
        st.put_away(vec![1, 2, 3, 4]);
        assert_eq!(st.waiting(), ["c", "a", "b"]);
        assert_eq!(st.call_back("a"), [1, 3]);
        st.wins.iter_mut().filter(|w| w.hwnd % 2 == 1).for_each(|w| w.minimized = false);
        assert!(!st.on_desktop() && st.away());
        assert_eq!(st.waiting(), ["c", "b"]);
        // One of the others was opened from the bar in the meantime.
        st.wins[1].minimized = false;
        assert_eq!(st.waiting(), ["c"]);
        st.wins[3].minimized = false;
        assert!(!st.away());
        st.put_away(vec![1, 2]);
        assert!(!st.called);
        // Win+D instead of the slit.
        st.hidden.clear();
        st.gone_quiet(&[1, 4]);
        assert!(!st.away());
        st.wins.iter_mut().for_each(|w| w.minimized = true);
        st.gone_quiet(&[2, 4]);
        assert_eq!((st.away(), st.waiting()), (true, vec!["c", "b"]));
    }
    #[test]
    fn missing_shortcut_icon_asks_for_the_executable_only_after_a_miss() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None });
        let path = r"C:\Example\Example.exe";
        st.apps.push(os::apps::App { id: "Example".into(), target: path.into(), ..Default::default() });
        st.icons.borrow_mut().insert("Example".into(), None);
        assert!(st.icon("Example").is_none());
        assert!(st.wanted.borrow().is_empty());
        st.bare.borrow_mut().insert("Example".into());
        assert!(st.icon("Example").is_none());
        assert!(st.wanted.borrow().contains(path));
        st.icons.borrow_mut().insert(path.into(), Some(Bitmap::new(1, 1, vec![255; 4])));
        assert!(st.icon("Example").is_some());
    }

    #[test]
    fn cards_come_and_go() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None });
        let note = |t: &str| os::notify::Note { id: 0, app: "Chat".into(), aumid: String::new(), title: t.into(), body: String::new(), at: 0, face: None, link: None };
        let now = Instant::now();
        let secs = |s| now + Duration::from_secs(s);
        st.card_no = 254;
        for (i, t) in ["a", "b", "c", "d"].iter().enumerate() {
            st.deal(note(t), secs(6 + i as u64));
        }
        let names = |st: &State| st.cards.iter().map(|c| c.note.title.clone()).collect::<String>();
        assert_eq!(names(&st), "bcd", "three at most, and the oldest goes");
        assert_eq!(st.card(0).map(|c| c.note.title.as_str()), Some("c"), "each has a number of its own, past 255 too");
        st.collect(secs(7), true);
        assert_eq!(names(&st), "bcd", "nothing moves under the pointer");
        st.collect(secs(8) + Duration::from_millis(400), false);
        assert_eq!(names(&st), "bcd", "and not right after it either");
        st.collect(secs(8) + Duration::from_millis(600), false);
        assert_eq!(names(&st), "d");
        st.collect(secs(9), false);
        assert!(st.cards.is_empty());
    }
    #[test]
    fn a_second_screen_shows_what_is_on_it() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None });
        st.main = 1;
        for (hwnd, id, monitor) in [(10, "a", 1), (11, "a", 2), (12, "b", 1)] {
            st.wins.push(os::wins::Win { hwnd, title: "x".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: false, monitor, size: (1600, 1000) });
            st.owner.insert(hwnd, id.into());
        }
        let task = |id: &str, windows: &[isize], pinned| Task { id: id.into(), windows: windows.to_vec(), pinned };
        st.tasks = vec![task("pin", &[], true), task("a", &[10, 11], false), task("b", &[12], false)];
        let shown = |st: &State, m| st.tasks_on(m).iter().map(|t| format!("{}{}", t.id, t.windows.len())).collect::<Vec<_>>().join(" ");
        let windows = |st: &State, id, m| st.windows_on(id, m).iter().map(|w| w.hwnd).collect::<Vec<_>>();
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "pin0 a2 b1".into()));
        st.cfg.bar.apps_on = AppsOn::MainAndOwn;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "a1".into()));
        assert_eq!((windows(&st, "a", 1), windows(&st, "a", 2)), (vec![10, 11], vec![11]));
        assert_eq!(windows(&st, "b", 2), [12], "better the one elsewhere than a second one");
        st.cfg.bar.apps_on = AppsOn::Own;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a1 b1".into(), "a1".into()));
        // With a single bar nothing may go missing.
        st.cfg.bar.all_screens = false;
        assert_eq!(shown(&st, 1), "pin0 a2 b1");
    }
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None });
        let d = Date::new(2026, 12, 24);
        st.events = vec![Event { title: "Holiday".into(), place: String::new(), start: d.at(0), end: d.add(2).at(0), all_day: true }];
        for day in [d, d.add(1)] {
            let v = st.agenda(day);
            assert_eq!((v.len(), v[0].0, v[0].1), (1, day.at(0), day.add(1).at(0)));
        }
        assert!(st.agenda(d.add(2)).is_empty());
    }
}
