//! A newer release of the app, offered in a card of the sidebar. Finding and
//! installing it is `rv_desktop::updater`.

use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::progress::Progress;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::update::{Platform, Release};
use rv_desktop::i18n::{t, tf};
use rv_desktop::on_tokio;
pub use rv_desktop::updater::*;

use crate::style::{self, fs, readable};
use crate::ui::{Tasks, action_button, icon_button};
use crate::{background, links, window};

#[derive(Debug, Clone, PartialEq)]
enum State {
    Offered,
    /// How much is there, of 1.
    Downloading(f64),
    /// In place: the button restarts the app.
    Replaced,
    /// Left to the user, or failed: the key of what the card says.
    Told(&'static str),
}

pub struct Card {
    release: Release,
    state: State,
}

/// Shows `release` in the sidebar.
pub fn present(release: Release, cx: &mut App) {
    let Some(chat) = window::chat(cx) else { return };
    let card = cx.new(|_| Card { release, state: State::Offered });
    chat.update(cx, |chat, cx| {
        chat.notice = Some(card.into());
        cx.notify();
    });
}

/// At startup: the cached offer at once, a fresh check when one is due.
pub fn startup(cx: &mut App) {
    let _ = running_file();
    if !automatic() {
        return;
    }
    let (shown, due) = offered();
    if let Some(release) = shown.clone() {
        cx.defer(move |cx| present(release, cx));
    }
    if !due {
        return;
    }
    cx.spawn(async move |cx| {
        if let Err(error) = on_tokio(check()).await {
            eprintln!("Update check failed: {error}");
            return;
        }
        if let Some(release) = offered().0.filter(|release| shown.as_ref() != Some(release)) {
            cx.update(|cx| present(release, cx));
        }
    })
    .detach();
}

impl Card {
    pub fn title(&self) -> String {
        match &self.state {
            State::Offered => tf("update.available", &[("version", &self.release.version)]),
            State::Downloading(done) => {
                tf("update.downloading", &[("percent", &((done * 100.).round() as u32).to_string())])
            }
            State::Replaced => t("update.installed").to_owned(),
            State::Told(key) => t(key).to_owned(),
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        dismiss(&self.release.version);
        let Some(chat) = window::chat(cx) else { return };
        cx.defer(move |cx| {
            chat.update(cx, |chat, cx| {
                chat.notice = None;
                cx.notify();
            });
        });
    }

    /// The main button: installs, or restarts the app once that is done.
    pub fn act(&mut self, cx: &mut Context<Self>) {
        match self.state {
            State::Downloading(_) => {}
            State::Replaced => {
                if relaunch() {
                    background::quit(cx);
                }
            }
            State::Offered | State::Told(_) => self.install(cx),
        }
    }

    fn install(&mut self, cx: &mut Context<Self>) {
        self.state = State::Downloading(0.);
        cx.notify();
        let (progress, mut steps) = tokio::sync::watch::channel(0.);
        cx.spawn(async move |this, cx| {
            while steps.changed().await.is_ok() {
                let done = *steps.borrow_and_update();
                let shown = this.update(cx, |this, cx| {
                    if matches!(this.state, State::Downloading(_)) {
                        this.state = State::Downloading(done);
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    return;
                }
            }
        })
        .detach();
        let release = self.release.clone();
        let work = async move {
            install(&release, move |done| {
                let _ = progress.send(done);
            })
            .await
        };
        // The card may be closed meanwhile: the installer is still opened.
        let card = cx.entity();
        cx.work(work, move |this, outcome, cx| {
            this.state = match outcome {
                Ok(Installed::Replaced) => State::Replaced,
                Ok(Installed::InstallerStarted) => {
                    background::quit(cx);
                    State::Offered
                }
                Ok(Installed::Image(image)) => {
                    cx.open_with_system(&image);
                    State::Told("update.dmg")
                }
                Ok(Installed::Package(package)) => {
                    links::open_file(package, cx, move |_, opened, cx| {
                        if !opened {
                            let page = card.read(cx).release.page.clone();
                            links::open_uri(&page, cx);
                        }
                    });
                    State::Told("update.package")
                }
                Ok(Installed::Page) => {
                    links::open_uri(&this.release.page, cx);
                    State::Offered
                }
                Err(error) => {
                    eprintln!("Update failed: {error}");
                    State::Told("update.failed")
                }
            };
            cx.notify();
        });
    }
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = match self.state {
            State::Replaced => t("update.restart"),
            _ if Platform::current() == Some(Platform::MacosArm64) => t("update.download"),
            _ => t("update.install"),
        };
        let downloading = match self.state {
            State::Downloading(done) => Some(done as f32 * 100.),
            _ => None,
        };
        let close = icon_button("update-close", IconName::X, t("update.later")).xsmall();
        let install = action_button("update-install", label).text_size(fs(13.));
        let notes = Button::new("update-notes").ghost().small().label(t("update.notes")).text_size(fs(12.5));
        div()
            .id("update")
            .mx(px(8.))
            .my(px(6.))
            .px(px(12.))
            .py(px(10.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .rounded(px(16.))
            .border(px(1.5))
            .border_color(rgb(style::BORDER))
            .bg(rgb(style::CARD))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(fs(13.))
                            .font_weight(style::BLACK)
                            .text_color(rgb(style::TITLE))
                            .child(readable(self.title())),
                    )
                    .child(close.on_click(cx.listener(|this, _, _, cx| this.dismiss(cx)))),
            )
            .children(downloading.map(|done| Progress::new("update-progress").value(done)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        install
                            .when(downloading.is_some(), |button| button.opacity(0.5).cursor_default())
                            .on_click(cx.listener(|this, _, _, cx| this.act(cx))),
                    )
                    .child(notes.on_click(cx.listener(|this, _, _, cx| links::open_uri(&this.release.page, cx)))),
            )
    }
}
