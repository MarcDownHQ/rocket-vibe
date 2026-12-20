use crate::{Chat, Client, accounts::entry, model::RvError, native::NativeChat};
use rv_core::translation::{self, Settings};
use std::collections::HashMap;

#[derive(uniffi::Record)]
pub struct PersonalAction {
    pub prompt: bool,
    pub endpoint: String,
    pub key: String,
    pub model: String,
    pub instruction: String,
    pub rules: HashMap<String, String>,
}
impl From<PersonalAction> for translation::CustomAction {
    fn from(a: PersonalAction) -> Self {
        Self {
            prompt: a.prompt,
            endpoint: a.endpoint,
            model: a.model,
            key: a.key,
            instruction: a.instruction,
            rules: a.rules.into_iter().collect(),
        }
    }
}
impl From<translation::CustomAction> for PersonalAction {
    fn from(a: translation::CustomAction) -> Self {
        Self {
            prompt: a.prompt,
            endpoint: a.endpoint,
            model: a.model,
            key: a.key,
            instruction: a.instruction,
            rules: a.rules.into_iter().collect(),
        }
    }
}
#[derive(uniffi::Record)]
pub struct TranslationSettings {
    pub actions: HashMap<String, PersonalAction>,
    pub provider: String,
    pub target: String,
    pub endpoint: String,
    pub key: String,
    pub model: String,
    pub rules: HashMap<String, String>,
}
impl From<TranslationSettings> for Settings {
    fn from(p: TranslationSettings) -> Self {
        Self {
            provider: p.provider,
            target: p.target,
            endpoint: p.endpoint,
            model: p.model,
            key: p.key,
            rules: p.rules.into_iter().collect(),
            actions: p.actions.into_iter().map(|(name, a)| (name, a.into())).collect(),
        }
    }
}
#[derive(uniffi::Record)]
pub struct TranslatedMessage {
    pub text: String,
    pub source: String,
    pub target: String,
}

#[uniffi::export]
impl Chat {
    pub fn translation_owner(&self) -> String {
        translation::account(&self.session.info)
    }
}
#[uniffi::export]
impl NativeChat {
    pub fn translation_owner(&self) -> String {
        translation::account(&self.session.info)
    }
}
fn item(owner: &str) -> Option<keyring::Entry> {
    let digest = owner.strip_prefix("translation-")?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    entry(owner).ok()
}
#[uniffi::export]
pub fn translation_preferences(owner: String) -> TranslationSettings {
    let p: Settings = item(&owner)
        .and_then(|k| k.get_password().ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .filter(Settings::valid)
        .unwrap_or_default();
    TranslationSettings {
        provider: p.provider,
        target: p.target,
        endpoint: p.endpoint,
        model: p.model,
        key: p.key,
        rules: p.rules.into_iter().collect(),
        actions: p.actions.into_iter().map(|(name, a)| (name, a.into())).collect(),
    }
}
#[uniffi::export]
pub fn save_translation_preferences(owner: String, preferences: TranslationSettings) -> bool {
    let p = Settings::from(preferences);
    if !p.valid() {
        return false;
    }
    let Ok(s) = serde_json::to_string(&p) else {
        return false;
    };
    item(&owner).is_some_and(|k| k.set_password(&s).is_ok())
}
#[uniffi::export]
impl Client {
    pub async fn run_personal_action(
        &self,
        action: PersonalAction,
        text: String,
        automatic_room: Option<String>,
    ) -> Option<String> {
        crate::on_tokio(
            async move { translation::CustomAction::from(action).run(&text, automatic_room.as_deref()).await },
        )
        .await
    }
    pub async fn translate_message(
        &self,
        preferences: TranslationSettings,
        text: String,
        automatic_room: Option<String>,
    ) -> Result<TranslatedMessage, RvError> {
        let p = Settings::from(preferences);
        if automatic_room.is_some_and(|room| !p.rules.contains_key(&room)) {
            return Err(RvError::local(rv_core::i18n::t("tr.failed")));
        }
        let allow = p.provider == "experimental" && self.experimental_providers();
        let v = crate::on_tokio(async move { p.translate(&text, allow).await })
            .await
            .ok_or_else(|| RvError::local(rv_core::i18n::t("tr.failed")))?;
        Ok(TranslatedMessage { text: v.text, source: v.source, target: v.target })
    }
}
