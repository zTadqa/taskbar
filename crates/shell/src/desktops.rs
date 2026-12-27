//! Desktop snapshots never enter the task list. At rest the reader sleeps on its channel.
use crate::{
    app::App,
    jobs::{Link, Msg},
    state::*,
    views::topic,
};
use smooth_compose::Bitmap;
use smooth_core::{fold, i18n::tr};
use smooth_platform::{
    desktops::{self, Desktop},
    image::Pixels,
    util,
    wallpaper::{self, Picture},
    wins::{self, Lister, Win},
};
use std::{
    collections::HashMap,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{channel, Sender},
        Arc,
    },
};

#[derive(Clone, Copy, PartialEq)]
pub enum Landing {
    New,
    Shown,
    Window(isize),
}

pub struct Snapshot {
    list: Vec<Desktop>,
    at: usize,
    art: Vec<usize>,
    fresh: Vec<(usize, Pixels, Pixels)>,
}

pub fn worker(link: &Link) -> Sender<(i32, i32)> {
    let link = link.clone();
    let (tx, rx) = channel();
    util::thread("virtual desktops", move || {
        let lister = Lister::default();
        let mut cache = HashMap::new();
        let mut serial = 0;
        while let Ok(point) = rx.recv() {
            let (x, y) = rx.try_iter().last().unwrap_or(point);
            let (list, at) = desktops::list(&lister);
            let fallback = wallpaper::current(x, y);
            let mut fresh = vec![];
            let art: Vec<_> = list
                .iter()
                .map(|d| {
                    let picture = if d.wallpaper.is_empty() || !std::path::Path::new(&d.wallpaper).is_file() { fallback.clone() } else { Picture::File(d.wallpaper.clone()) };
                    let modified = match &picture {
                        Picture::File(file) => std::fs::metadata(file).and_then(|m| m.modified()).ok(),
                        _ => None,
                    };
                    *cache.entry((picture, modified)).or_insert_with_key(|(picture, _)| {
                        // Keep the original aspect ratio. Each screen crops this once to its own shape.
                        let sharp = match picture {
                            Picture::Colour(..) => wallpaper::pixels(picture, 1, 1),
                            Picture::File(path) => smooth_platform::image::load(path, 1536).unwrap_or_else(|_| wallpaper::pixels(&Picture::Colour(20, 22, 30), 1, 1)),
                        };
                        let k = 480. / sharp.w.max(sharp.h) as f32;
                        let mut soft = sharp.thumbnail((sharp.w as f32 * k).round() as u32, (sharp.h as f32 * k).round() as u32);
                        soft.blur(11);
                        serial += 1;
                        fresh.push((serial, sharp, soft));
                        serial
                    })
                })
                .collect();
            cache.retain(|_, v| art.contains(v));
            link.send(Msg::Desktops(Snapshot { list, at, art, fresh }));
        }
    });
    tx
}

pub struct Art {
    pub sharp: Rc<Bitmap>,
    pub soft: Rc<Bitmap>,
}

#[derive(Default)]
pub struct Desktops {
    pub list: Vec<Desktop>,
    pub at: usize,
    pub shown: usize,
    pub hover: Option<usize>,
    pub art: Vec<usize>,
    pub images: HashMap<usize, Art>,
    /// The apps of the windows on the other desktops.
    pub owner: HashMap<isize, String>,
    pub pending: Option<Arc<AtomicBool>>,
}

impl Desktops {
    pub fn here(&self) -> bool {
        self.at == self.shown
    }
    pub fn name(&self, i: usize) -> String {
        self.list.get(i).map(|d| d.name.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| format!("{} {}", tr("Desktop"), i + 1))
    }
    pub fn image(&self, i: usize) -> Option<&Art> {
        self.images.get(self.art.get(i)?)
    }
}

impl State {
    /// Which app each window belongs to.
    pub fn owners(&self, list: &[Win]) -> HashMap<isize, String> {
        use smooth_core::tasks::{match_app, own_shortcut};
        let apps: Vec<(&str, &str)> = self.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let app = |w: &Win| {
            let own = own_shortcut(&w.aumid, &self.shortcuts, &apps).map(str::to_string);
            own.or_else(|| match_app(&w.aumid, &w.exe, &apps).map(|i| self.apps[i].id.clone()))
                // A pinned program that is not in the app list goes by its path.
                .unwrap_or_else(|| if w.exe.is_empty() { &w.aumid } else { &w.exe }.clone())
        };
        list.iter().map(|w| (w.hwnd, app(w))).collect()
    }
    pub fn desk_windows(&self, i: usize) -> &[Win] {
        if self.desktops.at == i {
            &self.wins
        } else {
            self.desktops.list.get(i).map_or(&[], |d| &d.windows)
        }
    }
    pub fn switch_windows(&self) -> &[Win] {
        if self.switch_mode == SwitchMode::WinTab {
            self.desk_windows(self.desktops.shown)
        } else {
            &self.wins
        }
    }
    pub fn switch_icon<'a>(&'a self, w: &'a Win) -> &'a str {
        let key = self.owner.get(&w.hwnd).or_else(|| self.desktops.owner.get(&w.hwnd)).map(String::as_str).unwrap_or(if w.exe.is_empty() { &w.aumid } else { &w.exe });
        self.cfg.bar.icons.get(key).map_or(key, String::as_str)
    }
    pub fn next_hit(&self) -> Option<usize> {
        (0..self.desktops.list.len()).find(|&i| i != self.desktops.shown && self.desk_windows(i).iter().any(|w| fold::matches(self.draft(Field::Filter), &w.title)))
    }
}

