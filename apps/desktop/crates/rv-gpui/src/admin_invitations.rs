//! Single-account invitation codes, held only for the life of this page.

use std::collections::HashSet;

use gpui_kit::component::Disableable;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::InputState;
use gpui_kit::*;
use rv_core::admin::{AccountInvitation, Admin, AdminError};
use rv_desktop::i18n::t;

use crate::admin::{date_time, error_text};
use crate::form::{self, ButtonRow, Group, Host, Row, TextRow};
use crate::ui::{Tasks, confirm, toast};

const HOURS: u32 = 168;
const ACTIVE: &str = "admin.invitation_active";

struct Invitations {
    admin: Admin,
    host: Host,
    /// The code just made, readable once.
    code: Entity<InputState>,
    issued: bool,
    creating: bool,
    list: Option<Result<Vec<AccountInvitation>, AdminError>>,
    revoking: HashSet<String>,
    /// A new one drops a list still on its way.
    generation: u64,
}

pub fn page(admin: Admin, host: &Host, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let code = cx.new(|cx| InputState::new(window, cx));
        let mut page = Invitations {
            admin,
            host: host.clone(),
            code,
            issued: false,
            creating: false,
            list: None,
            revoking: HashSet::new(),
            generation: 0,
        };
        page.load(cx);
        page
    })
    .into()
}

/// The key of what an invitation has become at `now`.
fn state(item: &AccountInvitation, now: chrono::DateTime<chrono::Utc>) -> &'static str {
    if item.revoked_at.is_some() {
        "admin.invitation_revoked"
    } else if item.consumed_at.is_some() {
        "admin.invitation_used"
    } else if chrono::DateTime::parse_from_rfc3339(&item.expires_at).is_ok_and(|end| end <= now) {
        "admin.invitation_expired"
    } else {
        ACTIVE
    }
}

impl Invitations {
    fn load(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let (admin, generation) = (self.admin.clone(), self.generation);
        cx.work(async move { admin.invitations().await }, move |this, list, cx| {
            if this.generation == generation {
                this.list = Some(list);
                cx.notify();
            }
        });
    }

    fn create(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.creating = true;
        cx.notify();
        let admin = self.admin.clone();
        cx.work_in(window, async move { admin.create_invitation(HOURS).await }, |this, answer, window, cx| {
            this.creating = false;
            match answer {
                Ok(made) => {
                    this.issued = true;
                    this.code.update(cx, |code, cx| code.set_value(made.token, window, cx));
                    this.load(cx);
                }
                Err(error) => toast(error_text(&error), window, cx),
            }
            cx.notify();
        });
    }

    fn revoke(&self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let title = t("admin.invitation_revoke");
        let run = form::act(cx, move |this: &mut Self, window, cx| {
            this.revoking.insert(id.clone());
            cx.notify();
            let (admin, id) = (this.admin.clone(), id.clone());
            let gone = id.clone();
            cx.work_in(window, async move { admin.revoke_invitation(&id).await }, move |this, answer, window, cx| {
                this.revoking.remove(&gone);
                if let Err(error) = answer {
                    toast(error_text(&error), window, cx);
                }
                this.load(cx);
                cx.notify();
            });
        });
        confirm(title, t("admin.invitation_revoke_body"), title, true, run, window, cx);
    }
}

impl Render for Invitations {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let create = form::act(cx, |this: &mut Self, window, cx| this.create(window, cx));
        let mut made = Group::titled(t("admin.cat.invitations"))
            .description(t("admin.invitation_hint"))
            .child(ButtonRow::new("create", t("admin.invitation_create"), create).suggested().disabled(self.creating));
        if self.issued {
            let secret = t("admin.invitation_secret");
            made = made.child(Row::new("secret", secret)).child(
                TextRow::new("code", t("login.invitation"), &self.code)
                    .readonly(secret)
                    .suffix(form::copy_button("copy", self.code.read(cx).value())),
            );
        }
        let refresh = form::flat_button("refresh", t("admin.invitation_refresh"))
            .on_click(cx.listener(|this, _, _, cx| this.load(cx)));
        let mut list = Group::new().suffix(refresh);
        match &self.list {
            None => {}
            Some(Err(error)) => list = list.child(Row::new("error", error_text(error))),
            Some(Ok(items)) if items.is_empty() => {
                list = list.child(Row::new("empty", t("admin.invitation_empty")));
            }
            Some(Ok(items)) => {
                let now = chrono::Utc::now();
                list = list.children(items.iter().enumerate().map(|(at, item)| {
                    let state = state(item, now);
                    let row = Row::new(("invitation", at), item.id.clone()).subtitle(format!(
                        "{} · {}",
                        t(state),
                        date_time(&item.expires_at)
                    ));
                    if state != ACTIVE {
                        return row;
                    }
                    let id = item.id.clone();
                    row.suffix(
                        Button::new("revoke")
                            .label(t("admin.invitation_revoke"))
                            .disabled(self.revoking.contains(&item.id))
                            .on_click(cx.listener(move |this, _, window, cx| this.revoke(id.clone(), window, cx))),
                    )
                }));
            }
        }
        form::page().child(made).child(list)
    }
}
