//! A room's "Media and files": a grid of its images and videos, a list of
//! its other files, a page at a time as either is scrolled. Each opens
//! through the timeline's own viewer and file cards.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::media::ImageAttachment;
use rv_core::provider::Chat;
use rv_core::room_files::{RoomFile, RoomFileKind, RoomFilePage};
use rv_desktop::i18n::t;

use crate::assets::icon;
use crate::chat::ChatPage;
use crate::files::FileCard;
use crate::media::Provider;
use crate::pictures::{alone, remote};
use crate::rows::note;
use crate::style::{self, fs, readable};
use crate::ui::{self, Pressable, Tasks, icon_button, tip};
use crate::video::VideoCard;
use crate::{viewer, widgets};

const WIDTH: f32 = 560.;
const TILE: f32 = 112.;
const GAP: f32 = 4.;
/// Pages read on their own while the shown tab cannot scroll yet.
const AUTOMATIC_PAGES: u32 = 4;
/// How close to the end the next page is asked.
const AHEAD: f32 = 200.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Media,
    Files,
}

/// What a tab shows in place of its files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    List,
    Loading,
    Failed,
    Empty,
}

fn shown(count: usize, loading: bool, failed: bool) -> Shown {
    match (count, failed) {
        (0, true) => Shown::Failed,
        (0, _) if loading => Shown::Loading,
        (0, _) => Shown::Empty,
        _ => Shown::List,
    }
}

struct Gallery {
    chat: Chat,
    provider: Provider,
    rid: String,
    /// The page whose "Export chat" is offered here.
    exports: Option<WeakEntity<ChatPage>>,
    translation: Option<AnyView>,
    media: Vec<RoomFile>,
    files: Vec<(RoomFile, AnyView)>,
    next: Option<String>,
    loading: bool,
    failed: bool,
    automatic: u32,
    tab: Tab,
    media_scroll: ScrollHandle,
    files_scroll: ScrollHandle,
}

/// Opens it. `local`: the files already at hand (a Vibez private room's open
/// view), shown as they are instead of asking the account. `exports`: "Export
/// chat" in it, for a room with no information dialog.
pub fn open(
    _: &mut ChatPage,
    chat: Chat,
    rid: &str,
    local: Option<Vec<RoomFile>>,
    exports: bool,
    window: &mut Window,
    cx: &mut Context<ChatPage>,
) {
    let page = exports.then(|| cx.weak_entity());
    let gallery = cx.new(|cx| {
        let mut gallery = Gallery {
            translation: if exports && matches!(chat, Chat::WhatsApp(_)) {
                crate::translation::room_controls(chat.clone(), rid, cx)
            } else {
                None
            },
            provider: widgets::provider(&chat),
            chat,
            rid: rid.to_owned(),
            exports: page,
            media: Vec::new(),
            files: Vec::new(),
            next: None,
            loading: false,
            failed: false,
            automatic: 0,
            tab: Tab::Media,
            media_scroll: ScrollHandle::new(),
            files_scroll: ScrollHandle::new(),
        };
        match local {
            Some(files) => gallery.add(RoomFilePage { files, next: None }, cx),
            None => gallery.load(cx),
        }
        gallery
    });
    ui::dialog(t("gallery.title"), WIDTH, gallery, window, cx);
}

impl Gallery {
    fn scroll(&self) -> &ScrollHandle {
        match self.tab {
            Tab::Media => &self.media_scroll,
            Tab::Files => &self.files_scroll,
        }
    }

