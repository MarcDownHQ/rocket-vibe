//! Quoting a message in another room. Only its reference travels: its words
//! are read again by the room it goes to, with the rights I have there.

use std::sync::Arc;

use gpui_kit::component::WindowExt;
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::native::crypto::Error;
use rv_core::native::crypto::enrollment::rooms::messages;
use rv_core::native::store::QuoteSelection;
use rv_desktop::i18n::t;

use crate::chat::ChatPage;
use crate::chat_crypto::Held;
use crate::chat_native::quote_source;
use crate::style::{self, fs, readable};
use crate::ui::{self, Pressable, Tasks};
use crate::{native_crypto, native_form as form, widgets};

#[derive(Clone)]
pub enum Transfer {
    Ordinary(QuoteSelection),
    Private(messages::QuoteSelection),
}

impl Transfer {
    fn reference(&self) -> (String, String) {
        let reference = match self {
            Transfer::Ordinary(selected) => &selected.reference,
            Transfer::Private(selected) => &selected.reference,
        };
        (reference.room_id.clone(), reference.message_id.clone())
    }

    /// Whether what the destination read is the very message chosen.
    fn matches(&self, selected: &messages::QuoteSelection) -> bool {
        match self {
            Transfer::Private(chosen) => chosen == selected,
            Transfer::Ordinary(chosen) => {
                chosen.reference == selected.reference
                    && chosen.identity.instance_id == selected.instance
                    && chosen.identity.data_epoch == selected.data_epoch
                    && chosen.membership_version == selected.membership
                    && selected.admission.is_none()
            }
        }
    }

    /// An ordinary message still says what it did when it was chosen.
    fn current(&self, session: &NativeSession) -> bool {
        match self {
            Transfer::Private(_) => true,
            Transfer::Ordinary(chosen) => {
                let (room, message) = self.reference();
                session.store.quote_selection(&room, &message).ok().as_ref() == Some(chosen)
            }
        }
    }
}

struct Destination {
    page: WeakEntity<ChatPage>,
    session: Arc<NativeSession>,
    source: String,
    generation: u64,
    transfer: Transfer,
    rooms: Vec<(String, SharedString)>,
    search: Entity<InputState>,
    dialog: Option<DialogId>,
}

impl ChatPage {
    fn quote_scope(&self, session: &Arc<NativeSession>, room: &str, generation: u64) -> bool {
        self.read_generation == generation && !session.is_closed() && self.shows_native_room(session, room)
    }

    pub(crate) fn quote_elsewhere(&mut self, room: &str, message: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.native_session() else { return };
        let generation = self.read_generation;
        if !self.quote_scope(&session, room, generation) {
            return;
        }
        if !self.in_private_room() {
            return match session.store.quote_selection(room, message) {
                Ok(selected) => self.quote_destination(session, room, Transfer::Ordinary(selected), window, cx),
                Err(_) => self.toast(t("quote.unavailable"), cx),
            };
        }
        let (asked, rid, id) = (session.clone(), room.to_owned(), message.to_owned());
        let room = room.to_owned();
        let selected = async move {
            let access = Held::new(native_crypto::access(&asked).await?.messages(rid.clone(), None).await?);
            access.get().select_source_quote(rid, id).await.map(|preview| preview.selection)
        };
        cx.work_in(window, selected, move |this, selected: Result<_, Error>, window, cx| {
            if !this.quote_scope(&session, &room, generation) {
                return;
            }
            match selected {
                Ok(selected) => this.quote_destination(session, &room, Transfer::Private(selected), window, cx),
                Err(_) => this.toast(t("quote.unavailable"), cx),
            }
        });
    }

