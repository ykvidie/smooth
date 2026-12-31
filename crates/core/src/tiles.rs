//! Islands the user describes in `tiles.toml`: an icon, a text, what a click does, and a script that keeps the text up to date.
use crate::config::Own;
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub const EVERY: u64 = 60;
pub const EVERY_LEAST: u64 = 5;
pub const TIMEOUT: u64 = 10;
pub const TIMEOUT_MOST: u64 = 60;
/// So many scripts run at the same time.
pub const TOGETHER: usize = 4;
/// Longer than any island is wide, and than anybody reads in a tip.
const LINE: usize = 200;
const MORE_LINES: usize = 12;

#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub id: Own,
    pub name: String,
    /// An emoji or the like, or the path of a picture.
    pub icon: String,
    pub text: String,
    /// The program and what it is told; empty: nothing to run.
    pub run: Vec<String>,
    pub every: Duration,
    pub timeout: Duration,
    /// One thing to open, or a program and what it is told. Empty: a click runs the script again.
    pub click: Vec<String>,
}
impl Tile {
    /// Does it still ask the same question?
    fn same_script(&self, other: &Tile) -> bool {
        (&self.run, self.timeout) == (&other.run, other.timeout)
    }
}

/// Is this icon the path of a picture? Otherwise it is a text, such as an emoji.
pub fn is_picture(icon: &str) -> bool {
    icon.contains(['\\', '/'])
}

/// What is not right about a tile.
#[derive(Clone, Debug, PartialEq)]
pub enum Wrong {
    /// Not a name for a tile, or nothing under it.
    Name(String),
    /// A key nobody knows, likely a typo. The tile is shown all the same.
    Unknown(String, String),
    /// A key with a value it cannot have. The tile is not shown.
    Value(String, String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    pub tiles: Vec<Tile>,
    pub wrong: Vec<Wrong>,
}

/// Read the file. A tile that is wrong costs only itself; `Err` says where the file stops making sense.
pub fn parse(text: &str) -> Result<Book, String> {
    let t: toml::Table = text.trim_start_matches('\u{feff}').parse().map_err(|e: toml::de::Error| {
        let line = e.span().map(|s| text.get(..s.start).unwrap_or(text).matches('\n').count() + 1);
        line.map_or(String::new(), |l| format!("{l}: ")) + e.message().lines().next().unwrap_or_default()
    })?;
    let mut book = Book::default();
    for (id, v) in &t {
        match (Own::new(id), v.as_table()) {
            (Some(own), Some(v)) => match tile(own, id, v, &mut book.wrong) {
                Ok(t) => book.tiles.push(t),
                Err(key) => book.wrong.push(Wrong::Value(id.clone(), key)),
            },
            _ => book.wrong.push(Wrong::Name(id.clone())),
        }
    }
    Ok(book)
}

fn tile(own: Own, id: &str, v: &toml::Table, wrong: &mut Vec<Wrong>) -> Result<Tile, String> {
    let mut t = Tile { id: own, name: id.into(), icon: String::new(), text: String::new(), run: vec![], every: Duration::from_secs(EVERY), timeout: Duration::from_secs(TIMEOUT), click: vec![] };
    for (key, v) in v {
        let bad = || key.clone();
        let text = || v.as_str().map(|s| clean(s, LINE)).ok_or_else(bad);
        let secs = |least: u64, most: u64| v.as_integer().and_then(|n| u64::try_from(n).ok()).map(|n| Duration::from_secs(n.clamp(least, most))).ok_or_else(bad);
        match key.as_str() {
            "name" => t.name = Some(text()?).filter(|n| !n.is_empty()).unwrap_or(t.name),
            "icon" => t.icon = text()?,
            "text" => t.text = text()?,
            "run" => t.run = command(v).ok_or_else(bad)?,
            "click" => t.click = command(v).ok_or_else(bad)?,
            "every" => t.every = secs(EVERY_LEAST, 7 * 86400)?,
            "timeout" => t.timeout = secs(1, TIMEOUT_MOST)?,
            _ => wrong.push(Wrong::Unknown(id.into(), key.clone())),
        }
    }
    Ok(t)
}

/// One text, or a list of them of which the first is the program.
fn command(v: &toml::Value) -> Option<Vec<String>> {
    let all: Vec<String> = match v {
        toml::Value::String(s) => vec![s.clone()],
        toml::Value::Array(a) => a.iter().map(|x| x.as_str().map(String::from)).collect::<Option<_>>()?,
        _ => return None,
    };
    let fine = all.first().is_some_and(|p| !p.trim().is_empty()) && all.iter().all(|a| !a.contains('\0'));
    fine.then_some(all)
}

/// One line that can be shown, at most so many characters long.
fn clean(s: &str, most: usize) -> String {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    s.trim().chars().take(most).collect()
}

/// What a script answered: the first line with something in it goes on the island, the others say more.
pub fn said(out: &str) -> (String, String) {
    let mut lines = out.trim_start_matches('\u{feff}').lines().map(|l| clean(l, LINE)).skip_while(String::is_empty);
    let first = lines.next().unwrap_or_default();
    let more: Vec<String> = lines.take(MORE_LINES).collect();
    (first, more.join("\n").trim_end().into())
}

/// What is known about a tile with a script.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    /// The last good answer, and what it said below its first line.
    pub text: Option<String>,
    pub more: String,
    /// Why there was no answer the last time.
    pub wrong: Option<String>,
    pub running: bool,
    /// When it was last started.
    pub at: Option<Instant>,
}

