//! The chat page on screen: the room list beside the open room, its thread
//! or its call, and the notes.

use gpui_kit::assets::IconName;
use gpui_kit::component::progress::Progress;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::provider::Chat;
use rv_core::session::Connection;
use rv_desktop::i18n::t;

use crate::assets::icon;
use crate::chat::{ChatPage, OpenRoom, Stage};
use crate::room_row;
use crate::style::{self, Sans, fs, readable};
use crate::ui::{self, tip};
use crate::widgets::{self, TileSize};
use crate::{attach, unlock};

/// Under this width, one pane shows at a time.
const NARROW: f32 = 640.;

impl ChatPage {
    /// Nothing can be written in an encrypted room while it is locked: the
    /// server refuses clear text in it.
    fn unlocked(&self) -> bool {
        self.crypto.ready() || self.session().is_some_and(|s| s.e2e_unlocked())
    }

    fn room_header(&mut self, open: &OpenRoom, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chat = self.chat.clone();
        let room = self.rooms.iter().find(|room| room.rid == open.rid).cloned();
        let photo = room.as_ref().zip(chat.as_ref()).and_then(|(room, chat)| room_row::photo(room, chat, window, cx));
        let presence = room.as_ref().zip(chat.as_ref()).and_then(|(room, chat)| room_row::presence(room, chat));
        let session = self.session();
        let native = self.native_session();
        let feature = |name: &str| native.as_ref().is_some_and(|s| s.supported_features().iter().any(|f| f == name));
        let search = session.as_ref().is_some_and(|s| s.search_available()) || self.native_search_available();
        let marked = session.is_some() || feature("pins") && feature("stars");
        let hint = t(if self.crypto.ready() { "crypto.retained_threads" } else { "info.room" });
        let threads = session.as_ref().is_some_and(|s| s.threads_available());
        let notes = self.notes_available();
        let call = match &chat {
            Some(Chat::Native(_)) => self.voice_call_label().map(|label| (IconName::Phone, label)),
            _ if !self.callable => None,
            Some(Chat::WhatsApp(_)) if open.rid.ends_with("@g.us") => {
                Some((IconName::Video, t("wa.video_group").into()))
            }
            Some(Chat::WhatsApp(_)) => Some((IconName::Phone, t("room.call").into())),
            _ => Some((IconName::Video, t("room.call").into())),
        };
        div()
            .flex_none()
            .h(px(47.))
            .flex()
            .items_center()
            .gap(px(9.))
            .px(px(10.))
            .child(div().flex_1().flex().when(self.narrow, |side| {
                side.child(ui::header_button("back", IconName::ChevronLeft, t("nav.back")).on_click(cx.listener(
                    |this, _, window, cx| {
                        if this.notes_shown() {
                            this.navigate_back(window, cx);
                        } else {
                            this.content_shown = false;
                            cx.notify();
                        }
                    },
                )))
            }))
            .child(
                div().min_w_0().flex().justify_center().child(
                    div()
                        .id("room-title")
                        .role(Role::Button)
                        .aria_label(format!("{}, {}", open.name, t("info.room")))
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .cursor_pointer()
                        .tooltip(tip(hint))
                        .on_click(cx.listener(|this, _, window, cx| this.show_room_info(window, cx)))
                        .child(room_row::tile(&open.name, &open.kind, open.encrypted, TileSize::Header, photo))
                        .child(
                            div()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .font_family(style::DISPLAY)
                                        .font_weight(style::BOLD)
                                        .text_size(fs(17.))
                                        .line_height(fs(21.))
                                        .child(readable(open.name.clone())),
                                )
                                .children(presence.map(|presence| {
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(5.))
                                        .text_size(fs(11.5))
                                        .line_height(fs(14.))
                                        .text_color(rgb(style::MUTED))
                                        .child(widgets::presence_dot(presence))
                                        .child(readable(t(&format!("presence.{}", presence.as_str()))))
                                })),
                        ),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_end()
                    .gap(px(9.))
                    .when(notes, |bar| {
                        bar.child(
                            ui::header_button("notes", IconName::NotebookText, t("notes.title"))
                                .on_click(cx.listener(|this, _, window, cx| this.open_notes(window, cx))),
                        )
                    })
                    .when(threads, |bar| {
                        bar.child(
                            ui::header_button("threads", IconName::MessagesSquare, t("threads.title"))
                                .on_click(cx.listener(|this, _, window, cx| this.open_threads(window, cx))),
                        )
                    })
                    .when(marked, |bar| {
                        bar.child(
                            ui::header_button("marked", IconName::Pin, t("marked.title"))
                                .on_click(cx.listener(|this, _, window, cx| this.open_marked(window, cx))),
                        )
                    })
                    .when(search, |bar| {
                        bar.child(
                            ui::header_button("search", IconName::Search, t("search.title"))
                                .on_click(cx.listener(|this, _, window, cx| this.open_room_search(window, cx))),
                        )
                    })
                    .children(call.map(|(name, label): (_, SharedString)| {
                        ui::header_button("call", name, label)
                            .on_click(cx.listener(|this, _, window, cx| this.call_room(window, cx)))
                    })),
            )
    }

    fn e2e_banner(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_none()
            .mx(px(16.))
            .my(px(8.))
            .px(px(14.))
            .py(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(14.))
            .bg(rgb(style::CARD))
            .border_1()
            .border_color(rgb(style::BORDER))
            .child(icon(IconName::Lock).size(px(16.)).text_color(rgb(style::CYAN)))
            .child(div().flex_1().min_w_0().text_size(fs(13.)).child(readable(t("e2e.banner"))))
            .when(self.session().is_some(), |banner| {
                banner.child(ui::action_button("unlock", t("e2e.unlock")).on_click(cx.listener(
                    |this, _, window, cx| {
                        if let Some(session) = this.session() {
                            unlock::ask(&session, window, cx);
                        }
                    },
                )))
            })
    }

    /// Uploads of the open room not settled yet: progress, or Retry and Discard.
    fn uploads(&self, rid: &str) -> Option<impl IntoElement + use<>> {
        let (legacy, native) = (self.session(), self.native_session());
        let uploads = match (&native, &legacy) {
            (Some(session), _) => session.file_uploads(rid).unwrap_or_default(),
            (_, Some(session)) => session.store.uploads(rid),
            _ => return None,
        };
        if uploads.is_empty() {
            return None;
        }
        Some(div().flex_none().flex().flex_col().gap(px(4.)).px(px(16.)).py(px(4.)).children(uploads.into_iter().map(
            |upload| {
                let failed = upload.status == "failed";
                let progress = match (&native, &legacy) {
                    (Some(session), _) => session.upload_progress(&upload.id),
                    (_, Some(session)) => session.uploads.progress(&upload.id),
                    _ => None,
                };
                let reconnecting = legacy.as_ref().is_some_and(|s| s.uploads.reconnecting());
                let checking = !failed
                    && upload.confirm_started
                    && legacy.as_ref().is_some_and(|s| s.rest.api() == rv_core::rest::Api::RocketChat);
                let state = match (failed, reconnecting) {
                    _ if checking => "upload.checking",
                    (true, _) if upload.confirm_started => "upload.unconfirmed",
                    (true, _) => "upload.failed",
                    (false, true) => "upload.retrying",
                    (false, false) => "upload.waiting",
                };
                let (retry, discard) = ((legacy.clone(), native.clone(), upload.id.clone()), upload.id.clone());
                let (l, n) = (legacy.clone(), native.clone());
                div()
                    .id(SharedString::from(format!("upload-{}", upload.id)))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(12.))
                    .bg(rgb(style::CARD))
                    .border_1()
                    .border_color(rgb(if failed { style::DANGER } else { style::BORDER }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(fs(13.))
                                    .font_weight(style::BOLD)
                                    .child(readable(upload.name.clone())),
                            )
                            .child(match progress {
                                Some(fraction) => Progress::new(SharedString::from(format!("up-{}", upload.id)))
                                    .value(fraction as f32 * 100.)
                                    .into_any_element(),
                                None => div()
                                    .text_size(fs(12.))
                                    .text_color(rgb(style::MUTED))
                                    .child(readable(t(state)))
                                    .into_any_element(),
                            }),
                    )
                    .when(failed, |row| {
                        row.child(
                            ui::action_button(SharedString::from(format!("retry-{}", upload.id)), t("upload.retry"))
                                .on_click(move |_, _, _| {
                                    let (legacy, native, id) = retry.clone();
                                    ui::fire(async move {
                                        if let Some(session) = legacy {
                                            session.uploads.retry(&id).await;
                                        } else if let Some(session) = native {
                                            let _ = session.retry_file(&id);
                                        }
                                    });
                                }),
                        )
                    })
                    .child(
                        ui::icon_button(
                            SharedString::from(format!("discard-{}", upload.id)),
                            IconName::X,
                            t("upload.discard"),
                        )
                        .on_click(move |_, _, _| {
                            if let Some(session) = &l {
                                session.uploads.discard(&discard);
                            } else if let Some(session) = &n {
                                let _ = session.discard_file(&discard);
                            }
                        }),
                    )
            },
        )))
    }

    fn room(&mut self, open: OpenRoom, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(thread) = &self.thread {
            return thread.clone().into_any_element();
        }
        let unlocked = !open.encrypted || self.unlocked();
        let writable = !open.locked() && unlocked && self.native_writable();
        div()
            .id("room")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(self.room_header(&open, window, cx))
            .when(!unlocked, |room| room.child(self.e2e_banner(cx)))
            .child(div().flex_1().min_h_0().child(self.list.clone()))
            .children(self.uploads(&open.rid))
            .children(self.typing.clone().map(|typing| {
                div()
                    .flex_none()
                    .px(px(20.))
                    .truncate()
                    .text_size(fs(12.))
                    .italic()
                    .text_color(rgb(style::VIOLET))
                    .child(readable(typing))
            }))
            .map(|room| {
                if writable {
                    let waits = self.whatsapp.sending;
                    return room.child(
                        div()
                            .flex_none()
                            .relative()
                            .child(self.composer.clone())
                            .when(waits, |foot| foot.opacity(0.5).child(div().absolute().inset_0().occlude())),
                    );
                }
                let why = if open.encrypted { "e2e.read_only" } else { "room.read_only" };
                room.child(
                    div()
                        .flex_none()
                        .py(px(14.))
                        .px(px(16.))
                        .text_center()
                        .text_size(fs(14.))
                        .text_color(rgb(style::MUTED))
                        .child(readable(t(why))),
                )
            })
            .when(writable, |room| {
                room.can_drop(|dragged, _, _| dragged.is::<ExternalPaths>())
                    .drag_over::<ExternalPaths>(|room, _, _, _| room.bg(style::alpha(style::CYAN, 0.05)))
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                        let picked = attach::from_paths(paths.paths());
                        this.composer.update(cx, |composer, cx| composer.stage(picked, window, cx));
                    }))
            })
            .into_any_element()
    }

    fn empty(&self) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .child(div().text_size(px(56.)).line_height(px(72.)).child(readable("🦄")))
            .child(
                div()
                    .font_family(style::DISPLAY)
                    .font_weight(style::BLACK)
                    .text_size(fs(22.))
                    .child(readable(t("room.pick"))),
            )
            .child(div().text_size(fs(13.5)).text_color(rgb(style::MUTED)).child(readable(t("room.synced"))))
            .into_any_element()
    }
}

