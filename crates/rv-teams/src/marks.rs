//! Emphasis, quotes and blank lines of the markdown Teams' HTML becomes. The
//! converter writes them, and the characters of the text that markdown would
//! read as syntax, as noncharacters (U+FDD0 to U+FDEF, which no text may hold);
//! `settle` then writes the markdown both readers, the desktop's `parse` and
//! `@rocket.chat/message-parser`, show as Teams does.

pub(crate) const BOLD: usize = 0;
pub(crate) const ITALIC: usize = 1;
pub(crate) const STRIKE: usize = 2;
pub(crate) const CODE: usize = 3;

const MARKS: [(char, char, &str); 4] = [
    ('\u{FDD0}', '\u{FDD1}', "**"),
    ('\u{FDD2}', '\u{FDD3}', "_"),
    ('\u{FDD4}', '\u{FDD5}', "~~"),
    ('\u{FDD6}', '\u{FDD7}', "`"),
];

/// The characters a backslash keeps as text in both readers, and the backslash.
const LITERALS: [(char, char); 7] = [
    ('\u{FDD8}', '*'),
    ('\u{FDD9}', '_'),
    ('\u{FDDA}', '~'),
    ('\u{FDDB}', '`'),
    ('\u{FDDC}', '#'),
    ('\u{FDDD}', '.'),
    ('\u{FDDE}', '\\'),
];

/// A code block's fence, alone on its line.
pub(crate) const FENCE: char = '\u{FDDF}';
/// A blank line the author put there, alone on its line.
pub(crate) const BLANK: char = '\u{FDE0}';
pub(crate) const QUOTE_ON: char = '\u{FDE1}';
pub(crate) const QUOTE_OFF: char = '\u{FDE2}';

fn reserved(c: char) -> bool {
    ('\u{FDD0}'..='\u{FDEF}').contains(&c)
}

fn literal(c: char) -> Option<char> {
    LITERALS.iter().find(|(mark, _)| *mark == c).map(|(_, plain)| *plain)
}

pub(crate) fn mark(kind: usize, closing: bool) -> char {
    let (on, off, _) = MARKS[kind];
    if closing { off } else { on }
}

/// `text` as words of a message: what markdown would read as syntax set apart.
pub(crate) fn guard(text: &str) -> String {
    text.chars()
        .filter(|c| !reserved(*c))
        .map(|c| LITERALS.iter().find(|(_, plain)| *plain == c).map_or(c, |(mark, _)| *mark))
        .collect()
}

/// `text` kept as it is, for a code block.
pub(crate) fn verbatim(text: &str) -> String {
    text.chars().filter(|c| !reserved(*c)).collect()
}

/// The words alone, without emphasis.
pub(crate) fn plain(text: &str) -> String {
    text.chars().filter_map(|c| literal(c).or_else(|| (!reserved(c)).then_some(c))).collect()
}

/// The last character shown so far.
pub(crate) fn last_shown(text: &str) -> Option<char> {
    text.chars().rev().find_map(|c| literal(c).or_else(|| (!reserved(c)).then_some(c)))
}

/// Whether nothing is written yet on the current line past byte `from`, where
/// its list or heading marker ends.
pub(crate) fn fresh_line(text: &str, from: usize) -> bool {
    let line = text.rfind('\n').map_or(0, |at| at + 1).max(from.min(text.len()));
    text[line..].chars().all(|c| c.is_whitespace() || (reserved(c) && literal(c).is_none()))
}

/// Markdown whose backslash escapes stand as the characters they keep: what a
/// person reads, code apart.
pub fn unescape(text: &str) -> String {
    plain(&protect(text))
}

/// `text` with the characters its backslashes keep as text set apart, code
/// aside; `plain` gives them back.
pub(crate) fn protect(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut fenced = false;
    for line in text.split('\n') {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            out.push(line.to_owned());
        } else if fenced {
            out.push(line.to_owned());
        } else {
            out.push(protect_line(line));
        }
    }
    out.join("\n")
}

fn protect_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        if c == '\\'
            && let Some(kept) = after.chars().next()
            && let Some((mark, _)) = LITERALS[..6].iter().find(|(_, plain)| *plain == kept)
        {
            out.push(*mark);
            rest = &after[kept.len_utf8()..];
        } else if c == '`'
            && let Some(close) = after.find('`').filter(|at| *at > 0)
        {
            out.push_str(&rest[..close + 2]);
            rest = &after[close + 1..];
        } else {
            out.push(c);
            rest = after;
        }
    }
    out
}

type Marked = (char, [bool; 4]);

enum Line {
    Soft,
    Blank,
    Shown(String),
}

