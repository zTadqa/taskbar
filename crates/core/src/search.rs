//! Ranking for Start and Alt+Tab: accent-blind, forgiving, and fast enough to run on every key.

pub fn fold(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'ą' | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ă' | 'ạ'..='ặ' => 'a',
        'ć' | 'ç' | 'č' => 'c',
        'đ' => 'd',
        'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' | 'ẹ'..='ệ' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'ĩ' | 'ỉ'..='ị' => 'i',
        'ł' => 'l',
        'ń' | 'ñ' | 'ň' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ơ' | 'ọ'..='ợ' => 'o',
        'ś' | 'š' | 'ß' => 's',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' | 'ũ' | 'ư' | 'ụ'..='ự' => 'u',
        'ź' | 'ż' | 'ž' => 'z',
        'ý' | 'ÿ' | 'ỳ'..='ỹ' => 'y',
        c => c,
    }
}

/// Higher is better; `None` when `query` does not match. Every query word must match somewhere.
pub fn score(query: &str, name: &str) -> Option<i32> {
    scorer(query)(name)
}

/// Fold the words and recognise input-method marks once for the whole list.
pub fn scorer(query: &str) -> impl Fn(&str) -> Option<i32> {
    let words: Vec<_> = query
        .split_whitespace()
        .filter_map(|word| {
            let q: Vec<_> = word.chars().filter(|c| !loose(*c)).map(fold).collect();
            let want = word.chars().fold(0, |m, c| m | marks(c));
            let horned = word.chars().next().is_some_and(|c| marks(c) & HORN != 0);
            (!q.is_empty()).then_some((q, want, horned))
        })
        .collect();
    move |name| {
        let name: Vec<char> = name.chars().filter(|c| !loose(*c)).collect();
        let low: Vec<char> = name.iter().map(|&c| fold(c)).collect();
        let start = |i: usize| i == 0 || !low[i - 1].is_alphanumeric() || (name[i].is_uppercase() && name[i - 1].is_lowercase()) || (low[i].is_ascii_digit() && !low[i - 1].is_ascii_digit());
        let mut total = 0;
        for (q, want, horned) in &words {
            total += word_score(q, &low, &start).max(retyped_score(*want, *horned, q, &low, &start))?;
        }
        (!words.is_empty()).then_some(total - (low.len() as i32) / 4)
    }
}

/// A mark that is a character of its own, after its letter.
fn loose(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}

/// The marks a Vietnamese input method can have put on a letter, as bits.
const TONE: u8 = 1;
const ROOF: u8 = 2;
const HORN: u8 = 4;
const BREVE: u8 = 8;
const BAR: u8 = 16;
fn marks(c: char) -> u8 {
    let c = c.to_lowercase().next().unwrap_or(c);
    let tone = |plain: &str| if plain.contains(c) { 0 } else { TONE };
    match c {
        '\u{302}' => ROOF,
        '\u{31b}' => HORN,
        '\u{306}' => BREVE,
        c if loose(c) => TONE,
        'đ' => BAR,
        'â' | 'ấ'..='ậ' | 'ê' | 'ế'..='ệ' | 'ô' | 'ố'..='ộ' => ROOF | tone("âêô"),
        'ơ' | 'ớ'..='ợ' | 'ư' | 'ứ'..='ự' => HORN | tone("ơư"),
        'ă' | 'ắ'..='ặ' => BREVE | tone("ă"),
        c if fold(c) != c => TONE,
        _ => 0,
    }
}

