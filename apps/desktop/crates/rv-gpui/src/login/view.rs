//! How the sign-in page looks.

use std::ops::Range;

use gpui_kit::assets::IconName;
use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::InputState;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::select::Select;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::ServerKind;
use rv_desktop::i18n::{t, tf};
use rv_desktop::sign_in::email_delivery_text;

use super::recovery::{can_send, status};
use super::{LoginPage, Mode, Picker, Step, by_provider};
use crate::assets::icon;
use crate::style::{self, fs, readable};
use crate::ui::{Pressable, icon_button, tip};
use crate::widgets;

/// Decorative starry sky, as fractions of the page: x, y, radius in pixels, colour, alpha.
const STARS: [(f32, f32, f32, u32, f32); 12] = [
    (0.08, 0.12, 5.0, 0xFFFFFF, 0.5),
    (0.83, 0.18, 6.0, 0xFFD44F, 0.7),
    (0.16, 0.33, 4.5, 0x33E0D1, 0.6),
    (0.90, 0.43, 5.5, 0xFFFFFF, 0.4),
    (0.07, 0.62, 5.0, 0xA68CFA, 0.55),
    (0.77, 0.74, 4.5, 0x33E0D1, 0.4),
    (0.30, 0.85, 4.0, 0xFFFFFF, 0.35),
    (0.62, 0.08, 4.5, 0xA68CFA, 0.5),
    (0.40, 0.22, 3.5, 0xFFFFFF, 0.35),
    (0.95, 0.88, 5.0, 0xFFD44F, 0.6),
    (0.22, 0.95, 4.5, 0xA68CFA, 0.5),
    (0.68, 0.55, 3.5, 0xFFFFFF, 0.3),
];

fn sky() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds, (), window, _| {
            for (x, y, radius, color, alpha) in STARS {
                let center = bounds.origin + point(bounds.size.width * x, bounds.size.height * y);
                let (tip, waist) = (radius * 1.4, radius * 1.4 * 0.18);
                let at = |x: f32, y: f32| center + point(px(x), px(y));
                let mut path = PathBuilder::fill();
                path.move_to(at(0., -tip));
                for (to, curve) in [
                    ((tip, 0.), (waist, -waist)),
                    ((0., tip), (waist, waist)),
                    ((-tip, 0.), (-waist, waist)),
                    ((0., -tip), (-waist, -waist)),
                ] {
                    let curve = at(curve.0, curve.1);
                    path.cubic_bezier_to(at(to.0, to.1), curve, curve);
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, style::alpha(color, alpha));
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

fn note(text: impl Into<SharedString>) -> Div {
    div().text_size(fs(14.)).child(readable(text.into()))
}

fn detail(text: impl Into<SharedString>) -> Div {
    div().flex_none().text_size(fs(12.)).text_color(rgb(style::MUTED)).child(readable(text.into()))
}

fn problem(text: impl Into<SharedString>) -> impl IntoElement {
    let text: SharedString = text.into();
    div()
        .id("problem")
        .role(Role::Alert)
        .aria_label(text.clone())
        .text_size(fs(14.))
        .font_weight(style::BOLD)
        .text_color(rgb(style::DANGER))
        .child(readable(text))
}

/// Where the values of a sentence stand in it.
fn places(text: &str, values: [&str; 2]) -> [Range<usize>; 2] {
    values.map(|value| text.find(value).map_or(0..0, |at| at..at + value.len()))
}

/// Microsoft's page and the code to enter there.
fn device(url: &str, code: &str) -> impl IntoElement {
    let text = tf("teams.deviceCode", &[("url", url), ("code", code)]);
    let [link, bold] = places(&text, [url, code]);
    let styled = StyledText::new(text).with_highlights([
        (link.clone(), HighlightStyle { color: Some(rgb(style::LINK).into()), ..Default::default() }),
        (bold, FontWeight::BLACK.into()),
    ]);
    let (page, copied) = (url.to_owned(), code.to_owned());
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .ml(px(14.))
        .text_size(fs(14.))
        .child(div().flex_1().min_w_0().child(InteractiveText::new("device", styled).on_click(
            vec![link],
            move |_, _, cx| {
                crate::links::open_uri(&page, cx);
            },
        )))
        .child(icon_button("copy-code", IconName::Copy, t("actions.copy")).on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
        }))
}

