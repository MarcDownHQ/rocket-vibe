//! The sign-in page. It owns a sign-in from its first field to the saved
//! account, which the window then opens.

mod probe;
mod providers;
mod recovery;
mod steps;
mod view;

use std::sync::Arc;
use std::time::Instant;

use gpui_kit::component::IndexPath;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::*;
use rv_core::mattermost::KCHAT_SEVERAL_SERVERS;
use rv_core::native::ServerKind;
use rv_core::native::authentication::LoginChallenge;
use rv_core::native::authentication_vault::Prepared;
use rv_core::native::security::Guard;
use rv_core::rest::RestError;
use rv_core::session::{self, SessionInfo};
use rv_core::slack::Unlock;
use rv_core::slack::browser_login::{BrowserLogin, Workspace};
use rv_desktop::i18n::t;
use rv_desktop::sign_in::{self, Outcome, describe};
use rv_desktop::{experimental, secrets};

use crate::ui::Tasks;
use probe::Probe;
use recovery::RecoveryEmail;

pub enum LoginEvent {
    SignedIn(Box<SessionInfo>),
    /// Back to the account that was open.
    Cancel,
}

type Picker = Entity<SelectState<Vec<SharedString>>>;

/// The kind list's WhatsApp entry: it opens the linking dialog instead of
/// choosing a server.
const WHATSAPP: &str = "WhatsApp";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    SignIn,
    /// A new account, with an invitation.
    Create,
    /// A new password, with a recovery code.
    Recover,
}

/// The sign-in going on: kept between its password and its second factor.
#[derive(Clone)]
struct Pending {
    server: url::Url,
    kind: ServerKind,
    user: String,
    password: String,
}

enum Step {
    Credentials,
    /// The second factor a Rocket.Chat or Mattermost server asked for.
    Code(Pending, String),
    /// A Vibez server's, with the methods it accepts.
    Factor(Box<LoginChallenge>),
}

pub struct LoginPage {
    server: Entity<InputState>,
    user: Entity<InputState>,
    password: Entity<InputState>,
    /// The invitation or the recovery code.
    account_code: Entity<InputState>,
    code: Entity<InputState>,
    kinds: Picker,
    kind: ServerKind,
    mode: Mode,
    probe: Option<Probe>,
    /// Bumped when the address or the kind changes: an earlier probe is dropped.
    probing: u64,
    known: Vec<String>,
    step: Step,
    methods: Picker,
    /// The bearer Infomaniak's page gave.
    bearer: Option<String>,
    /// The kChat account's servers, when it has several.
    teams: Vec<(String, String)>,
    team: Picker,
    /// The provider's sign-in under way: dropping it stops it.
    attempt: Option<Task<()>>,
    slack: Option<Arc<BrowserLogin>>,
    workspaces: Vec<Workspace>,
    workspace: Picker,
    /// Where to enter Microsoft's device code, and the code.
    device: Option<(String, String)>,
    recovery: RecoveryEmail,
    taps: Unlock,
    since: Instant,
    experimental: bool,
    hiding_failed: bool,
    guard: Guard,
    /// Bumped when the page is left: an answer to an earlier sign-in is dropped.
    generation: u64,
    busy: bool,
    back: bool,
    error: Option<SharedString>,
    scroll: ScrollHandle,
}

impl EventEmitter<LoginEvent> for LoginPage {}

impl Drop for LoginPage {
    fn drop(&mut self) {
        self.guard.cancel();
        if let Some(attempt) = self.slack.take() {
            attempt.cancel();
        }
    }
}

fn kind_labels(experimental: bool) -> Vec<SharedString> {
    let mut kinds: Vec<SharedString> =
        ["login.kind_auto", "login.kind_rocketchat", "login.kind_vibez", "login.kind_mattermost", "login.kind_kchat"]
            .map(|key| t(key).into())
            .to_vec();
    if experimental {
        kinds.extend([WHATSAPP.into(), t("login.kind_slack").into(), t("login.kind_teams").into()]);
    }
    kinds
}

/// The kind at a row of the list; None for WhatsApp.
fn kind_at(row: usize) -> Option<ServerKind> {
    Some(match row {
        1 => ServerKind::RocketChat,
        2 => ServerKind::Vibez,
        3 => ServerKind::Mattermost,
        4 => ServerKind::Kchat,
        5 => return None,
        6 => ServerKind::Slack,
        7 => ServerKind::Teams,
        _ => ServerKind::Auto,
    })
}

