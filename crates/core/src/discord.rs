//! Messages on Discord that call the user, taken from what its program keeps on this PC. It sends no
//! notification of its own while the user is on Do Not Disturb.
use serde_json::Value;

/// What Windows knows Discord by.
pub const ID: &str = "com.squirrel.Discord.Discord";

/// Seconds since 1970 that every id of Discord carries within.
pub fn sent(id: &str) -> Option<i64> {
    Some(((id.parse::<u64>().ok()? >> 22) / 1000) as i64 + 1_420_070_400)
}

/// Whom to look out for, and what they asked Discord to leave out for this server.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Me {
    pub id: String,
    pub roles: Vec<String>,
    pub no_everyone: bool,
    pub no_roles: bool,
}
impl Me {
    /// From the user's entry among the members of a server, and their settings for it.
    pub fn new(id: &str, member: &str, settings: &str) -> Me {
        let (m, s) = (json(member), json(settings));
        let on = |k| s[k].as_bool().unwrap_or(false);
        Me { id: id.into(), roles: texts(&m["roles"]).map(Into::into).collect(), no_everyone: on("suppress_everyone"), no_roles: on("suppress_roles") }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ping {
    pub id: String,
    pub channel: String,
    pub author: String,
    pub name: String,
    pub text: String,
}

/// The message, if it calls them.
pub fn ping(message: &str, me: &Me) -> Option<Ping> {
    let m = json(message);
    let author = m["author"]["id"].as_str()?;
    let named = list(&m["mentions"]).any(|u| u["id"].as_str().or(u.as_str()) == Some(me.id.as_str()));
    let role = !me.no_roles && texts(&m["mention_roles"]).any(|r| me.roles.iter().any(|x| x == r));
    let all = !me.no_everyone && m["mention_everyone"].as_bool() == Some(true);
    if author == me.id || !(named || role || all) {
        return None;
    }
    let name = [&m["member"]["nick"], &m["author"]["global_name"], &m["author"]["username"]].into_iter().find_map(|v| v.as_str().filter(|s| !s.is_empty()))?;
    let mut text = words(m["content"].as_str().unwrap_or(""), &m["mentions"]);
    if text.is_empty() {
        text = list(&m["attachments"]).filter_map(|a| a["filename"].as_str()).chain(list(&m["sticker_items"]).filter_map(|a| a["name"].as_str())).collect::<Vec<_>>().join(", ");
    }
    Some(Ping { id: m["id"].as_str()?.into(), channel: m["channel_id"].as_str()?.into(), author: author.into(), name: name.into(), text })
}

/// `<@1>` becomes the name of that person and `<:smile:2>` becomes `:smile:`. What has no name here goes.
fn words(s: &str, people: &Value) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out += &rest[..i];
        rest = &rest[i..];
        let tag = rest.find('>').map(|e| &rest[1..e]).filter(|t| !t.contains(['<', ' ', '\n']));
        let id = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
        let new = tag.and_then(|t| {
            if let Some(u) = t.strip_prefix('@').map(|u| u.trim_start_matches('!')).filter(|u| id(u)) {
                let who = list(people).find(|p| p["id"].as_str() == Some(u));
                return Some(who.and_then(|p| p["global_name"].as_str().or(p["username"].as_str())).map_or(String::new(), |n| format!("@{n}")));
            }
            if t.strip_prefix("@&").or(t.strip_prefix('#')).is_some_and(id) {
                return Some(String::new());
            }
            let (name, n) = t.strip_prefix("a:").or(t.strip_prefix(':'))?.split_once(':')?;
            id(n).then(|| format!(":{name}:"))
        });
        match (new, tag) {
            (Some(n), Some(t)) => {
                out += &n;
                rest = &rest[t.len() + 2..];
            }
            _ => {
                out.push('<');
                rest = &rest[1..];
            }
        }
    }
    (out + rest).trim().to_string()
}

pub fn server(guild: &str) -> Option<String> {
    json(guild)["properties"]["name"].as_str().map(Into::into)
}
pub fn channel(channel: &str) -> Option<String> {
    json(channel)["name"].as_str().map(Into::into)
}
pub fn blocked(relationship: &str) -> bool {
    json(relationship)["type"].as_u64() == Some(2)
}
/// The last message they have read in a channel.
pub fn read_up_to(state: &str) -> Option<u64> {
    json(state)["ack_message_id"].as_str()?.parse().ok()
}

fn json(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or(Value::Null)
}
fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn texts(v: &Value) -> impl Iterator<Item = &str> {
    list(v).filter_map(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> Me {
        Me::new("1", r#"{"roles":["7"]}"#, "{}")
    }
    fn message(rest: &str) -> String {
        format!(r#"{{"id":"50","channel_id":"5","author":{{"id":"2","username":"ada","global_name":"Ada"}},"content":"hi <@1> <:wave:9> 1 < 2 <#5>"{rest}}}"#)
    }

    #[test]
    fn only_what_calls_the_user_counts() {
        let p = ping(&message(r#","mentions":[{"id":"1","username":"me"}]"#), &me()).unwrap();
        assert_eq!((p.name.as_str(), p.text.as_str(), p.channel.as_str()), ("Ada", "hi @me :wave: 1 < 2", "5"));
        assert_eq!(ping(&message(r#","member":{"nick":"Countess"},"mention_everyone":true"#), &me()).unwrap().name, "Countess");
        assert!(ping(&message(r#","mention_roles":["7"]"#), &me()).is_some());
        for no in ["", r#","mentions":[{"id":"3"}]"#, r#","mention_roles":["8"]"#] {
            assert_eq!(ping(&message(no), &me()), None);
        }
        assert_eq!(ping(&message(r#","mention_everyone":true"#), &Me { id: "2".into(), ..me() }), None);
        assert_eq!(ping("not json", &me()), None);
    }

    #[test]
    fn what_was_switched_off_for_the_server_stays_off() {
        let me = Me::new("1", r#"{"roles":["7"]}"#, r#"{"suppress_everyone":true,"suppress_roles":true}"#);
        assert_eq!(ping(&message(r#","mention_everyone":true,"mention_roles":["7"]"#), &me), None);
        assert!(ping(&message(r#","mentions":[{"id":"1"}]"#), &me).is_some());
    }

    #[test]
    fn an_id_knows_its_time() {
        assert_eq!(sent("175928847299117063"), Some(1_462_015_105));
        assert_eq!(sent("x"), None);
    }
}
