//! A file attached to a message: its name, its size and what can be done with
//! it. A sound plays in place, anything else opens in the app the system has
//! for it. A video has its own card (`video`).

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::Disableable;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::content::{FileAttachment, FileKind, human_size};
use rv_core::media::display_size;
use rv_desktop::i18n::{t, tf};
use tokio::sync::mpsc::unbounded_channel;

use crate::assets::icon;
use crate::controls::Controls;
use crate::gst_stream::{Stream, Track};
use crate::links;
use crate::media::{self, Provider, download_path, progress_text};
use crate::pictures;
use crate::previews::{self, Preview};
use crate::style::{self, fs, readable};
use crate::ui::{self, Pressable, Tasks, icon_button, tip};

/// The name a kind of file goes by.
pub fn symbol(kind: FileKind) -> IconName {
    match kind {
        FileKind::Audio => IconName::FileMusic,
        FileKind::Video => IconName::FilePlay,
        FileKind::Pdf | FileKind::Text => IconName::FileText,
        FileKind::Other => IconName::File,
    }
}

/// `2.4 MB · video/mp4`.
pub fn detail(file: &FileAttachment) -> String {
    [file.size.map(human_size), file.mime.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// Fetches the file on disk. `told` hears the bytes received so far.
pub fn fetch<T: 'static>(
    provider: &Provider,
    file: &FileAttachment,
    cx: &mut Context<T>,
    told: impl Fn(&mut T, u64, &mut Context<T>) + 'static,
    done: impl FnOnce(&mut T, Option<PathBuf>, &mut Context<T>) + 'static,
) {
    let (sender, mut received) = unbounded_channel::<u64>();
    let copy = media::local_copy(provider.clone(), file.clone(), move |bytes| {
        let _ = sender.send(bytes);
    });
    let copy = rv_desktop::runtime().spawn(copy);
    cx.spawn(async move |this, cx| {
        while let Some(bytes) = received.recv().await {
            if this.update(cx, |this, cx| told(this, bytes, cx)).is_err() {
                return;
            }
        }
        let path = copy.await.ok().flatten();
        let _ = this.update(cx, |this, cx| done(this, path, cx));
    })
    .detach();
}

pub struct FileCard {
    provider: Provider,
    file: FileAttachment,
    status: String,
    saving: bool,
    opening: bool,
    sound: Option<(Entity<Stream>, Entity<Controls>)>,
    preview: Option<Preview>,
    unfolded: bool,
}

impl FileCard {
    pub fn new(provider: Provider, file: FileAttachment, cx: &mut Context<Self>) -> Self {
        cx.work(previews::of(provider.clone(), file.clone()), |this: &mut Self, preview, cx| {
            this.preview = preview;
            cx.notify();
        });
        FileCard {
            status: detail(&file),
            provider,
            file,
            saving: false,
            opening: false,
            sound: None,
            preview: None,
            unfolded: false,
        }
    }

    fn progress(this: &mut Self, received: u64, cx: &mut Context<Self>) {
        this.status = progress_text(received, this.file.size);
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.saving = true;
        self.status = t("file.loading").to_owned();
        cx.notify();
        let name = self.file.title.clone();
        if let Provider::RocketChat(_) = self.provider {
            return fetch(&self.provider.clone(), &self.file.clone(), cx, Self::progress, move |_, cached, cx| {
                let copied = async move {
                    let path = download_path(&name);
                    tokio::fs::copy(cached?, &path).await.ok().map(|_| path)
                };
                cx.work(copied, Self::saved);
            });
        }
        // A native file goes straight to Downloads, never through the shared cache.
        let (provider, url) = (self.provider.clone(), self.file.url.clone());
        let saved = async move {
            let path = download_path(&name);
            provider.download(&url, &path).await.then_some(path)
        };
        cx.work(saved, Self::saved);
    }

    fn saved(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.saving = false;
        self.status = match path {
            Some(path) => {
                let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                tf("file.saved", &[("name", &name)])
            }
            None => t("actions.save_failed").to_owned(),
        };
        cx.notify();
    }

    fn open(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.opening = true;
        self.status = t("file.loading").to_owned();
        cx.notify();
        let window = window.window_handle();
        fetch(&self.provider.clone(), &self.file.clone(), cx, Self::progress, move |this, path, cx| {
            this.opening = false;
            cx.notify();
            let Some(path) = path else {
                this.status = t("file.failed").to_owned();
                return;
            };
            this.status = detail(&this.file);
            if this.file.kind == FileKind::Audio {
                let card = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| card.update(cx, |card, cx| card.play(path, window, cx)));
                });
            } else {
                this.launch(path, cx);
            }
        });
    }

    fn launch(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        links::open_file(path, cx, |this, opened, cx| {
            if !opened {
                this.status = t("file.no_app").to_owned();
                cx.notify();
            }
        });
    }

    fn play(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let stream = cx.new(|cx| Stream::open(path, Track::Audio, true, window, cx));
        cx.observe(&stream, |this, stream, cx| {
            if stream.read(cx).playing() && !this.provider.current(&this.file.url) {
                stream.update(cx, |stream, cx| stream.pause(cx));
                this.sound = None;
            }
            cx.notify();
        })
        .detach();
        let controls = cx.new(|cx| Controls::new(stream.clone(), cx));
        self.sound = Some((stream, controls));
        cx.notify();
    }

    fn page(&self, page: &std::sync::Arc<RenderImage>, path: &std::path::Path, cx: &mut Context<Self>) -> AnyElement {
        let real = page.size(0);
        let (most, high) = (previews::PAGE_WIDTH.into(), previews::PAGE_MAX_HEIGHT.into());
        let (width, height) = display_size(Some(real.width.0.into()), Some(real.height.0.into()), 120, most, high);
        let path = path.to_owned();
        pictures::room("page", width as f32, height as f32)
            .pressable(Role::Button)
            .aria_label(t("file.open"))
            .rounded(px(8.))
            .mb(px(4.))
            .bg(white())
            .cursor_pointer()
            .child(pictures::filling(page.clone()))
            .tooltip(tip(t("file.open")))
            .on_click(cx.listener(move |this, _, _, cx| this.launch(path.clone(), cx)))
            .into_any_element()
    }

    fn lines(&self, text: &rv_core::content::TextPreview, cx: &mut Context<Self>) -> AnyElement {
        let unfolded = self.unfolded;
        let words = t(if unfolded { "file.show_less" } else { "file.show_more" });
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(2.))
            .child(
                div()
                    .w_full()
                    .rounded(px(8.))
                    .bg(rgb(style::SIDEBAR))
                    .px(px(10.))
                    .py(px(8.))
                    .font_family(style::mono())
                    .text_size(fs(12.))
                    .line_height(fs(17.))
                    .child(Label::new(text.shown(unfolded)).selectable(true)),
            )
            .when(text.folds(), |lines| {
                lines.child(
                    div()
                        .id("fold")
                        .pressable(Role::Button)
                        .aria_label(words)
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(8.))
                        .text_size(fs(12.5))
                        .font_weight(style::BOLD)
                        .cursor_pointer()
                        .hover(|fold| fold.bg(rgb(style::BORDER)))
                        .child(readable(words))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.unfolded = !this.unfolded;
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }
}

