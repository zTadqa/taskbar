//! The shell measures the effect itself. Only the eight-bit selection reaches the task.
use crate::app::{App, Tick};
use crate::jobs::Msg;
use crate::overlay::Side;
use crate::state::{MemoryAct, MemoryPanel, What};
use crate::views::topic;
use smooth_core::config::Island;
use smooth_core::i18n::tr;
use smooth_core::memory::percent;
use smooth_platform::{clean, clean_task, stats, util, wins};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{ERROR_CANCELLED, HANDLE};
use windows::Win32::UI::WindowsAndMessaging::{RemovePropW, SetPropW};

/// Every program fetches its memory back after a cleaning. On its own, one waits until nobody has touched anything for so long.
const PAUSE: Duration = Duration::from_secs(5);

pub struct Cleaning {
    pub since: Instant,
    last: Option<Instant>,
    pub session: u64,
    pub task_checked: bool,
}

impl Cleaning {
    pub fn new() -> Self {
        Self { since: Instant::now(), last: None, session: 0, task_checked: false }
    }
}

enum Work {
    Setup(u8),
    Remove,
    /// Only this program, or all but these.
    Light(Option<String>, Vec<String>),
    Deep(u8),
}

pub struct Outcome {
    session: u64,
    quiet: bool,
    installed: Option<bool>,
    toggle: Option<u8>,
    measured: Option<(u64, u64)>,
    notice: &'static str,
}

impl Outcome {
    /// The task and worker outlive the panel. Its measurements and prompts do not.
    fn finish(&self, panel: &mut MemoryPanel, session: Option<u64>) {
        panel.busy = false;
        panel.prompting = false;
        if let Some(ready) = self.installed {
            panel.installed = ready;
        }
        if !self.quiet && session == Some(self.session) {
            panel.notice = self.notice;
            panel.before = self.measured.map(|v| v.0);
            panel.freed = self.measured.map(|v| v.1);
        }
    }

    fn perform(mut self, work: Work, prompt: bool) -> Self {
        if self.quiet && wins::engrossed() {
            return self;
        }
        if prompt {
            let setup = !matches!(work, Work::Remove);
            // An existing task stays usable across updates.
            if !setup || !clean_task::installed() {
                if let Err(e) = clean_task::request(setup) {
                    self.installed = Some(clean_task::installed());
                    self.notice = if e.code() == ERROR_CANCELLED.to_hresult() { tr("Permission declined") } else { tr("Could not change deep cleaning") };
                    return self;
                }
            }
            self.installed = Some(setup);
        }
        match work {
            Work::Remove => return self,
            Work::Setup(bit) => {
                self.toggle = Some(bit);
                return self;
            }
            _ => {}
        }
        let before = stats::memory();
        self.notice = match work {
            Work::Light(exe, spare) => {
                if clean::light(exe.as_deref(), &spare) {
                    ""
                } else {
                    tr("Could not clean every app")
                }
            }
            Work::Deep(mask) => match clean_task::run(mask) {
                Ok(0) => "",
                Ok(_) => tr("Some parts failed"),
                Err(_) => {
                    self.installed = Some(clean_task::installed());
                    tr("Deep clean failed")
                }
            },
            _ => return self,
        };
        if !self.notice.is_empty() {
            return self;
        }
        self.measured = change(before, stats::memory());
        if self.measured.is_none() {
            self.notice = tr("Could not measure memory");
        }
        self
    }
}

fn change(before: Option<(u64, u64)>, after: Option<(u64, u64)>) -> Option<(u64, u64)> {
    let ((old, total), (new, same)) = (before?, after?);
    (total != 0 && total == same).then_some((old, old.saturating_sub(new)))
}

impl App {
    pub fn begin_memory(&mut self) {
        self.cleaning.session += 1;
        let m = &mut self.st.memory;
        m.before = None;
        m.freed = None;
        m.open = false;
        m.notice = "";
        m.front = clean::front().unwrap_or_default();
    }

