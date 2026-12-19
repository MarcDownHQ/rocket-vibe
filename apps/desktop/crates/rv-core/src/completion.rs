//! `@mention` and `:emoji` completion in the composer: what is being typed
//! at the cursor, and what to offer for it.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Mention,
    Emoji,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub trigger: Trigger,
    /// Char offset of the trigger character in the text.
    pub start: usize,
    pub prefix: String,
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || "._+-".contains(c)
}

/// The completion under way when the text before the cursor ends with
/// `@pre` or `:pre`, the trigger opening a word. `:` needs a letter first:
/// `10:30` or a lone `:` is not an emoji being typed.
pub fn query(before_cursor: &str) -> Option<Query> {
    let chars: Vec<char> = before_cursor.chars().collect();
    let mut i = chars.len();
    while i > 0 && word_char(chars[i - 1]) {
        i -= 1;
    }
    if i < chars.len() && i > 0 && chars[i - 1] == ' ' {
        while i > 0 && chars[i - 1] == ' ' {
            let end = i - 1;
            i = end;
            while i > 0 && word_char(chars[i - 1]) {
                i -= 1
            }
            if i == end {
                return None;
            }
        }
        if i == 0 || chars[i - 1] != '@' {
            return None;
        }
    }
    let trigger = match chars.get(i.checked_sub(1)?)? {
        '@' => Trigger::Mention,
        ':' => Trigger::Emoji,
        _ => return None,
    };
    let start = i - 1;
    if start > 0 && !chars[start - 1].is_whitespace() {
        return None;
    }
    let prefix: String = chars[i..].iter().collect();
    if trigger == Trigger::Emoji && prefix.is_empty() {
        return None;
    }
    Some(Query { trigger, start, prefix })
}

/// Someone `@` can offer: what the composer inserts, and the name shown
/// beside it when the server sets one apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub username: String,
    pub name: Option<String>,
}

impl Person {
    pub fn named(username: impl Into<String>, name: Option<String>) -> Self {
        Person { username: username.into(), name: name.filter(|n| !n.trim().is_empty()) }
    }
}

fn folded(text: &str) -> String {
    text.to_lowercase().chars().map(crate::native::workflows::fold).collect()
}

/// How well `person` answers `prefix`, accents and case aside: 0 when the
/// username starts with it, 1 when the name or one of its words does.
pub fn rank(prefix: &str, person: &Person) -> Option<u8> {
    let prefix = folded(prefix);
    if folded(&person.username).starts_with(&prefix) {
        return Some(0);
    }
    let word_start = |text: &str| {
        let text = folded(text);
        text.starts_with(&prefix)
            || text.split(|c: char| !c.is_alphanumeric()).any(|word| !word.is_empty() && word.starts_with(&prefix))
    };
    (word_start(&person.username) || person.name.as_deref().is_some_and(word_start)).then_some(1)
}

/// Whole-room mentions, in the order the server's own composer offers them.
#[derive(Debug, Clone, Copy, Default)]
pub struct Specials<'a> {
    pub names: &'a [&'a str],
    /// Before the people (Teams' "Everyone"), not after them.
    pub first: bool,
}

/// The people offered after `@prefix`: the room's recent authors, then those
/// the server found, without me nor anyone twice, better matches first, and
/// the server's special mentions. A bare `@` offers everyone.
pub fn offered(
    prefix: &str,
    local: &[Person],
    found: &[Person],
    me: &str,
    specials: Specials,
    limit: usize,
) -> Vec<Person> {
    let mut seen = std::collections::HashSet::new();
    let mut people: Vec<(u8, Person)> = local
        .iter()
        .chain(found)
        .filter(|p| p.username != me && seen.insert(folded(&p.username)))
        .filter_map(|p| Some((rank(prefix, p)?, p.clone())))
        .collect();
    people.sort_by_key(|(rank, _)| *rank);
    let whole: Vec<Person> = specials
        .names
        .iter()
        .filter(|s| seen.insert(folded(s)) && folded(s).starts_with(&folded(prefix)))
        .map(|s| Person::named(*s, None))
        .collect();
    let people = people.into_iter().map(|(_, p)| p);
    let mut out: Vec<Person> =
        if specials.first { whole.into_iter().chain(people).collect() } else { people.chain(whole).collect() };
    out.truncate(limit);
    out
}