fn row_of(kind: ServerKind) -> usize {
    (0..8).find(|&row| kind_at(row) == Some(kind)).unwrap_or(0)
}

/// Whether the kind signs in through its provider instead of a password.
fn by_provider(kind: ServerKind) -> bool {
    matches!(kind, ServerKind::Slack | ServerKind::Teams)
}

fn picked(picker: &Picker, cx: &App) -> usize {
    picker.read(cx).selected_index(cx).map_or(0, |at| at.row)
}

fn fill(picker: &Picker, items: Vec<SharedString>, at: usize, window: &mut Window, cx: &mut App) {
    picker.update(cx, |picker, cx| {
        picker.set_items(items, window, cx);
        picker.set_selected_index(Some(IndexPath::default().row(at)), window, cx);
    });
}

fn set(input: &Entity<InputState>, value: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    let value = value.into();
    input.update(cx, |input, cx| input.set_value(value, window, cx));
}

impl LoginPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = |placeholder: &'static str, secret: bool, window: &mut Window, cx: &mut Context<Self>| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            if secret {
                input.update(cx, |input, cx| input.set_masked(true, window, cx));
            }
            cx.subscribe_in(&input, window, Self::on_input).detach();
            input
        };
        let server = field("chat.example.com", false, window, cx);
        let user = field("jane.doe", false, window, cx);
        let password = field("", true, window, cx);
        let account_code = field("", true, window, cx);
        let code = field("", false, window, cx);
        let experimental = experimental::enabled();
        let first = Some(IndexPath::default());
        let kinds = cx.new(|cx| SelectState::new(kind_labels(experimental), first, window, cx));
        cx.subscribe_in(&kinds, window, |this, kinds, _: &SelectEvent<Vec<SharedString>>, window, cx| {
            this.choose_kind(picked(kinds, cx), window, cx);
        })
        .detach();
        let mut picker = || cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let (methods, team, workspace): (Picker, Picker, Picker) = (picker(), picker(), picker());
        cx.subscribe_in(&methods, window, |this, _, _: &SelectEvent<Vec<SharedString>>, window, cx| {
            this.prepare_code(window, cx);
        })
        .detach();
        LoginPage {
            server,
            user,
            password,
            account_code,
            code,
            kinds,
            kind: ServerKind::Auto,
            mode: Mode::SignIn,
            probe: None,
            probing: 0,
            known: Vec::new(),
            step: Step::Credentials,
            methods,
            bearer: None,
            teams: Vec::new(),
            team,
            attempt: None,
            slack: None,
            workspaces: Vec::new(),
            workspace,
            device: None,
            recovery: RecoveryEmail::default(),
            taps: Unlock::default(),
            since: Instant::now(),
            experimental,
            hiding_failed: false,
            guard: Guard::new(),
            generation: 0,
            busy: false,
            back: false,
            error: None,
            scroll: ScrollHandle::new(),
        }
    }

    fn on_input(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change if *input == self.server => self.server_changed(window, cx),
            InputEvent::Change if *input == self.user => self.look_for_recovery_email(cx),
            InputEvent::PressEnter { .. } if *input == self.server => {
                self.user.update(cx, |user, cx| user.focus(window, cx));
            }
            InputEvent::PressEnter { .. } if *input == self.user => {
                self.password.update(cx, |password, cx| password.focus(window, cx));
            }
            InputEvent::PressEnter { .. } => self.submit(window, cx),
            _ => {}
        }
    }

    pub fn show(&mut self, error: Option<String>, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(window, cx);
        self.error = error.map(Into::into);
        self.back = back;
        self.known = secrets::known_servers();
        if self.server.read(cx).value().is_empty() {
            set(&self.server, sign_in::last_server(), window, cx);
            self.server_changed(window, cx);
        }
        self.focus_credentials(window, cx);
    }

    /// Another account: nothing of the one before stays in the form.
    pub fn empty(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        set(&self.user, "", window, cx);
        set(&self.server, "", window, cx);
    }

    /// The page is left: its secrets and whatever was going on with them.
    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.generation += 1;
        self.guard.cancel();
        self.guard = Guard::new();
        self.stop_provider();
        self.busy = false;
        self.error = None;
        self.step = Step::Credentials;
        self.clear_secrets(window, cx);
        cx.notify();
    }

    /// Whatever a provider's sign-in was at, and what it had given.
    fn stop_provider(&mut self) {
        self.attempt = None;
        if let Some(attempt) = self.slack.take() {
            attempt.cancel();
        }
        self.workspaces.clear();
        self.teams.clear();
        self.bearer = None;
        self.device = None;
    }

    fn clear_secrets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [&self.password, &self.account_code, &self.code] {
            set(input, "", window, cx);
        }
        self.mode = Mode::SignIn;
        self.recovery.close();
    }

    fn focus_credentials(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if !self.by_password() {
            return;
        }
        let first = if self.user.read(cx).value().is_empty() { &self.user } else { &self.password };
        first.update(cx, |input, cx| input.focus(window, cx));
    }

    /// Back from the code, or out of a provider's sign-in, to the first fields.
    fn start_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(window, cx);
        self.focus_credentials(window, cx);
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start_over(window, cx);
        if self.back {
            cx.emit(LoginEvent::Cancel);
        }
    }

    /// The address, the username and the password are typed here.
    fn by_password(&self) -> bool {
        !by_provider(self.kind) && self.kind != ServerKind::Kchat
    }

    /// Nothing may be typed or asked while an answer is awaited.
    fn locked(&self) -> bool {
        self.busy || self.recovery.busy
    }

    fn choose_kind(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = kind_at(row) else {
            // The page keeps the kind it had.
            let row = row_of(self.kind);
            self.kinds.update(cx, |kinds, cx| {
                kinds.set_selected_index(Some(IndexPath::default().row(row)), window, cx);
            });
            return self.link_whatsapp(window, cx);
        };
        if kind == self.kind {
            return;
        }
        self.kind = kind;
        self.error = None;
        self.stop_provider();
        self.server_changed(window, cx);
    }

    fn link_whatsapp(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = crate::whatsapp_link::open(window, cx);
        cx.subscribe_in(&link, window, |_, _, info: &SessionInfo, _, cx| {
            secrets::set_active(info);
            cx.emit(LoginEvent::SignedIn(Box::new(info.clone())));
        })
        .detach();
    }

    /// One tap on the unicorn; the ninth shows the experimental kinds.
    fn tap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.taps.tap(self.since.elapsed().as_millis() as u64) {
            // Shown even when the device refuses the setting: this session asked for it.
            let _ = experimental::set_enabled(true);
            self.set_experimental(true, window, cx);
        }
    }

    fn hide_experimental(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hiding_failed = experimental::set_enabled(false).is_err();
        if !self.hiding_failed {
            self.set_experimental(false, window, cx);
        }
        cx.notify();
    }

    fn set_experimental(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.experimental = shown;
        self.hiding_failed = false;
        let kind = if !shown && by_provider(self.kind) { ServerKind::Auto } else { self.kind };
        fill(&self.kinds, kind_labels(shown), row_of(kind), window, cx);
        self.choose_kind(row_of(kind), window, cx);
        cx.notify();
    }

    fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        set(&self.account_code, "", window, cx);
        self.look_for_recovery_email(cx);
        cx.notify();
    }

    /// The address to sign in to: for kChat the server picked, else its directory.
    fn address(&self, cx: &App) -> String {
        if self.kind != ServerKind::Kchat {
            return self.server.read(cx).value().to_string();
        }
        let picked = self.teams.get(picked(&self.team, cx)).map(|(_, url)| url.clone());
        picked.unwrap_or_else(|| rv_core::mattermost::KCHAT_DIRECTORY.to_owned())
    }

    fn fail(&mut self, error: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.busy = false;
        self.error = Some(error.into());
        cx.notify();
    }

    /// Fills the form and submits it, for the smoke run.
    pub fn sign_in_as(&mut self, [server, user, password]: [String; 3], window: &mut Window, cx: &mut Context<Self>) {
        set(&self.server, server, window, cx);
        set(&self.user, user, window, cx);
        set(&self.password, password, window, cx);
        self.submit(window, cx);
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked() || self.attempt.is_some() {
            return;
        }
        self.error = None;
        match (&self.step, self.kind) {
            (Step::Factor(_), _) => self.submit_factor(window, cx),
            (Step::Code(..), _) => self.submit_password(window, cx),
            (_, ServerKind::Teams) => self.sign_in_to_teams(window, cx),
            (_, ServerKind::Slack) if self.slack.is_some() => self.open_workspace(window, cx),
            (_, ServerKind::Slack) => self.sign_in_to_slack(window, cx),
            (_, ServerKind::Kchat) if self.bearer.is_none() => self.sign_in_to_infomaniak(window, cx),
            _ => self.submit_password(window, cx),
        }
        cx.notify();
    }

    /// The password, or the code asked after it.
    fn submit_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (pending, two_factor) = if let Step::Code(pending, method) = &self.step {
            (pending.clone(), Some(session::two_factor_code(method, &self.code.read(cx).value())))
        } else {
            let Some(server) = session::normalize_server(&self.address(cx)) else {
                return self.fail(t("login.bad_server"), cx);
            };
            let password = self.bearer.clone().unwrap_or_else(|| self.password.read(cx).value().to_string());
            let user = self.user.read(cx).value().trim().to_owned();
            (Pending { server, kind: self.kind, user, password }, None)
        };
        let asking = two_factor.is_some();
        let account_code = Some(self.account_code.read(cx).value().trim().to_owned());
        let mode = if asking { Mode::SignIn } else { self.mode };
        let attempt = sign_in::Attempt {
            server: pending.server.clone(),
            kind: pending.kind,
            user: pending.user.clone(),
            password: pending.password.clone(),
            two_factor,
            invitation: account_code.clone().filter(|_| mode == Mode::Create),
            recovery_code: account_code.filter(|_| mode == Mode::Recover),
        };
        self.busy = true;
        let generation = self.generation;
        cx.work_in(window, sign_in::sign_in(attempt), move |this, answer, window, cx| {
            if this.generation != generation {
                return;
            }
            this.busy = false;
            cx.notify();
            match answer {
                Ok(Outcome::Session(info)) => this.keep(*info, true, window, cx),
                Ok(Outcome::Native(prepared)) => match *prepared {
                    Prepared::Authenticated(record, proof) => this.install(*record, proof, window, cx),
                    Prepared::Challenge(saved) => {
                        this.clear_secrets(window, cx);
                        this.ask_factor(saved, window, cx);
                    }
                },
                Err(error) => this.refused(error, pending, asking, mode == Mode::Recover, window, cx),
            }
        });
    }

    fn refused(
        &mut self,
        error: RestError,
        pending: Pending,
        asking: bool,
        recovering: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(challenge) = error.two_factor {
            if challenge.method == "email" && !challenge.code_generated {
                let (server, user) = (pending.server.clone(), pending.user.clone());
                crate::ui::fire(async move { session::request_email_code(&server, &user).await });
            }
            self.step = Step::Code(pending, challenge.method);
            self.prepare_code(window, cx);
            self.error = asking.then(|| t("login.bad_code").into());
            return;
        }
        if error.error.as_deref() == Some(KCHAT_SEVERAL_SERVERS) {
            return self.offer_kchat_servers(pending.password, window, cx);
        }
        if error.status == 401 && self.kind == ServerKind::Kchat {
            self.bearer = None;
            self.teams.clear();
            self.error = Some(t("login.kchat_token_rejected").into());
            return;
        }
        self.error = Some(describe(&error, asking, recovering).into());
    }

    /// Signed in: saved, then opened by the window. `server` is remembered as
    /// one to sign in to by its address.
    fn keep(&mut self, info: SessionInfo, server: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_secrets(window, cx);
        self.busy = true;
        if server {
            sign_in::remember(&info);
        } else {
            secrets::set_active(&info);
        }
        let generation = self.generation;
        let saved = info.clone();
        cx.work_in(window, async move { secrets::save(&saved).await }, move |this, (), window, cx| {
            if this.generation == generation {
                this.leave(window, cx);
                cx.emit(LoginEvent::SignedIn(Box::new(info)));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_kind_is_the_row_it_was_chosen_at() {
        for row in 0..8 {
            assert_eq!(kind_at(row).map(row_of), (row != 5).then_some(row));
        }
        assert_eq!(kind_labels(false).len(), 5);
        assert_eq!(kind_labels(true)[5], WHATSAPP);
        assert_eq!(kind_labels(true)[row_of(ServerKind::Teams)], t("login.kind_teams"));
    }
}
