//! Desktop snapshots never enter the task list. At rest the reader sleeps on its channel.
use crate::{
    app::App,
    helper::{self, Answer, Art, Job},
    input::Grab,
    jobs::{Link, Msg},
    overlay::Over,
    state::*,
    views::{self, topic},
};
use smooth_core::{edit::TextBox, fold, i18n::tr};
use smooth_platform::{
    desktops::{self, Desktop},
    util,
    wallpaper::Picture,
    wins::{self, Lister, Win},
};
use std::{
    cell::OnceCell,
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    os::windows::fs::MetadataExt,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{channel, Sender},
        Arc,
    },
    time::Duration,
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
    art: Vec<u64>,
    /// A file with pictures was missing until now.
    made: bool,
}

/// A point of the main screen, and whether another picture may be there now.
pub fn worker(link: &Link) -> Sender<(i32, i32, bool)> {
    let link = link.clone();
    let (tx, rx) = channel();
    util::thread("virtual desktops", move || {
        let lister = Lister::default();
        let mut common = None;
        while let Ok(point) = rx.recv() {
            let (x, y, changed) = rx.try_iter().fold(point, |a: (i32, i32, bool), b| (b.0, b.1, a.2 || b.2));
            let (list, at) = desktops::list(&lister);
            common = common.filter(|c: &((i32, i32), Picture)| !changed && c.0 == (x, y)).or_else(|| match helper::get(Job::Current(x, y))? {
                Answer::Current(p) => Some(((x, y), p)),
                _ => None,
            });
            let written = |path: &str| std::fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| m.last_write_time());
            let mut made = false;
            let art = list
                .iter()
                .map(|d| {
                    let picture = match &common {
                        Some((_, p)) if written(&d.wallpaper).is_none() => p.clone(),
                        _ => Picture::File(d.wallpaper.clone()),
                    };
                    let mut id = DefaultHasher::new();
                    b"SMA2".hash(&mut id); // version the on-disk desktop cache
                    picture.hash(&mut id);
                    if let Picture::File(path) = &picture {
                        written(path).hash(&mut id);
                    }
                    let id = id.finish();
                    if !helper::art_file(id).exists() {
                        made |= matches!(helper::get(Job::Desktop(picture, id)), Some(Answer::Desktop(true)));
                    }
                    id
                })
                .collect::<Vec<_>>();
            helper::tidy(&art);
            link.send(Msg::Desktops(Snapshot { list, at, art, made }));
        }
    });
    tx
}

#[derive(Default)]
pub struct Desktops {
    pub list: Vec<Desktop>,
    pub at: usize,
    pub shown: usize,
    pub hover: Option<usize>,
    pub art: Vec<u64>,
    /// Opened when something is painted with them, and only while Win+Tab is in use.
    pub images: HashMap<u64, OnceCell<Option<Art>>>,
    /// The apps of the windows on the other desktops.
    pub owner: HashMap<isize, String>,
    pub pending: Option<Arc<AtomicBool>>,
    /// The desktop whose name is being typed.
    pub renaming: Option<u128>,
}

impl Desktops {
    pub fn here(&self) -> bool {
        self.at == self.shown
    }
    pub fn name(&self, i: usize) -> String {
        self.list.get(i).map(|d| d.name.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| format!("{} {}", tr("Desktop"), i + 1))
    }
    // Each face owns the pixels copied by image_part. Share a mapped file
    // across the whole paint, then release it before the next interaction.
    // Keep failed lookups cached until the desktop reader has new artwork.
    pub fn release_painted_images(&mut self) {
        for slot in self.images.values_mut() {
            if matches!(slot.get(), Some(Some(_))) {
                slot.take();
            }
        }
    }

    pub fn paint_image(&self, i: usize, sharp: bool, draw: impl FnOnce(&Art)) -> Option<()> {
        let id = self.art.get(i)?;
        let slot = self.images.get(id)?;
        // A unique folded wallpaper is sampled once into its own surface. Avoid
        // holding a whole mapped image for every narrow leaf until the idle trim.
        if sharp && slot.get().is_none() && self.art.iter().filter(|x| *x == id).count() == 1 {
            if let Some(art) = Art::open(*id) {
                draw(&art);
                return Some(());
            }
            let _ = slot.set(None);
            return None;
        }
        slot.get_or_init(|| Art::open(*id)).as_ref().map(draw)
    }
}