/// A file's name over a line about it.
pub fn names(title: &str, status: &str) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(1.))
        .child(
            div()
                .truncate()
                .text_ellipsis_middle()
                .text_size(fs(14.))
                .line_height(fs(19.))
                .font_weight(style::BOLD)
                .child(readable(title.to_owned())),
        )
        .child(
            div()
                .text_size(fs(12.))
                .line_height(fs(16.))
                .text_color(rgb(style::MUTED))
                .min_h(fs(16.))
                .child(readable(status.to_owned())),
        )
}

impl Render for FileCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sound = self.file.kind == FileKind::Audio;
        let failed = self.sound.as_ref().is_some_and(|(stream, _)| stream.read(cx).failed());
        let busy = self.opening;
        let top = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(icon(symbol(self.file.kind)).size(px(26.)))
            .child(names(&self.file.title, &self.status))
            .child(
                icon_button("save", IconName::Download, t("actions.download"))
                    .disabled(self.saving)
                    .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
            )
            .when(self.sound.is_none(), |top| {
                top.child(
                    ui::action_button("open", t(if sound { "file.play" } else { "file.open" }))
                        .when(busy, |open| open.opacity(0.5))
                        .when(!busy, |open| open.on_click(cx.listener(|this, _, window, cx| this.open(window, cx)))),
                )
            });
        let (page, lines) = match self.preview.clone() {
            Some(Preview::Page(page, path)) => (Some(self.page(&page, &path, cx)), None),
            Some(Preview::Text(text)) => (None, Some(self.lines(&text, cx))),
            None => (None, None),
        };
        let controls = self.sound.as_ref().map(|(_, controls)| controls.clone());
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .text_color(rgb(style::TEXT))
            .children(page)
            .child(top)
            .children(lines)
            .children(controls.filter(|_| !failed))
            .when(failed, |card| {
                card.child(
                    div().text_size(fs(12.)).text_color(rgb(style::MUTED)).child(readable(t("video.unsupported"))),
                )
            })
    }
}
