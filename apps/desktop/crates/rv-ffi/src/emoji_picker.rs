use std::sync::{Arc, Mutex};

use rv_core::emoji_picker::{Pick, Preferences};

use crate::Client;

#[derive(uniffi::Record)]
pub struct PickerItem {
    pub code: String,
    pub glyph: String,
    pub custom: bool,
}

#[derive(uniffi::Record)]
pub struct PickerSection {
    pub name: String,
    pub entries: Vec<PickerItem>,
}

#[derive(uniffi::Object)]
pub struct EmojiBrowser {
    prefs: Mutex<Preferences>,
}

#[uniffi::export]
impl Client {
    pub fn emoji_browser(&self, account: String) -> Arc<EmojiBrowser> {
        Arc::new(EmojiBrowser { prefs: Mutex::new(Preferences::open(&self.dirs.config, &account)) })
    }
}

#[uniffi::export]
impl EmojiBrowser {
    pub fn tone(&self) -> u32 {
        self.prefs.lock().unwrap().tone() as u32
    }

    pub fn set_tone(&self, tone: u32) {
        self.prefs.lock().unwrap().set_tone(tone as usize);
    }

    pub fn record(&self, custom: bool, code: String) {
        self.prefs.lock().unwrap().record(custom, &code);
    }

    pub fn sections(
        &self,
        tab: String,
        query: String,
        custom: Vec<String>,
        rocket_reactions: bool,
    ) -> Vec<PickerSection> {
        self.prefs
            .lock()
            .unwrap()
            .sections(&tab, &query, &custom, |code| !rocket_reactions || rv_core::emoji::rc_reaction(code).is_some())
            .into_iter()
            .map(|section| PickerSection {
                name: section.name.to_owned(),
                entries: section
                    .cells
                    .into_iter()
                    .map(|pick| PickerItem {
                        code: format!(":{}:", pick.code()),
                        glyph: pick.text(),
                        custom: matches!(pick, Pick::Custom(_)),
                    })
                    .collect(),
            })
            .collect()
    }
}
