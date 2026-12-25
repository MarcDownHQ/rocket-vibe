//! The devices signed in to a Vibez account: rename, revoke.

use gpui_kit::component::input::InputState;
use rv_core::native::Error;

use super::*;
use crate::form::{ButtonRow, ExpanderRow, Row, TextRow};
use crate::ui::{Tasks, confirm, toast};

struct Device {
    id: String,
    label: String,
    created: String,
    seen: String,
    expires: String,
    current: bool,
    name: Entity<InputState>,
    busy: bool,
}

struct Devices {
    host: Host,
    session: Arc<NativeSession>,
    /// None while they load.
    found: Option<Result<Vec<Device>, &'static str>>,
}

fn device_error(error: &Error) -> &'static str {
    if error.code() == "reauthentication_required" { "devices.reauth" } else { "devices.failed" }
}

pub(super) fn page(host: &Host, session: Arc<NativeSession>, window: &mut Window, cx: &mut App) -> AnyView {
    let host = host.clone();
    cx.new(|cx: &mut Context<Devices>| {
        let s = session.clone();
        cx.work_in(window, async move { s.device_sessions().await }, |this, found, window, cx| {
            this.found = Some(match found {
                Ok(found) => Ok(found
                    .into_iter()
                    .map(|device| {
                        let label = device.label.clone();
                        let name = cx.new(|cx| InputState::new(window, cx).default_value(label));
                        cx.observe(&name, |_, _, cx| cx.notify()).detach();
                        Device {
                            id: device.id,
                            label: device.label,
                            created: device.created_at,
                            seen: device.last_seen_at,
                            expires: device.expires_at,
                            current: device.current,
                            name,
                            busy: false,
                        }
                    })
                    .collect()),
                Err(error) => Err(device_error(&error)),
            });
            cx.notify();
        });
        Devices { host, session, found: None }
    })
    .into()
}

impl Devices {
    fn device(&mut self, id: &str) -> Option<&mut Device> {
        self.found.as_mut()?.as_mut().ok()?.iter_mut().find(|device| device.id == id)
    }

    fn rename(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let Some(device) = self.device(&id) else { return };
        device.busy = true;
        let label = device.name.read(cx).value().to_string();
        cx.notify();
        let (target, saved) = (id.clone(), label.clone());
        cx.work_in(
            window,
            async move { session.rename_device(&target, &saved).await },
            move |this, done, window, cx| {
                let Some(device) = this.device(&id) else { return };
                device.busy = false;
                match done {
                    Ok(()) => device.label = label,
                    Err(error) => toast(t(device_error(&error)), window, cx),
                }
                cx.notify();
            },
        );
    }

    fn revoke(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let Some(device) = self.device(&id) else { return };
        device.busy = true;
        cx.notify();
        let target = id.clone();
        cx.work_in(window, async move { session.revoke_device(&target).await }, move |this, done, window, cx| {
            match done {
                Ok(()) => {
                    if let Some(Ok(all)) = &mut this.found {
                        all.retain(|device| device.id != id);
                    }
                }
                Err(error) => {
                    if let Some(device) = this.device(&id) {
                        device.busy = false;
                    }
                    toast(t(device_error(&error)), window, cx);
                }
            }
            cx.notify();
        });
    }

    fn row(&self, device: &Device, cx: &Context<Self>) -> ExpanderRow {
        let title = if device.label.is_empty() { t("devices.unnamed").to_owned() } else { device.label.clone() };
        let id = device.id.clone();
        let rename = act(cx, move |this, window, cx| this.rename(id.clone(), window, cx));
        let mut row = ExpanderRow::new(SharedString::from(device.id.clone()), title)
            .subtitle(if device.current { t("devices.current") } else { "" })
            .disabled(device.busy)
            .child(
                TextRow::new("name", t("devices.name"), &device.name)
                    .disabled(device.busy)
                    .on_apply(device.label.clone(), rename),
            )
            .child(Row::new("created", t("devices.created")).subtitle(device.created.clone()))
            .child(Row::new("seen", t("devices.seen")).subtitle(device.seen.clone()))
            .child(Row::new("expires", t("devices.expires")).subtitle(device.expires.clone()));
        if !device.current {
            let (id, this) = (device.id.clone(), cx.weak_entity());
            row = row.child(
                ButtonRow::new("revoke", t("devices.revoke"), move |window, cx| {
                    let (id, this) = (id.clone(), this.clone());
                    confirm(
                        t("devices.confirm"),
                        t("devices.confirm_body"),
                        t("devices.revoke"),
                        true,
                        move |window, cx| {
                            let _ = this.update(cx, |this, cx| this.revoke(id.clone(), window, cx));
                        },
                        window,
                        cx,
                    );
                })
                .danger()
                .disabled(device.busy),
            );
        }
        row
    }
}

impl Render for Devices {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut group = Group::titled(t("devices.title"));
        if self.session.security_supported() {
            let host = self.host.clone();
            group = group.child(ButtonRow::new("reauth", t("security.verify"), move |window, cx| {
                host.select(SECURITY.0, window, cx);
            }));
        }
        form::page().child(match &self.found {
            None => group.child(Row::new("status", t("devices.loading"))),
            Some(Err(key)) => group.child(Row::new("status", t(key))),
            Some(Ok(all)) => group.children(all.iter().map(|device| self.row(device, cx))),
        })
    }
}
