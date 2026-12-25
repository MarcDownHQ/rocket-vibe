//! Files waiting in the composer before they are sent: a chip each (thumbnail,
//! name, type and size, remove), a click on it to preview, and the choice of
//! the images' quality. They leave with the text typed, as its caption.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::content::human_size;
use rv_desktop::i18n::t;
use rv_desktop::playback::Playback;

use crate::assets::icon;
use crate::attach::{Picked, mime_of};
use crate::media;
use crate::style::{self, fs, readable};
use crate::ui::{self, Pressable, Tasks, icon_button, tip};

/// The longest side of a thumbnail, and of a preview.
const THUMB: u32 = 160;
const PREVIEW: u32 = 1600;

struct Chip {
    id: u64,
    item: Picked,
    mime: String,
    detail: SharedString,
    thumb: Option<Arc<RenderImage>>,
    player: Option<Playback>,
}

#[derive(Default)]
struct Batch {
    chips: Vec<Chip>,
    original: bool,
}

#[derive(Default)]
pub struct Staged {
    now: Batch,
    key: String,
    /// Files staged for one room or thread wait there while another is open.
    parked: HashMap<String, Batch>,
    made: u64,
    listening: Option<Task<()>>,
}

/// The file's kind as people know it: its extension, else the MIME subtype.
fn kind_label(name: &str, mime: &str) -> String {
    let extension = std::path::Path::new(name).extension().and_then(|e| e.to_str()).filter(|e| e.len() <= 5);
    let subtype = mime.rsplit('/').next().unwrap_or(mime).trim_start_matches("x-");
    extension.unwrap_or(subtype).to_uppercase()
}

impl Staged {
    fn chip(&mut self, item: Picked, mime: String, cx: &mut Context<Self>) -> Chip {
        self.made += 1;
        let id = self.made;
        if mime.starts_with("image/") {
            let path = item.path.clone();
            let small = move || media::decode(&std::fs::read(path).ok()?, THUMB);
            cx.work(async move { tokio::task::spawn_blocking(small).await.ok().flatten() }, move |this, thumb, cx| {
                let batches = std::iter::once(&mut this.now).chain(this.parked.values_mut());
                if let Some(chip) = batches.flat_map(|batch| &mut batch.chips).find(|chip| chip.id == id) {
                    chip.thumb = thumb;
                    cx.notify();
                }
            });
        }
        let size = std::fs::metadata(&item.path).map(|m| human_size(m.len() as i64)).unwrap_or_default();
        let detail = format!("{} {size}", kind_label(&item.name, &mime)).into();
        Chip { id, item, mime, detail, thumb: None, player: None }
    }

    pub fn add(&mut self, picked: Vec<Picked>, cx: &mut Context<Self>) {
        for item in picked {
            let mime = mime_of(&item.path);
            let chip = self.chip(item, mime, cx);
            self.now.chips.push(chip);
        }
        cx.notify();
    }

    /// The room or thread typed to, as the last `switch` named it.
    pub fn place(&self) -> &str {
        &self.key
    }

    /// Files for a room or thread left meanwhile: they wait there.
    pub fn add_to(&mut self, place: &str, picked: Vec<Picked>, cx: &mut Context<Self>) {
        for item in picked {
            let mime = mime_of(&item.path);
            let chip = self.chip(item, mime, cx);
            self.parked.entry(place.to_owned()).or_default().chips.push(chip);
        }
    }

    /// The text typed too long for a message: it leads, with the quote it answers.
    pub fn add_first(&mut self, picked: Picked, cx: &mut Context<Self>) {
        let chip = self.chip(picked, rv_core::long_text::FILE_TYPE.to_owned(), cx);
        self.now.chips.insert(0, chip);
        cx.notify();
    }

    pub fn is_empty(&self) -> bool {
        self.now.chips.is_empty()
    }

    /// What goes, and whether images keep their original quality; the strip empties.
    pub fn take(&mut self, cx: &mut Context<Self>) -> (Vec<(Picked, String)>, bool) {
        let batch = std::mem::take(&mut self.now);
        self.now.original = batch.original;
        cx.notify();
        (batch.chips.into_iter().map(|chip| (chip.item, chip.mime)).collect(), batch.original)
    }

    /// Another room or thread is typed to.
    pub fn switch(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.key == key {
            return;
        }
        let previous = std::mem::replace(&mut self.key, key.to_owned());
        let mut batch = std::mem::take(&mut self.now);
        for chip in &mut batch.chips {
            chip.player = None;
        }
        if !batch.chips.is_empty() {
            self.parked.insert(previous, batch);
        }
        self.now = self.parked.remove(key).unwrap_or_default();
        cx.notify();
    }

    fn remove(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(at) = self.now.chips.iter().position(|chip| chip.id == id) {
            self.now.chips.remove(at).item.discard();
            cx.notify();
        }
    }

