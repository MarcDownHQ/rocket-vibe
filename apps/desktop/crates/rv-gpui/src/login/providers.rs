//! Signing in through a provider's own page: Infomaniak for kChat, Slack and
//! Microsoft. The page's Cancel, or leaving it, drops `attempt`, which stops
//! whatever was going on.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::*;
use rv_core::mattermost::oauth::Pkce;
use rv_core::rest::RestError;
use rv_core::session::SessionInfo;
use rv_core::slack::browser_login::{BrowserLogin, State};
use rv_core::teams;
use rv_desktop::i18n::{t, tf};
use rv_desktop::sign_in::{describe, slack_failed, teams_failed};
use rv_desktop::{on_tokio, runtime};

use super::{LoginPage, fill, picked};
use crate::ui::Tasks;
use crate::web_sign_in;

/// Raised when the sign-in that waits on it is dropped.
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Reads the session of a Slack window; dropped before its end, it is cancelled.
struct Reading(Option<Arc<BrowserLogin>>);

impl Drop for Reading {
    fn drop(&mut self) {
        if let Some(login) = self.0.take() {
            login.cancel();
        }
    }
}

impl LoginPage {
    /// The bearer the page hands back signs in like a pasted API token.
    pub(super) fn sign_in_to_infomaniak(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pkce = match Pkce::new() {
            Ok(pkce) => pkce,
            Err(error) => return self.fail(error.to_string(), cx),
        };
        self.attempt = Some(cx.spawn_in(window, async move |this, cx| {
            let token = async {
                let Some(redirect) = web_sign_in::infomaniak(pkce.authorize_url(), cx).await? else { return Ok(None) };
                let code = pkce.code_from_redirect(&redirect).map_err(|error| error.to_string())?;
                let token = on_tokio(async move { pkce.exchange(&code).await }).await;
                token.map(Some).map_err(|error| error.to_string())
            }
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.attempt = None;
                cx.notify();
                match token {
                    Ok(Some(token)) => {
                        this.bearer = Some(token);
                        this.submit(window, cx);
                    }
                    Ok(None) => {}
                    Err(error) => this.fail(error, cx),
                }
            });
        }));
    }

    /// The kChat account has several servers: one is picked, then signed in to.
    pub(super) fn offer_kchat_servers(&mut self, token: String, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        let generation = self.generation;
        let list = async move { rv_core::mattermost::kchat_servers(&token).await };
        cx.work_in(window, list, move |this, found, window, cx| {
            if this.generation != generation {
                return;
            }
            match found {
                Ok(servers) => {
                    this.teams = servers.into_iter().map(|server| (server.name, server.url)).collect();
                    let names = this.teams.iter().map(|(name, _)| name.clone().into()).collect();
                    fill(&this.team, names, 0, window, cx);
                    this.fail(t("login.kchat_pick_server"), cx);
                }
                Err(error) => this.fail(describe(&error, false, false), cx),
            }
        });
    }

    /// Microsoft's device code: shown with its page, then the account is
    /// saved and opened once the user approves it there.
    pub(super) fn sign_in_to_teams(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stop = Stop(Arc::default());
        self.attempt = Some(cx.spawn_in(window, async move |this, cx| {
            let approved: Result<SessionInfo, RestError> = async {
                let code = on_tokio(teams::auth::device_code()).await?;
                let _ = this.update(cx, |this, cx| {
                    this.device = Some((code.verification_uri.clone(), code.user_code.clone()));
                    cx.notify();
                });
                let stopped = stop.0.clone();
                on_tokio(async move { teams::approved(&code, || stopped.load(Ordering::Acquire)).await }).await
            }
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.attempt = None;
                this.device = None;
                match approved {
                    Ok(info) => this.keep(info, false, window, cx),
                    Err(error) => this.fail(teams_failed(&error), cx),
                }
            });
        }));
    }

    pub(super) fn sign_in_to_slack(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.workspaces.clear();
        self.attempt = Some(cx.spawn_in(window, async move |this, cx| {
            let ended = web_sign_in::slack(cx).await;
            let (reached, cookies) = match ended {
                Ok(Some(ended)) => ended,
                ended => {
                    let _ = this.update(cx, |this, cx| {
                        this.attempt = None;
                        cx.notify();
                        if let Err(error) = ended {
                            eprintln!("The Slack sign-in window did not open: {error}");
                            this.fail(tf("slack.browserFailedCode", &[("code", "window_unavailable")]), cx);
                        }
                    });
                    return;
                }
            };
            let login = {
                let _guard = runtime().enter();
                BrowserLogin::from_window(&reached, cookies)
            };
            let mut reading = Reading(Some(login.clone()));
            let found = loop {
                match login.state() {
                    State::OpeningBrowser | State::SigningIn => {}
                    State::Ready(workspaces) => break Ok(workspaces),
                    State::Failed(code) => break Err(Some(code)),
                    State::Cancelled | State::Complete => break Err(None),
                }
                cx.background_executor().timer(Duration::from_millis(300)).await;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.attempt = None;
                cx.notify();
                match found {
                    Ok(workspaces) => {
                        this.slack = reading.0.take();
                        let labels = workspaces.iter().map(|workspace| workspace.label.clone().into()).collect();
                        fill(&this.workspace, labels, 0, window, cx);
                        this.workspaces = workspaces;
                        if this.workspaces.len() == 1 {
                            this.open_workspace(window, cx);
                        }
                    }
                    Err(Some(code)) => this.fail(slack_failed(code), cx),
                    Err(None) => {}
                }
            });
        }));
    }

    /// Opens the workspace picked among those of the Slack session.
    pub(super) fn open_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = picked(&self.workspace, cx);
        let Some(workspace) = self.workspaces.get(at).map(|workspace| workspace.id.clone()) else { return };
        let Some(login) = self.slack.take() else { return };
        self.busy = true;
        let generation = self.generation;
        let take = async move { login.take(&workspace).await.map(SessionInfo::from) };
        cx.work_in(window, take, move |this, taken, window, cx| {
            if this.generation != generation {
                return;
            }
            this.workspaces.clear();
            match taken {
                Ok(info) => this.keep(info, false, window, cx),
                Err(error) if error.code == "workspace_unavailable" => this.fail(t("slack.chooseWorkspace"), cx),
                Err(error) => this.fail(tf("slack.browserFailedCode", &[("code", error.code)]), cx),
            }
        });
    }
}
