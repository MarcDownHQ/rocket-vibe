//! Notifications whose actions outlive the app: the XDG portal's (version 2,
//! with a reply field) and GNOME Shell's. Both name an action of the app and
//! its target, which `instance::bus` hears, started again if need be.

use std::collections::{HashMap, HashSet};

use rv_desktop::{APP_ID, i18n::t};
use zbus::proxy::MethodFlags;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, Proxy};

/// What such a notification says, under its room's key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub key: String,
    pub message: String,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    Portal,
    Gnome,
}

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_INTERFACE: &str = "org.freedesktop.portal.Notification";
pub const GNOME: &str = "org.gtk.Notifications";
const GNOME_PATH: &str = "/org/gtk/Notifications";

/// Whether the portal takes a reply typed in the notification.
pub async fn supports_reply(bus: &Connection) -> bool {
    let properties = bus
        .call_method(Some(PORTAL), PORTAL_PATH, Some("org.freedesktop.DBus.Properties"), "GetAll", &PORTAL_INTERFACE)
        .await;
    properties
        .ok()
        .and_then(|answer| answer.body().deserialize::<HashMap<String, OwnedValue>>().ok())
        .is_some_and(|properties| advertised_reply(&properties))
}

fn advertised_reply(properties: &HashMap<String, OwnedValue>) -> bool {
    let version = properties.get("version").and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
    let options = properties.get("SupportedOptions").and_then(|v| v.try_clone().ok());
    let options = options.and_then(|v| HashMap::<String, OwnedValue>::try_from(v).ok()).unwrap_or_default();
    let purposes = options.get("button-purpose").and_then(|v| v.try_clone().ok());
    let purposes = purposes.and_then(|v| Vec::<String>::try_from(v).ok()).unwrap_or_default();
    version >= 2 && purposes.iter().any(|purpose| purpose == "im.reply-with-text")
}

fn payload(card: &Card, shell: Shell) -> HashMap<&'static str, Value<'_>> {
    let target = || Value::from((card.key.as_str(), card.message.as_str()));
    let mut button = HashMap::from([("label", Value::from(t("notify.reply"))), ("target", target())]);
    let mut payload = HashMap::from([
        ("title", Value::from(card.title.as_str())),
        ("body", Value::from(card.body.as_str())),
        ("default-action", Value::from("app.open-message")),
        ("default-action-target", target()),
    ]);
    match shell {
        Shell::Portal => {
            button.insert("action", Value::from("app.reply-native-notification"));
            button.insert("purpose", Value::from("im.reply-with-text"));
            payload.insert("category", Value::from("im.received"));
            payload.insert("icon", Value::from(APP_ID));
        }
        // No field in the notification: the button opens the message.
        Shell::Gnome => {
            button.insert("action", Value::from("app.open-message"));
        }
    }
    payload.insert("buttons", Value::from(vec![button]));
    payload
}

/// Shows the card under its key, or takes away the one there.
pub async fn send(bus: &Connection, shell: Shell, key: &str, card: Option<&Card>) -> zbus::Result<()> {
    let (name, path, interface) = match shell {
        Shell::Portal => (PORTAL, PORTAL_PATH, PORTAL_INTERFACE),
        Shell::Gnome => (GNOME, GNOME_PATH, GNOME),
    };
    let proxy = Proxy::new(bus, name, path, interface).await?;
    // Withdrawing never starts an absent service just to clear a key.
    let quiet = MethodFlags::NoAutoStart.into();
    match (shell, card.map(|card| payload(card, shell))) {
        (Shell::Portal, Some(payload)) => proxy.call("AddNotification", &(key, payload)).await,
        (Shell::Gnome, Some(payload)) => proxy.call("AddNotification", &(APP_ID, key, payload)).await,
        (Shell::Portal, None) => {
            proxy.call_with_flags("RemoveNotification", quiet, &(key,)).await.map(Option::unwrap_or_default)
        }
        (Shell::Gnome, None) => {
            proxy.call_with_flags("RemoveNotification", quiet, &(APP_ID, key)).await.map(Option::unwrap_or_default)
        }
    }
}

/// One request in flight per key. A read racing a card must end with the
/// removal, a newer message racing it with its own card.
pub struct Latest<T> {
    wanted: HashMap<String, Option<T>>,
    busy: HashSet<String>,
}

impl<T: Clone + PartialEq> Latest<T> {
    pub fn new() -> Self {
        Latest { wanted: HashMap::new(), busy: HashSet::new() }
    }

    /// What to send now, if nothing is on its way for that key.
    pub fn want(&mut self, key: &str, value: Option<T>) -> Option<Option<T>> {
        self.wanted.insert(key.to_owned(), value.clone());
        self.busy.insert(key.to_owned()).then_some(value)
    }

    /// `value` went out: what to send next, if another was wanted meanwhile.
    pub fn sent(&mut self, key: &str, value: &Option<T>) -> Option<Option<T>> {
        match self.wanted.get(key) {
            Some(wanted) if wanted != value => Some(wanted.clone()),
            _ => {
                self.wanted.remove(key);
                self.busy.remove(key);
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn owned(value: impl Into<Value<'static>>) -> OwnedValue {
        value.into().try_to_owned().unwrap()
    }

    #[test]
    fn a_reply_needs_the_version_and_its_exact_purpose() {
        let purposes = |purpose: &'static str| owned(HashMap::from([("button-purpose", Value::from(vec![purpose]))]));
        let with = |version: u32, options: OwnedValue| {
            advertised_reply(&HashMap::from([
                ("version".to_owned(), owned(version)),
                ("SupportedOptions".to_owned(), options),
            ]))
        };
        assert!(with(2, purposes("im.reply-with-text")));
        assert!(!with(1, purposes("im.reply-with-text")));
        assert!(!with(2, purposes("im.reply")));
        assert!(!with(2, owned("im.reply-with-text")));
    }

    #[test]
    fn a_payload_names_the_actions_and_carries_no_reply() {
        rv_desktop::i18n::init();
        let key = format!("rv-native:{}:room", "a".repeat(64));
        let card =
            Card { key: key.clone(), message: "message".into(), title: "Sender".into(), body: "New message".into() };
        let target = Value::from((key.as_str(), "message"));
        for (shell, action) in [(Shell::Portal, "app.reply-native-notification"), (Shell::Gnome, "app.open-message")] {
            let payload = payload(&card, shell);
            assert_eq!(payload["default-action"], Value::from("app.open-message"));
            assert_eq!(payload["default-action-target"], target);
            let buttons = payload["buttons"].try_clone().unwrap();
            let buttons = Vec::<HashMap<String, Value<'_>>>::try_from(buttons).unwrap();
            assert_eq!(buttons.len(), 1);
            assert_eq!(buttons[0]["action"], Value::from(action));
            assert_eq!(buttons[0]["target"], target);
            assert_eq!(buttons[0].contains_key("purpose"), shell == Shell::Portal);
            assert!(!buttons[0].contains_key("text"));
        }
    }

    #[test]
    fn the_last_wanted_is_the_last_sent() {
        let mut latest = Latest::new();
        assert_eq!(latest.want("room", Some(1)), Some(Some(1)));
        assert_eq!(latest.want("room", Some(2)), None);
        assert_eq!(latest.want("room", Some(3)), None);
        assert_eq!(latest.sent("room", &Some(1)), Some(Some(3)));
        assert_eq!(latest.want("room", None), None);
        assert_eq!(latest.sent("room", &Some(3)), Some(None));
        assert_eq!(latest.sent("room", &None), None);
        assert_eq!(latest.want("room", Some(4)), Some(Some(4)));
    }
}
