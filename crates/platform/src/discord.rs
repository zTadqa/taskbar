//! Watch what Discord keeps on this PC for messages that call the user. It is only ever read, and nothing is asked of Discord itself.
use crate::notify::Note;
use crate::sqlite::Db;
use crate::Post;
use smooth_core::discord::{ping, sent, Me, Ping, ID};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// How long Discord gets to tell about it itself.
const PATIENCE: Duration = Duration::from_secs(3);
/// After a break, for example while the PC slept, older ones are no news.
const FRESH: i64 = 600;

/// One account on one of the servers looked out for.
struct Place {
    guild: String,
    name: String,
    me: Me,
}
/// What is kept for one account.
struct Store {
    file: PathBuf,
    user: String,
    /// The last row looked at.
    row: Option<i64>,
}
struct Waiting {
    note: Note,
    ping: Ping,
    file: PathBuf,
    since: Instant,
}

fn one(db: &Db, sql: &std::ffi::CStr, arg: i64) -> Option<String> {
    db.rows(sql, arg)?.pop()?.pop()
}
fn num(id: &str) -> i64 {
    id.parse().unwrap_or(-1)
}

fn places(db: &Db, user: &str, servers: &[String]) -> Option<Vec<Place>> {
    let mut out = vec![];
    for r in db.rows(c"SELECT ltrim(k, '0'), v FROM guilds", 0)? {
        let [guild, v] = <[String; 2]>::try_from(r).ok()?;
        let Some(name) = smooth_core::discord::server(&v).filter(|n| servers.iter().any(|s| s.trim().to_lowercase() == n.trim().to_lowercase())) else { continue };
        let member = db.rows(c"SELECT v, ltrim(substr(k, 22), '0') FROM members WHERE substr(k, 1, 20) = printf('%020d', ?1)", num(&guild))?;
        let member = member.into_iter().find(|r| r[1] == user).map_or(String::new(), |mut r| r.swap_remove(0));
        let settings = one(db, c"SELECT v FROM user_guild_settings WHERE k = printf('%020d', ?1)", num(&guild)).unwrap_or_default();
        out.push(Place { me: Me::new(user, &member, &settings), guild, name });
    }
    Some(out)
}

/// New messages since the last look that call the user on one of the servers.
fn look(s: &mut Store, servers: &[String], now: i64) -> Option<Vec<(Ping, Note)>> {
    let db = Db::open(&s.file)?;
    let top = one(&db, c"SELECT ifnull(max(rowid), 0) FROM messages", 0)?.parse().ok()?;
    // Fewer than before: Discord has tidied up.
    let from = s.row.replace(top).unwrap_or(top).min(top);
    if from == top {
        return Some(vec![]);
    }
    let mut out = vec![];
    let new = db.rows(c"SELECT v, ltrim(substr(k, 1, 20), '0'), ltrim(substr(k, 22), '0') FROM messages WHERE rowid > ?1", from)?;
    let new: Vec<_> = new.into_iter().filter(|r| sent(&r[2]).is_some_and(|t| now - t < FRESH)).collect();
    let places = if new.is_empty() { vec![] } else { places(&db, &s.user, servers)? };
    for r in new {
        let Some(c) = db.rows(c"SELECT ltrim(substr(k, 1, 20), '0'), v FROM channels WHERE substr(k, 22) = printf('%020d', ?1)", num(&r[1]))?.pop() else { continue };
        let Some(p) = places.iter().find(|p| p.guild == c[0]) else { continue };
        let Some(ping) = ping(&r[0], &p.me) else { continue };
        // Somebody they blocked.
        if one(&db, c"SELECT v FROM relationships WHERE k = printf('%020d', ?1)", num(&ping.author)).is_some_and(|v| smooth_core::discord::blocked(&v)) {
            continue;
        }
        let note = Note {
            id: 0,
            app: crate::apps::sender_name(ID),
            aumid: ID.into(),
            // As Discord writes it.
            title: format!("{} (#{}, {})", ping.name, smooth_core::discord::channel(&c[1]).unwrap_or_default(), p.name),
            body: ping.text.clone(),
            at: sent(&ping.id).unwrap_or(now),
            face: None,
            link: Some(format!("discord://-/channels/{}/{}/{}", p.guild, ping.channel, ping.id)),
        };
        out.push((ping, note));
    }
    Some(out)
}

