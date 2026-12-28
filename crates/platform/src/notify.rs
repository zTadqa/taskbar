//! Notifications that other apps show.
use crate::sqlite::Db;
use crate::Post;
use smooth_core::toast::{face, lines, link, Face};
use std::collections::HashSet;
use std::ffi::CStr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};
use windows::core::*;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
    pub face: Option<Face>,
    /// Where a click leads, when the notification says so itself.
    pub link: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Windows does not let us read them.
    Denied,
    /// Everything there is, and which of it is new.
    All(Vec<Note>, Vec<u32>),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    Look,
    Remove(u32),
    Clear,
}
/// What Windows says when it is asked.
#[derive(Debug, PartialEq)]
pub struct Listed {
    /// Whether it lets us read them.
    pub allowed: bool,
    pub ids: Vec<u32>,
    /// `None` when the words cannot be read.
    pub notes: Option<Vec<Note>>,
    /// When the next one expires, or 0.
    pub until: i64,
}

fn store() -> Option<PathBuf> {
    Some(Path::new(&std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))
}
/// Changes whenever Windows writes to that list. `None` when it cannot be told.
fn stamp(db: &Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(db.with_extension("db-wal")).ok()?;
    Some((m.modified().ok()?, m.len()))
}
/// When to ask Windows for its list. Each time takes it some 20 ms, more with every notification, and 100 ms the first
/// time, so only after something was written, twice as the list may follow a moment later, and now and then to be sure.
struct Due {
    stamp: Option<(SystemTime, u64)>,
    more: bool,
    at: Instant,
}
impl Due {
    const SURE: Duration = Duration::from_secs(600);
    fn now(&mut self, stamp: Option<(SystemTime, u64)>, now: Instant) -> bool {
        let changed = stamp.is_none() || stamp != self.stamp;
        let due = changed || self.more || now >= self.at;
        self.stamp = stamp;
        self.more = changed;
        due
    }
}

/// Read them from the list that Windows itself keeps. The official way to the words of a notification brings
/// some builds of Windows 11 down, along with whoever asked, as soon as there are three of them. It also leaves
/// out the pictures. `None` when the list cannot be read or looks different than expected. With it comes when the
/// first of them expires.
fn read(ids: &[u32]) -> Option<(Vec<Note>, i64)> {
    const ONE: &CStr =
        c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime, n.ExpiryTime FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
    let time = |t: String| t.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600;
    let (mut out, mut until) = (Vec::<Note>::new(), 0);
    if ids.is_empty() {
        return Some((out, until));
    }
    let db = Db::open(&store()?)?;
    for id in ids {
        let Some([xml, sender, at, end]) = db.rows(ONE, *id as i64)?.pop().and_then(|r| <[String; 4]>::try_from(r).ok()) else { continue };
        let end = time(end);
        if end > crate::util::now() && (until == 0 || end < until) {
            until = end;
        }
        let mut lines = lines(&xml);
        let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
        out.push(Note {
            id: *id,
            app: out.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_name(&sender), |n| n.app.clone()),
            aumid: sender,
            title,
            body: lines.join("\n"),
            at: time(at),
            face: face(&xml),
            link: link(&xml),
        });
    }
    Some((out, until))
}
/// The official way, in case the other one stops working.
fn ask(n: &UserNotification) -> Result<Note> {
    // Windows does not say who sent it when the program was not installed as a package.
    let info = n.AppInfo().ok();
    let mut lines = vec![];
    for b in n.Notification()?.Visual()?.Bindings()? {
        for t in b.GetTextElements()? {
            let t = t.Text()?.to_string();
            if !t.trim().is_empty() {
                lines.push(t.trim().to_string());
            }
        }
    }
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    Ok(Note {
        id: n.Id()?,
        app: info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default(),
        aumid: info.and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default(),
        title,
        body: lines.join("\n"),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
        face: None,
        link: None,
    })
}

/// Do what `cmd` says, then ask Windows for its list. `None` when it does not answer. What it brings along for that takes
/// 2 MB and never goes again: nothing for a program that stays. `every_way`: also the one that may bring us down.
pub fn look(cmd: Cmd, every_way: bool) -> Option<Listed> {
    let no = Listed { allowed: false, ids: vec![], notes: None, until: 0 };
    let Ok(l) = UserNotificationListener::Current() else { return Some(no) };
    let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
    if !allowed(l.GetAccessStatus()) && !allowed(l.RequestAccessAsync().and_then(|a| a.join())) {
        return Some(no);
    }
    match cmd {
        Cmd::Look => {}
        Cmd::Remove(id) => drop(l.RemoveNotification(id)),
        Cmd::Clear => drop(l.ClearNotifications()),
    }
    let list = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()).ok()?;
    let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
    let (mut notes, until) = read(&ids).map_or((None, 0), |(n, u)| (Some(n), u));
    // Avoid the three-notification WinRT crash described above.
    if every_way && ids.len() < 3 {
        let notes = notes.get_or_insert_default();
        for n in &list {
            if n.Id().is_ok_and(|id| !notes.iter().any(|v| v.id == id)) {
                notes.extend(ask(&n));
            }
        }
    }
    Some(Listed { allowed: true, ids, notes, until })
}

