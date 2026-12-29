//! Who reads a private room: its devices, those to add or to take away, and
//! the review of every change before it is made.

use std::collections::HashSet;
use std::sync::Arc;

use gpui_kit::component::Disableable;
use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::native::crypto::Error;
use rv_core::native::crypto::enrollment::peers::Trust;
use rv_core::native::crypto::enrollment::rooms::{self, Device, Phase, Recipient, View};
use rv_core::native::security::Guard;
use rv_desktop::i18n::t;

use crate::native_form as form;
use crate::ui::Tasks;

/// The button of a room's information that opens its keys, over `parent`.
pub fn room_button<P: 'static>(parent: &Entity<P>, session: Arc<NativeSession>, room: String) -> Button {
    let parent = parent.downgrade();
    form::button("native-crypto-room", t("crypto.group_title"), true, move |_, window, cx| {
        let Some(parent) = parent.upgrade() else { return };
        let view = cx.new(|cx| Room::new(session.clone(), room.clone(), window, cx));
        form::over(&parent, t("crypto.group_title"), 640., &view, window, cx);
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Packages,
    Create,
    Change,
    Event,
    Confirm,
    Resume,
    Cancel,
    Refresh,
}

const ACTIONS: [(Action, &str); 8] = [
    (Action::Packages, "crypto.group_prepare"),
    (Action::Create, "crypto.group_create"),
    (Action::Change, "crypto.group_change"),
    (Action::Event, "crypto.group_accept"),
    (Action::Confirm, "crypto.group_confirm"),
    (Action::Resume, "crypto.group_resume"),
    (Action::Cancel, "crypto.group_cancel"),
    (Action::Refresh, "crypto.refresh"),
];

fn offered(action: Action, view: Option<&View>) -> bool {
    let Some(view) = view else { return action == Action::Refresh };
    if view.review.is_some() {
        return matches!(action, Action::Refresh | Action::Confirm);
    }
    match action {
        Action::Refresh | Action::Packages => true,
        Action::Create => view.can_create && view.phase == Phase::Empty,
        Action::Change => view.phase == Phase::Acknowledged,
        Action::Event => view.has_event,
        Action::Confirm => false,
        Action::Resume | Action::Cancel => view.phase == Phase::Pending,
    }
}

/// The devices ticked, to add (by person and device) or to take away.
#[derive(Default)]
struct Choice {
    added: HashSet<(String, String)>,
    removed: HashSet<String>,
}

impl Choice {
    /// Adding a device already in the room replaces it: its old keys leave
    /// with the same change. Taking a device away never adds one.
    fn add(&mut self, device: &Device, participants: &[Recipient], on: bool) {
        let key = (device.user.clone(), device.device.clone());
        if on {
            self.added.insert(key)
        } else {
            self.added.remove(&key)
        };
        if replaces(device, participants) {
            if on {
                self.removed.insert(device.device.clone());
            } else {
                self.removed.remove(&device.device);
            }
        }
    }

    fn remove(&mut self, participant: &Recipient, on: bool) {
        if on {
            self.removed.insert(participant.device.clone());
        } else {
            self.removed.remove(&participant.device);
            self.added.remove(&(participant.user.clone(), participant.device.clone()));
        }
    }
}

fn replaces(device: &Device, participants: &[Recipient]) -> bool {
    participants.iter().any(|member| member.user == device.user && member.device == device.device)
}

fn is_own(member: &Recipient, devices: &[Device]) -> bool {
    devices.iter().any(|device| {
        device.own
            && device.user == member.user
            && device.device == member.device
            && device.incarnation == member.incarnation
    })
}

/// Why a device cannot be ticked.
fn refusal(device: &Device, participants: &[Recipient]) -> &'static str {
    let included = participants
        .iter()
        .any(|member| replaces(device, std::slice::from_ref(member)) && member.incarnation == device.incarnation);
    if device.own {
        "crypto.group_own"
    } else if included {
        "crypto.group_included"
    } else if device.trust == Trust::Changed {
        "crypto.peer_changed"
    } else {
        "crypto.group_blocked"
    }
}