    /// Plays or pauses a staged sound.
    fn listen(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(chip) = self.now.chips.iter_mut().find(|chip| chip.id == id) else { return };
        match &mut chip.player {
            Some(player) => player.toggle(),
            None => match Playback::start(&chip.item.path) {
                Ok(player) => chip.player = Some(player),
                Err(error) => eprintln!("The staged sound does not play: {error}"),
            },
        }
        self.listening = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                let going = this.update(cx, |this, cx| {
                    let going = this.now.chips.iter_mut().filter_map(|chip| chip.player.as_mut()).any(|p| p.playing());
                    if !going {
                        cx.notify();
                    }
                    going
                });
                if !matches!(going, Ok(true)) {
                    return;
                }
            }
        }));
        cx.notify();
    }

    fn preview(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chip) = self.now.chips.iter().find(|chip| chip.id == id) else { return };
        if chip.mime.starts_with("audio/") {
            return self.listen(id, cx);
        }
        let (path, name) = (chip.item.path.clone(), chip.item.name.clone());
        if chip.thumb.is_none() {
            return cx.open_with_system(&path);
        }
        cx.work_in(
            window,
            async move {
                let picture = move || media::decode(&std::fs::read(path).ok()?, PREVIEW);
                tokio::task::spawn_blocking(picture).await.ok().flatten()
            },
            move |_, picture, window, cx| {
                if let Some(picture) = picture {
                    let view = cx.new(|_| Preview(picture));
                    ui::dialog(name, 900., view, window, cx);
                }
            },
        );
    }

    fn chip_view(&mut self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let chip = &mut self.now.chips[at];
        let id = chip.id;
        let audio = chip.mime.starts_with("audio/");
        let playing = chip.player.as_mut().is_some_and(Playback::playing);
        div()
            .id(("staged", id))
            .pressable(Role::Button)
            .aria_label(format!("{}, {}", chip.item.name, t("attach.preview")))
            .flex()
            .items_center()
            .gap(px(10.))
            .pl(px(6.))
            .pr(px(4.))
            .py(px(6.))
            .rounded(px(12.))
            .bg(rgb(style::SIDEBAR))
            .border_1()
            .border_color(rgb(style::BORDER))
            .hover(|chip| chip.border_color(rgb(style::VIOLET)))
            .cursor_pointer()
            .tooltip(tip(t("attach.preview")))
            .on_click(cx.listener(move |this, _, window, cx| this.preview(id, window, cx)))
            .child(
                div()
                    .flex_none()
                    .size(px(40.))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .bg(rgb(style::RAISED))
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|holder| match &chip.thumb {
                        Some(thumb) => {
                            holder.child(img(thumb.clone()).size(px(40.)).rounded(px(8.)).object_fit(ObjectFit::Cover))
                        }
                        None => holder.child(
                            icon(if audio { IconName::Music } else { IconName::FileText })
                                .size(px(22.))
                                .text_color(rgb(style::NAME)),
                        ),
                    }),
            )
            .child(
                div()
                    .max_w(px(190.))
                    .child(
                        div()
                            .truncate()
                            .text_ellipsis_middle()
                            .text_size(fs(13.5))
                            .font_weight(style::BOLD)
                            .child(readable(chip.item.name.clone())),
                    )
                    .child(div().text_size(fs(12.)).text_color(rgb(style::MUTED)).child(readable(chip.detail.clone()))),
            )
            .when(audio, |view| {
                let face = if playing { IconName::Pause } else { IconName::Play };
                view.child(icon_button(("staged-play", id), face, t("voice.play")).on_click(cx.listener(
                    move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.listen(id, cx);
                    },
                )))
            })
            .child(icon_button(("staged-remove", id), IconName::X, t("attach.remove")).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.remove(id, cx);
                },
            )))
            .into_any_element()
    }
}

impl Render for Staged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pictures = self.now.chips.iter().any(|chip| chip.mime.starts_with("image/"));
        let chips: Vec<AnyElement> = (0..self.now.chips.len()).map(|at| self.chip_view(at, cx)).collect();
        div().when(!chips.is_empty(), |strip| {
            strip
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(8.))
                .rounded(px(16.))
                .bg(rgb(style::CARD))
                .border(px(1.5))
                .border_color(rgb(style::BORDER))
                .child(div().flex().flex_wrap().gap(px(8.)).children(chips))
                .when(pictures, |strip| {
                    strip.child(
                        Checkbox::new("staged-original")
                            .label(t("attach.original"))
                            .checked(self.now.original)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.now.original = *checked;
                                cx.notify();
                            })),
                    )
                })
        })
    }
}

/// A staged picture, large.
struct Preview(Arc<RenderImage>);

impl Render for Preview {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let room = window.viewport_size().height - px(180.);
        div().flex().justify_center().child(img(self.0.clone()).max_w_full().max_h(room).object_fit(ObjectFit::Contain))
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_file_is_named_by_its_extension_else_by_its_type() {
        assert_eq!(kind_label("report.pdf", "application/pdf"), "PDF");
        assert_eq!(kind_label("archive", "application/x-tar"), "TAR");
        assert_eq!(kind_label("a.verylongone", "text/plain"), "PLAIN");
    }
}
