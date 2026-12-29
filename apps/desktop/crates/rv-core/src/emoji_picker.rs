use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::emoji;

pub const TABS: [&str; 10] =
    ["recent", "server", "people", "nature", "food", "activity", "travel", "objects", "symbols", "flags"];
const RECENT_LIMIT: usize = 16;
pub const HANDS: [&str; 6] = ["👋", "👋🏻", "👋🏼", "👋🏽", "👋🏾", "👋🏿"];

#[derive(Clone, Debug)]
pub enum Pick {
    Standard(&'static str, &'static str),
    Custom(String),
}

impl Pick {
    pub fn text(&self) -> String {
        match self {
            Pick::Standard(_, glyph) => (*glyph).to_owned(),
            Pick::Custom(code) => format!(":{code}: "),
        }
    }

    pub fn code(&self) -> &str {
        match self {
            Pick::Standard(code, _) => code,
            Pick::Custom(code) => code,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Preferences {
    #[serde(skip)]
    path: Option<PathBuf>,
    tone: usize,
    recent: Vec<(bool, String)>,
}

pub struct Section {
    pub name: &'static str,
    pub cells: Vec<Pick>,
}

static KEYWORDS: LazyLock<BTreeMap<&str, &str>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../mobile/assets/emoji-keywords.json")).expect("emoji keywords")
});

fn matches(query: &str) -> Vec<&'static str> {
    let folded = query
        .replace(['é', 'è', 'ê', 'ë'], "e")
        .replace(['à', 'â'], "a")
        .replace(['ï', 'î'], "i")
        .replace(['ô', 'ö'], "o")
        .replace(['ù', 'û', 'ü'], "u")
        .replace('ç', "c")
        .replace('œ', "oe");
    let mut codes: Vec<_> = emoji::complete(query, 180).into_iter().map(|(code, _)| code).collect();
    if let Some(code) = emoji::shortcode(query) {
        codes.insert(0, code);
    }
    if folded.chars().count() > 1 {
        codes.extend(KEYWORDS.iter().filter_map(|(&code, words)| {
            folded.split_whitespace().all(|q| words.split_whitespace().any(|w| w.starts_with(q))).then_some(code)
        }));
    }
    codes
}

impl Preferences {
    pub fn open(dir: &Path, account: &str) -> Self {
        if account.is_empty() {
            return Self::default();
        }
        let digest: String = Sha256::digest(account.as_bytes()).iter().map(|n| format!("{n:02x}")).collect();
        let file = dir.join("emoji-picker").join(digest);
        let mut prefs = Self { path: Some(file), ..Default::default() };
        prefs.reload();
        prefs
    }

    fn reload(&mut self) {
        if let Some(file) = &self.path
            && let Ok(data) = std::fs::read(file)
            && let Ok(saved) = serde_json::from_slice::<Self>(&data)
        {
            self.tone = saved.tone.min(HANDS.len() - 1);
            self.recent = saved.recent;
            self.recent.truncate(RECENT_LIMIT);
        }
    }

    fn save(&self) {
        if let Some(file) = &self.path
            && let Some(parent) = file.parent()
            && let Ok(data) = serde_json::to_vec(self)
        {
            let tmp = file.with_extension(format!("tmp-{}-{:016x}", std::process::id(), fastrand::u64(..)));
            if std::fs::create_dir_all(parent)
                .and_then(|_| std::fs::write(&tmp, data))
                .and_then(|_| std::fs::rename(&tmp, file))
                .is_err()
            {
                let _ = std::fs::remove_file(tmp);
            }
        }
    }

    pub fn tone(&self) -> usize {
        self.tone
    }
    pub fn set_tone(&mut self, tone: usize) {
        if tone < HANDS.len() {
            self.reload();
            self.tone = tone;
            self.save();
        }
    }

    pub fn record(&mut self, custom: bool, code: &str) {
        self.reload();
        let entry = (custom, code.trim_matches(':').to_owned());
        self.recent.retain(|pair| pair != &entry);
        self.recent.insert(0, entry);
        self.recent.truncate(RECENT_LIMIT);
        self.save();
    }

    pub fn sections(&self, tab: &str, query: &str, custom: &[String], allowed: impl Fn(&str) -> bool) -> Vec<Section> {
        let query = query.trim().trim_matches(':').to_lowercase();
        let standard = |code: &str| {
            let base = emoji::unicode(code)?;
            let toned = (self.tone > 0).then(|| emoji::unicode(&format!("{code}_tone{}", self.tone))).flatten();
            let glyph = toned.unwrap_or(base);
            let canonical = emoji::shortcode(glyph)?;
            if allowed(canonical) {
                Some(Pick::Standard(canonical, glyph))
            } else {
                let plain = emoji::shortcode(base)?;
                allowed(plain).then_some(Pick::Standard(plain, base))
            }
        };
        let mut sections = Vec::new();
        let mut group = |name, mut cells: Vec<Pick>| {
            let mut seen = HashSet::new();
            cells.retain(|p| seen.insert(p.code().to_owned()));
            if !cells.is_empty() {
                sections.push(Section { name, cells })
            }
        };
        if !query.is_empty() {
            let mut own: Vec<_> =
                custom.iter().filter(|s| s.to_lowercase().contains(&query)).cloned().map(Pick::Custom).collect();
            own.sort_by_key(|x| !x.code().eq_ignore_ascii_case(&query));
            group("server", own);
            group("results", matches(&query).iter().filter_map(|code| standard(code)).take(180).collect());
        } else {
            if tab == "recent" {
                group(
                    "recent",
                    self.recent
                        .iter()
                        .filter_map(|(is_custom, code)| {
                            if *is_custom {
                                custom.contains(code).then(|| Pick::Custom(code.clone()))
                            } else {
                                standard(code)
                            }
                        })
                        .collect(),
                );
            }
            if matches!(tab, "recent" | "server") {
                let count = if tab == "recent" { 8 } else { custom.len() };
                group("server", custom.iter().take(count).cloned().map(Pick::Custom).collect());
            }
            let name = if tab == "recent" { "people" } else { tab };
            if let Some(&category) = emoji::CATEGORIES.iter().find(|c| **c == name) {
                group(category, emoji::category(category).iter().filter_map(|code| standard(code)).collect());
            }
        }
        sections
    }
}
