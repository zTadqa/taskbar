//! Cleaning policy shared by the taskbar, panel and the restricted helper.
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

pub const APPS: u8 = 1;
pub const FILE_CACHE: u8 = 2;
pub const WRITES: u8 = 4;
pub const MODIFIED: u8 = 8;
pub const STANDBY: u8 = 16;
pub const LOW: u8 = 32;
pub const REGISTRY: u8 = 64;
pub const COMBINE: u8 = 128;
const QUIET: u8 = !(MODIFIED | STANDBY);
const LEVELS: [u8; 5] = [70, 80, 85, 90, 95];
const INTERVALS: [u8; 5] = [10, 15, 30, 60, 120];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    pub parts: u8,
    pub above: bool,
    pub percent: u8,
    pub every: bool,
    pub minutes: u8,
    pub shortcut: bool,
}

impl Default for Memory {
    fn default() -> Self {
        Self { parts: QUIET, above: false, percent: 90, every: false, minutes: 30, shortcut: false }
    }
}

impl Memory {
    pub fn repair(&mut self) {
        if !LEVELS.contains(&self.percent) {
            self.percent = Self::default().percent;
        }
        if !INTERVALS.contains(&self.minutes) {
            self.minutes = Self::default().minutes;
        }
    }
    pub fn step_percent(&mut self) {
        self.percent = next(self.percent, LEVELS);
    }
    pub fn step_minutes(&mut self) {
        self.minutes = next(self.minutes, INTERVALS);
    }
    pub fn mask(self, automatic: bool) -> u8 {
        if automatic {
            self.parts & QUIET
        } else {
            self.parts
        }
    }
    pub fn interval(self) -> Duration {
        Duration::from_secs(u64::from(self.minutes) * 60)
    }
    pub fn due(self, now: Instant, last: Option<Instant>, since: Instant, load: Option<u8>) -> bool {
        self.every && now.duration_since(since) >= self.interval() || self.above && load.is_some_and(|p| p > self.percent) && last.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(300))
    }
}

fn next(value: u8, choices: [u8; 5]) -> u8 {
    choices.into_iter().find(|&x| x > value).unwrap_or(choices[0])
}

pub fn percent(used: u64, total: u64) -> Option<u8> {
    (total != 0).then(|| ((used.min(total) as f64 / total as f64) * 100.0).round() as u8)
}

/// Cap each slice at what remains. Process counters and physical totals are not an atomic snapshot.
pub fn shares(total: u64, used: u64, apps: impl Iterator<Item = u64>) -> [f32; 6] {
    let mut left = used.min(total);
    let mut out = [0.0; 6];
    let fraction = |v: u64| v as f32 / total.max(1) as f32;
    for (slot, amount) in out[..5].iter_mut().zip(apps) {
        *slot = fraction(amount.min(left));
        left = left.saturating_sub(amount);
    }
    out[5] = fraction(left);
    out
}

#[derive(Debug, PartialEq)]
pub enum Command {
    Run(u8),
    Setup,
    Remove,
    Invalid,
}

pub fn command(args: &[String]) -> Option<Command> {
    use Command::*;
    Some(match args {
        [s] if s == "--clean-setup" => Setup,
        [s] if s == "--clean-remove" => Remove,
        [s, n] if s == "--clean" && n.bytes().all(|b| b.is_ascii_digit()) => n.parse().map_or(Invalid, Run),
        [s, ..] if s.starts_with("--clean") => Invalid,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn defaults_and_bad_values() {
        let old = Config::parse("[bar]\nmagnify = false");
        assert!(old.bar.memory);
        assert_eq!(old.memory, Memory::default());
        let m = Config::parse("[memory]\npercent = 60\nminutes = 0\nparts = 255\nshortcut = true").memory;
        assert_eq!((m.percent, m.minutes, m.shortcut), (90, 30, true));
        assert_eq!(m.mask(false), 255);
        assert_eq!(m.mask(true), APPS | FILE_CACHE | WRITES | LOW | REGISTRY | COMBINE);
        assert_eq!(old.memory.parts, m.mask(true));
        assert!(!old.memory.above && !old.memory.every && !old.memory.shortcut);
    }
    #[test]
    fn steps_wrap() {
        let mut m = Memory::default();
        for expected in [(95, 60), (70, 120), (80, 10), (85, 15), (90, 30)] {
            m.step_percent();
            m.step_minutes();
            assert_eq!((m.percent, m.minutes), expected);
        }
    }
    #[test]
    fn automatic_limits() {
        let t = Instant::now();
        let mut m = Memory { above: true, ..Default::default() };
        assert!(!m.due(t, None, t, Some(90)));
        assert!(m.due(t, None, t, Some(91)));
        assert!(!m.due(t + Duration::from_secs(299), Some(t), t, Some(99)));
        assert!(m.due(t + Duration::from_secs(300), Some(t), t, Some(99)));
        m.every = true;
        assert!(!m.due(t + Duration::from_secs(1799), None, t, None));
        assert!(m.due(t + Duration::from_secs(1800), None, t, None));
    }
    #[test]
    fn strip_leaves_free_space() {
        assert_eq!(shares(100, 60, [10, 20].into_iter()), [0.1, 0.2, 0., 0., 0., 0.3]);
        assert_eq!(shares(100, 50, [25, 60, 10].into_iter()), [0.25, 0.25, 0., 0., 0., 0.]);
        assert_eq!(shares(0, 10, [10].into_iter()), [0.; 6]);
        assert_eq!(percent(984, 1570), Some(63));
        assert_eq!(percent(0, 0), None);
    }
    #[test]
    fn only_one_decimal_byte() {
        let parse = |a: &[&str]| command(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        for s in ["", " 1", "+1", "-1", "0x1", "256", "1.0", "1 "] {
            assert_eq!(parse(&["--clean", s]), Some(Command::Invalid));
        }
        for a in [&["--clean"][..], &["--clean", "1", "2"], &["--clean-setup", "1"], &["--clean-remove", "1"]] {
            assert_eq!(parse(a), Some(Command::Invalid));
        }
        assert_eq!(parse(&["--clean", "255"]), Some(Command::Run(255)));
        assert_eq!(parse(&["--clean", "0"]), Some(Command::Run(0)));
        assert_eq!(parse(&["--render", "memory"]), None);
    }
}