/// `far` does what `look` does, somewhere else.
pub fn start(post: Post<Event>, far: impl Fn(Cmd, bool) -> Option<Listed> + Send + 'static) -> Sender<Cmd> {
    let (tx, rx) = channel();
    // Establish the startup baseline before the first polling interval.
    let _ = tx.send(Cmd::Look);
    crate::util::thread("notifications", move || {
        let mut last: Vec<Note> = vec![];
        // What there was at the last look, words or not.
        let (mut looked, mut late): (Vec<u32>, u32) = (vec![], 0);
        let mut seen: Option<HashSet<u32>> = None;
        let mut reconcile = true;
        let store = store();
        let mut due = Due { stamp: None, more: false, at: Instant::now() };
        loop {
            // The change event only works for packaged apps, so look every now and then.
            let cmd = match rx.recv_timeout(Duration::from_millis(1200)) {
                Ok(cmd) => cmd,
                Err(RecvTimeoutError::Timeout) => Cmd::Look,
                Err(_) => break,
            };
            if cmd != Cmd::Look {
                reconcile = true;
                due.at = Instant::now();
            }
            let stamp = store.as_deref().and_then(stamp);
            if !due.now(stamp, Instant::now()) {
                continue;
            }
            // Asked without end, where nothing tells of a change, Windows is better asked right here.
            let answer = if stamp.is_some() { far(cmd, late >= 5) } else { look(cmd, late >= 5) };
            let Some(l) = answer else {
                due.at = Instant::now() + Duration::from_secs(30);
                continue;
            };
            due.at = Instant::now() + Due::SURE;
            if !l.allowed {
                post(Event::Denied);
                continue;
            }
            if l.until > 0 {
                let left = Duration::from_secs((l.until - crate::util::now()).max(0) as u64 + 1);
                due.at = due.at.min(Instant::now() + left);
            }
            let ids = l.ids;
            let seen = seen.get_or_insert_with(|| ids.iter().copied().collect());
            let mut now = match l.notes {
                Some(v) => v,
                None if late < 5 => {
                    late += 1;
                    due.at = Instant::now();
                    continue;
                }
                None => vec![],
            };
            // A partial database read must not drop an existing message and then announce it again.
            for old in &last {
                if ids.contains(&old.id) && !now.iter().any(|n| n.id == old.id) {
                    now.push(old.clone());
                }
            }
            // The words may follow a moment later. If they never do, back off without forgetting the missing IDs.
            late = if now.len() < ids.len() && late < 5 && (late > 0 || ids != looked) { late + 1 } else { 0 };
            if late > 0 {
                due.at = Instant::now();
            }
            looked = ids;
            now.retain(|n| !n.title.is_empty() || !n.body.is_empty());
            now.sort_by_key(|n| std::cmp::Reverse(n.at));
            let new = arrivals(seen, &looked, now.iter().map(|n| n.id));
            // The shell clears optimistically. Restore the actual list even if Windows refused.
            if reconcile || now != last {
                reconcile = false;
                last = now.clone();
                post(Event::All(now, new));
            }
        }
    });
    tx
}

fn arrivals(seen: &mut HashSet<u32>, listed: &[u32], readable: impl Iterator<Item = u32>) -> Vec<u32> {
    seen.retain(|id| listed.contains(id));
    readable.filter(|id| seen.insert(*id)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_is_asked_only_after_a_change() {
        let (t, s) = (Instant::now(), |n| Some((SystemTime::UNIX_EPOCH, n)));
        let at = |n| t + Duration::from_secs(n);
        let mut d = Due { stamp: None, more: false, at: at(0) };
        assert!(d.now(s(1), at(0)));
        d.at = at(600);
        assert!(d.now(s(1), at(1)), "the list may come after the file");
        assert!(!d.now(s(1), at(2)));
        d.at = at(3);
        assert!(d.now(s(1), at(3)));
        d.at = at(603);
        assert!(!d.now(s(1), at(4)));
        assert!(d.now(s(2), at(5)) && d.now(s(2), at(6)) && !d.now(s(2), at(7)));
        assert!(!d.now(s(2), at(602)) && d.now(s(2), at(603)));
        // A file that cannot be seen: ask every time, as before.
        assert!(d.now(None, at(604)) && d.now(None, at(605)) && d.now(None, at(606)));
    }

    #[test]
    fn delayed_text_is_announced_once_and_old_messages_stay_old() {
        let mut seen = HashSet::from([1, 2]);
        assert!(arrivals(&mut seen, &[1, 2, 3], [1].into_iter()).is_empty());
        assert_eq!(arrivals(&mut seen, &[1, 2, 3], [2, 3].into_iter()), [3]);
        assert!(arrivals(&mut seen, &[1, 2, 3], [1, 2, 3].into_iter()).is_empty());
        assert!(arrivals(&mut seen, &[], std::iter::empty()).is_empty());
        assert_eq!(arrivals(&mut seen, &[3], [3].into_iter()), [3]);
    }
}