#[test]
fn shared_wallpaper_lives_for_one_paint_and_failed_reads_stay_cached() {
    let mut desks = Desktops::default();
    desks.art.extend([1, 1, 2, 3]);
    let pixel = [1u32.to_le_bytes(), 1u32.to_le_bytes(), [0, 0, 0, 255]].concat();
    let art = Art::new(Box::new(pixel.repeat(3))).unwrap();
    desks.images.insert(1, Some(art).into());
    desks.images.insert(2, None.into());
    desks.images.entry(3).or_default();
    for i in 0..2 {
        desks.paint_image(i, true, |a| assert_eq!(a.crop(helper::Look::Sharp, [0, 0, 1, 1]).unwrap().1.as_ref(), &pixel[8..])).unwrap();
    }
    desks.release_painted_images();
    assert!(desks.images[&1].get().is_none());
    assert!(matches!(desks.images[&2].get(), Some(None)));
    assert!(desks.images[&3].get().is_none());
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
    /// Win is down but Tab may never follow. Use the last snapshot without
    /// changing focus, refreshing windows, or registering any DWM thumbnails.
    pub fn with_fold_preview(&mut self, recent: &[isize], draw: impl FnOnce(&State)) {
        let saved = (self.switch_mode, self.selected, self.field, self.desktops.shown, self.desktops.hover);
        let old = std::mem::take(&mut self.switch);
        self.switch_mode = SwitchMode::WinTab;
        self.desktops.shown = self.desktops.at;
        self.desktops.hover = None;
        self.switch.extend_from_slice(recent);
        self.switch.extend(self.wins.iter().map(|w| w.hwnd).filter(|h| !recent.contains(h)));
        self.selected = usize::from(self.switch.len() > 1);
        self.field = Some(Field::Filter);
        draw(self);
        self.switch = old;
        (self.switch_mode, self.selected, self.field, self.desktops.shown, self.desktops.hover) = saved;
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
            let _ = self.to.desktops.send((s.m.x + s.m.w / 2, s.m.y + s.m.h / 2, false));
        }
    }

    pub fn receive_desktops(&mut self, data: Snapshot) {
        let owner = data.list.iter().flat_map(|d| self.st.owners(&d.windows)).collect();
        let d = &mut self.st.desktops;
        if d.pending.is_some() {
            return;
        }
        d.images.retain(|id, _| data.art.contains(id) && !data.made);
        for id in &data.art {
            d.images.entry(*id).or_default();
        }
        if data.made && self.st.switch_mode == SwitchMode::WinTab {
            // It was painted without them.
            self.dirty = topic::ALL;
        }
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
            self.relist();
        }
        self.screens.iter_mut().for_each(|s| s.ready = None);
    }

    /// The windows of the open desktop have changed; the choice stays on the same one.
    fn relist(&mut self) {
        let selected = self.st.switch.get(self.st.selected).copied();
        self.desk_list();
        if let Some(i) = self.st.switch.iter().position(|h| Some(*h) == selected) {
            self.st.selected = i;
        }
    }

    /// The card follows the pointer, and the desktop it would go to opens a little.
    pub fn drag_tab(&mut self, n: usize, x: f32, y: f32) {
        let Grab::Tab(_, from, _) = self.grab else { return };
        let ctx = self.screens[n].ctx;
        let bin = views::fold::bin(&self.st, ctx).contains(x, y);
        let to = views::fold::desktop_at(&self.st, ctx, x, y).map(|t| t.0).filter(|i| *i != from && !bin);
        let over = if bin {
            Over::Bin
        } else if to.is_some() {
            Over::Desktop
        } else {
            Over::Nothing
        };
        let _ = self.screens[n].carry_tab(&self.st, self.motion, x, y, over);
        let hover = to.filter(|i| *i != self.st.desktops.shown);
        if self.st.desktops.hover != hover {
            self.st.desktops.hover = hover;
            self.dirty |= topic::VIEW;
        }
    }

    /// Let go at a point, or nowhere: then it goes back.
    pub fn drop_tab(&mut self, n: usize, win: isize, from: usize, at: Option<(f32, f32)>) {
        let bin = views::fold::bin(&self.st, self.screens[n].ctx);
        if at.is_some_and(|(x, y)| bin.contains(x, y)) {
            let _ = self.screens[n].land_tab(self.motion, Some(bin.center_point()));
            self.st.desktops.hover = None;
            return self.close_tab(win, from);
        }
        let to = at.and_then(|(x, y)| views::fold::desktop_at(&self.st, self.screens[n].ctx, x, y)).filter(|t| t.0 != from);
        let _ = self.screens[n].land_tab(self.motion, to.map(|t| t.1));
        self.st.desktops.hover = None;
        self.dirty |= topic::VIEW;
        if let Some((to, _)) = to {
            self.send_tab(win, from, to);
        }
    }

    fn close_tab(&mut self, win: isize, from: usize) {
        let d = &mut self.st.desktops;
        if from == d.shown {
            return self.close_switch_window(win);
        }
        wins::close(win);
        if from != d.at {
            d.list[from].windows.retain(|w| w.hwnd != win);
        }
        self.dirty |= topic::APPS | topic::VIEW;
    }

    /// Shown at its new place at once. If Windows refuses, the next look at the desktops puts it back.
    fn send_tab(&mut self, win: isize, from: usize, to: usize) {
        let at = self.st.desktops.at;
        let Some(id) = self.st.desktops.list.get(to).map(|d| d.id) else { return };
        let State { desktops: d, wins, owner, .. } = &mut self.st;
        let source = if from == at { &mut *wins } else { &mut d.list[from].windows };
        let Some(w) = source.iter().position(|w| w.hwnd == win).map(|i| source.remove(i)) else { return };
        if from == at {
            if let Some(app) = owner.get(&win) {
                d.owner.insert(win, app.clone());
            }
        }
        if to == at { wins } else { &mut d.list[to].windows }.push(w);
        if from == at {
            self.recent.retain(|h| *h != win);
            // To give it the keyboard back later would take everybody to that desktop.
            if [self.before, self.last_front].contains(&win) {
                let next = self.recent.iter().copied().find(|h| self.st.wins.iter().any(|w| w.hwnd == *h && !w.minimized));
                (self.before, self.last_front) = (next.unwrap_or_else(wins::desktop), 0);
            }
        }
        self.relist();
        self.dirty |= topic::APPS | topic::VIEW;
        if self.run.hands_off {
            return;
        }
        let link = self.link.clone();
        util::thread("tab to another desktop", move || {
            let ok = desktops::send(win, id).is_ok();
            // It is hidden or shown a moment after the answer.
            std::thread::sleep(Duration::from_millis(80));
            link.send(Msg::Sent(ok));
        });
    }

    pub fn tab_sent(&mut self, ok: bool) {
        self.windows();
        if self.st.switch_mode == SwitchMode::WinTab {
            self.relist();
        }
        self.refresh_desktops();
        if !ok {
            self.say(tr("This window stays where it is"), tr("Windows does not let it go to another desktop."));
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

    pub fn rename_desktop(&mut self) {
        let d = &self.st.desktops;
        let Some(id) = d.list.get(d.shown).map(|v| v.id).filter(|_| d.pending.is_none()) else { return };
        let mut t = TextBox::new(&d.name(d.shown));
        t.select_all();
        self.st.desktops.renaming = Some(id);
        self.st.drafts.insert(Field::DeskName, t);
        self.set_field(Some(Field::DeskName));
        self.dirty |= topic::VIEW;
    }

    /// The name field was left. An empty name, or the usual one, gives the number back.
    pub fn renamed(&mut self) {
        let Some(id) = self.st.desktops.renaming.take() else { return };
        let Some(i) = self.st.desktops.list.iter().position(|v| v.id == id) else { return };
        let mut name = self.st.draft(Field::DeskName).trim().to_string();
        if name == format!("{} {}", tr("Desktop"), i + 1) {
            name.clear();
        }
        if name != self.st.desktops.list[i].name && !self.run.hands_off {
            desktops::rename(id, &name);
        }
        self.st.desktops.list[i].name = name;
        self.dirty |= topic::VIEW;
    }

    pub fn browse(&mut self, i: usize) {
        let d = &self.st.desktops;
        if self.st.switch_mode != SwitchMode::WinTab || d.pending.is_some() || i >= d.list.len() || d.shown == i {
            return;
        }
        if self.st.field == Some(Field::DeskName) {
            self.set_field(Some(Field::Filter));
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
            if let Some(s) = self.screens.iter_mut().find(|s| s.m.id == self.st.monitor) {
                s.return_here(d.at);
            }
            return self.close(true);
        }
        // Windows goes along with a window that comes forward. Left to itself it likes to give the keyboard to a hidden
        // one of the Explorer, and nobody gets it back from there without a click.
        let choice = choice.or_else(|| self.st.switch_windows().iter().find(|w| !new && !w.minimized).map(|w| w.hwnd));
        let target = if new { None } else { Some(d.list[d.shown].id) };
        let ticket = Arc::new(AtomicBool::new(false));
        self.st.desktops.pending = Some(ticket.clone());
        if !new {
            if let Some(s) = self.screens.iter_mut().find(|s| s.m.id == self.st.monitor) {
                s.begin_open();
            }
        }
        if let Some(h) = choice {
            wins::activate(h);
        }
        // While Windows makes a desktop it covers everything for a moment. Be gone before, or the chooser flickers.
        let ahead = if new { Duration::from_millis(if self.motion.reduced { 0 } else { 90 }) } else { Duration::ZERO };
        if let Some(s) = self.screens.iter_mut().find(|s| new && s.m.id == self.st.monitor) {
            s.step_back(ahead);
        }
        let link = self.link.clone();
        util::thread("desktop handoff", move || {
            std::thread::sleep(ahead);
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
            if !matches!(landing, Some(Landing::Window(_))) {
                // Nothing to be seen there: without this ours would keep the keyboard.
                wins::front(wins::desktop());
            }
        } else if self.screen(self.st.monitor).is_some_and(|s| s.stepped_back()) {
            self.close(true);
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
