//! What a composer holds of a Vibez room beside its text: the message
//! answered, the private room it writes to, and the server's commands. Of a
//! private message only its reference and preview are kept, and only while the
//! window is in front.

use std::sync::Arc;

use gpui_kit::*;
use rv_core::commands::Command;
use rv_core::native::NativeSession;
use rv_core::native::crypto::Error;
use rv_core::native::crypto::enrollment::rooms::messages::{
    Access, QuoteComposer, QuotePreview, QuoteSelection as PrivateSelection,
};
use rv_core::native::store::{NativeStore, QuoteSelection};
use rv_desktop::i18n::t;

use crate::composer::{Composer, ComposerEvent};
use crate::native_crypto;
use crate::ui::{self, Tasks};

const REFRESH: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Clone, PartialEq)]
enum Selected {
    Ordinary(QuoteSelection),
    Private(PrivateSelection),
}

/// Reads one private message for an ordinary room, until dropped.
struct Actor(QuoteComposer);

impl Drop for Actor {
    fn drop(&mut self) {
        self.0.close();
    }
}

#[derive(Default)]
pub struct State {
    selected: Option<Selected>,
    /// The private room or thread the composer writes to.
    access: Option<Access>,
    actor: Option<Actor>,
    epoch: u64,
    binding: u64,
    busy: bool,
    sending: bool,
    refresh: Option<Task<()>>,
    commands: Vec<Command>,
    commands_asked: u64,
}

impl Composer {
    pub fn native_reply(&self) -> Option<QuoteSelection> {
        match &self.quotes.selected {
            Some(Selected::Ordinary(selected)) => Some(selected.clone()),
            _ => None,
        }
    }

    pub fn private_reply(&self) -> Option<PrivateSelection> {
        match &self.quotes.selected {
            Some(Selected::Private(selected)) => Some(selected.clone()),
            _ => None,
        }
    }

    /// Moves each time the message answered is chosen again or dropped.
    pub fn quote_generation(&self) -> u64 {
        self.quotes.epoch
    }

    pub fn set_native_reply(
        &mut self,
        name: &str,
        preview: &str,
        selection: QuoteSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_reply(name, preview, String::new(), window, cx);
        self.quotes.selected = Some(Selected::Ordinary(selection));
    }

    pub fn set_private_reply(&mut self, preview: QuotePreview, window: &mut Window, cx: &mut Context<Self>) {
        self.set_reply(&preview.author, &preview.text, String::new(), window, cx);
        self.quotes.selected = Some(Selected::Private(preview.selection));
    }

    /// The private message answered, read again: its words may have changed,
    /// or it is gone.
    pub fn refresh_private_reply(&mut self, preview: Option<QuotePreview>, cx: &mut Context<Self>) {
        let Some(selected) = self.private_reply() else { return };
        match preview {
            Some(preview) if preview.selection == selected => self.show_reply(&preview.author, &preview.text, cx),
            None => self.clear_reply(cx),
            _ => {}
        }
    }

    /// The message answered may have been edited, deleted or left behind since.
    pub fn validate_native_reply(&mut self, store: &NativeStore, cx: &mut Context<Self>) {
        if let Some(selected) = self.native_reply() {
            let source = &selected.reference;
            if store.quote_selection(&source.room_id, &source.message_id).ok().as_ref() != Some(&selected) {
                self.show_reply(t("quote.unavailable"), "", cx);
            }
        }
    }

    /// The reply is over, whichever kind it was.
    pub(crate) fn forget_quote(&mut self) {
        self.close_ordinary_quote();
        if let Some(access) = &self.quotes.access {
            access.cancel_quote();
        }
        self.quotes.selected = None;
    }

    /// The composer writes to a private room: its draft is sealed with it.
    pub fn bind_private(&mut self, access: Access, draft: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.unbind_native(cx);
        self.clear_reply(cx);
        self.set_text(draft, window, cx);
        self.quotes.access = Some(access);
    }

    /// Nothing typed from now on reaches a Vibez room.
    pub fn unbind_native(&mut self, cx: &mut Context<Self>) {
        self.close_ordinary_quote();
        self.quotes.binding += 1;
        self.quotes.sending = false;
        if let Some(access) = self.quotes.access.take() {
            access.cancel_quote();
        }
        self.quotes.commands.clear();
        self.quotes.commands_asked += 1;
        cx.notify();
    }

    /// Unbound and emptied: the room is no longer mine to write in.
    pub fn wipe_native(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.unbind_native(cx);
        self.clear_reply(cx);
        self.set_text("", window, cx);
    }

    /// Keeps what was typed in a private room, sealed.
    pub(crate) fn save_private_draft(&self, text: String) {
        if let Some(access) = self.quotes.access.clone() {
            ui::fire(async move {
                let _ = access.set_draft(text).await;
            });
        }
    }