struct Room {
    session: Arc<NativeSession>,
    room: String,
    guard: Guard,
    busy: bool,
    access: Option<rooms::Access>,
    view: Option<View>,
    choice: Choice,
    failure: Option<&'static str>,
}

impl Drop for Room {
    fn drop(&mut self) {
        self.guard.cancel();
        if let Some(access) = self.access.take() {
            access.close();
        }
    }
}

async fn act(
    access: &rooms::Access,
    action: Action,
    view: Option<View>,
    added: Vec<rooms::Target>,
    removed: Vec<String>,
) -> Result<View, Error> {
    if action == Action::Refresh {
        return access.refresh().await;
    }
    let changed = || Error::Session(rv_core::native::Error::Protocol("crypto_room_changed"));
    let view = view.ok_or_else(changed)?;
    match action {
        Action::Refresh => access.refresh().await,
        Action::Packages => access.publish_packages(view.revision).await,
        Action::Create => access.preview_create(view.revision, added).await,
        Action::Change => access.preview_change(view.revision, removed, added).await,
        Action::Event => access.preview_event(view.revision).await,
        Action::Confirm => {
            let review = view.review.ok_or_else(changed)?;
            access.confirm(view.revision, review.fingerprint).await
        }
        Action::Resume => access.resume(view.revision).await,
        Action::Cancel => access.cancel(view.revision).await,
    }
}

impl Room {
    fn new(session: Arc<NativeSession>, room: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Room {
            session,
            room,
            guard: Guard::new(),
            busy: false,
            access: None,
            view: None,
            choice: Choice::default(),
            failure: None,
        };
        view.run(Action::Refresh, window, cx);
        // This device may have joined the group, which opens the room's messages.
        cx.on_release(|this, cx| {
            let room = this.room.clone();
            cx.defer(move |cx| {
                let Some(chat) = crate::window::chat(cx) else { return };
                chat.update(cx, |chat, cx| {
                    if chat.in_private_room() && chat.current_rid().as_deref() == Some(&room) {
                        chat.crypto_history(false, cx).detach();
                    }
                });
            });
        })
        .detach();
        view
    }

    fn run(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let (session, room, guard) = (self.session.clone(), self.room.clone(), self.guard.clone());
        let (held, view) = (self.access.clone(), self.view.clone());
        let added = self.choice.added.iter().cloned().map(|(user, device)| rooms::Target { user, device }).collect();
        let removed = self.choice.removed.iter().cloned().collect();
        let work = async move {
            let access = match held {
                Some(access) => access,
                None => super::unlock(&session, guard.clone()).await?.room(room).await?,
            };
            if !guard.alive() {
                access.close();
            }
            let view = act(&access, action, view, added, removed).await;
            Ok::<_, Error>((access, view))
        };
        cx.work_in(window, work, |this, result, _, cx| {
            this.busy = false;
            cx.notify();
            let view = result.and_then(|(access, view)| {
                this.access = access.check().is_ok().then_some(access);
                view
            });
            this.choice = Choice::default();
            this.failure = view.as_ref().err().map(|error| {
                if error.bot_member() {
                    "bots.error_crypto_member"
                } else if error.untrusted() {
                    "crypto.group_untrusted"
                } else {
                    "crypto.group_need_empty"
                }
            });
            this.view = view.ok();
        });
    }