impl Render for ChatPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.viewport_size().width;
        self.narrow = width < px(NARROW);
        let notes = self.notes_pane(window, cx);
        let aside = (width / 4.).clamp(px(335.), px(400.));
        let content = match (self.stage, self.current.clone()) {
            (Stage::Voice, _) => self.voice_page(window, cx),
            (Stage::Room, Some(open)) => self.room(open, window, cx),
            _ => self.empty(),
        };
        // The notes take the list's place beside the room, or the room's when there is one pane.
        let list = notes.is_none() && (!self.narrow || !self.content_shown);
        let room = !self.narrow || self.content_shown;
        div()
            .id("chat")
            .size_full()
            .relative()
            .flex()
            .bg(rgb(style::WINDOW))
            .text_color(rgb(style::TITLE))
            .sans()
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| match event.button {
                MouseButton::Navigate(NavigationDirection::Back) => {
                    cx.stop_propagation();
                    this.navigate_back(window, cx);
                }
                MouseButton::Navigate(NavigationDirection::Forward) => {
                    cx.stop_propagation();
                    this.navigate_forward(window, cx);
                }
                _ => {}
            }))
            .when(list, |page| {
                page.child(
                    div()
                        .flex_none()
                        .h_full()
                        .map(|pane| if self.narrow { pane.w_full() } else { pane.w(aside) })
                        .child(self.sidebar(window, cx)),
                )
            })
            .when(room && !(self.narrow && notes.is_some()), |page| {
                page.child(div().flex_1().min_w_0().h_full().child(content))
            })
            .children(notes.map(|notes| div().flex_1().min_w_0().h_full().child(notes)))
            .child(widgets::comet(self.loading || (self.chat.is_some() && self.connection != Connection::Online)))
    }
}