impl App {
    pub fn refresh_desktops(&self) {
        if let Some(s) = self.screen(self.st.monitor) {
            let _ = self.to.desktops.send((s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
        }
    }

    pub fn receive_desktops(&mut self, data: Snapshot) {
        let owner = data.list.iter().flat_map(|d| self.st.owners(&d.windows)).collect();
        let d = &mut self.st.desktops;
        for (id, a, b) in data.fresh {
            d.images.insert(id, Art { sharp: Bitmap::new(a.w, a.h, a.bgra), soft: Bitmap::new(b.w, b.h, b.bgra) });
        }
        if d.pending.is_some() {
            return;
        }
        d.images.retain(|id, _| data.art.contains(id));
        if d.list == data.list && d.at == data.at && d.art == data.art {
            return;
        }
        let viewing = d.list.get(d.shown).filter(|_| self.st.switch_mode == SwitchMode::WinTab && !d.here()).map(|v| v.id);
        d.list = data.list;
        d.owner = owner;
        d.at = data.at;
        d.art = data.art;
        d.shown = d.list.iter().position(|v| Some(v.id) == viewing).unwrap_or(d.at);
        d.hover = None;
        if self.st.switch_mode == SwitchMode::WinTab {
            let selected = self.st.switch.get(self.st.selected).copied();
            self.desk_list();
            if let Some(i) = self.st.switch.iter().position(|h| Some(*h) == selected) {
                self.st.selected = i;
            }
        } else {
            for screen in &mut self.screens {
                screen.prepare_fold(&self.st, self.motion);
            }
        }
    }

    fn desk_list(&mut self) {
        let st = &self.st;
        let mut all = if st.desktops.here() { self.recent.clone() } else { vec![] };
        all.extend(st.switch_windows().iter().map(|w| w.hwnd).filter(|h| !st.desktops.here() || !self.recent.contains(h)));
        self.switch_all = all;
        self.filter_switcher();
        if self.st.desktops.here() && self.st.draft(Field::Filter).is_empty() && self.st.switch.len() > 1 {
            self.st.selected = 1;
        }
    }

    pub fn browse(&mut self, i: usize) {
        let d = &self.st.desktops;
        if self.st.switch_mode != SwitchMode::WinTab || d.pending.is_some() || i >= d.list.len() || d.shown == i {
            return;
        }
        if !self.st.desk_windows(i).iter().any(|w| fold::matches(self.st.draft(Field::Filter), &w.title)) {
            self.st.drafts.remove(&Field::Filter);
        }
        self.st.desktops.shown = i;
        self.st.desktops.hover = None;
        self.switch_cursor = Some(self.last);
        self.desk_list();
    }

    pub fn go_desktop(&mut self, choice: Option<isize>, new: bool) {
        let d = &self.st.desktops;
        if d.pending.is_some() || self.st.switch_mode != SwitchMode::WinTab || self.run.hands_off {
            return;
        }
        if !new && d.here() {
            return self.close(true);
        }
        let target = if new { None } else { Some(d.list[d.shown].id) };
        let ticket = Arc::new(AtomicBool::new(false));
        self.st.desktops.pending = Some(ticket.clone());
        if let Some(h) = choice {
            wins::activate(h);
        }
        let link = self.link.clone();
        util::thread("desktop handoff", move || {
            let ok = desktops::arrive(target, choice.is_some(), || ticket.load(Relaxed));
            let landing = if new { Landing::New } else { choice.map_or(Landing::Shown, Landing::Window) };
            link.send(Msg::Arrived(ticket, ok.then_some(landing)));
        });
    }

    pub fn desktop_arrived(&mut self, ticket: Arc<AtomicBool>, landing: Option<Landing>) {
        if !self.st.desktops.pending.as_ref().is_some_and(|p| Arc::ptr_eq(p, &ticket)) {
            return;
        }
        self.st.desktops.pending = None;
        if landing.is_some() {
            if let Some(s) = self.screens.iter_mut().find(|s| s.m.id == self.st.monitor) {
                s.landing = landing;
            }
            self.close(false);
        } else {
            // A refused shortcut must leave a working chooser, never a stuck cover.
            self.dirty |= topic::VIEW;
            if let Some(s) = self.screen(self.st.monitor) {
                crate::win::focus(s.input);
            }
        }
        self.refresh_desktops();
    }
}
