//! The sign-in page. It owns a sign-in from its first field to the saved
//! account, which the window then opens.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::ServerKind;
use rv_core::rest::RestError;
use rv_core::session::{self, SessionInfo};
use rv_desktop::i18n::t;
use rv_desktop::{config_dir, secrets};

use crate::style::{self, fs};
use crate::ui::{Tasks, icon_button};
use crate::widgets;

pub enum LoginEvent {
    SignedIn(Box<SessionInfo>),
    /// Back to the account that was open.
    Cancel,
}

/// The sign-in going on: kept between its password and its second factor.
struct Pending {
    server: url::Url,
    kind: ServerKind,
    user: String,
    password: String,
    method: Option<String>,
}

pub struct LoginPage {
    server: Entity<InputState>,
    user: Entity<InputState>,
    password: Entity<InputState>,
    code: Entity<InputState>,
    kind: ServerKind,
    pending: Option<Pending>,
    /// Bumped when the page is left: an answer to an earlier sign-in is dropped.
    generation: u64,
    busy: bool,
    back: bool,
    error: Option<SharedString>,
    scroll: ScrollHandle,
}

impl EventEmitter<LoginEvent> for LoginPage {}

fn last_server_file() -> std::path::PathBuf {
    config_dir().join("last-server")
}

fn describe(error: &RestError, asking: bool) -> String {
    match error.status {
        0 => t("login.unreachable").to_owned(),
        401 if asking => t("login.bad_code").to_owned(),
        401 => t("login.rejected").to_owned(),
        _ => error.message.clone(),
    }
}

impl LoginPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let last = std::fs::read_to_string(last_server_file()).unwrap_or_default();
        let field = |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit(window, cx);
                }
            })
            .detach();
            input
        };
        let server = field("chat.example.com", window, cx);
        server.update(cx, |input, cx| input.set_value(last.trim().to_owned(), window, cx));
        let password = field("", window, cx);
        password.update(cx, |input, cx| input.set_masked(true, window, cx));
        LoginPage {
            server,
            user: field("", window, cx),
            password,
            code: field("", window, cx),
            kind: ServerKind::Auto,
            pending: None,
            generation: 0,
            busy: false,
            back: false,
            error: None,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn show(&mut self, error: Option<String>, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(window, cx);
        self.error = error.map(Into::into);
        self.back = back;
        self.server.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// The page is left: its secrets and whatever was going on with them.
    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.generation += 1;
        self.pending = None;
        self.busy = false;
        self.error = None;
        self.password.update(cx, |input, cx| input.set_value("", window, cx));
        self.code.update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    fn code_caption(&self) -> &'static str {
        match self.pending.as_ref().and_then(|pending| pending.method.as_deref()) {
            Some("email") => t("login.code_email"),
            Some("password") => t("login.code_password"),
            _ => t("login.code_totp"),
        }
    }

    fn asking(&self) -> bool {
        self.pending.as_ref().is_some_and(|pending| pending.method.is_some())
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let asking = self.asking();
        if !asking {
            let Some(server) = session::normalize_server(&self.server.read(cx).value()) else {
                self.error = Some(t("login.bad_server").into());
                return cx.notify();
            };
            self.pending = Some(Pending {
                server,
                kind: self.kind,
                user: self.user.read(cx).value().trim().to_owned(),
                password: self.password.read(cx).value().to_string(),
                method: None,
            });
        }
        let Some(pending) = &self.pending else { return };
        let (server, kind, user) = (pending.server.clone(), pending.kind, pending.user.clone());
        let password = pending.password.clone();
        let code = self.code.read(cx).value();
        let factor = pending.method.as_deref().map(|method| session::two_factor_code(method, &code));
        self.error = None;
        self.busy = true;
        cx.notify();
        let generation = self.generation;
        let sign_in = async move {
            let info = session::login_as(&server, kind, &user, &password, factor).await?;
            secrets::remember_server(&info.base_url);
            secrets::set_active(&info);
            secrets::save(&info).await;
            Ok::<_, RestError>(info)
        };
        cx.work_in(window, sign_in, move |this, answer, window, cx| {
            if this.generation != generation {
                return;
            }
            this.busy = false;
            cx.notify();
            match answer {
                Ok(info) => {
                    let _ = std::fs::write(last_server_file(), &info.base_url);
                    this.leave(window, cx);
                    cx.emit(LoginEvent::SignedIn(Box::new(info)));
                }
                Err(error) => match error.two_factor.as_ref().zip(this.pending.as_mut()) {
                    Some((challenge, pending)) => {
                        pending.method = Some(challenge.method.clone());
                        if challenge.method == "email" && !challenge.code_generated {
                            let (server, user) = (pending.server.clone(), pending.user.clone());
                            crate::ui::fire(async move { session::request_email_code(&server, &user).await });
                        }
                        this.error = asking.then(|| t("login.bad_code").into());
                        this.code.update(cx, |input, cx| input.focus(window, cx));
                    }
                    None => this.error = Some(describe(&error, asking).into()),
                },
            }
        });
    }
}

impl Render for LoginPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let asking = self.asking();
        let card = div()
            .w_full()
            .max_w(px(420.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(div().flex().justify_center().child(widgets::brand(34.)))
            .map(|card| {
                if asking {
                    return card.child(widgets::pill_field(self.code_caption(), &self.code, window, cx));
                }
                card.child(widgets::pill_field(t("login.server"), &self.server, window, cx))
                    .child(widgets::pill_field(t("login.user"), &self.user, window, cx))
                    .child(widgets::pill_field(t("login.password"), &self.password, window, cx))
            })
            .children(
                self.error.clone().map(|error| div().text_size(fs(14.)).text_color(rgb(style::DANGER)).child(error)),
            )
            .child(
                widgets::cta("sign-in", t("login.sign_in"), !self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            );
        div()
            .size_full()
            .relative()
            .child(
                div()
                    .id("login")
                    .size_full()
                    .track_scroll(&self.scroll)
                    .overflow_y_scroll()
                    .p(px(24.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(div().my_auto().w_full().flex().justify_center().child(card)),
            )
            .vertical_scrollbar(&self.scroll)
            .when(self.back, |page| {
                page.child(
                    div().absolute().top(px(12.)).left(px(12.)).child(
                        icon_button("login-back", IconName::ArrowLeft, t("login.cancel_add"))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(LoginEvent::Cancel))),
                    ),
                )
            })
    }
}