    /// The commands a Vibez server takes in this room, its workflow commands
    /// included; it checks rights when one runs, so none are left out here.
    pub fn load_native_commands(&mut self, session: &Arc<NativeSession>, rid: &str, cx: &mut Context<Self>) {
        self.quotes.commands_asked += 1;
        let asked = self.quotes.commands_asked;
        // Meanwhile, the room's list as last read, else the server's: a typed
        // `/leave` must never go out as text.
        self.quotes.commands = session.loaded_room_commands(rid);
        let (session, rid, expected) = (session.clone(), rid.to_owned(), session.clone());
        cx.work(
            async move {
                match session.room_commands(&rid).await {
                    Ok(list) => Ok(list),
                    Err(_) => session.commands().await.map(<[_]>::to_vec),
                }
            },
            move |this, list, _| {
                if let Ok(list) = list
                    && !expected.is_closed()
                    && this.quotes.commands_asked == asked
                {
                    this.quotes.commands = list;
                }
            },
        );
    }

    pub fn knows_command(&self, name: &str) -> bool {
        self.quotes.commands.iter().any(|command| command.name == name)
    }

    fn close_ordinary_quote(&mut self) -> bool {
        self.quotes.epoch += 1;
        self.quotes.refresh = None;
        std::mem::take(&mut self.quotes.busy) | self.quotes.actor.take().is_some()
    }

    /// The window went behind another: a private preview does not stay on it.
    pub(crate) fn mask_ordinary_quote(&mut self, cx: &mut Context<Self>) {
        if self.close_ordinary_quote() {
            self.clear_reply(cx);
        }
    }

    /// Answers a private message from an ordinary room: the reference travels,
    /// its words stay where they are.
    pub fn set_ordinary_private_quote(
        &mut self,
        session: Arc<NativeSession>,
        room: String,
        root: Option<String>,
        selected: PrivateSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_reply(cx);
        if !window.is_window_active() {
            cx.emit(ComposerEvent::Error(t("quote.unavailable").into()));
            return;
        }
        self.quotes.busy = true;
        let (epoch, source) = (self.quotes.epoch, selected.clone());
        cx.work_in(
            window,
            async move {
                let actor = Actor(native_crypto::access(&session).await?.quote_composer(room, root).await?);
                let reference = source.reference;
                let preview = actor.0.select_source_quote(reference.room_id, reference.message_id).await?;
                Ok::<_, Error>((actor, preview))
            },
            move |this, result, window, cx| {
                if this.quotes.epoch != epoch {
                    return;
                }
                this.quotes.busy = false;
                match result {
                    Ok((actor, preview)) if preview.selection == selected && actor.0.check().is_ok() => {
                        this.set_private_reply(preview, window, cx);
                        this.quotes.actor = Some(actor);
                        this.quotes.refresh = Some(cx.spawn(async move |this, cx| {
                            loop {
                                cx.background_executor().timer(REFRESH).await;
                                if this.update(cx, Self::refresh_ordinary_quote).is_err() {
                                    return;
                                }
                            }
                        }));
                    }
                    _ => cx.emit(ComposerEvent::Error(t("quote.unavailable").into())),
                }
            },
        );
    }

    fn refresh_ordinary_quote(&mut self, cx: &mut Context<Self>) {
        if self.quotes.busy || self.quotes.sending {
            return;
        }
        let (Some(actor), Some(selected)) =
            (self.quotes.actor.as_ref().map(|actor| actor.0.clone()), self.private_reply())
        else {
            return;
        };
        self.quotes.busy = true;
        let epoch = self.quotes.epoch;
        cx.work(async move { actor.refresh().await }, move |this, result, cx| {
            if this.quotes.epoch != epoch {
                return;
            }
            this.quotes.busy = false;
            match result {
                Ok(Some(preview)) if preview.selection == selected => this.refresh_private_reply(Some(preview), cx),
                _ => this.clear_reply(cx),
            }
        });
    }

    /// Sends `text` with the private message it answers. True means that
    /// message owns the send, its refusal included: the caller must never send
    /// the text without it.
    pub fn send_private_reference(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.quotes.access.is_some() {
            return false;
        }
        let Some(selected) = self.private_reply() else { return false };
        let actor = self.quotes.actor.as_ref().map(|actor| actor.0.clone());
        let Some(actor) = actor.filter(|_| !self.quotes.busy && !self.quotes.sending) else {
            self.set_text(text, window, cx);
            return true;
        };
        self.quotes.sending = true;
        let (epoch, binding) = (self.quotes.epoch, self.quotes.binding);
        let (caption, source) = (text.to_owned(), selected.clone());
        let sent = caption.clone();
        cx.work_in(window, async move { actor.send(sent, vec![source]).await }, move |this, result, window, cx| {
            if this.quotes.binding != binding {
                return;
            }
            this.quotes.sending = false;
            if result.is_ok() {
                if this.quotes.epoch == epoch && this.private_reply().as_ref() == Some(&selected) {
                    this.clear_reply(cx);
                }
                return;
            }
            if this.text(cx).is_empty() {
                this.set_text(&caption, window, cx);
            }
            if this.quotes.epoch == epoch {
                cx.emit(ComposerEvent::Error(t("quote.unavailable").into()));
            }
        });
        true
    }
}