    fn device_row(&self, at: usize, device: &Device, view: &View, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut name = device.name.clone();
        if !device.device.is_empty() {
            name = format!("{name} · {}", device.device);
        }
        if !device.eligible {
            return form::row(name, device.fingerprint.clone())
                .child(form::note(t(refusal(device, &view.participants))).max_w(px(220.)));
        }
        if replaces(device, &view.participants) {
            name = format!("{name} · {}", t("crypto.group_replace"));
        }
        if device.trust == Trust::Unverified {
            name = format!("{name} · {}", t("crypto.peer_unverified"));
        }
        let ticked = self.choice.added.contains(&(device.user.clone(), device.device.clone()));
        let (label, device) = (SharedString::from(name.clone()), device.clone());
        form::row(name, device.fingerprint.clone()).child(
            Checkbox::new(("group-add", at)).accessibility_label(label).checked(ticked).disabled(self.busy).on_click(
                cx.listener(move |this, on: &bool, _, cx| {
                    let Some(view) = &this.view else { return };
                    this.choice.add(&device, &view.participants, *on);
                    cx.notify();
                }),
            ),
        )
    }

    fn member_row(&self, at: usize, member: &Recipient, view: &View, cx: &mut Context<Self>) -> Stateful<Div> {
        let name = format!("{} · {}", member.name, member.device);
        let row = form::row(name.clone(), member.fingerprint.clone());
        if is_own(member, &view.devices) {
            return row.child(form::note(t("crypto.group_own")));
        }
        let (ticked, member) = (self.choice.removed.contains(&member.device), member.clone());
        row.child(
            Checkbox::new(("group-remove", at))
                .accessibility_label(SharedString::from(name))
                .checked(ticked)
                .disabled(self.busy)
                .on_click(cx.listener(move |this, on: &bool, _, cx| {
                    this.choice.remove(&member, *on);
                    cx.notify();
                })),
        )
    }

    fn lists(&self, view: &View, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if let Some(review) = &view.review {
            let mut rows = vec![form::section(t("crypto.group_preview")).into_any_element()];
            rows.extend(review.recipients.iter().map(|member| {
                let keys = format!("{}\n{}\n{}", member.incarnation, member.root_fingerprint, member.fingerprint);
                form::row(format!("{} · {}", member.name, member.device), keys).into_any_element()
            }));
            return rows;
        }
        let mut rows = vec![form::section(t("crypto.group_select")).into_any_element()];
        for (at, device) in view.devices.iter().enumerate() {
            rows.push(self.device_row(at, device, view, cx).into_any_element());
        }
        if !view.participants.is_empty() {
            rows.push(form::section(t("crypto.group_members")).into_any_element());
            rows.push(form::note(t("crypto.group_remove")).into_any_element());
            for (at, member) in view.participants.iter().enumerate() {
                rows.push(self.member_row(at, member, view, cx).into_any_element());
            }
        }
        rows
    }
}

impl Render for Room {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = match (&self.view, self.failure) {
            (_, Some(failure)) => form::row(t("crypto.failed"), t(failure)),
            (Some(view), _) => {
                let title = match view.phase {
                    Phase::Empty => "crypto.group_empty",
                    Phase::NeedsAdmission => "crypto.group_admission",
                    Phase::Acknowledged => "crypto.group_ack",
                    Phase::Pending => "crypto.group_pending",
                };
                let update = if view.needs_credential_update { t("crypto.group_credential_update") } else { "" };
                form::row(t(title), update)
            }
            (None, None) => form::row(t("crypto.loading"), ""),
        };
        let lists = self.view.as_ref().map(|view| self.lists(view, cx)).unwrap_or_default();
        let buttons = ACTIONS.into_iter().filter(|(action, _)| offered(*action, self.view.as_ref())).enumerate().map(
            |(at, (action, key))| {
                form::button(
                    ("group-action", at),
                    t(key),
                    !self.busy,
                    cx.listener(move |this, _, window, cx| this.run(action, window, cx)),
                )
            },
        );
        let buttons: Vec<_> = buttons.collect();
        form::body("native-crypto-group")
            .child(form::note(t("crypto.group_help")))
            .child(status)
            .when_some(self.view.as_ref(), |body, view| {
                let (title, fingerprint) = match &view.review {
                    Some(review) => ("crypto.group_review_fingerprint", &review.fingerprint),
                    None => ("crypto.group_fingerprint", &view.fingerprint),
                };
                body.child(form::value("group-fingerprint", t(title), fingerprint.clone()))
                    .when(!view.epoch.is_empty(), |body| {
                        body.child(form::row(t("crypto.group_epoch"), view.epoch.clone()))
                    })
            })
            .children(lists)
            .child(div().flex().flex_wrap().gap(px(8.)).children(buttons))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn device() -> Device {
        Device {
            user: "alice".into(),
            name: "Renewed device".into(),
            device: "device".into(),
            incarnation: "01".repeat(16),
            fingerprint: "05".repeat(32),
            root_fingerprint: "02".repeat(32),
            eligible: true,
            own: false,
            trust: Trust::Verified,
        }
    }

