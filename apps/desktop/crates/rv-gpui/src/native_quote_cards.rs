//! The messages of an ordinary Vibez room or thread, with the private
//! messages they quote filled in for as long as the window is in front.

use std::sync::{Arc, Weak};

use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::native::crypto::Error;
use rv_core::native::crypto::enrollment::rooms::messages::QuoteReader;
use rv_core::native::store::MessageRow;
use rv_core::timeline::Display;

use crate::message_list::MessageList;
use crate::native_crypto;
use crate::ui::Tasks;

const REFRESH: std::time::Duration = std::time::Duration::from_secs(10);

/// What the list's photos, files and emoji were read at.
pub fn version(session: &NativeSession) -> String {
    format!("{}:{}:{}", session.profile_version(), session.file_version(), session.emoji_version())
}

#[derive(Clone)]
struct Scope {
    session: Weak<NativeSession>,
    room: String,
    membership: Option<String>,
    root: Option<String>,
    limit: usize,
    unread: Option<String>,
}

impl Scope {
    fn current(&self) -> Option<Arc<NativeSession>> {
        self.session.upgrade().filter(|session| {
            !session.is_closed()
                && self.membership.is_some()
                && membership(session, &self.room) == self.membership
                && matches!(session.store.room_encrypted(&self.room), Ok(false))
        })
    }

    fn rows(&self, session: &NativeSession) -> Option<Vec<MessageRow>> {
        match &self.root {
            Some(root) => session.store.thread_messages(&self.room, root).ok(),
            None => session.store.messages(&self.room, self.limit).ok(),
        }
    }

    /// Laid out for the list; the room's timeline (not a thread's) also gets
    /// its read receipt.
    fn group(&self, session: &NativeSession, rows: Vec<MessageRow>) -> Vec<Display> {
        match &self.root {
            None => session.timeline(rows, &self.room, self.unread.as_deref()),
            Some(_) => rv_core::native::read_presentation::group(
                rows,
                &self.room,
                &session.info.user_id,
                self.unread.as_deref(),
            ),
        }
    }
}

pub fn membership(session: &NativeSession, room: &str) -> Option<String> {
    session.store.read_state(room).ok().flatten().and_then(|state| state.membership_version)
}

/// The private quotes on screen, and the rows they were read for.
struct Projected {
    reader: QuoteReader,
    baseline: Vec<MessageRow>,
    attachments: Vec<Option<String>>,
}

impl Drop for Projected {
    fn drop(&mut self) {
        self.reader.close();
    }
}

pub struct QuoteCards {
    list: WeakEntity<MessageList>,
    scope: Option<Scope>,
    projected: Option<Projected>,
    generation: u64,
    window_active: bool,
    covered: bool,
    _activation: Subscription,
    _refresh: Task<()>,
}

impl QuoteCards {
    pub fn new(list: &Entity<MessageList>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            this.window_active = window.is_window_active();
            this.reload(cx);
        });
        let refresh = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(REFRESH).await;
                let alive = this.update(cx, |this, cx| {
                    if this.visible() {
                        this.reload(cx);
                    }
                });
                if alive.is_err() {
                    return;
                }
            }
        });
        QuoteCards {
            list: list.downgrade(),
            scope: None,
            projected: None,
            generation: 0,
            window_active: window.is_window_active(),
            covered: false,
            _activation: activation,
            _refresh: refresh,
        }
    }

    fn visible(&self) -> bool {
        self.window_active && !self.covered
    }

    /// The list left the screen (a thread over its room), or came back.
    pub fn set_covered(&mut self, covered: bool, cx: &mut Context<Self>) {
        if self.covered != covered {
            self.covered = covered;
            self.reload(cx);
        }
    }

    pub fn close(&mut self) {
        self.generation += 1;
        self.projected = None;
        self.scope = None;
    }

    pub fn show(
        &mut self,
        session: &Arc<NativeSession>,
        room: &str,
        root: Option<&str>,
        limit: usize,
        unread: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.scope = Some(Scope {
            session: Arc::downgrade(session),
            room: room.to_owned(),
            membership: membership(session, room),
            root: root.map(str::to_owned),
            limit,
            unread,
        });
        self.reload(cx);
    }

    fn draw(&self, scope: &Scope, session: &NativeSession, rows: Vec<MessageRow>, cx: &mut Context<Self>) {
        let mut display = scope.group(session, rows);
        if let Some(projected) = &self.projected {
            for (target, attachments) in display.iter_mut().zip(&projected.attachments) {
                target.row.attachments.clone_from(attachments);
            }
        }
        let version = version(session);
        let _ = self.list.update(cx, |list, cx| list.set_ordered_rows(display, version, cx));
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let Some(scope) = self.scope.clone() else { return };
        let read = scope.current().and_then(|session| scope.rows(&session).map(|rows| (session, rows)));
        let Some((session, baseline)) = read else {
            self.projected = None;
            let _ = self.list.update(cx, |list, cx| list.clear(cx));
            return;
        };
        let still = self.visible()
            && self.projected.as_ref().is_some_and(|p| p.baseline == baseline && p.reader.check().is_ok());
        if !still {
            self.projected = None;
        }
        self.draw(&scope, &session, baseline.clone(), cx);
        if !self.visible() || !session.crypto_settings_supported() {
            return;
        }
        let rows: Vec<_> =
            baseline.iter().cloned().map(|row| row.presentation(&scope.room, &session.info.user_id)).collect();
        if !QuoteReader::needed(&rows) {
            return;
        }
        let (generation, room, read) = (self.generation, scope.room.clone(), baseline.clone());
        cx.work(
            async move {
                let reader = native_crypto::access(&session).await?.quote_reader(room).await?;
                let mut projected = Projected { reader, baseline: read, attachments: Vec::new() };
                let rows = projected.reader.project(rows).await?;
                projected.attachments = rows.into_iter().map(|row| row.attachments).collect();
                Ok::<_, Error>(projected)
            },
            move |this, result, cx| {
                if this.generation != generation || !this.visible() {
                    return;
                }
                let session = scope.current().filter(|session| scope.rows(session).as_ref() == Some(&baseline));
                this.projected = result.ok().filter(|p| session.is_some() && p.reader.check().is_ok());
                match session {
                    Some(session) => this.draw(&scope, &session, baseline, cx),
                    None => this.reload(cx),
                }
            },
        );
    }
}