/// The markdown of what the converter wrote.
pub(crate) fn settle(text: &str) -> String {
    let mut lines: Vec<(usize, Line)> = Vec::new();
    let mut open = [0usize; 4];
    let mut depth = 0usize;
    let mut fenced = false;
    for raw in text.split('\n') {
        if raw.contains(FENCE) {
            fenced = !fenced;
            lines.push((depth, Line::Shown("```".to_owned())));
            continue;
        }
        if fenced {
            lines.push((depth, Line::Shown(raw.trim_end_matches('\r').to_owned())));
            continue;
        }
        let mut cells: Vec<Marked> = Vec::new();
        let mut in_code: Option<[bool; 4]> = None;
        let mut blank = false;
        for c in raw.chars() {
            if let Some(kind) = MARKS.iter().position(|(on, off, _)| c == *on || c == *off) {
                open[kind] = if c == MARKS[kind].0 { open[kind] + 1 } else { open[kind].saturating_sub(1) };
                in_code = (open[CODE] > 0).then(|| in_code.unwrap_or(open.map(|n| n > 0)));
                continue;
            }
            match c {
                QUOTE_ON => depth += 1,
                QUOTE_OFF => depth = depth.saturating_sub(1),
                BLANK => blank = true,
                c => cells.push((c, in_code.unwrap_or(open.map(|n| n > 0)))),
            }
        }
        while cells.last().is_some_and(|(c, _)| c.is_whitespace()) {
            cells.pop();
        }
        let line = match (cells.is_empty(), blank) {
            (true, true) => Line::Blank,
            (true, false) => Line::Soft,
            _ => Line::Shown(write(cells)),
        };
        lines.push((depth, line));
    }
    join(lines)
}

/// The lines together: the blank lines layout left are one at most, those the
/// author put there all stay, and a quote neither starts nor ends on one.
fn join(lines: Vec<(usize, Line)>) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut last: Option<usize> = None;
    let (mut soft, mut kept, mut shallow) = (false, 0, usize::MAX);
    for (depth, line) in lines {
        let prefix = |depth: usize, line: &str| format!("{}{line}", "> ".repeat(depth)).trim_end().to_owned();
        match line {
            Line::Soft => (soft, shallow) = (true, shallow.min(depth)),
            Line::Blank => (kept, shallow) = (kept + 1, shallow.min(depth)),
            Line::Shown(line) => {
                if let Some(last) = last {
                    let blank = prefix(shallow.min(depth).min(last), "");
                    out.extend(vec![blank; if kept > 0 { kept } else { usize::from(soft) }]);
                }
                out.push(if depth == 0 { line } else { prefix(depth, &line) });
                (last, soft, kept, shallow) = (Some(depth), false, 0, usize::MAX);
            }
        }
    }
    out.join("\n")
}

/// Where a line's text starts past its indentation and its list or heading
/// marker, and whether it is a heading.
fn marker(cells: &[Marked]) -> (usize, bool) {
    let at = |i: usize| cells.get(i).map(|(c, _)| *c);
    let indent = cells.iter().take_while(|(c, _)| c.is_whitespace()).count();
    let run = |test: fn(char) -> bool| cells[indent..].iter().take_while(|(c, _)| test(*c)).count();
    let digits = run(|c| c.is_ascii_digit());
    let hashes = run(|c| c == '#');
    if hashes > 0 && at(indent + hashes) == Some(' ') {
        (indent + hashes + 1, true)
    } else if at(indent) == Some('-') && at(indent + 1) == Some(' ') {
        (indent + 2, false)
    } else if digits > 0 && at(indent + digits) == Some('.') && at(indent + digits + 1) == Some(' ') {
        (indent + digits + 2, false)
    } else {
        (indent, false)
    }
}