    // The panel owns the keyboard. Both the worker and the helper need its previous owner.
    pub fn protect_front(&self, input: isize, previous: isize) {
        let name = w!("SmoothMemoryFront");
        unsafe {
            let _ = RemovePropW(util::hwnd(input), name);
            if previous != 0 {
                // A missing property makes the worker skip working sets entirely.
                let _ = SetPropW(util::hwnd(input), name, Some(HANDLE(previous as _)));
            }
        }
    }

    pub fn memory_demand(&mut self, bar: bool, stats: bool) {
        let cfg = &self.st.cfg;
        if bar && !stats && (cfg.bar.memory || cfg.memory.above) {
            if !self.waiting(Tick::Ram) {
                self.after(Tick::Ram, 0);
            }
        } else {
            self.cancel(Tick::Ram);
        }
        if bar && self.st.cfg.memory.every && !self.st.memory.busy {
            // Long due when the bar comes back. Not at once, or it would stutter on its way in.
            self.at(Tick::AutoClean, (self.cleaning.since + self.st.cfg.memory.interval()).max(Instant::now() + PAUSE));
        } else {
            self.cancel(Tick::AutoClean);
        }
    }

    pub fn read_memory(&mut self) {
        if !self.visible || self.game || !self.screens.iter().any(|s| s.side == Side::Here) {
            return;
        }
        self.after(Tick::Ram, 5000);
        if let Some((used, total)) = stats::memory() {
            let s = &mut self.st.stats;
            let load = percent(used, total);
            if self.st.cfg.bar.memory && load != percent(s.mem_used, s.mem_total) {
                self.dirty |= topic::RAM;
            }
            (s.mem_used, s.mem_total) = (used, total);
            self.auto_clean(load);
        }
    }

    pub fn auto_clean(&mut self, load: Option<u8>) {
        let now = Instant::now();
        if self.visible && !self.game && !self.st.memory.busy && self.screens.iter().any(|s| s.side == Side::Here) && self.st.cfg.memory.due(now, self.cleaning.last, self.cleaning.since, load) {
            if (util::idle_seconds() as u64) < PAUSE.as_secs() {
                return self.at(Tick::AutoClean, now + PAUSE);
            }
            self.cleaning.last = Some(now);
            self.cleaning.since = now;
            self.cancel(Tick::AutoClean);
            self.clean_memory(true, None, false);
            if self.st.cfg.memory.every {
                self.at(Tick::AutoClean, now + self.st.cfg.memory.interval());
            }
        }
    }

    pub fn memory_action(&mut self, a: MemoryAct) {
        use MemoryAct::*;
        match a {
            Fold => {
                self.st.memory.open ^= true;
                self.st.memory.notice = "";
                self.dirty |= topic::VIEW;
            }
            Clean => self.clean_memory(false, None, self.st.memory.open),
            App(path) => self.clean_memory(false, Some(path), false),
            Part(_) | Remove if self.st.memory.busy => {}
            Part(bit) if !self.st.memory.installed => self.start_clean(Work::Setup(bit), true, false),
            Part(bit) => self.set(|c| c.memory.parts ^= bit),
            Remove => self.start_clean(Work::Remove, true, false),
            Above => self.set(|c| c.memory.above ^= true),
            Every => self.set(|c| c.memory.every ^= true),
            Percent => self.set(|c| c.memory.step_percent()),
            Minutes => self.set(|c| c.memory.step_minutes()),
            Shortcut => self.set(|c| c.memory.shortcut ^= true),
        }
    }

    pub fn clean_memory(&mut self, automatic: bool, exe: Option<String>, allow_setup: bool) {
        if self.st.memory.busy || !self.visible || self.game {
            return;
        }
        let installed = self.st.memory.installed;
        if exe.is_none() && (installed || allow_setup) {
            let mask = self.st.cfg.memory.mask(automatic);
            if mask != 0 {
                self.start_clean(Work::Deep(mask), !installed, automatic);
            } else if !automatic {
                self.st.memory.notice = tr("Choose a part to clean");
                self.dirty |= topic::VIEW;
            }
        } else {
            // The user turns to what has a window next, and should not have to wait for it.
            let spare = if automatic { self.st.wins.iter().map(|w| w.exe.to_lowercase()).collect() } else { vec![] };
            self.start_clean(Work::Light(exe, spare), false, automatic);
        }
    }

