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
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Look,
    Remove(u32),
    Clear,
}

fn store() -> Option<PathBuf> {
    Some(Path::new(&std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))
}
/// Changes whenever Windows writes to that list. `None` when it cannot be told.
fn stamp(db: &Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(db.with_extension("db-wal")).ok()?;
    Some((m.modified().ok()?, m.len()))
}
/// When to ask Windows for its list. Each time takes it some 20 ms, more with every notification, so only
/// after something was written, twice as the list may follow a moment later, and now and then to be sure.
struct Due {
    stamp: Option<(SystemTime, u64)>,
    more: bool,
    asked: Option<Instant>,
}
impl Due {
    const SURE: Duration = Duration::from_secs(30);
    fn now(&mut self, stamp: Option<(SystemTime, u64)>, must: bool, now: Instant) -> bool {
        let changed = stamp.is_none() || stamp != self.stamp;
        let due = must || changed || self.more || self.asked.is_none_or(|t| now.duration_since(t) >= Self::SURE);
        self.stamp = stamp;
        self.more = changed;
        if due {
            self.asked = Some(now);
        }
        due
    }
}

/// Read them from the list that Windows itself keeps. The official way to the words of a notification brings
/// some builds of Windows 11 down, along with whoever asked, as soon as there are three of them. It also leaves
/// out the pictures. `None` when the list cannot be read or looks different than expected. `known` are those
/// from the last time.
fn read(ids: &[u32], known: &[Note]) -> Option<Vec<Note>> {
    const ONE: &CStr = c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
    let db = Db::open(&store()?)?;
    let mut out = vec![];
    for id in ids {
        let Some([xml, sender, at]) = db.rows(ONE, *id as i64)?.pop().and_then(|r| <[String; 3]>::try_from(r).ok()) else { continue };
        let mut lines = lines(&xml);
        let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
        out.push(Note {
            id: *id,
            app: known.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_name(&sender), |n| n.app.clone()),
            aumid: sender,
            title,
            body: lines.join("\n"),
            at: at.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600,
            face: face(&xml),
            link: link(&xml),
        });
    }
    Some(out)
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

pub fn start(post: Post<Event>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    // Establish the startup baseline before the first polling interval.
    let _ = tx.send(Cmd::Look);
    crate::util::thread("notifications", move || {
        let Ok(l) = UserNotificationListener::Current() else { return post(Event::Denied) };
        let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
        if !allowed(l.GetAccessStatus()) && !allowed(l.RequestAccessAsync().and_then(|a| a.join())) {
            post(Event::Denied);
        }
        let mut last: Vec<Note> = vec![];
        // What there was at the last look, words or not.
        let (mut looked, mut late): (Vec<u32>, u32) = (vec![], 0);
        let mut seen: Option<HashSet<u32>> = None;
        let mut reconcile = true;
        let mut retry: Option<Instant> = None;
        let store = store();
        let mut due = Due { stamp: None, more: false, asked: None };
        loop {
            // The change event only works for packaged apps, so look every now and then.
            match rx.recv_timeout(Duration::from_millis(1500)) {
                Ok(Cmd::Remove(id)) => {
                    reconcile = true;
                    let _ = l.RemoveNotification(id);
                }
                Ok(Cmd::Clear) => {
                    reconcile = true;
                    let _ = l.ClearNotifications();
                }
                Ok(Cmd::Look) | Err(RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
            let must = reconcile || late > 0 || retry.is_some_and(|t| Instant::now() >= t);
            if !due.now(store.as_deref().and_then(stamp), must, Instant::now()) {
                continue;
            }
            if !allowed(l.GetAccessStatus()) {
                continue;
            }
            let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else { continue };
            let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
            if !reconcile && late == 0 && retry.is_none_or(|t| Instant::now() < t) && ids.len() == looked.len() && ids.iter().all(|i| looked.contains(i)) {
                continue;
            }
            let seen = seen.get_or_insert_with(|| ids.iter().copied().collect());
            let mut now = match if ids.is_empty() { Some(vec![]) } else { read(&ids, &last) } {
                Some(v) => v,
                None if late < 5 => {
                    late += 1;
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
            // Avoid the three-notification WinRT crash described above. If the
            // database stays incomplete, back off without forgetting the missing IDs.
            if now.len() < ids.len() && late >= 5 && ids.len() < 3 {
                for n in &list {
                    if n.Id().is_ok_and(|id| !now.iter().any(|v| v.id == id)) {
                        now.extend(ask(&n));
                    }
                }
            }
            late = if now.len() < ids.len() && late < 5 && (retry.is_none() || ids != looked) { late + 1 } else { 0 };
            retry = (late == 0 && now.len() < ids.len()).then(|| Instant::now() + Duration::from_secs(30));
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
        let mut d = Due { stamp: None, more: false, asked: None };
        assert!(d.now(s(1), false, at(0)));
        assert!(d.now(s(1), false, at(1)), "the list may come after the file");
        assert!(!d.now(s(1), false, at(2)));
        assert!(d.now(s(1), true, at(3)));
        assert!(!d.now(s(1), false, at(4)));
        assert!(d.now(s(2), false, at(5)) && d.now(s(2), false, at(6)) && !d.now(s(2), false, at(7)));
        assert!(!d.now(s(2), false, at(35)) && d.now(s(2), false, at(36)));
        // A file that cannot be seen: ask every time, as before.
        assert!(d.now(None, false, at(37)) && d.now(None, false, at(38)) && d.now(None, false, at(39)));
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