impl LoginPage {
    fn field(&self, caption: &'static str, input: &Entity<InputState>, window: &Window, cx: &App) -> Div {
        let field = widgets::field(input).aria_label(caption).disabled(self.locked());
        widgets::captioned(caption, widgets::pill(input, window, cx).child(field))
    }

    fn picker(&self, id: &'static str, caption: &'static str, picker: &Picker) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .ml(px(14.))
            .child(detail(caption))
            .child(self.select(id, caption, picker))
    }

    fn select(&self, id: &'static str, caption: &'static str, picker: &Picker) -> Div {
        let select = Select::new(picker).id(id).accessibility_label(caption).disabled(self.locked());
        div().flex_1().min_w_0().child(select)
    }

    fn hero(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .mb(px(10.))
            .child(
                div()
                    .id("unicorn")
                    .pressable(Role::Button)
                    .aria_label("🦄")
                    .px(px(17.))
                    .rounded(px(12.))
                    .hover(|unicorn| unicorn.bg(style::alpha(0xFFFFFF, 0.06)))
                    .text_size(px(46.))
                    .line_height(px(62.))
                    .child(readable("🦄"))
                    .on_click(cx.listener(|this, _, window, cx| this.tap(window, cx))),
            )
            .child(
                div().flex().gap(px(5.)).my(px(8.)).children(
                    [style::PINK, style::YELLOW, style::CYAN, style::VIOLET]
                        .map(|color| div().w(px(26.)).h(px(5.)).rounded(px(3.)).bg(rgb(color))),
                ),
            )
            .child(widgets::brand(32.))
            .child(
                div().text_center().text_size(fs(13.)).text_color(rgb(style::MUTED)).child(readable(t("login.slogan"))),
            )
    }

    fn known_servers(&self, cx: &mut Context<Self>) -> Div {
        div().flex().flex_wrap().gap(px(6.)).children(self.known.iter().enumerate().map(|(at, server)| {
            let host = url::Url::parse(server).ok().and_then(|url| url.host_str().map(str::to_owned));
            let host: SharedString = host.unwrap_or_else(|| server.clone()).into();
            let address = server.clone();
            div()
                .id(("known-server", at))
                .pressable(Role::Button)
                .aria_label(host.clone())
                .tooltip(tip(server.clone()))
                .px(px(12.))
                .py(px(3.))
                .rounded_full()
                .border_1()
                .border_color(rgb(style::BORDER))
                .bg(rgb(style::CARD))
                .hover(|chip| chip.bg(rgb(style::RAISED)))
                .cursor_pointer()
                .text_size(fs(12.5))
                .child(readable(host))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if this.locked() {
                        return;
                    }
                    super::set(&this.server, address.clone(), window, cx);
                    this.server_changed(window, cx);
                    this.user.update(cx, |user, cx| user.focus(window, cx));
                }))
        }))
    }

    /// "Create an account" and "Recover": one of them at most.
    fn account_modes(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(probe) = &self.probe else { return Vec::new() };
        [
            (probe.invitations, "create-account", "login.create_account", Mode::Create),
            (probe.recovery, "recover-account", "login.recover_account", Mode::Recover),
        ]
        .into_iter()
        .filter(|(offered, ..)| *offered)
        .map(|(_, id, label, mode)| {
            let check = Checkbox::new(id).label(t(label)).checked(self.mode == mode).disabled(self.locked());
            check
                .on_click(cx.listener(move |this, on: &bool, window, cx| {
                    this.set_mode(if *on { mode } else { Mode::SignIn }, window, cx);
                }))
                .into_any_element()
        })
        .collect()
    }

    fn recovery_email_box(&self, cx: &mut Context<Self>) -> Div {
        let view = self.recovery.view();
        let locked = self.locked();
        let requested = view.as_ref().is_some_and(|view| view.requested);
        let waits = view.as_ref().is_none_or(|view| view.retry_after_seconds > 0);
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(note(status(view.as_ref())))
            .when(view.as_ref().is_none_or(can_send), |form| {
                let label = t(if requested { "recovery_email.retry" } else { "recovery_email.send" });
                form.child(
                    Button::new("recovery-mail")
                        .label(label)
                        .disabled(locked || waits)
                        .on_click(cx.listener(|this, _, _, cx| this.recovery_email(false, cx))),
                )
            })
            .when(requested, |form| {
                form.child(
                    Button::new("forget-recovery-mail")
                        .label(t("recovery_email.forget"))
                        .disabled(locked)
                        .on_click(cx.listener(|this, _, _, cx| this.recovery_email(true, cx))),
                )
                .child(note(t("recovery_email.forget_help")))
            })
            .children(self.recovery.error.map(|error| problem(t(error))))
    }

    /// The help of a provider's sign-in, or what to do now.
    fn provider_status(&self) -> AnyElement {
        if let Some((url, code)) = &self.device {
            return device(url, code).into_any_element();
        }
        let text = t(if self.kind == ServerKind::Teams {
            "teams.deviceHelp"
        } else if self.slack.is_some() {
            "slack.chooseWorkspace"
        } else {
            "slack.browserHelp"
        });
        note(text).ml(px(14.)).into_any_element()
    }

    fn credentials(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let provider = by_provider(self.kind);
        let typed = self.by_password();
        let (user, password) = match self.mode {
            Mode::SignIn if self.probe.as_ref().is_some_and(|probe| probe.token) => ("login.user", "login.kchat_token"),
            Mode::SignIn => ("login.user", "login.password"),
            Mode::Create => ("login.username", "login.password"),
            Mode::Recover => ("login.username", "login.new_password"),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(self.hero(cx))
            .when(self.experimental, |form| {
                form.child(
                    Button::new("hide-experimental")
                        .label(t("slack.hide"))
                        .disabled(self.locked())
                        .on_click(cx.listener(|this, _, window, cx| this.hide_experimental(window, cx))),
                )
                .when(self.hiding_failed, |form| form.child(note(t("slack.unlockFailed"))))
            })
            .when(typed, |form| form.child(self.field(t("login.server"), &self.server, window, cx)))
            .child(self.picker("server-kind", t("login.kind"), &self.kinds))
            .when(provider, |form| form.child(self.provider_status()))
            .when(self.slack.is_some() && self.workspaces.len() > 1, |form| {
                form.child(self.picker("workspace", t("slack.workspace"), &self.workspace))
            })
            .when(!self.teams.is_empty(), |form| {
                form.child(self.picker("kchat-server", t("login.kchat_server"), &self.team))
            })
            .children(self.probe.as_ref().map(|probe| {
                let color = if probe.bad { style::DANGER } else { style::ONLINE };
                div()
                    .id("probe")
                    .role(Role::Status)
                    .aria_label(probe.text.clone())
                    .ml(px(14.))
                    .text_size(fs(12.5))
                    .text_color(rgb(color))
                    .child(readable(probe.text.clone()))
            }))
            .when(!self.known.is_empty(), |form| form.child(self.known_servers(cx)))
            .when(typed, |form| {
                form.child(self.field(t(user), &self.user, window, cx))
                    .child(self.field(t(password), &self.password, window, cx))
                    .children(self.account_modes(cx))
            })
            .when(self.mode != Mode::SignIn, |form| {
                let (caption, help) = match self.mode {
                    Mode::Recover => ("login.recovery_code", "login.recovery_help"),
                    _ => ("login.invitation", "login.invitation_help"),
                };
                form.child(self.field(t(caption), &self.account_code, window, cx)).child(note(t(help)))
            })
            .when(self.recovery.shown, |form| form.child(self.recovery_email_box(cx)))
    }

    /// The code asked after the password.
    fn code_step(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let method = self.method(cx).unwrap_or_default();
        let (caption, intro, secret) = match method {
            "email" => ("login.code_email", "login.intro_email", false),
            "password" => ("login.code_password", "login.intro_password", true),
            "recovery_code" => ("login.code_recovery_code", "login.intro_recovery_code", true),
            _ => ("login.code_totp", "login.intro_totp", false),
        };
        let saved = match &self.step {
            Step::Factor(saved) => Some(saved),
            _ => None,
        };
        let mail = saved.filter(|_| method == "email");
        let resend = self.rocket_email().is_some()
            || mail.and_then(|s| s.email.as_ref()).is_some_and(|sent| sent.status.is_some());
        let field = widgets::field(&self.code).aria_label(t(caption)).disabled(self.locked()).when(!secret, |field| {
            field.font_family(style::DISPLAY).font_weight(style::BOLD).text_size(fs(26.)).h(px(42.))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .id("back")
                    .pressable(Role::Button)
                    .aria_label(t("login.sign_in"))
                    .self_start()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .font_family(style::DISPLAY)
                    .font_weight(style::BOLD)
                    .cursor_pointer()
                    .child(div().text_size(fs(26.)).text_color(rgb(style::VIOLET)).child(readable("‹")))
                    .child(div().text_size(fs(17.)).child(readable(t("login.sign_in"))))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if !this.locked() {
                            this.start_over(window, cx);
                        }
                    })),
            )
            .child(div().mt(px(6.)).flex().justify_center().child(icon(IconName::Shield).size(px(34.))))
            .child(
                div()
                    .text_center()
                    .font_family(style::DISPLAY)
                    .font_weight(style::BOLD)
                    .text_size(fs(21.))
                    .child(readable(t("login.magic"))),
            )
            .child(div().text_center().text_size(fs(13.)).text_color(rgb(style::MUTED)).child(readable(t(intro))))
            .when(saved.is_some_and(|saved| saved.challenge.methods.len() > 1), |step| {
                step.child(div().flex().child(self.select("factor", t("login.magic"), &self.methods)))
            })
            .when_some(mail, |step, saved| {
                let sent = saved.email.as_ref();
                let send = t(if sent.is_some() { "email.resume_delivery" } else { "email.send_code" });
                step.child(
                    Button::new("send-mail")
                        .label(send)
                        .disabled(self.locked())
                        .on_click(cx.listener(|this, _, window, cx| this.send_mail(false, window, cx))),
                )
                .child(note(email_delivery_text(sent)))
            })
            .when(resend, |step| {
                step.child(
                    Button::new("resend-mail")
                        .label(t("email.resend_code"))
                        .disabled(self.locked())
                        .on_click(cx.listener(|this, _, window, cx| this.send_mail(true, window, cx))),
                )
            })
            .child(widgets::captioned(t(caption), widgets::pill(&self.code, window, cx).child(field)).mt(px(14.)))
            .when(saved.is_some_and(|saved| saved.pending.is_some()), |step| step.child(note(t("login.factor_resume"))))
    }

    fn action(&self) -> &'static str {
        t(match (&self.step, self.kind, self.mode) {
            _ if self.busy => "login.signing_in",
            (Step::Code(..) | Step::Factor(_), ..) => "login.confirm",
            (_, ServerKind::Teams, _) => "teams.signIn",
            (_, ServerKind::Slack, _) if self.slack.is_some() => "slack.continue",
            (_, ServerKind::Slack, _) => "slack.signIn",
            (_, ServerKind::Kchat, _) if self.bearer.is_none() => "login.infomaniak",
            (_, _, Mode::Recover) => "login.reset_password",
            (_, _, Mode::Create) => "login.create_account",
            _ => "login.sign_in",
        })
    }

    /// Stops a provider's sign-in, or goes back to the account that was open.
    fn cancel_button(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let stops = self.attempt.is_some() || self.slack.is_some();
        let label = t(if stops { "actions.cancel" } else { "login.cancel_add" });
        (stops || self.back).then(|| {
            Button::new("cancel-sign-in")
                .ghost()
                .label(label)
                .disabled(!stops && self.locked())
                .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx)))
        })
    }
}

impl Render for LoginPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let form = match self.step {
            Step::Credentials => self.credentials(window, cx),
            _ => self.code_step(window, cx),
        };
        let ready = !self.locked() && self.attempt.is_none();
        let column = div()
            .w_full()
            .max_w(px(400.))
            .px(px(26.))
            .py(px(32.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(form)
            .children(self.error.clone().map(problem))
            .child(
                widgets::cta("sign-in", self.action(), ready)
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            )
            .children(self.cancel_button(cx));
        div()
            .size_full()
            .relative()
            .child(sky())
            .child(
                div()
                    .id("login")
                    .role(Role::ScrollView)
                    .size_full()
                    .track_scroll(&self.scroll)
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(div().my_auto().w_full().flex().justify_center().child(column)),
            )
            .vertical_scrollbar(&self.scroll)
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn the_link_and_the_code_are_found_in_their_sentence() {
        let (url, code) = ("https://microsoft.com/devicelogin", "ABCD1234");
        let text = tf("teams.deviceCode", &[("url", url), ("code", code)]);
        let [link, bold] = places(&text, [url, code]);
        assert_eq!((&text[link], &text[bold]), (url, code));
        assert_eq!(places("nothing", [url, code]), [0..0, 0..0]);
    }
}