/// How long until the script has to run; `None`: there is none, or it is running.
pub fn wait(t: &Tile, l: &Live, now: Instant) -> Option<Duration> {
    if t.run.is_empty() || l.running {
        return None;
    }
    Some(l.at.map_or(Duration::ZERO, |at| (at + t.every).saturating_duration_since(now)))
}

/// The file has changed. Answers to a question that is no longer asked are forgotten, but not that a script is still at work:
/// it must end before the next one starts.
pub fn renew(was: &[Tile], now: &[Tile], live: &mut HashMap<Own, Live>) {
    for (id, l) in live.iter_mut() {
        let find = |v: &[Tile]| v.iter().find(|t| t.id == *id).cloned();
        if !matches!((find(was), find(now)), (Some(a), Some(b)) if a.same_script(&b)) {
            *l = Live { running: l.running, ..Default::default() };
        }
    }
    live.retain(|id, l| l.running || now.iter().any(|t| t.id == *id));
}

/// A script has ended. Its answer counts only if it is still the one that was asked for.
pub fn answer(asked: &Tile, tiles: &[Tile], live: &mut HashMap<Own, Live>, got: Result<String, String>) {
    let l = live.entry(asked.id).or_default();
    l.running = false;
    match tiles.iter().find(|t| t.id == asked.id) {
        Some(t) if t.same_script(asked) => match got {
            Ok(out) => {
                let (text, more) = said(&out);
                (l.text, l.more, l.wrong) = (Some(text), more, None);
            }
            Err(e) => l.wrong = Some(e),
        },
        Some(_) => l.at = None,
        None => drop(live.remove(&asked.id)),
    }
}

/// What a shortcut opens.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Address(String),
    /// Something on this computer, if it is there.
    Path(String),
}

/// Understand what was typed or pasted as the target of a shortcut.
pub fn target(typed: &str) -> Option<Target> {
    // Explorer copies paths in quotes.
    let t = typed.trim().trim_matches('"').trim();
    if t.is_empty() || t.chars().any(char::is_control) {
        return None;
    }
    let drive = t.as_bytes().get(1) == Some(&b':') && t.as_bytes()[0].is_ascii_alphabetic() && matches!(t.as_bytes().get(2), None | Some(b'\\' | b'/'));
    if drive || t.starts_with("\\\\") {
        return Some(Target::Path(t.into()));
    }
    if let Some((scheme, rest)) = t.split_once(':') {
        if rest.starts_with(|c: char| c.is_ascii_digit()) && scheme.eq_ignore_ascii_case("localhost") {
            return Some(Target::Address(format!("http://{t}")));
        }
        let named = scheme.len() > 1 && scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-'));
        if named {
            return (!rest.trim_matches('/').is_empty()).then(|| Target::Address(t.into()));
        }
    }
    let host = t.split(['/', '?', '#', ':']).next().unwrap_or_default();
    let country = host.rsplit_once('.').is_some_and(|(h, end)| !h.is_empty() && end.len() == 2 && end.bytes().all(|b| b.is_ascii_alphabetic()));
    let plain = !t.contains(char::is_whitespace) && !host.contains(['@', '\\']);
    let web = crate::search::as_url(t).or_else(|| (plain && (country || host.starts_with("www."))).then(|| format!("https://{t}")));
    web.map(Target::Address)
}

