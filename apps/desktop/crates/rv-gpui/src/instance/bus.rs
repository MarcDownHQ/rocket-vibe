//! The app on the session bus, under the name, the path and the actions
//! GApplication gives the GTK app: a second launch, the desktop file and the
//! notification services find the same interface whichever app runs.

use std::collections::HashMap;
use std::sync::OnceLock;

use rv_desktop::{APP_ID, runtime};
use tokio::sync::mpsc::UnboundedSender;
use zbus::fdo::{self, RequestNameFlags};
use zbus::zvariant::{OwnedValue, Signature, Value};
use zbus::{Connection, interface};

use super::Request;

const PATH: &str = "/com/rocketvibe/app";
const APPLICATION: &str = "org.freedesktop.Application";

/// The actions and the type of their parameter: a notification still on
/// screen after the app ended names them.
const ACTIONS: [(&str, &str); 3] = [("open-message", "(ss)"), ("reply-native-notification", "((ss)s)"), ("quit", "")];

static CONNECTION: OnceLock<Connection> = OnceLock::new();

pub fn connection() -> Option<Connection> {
    CONNECTION.get().cloned()
}

/// Whether this launch is the app: false once an earlier one took it over.
/// Without a session bus, every launch is one. A `service` asks nothing of
/// the running app.
pub fn claim(links: &[String], service: bool, requests: &UnboundedSender<Request>) -> bool {
    runtime().block_on(async {
        let Ok(connection) = Connection::session().await else { return true };
        match serve(&connection, requests).await {
            Err(zbus::Error::NameTaken) => {
                if !service && let Err(error) = hand_over(&connection, links).await {
                    eprintln!("The running app did not answer: {error}");
                }
                return false;
            }
            Err(error) => eprintln!("Not on the session bus: {error}"),
            Ok(()) => {}
        }
        let _ = CONNECTION.set(connection);
        true
    })
}

async fn serve(connection: &Connection, requests: &UnboundedSender<Request>) -> zbus::Result<()> {
    let server = connection.object_server();
    server.at(PATH, Application(requests.clone())).await?;
    server.at(PATH, GtkApplication(requests.clone())).await?;
    server.at(PATH, Actions(requests.clone())).await?;
    connection.request_name_with_flags(APP_ID, RequestNameFlags::DoNotQueue.into()).await.map(drop)
}

async fn hand_over(connection: &Connection, links: &[String]) -> zbus::Result<()> {
    let token = |name| std::env::var(name).ok().filter(|token| !token.is_empty()).map(Value::from);
    let from: HashMap<&str, Value<'_>> =
        [("activation-token", "XDG_ACTIVATION_TOKEN"), ("desktop-startup-id", "DESKTOP_STARTUP_ID")]
            .into_iter()
            .filter_map(|(key, variable)| Some((key, token(variable)?)))
            .collect();
    let (name, interface) = (Some(APP_ID), Some(APPLICATION));
    if links.is_empty() {
        connection.call_method(name, PATH, interface, "Activate", &(from,)).await?;
    } else {
        connection.call_method(name, PATH, interface, "Open", &(links, from)).await?;
    }
    Ok(())
}

type Platform = HashMap<String, OwnedValue>;

fn hand(requests: &UnboundedSender<Request>, request: Request) {
    let _ = requests.send(request);
}

/// What an action asks for. The notification portal passes a reply's target
/// and its text as two values, GLib as one.
fn action(name: &str, parameters: &[OwnedValue]) -> fdo::Result<Request> {
    let refused = || fdo::Error::InvalidArgs(format!("Wrong parameter for the action {name}"));
    let pair = |value: &Value<'_>| <(String, String)>::try_from(value.try_clone().ok()?).ok();
    let request = match (name, parameters) {
        ("quit", []) => Some(Request::Quit),
        ("open-message", [target]) => pair(target).map(|(key, message)| Request::Message { key, message }),
        ("reply-native-notification", [target, text]) => match (pair(target), &**text) {
            (Some((key, message)), Value::Str(text)) => Some(Request::Reply { key, message, text: text.to_string() }),
            _ => None,
        },
        ("reply-native-notification", [both]) => match &**both {
            Value::Structure(both) => match both.fields() {
                [target, Value::Str(text)] => {
                    pair(target).map(|(key, message)| Request::Reply { key, message, text: text.to_string() })
                }
                _ => None,
            },
            _ => None,
        },
        _ => None,
    };
    request.ok_or_else(refused)
}