/// With Telex or VNI on, "microsoft" arrives as "micrồt": some letters were taken for marks. So see whether
/// typing the beginning of a word of the name could have given this.
fn retyped_score(want: u8, horned: bool, q: &[char], low: &[char], start: &dyn Fn(usize) -> bool) -> Option<i32> {
    if want == 0 {
        return None;
    }
    // A mark can replace one before it, and that key leaves no trace.
    let spare = want.count_ones() + 1;
    let first = |i: usize| low[i] == q[0] || (horned && low[i] == 'w');
    let whole = |end: usize| end == low.len() || !low[end].is_alphanumeric();
    (0..low.len())
        .filter(|&i| start(i) && first(i))
        .filter_map(|i| {
            let got = if low[i] == q[0] { 0 } else { HORN };
            let end = retype(&q[1..], &low[i + 1..], want, got, spare, &low[i..i + 1])?;
            Some(if i == 0 { 740 } else { 540 } + if whole(i + 1 + end) { 40 } else { 0 } + q.len() as i32 * 4)
        })
        .max()
}
/// How many letters of `name` it takes to type the rest of a word and all its marks. `before`: the letters so far.
fn retype(q: &[char], name: &[char], want: u8, got: u8, spare: u32, before: &[char]) -> Option<usize> {
    if q.is_empty() && got & want == want {
        return Some(0);
    }
    let c = *name.first().filter(|c| c.is_alphanumeric() || **c == '-')?;
    if c == '-' {
        // Nobody types the one in Wi-Fi.
        return retype(q, &name[1..], want, got, spare, before).map(|n| n + 1);
    }
    let on = |q: &[char], got: u8, spare: u32| {
        // Only what one word of the name is made of, so this stays short.
        let mut before = before.to_vec();
        before.push(c);
        retype(q, &name[1..], want, got, spare, &before).map(|n| n + 1)
    };
    let as_letter = || on(q.get(1..)?, got, spare);
    let as_mark = || {
        let of = |l: &str| before.iter().any(|b| l.contains(*b));
        let vowel = of("aeiouyw");
        let mark = match c {
            's' | 'f' | 'r' | 'x' | 'j' | '1'..='5' if vowel => TONE,
            'a' | 'e' | 'o' if before.contains(&c) => ROOF,
            '6' if of("aeo") => ROOF,
            'w' if of("aou") => HORN | BREVE,
            '7' if of("ou") => HORN,
            '8' if of("a") => BREVE,
            'd' | '9' if before.contains(&'d') => BAR,
            _ => 0,
        } & want;
        if mark == 0 || spare == 0 {
            return None;
        }
        on(q, got | mark, spare - 1)
    };
    if q.first() == Some(&c) {
        as_letter().or_else(as_mark)
    } else if c == 'w' && q.first() == Some(&'u') && want & HORN != 0 {
        on(&q[1..], got | HORN, spare)
    } else {
        as_mark()
    }
}

fn word_score(q: &[char], low: &[char], start: &dyn Fn(usize) -> bool) -> Option<i32> {
    let n = q.len();
    if n > low.len() {
        return None;
    }
    let mut best: Option<i32> = None;
    for i in 0..=low.len() - n {
        if low[i..i + n] == *q {
            let s = if i == 0 && n == low.len() {
                1000
            } else if i == 0 {
                800
            } else if start(i) {
                600
            } else {
                300 - i.min(40) as i32
            };
            best = best.max(Some(s + n as i32 * 4));
        }
    }
    if best.is_some() {
        return best;
    }
    // Initials: "vsc" finds Visual Studio Code.
    let initials: Vec<char> = (0..low.len()).filter(|&i| low[i].is_alphanumeric() && start(i)).map(|i| low[i]).collect();
    if n >= 2 && initials.starts_with(q) {
        return Some(500 + n as i32 * 4);
    }
    // Letters in order, starting at a word, without big holes.
    if n < 3 {
        return None;
    }
    (0..low.len())
        .filter(|&i| low[i] == q[0] && start(i))
        .filter_map(|s| {
            let (mut at, mut gaps) = (s, 0i32);
            for &c in &q[1..] {
                let next = low[at + 1..].iter().position(|&x| x == c)?;
                gaps += next as i32;
                at += next + 1;
            }
            (gaps <= n as i32).then_some(200 - gaps * 15)
        })
        .max()
}

/// `yt lofi` and friends. Returns the label and the address.
pub fn shortcut(query: &str) -> Option<(&'static str, String)> {
    let (key, rest) = query.trim().split_once(' ')?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let (name, base) = match key.to_lowercase().as_str() {
        "yt" => ("YouTube", "https://www.youtube.com/results?search_query="),
        "gh" => ("GitHub", "https://github.com/search?q="),
        "wiki" | "w" => ("Wikipedia", "https://en.wikipedia.org/w/index.php?search="),
        "maps" => ("Google Maps", "https://www.google.com/maps/search/"),
        "so" => ("Stack Overflow", "https://stackoverflow.com/search?q="),
        "crates" => ("crates.io", "https://crates.io/search?q="),
        _ => return None,
    };
    Some((name, format!("{base}{}", encode(rest))))
}

pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// `example.com/x` typed into search is an address, `file.txt` is not.
pub fn as_url(q: &str) -> Option<String> {
    let q = q.trim();
    if q.contains(char::is_whitespace) {
        return None;
    }
    if q.starts_with("https://") || q.starts_with("http://") {
        return (q.len() > 10).then(|| q.to_string());
    }
    let host = q.split('/').next()?;
    let tld = host.rsplit('.').next()?;
    let known = ["com", "org", "net", "io", "dev", "pl", "eu", "de", "uk", "app", "ai", "gg", "tv", "me", "co", "gov", "edu", "xyz", "rs"];
    (host.contains('.') && !host.starts_with('.') && known.contains(&tld)).then(|| format!("https://{q}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn best<'a>(q: &str, names: &[&'a str]) -> Option<&'a str> {
        names.iter().filter_map(|n| score(q, n).map(|s| (s, *n))).max_by_key(|x| x.0).map(|x| x.1)
    }
    #[test]
    fn ranks() {
        let apps = ["Visual Studio Code", "Discord", "Disk Cleanup", "Microsoft Edge", "Settings", "Źródło", "Paint 3D", "Notepad++", "Steam"];
        assert_eq!(best("disc", &apps), Some("Discord"));
        assert_eq!(best("vsc", &apps), Some("Visual Studio Code"));
        assert_eq!(best("code", &apps), Some("Visual Studio Code"));
        assert_eq!(best("zrodlo", &apps), Some("Źródło"));
        assert_eq!(best("edge mic", &apps), Some("Microsoft Edge"));
        assert_eq!(best("dscrd", &apps), Some("Discord"));
        assert_eq!(best("qqq", &apps), None);
        assert_eq!(best("", &apps), None);
        assert!(score("steam", "Steam") > score("steam", "Steam Support Center"));
    }
    #[test]
    fn vietnamese_names_need_no_marks() {
        assert_eq!("Đặng Thị Hường ở Lũy Kỹ".chars().map(fold).collect::<String>(), "dang thi huong o luy ky");
        assert!(score("tro choi", "Trò chơi").is_some());
        // The same letters as a letter and its marks, which some keyboards send.
        assert_eq!(score("\u{300}", "Trò chơi"), None);
        assert!(score("tro\u{300} cho\u{31b}i", "Trò chơi").is_some());
    }
    /// What Telex and VNI make of names that are not Vietnamese.
    #[test]
    fn an_input_method_may_have_changed_the_word() {
        let apps = [
            "Microsoft Edge",
            "Microsoft Outlook 2021",
            "Word",
            "Discord",
            "Excel",
            "Paint",
            "Google Chrome",
            "Zoom",
            "Wi-Fi",
            "Settings",
            "Terminal",
            "Spotify",
            "Windows Security",
            "Office 365",
            "Visual Studio Code",
        ];
        for (typed, name) in [
            ("micrồt", "Microsoft Edge"),
            ("micrố", "Microsoft Edge"),
            ("ưỏd", "Word"),
            ("ưởd", "Word"),
            ("ưord", "Word"),
            // These three are what UniKey 4.6 sends.
            ("ửod", "Word"),
            ("dícord", "Discord"),
            ("ừii", "Wi-Fi"),
            ("díc", "Discord"),
            ("đỉco", "Discord"),
            ("ẽc", "Excel"),
            ("ễcl", "Excel"),
            ("gôgle", "Google Chrome"),
            ("zôm", "Zoom"),
            ("ừi", "Wi-Fi"),
            ("tẻminal", "Terminal"),
            ("ưindows", "Windows Security"),
            ("ưindơs", "Windows Security"),
            ("mícro", "Microsoft Edge"),
        ] {
            assert_eq!(best(typed, &apps), Some(name), "{typed}");
        }
        assert_eq!(best("micro\u{302}\u{300}t", &apps), Some("Microsoft Edge"));
        // Not every mark is an accident.
        assert_eq!(best("bánh", &apps), None);
        assert_eq!(best("đ", &["Teams"]), None);
        assert_eq!(best("tìm", &["Tifm", "Tìm kiếm"]), Some("Tìm kiếm"));
    }
    #[test]
    fn urls_and_shortcuts() {
        assert_eq!(as_url("github.com/x").as_deref(), Some("https://github.com/x"));
        assert_eq!(as_url("notes.txt"), None);
        assert_eq!(as_url("hello world.com"), None);
        assert_eq!(shortcut("yt lo fi").unwrap().1, "https://www.youtube.com/results?search_query=lo%20fi");
        assert_eq!(encode("zażółć"), "za%C5%BC%C3%B3%C5%82%C4%87");
    }
}