    fn start_clean(&mut self, work: Work, prompt: bool, quiet: bool) {
        let m = &mut self.st.memory;
        m.busy = true;
        m.prompting = prompt;
        if !quiet {
            m.notice = "";
            m.before = None;
            m.freed = None;
        }
        let link = self.link.clone();
        let outcome = Outcome { session: self.cleaning.session, quiet, installed: None, toggle: None, measured: None, notice: "" };
        let worker = std::thread::Builder::new().name("memory".into()).spawn(move || {
            util::stand_back();
            link.send(Msg::Cleaned(outcome.perform(work, prompt)))
        });
        if worker.is_err() {
            m.busy = false;
            m.prompting = false;
            if !quiet {
                m.notice = tr("Could not start cleaning");
            }
        }
        if !quiet || self.panel() == Some(&What::Widget(Island::Memory)) {
            self.dirty |= topic::VIEW;
        }
    }

    pub fn cleaned(&mut self, outcome: Outcome) {
        let here = self.panel() == Some(&What::Widget(Island::Memory));
        let settings = matches!(self.panel(), Some(What::Settings(_)));
        outcome.finish(&mut self.st.memory, (here || settings).then_some(self.cleaning.session));
        self.cleaning.task_checked |= outcome.installed.is_some();
        if !outcome.quiet && outcome.measured.is_some() {
            let now = Instant::now();
            self.cleaning.last = Some(now);
            self.cleaning.since = now;
            self.cancel(Tick::AutoClean);
        }
        if let Some(bit) = outcome.toggle {
            self.set(|c| c.memory.parts ^= bit);
        }
        if here {
            self.later(Tick::Stats, 0);
        }
        if here || settings || self.st.cfg.memory.every {
            self.dirty |= topic::VIEW;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finishing_after_close_or_reopen_only_updates_worker_and_task() {
        let done = Outcome { session: 1, quiet: false, installed: Some(true), toggle: None, measured: Some((80, 20)), notice: "" };
        for session in [None, Some(2)] {
            let mut panel = MemoryPanel { busy: true, prompting: true, notice: "new", ..Default::default() };
            done.finish(&mut panel, session);
            assert!(panel.installed && !panel.busy && !panel.prompting);
            assert_eq!((panel.notice, panel.before, panel.freed), ("new", None, None));
        }
    }

    #[test]
    fn refusal_clears_old_results_and_quiet_work_keeps_the_notice() {
        let mut panel = MemoryPanel { busy: true, prompting: true, before: Some(80), freed: Some(20), ..Default::default() };
        let refused = Outcome { session: 1, quiet: false, installed: Some(false), toggle: None, measured: None, notice: "declined" };
        refused.finish(&mut panel, Some(1));
        assert!(!panel.installed && !panel.busy && !panel.prompting);
        assert_eq!((panel.notice, panel.before, panel.freed), ("declined", None, None));
        Outcome { quiet: true, notice: "", measured: Some((90, 30)), ..refused }.finish(&mut panel, Some(1));
        assert_eq!((panel.notice, panel.freed), ("declined", None));
    }

    #[test]
    fn only_compare_valid_samples_of_the_same_memory() {
        let before = Some((80, 100));
        assert_eq!(change(before, Some((60, 100))), Some((80, 20)));
        assert_eq!(change(before, Some((90, 100))), Some((80, 0)));
        assert_eq!(change(before, Some((60, 99))), None);
        assert_eq!(change(before, None), None);
        assert_eq!(change(None, before), None);
        assert_eq!(change(Some((0, 0)), Some((0, 0))), None);
    }
}