/// Discord has told about it, or the user has already seen it there.
fn known(w: &Waiting) -> bool {
    let read = || {
        let v = one(&Db::open(&w.file)?, c"SELECT v FROM read_states WHERE k = printf('%020d', ?1)", num(&w.ping.channel))?;
        Some(smooth_core::discord::read_up_to(&v)? >= w.ping.id.parse().ok()?)
    };
    let told = || {
        let db = Db::open(&Path::new(&std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))?;
        Some(!db.rows(c"SELECT 1 FROM Notification WHERE instr(CAST(Payload AS TEXT), '/' || ?1) LIMIT 1", num(&w.ping.id))?.is_empty())
    };
    told() == Some(true) || read() == Some(true)
}

fn stores() -> Vec<(PathBuf, String)> {
    let Some(dir) = std::env::var_os("LOCALAPPDATA") else { return vec![] };
    let Ok(all) = std::fs::read_dir(Path::new(&dir).join(r"Discord\phoenix\store")) else { return vec![] };
    all.flatten().filter_map(|d| Some((d.path().join("cache.sqlite"), d.file_name().into_string().ok()?))).filter(|(f, u)| u.bytes().all(|b| b.is_ascii_digit()) && f.is_file()).collect()
}

/// The names of all servers the user is on, in order.
pub fn servers() -> Vec<String> {
    let of = |f: PathBuf| Some(Db::open(&f)?.rows(c"SELECT v FROM guilds", 0)?.into_iter().filter_map(|r| smooth_core::discord::server(&r[0])).collect::<Vec<_>>());
    let mut all: Vec<String> = stores().into_iter().filter_map(|s| of(s.0)).flatten().collect();
    all.sort_by_key(|n| n.to_lowercase());
    all.dedup();
    all
}

/// Tell about everything that calls the user on the servers it is given, and that Discord itself keeps quiet about.
/// Nothing is read while there are none.
pub fn watch(post: Post<Note>) -> Sender<Vec<String>> {
    let (tx, rx) = channel::<Vec<String>>();
    crate::util::thread("discord", move || {
        let mut servers: Vec<String> = vec![];
        let mut all: Vec<Store> = vec![];
        let mut waiting: Vec<Waiting> = vec![];
        let mut seen: HashSet<String> = HashSet::new();
        let mut listed: Option<Instant> = None;
        loop {
            if servers.is_empty() {
                // What came in the meantime was not asked for.
                (all, listed) = (vec![], None);
                waiting.clear();
                let Ok(v) = rx.recv() else { return };
                servers = v;
                continue;
            }
            // Another account may have signed in.
            if listed.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
                listed = Some(Instant::now());
                for (file, user) in stores() {
                    if !all.iter().any(|s| s.file == file) {
                        all.push(Store { file, user, row: None });
                    }
                }
            }
            for s in &mut all {
                for (ping, note) in look(s, &servers, crate::util::now()).unwrap_or_default() {
                    if seen.insert(ping.id.clone()) {
                        waiting.push(Waiting { note, ping, file: s.file.clone(), since: Instant::now() });
                    }
                }
            }
            waiting.retain(|w| {
                if known(w) {
                    return false;
                }
                let due = w.since.elapsed() >= PATIENCE;
                if due {
                    post(w.note.clone());
                }
                !due
            });
            match rx.recv_timeout(Duration::from_millis(1500)) {
                Ok(v) => servers = v,
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => return,
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With `LOCALAPPDATA` at a made-up store that something else writes messages to.
    #[test]
    #[ignore]
    fn calls_are_told_about_once() {
        let (tx, rx) = std::sync::mpsc::channel();
        let names = watch(std::sync::Arc::new(move |n: Note| tx.send(n).unwrap()));
        names.send(vec![std::env::var("SERVER").unwrap()]).unwrap();
        let end = Instant::now() + Duration::from_secs(14);
        while let Ok(n) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            println!("told: {} | {} | {}", n.title, n.body, n.link.unwrap_or_default());
        }
    }

    /// On a PC with Discord: `SERVER="its name" cargo test -p smooth-platform discord -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn the_store_on_this_pc_can_be_read() {
        let servers = [std::env::var("SERVER").unwrap()];
        assert!(super::servers().contains(&servers[0]));
        for (file, user) in stores() {
            let t = Instant::now();
            let mut s = Store { file: file.clone(), user: user.clone(), row: Some(0) };
            // As if everything had just arrived.
            let found = look(&mut s, &servers, 0).expect("Discord keeps its messages differently now");
            println!("{} calls in {:?}", found.len(), t.elapsed());
            for (p, n) in &found {
                let w = Waiting { note: n.clone(), ping: p.clone(), file: file.clone(), since: t };
                println!("  title of {} letters, text of {}, known: {}", n.title.chars().count(), n.body.chars().count(), known(&w));
            }
            let t = Instant::now();
            assert_eq!(look(&mut s, &servers, 0).map(|v| v.len()), Some(0));
            println!("quiet look: {:?}", t.elapsed());
        }
    }
}