/// What a shortcut is called when nobody gave it a name.
fn named_after(to: &Target) -> String {
    match to {
        Target::Address(a) => match a.split_once("://") {
            Some((_, rest)) => rest.split(['/', '?', '#']).next().unwrap_or(rest).trim_start_matches("www.").into(),
            None => a.split(':').next().unwrap_or(a).into(),
        },
        Target::Path(p) => {
            let last = p.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(p);
            match last.rsplit_once('.') {
                Some((stem, end)) if !stem.is_empty() && ["exe", "lnk", "url", "ps1"].iter().any(|e| end.eq_ignore_ascii_case(e)) => stem.into(),
                _ => last.into(),
            }
        }
    }
}

/// The file with a shortcut added at its end; everything that was in it stays as it is. Also says which tile that is.
/// `None`: the file makes no sense, so nothing can safely be added to it.
pub fn with_shortcut(file: &str, name: &str, to: &Target) -> Option<(String, Own)> {
    let before = parse(file).ok()?;
    let taken: toml::Table = file.trim_start_matches('\u{feff}').parse().ok()?;
    let name = Some(clean(name, LINE)).filter(|n| !n.is_empty()).unwrap_or_else(|| named_after(to));
    let plain: String = name.chars().map(crate::search::fold).map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() { c } else { ' ' }).collect();
    let mut id: String = plain.split_whitespace().collect::<Vec<_>>().join("-").chars().take(32).collect();
    if id.is_empty() {
        id = "shortcut".into();
    }
    let id = (1..).map(|n| if n == 1 { id.clone() } else { format!("{id}-{n}") }).find(|i| !taken.contains_key(i))?;
    let (click, icon) = match to {
        Target::Address(a) if a.starts_with("http") => (a, "🌐"),
        Target::Address(a) if a.starts_with("ms-settings:") => (a, "⚙️"),
        Target::Address(a) => (a, "🔗"),
        // Whatever Windows shows for it.
        Target::Path(p) => (p, p.as_str()),
    };
    let quote = |s: &str| if s.contains(|c: char| c == '\'' || c.is_control()) { toml::Value::from(s).to_string() } else { format!("'{s}'") };
    let end = if file.contains("\r\n") { "\r\n" } else { "\n" };
    let gap = if file.is_empty() || file.ends_with('\n') { "" } else { end };
    let new = format!("{file}{gap}{end}[{id}]{end}name = {}{end}icon = {}{end}click = {}{end}", quote(&name), quote(icon), quote(click));
    let (own, after) = (Own::new(&id)?, parse(&new).ok()?);
    let added = after.tiles.iter().find(|t| t.id == own).is_some_and(|t| t.click == [click.clone()] && t.name == name);
    (added && after.tiles.len() == before.tiles.len() + 1 && before.tiles.iter().all(|t| after.tiles.contains(t))).then_some((new, own))
}

