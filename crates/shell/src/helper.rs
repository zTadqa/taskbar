// Shell extensions, codecs and their heaps live only as long as this pipe.
use smooth_core::{
    color::Color,
    i18n,
    removal::{Entry, Remove},
    tasks::Shortcut,
    toast::Face,
};
use smooth_platform::{
    apps::{self, App},
    files::{self, Hit},
    image::{self, Pixels},
    notify::{self, Cmd, Listed, Note},
    util,
    wallpaper::{self, Picture},
};
use std::{
    collections::BTreeMap,
    io::{self, BufReader, BufWriter, Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{channel, Receiver, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

const IDLE: Duration = Duration::from_secs(10);
const LIMIT: Duration = Duration::from_secs(30);

pub type Screen = (isize, i32, i32, i32, i32);

#[derive(Debug, PartialEq)]
pub enum Job {
    Icon(String, i32),
    Pins,
    Apps,
    Recent,
    Wallpapers,
    Files(String),
    Elsewhere(String, u32),
    Wallpaper((i32, i32), Vec<Screen>),
    /// What is shown at a point of the desktop.
    Current(i32, i32),
    /// Make the file with the pictures of a virtual desktop.
    Desktop(Picture, u64),
    Notes(Cmd, bool),
}

#[derive(Debug, PartialEq)]
pub enum Answer {
    Icon(Option<Pixels>),
    Pins(Vec<Shortcut>),
    Apps(Vec<App>),
    Recent(Vec<(String, String)>),
    Wallpapers(Vec<String>),
    Files(Vec<Hit>),
    Wallpaper(Pixels, Option<Color>, Vec<(isize, Pixels)>),
    Current(Picture),
    Desktop(bool),
    Notes(Option<Listed>),
    Idle,
}

pub const HITS: usize = 8;

impl Job {
    fn run(self) -> Answer {
        match self {
            Self::Icon(key, size) => Answer::Icon(std::panic::catch_unwind(|| crate::icons::load_at(&key, size)).unwrap_or_default()),
            Self::Pins => Answer::Pins(apps::taskbar_pins()),
            Self::Apps => {
                let mut v = apps::installed();
                for g in apps::steam() {
                    // Steam puts shortcuts of its own into the Start menu.
                    if !v.iter().any(|a| a.name == g.name) {
                        v.push(g);
                    }
                }
                v.sort_by_key(|a| a.name.chars().flat_map(|c| smooth_core::search::fold(c).to_lowercase()).collect::<String>());
                Answer::Apps(v)
            }
            Self::Recent => Answer::Recent(apps::recent(6)),
            Self::Wallpapers => Answer::Wallpapers(wallpaper::choices(60)),
            Self::Files(q) => Answer::Files(files::search(&q, HITS).unwrap_or_default()),
            Self::Elsewhere(q, n) => Answer::Files(files::elsewhere(&q, n as usize)),
            Self::Wallpaper(main, screens) => wallpaper(main, screens),
            Self::Current(x, y) => Answer::Current(wallpaper::current(x, y)),
            Self::Notes(cmd, every_way) => Answer::Notes(notify::look(cmd, every_way)),
            Self::Desktop(picture, id) => {
                // Keep the original aspect ratio. Each screen crops this once to its own shape.
                let sharp = match &picture {
                    Picture::Colour(..) => wallpaper::pixels(&picture, 1, 1),
                    Picture::File(path) => image::load(path, 1536).unwrap_or_else(|_| wallpaper::pixels(&Picture::Colour(20, 22, 30), 1, 1)),
                };
                let k = 480. / sharp.w.max(sharp.h) as f32;
                let mut soft = sharp.thumbnail((sharp.w as f32 * k).round() as u32, (sharp.h as f32 * k).round() as u32);
                soft.blur(11);
                let mut clear = sharp.thumbnail((sharp.w as f32 * k * 2.).round() as u32, (sharp.h as f32 * k * 2.).round() as u32);
                clear.blur(3);
                Answer::Desktop(keep(id, &(sharp, clear, soft)).is_ok())
            }
        }
    }
}

/// A narrow desktop leaf only needs a few columns of its wallpaper. Store the
/// sharp image in vertical bands, with one band each for the two blurred views.
/// A band is raw BGRA unless lossless compression at least halves its size.
const ART_FORMAT: &[u8; 4] = b"SMA2";
const BAND: u32 = 96;

pub struct Art {
    data: Box<dyn AsRef<[u8]>>,
    planes: [Plane; 3],
}

#[derive(Default)]
struct Plane {
    w: u32,
    h: u32,
    step: u32,
    bands: Vec<std::ops::Range<usize>>,
}

#[derive(Clone, Copy)]
pub enum Look {
    Sharp,
    Clear,
    Soft,
}

impl Art {
    pub fn new(data: Box<dyn AsRef<[u8]>>) -> Option<Art> {
        let all: &[u8] = (*data).as_ref();
        let tiled = all.starts_with(ART_FORMAT);
        let mut rest = all.strip_prefix(ART_FORMAT).unwrap_or(all);
        let mut planes = <[Plane; 3]>::default();
        for (i, p) in planes.iter_mut().enumerate() {
            let (w, h) = <(u32, u32)>::get(&mut rest).ok()?;
            if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
                return None;
            }
            let step = if tiled && i == 0 { BAND } else { w };
            (p.w, p.h, p.step) = (w, h, step);
            for x in (0..w).step_by(step as usize) {
                let bytes = step.min(w - x) * h * 4;
                let n = if tiled { u32::get(&mut rest).ok()? } else { bytes };
                if n == 0 || (n != bytes && n > bytes / 2) {
                    return None;
                }
                let start = all.len() - rest.len();
                rest = rest.get(n as usize..)?;
                p.bands.push(start..all.len() - rest.len());
            }
        }
        rest.is_empty().then_some(Art { data, planes })
    }
    pub fn open(id: u64) -> Option<Art> {
        let art = Art::new(Box::new(image::Mapped::open(&art_file(id)).ok()?));
        if art.is_none() {
            // The next look at the desktops makes it again.
            let _ = std::fs::remove_file(art_file(id));
        }
        art
    }

    pub fn size(&self, look: Look) -> (u32, u32) {
        let p = &self.planes[look as usize];
        (p.w, p.h)
    }

    /// Return the row stride in pixels and a view starting at the crop.
    /// A single band can be uploaded directly, including legacy cache files.
    pub fn crop(&self, look: Look, [x, y, right, bottom]: [u32; 4]) -> Option<(u32, std::borrow::Cow<'_, [u8]>)> {
        use std::borrow::Cow;
        let p = &self.planes[look as usize];
        if x >= right || y >= bottom || right > p.w || bottom > p.h {
            return None;
        }
        let (first, last) = (x / p.step, (right - 1) / p.step);
        let stride = (right - x) as usize * 4;
        let mut out = Vec::new();
        for i in first..=last {
            let left = i * p.step;
            let width = p.step.min(p.w - left);
            let data = &(*self.data).as_ref()[p.bands[i as usize].clone()];
            let len = (width * p.h * 4) as usize;
            let offset = ((y * width + x.saturating_sub(left)) * 4) as usize;
            if first == last && data.len() == len {
                return Some((width, Cow::Borrowed(&data[offset..])));
            }
            let pixels = if data.len() == len { Cow::Borrowed(data) } else { Cow::Owned(smooth_compose::unpack_checked(data, len)?) };
            if first == last {
                let mut owned = pixels.into_owned();
                owned.drain(..offset);
                return Some((width, Cow::Owned(owned)));
            }
            if out.is_empty() {
                out.resize(stride * (bottom - y) as usize, 0);
            }
            let pos = left.saturating_sub(x) as usize * 4;
            let n = ((left + width).min(right) - left.max(x)) as usize * 4;
            for (src, dst) in pixels[offset..].chunks(width as usize * 4).zip(out.chunks_exact_mut(stride)) {
                dst[pos..pos + n].copy_from_slice(&src[..n]);
            }
        }
        Some((right - x, Cow::Owned(out)))
    }
}

fn write_art(out: &mut dyn Write, art: &(Pixels, Pixels, Pixels)) -> io::Result<()> {
    out.write_all(ART_FORMAT)?;
    let mut buf = Vec::new();
    for (p, step) in [(&art.0, BAND), (&art.1, art.1.w), (&art.2, art.2.w)] {
        check((1..=4096).contains(&p.w) && (1..=4096).contains(&p.h) && p.bgra.len() == (p.w * p.h * 4) as usize)?;
        (p.w, p.h).put(out)?;
        for x in (0..p.w).step_by(step as usize) {
            let width = step.min(p.w - x);
            let raw = if width == p.w {
                &p.bgra[..]
            } else {
                buf.clear();
                for row in p.bgra.chunks_exact(p.w as usize * 4) {
                    buf.extend_from_slice(&row[x as usize * 4..(x + width) as usize * 4]);
                }
                &buf[..]
            };
            let small = (raw.len() >= 4096).then(|| smooth_compose::pack_pixels(raw)).flatten().filter(|b| b.len() <= raw.len() / 2);
            let bytes = small.as_deref().unwrap_or(raw);
            (bytes.len() as u32).put(out)?;
            out.write_all(bytes)?;
        }
    }
    Ok(())
}

fn folder() -> PathBuf {
    util::data_dir().join("desktops")
}
pub fn art_file(id: u64) -> PathBuf {
    folder().join(format!("{id:016x}"))
}
/// What such a file holds.
pub fn pack(art: &(Pixels, Pixels, Pixels)) -> Vec<u8> {
    let mut b = vec![];
    write_art(&mut b, art).expect("valid desktop pictures");
    b
}
fn keep(id: u64, art: &(Pixels, Pixels, Pixels)) -> io::Result<()> {
    std::fs::create_dir_all(folder())?;
    // Under its own name only when it is whole.
    let part = art_file(id).with_extension(std::process::id().to_string());
    // Finish and close the staging file before publishing it.
    let done = std::fs::File::create(&part).and_then(|mut file| write_art(&mut file, art)).and_then(|_| std::fs::rename(&part, art_file(id)));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}
/// Delete the pictures of wallpapers that are gone.
pub fn tidy(used: &[u64]) {
    for f in std::fs::read_dir(folder()).into_iter().flatten().flatten() {
        // Only what was put here by us.
        let ours = f.file_name().to_str().filter(|n| n.len() == 16).and_then(|n| u64::from_str_radix(n, 16).ok());
        if ours.is_some_and(|id| !used.contains(&id)) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

fn wallpaper(main: (i32, i32), screens: Vec<Screen>) -> Answer {
    let primary = wallpaper::current(main.0, main.1);
    let mut groups = std::collections::HashMap::<_, Vec<_>>::new();
    for (id, x, y, w, h) in screens {
        let centre = (x + w / 2, y + h / 2);
        let picture = if centre == main { primary.clone() } else { wallpaper::current(centre.0, centre.1) };
        groups.entry(picture).or_default().push((id, (w / 8).max(1) as u32, (h / 8).max(1) as u32));
    }
    let mut blurred = vec![];
    let mut render = |pixels: &dyn Fn(u32, u32) -> Pixels, screens: Vec<_>| {
        for (id, w, h) in screens {
            let mut p = pixels(w, h);
            p.blur(9);
            blurred.push((id, p));
        }
    };
    let small = {
        let targets = groups.remove(&primary).unwrap_or_default();
        let pixels = wallpaper::reductions(&primary, !targets.is_empty());
        render(&pixels, targets);
        pixels(320, 180)
    };
    for (picture, targets) in groups {
        render(&wallpaper::reductions(&picture, targets.len() > 1), targets);
    }
    let accent = smooth_core::color::accent(&small.rgba());
    Answer::Wallpaper(small, accent, blurred)
}

// The pipe carries a number and a tagged value. Only strings and lists need lengths.
// Bound a whole message as well as each field, without staging it in a second buffer.
trait Wire: Sized {
    fn put(&self, w: &mut dyn Write) -> io::Result<()>;
    fn get(r: &mut dyn Read) -> io::Result<Self>;
}

fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

macro_rules! numbers {
    ($($t:ty),*) => {$(
        impl Wire for $t {
            fn put(&self, w: &mut dyn Write) -> io::Result<()> {
                w.write_all(&self.to_le_bytes())
            }
            fn get(r: &mut dyn Read) -> io::Result<Self> {
                let mut b = [0; size_of::<Self>()];
                r.read_exact(&mut b)?;
                Ok(Self::from_le_bytes(b))
            }
        }
    )*};
}
numbers!(u8, u32, i32, u64, i64, isize, f32);

impl Wire for bool {
    fn put(&self, w: &mut dyn Write) -> io::Result<()> {
        (*self as u8).put(w)
    }
    fn get(r: &mut dyn Read) -> io::Result<Self> {
        let b = u8::get(r)?;
        check(b <= 1)?;
        Ok(b != 0)
    }
}
impl<T: Wire> Wire for Option<T> {
    fn put(&self, w: &mut dyn Write) -> io::Result<()> {
        self.is_some().put(w)?;
        if let Some(v) = self {
            v.put(w)?;
        }
        Ok(())
    }
    fn get(r: &mut dyn Read) -> io::Result<Self> {
        bool::get(r)?.then(|| T::get(r)).transpose()
    }
}
impl Wire for String {
    fn put(&self, w: &mut dyn Write) -> io::Result<()> {
        check(self.len() <= 128 * 1024)?;
        (self.len() as u32).put(w)?;
        w.write_all(self.as_bytes())
    }
    fn get(r: &mut dyn Read) -> io::Result<Self> {
        let n = u32::get(r)?;
        check(n <= 128 * 1024)?;
        let mut b = vec![0; n as usize];
        r.read_exact(&mut b)?;
        String::from_utf8(b).map_err(|_| io::ErrorKind::InvalidData.into())
    }
}
impl<T: Wire> Wire for Vec<T> {
    fn put(&self, w: &mut dyn Write) -> io::Result<()> {
        check(self.len() <= 65536)?;
        (self.len() as u32).put(w)?;
        self.iter().try_for_each(|v| v.put(w))
    }
    fn get(r: &mut dyn Read) -> io::Result<Self> {
        let n = u32::get(r)?;
        check(n <= 65536)?;
        (0..n).map(|_| T::get(r)).collect()
    }
}
impl Wire for Pixels {
    fn put(&self, w: &mut dyn Write) -> io::Result<()> {
        self.w.put(w)?;
        self.h.put(w)?;
        w.write_all(&self.bgra)
    }
    fn get(r: &mut dyn Read) -> io::Result<Self> {
        let (w, h) = (u32::get(r)?, u32::get(r)?);
        check((1..=4096).contains(&w) && (1..=4096).contains(&h))?;
        let mut bgra = vec![0; (w * h * 4) as usize];
        r.read_exact(&mut bgra)?;
        Ok(Pixels { w, h, bgra })
    }
}

macro_rules! tuple {
    ($($i:tt $t:ident),+) => {
        impl<$($t: Wire),+> Wire for ($($t),+) {
            fn put(&self, w: &mut dyn Write) -> io::Result<()> {
                $(self.$i.put(w)?;)+
                Ok(())
            }
            fn get(r: &mut dyn Read) -> io::Result<Self> {
                Ok(($($t::get(r)?),+))
            }
        }
    };
}
tuple!(0 A, 1 B);
tuple!(0 A, 1 B, 2 C);
tuple!(0 A, 1 B, 2 C, 3 D, 4 E);

macro_rules! fields {
    ($t:ident, $($field:ident),+) => {
        impl Wire for $t {
            fn put(&self, w: &mut dyn Write) -> io::Result<()> {
                $(self.$field.put(w)?;)+
                Ok(())
            }
            fn get(r: &mut dyn Read) -> io::Result<Self> {
                Ok(Self { $($field: Wire::get(r)?),+ })
            }
        }
    };
}
fields!(Color, r, g, b, a);
fields!(Shortcut, id, program, file);
fields!(Entry, key, name, place, icon, command);
fields!(App, id, name, target, place, remove);
fields!(Hit, name, path, folder);
fields!(Face, path, round);
fields!(Note, id, app, aumid, title, body, at, face, link);
fields!(Listed, allowed, ids, notes, until);

macro_rules! cases {
    ($t:ident, $($n:literal $case:ident $(($($field:ident),+))?),+ $(,)?) => {
        impl Wire for $t {
            fn put(&self, w: &mut dyn Write) -> io::Result<()> {
                match self {
                    $(Self::$case $(($($field),+))? => {
                        ($n as u8).put(w)?;
                        $($($field.put(w)?;)+)?
                    })+
                }
                Ok(())
            }
            fn get(r: &mut dyn Read) -> io::Result<Self> {
                Ok(match u8::get(r)? {
                    $($n => Self::$case $(($(cases!(@read $field r)),+))?,)+
                    _ => return Err(io::ErrorKind::InvalidData.into()),
                })
            }
        }
    };
    (@read $field:ident $r:ident) => { Wire::get($r)? };
}
cases!(Picture, 0 File(path), 1 Colour(red, green, blue));
cases!(Remove, 0 No, 1 List, 2 Steam(id), 3 Package(name), 4 Entry(entry));
cases!(Cmd, 0 Look, 1 Remove(id), 2 Clear);
cases!(Job,
    0 Icon(key, size), 1 Pins, 2 Apps, 3 Recent, 4 Wallpapers, 5 Files(query), 6 Elsewhere(query, n),
    7 Wallpaper(main, screens), 8 Current(x, y), 9 Desktop(picture, id),
    10 Notes(cmd, every_way),
);
cases!(Answer,
    0 Icon(p), 1 Pins(pins), 2 Apps(apps), 3 Recent(files), 4 Wallpapers(paths), 5 Files(hits),
    7 Wallpaper(small, accent, blurred), 8 Current(picture), 9 Desktop(made), 10 Idle, 11 Notes(listed),
);

fn request(r: &mut dyn Read) -> io::Result<(u64, bool, Job)> {
    let (id, polish, job) = <(u64, bool, Job)>::get(&mut r.take(8 << 20))?;
    check(id != 0)?;
    check(match &job {
        Job::Icon(_, size) => (1..=512).contains(size),
        Job::Elsewhere(_, n) => (1..=HITS as u32).contains(n),
        Job::Wallpaper(_, screens) => {
            screens.len() <= 64
                && screens.iter().all(|&(_, x, y, w, h)| (1..=32768).contains(&w) && (1..=32768).contains(&h) && x.checked_add(w / 2).is_some() && y.checked_add(h / 2).is_some())
                && screens.iter().map(|&(_, _, _, w, h)| (w / 8).max(1) as u64 * (h / 8).max(1) as u64).sum::<u64>() <= 24 << 20
        }
        _ => true,
    })?;
    Ok((id, polish, job))
}

fn answer(r: &mut dyn Read) -> io::Result<(u64, Answer)> {
    let (id, a) = <(u64, Answer)>::get(&mut r.take(128 << 20))?;
    check((id == 0) == matches!(a, Answer::Idle))?;
    if let Answer::Wallpaper(_, Some(c), _) = &a {
        check([c.r, c.g, c.b, c.a].iter().all(|v| v.is_finite()))?;
    }
    Ok((id, a))
}

struct Work {
    job: Job,
    done: Box<dyn FnOnce(Answer) + Send>,
}

impl Work {
    fn run(self) {
        (self.done)(self.job.run());
    }
}

// Windows takes some 35 ms for one store icon. Other jobs must not queue behind the pictures.
struct Workers(Sender<Work>);
impl Workers {
    fn new() -> Self {
        let (tx, rx) = channel::<Work>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..4 {
            let rx = rx.clone();
            util::thread("pictures", move || loop {
                let Ok(work) = rx.lock().unwrap().recv() else { return };
                work.run();
            });
        }
        Self(tx)
    }

    fn push(&self, work: Work) {
        if matches!(work.job, Job::Icon(..)) {
            if let Err(e) = self.0.send(work) {
                util::thread("picture", move || e.0.run());
            }
        } else {
            util::thread("shell job", move || work.run());
        }
    }
}

fn reply(id: u64, a: Answer) {
    let mut out = BufWriter::new(io::stdout().lock());
    if (id, a).put(&mut out).and_then(|_| out.flush()).is_err() {
        std::process::exit(1);
    }
}

/// Read even while a codec is busy. EOF must take the whole process with it.
pub fn serve() -> ! {
    std::panic::set_hook(Box::new(|_| std::process::exit(1)));
    let (busy, activity) = channel();
    std::thread::spawn(move || {
        let mut count = 0;
        loop {
            let change = if count == 0 { activity.recv_timeout(IDLE).ok() } else { activity.recv().ok() };
            let Some(change) = change else {
                // A request crossing this goodbye belongs to the next helper, not the fallback.
                reply(0, Answer::Idle);
                std::process::exit(0)
            };
            count += change;
        }
    });
    let workers = Workers::new();
    let mut input = io::stdin().lock();
    while let Ok((id, polish, job)) = request(&mut input) {
        i18n::set_polish(polish);
        let _ = busy.send(1);
        let busy = busy.clone();
        workers.push(Work {
            job,
            done: Box::new(move |a| {
                reply(id, a);
                let _ = busy.send(-1);
            }),
        });
    }
    std::process::exit(0)
}

enum Event {
    Ask(Work),
    Got(u64, Answer),
    Broken,
    Stop(Sender<()>),
}

static PIPE: Mutex<Option<Sender<Event>>> = Mutex::new(None);
static STOPPING: AtomicBool = AtomicBool::new(false);
// A file which brought the helper down must not start it over and over again.
static LOCAL: AtomicBool = AtomicBool::new(false);

fn open() -> Sender<Event> {
    let (tx, rx) = channel();
    let send = tx.clone();
    std::thread::spawn(move || {
        util::stand_back();
        let child = if LOCAL.load(Relaxed) { None } else { std::env::current_exe().and_then(|exe| launch(&exe)).ok() };
        client(child, send, rx);
    });
    tx
}

/// Let the first launch overlap the time it takes to build the bar.
pub fn start() {
    PIPE.lock().unwrap().get_or_insert_with(open);
}

pub fn ask(job: Job, done: impl FnOnce(Answer) + Send + 'static) {
    submit(Work { job, done: Box::new(done) });
}

fn submit(work: Work) {
    let mut pipe = PIPE.lock().unwrap();
    if !STOPPING.load(Relaxed) {
        let _ = pipe.get_or_insert_with(open).send(Event::Ask(work));
    }
}

/// Only the desktop lister waits: its cache and the order of snapshots belong to that thread.
pub fn get(job: Job) -> Option<Answer> {
    let (tx, rx) = channel();
    ask(job, move |a| {
        let _ = tx.send(a);
    });
    rx.recv_timeout(LIMIT * 2).ok()
}

/// Release the executable before an installer waiting for the bar goes on.
pub fn stop() {
    STOPPING.store(true, Relaxed);
    let (tx, rx) = channel();
    if let Some(pipe) = PIPE.lock().unwrap().as_ref() {
        let _ = pipe.send(Event::Stop(tx));
    } else {
        return;
    }
    let _ = rx.recv_timeout(Duration::from_secs(1));
}

fn launch(exe: &std::path::Path) -> io::Result<Child> {
    Command::new(exe).arg("--helper").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn()
}

type Pending = BTreeMap<u64, (Instant, Work)>;

// A blocked pipe must not hold up either the interface or the timeout on an unanswered job.
fn connect(child: &mut Child, tx: Sender<Event>) -> Sender<Vec<u8>> {
    let mut output = BufReader::new(child.stdout.take().unwrap());
    std::thread::spawn(move || {
        util::stand_back();
        while let Ok((id, a)) = answer(&mut output) {
            if tx.send(Event::Got(id, a)).is_err() {
                return;
            }
        }
        let _ = tx.send(Event::Broken);
    });
    let mut input = child.stdin.take().unwrap();
    let (send, packets) = channel::<Vec<u8>>();
    std::thread::spawn(move || {
        util::stand_back();
        for b in packets {
            if input.write_all(&b).is_err() {
                // The reader gets the last replies before it sees EOF.
                break;
            }
        }
    });
    send
}

fn exchange(rx: &Receiver<Event>, send: Sender<Vec<u8>>, open: &mut Pending) -> Option<Event> {
    let mut serial = 0u64;
    loop {
        let left = open.first_key_value().map_or(IDLE + LIMIT, |(_, (start, _))| LIMIT.saturating_sub(start.elapsed()));
        if left.is_zero() {
            return None;
        }
        match rx.recv_timeout(left).ok()? {
            end @ (Event::Stop(_) | Event::Got(0, Answer::Idle)) => return Some(end),
            Event::Ask(work) => {
                serial += 1;
                let mut b = vec![];
                let written = (serial, i18n::polish()).put(&mut b).and_then(|_| work.job.put(&mut b));
                open.insert(serial, (Instant::now(), work));
                written.ok()?;
                let _ = send.send(b);
            }
            Event::Got(id, a) => {
                let (_, work) = open.get(&id)?;
                if !matches!(
                    (&work.job, &a),
                    (Job::Icon(..), Answer::Icon(_))
                        | (Job::Pins, Answer::Pins(_))
                        | (Job::Apps, Answer::Apps(_))
                        | (Job::Recent, Answer::Recent(_))
                        | (Job::Wallpapers, Answer::Wallpapers(_))
                        | (Job::Files(_) | Job::Elsewhere(..), Answer::Files(_))
                        | (Job::Wallpaper(..), Answer::Wallpaper(..))
                        | (Job::Current(..), Answer::Current(_))
                        | (Job::Desktop(..), Answer::Desktop(_))
                        | (Job::Notes(..), Answer::Notes(_))
                ) {
                    return None;
                }
                let (_, work) = open.remove(&id)?;
                (work.done)(a);
            }
            Event::Broken => return None,
        }
    }
}

fn client(child: Option<Child>, tx: Sender<Event>, rx: Receiver<Event>) {
    let mut open = Pending::new();
    if let Some(mut child) = child {
        let send = connect(&mut child, tx);
        let end = exchange(&rx, send, &mut open);
        let _ = child.kill();
        let _ = child.wait();
        if let Some(Event::Stop(done)) = end {
            let _ = done.send(());
            return;
        }
        if end.is_some() || open.is_empty() {
            return retire(rx, open);
        }
    }
    LOCAL.store(true, Relaxed);
    let workers = Workers::new();
    for (_, work) in open.into_values() {
        workers.push(work);
    }
    while let Ok(e) = rx.recv_timeout(IDLE) {
        match e {
            Event::Ask(work) => workers.push(work),
            Event::Stop(_) => break,
            _ => {}
        }
    }
    retire(rx, Pending::new());
}

fn retire(rx: Receiver<Event>, open: Pending) {
    // A request may have arrived just as the helper left. Detach before draining the last senders.
    PIPE.lock().unwrap().take();
    for (_, work) in open.into_values() {
        submit(work);
    }
    for e in rx.try_iter() {
        if let Event::Ask(work) = e {
            submit(work);
        }
    }
}