    fn quote_destination(
        &mut self,
        session: Arc<NativeSession>,
        source: &str,
        transfer: Transfer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let private = session.crypto_settings_supported();
        let rooms = self
            .rooms
            .iter()
            .filter(|room| {
                room.rid != source
                    && session.store.room_access(&room.rid).is_ok_and(|access| access.is_none_or(|a| a.can_send))
                    && (!room.encrypted || private)
            })
            .map(|room| (room.rid.clone(), SharedString::from(room.name.clone())))
            .collect();
        let (page, generation, source) = (cx.weak_entity(), self.read_generation, source.to_owned());
        let view = cx.new(|cx| {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("spotlight.placeholder")));
            cx.subscribe_in(&search, window, |this: &mut Destination, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => {
                    if let Some((rid, _)) = this.found(cx).into_iter().next() {
                        this.pick(rid, window, cx);
                    }
                }
                _ => {}
            })
            .detach();
            Destination { page, session, source, generation, transfer, rooms, search, dialog: None }
        });
        let id = ui::dialog(t("quote.destination"), 420., view.clone(), window, cx);
        view.update(cx, |view, cx| {
            view.dialog = Some(id);
            view.search.update(cx, |input, cx| input.focus(window, cx));
        });
    }

    fn accept_quote(
        &mut self,
        session: Arc<NativeSession>,
        room: String,
        transfer: Transfer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_native_room(&room, window, cx);
        if !self.shows_native_room(&session, &room) {
            return;
        }
        if self.in_private_room() {
            self.crypto.transfer = Some(transfer);
            return;
        }
        match transfer {
            Transfer::Private(selected) => self.composer.update(cx, |composer, cx| {
                composer.set_ordinary_private_quote(session, room, None, selected, window, cx);
            }),
            Transfer::Ordinary(chosen) => {
                let source = &chosen.reference;
                match quote_source(&session, &source.room_id, &source.message_id) {
                    Some((selected, row)) if selected == chosen => self.composer.update(cx, |composer, cx| {
                        composer.set_native_reply(&row.author, &row.text, chosen, window, cx);
                    }),
                    _ => self.toast(t("quote.unavailable"), cx),
                }
            }
        }
    }

    /// The private room a quote was sent to is ready: it reads the message itself.
    pub(crate) fn receive_quote(&mut self, transfer: Transfer, window: &mut Window, cx: &mut Context<Self>) {
        let Some(access) = self.crypto.access() else { return };
        self.composer.update(cx, |composer, cx| composer.clear_reply(cx));
        let (generation, chosen) = (self.crypto.generation, self.composer.read(cx).quote_generation());
        let (room, message) = transfer.reference();
        cx.work_in(
            window,
            async move { access.select_source_quote(room, message).await },
            move |this, preview, window, cx| {
                if this.crypto.generation != generation || this.composer.read(cx).quote_generation() != chosen {
                    return;
                }
                match preview {
                    Ok(preview) if transfer.matches(&preview.selection) => {
                        this.composer.update(cx, |composer, cx| composer.set_private_reply(preview, window, cx));
                    }
                    _ => this.toast(t("quote.unavailable"), cx),
                }
            },
        );
    }
}

impl Destination {
    fn found(&self, cx: &App) -> Vec<(String, SharedString)> {
        let query = self.search.read(cx).value().trim().to_lowercase();
        self.rooms.iter().filter(|(_, name)| name.to_lowercase().contains(&query)).cloned().collect()
    }

    fn pick(&mut self, rid: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.dialog.take() {
            window.close_dialog_by_id(dialog, cx);
        }
        let (session, transfer) = (self.session.clone(), self.transfer.clone());
        let (source, generation) = (self.source.clone(), self.generation);
        let _ = self.page.update(cx, |_, cx| {
            let (asked, target) = (session.clone(), rid.clone());
            let details = async move { asked.room_details(&target).await };
            cx.work_in(window, details, move |page, details, window, cx| {
                if !page.quote_scope(&session, &source, generation) {
                    return;
                }
                if details.is_ok_and(|details| details.permissions.send) && transfer.current(&session) {
                    page.accept_quote(session, rid, transfer, window, cx);
                } else {
                    page.toast(t("quote.unavailable"), cx);
                }
            });
        });
    }
}

impl Render for Destination {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.found(cx).into_iter().map(|(rid, name)| {
            div()
                .id(SharedString::from(format!("quote-to-{rid}")))
                .pressable(Role::Button)
                .aria_label(name.clone())
                .px(px(12.))
                .py(px(8.))
                .rounded(px(10.))
                .text_size(fs(14.))
                .cursor_pointer()
                .hover(|row| row.bg(rgb(style::BORDER)))
                .on_click(cx.listener(move |this, _, window, cx| this.pick(rid.clone(), window, cx)))
                .child(readable(name))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .min_h_0()
            .child(widgets::pill(&self.search, window, cx).child(Input::new(&self.search).appearance(false)))
            .children(self.rooms.is_empty().then(|| form::note(t("quote.destination_empty"))))
            .child(form::body("quote-destinations").gap(px(2.)).h(px(320.)).children(rows))
    }
}