/// Recent authors and `specials`; a case-insensitive prefix on the username.
pub fn mentions(prefix: &str, recent: &[String], me: &str, specials: Specials, limit: usize) -> Vec<String> {
    let local: Vec<Person> = recent.iter().map(|n| Person::named(n.as_str(), None)).collect();
    offered(prefix, &local, &[], me, specials, limit).into_iter().map(|p| p.username).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_the_word_being_typed() {
        assert_eq!(query("hi @bo"), Some(Query { trigger: Trigger::Mention, start: 3, prefix: "bo".into() }));
        assert_eq!(query("@"), Some(Query { trigger: Trigger::Mention, start: 0, prefix: String::new() }));
        assert_eq!(query("so :smi"), Some(Query { trigger: Trigger::Emoji, start: 3, prefix: "smi".into() }));
        assert_eq!(query("at 10:30"), None);
        assert_eq!(query("mail@example"), None);
        assert_eq!(query("done :"), None);
        assert_eq!(query("@bob "), None);
        assert_eq!(query("é @jé"), Some(Query { trigger: Trigger::Mention, start: 2, prefix: "jé".into() }));
    }

    #[test]
    fn compound_names_keep_the_start_of_the_mention() {
        let q = query("😃 @Ada de Lo").unwrap();
        assert_eq!(q.start, 2);
        assert_eq!(q.prefix, "Ada de Lo");
        assert_eq!(mentions(&q.prefix, &["Ada de Lovelace".into()], "me", Specials::default(), 8), ["Ada de Lovelace"]);
        assert_eq!(query("mail@example de Lo"), None);
        assert_eq!(query("😃 :wave text"), None);
    }

    #[test]
    fn mention_candidates() {
        let recent = vec!["bob".to_owned(), "alice".to_owned(), "Bernard".to_owned(), "bob".to_owned()];
        let rc = Specials { names: &["all", "here"], first: false };
        assert_eq!(mentions("b", &recent, "alice", rc, 10), ["bob", "Bernard"]);
        assert_eq!(mentions("", &recent, "alice", rc, 10), ["bob", "Bernard", "all", "here"]);
        assert_eq!(mentions("h", &recent, "alice", rc, 10), ["here"]);
        assert_eq!(mentions("", &recent, "alice", rc, 2).len(), 2);
        assert_eq!(
            mentions("", &recent, "alice", Specials { names: &["channel"], first: false }, 10),
            ["bob", "Bernard", "channel"]
        );
        assert_eq!(
            mentions("", &recent, "alice", Specials { names: &["Everyone"], first: true }, 10),
            ["Everyone", "bob", "Bernard"]
        );
    }

    #[test]
    fn people_the_server_found_join_the_recent_authors() {
        let local = vec![Person::named("bob", None)];
        let found = vec![
            Person::named("chris.r", Some("Christophe Rémy".into())),
            Person::named("BOB", Some("Bob again".into())),
            Person::named("me", Some("Me".into())),
            Person::named("ann", Some("Anne Chrétien".into())),
        ];
        let names = |prefix: &str| -> Vec<String> {
            offered(prefix, &local, &found, "me", Specials { names: &["all"], first: false }, 8)
                .into_iter()
                .map(|p| p.username)
                .collect()
        };
        assert_eq!(names("chri"), ["chris.r"]);
        assert_eq!(names("CHRÉ"), ["ann"]);
        assert_eq!(names("chr"), ["chris.r", "ann"]);
        assert_eq!(names("remy"), ["chris.r"]);
        assert_eq!(names(""), ["bob", "chris.r", "ann", "all"]);
        assert_eq!(names("Everyone"), Vec::<String>::new());
    }
}