    fn count(&self) -> usize {
        match self.tab {
            Tab::Media => self.media.len(),
            Tab::Files => self.files.len(),
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.failed = false;
        let (chat, rid, cursor) = (self.chat.clone(), self.rid.clone(), self.next.clone());
        cx.work(async move { chat.room_files(&rid, cursor.as_deref()).await }, |this: &mut Self, page, cx| {
            this.loading = false;
            match page {
                Ok(page) => this.add(page, cx),
                Err(_) => this.failed = true,
            }
            cx.notify();
        });
        cx.notify();
    }

    fn add(&mut self, page: RoomFilePage, cx: &mut Context<Self>) {
        for file in page.files {
            if file.is_media() {
                self.media.push(file);
            } else {
                let (provider, attachment) = (self.provider.clone(), file.attachment());
                let card = cx.new(|cx| FileCard::new(provider, attachment, cx));
                self.files.push((file, card.into()));
            }
        }
        self.next = page.next;
        cx.notify();
        // Once laid out, the tab says whether it is filled.
        cx.later(60, |this, cx| this.fill(cx));
    }

    /// Reads on while the shown tab does not fill its height, a few pages at
    /// most: an empty tab then offers more (REST is rate-limited).
    fn fill(&mut self, cx: &mut Context<Self>) {
        let short = self.count() == 0 || self.scroll().max_offset().y <= px(1.);
        if short && self.next.is_some() && !self.loading && !self.failed && self.automatic < AUTOMATIC_PAGES {
            self.automatic += 1;
            self.load(cx);
        }
    }

    /// The end of the shown tab is near: the next page, if there is one.
    fn scrolled(&mut self, cx: &mut Context<Self>) {
        let scroll = self.scroll();
        let left = scroll.max_offset().y + scroll.offset().y;
        if left < px(AHEAD) && self.next.is_some() && !self.failed {
            self.automatic = 0;
            self.load(cx);
        }
    }

    fn again(&mut self, cx: &mut Context<Self>) {
        self.automatic = 0;
        self.load(cx);
    }

    fn show(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.automatic = 0;
        cx.notify();
        cx.later(60, |this, cx| this.fill(cx));
    }

    fn tab(&self, tab: Tab, name: IconName, label: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.tab == tab;
        div()
            .id(label)
            .pressable(Role::Tab)
            .aria_label(t(label))
            .aria_selected(on)
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(14.))
            .py(px(6.))
            .rounded(px(10.))
            .cursor_pointer()
            .text_size(fs(14.))
            .font_weight(style::BOLD)
            .text_color(rgb(if on { style::TITLE } else { style::MUTED }))
            .when(on, |tab| tab.bg(rgb(style::BORDER)))
            .when(!on, |tab| tab.hover(|tab| tab.bg(rgb(style::CARD))))
            .child(icon(name).size(px(16.)))
            .child(readable(t(label)))
            .on_click(cx.listener(move |this, _, _, cx| this.show(tab, cx)))
    }

    fn status(&self, shown: Shown, cx: &mut Context<Self>) -> AnyElement {
        let (picture, words) = match (shown, self.tab) {
            (Shown::Failed, _) => (IconName::TriangleAlert, "gallery.failed"),
            (_, Tab::Media) => (IconName::Image, "gallery.no_media"),
            (_, Tab::Files) => (IconName::FileText, "gallery.no_files"),
        };
        let button = match shown {
            Shown::Failed => Some(Button::new("retry").primary().label(t("gallery.retry"))),
            Shown::Empty if self.next.is_some() && !self.loading => Some(Button::new("more").label(t("gallery.more"))),
            _ => None,
        };
        let page = div().flex_1().flex().flex_col().items_center().justify_center().gap(px(14.));
        if shown == Shown::Loading {
            return page.child(Spinner::new().color(rgb(style::PINK).into())).into_any_element();
        }
        page.child(icon(picture).size(px(48.)).text_color(rgb(style::FAINT)))
            .child(
                div()
                    .text_size(fs(16.))
                    .font_weight(style::BLACK)
                    .text_color(rgb(style::TITLE))
                    .child(readable(t(words))),
            )
            .children(button.map(|button| button.on_click(cx.listener(|this, _, _, cx| this.again(cx)))))
            .into_any_element()
    }

    /// The pictures and videos, as many as fit in a row.
    fn grid(&self, room: f32, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let across = across(room);
        let side = ((room - GAP * (across - 1) as f32) / across as f32).floor();
        let rows = self.media.chunks(across).enumerate();
        rows.map(|(row, files)| {
            let tiles: Vec<AnyElement> = files
                .iter()
                .enumerate()
                .map(|(at, file)| self.tile(row * across + at, file, side, window, cx))
                .collect();
            div().flex().gap(px(GAP)).children(tiles).into_any_element()
        })
        .collect()
    }

    fn tile(&self, at: usize, file: &RoomFile, side: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let frame = if file.kind == RoomFileKind::Image {
            let shown = file.thumbnail.as_ref().unwrap_or(&file.source);
            remote(&self.provider, shown, side, side, window, cx)
        } else {
            div()
                .id("video")
                .size(px(side))
                .rounded(px(10.))
                .bg(rgb(style::CARD))
                .flex()
                .items_center()
                .justify_center()
                .child(widgets::play_badge(44.))
        };
        div()
            .id(("tile", at))
            .pressable(Role::Button)
            .aria_label(file.name.clone())
            .flex_none()
            .cursor_pointer()
            .hover(|tile| tile.opacity(0.88))
            .child(frame)
            .tooltip(tip(format!("{}\n{}", file.name, file.detail())))
            .on_click(cx.listener(move |this, _, window, cx| this.look(at, window, cx)))
            .into_any_element()
    }

    /// An image in the timeline's viewer; a video in the timeline's player card.
    fn look(&self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.media.get(at) else { return };
        if file.kind == RoomFileKind::Image {
            let (images, at) = pictures(&self.media, at);
            return viewer::open(self.provider.clone(), images, at, window, cx);
        }
        let title = if file.name.is_empty() { t("gallery.video").to_owned() } else { file.name.clone() };
        let (provider, attachment) = (self.provider.clone(), file.attachment());
        let card = cx.new(|cx| VideoCard::new(provider, attachment, window, cx));
        ui::dialog(title, 420., card, window, cx);
    }
}