    fn member() -> Recipient {
        Recipient {
            user: "alice".into(),
            name: "Old leaf".into(),
            device: "device".into(),
            incarnation: "01".repeat(16),
            root_fingerprint: "02".repeat(32),
            fingerprint: "03".repeat(32),
        }
    }

    fn view(phase: Phase) -> View {
        View {
            revision: 1,
            phase,
            epoch: String::new(),
            fingerprint: String::new(),
            pending_operation: String::new(),
            devices: vec![],
            participants: vec![],
            can_create: true,
            has_event: false,
            needs_credential_update: false,
            review: None,
        }
    }

    fn actions(view: Option<&View>) -> Vec<Action> {
        ACTIONS.into_iter().map(|(action, _)| action).filter(|action| offered(*action, view)).collect()
    }

    #[test]
    fn a_replacement_pairs_the_old_leaf_with_the_new_one() {
        let (device, member) = (device(), member());
        let participants = [member.clone()];
        let mut choice = Choice::default();
        choice.add(&device, &participants, true);
        assert!(choice.removed.contains("device"));
        choice.remove(&member, false);
        assert!(choice.added.is_empty(), "without the removal the replacement goes too");
        choice.remove(&member, true);
        assert!(choice.added.is_empty(), "a plain removal never adds a device");
    }

    #[test]
    fn adding_a_new_device_removes_nobody() {
        let mut choice = Choice::default();
        choice.add(&device(), &[], true);
        assert_eq!((choice.added.len(), choice.removed.len()), (1, 0));
    }

    #[test]
    fn a_review_only_confirms() {
        let review =
            rooms::Review { kind: rooms::ReviewKind::Create, fingerprint: "ab".repeat(32), recipients: vec![member()] };
        let reviewed = View { review: Some(review), ..view(Phase::Empty) };
        assert_eq!(actions(Some(&reviewed)), [Action::Confirm, Action::Refresh]);
        assert_eq!(actions(Some(&view(Phase::Empty))), [Action::Packages, Action::Create, Action::Refresh]);
        assert_eq!(actions(Some(&view(Phase::Acknowledged))), [Action::Packages, Action::Change, Action::Refresh]);
        assert_eq!(
            actions(Some(&view(Phase::Pending))),
            [Action::Packages, Action::Resume, Action::Cancel, Action::Refresh]
        );
        assert_eq!(actions(None), [Action::Refresh]);
    }

    #[test]
    fn a_device_says_why_it_cannot_be_added() {
        let blocked = Device { eligible: false, ..device() };
        assert_eq!(refusal(&blocked, &[member()]), "crypto.group_included");
        assert_eq!(refusal(&blocked, &[]), "crypto.group_blocked");
        assert_eq!(refusal(&Device { trust: Trust::Changed, ..blocked.clone() }, &[]), "crypto.peer_changed");
        let own = Device { own: true, ..blocked };
        assert_eq!(refusal(&own, &[]), "crypto.group_own");
        assert!(is_own(&member(), &[own]));
    }
}
