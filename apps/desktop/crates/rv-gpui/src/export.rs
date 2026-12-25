//! "Export chat": a choice of media, a save dialog, the progress, then the
//! end: complete, or incomplete with its reason and the partial file kept
//! under a partial name or deleted.
//! Escape and a click outside the progress ask before stopping, as its
//! Cancel does: stopping drops what was read so far.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::{DialogFooter, DialogId};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::export::{self, Done, Job, PrivateRoom, Progress};
use rv_core::i18n::{export_reason, tf, tn};
use rv_core::provider::Chat;
use rv_desktop::i18n::t;

use crate::assets::icon;
use crate::media::download_path;
use crate::rows::note;
use crate::style::{self, fs};
use crate::ui::Tasks;

/// Asks with or without media, then where, then exports `rid`.
pub fn start(chat: Chat, rid: &str, title: &str, private: Option<PrivateRoom>, window: &mut Window, cx: &mut App) {
    let (rid, title) = (rid.to_owned(), title.to_owned());
    window.open_dialog(cx, move |dialog, window, _| {
        let choice = |media: bool| {
            let (chat, rid, title, private) = (chat.clone(), rid.clone(), title.clone(), private.clone());
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                window.close_dialog(cx);
                choose_file(chat.clone(), rid.clone(), &title, media, private.clone(), window, cx);
            }
        };
        dialog
            .title(t("export.title"))
            .w(px(460.).min(window.viewport_size().width - px(32.)))
            .overlay_closable(true)
            .child(div().text_size(fs(14.)).text_color(rgb(style::TEXT)).child(t("export.choose")))
            .footer(
                DialogFooter::new()
                    .child(
                        Button::new("cancel")
                            .label(t("export.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(Button::new("text").label(t("export.without_media")).on_click(choice(false)))
                    .child(Button::new("media").primary().label(t("export.with_media")).on_click(choice(true))),
            )
    });
}

fn choose_file(
    chat: Chat,
    rid: String,
    title: &str,
    media: bool,
    private: Option<PrivateRoom>,
    window: &mut Window,
    cx: &mut App,
) {
    let name = export::file_name(title, media);
    let fallback = download_path(&name);
    let folder = fallback.parent().map(ToOwned::to_owned).unwrap_or_default();
    let chosen = cx.prompt_for_new_path(&folder, Some(&name));
    window
        .spawn(cx, async move |cx| {
            // Without a file chooser on this system, in the downloads.
            let dest = match chosen.await {
                Ok(Ok(Some(dest))) => dest,
                Ok(Ok(None)) => return,
                _ => fallback,
            };
            let _ = cx.update(|window, cx| run(chat, export::Request { rid, dest, media }, private, window, cx));
        })
        .detach();
}

enum Step {
    Running(Progress),
    Over(Done),
}

struct Export {
    /// None until the runtime started it.
    job: Option<Arc<Job>>,
    step: Step,
    phone: bool,
    /// The incomplete file was kept, or deleted.
    settled: bool,
    dialog: Option<DialogId>,
    /// "Stop the export?", closed when the export ends before the answer.
    question: Option<DialogId>,
}

fn run(chat: Chat, request: export::Request, private: Option<PrivateRoom>, window: &mut Window, cx: &mut App) {
    let phone = matches!(chat, Chat::WhatsApp(_));
    let view = cx.new(|cx| {
        cx.work_in(
            window,
            async move { export::start(chat, request, private) },
            |this: &mut Export, job, window, cx| {
                this.job = Some(job);
                this.follow(window, cx);
                cx.notify();
            },
        );
        Export {
            job: None,
            step: Step::Running(Progress::default()),
            phone,
            settled: false,
            dialog: None,
            question: None,
        }
    });
    let shown = view.clone();
    let id = window.open_dialog(cx, move |dialog, window, _| {
        let closing = shown.clone();
        dialog
            .title(t("export.title"))
            .w(px(420.).min(window.viewport_size().width - px(32.)))
            .overlay_closable(true)
            .on_cancel(move |_, window, cx| closing.update(cx, |this, cx| this.may_close(window, cx)))
            .child(shown.clone())
    });
    view.update(cx, |view, _| view.dialog = Some(id));
}

fn file_label(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `12 messages`, and how far back it is.
fn progress_words(progress: &Progress) -> (String, Option<String>) {
    let date = (progress.oldest_ts > 0)
        .then(|| rv_core::timeline::local(progress.oldest_ts).format("%d/%m/%Y").to_string())
        .map(|date| tf("export.oldest", &[("date", &date)]));
    (tn("export.count", progress.messages as i64), date)
}

impl Export {
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(job) = self.job.clone() else { return };
        if let Some(done) = job.done() {
            if let Some(question) = self.question.take() {
                window.close_dialog_by_id(question, cx);
            }
            if done.reason.as_deref() == Some(export::CANCELLED) {
                return self.close(window, cx);
            }
            self.step = Step::Over(done);
            return cx.notify();
        }
        self.step = Step::Running(job.progress());
        cx.notify();
        let changed = async move {
            let _ = tokio::time::timeout(Duration::from_secs(1), job.changed()).await;
        };
        cx.work_in(window, changed, |this: &mut Self, (), window, cx| this.follow(window, cx));
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.dialog.take() {
            window.close_dialog_by_id(dialog, cx);
        }
    }

    /// Whether a click outside or Escape closes it. Running, they ask first;
    /// an incomplete file still on screen is kept under its partial name,
    /// never under the complete one.
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match &self.step {
            Step::Running(_) => {
                self.ask_to_stop(window, cx);
                false
            }
            Step::Over(done) => {
                let path = PathBuf::from(&done.path);
                if !done.complete && !done.path.is_empty() {
                    self.keep(&path);
                }
                true
            }
        }
    }

    fn keep(&mut self, path: &Path) {
        if !std::mem::replace(&mut self.settled, true)
            && let Err(error) = export::keep_partial(path)
        {
            eprintln!("Incomplete export not renamed: {error}");
        }
    }

    /// Any other answer than "Stop" keeps it running.
    fn ask_to_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(job) = self.job.clone() else { return };
        cx.defer_in(window, move |this, window, cx| {
            if job.done().is_some() {
                return;
            }
            let question = window.open_dialog(cx, move |dialog, window, _| {
                let job = job.clone();
                dialog
                    .title(t("export.stop_heading"))
                    .w(px(420.).min(window.viewport_size().width - px(32.)))
                    .overlay_closable(true)
                    .child(div().text_size(fs(14.)).text_color(rgb(style::TEXT)).child(t("export.stop_body")))
                    .footer(
                        DialogFooter::new()
                            .child(
                                Button::new("continue")
                                    .label(t("export.continue"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(Button::new("stop").danger().label(t("export.stop")).on_click(
                                move |_, window, cx| {
                                    window.close_dialog(cx);
                                    job.cancel();
                                },
                            )),
                    )
            });
            this.question = Some(question);
        });
    }

    fn over(&self, done: &Done, cx: &mut Context<Self>) -> Div {
        let count = tn("export.count", done.messages as i64);
        let missing = (done.missing_media > 0).then(|| tn("export.missing_media", done.missing_media as i64));
        let reason = export_reason(done.reason.as_deref().unwrap_or_default(), self.phone);
        let path = PathBuf::from(&done.path);
        let incomplete = !done.complete && !done.path.is_empty();
        let (picture, color, title, body) = if done.complete {
            let body = tf("export.done_body", &[("count", &count), ("file", &file_label(&path))]);
            (IconName::CircleCheck, style::ONLINE, "export.done", body)
        } else if incomplete {
            let body = tf("export.incomplete_body", &[("reason", &reason), ("count", &count)]);
            (IconName::TriangleAlert, style::YELLOW, "export.incomplete", body)
        } else {
            (IconName::CircleX, style::DANGER, "export.failed", reason)
        };
        let close = Button::new("close")
            .label(t("export.close"))
            .when(done.complete, |button| button.primary())
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let kept = path.clone();
        let keep = Button::new("keep").primary().label(t("export.keep_partial")).on_click(cx.listener(
            move |this, _, window, cx| {
                this.keep(&kept);
                this.close(window, cx);
            },
        ));
        let delete = Button::new("delete").danger().label(t("export.delete")).on_click(cx.listener(
            move |this, _, window, cx| {
                if !std::mem::replace(&mut this.settled, true)
                    && let Err(error) = std::fs::remove_file(&path)
                {
                    eprintln!("Incomplete export not deleted: {error}");
                }
                this.close(window, cx);
            },
        ));
        column()
            .child(icon(picture).size(px(44.)).text_color(rgb(color)))
            .child(heading(t(title)))
            .child(note(body).text_center())
            .children(missing.map(|missing| note(missing).text_center()))
            .map(|column| {
                let buttons = div().flex().gap(px(8.)).mt(px(6.));
                column.child(if incomplete { buttons.child(delete).child(keep) } else { buttons.child(close) })
            })
    }
}

fn column() -> Div {
    div().flex().flex_col().items_center().gap(px(10.)).py(px(8.))
}

fn heading(words: &'static str) -> Div {
    div().text_size(fs(17.)).font_weight(style::BLACK).text_color(rgb(style::TITLE)).child(words)
}

impl Render for Export {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let progress = match &self.step {
            Step::Over(done) => return self.over(done, cx),
            Step::Running(progress) => progress,
        };
        let (count, oldest) = progress_words(progress);
        column()
            .child(Spinner::new().color(rgb(style::PINK).into()))
            .child(heading(t("export.running")))
            .child(div().text_size(fs(14.)).text_color(rgb(style::TEXT)).child(count))
            .children(oldest.map(note))
            .child(
                Button::new("cancel")
                    .label(t("export.cancel"))
                    .on_click(cx.listener(|this, _, window, cx| this.ask_to_stop(window, cx))),
            )
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn the_progress_names_a_date_once_there_is_one() {
        assert_eq!(progress_words(&Progress::default()).1, None);
        let far = Progress { messages: 12, oldest_ts: 1_790_000_000_000 };
        let (count, date) = progress_words(&far);
        assert!(count.contains("12"));
        assert!(date.is_some_and(|date| date.contains("2026")));
    }

    #[test]
    fn a_file_is_named_without_its_folder() {
        assert_eq!(file_label(Path::new("/home/me/Chat.zip")), "Chat.zip");
    }
}