/// What is in the file when Smooth makes it.
pub fn template() -> &'static str {
    if crate::i18n::language_code() == "vi" {
        include_str!("tiles/vi.toml")
    } else {
        include_str!("tiles/en.toml")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::slice::from_ref;

    fn one(text: &str) -> Tile {
        let b = parse(text).unwrap();
        assert_eq!((b.tiles.len(), &b.wrong[..]), (1, &[][..]));
        b.tiles[0].clone()
    }

    #[test]
    fn everything_a_tile_can_have() {
        // Notepad puts a mark in front.
        let t = one("\u{feff}[gold]\nname = \"Giá vàng\"\nicon = 'C:\\icons\\gold.png'\ntext = \"…\"\nrun = 'C:\\s\\gold.ps1'\nevery = 300\ntimeout = 20\nclick = ['a.exe', '-x']\n");
        assert_eq!((t.id.name().as_str(), t.name.as_str(), t.text.as_str()), ("gold", "Giá vàng", "…"));
        assert!(is_picture(&t.icon));
        assert_eq!((t.run, t.click), (vec!["C:\\s\\gold.ps1".to_string()], vec!["a.exe".to_string(), "-x".into()]));
        assert_eq!((t.every.as_secs(), t.timeout.as_secs()), (300, 20));
    }
    #[test]
    fn what_is_left_out() {
        let t = one("[a-1]");
        assert_eq!((t.name.as_str(), t.every.as_secs(), t.timeout.as_secs()), ("a-1", 60, 10));
        assert!(t.run.is_empty() && t.click.is_empty() && !is_picture(&t.icon));
    }
    #[test]
    fn times_have_limits() {
        let t = one("[a]\nevery = 1\ntimeout = 0");
        assert_eq!((t.every.as_secs(), t.timeout.as_secs()), (5, 1));
        assert_eq!(one("[a]\ntimeout = 999").timeout.as_secs(), 60);
        assert_eq!(parse("[a]\nevery = -5").unwrap().wrong, [Wrong::Value("a".into(), "every".into())]);
    }
    #[test]
    fn one_bad_tile_costs_one_tile() {
        let b = parse("loose = 1\n[good]\nevry = 5\n[bad]\nrun = 5\n[empty]\nrun = []\n[\"Not Good\"]\ntext = 'x'\n").unwrap();
        assert_eq!(b.tiles.iter().map(|t| t.id.name()).collect::<Vec<_>>(), ["good"]);
        for w in [
            Wrong::Name("loose".into()),
            Wrong::Unknown("good".into(), "evry".into()),
            Wrong::Value("bad".into(), "run".into()),
            Wrong::Value("empty".into(), "run".into()),
            Wrong::Name("Not Good".into()),
        ] {
            assert!(b.wrong.contains(&w), "{w:?}");
        }
        assert!(parse("[a]\ntext = \"x\n").unwrap_err().starts_with("2: "));
    }
    #[test]
    fn the_first_line_is_the_text() {
        assert_eq!(said("\u{feff}\r\n  84,2 tr \r\nMua 84,0\r\n\r\nBán 84,4\r\n"), ("84,2 tr".into(), "Mua 84,0\n\nBán 84,4".into()));
        assert_eq!(said(""), (String::new(), String::new()));
        assert_eq!(said("a\tb\u{1b}[31m").0, "a b [31m");
        assert_eq!(said(&"ă".repeat(5000)).0.chars().count(), LINE);
    }
    #[test]
    fn when_a_script_runs() {
        let (t, now) = (one("[a]\nrun = 'x'\nevery = 10"), Instant::now());
        let mut l = Live::default();
        assert_eq!(wait(&t, &l, now), Some(Duration::ZERO));
        l.at = Some(now);
        assert_eq!(wait(&t, &l, now + Duration::from_secs(4)), Some(Duration::from_secs(6)));
        // The bar was away for long.
        assert_eq!(wait(&t, &l, now + Duration::from_secs(400)), Some(Duration::ZERO));
        l.running = true;
        assert_eq!(wait(&t, &l, now + Duration::from_secs(400)), None);
        assert_eq!(wait(&one("[a]\ntext = 'x'"), &Live::default(), now), None);
    }
    #[test]
    fn an_answer_to_an_old_question_is_not_shown() {
        let (old, new) = (one("[a]\nrun = 'x'"), one("[a]\nrun = 'y'"));
        let (id, now) = (old.id, Instant::now());
        let mut live = HashMap::from([(id, Live { text: Some("1".into()), running: true, at: Some(now), ..Default::default() })]);
        renew(from_ref(&old), from_ref(&new), &mut live);
        assert_eq!(live[&id], Live { running: true, ..Default::default() });
        assert_eq!(wait(&new, &live[&id], now), None);
        answer(&old, from_ref(&new), &mut live, Ok("old".into()));
        assert_eq!(live[&id].text, None);
        assert_eq!(wait(&new, &live[&id], now), Some(Duration::ZERO));
        // A new name is not a new question.
        live.insert(id, Live { text: Some("1".into()), ..Default::default() });
        renew(from_ref(&new), &[Tile { name: "n".into(), ..new.clone() }], &mut live);
        assert_eq!(live[&id].text.as_deref(), Some("1"));
        // What failed keeps what it said before.
        answer(&new, from_ref(&new), &mut live, Err("no".into()));
        assert_eq!((live[&id].text.as_deref(), live[&id].wrong.as_deref()), (Some("1"), Some("no")));
        renew(from_ref(&new), &[], &mut live);
        assert!(live.is_empty());
    }
    #[test]
    fn what_a_shortcut_can_open() {
        let (web, path) = (|s: &str| Some(Target::Address(s.into())), |s: &str| Some(Target::Path(s.into())));
        for (typed, to) in [
            (" https://github.com/a?b=c ", web("https://github.com/a?b=c")),
            ("github.com", web("https://github.com")),
            ("vnexpress.net/tin", web("https://vnexpress.net/tin")),
            ("tuoitre.vn", web("https://tuoitre.vn")),
            ("www.example.museum", web("https://www.example.museum")),
            ("localhost:3000/x", web("http://localhost:3000/x")),
            ("github.com:8080", web("https://github.com:8080")),
            ("ms-settings:network-wifi", web("ms-settings:network-wifi")),
            ("mailto:a@b.vn", web("mailto:a@b.vn")),
            ("\"C:\\My Files\\a b.pdf\"", path("C:\\My Files\\a b.pdf")),
            ("D:", path("D:")),
            ("\\\\nas\\share", path("\\\\nas\\share")),
        ] {
            assert_eq!(target(typed), to, "{typed}");
        }
        for typed in ["", "  ", "notepad", "report.pdf", "https://", "hello world", "a\nb.vn", "me@b.vn", ".vn"] {
            assert_eq!(target(typed), None, "{typed}");
        }
    }
    #[test]
    fn a_shortcut_goes_to_the_end_and_changes_nothing_else() {
        let mine = "\u{feff}# mine\r\n[github-com]\r\nevry = 5   # odd\r\ntext = 'x'";
        let (new, id) = with_shortcut(mine, "", &target("https://www.github.com/a").unwrap()).unwrap();
        assert!(new.starts_with(mine) && !new.replace("\r\n", "").contains('\n'));
        assert_eq!(id.name(), "github-com-2");
        let b = parse(&new).unwrap();
        let t = b.tiles.iter().find(|t| t.id == id).unwrap();
        assert_eq!((t.name.as_str(), t.icon.as_str(), &t.click[..]), ("github.com", "🌐", &["https://www.github.com/a".to_string()][..]));

        let odd = Target::Path("C:\\It's \"new\"\\Zażółć.exe".into());
        let (new, id) = with_shortcut(&new, "  Dự án: số 1 ", &odd).unwrap();
        assert_eq!(id.name(), "du-an-so-1");
        let b = parse(&new).unwrap();
        let t = b.tiles.iter().find(|t| t.id == id).unwrap();
        assert!(is_picture(&t.icon) && t.click == [t.icon.clone()] && t.name == "Dự án: số 1");

        for (to, name, id) in [("C:\\", "C:", "c"), ("C:\\Apps\\Code.EXE", "Code", "code"), ("C:\\a\\b.pdf", "b.pdf", "b-pdf"), ("ms-settings:about", "ms-settings", "ms-settings")] {
            let (new, own) = with_shortcut("", "", &target(to).unwrap()).unwrap();
            assert_eq!((parse(&new).unwrap().tiles[0].name.as_str(), own.name().as_str()), (name, id));
        }
        assert_eq!(with_shortcut("", "日本", &odd).unwrap().1.name(), "shortcut");
        // Inside a text that is not closed it would be lost.
        assert_eq!(with_shortcut("[a]\ntext = \"\"\"", "", &odd), None);
        assert!(with_shortcut(include_str!("tiles/vi.toml"), "", &odd).is_some());
    }
    #[test]
    fn a_new_file_has_only_remarks_but_its_examples_work() {
        for t in [include_str!("tiles/en.toml"), include_str!("tiles/vi.toml")] {
            assert_eq!(parse(t), Ok(Book::default()));
            // Examples are marked with `#` and no space, words with `# `.
            let examples: String = t.lines().filter_map(|l| l.strip_prefix('#').filter(|l| !l.starts_with(' '))).map(|l| format!("{l}\n")).collect();
            let b = parse(&examples).unwrap();
            assert_eq!((b.tiles.len(), b.wrong.len()), (3, 0));
        }
    }
}
