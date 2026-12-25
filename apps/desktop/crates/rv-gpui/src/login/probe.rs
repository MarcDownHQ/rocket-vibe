//! What answers at the address typed, asked a moment after the typing stops.

use gpui_kit::*;
use rv_core::native::{Identity, ServerKind};
use rv_core::session;
use rv_desktop::sign_in::{probe_failed, server_facts};

use super::{LoginPage, Mode, by_provider};
use crate::ui::Tasks;

/// How long after the last key the server is asked.
const PAUSE: u64 = 600;

pub(super) struct Probe {
    pub text: SharedString,
    pub bad: bool,
    /// A kChat server: the password is an API token.
    pub token: bool,
    pub invitations: bool,
    pub recovery: bool,
    /// The server mails recovery codes: its address and identity.
    pub recovery_mail: Option<(String, Identity)>,
}

impl LoginPage {
    /// Another address, or another kind of server at it.
    pub(super) fn server_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.probing += 1;
        self.probe = None;
        if self.mode != Mode::SignIn {
            self.set_mode(Mode::SignIn, window, cx);
        }
        self.recovery.close();
        cx.notify();
        if by_provider(self.kind) {
            return;
        }
        let asked = self.probing;
        cx.later(PAUSE, move |this, cx| {
            if this.probing == asked {
                this.ask_server(cx);
            }
        });
    }

    fn ask_server(&mut self, cx: &mut Context<Self>) {
        let address = if self.kind == ServerKind::Kchat {
            rv_core::mattermost::KCHAT_DIRECTORY.to_owned()
        } else {
            self.server.read(cx).value().to_string()
        };
        let Some(url) = session::normalize_server(&address) else { return };
        let (asked, kind) = (self.probing, self.kind);
        cx.work(async move { rv_core::server::probe_as(&url, kind).await }, move |this, found, cx| {
            if this.probing != asked {
                return;
            }
            this.probe = Some(match found {
                Ok(profile) => {
                    let (text, usable) = server_facts(&profile);
                    let vibez = usable && profile.genre == "vibez";
                    let mails = vibez && profile.account_recovery && profile.email_recovery;
                    Probe {
                        text: text.into(),
                        bad: !usable,
                        token: profile.genre == "kchat",
                        invitations: vibez && profile.account_invitations,
                        recovery: vibez && profile.account_recovery,
                        recovery_mail: profile.native_identity.filter(|_| mails).map(|who| (profile.base_url, who)),
                    }
                }
                Err(error) => Probe {
                    text: probe_failed(&error, kind).into(),
                    bad: true,
                    token: false,
                    invitations: false,
                    recovery: false,
                    recovery_mail: None,
                },
            });
            cx.notify();
        });
    }
}