/// One line's text with its emphasis: each mark hugs its words and is dropped
/// where the readers would show it raw (inside a word, around what it would
/// itself be read from), and a character of the text is escaped only where
/// they would take it for syntax.
fn write(mut cells: Vec<Marked>) -> String {
    let (start, heading) = marker(&cells);
    for (i, (_, on)) in cells.iter_mut().enumerate() {
        if heading || i < start {
            *on = [false; 4];
        }
    }
    let shown = |i: usize, cells: &[Marked]| cells.get(i).map(|(c, _)| literal(*c).unwrap_or(*c));
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    shrink(&mut cells, CODE, |cells, from, to| !cells[from..to].iter().any(|(c, _)| literal(*c) == Some('`')));
    let escapes = if heading { vec![false; cells.len()] } else { escaped(&cells, start) };
    for kind in [BOLD, ITALIC, STRIKE] {
        shrink(&mut cells, kind, |cells, from, to| {
            let mut inside = (from..to).filter(|&i| !cells[i].1[CODE]);
            if inside.any(|i| escapes[i] || literal(cells[i].0) == Some(MARKS[kind].2.chars().next().unwrap_or(' '))) {
                return false;
            }
            if kind != ITALIC {
                return true;
            }
            let last_word = (from..to).rev().take_while(|&i| !cells[i].0.is_whitespace()).last();
            let after = shown(to, cells);
            !word(from.checked_sub(1).and_then(|i| shown(i, cells)))
                && !word(after)
                && after != Some('@')
                && last_word.and_then(|i| shown(i, cells)) != Some('@')
        });
    }
    let mut out = String::new();
    let mut open: Vec<usize> = Vec::new();
    for i in 0..=cells.len() {
        let on = cells.get(i).map_or([false; 4], |(_, on)| *on);
        while open.iter().any(|kind| !on[*kind]) {
            out.push_str(open.pop().map_or("", |kind| MARKS[kind].2));
        }
        let Some((c, _)) = cells.get(i) else { break };
        let mut opening: Vec<usize> =
            (0..4).filter(|kind| on[*kind] && !open.contains(kind) && !c.is_whitespace()).collect();
        opening.sort_by_key(|kind| std::cmp::Reverse(cells[i..].iter().take_while(|(_, on)| on[*kind]).count()));
        for kind in opening {
            out.push_str(MARKS[kind].2);
            open.push(kind);
        }
        if escapes[i] && !on[CODE] {
            out.push('\\');
        }
        out.push(literal(*c).unwrap_or(*c));
    }
    out
}

/// Tightens each run of `kind` to its words, and drops the runs without any or
/// that `keeps` refuses.
fn shrink(cells: &mut [Marked], kind: usize, keeps: impl Fn(&[Marked], usize, usize) -> bool) {
    let mut at = 0;
    while at < cells.len() {
        if !cells[at].1[kind] {
            at += 1;
            continue;
        }
        let end = at + cells[at..].iter().take_while(|(_, on)| on[kind]).count();
        let blank = |i: &usize| !cells[*i].0.is_whitespace();
        let from = (at..end).find(blank).unwrap_or(end);
        let to = (at..end).rev().find(blank).map_or(from, |i| i + 1);
        let kept = from < to && keeps(cells, from, to);
        for (i, (_, on)) in cells[at..end].iter_mut().enumerate() {
            on[kind] = kept && (from..to).contains(&(at + i));
        }
        at = end;
    }
}

/// The characters of the line that would be read as syntax.
fn escaped(cells: &[Marked], start: usize) -> Vec<bool> {
    let text = |i: usize| cells.get(i).filter(|(_, on)| !on[CODE]).and_then(|(c, _)| literal(*c));
    let shown = |i: usize| cells.get(i).map(|(c, _)| literal(*c).unwrap_or(*c));
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let solid = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
    let before = |i: usize| i.checked_sub(1).and_then(shown);
    let in_link: Vec<bool> = {
        let line: Vec<char> = (0..cells.len()).filter_map(shown).collect();
        let mut out = vec![false; line.len()];
        let mut from = 0;
        for word in line.split(|c| c.is_whitespace()) {
            let words: String = word.iter().collect();
            if let Some(at) = words.find("://") {
                let at = words[..at].chars().count();
                out[from + at..from + word.len()].fill(true);
            }
            from += word.len() + 1;
        }
        out
    };
    let many = |c: char, kind: usize| {
        (0..cells.len()).filter(|&i| text(i) == Some(c)).count() > 1 || cells.iter().any(|(_, on)| on[kind])
    };
    let (stars, waves, ticks) = (many('*', BOLD), many('~', STRIKE), many('`', CODE));
    let opener = (0..cells.len()).find(|&i| text(i) == Some('_') && !word(before(i)) && solid(shown(i + 1)));
    let closer = (0..cells.len()).rev().find(|&i| text(i) == Some('_') && !word(shown(i + 1)) && solid(before(i)));
    let slants =
        cells.iter().any(|(_, on)| on[ITALIC]) || matches!((opener, closer), (Some(from), Some(to)) if from < to);
    let hashes = (start..cells.len()).take_while(|&i| text(i) == Some('#')).count();
    let digits = (start..cells.len()).take_while(|&i| shown(i).is_some_and(|c| c.is_ascii_digit())).count();
    (0..cells.len())
        .map(|i| {
            let Some(c) = text(i).filter(|_| !in_link[i]) else { return false };
            if c != '\\' && i > 0 && text(i - 1) == Some('\\') {
                return true;
            }
            match c {
                '*' => stars || (i == start && shown(i + 1) == Some(' ')),
                '~' => waves,
                '`' => ticks,
                '_' => slants && !(word(before(i)) && word(shown(i + 1))),
                '#' => i == start && hashes <= 6 && shown(start + hashes) == Some(' '),
                '.' => digits > 0 && i == start + digits && shown(i + 1) == Some(' '),
                _ => false,
            }
        })
        .collect()
}