/// How many tiles fit side by side in `room`.
fn across(room: f32) -> usize {
    (((room + GAP) / (TILE + GAP)) as usize).clamp(3, 8)
}

/// The images alone, as the viewer pages through them, and where file `at` is among them.
fn pictures(media: &[RoomFile], at: usize) -> (Vec<ImageAttachment>, usize) {
    let is_image = |file: &&RoomFile| file.kind == RoomFileKind::Image;
    let image = |file: &RoomFile| {
        let title = (!file.name.is_empty()).then(|| file.name.clone());
        ImageAttachment { title, ..alone(file.source.clone()) }
    };
    let before = media.iter().take(at).filter(is_image).count();
    (media.iter().filter(is_image).map(image).collect(), before)
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = window.viewport_size();
        let room = (f32::from(view.width) - 32.).min(WIDTH) - 48.;
        let height = (f32::from(view.height) - 200.).clamp(160., 540.);
        let now = shown(self.count(), self.loading, self.failed);
        let content = match (now, self.tab) {
            (Shown::List, Tab::Media) => self.grid(room, window, cx),
            (Shown::List, Tab::Files) => self
                .files
                .iter()
                .enumerate()
                .map(|(at, (file, card))| {
                    div()
                        .id(("file", at))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .p(px(10.))
                        .rounded(px(12.))
                        .bg(rgb(style::CARD))
                        .child(card.clone())
                        .child(note(file.detail()))
                        .into_any_element()
                })
                .collect(),
            _ => vec![self.status(now, cx)],
        };
        let reading = self.loading && now == Shown::List;
        let stopped = self.failed && now == Shown::List;
        let list = div()
            .id(match self.tab {
                Tab::Media => "media",
                Tab::Files => "files",
            })
            .size_full()
            .flex()
            .flex_col()
            .gap(px(if self.tab == Tab::Media { GAP } else { 8. }))
            .overflow_y_scroll()
            .track_scroll(self.scroll())
            .on_scroll(cx.listener(|_, _, window, cx| {
                // The offset moves once this event is over.
                cx.defer_in(window, |this, _, cx| this.scrolled(cx));
            }))
            .children(content)
            .when(reading, |list| {
                list.child(div().flex().justify_center().p(px(8.)).child(Spinner::new().color(rgb(style::PINK).into())))
            })
            .when(stopped, |list| {
                list.child(
                    div().flex().items_center().justify_center().gap(px(8.)).child(note(t("gallery.failed"))).child(
                        Button::new("retry")
                            .label(t("gallery.retry"))
                            .on_click(cx.listener(|this, _, _, cx| this.again(cx))),
                    ),
                )
            });
        let export = self.exports.clone().map(|page| {
            let rid = self.rid.clone();
            icon_button("export", IconName::Download, t("export.action")).on_click(move |_, window, cx| {
                let _ = page.update(cx, |page, cx| page.show_export(&rid, window, cx));
            })
        });
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(4.))
                    .children(export)
                    .child(self.tab(Tab::Media, IconName::Image, "gallery.media", cx))
                    .child(self.tab(Tab::Files, IconName::FileText, "gallery.files", cx)),
            )
            .children(self.translation.clone())
            .child(div().h(px(height)).child(list).vertical_scrollbar(self.scroll()))
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn file(name: &str, kind: RoomFileKind) -> RoomFile {
        RoomFile {
            id: name.into(),
            message_id: None,
            name: name.into(),
            mime: String::new(),
            kind,
            size: None,
            ts: 0,
            author: String::new(),
            source: format!("/{name}"),
            thumbnail: None,
        }
    }

    #[test]
    fn a_tab_says_what_it_waits_for_until_it_has_files() {
        assert_eq!(shown(0, true, false), Shown::Loading);
        assert_eq!(shown(0, false, true), Shown::Failed);
        assert_eq!(shown(0, false, false), Shown::Empty);
        assert_eq!(shown(3, true, true), Shown::List);
    }

    #[test]
    fn the_viewer_pages_through_the_images_only() {
        let media = [
            file("a.png", RoomFileKind::Image),
            file("b.mp4", RoomFileKind::Video),
            file("c.png", RoomFileKind::Image),
        ];
        let (images, at) = pictures(&media, 2);
        assert_eq!((images.len(), at), (2, 1));
        assert_eq!(images[at].title.as_deref(), Some("c.png"));
    }

    #[test]
    fn a_narrow_window_keeps_three_tiles_a_row() {
        assert_eq!(across(512.), 4);
        assert_eq!(across(200.), 3);
        assert_eq!(across(4000.), 8);
    }
}