struct Application(UnboundedSender<Request>);

#[interface(name = "org.freedesktop.Application")]
impl Application {
    fn activate(&self, _platform_data: Platform) {
        hand(&self.0, Request::Show);
    }

    fn open(&self, uris: Vec<String>, _platform_data: Platform) {
        hand(&self.0, Request::Open(uris));
    }

    fn activate_action(
        &self,
        action_name: &str,
        parameter: Vec<OwnedValue>,
        _platform_data: Platform,
    ) -> fdo::Result<()> {
        hand(&self.0, action(action_name, &parameter)?);
        Ok(())
    }
}

/// What a second launch of the GTK app calls.
struct GtkApplication(UnboundedSender<Request>);

#[interface(name = "org.gtk.Application")]
impl GtkApplication {
    fn activate(&self, _platform_data: Platform) {
        hand(&self.0, Request::Show);
    }

    fn open(&self, uris: Vec<String>, _hint: &str, _platform_data: Platform) {
        hand(&self.0, Request::Open(uris));
    }
}

struct Actions(UnboundedSender<Request>);

type Description = (bool, Signature, Vec<OwnedValue>);

fn description(parameter: &str) -> Description {
    (true, Signature::try_from(parameter).unwrap_or(Signature::Unit), Vec::new())
}

#[interface(name = "org.gtk.Actions")]
impl Actions {
    fn list(&self) -> Vec<&'static str> {
        ACTIONS.iter().map(|(name, _)| *name).collect()
    }

    fn describe(&self, action_name: &str) -> fdo::Result<(Description,)> {
        let found = ACTIONS.iter().find(|(name, _)| *name == action_name);
        let (_, parameter) = found.ok_or_else(|| fdo::Error::InvalidArgs(format!("Unknown action {action_name}")))?;
        Ok((description(parameter),))
    }

    fn describe_all(&self) -> HashMap<&'static str, Description> {
        ACTIONS.iter().map(|(name, parameter)| (*name, description(parameter))).collect()
    }

    fn activate(&self, action_name: &str, parameter: Vec<OwnedValue>, _platform_data: Platform) -> fdo::Result<()> {
        hand(&self.0, action(action_name, &parameter)?);
        Ok(())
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
    fn a_reply_is_read_from_the_portal_and_from_glib() {
        let reply = Request::Reply { key: "k".into(), message: "m".into(), text: "Réponse 🚀".into() };
        let two = [owned(("k", "m")), owned("Réponse 🚀")];
        assert_eq!(action("reply-native-notification", &two).unwrap(), reply);
        assert_eq!(action("reply-native-notification", &[owned((("k", "m"), "Réponse 🚀"))]).unwrap(), reply);
    }

    #[test]
    fn an_action_with_another_parameter_is_refused() {
        assert_eq!(
            action("open-message", &[owned(("k", "m"))]).unwrap(),
            Request::Message { key: "k".into(), message: "m".into() }
        );
        assert_eq!(action("quit", &[]).unwrap(), Request::Quit);
        for (name, parameters) in [
            ("open-message", vec![]),
            ("open-message", vec![owned("k")]),
            ("open-message", vec![owned(("k", 3))]),
            ("reply-native-notification", vec![owned("bad target"), owned("reply")]),
            ("reply-native-notification", vec![owned(("k", "m"))]),
            ("quit", vec![owned("now")]),
            ("delete-everything", vec![]),
        ] {
            assert!(action(name, &parameters).is_err(), "{name}");
        }
    }
}
