//! A room's notes in a pane beside the conversation: the markdown rendered like
//! messages, an edit mode on the raw text with a formatting bar, saved whole
//! against the revision the edit started from. Whichever provider keeps the
//! notes hands in its own load and save.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::glib;
use rv_core::markdown;
use rv_core::notes::{CONFLICT, Notes, STRUCTURE};

use crate::composer::{Marks, toolbar};
use crate::i18n::{t, tf};
use crate::rows::short_time;

pub type Answer = Pin<Box<dyn Future<Output = Result<Notes, String>>>>;

/// How one provider reads and writes a room's notes.
pub struct Source {
    pub live: Option<rv_core::notes::Live>,
    pub load: Box<dyn Fn() -> Answer>,
    /// The whole markdown and the revision it replaces.
    pub save: Box<dyn Fn(String, String) -> Answer>,
    /// Changes when the notes may have changed elsewhere; polled while shown.
    pub stamp: Box<dyn Fn() -> Option<String>>,
    /// The signed-in username, for mentions.
    pub me: String,
}

/// An edit left unsaved when the pane closed: its text and the revision it replaces.
#[derive(Debug, Clone)]
pub struct Draft {
    pub text: String,
    pub revision: String,
}

pub struct Page {
    root: adw::ToolbarView,
    source: Source,
    current: RefCell<Notes>,
    stamp: RefCell<Option<String>>,
    editing: Cell<bool>,
    busy: Cell<bool>,
    applying: Cell<bool>,
    paused: Cell<bool>,
    dirty: Cell<Option<Instant>>,
    last_read: Cell<Instant>,
    cursor_tag: gtk::TextTag,
    positions: RefCell<Vec<(String, i32)>>,
    /// What a save replaces: the revision the edit started from, moved only
    /// when a refused save has told the person about the newer one.
    base: RefCell<String>,
    adopt_revision: Cell<bool>,
    stack: gtk::Stack,
    view: gtk::ScrolledWindow,
    editor: gtk::TextView,
    format: gtk::Revealer,
    footer: gtk::Label,
    edit: gtk::Button,
    save: gtk::Button,
    cancel: gtk::Button,
    toasts: adw::ToastOverlay,
}

pub fn panel(room: &str, source: Source, draft: Option<Draft>, on_close: impl Fn() + 'static) -> Rc<Page> {
    let title = gtk::Label::builder()
        .label(format!("{} · {room}", t("notes.title")))
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["heading"])
        .build();
    let header = adw::HeaderBar::builder().title_widget(&title).show_back_button(false).build();
    let close = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text(t("notes.close")).build();
    close.connect_clicked(move |_| on_close());
    header.pack_start(&close);
    let edit = gtk::Button::builder().label(t("notes.edit")).visible(false).build();
    let save = gtk::Button::builder().label(t("notes.save")).css_classes(["suggested-action"]).visible(false).build();
    let cancel = gtk::Button::builder().label(t("notes.cancel")).visible(false).build();
    header.pack_start(&cancel);
    header.pack_end(&edit);
    header.pack_end(&save);
    let view = gtk::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    let editor = gtk::TextView::builder()
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(12)
        .bottom_margin(12)
        .left_margin(12)
        .right_margin(12)
        .build();
    let editor_scroll = gtk::ScrolledWindow::builder().vexpand(true).child(&editor).build();
    let format = gtk::Revealer::builder().reveal_child(false).build();
    let stack = gtk::Stack::new();
    stack.add_named(
        &gtk::Spinner::builder().spinning(true).halign(gtk::Align::Center).valign(gtk::Align::Center).build(),
        Some("loading"),
    );
    stack.add_named(&view, Some("view"));
    stack.add_named(&editor_scroll, Some("edit"));
    let footer = gtk::Label::builder()
        .xalign(0.0)
        .css_classes(["dim-label", "caption"])
        .margin_start(12)
        .margin_end(12)
        .margin_top(6)
        .margin_bottom(6)
        .build();
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    body.append(&format);
    body.append(&stack);
    body.append(&footer);
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&body));
    let page = adw::ToolbarView::new();
    page.add_top_bar(&header);
    page.set_content(Some(&toasts));
    format.set_child(Some(&toolbar(&editor, Marks::Notes)));
    let cursor_tag = gtk::TextTag::builder().background("#3584e4").foreground("white").build();
    editor.buffer().tag_table().add(&cursor_tag);
    footer.set_wrap(true);
    let this = Rc::new(Page {
        root: page,
        stamp: RefCell::new((source.stamp)()),
        source,
        current: RefCell::default(),
        editing: Cell::new(false),
        busy: Cell::new(false),
        applying: Cell::new(false),
        paused: Cell::new(false),
        dirty: Cell::new(None),
        last_read: Cell::new(Instant::now()),
        cursor_tag,
        positions: RefCell::default(),
        base: RefCell::default(),
        adopt_revision: Cell::new(false),
        stack,
        view,
        editor,
        format,
        footer,
        edit,
        save,
        cancel,
        toasts,
    });
    let weak = Rc::downgrade(&this);
    this.edit.connect_clicked(move |_| {
        if let Some(this) = weak.upgrade() {
            this.start_editing();
        }
    });
    let weak = Rc::downgrade(&this);
    this.cancel.connect_clicked(move |_| {
        if let Some(this) = weak.upgrade() {
            this.editing.set(false);
            this.show();
        }
    });
    let weak = Rc::downgrade(&this);
    this.save.connect_clicked(move |_| {
        if let Some(this) = weak.upgrade() {
            this.commit(false);
        }
    });
    let weak = Rc::downgrade(&this);
    if this.source.live.is_some() {
        let weak = weak.clone();
        this.editor.buffer().connect_changed(move |_| {
            if let Some(page) = weak.upgrade()
                && page.editing.get()
                && !page.applying.get()
            {
                page.dirty.set(Some(Instant::now()));
                page.positions.take();
            }
        });
    }
    let period = if this.source.live.is_some() { Duration::from_millis(250) } else { Duration::from_secs(2) };
    glib::timeout_add_local(period, move || {
        let Some(this) = weak.upgrade() else { return glib::ControlFlow::Break };
        if let Some(live) = &this.source.live {
            this.live_tick(live);
            return glib::ControlFlow::Continue;
        }
        let stamp = (this.source.stamp)();
        if stamp != *this.stamp.borrow() {
            this.stamp.replace(stamp);
            this.reload(false);
        }
        glib::ControlFlow::Continue
    });
    if let Some(draft) = draft {
        this.edit_text(&draft.text, draft.revision);
        this.paused.set(true);
    }
    this.reload(true);
    this
}

impl Page {
    pub fn widget(&self) -> &adw::ToolbarView {
        &self.root
    }

    /// The edit in progress, for when the pane closes.
    pub fn draft(&self) -> Option<Draft> {
        if !self.editing.get() {
            return None;
        }
        let buffer = self.editor.buffer();
        let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true).to_string();
        if self.source.live.is_some() && text == self.current.borrow().markdown && !self.busy.get() {
            return None;
        }
        Some(Draft { text, revision: self.base.borrow().clone() })
    }

    fn live_tick(self: &Rc<Self>, live: &rv_core::notes::Live) {
        let buffer = self.editor.buffer();
        let state = live.updates.borrow().clone();
        if self.editing.get() {
            let cursor = Some(buffer.cursor_position());
            live.cursor.send_if_modified(|position| {
                if *position == cursor {
                    return false;
                }
                *position = cursor;
                true
            });
            let positions: Vec<_> = state
                .cursors
                .values()
                .filter(|c| c.seen.elapsed() < Duration::from_secs(15))
                .map(|c| (c.name.clone(), c.offset.min(buffer.char_count())))
                .collect();
            if *self.positions.borrow() != positions {
                buffer.remove_tag(&self.cursor_tag, &buffer.start_iter(), &buffer.end_iter());
                for (_, offset) in &positions {
                    let mut start = buffer.iter_at_offset(*offset);
                    if start.is_end() {
                        start.backward_char();
                    }
                    let mut end = start;
                    end.forward_char();
                    buffer.apply_tag(&self.cursor_tag, &start, &end);
                }
                self.positions.replace(positions);
            }
            let mut labels = vec![t(if self.paused.get() { "notes.paused" } else { "notes.live" }).to_string()];
            for (name, offset) in self.positions.borrow().iter() {
                let at = buffer.iter_at_offset(*offset);
                labels.push(format!("{name} ({}:{})", at.line() + 1, at.line_offset() + 1));
            }
            let label = labels.join("  ·  ");
            if self.footer.label().as_str() != label {
                self.footer.set_label(&label);
            }
        }
        if self.busy.get() || (self.editing.get() && self.paused.get()) {
            return;
        }
        let elapsed = self.last_read.get().elapsed();
        let revision = self.current.borrow().revision.parse::<i64>().unwrap_or_default();
        if (state.sequence > revision && elapsed >= Duration::from_millis(750)) || elapsed >= Duration::from_secs(15) {
            self.reload(false);
        } else if self.editing.get() && self.dirty.get().is_some_and(|at| at.elapsed() >= Duration::from_secs(1)) {
            self.commit(true);
        }
    }

    fn set_busy(&self, busy: bool) {
        self.busy.set(busy);
        self.save.set_sensitive(!busy);
        self.cancel.set_sensitive(!busy);
    }

    fn integrate(&self, notes: &Notes, base: &str) {
        let buffer = self.editor.buffer();
        let local = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
        if local.as_str() != notes.markdown && notes.markdown != base {
            let Some(change) = remote_change(base, &local, &notes.markdown) else {
                self.paused.set(true);
                self.toast(t("notes.conflict"));
                self.base.replace(notes.revision.clone());
                return;
            };
            self.applying.set(true);
            let mut start = buffer.iter_at_offset(change.start);
            let mut end = buffer.iter_at_offset(change.end);
            buffer.begin_irreversible_action();
            buffer.delete(&mut start, &mut end);
            buffer.insert(&mut start, &change.text);
            buffer.end_irreversible_action();
            self.applying.set(false);
            self.positions.take();
        }
        self.base.replace(notes.revision.clone());
        if buffer.text(&buffer.start_iter(), &buffer.end_iter(), true).as_str() == notes.markdown {
            self.dirty.set(None);
        }
    }

    fn reload(self: &Rc<Self>, first: bool) {
        if self.source.live.is_some() {
            self.set_busy(true);
        }
        self.last_read.set(Instant::now());
        let weak = Rc::downgrade(self);
        let answer = (self.source.load)();
        glib::spawn_future_local(async move {
            let result = answer.await;
            let Some(this) = weak.upgrade() else { return };
            if this.source.live.is_some() {
                this.set_busy(false);
            }
            match result {
                Ok(notes) => {
                    if this.source.live.is_some() {
                        let old = this.current.borrow();
                        if notes.revision.parse::<i64>().ok() < old.revision.parse::<i64>().ok() {
                            return;
                        }
                        if this.editing.get() && !this.paused.get() {
                            this.integrate(&notes, &old.markdown);
                        }
                        if notes == *old && !first && !this.adopt_revision.get() {
                            return;
                        }
                    }
                    if this.adopt_revision.take() {
                        this.base.replace(notes.revision.clone());
                    }
                    this.current.replace(notes);
                    if !this.editing.get() {
                        this.show();
                    }
                }
                Err(_) if first && !this.editing.get() => {
                    this.stack.set_visible_child_name("view");
                    this.view.set_child(Some(&placeholder(t("notes.load_failed"))));
                }
                Err(_) => {}
            }
        });
    }

    fn show(&self) {
        if let Some(live) = &self.source.live {
            let _ = live.cursor.send(None);
        }
        self.paused.set(false);
        self.dirty.set(None);
        let notes = self.current.borrow();
        let content: gtk::Widget = if notes.markdown.trim().is_empty() {
            placeholder(t("notes.empty")).upcast()
        } else {
            let ctx = markdown::Context { me: &self.source.me, names: None };
            let rendered =
                crate::markdown_view::view(&markdown::render(None, Some(&notes.markdown), &ctx), &["notes-text"]);
            rendered.set_margin_start(16);
            rendered.set_margin_end(16);
            rendered.set_margin_top(12);
            rendered.set_margin_bottom(12);
            rendered.set_valign(gtk::Align::Start);
            rendered.upcast()
        };
        self.view.set_child(Some(&content));
        self.stack.set_visible_child_name("view");
        self.format.set_reveal_child(false);
        self.edit.set_visible(notes.editable);
        self.save.set_visible(false);
        self.cancel.set_visible(false);
        self.footer.set_label(&edited(&notes));
        self.footer.set_visible(!self.footer.label().is_empty());
    }

    pub fn start_editing(&self) {
        let (text, revision) = {
            let notes = self.current.borrow();
            (notes.markdown.clone(), notes.revision.clone())
        };
        self.edit_text(&text, revision);
    }

    fn edit_text(&self, text: &str, revision: String) {
        self.base.replace(revision);
        self.editor.buffer().set_text(text);
        self.editing.set(true);
        self.adopt_revision.set(false);
        if self.source.live.is_some() {
            self.positions.take();
            self.cancel.set_label(t("notes.discard"));
            self.footer.set_visible(true);
            self.footer.set_label(t("notes.live"));
        }
        self.format.set_reveal_child(true);
        self.stack.set_visible_child_name("edit");
        self.edit.set_visible(false);
        self.save.set_visible(true);
        self.save.set_sensitive(!self.busy.get());
        self.cancel.set_visible(true);
        self.editor.grab_focus();
    }

    fn commit(self: &Rc<Self>, automatic: bool) {
        if self.busy.get() {
            return;
        }
        let buffer = self.editor.buffer();
        let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true).to_string();
        let revision = self.base.borrow().clone();
        self.set_busy(true);
        self.dirty.set(None);
        let weak = Rc::downgrade(self);
        let answer = (self.source.save)(text.clone(), revision);
        glib::spawn_future_local(async move {
            let result = answer.await;
            let Some(this) = weak.upgrade() else { return };
            this.set_busy(false);
            match result {
                Ok(notes) => {
                    this.paused.set(false);
                    if this.source.live.is_some() {
                        this.integrate(&notes, &text);
                    }
                    this.current.replace(notes);
                    this.stamp.replace((this.source.stamp)());
                    if !automatic && this.dirty.get().is_none() && !this.paused.get() {
                        this.editing.set(false);
                        this.show();
                    }
                }
                Err(code) if code == CONFLICT => {
                    if automatic {
                        this.dirty.set(Some(Instant::now()));
                    } else {
                        this.toast(t("notes.conflict"));
                        this.paused.set(true);
                        this.adopt_revision.set(true);
                    }
                    this.reload(false);
                }
                Err(code) => {
                    this.paused.set(true);
                    this.toast(t(if code == STRUCTURE { "notes.structure" } else { "notes.save_failed" }));
                }
            }
        });
    }

    fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::new(text));
    }
}

fn placeholder(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .css_classes(["dim-label"])
        .margin_top(24)
        .margin_bottom(24)
        .margin_start(16)
        .margin_end(16)
        .valign(gtk::Align::Start)
        .build()
}

fn edited(notes: &Notes) -> String {
    match (notes.updated_by.as_deref(), notes.updated_ms()) {
        (Some(name), Some(at)) => tf("notes.edited", &[("name", name), ("time", &short_time(at))]),
        _ => String::new(),
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Change {
    start: i32,
    end: i32,
    text: String,
}

fn change(base: &str, edited: &str) -> Change {
    let start = base.chars().zip(edited.chars()).take_while(|(a, b)| a == b).count();
    let len = base.chars().count();
    let new_len = edited.chars().count();
    let same_end =
        base.chars().rev().zip(edited.chars().rev()).take(len.min(new_len) - start).take_while(|(a, b)| a == b).count();
    Change {
        start: start as i32,
        end: (len - same_end) as i32,
        text: edited.chars().skip(start).take(new_len - start - same_end).collect(),
    }
}

fn remote_change(base: &str, local: &str, remote: &str) -> Option<Change> {
    let mut incoming = change(base, remote);
    if local == base {
        return Some(incoming);
    }
    let mine = change(base, local);
    if mine.start == incoming.start {
        return None;
    }
    if mine.end <= incoming.start {
        let shift = mine.text.chars().count() as i32 - (mine.end - mine.start);
        incoming.start += shift;
        incoming.end += shift;
    } else if incoming.end > mine.start {
        return None;
    }
    Some(incoming)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a GTK display"]
    fn live_editor_keeps_typing_during_save_and_publishes_the_current_offset() {
        adw::init().unwrap();
        let (cursor, positions) = tokio::sync::watch::channel(None);
        let (_updates, updates) = tokio::sync::watch::channel(Default::default());
        let source = Source {
            live: Some(rv_core::notes::Live { cursor, updates }),
            load: Box::new(|| {
                Box::pin(async {
                    Ok(Notes { markdown: "hello".into(), revision: "1".into(), editable: true, ..Default::default() })
                })
            }),
            save: Box::new(|markdown, revision| {
                Box::pin(async move {
                    assert_eq!(markdown, "hello 👋");
                    assert_eq!(revision, "1");
                    Ok(Notes { markdown, revision: "2".into(), editable: true, ..Default::default() })
                })
            }),
            stamp: Box::new(|| None),
            me: "editor".into(),
        };
        let page = panel("room", source, None, || {});
        let settle = || {
            let context = glib::MainContext::default();
            let start = Instant::now();
            while page.busy.get() {
                assert!(start.elapsed() < Duration::from_secs(2));
                context.iteration(false);
            }
        };
        settle();
        page.start_editing();
        let buffer = page.editor.buffer();
        buffer.insert_at_cursor(" 👋");
        page.dirty.set(Some(Instant::now() - Duration::from_secs(2)));
        page.live_tick(page.source.live.as_ref().unwrap());
        assert_eq!(*positions.borrow(), Some(7));
        assert!(page.busy.get());
        buffer.insert_at_cursor("!");
        settle();
        let draft = page.draft().unwrap();
        assert_eq!(draft.text, "hello 👋!");
        assert_eq!(draft.revision, "2");
        assert!(page.dirty.get().is_some());
        page.cancel.emit_clicked();
        assert_eq!(*positions.borrow(), None);
    }

    fn merged(base: &str, local: &str, remote: &str) -> Option<String> {
        let patch = remote_change(base, local, remote)?;
        let mut chars: Vec<_> = local.chars().collect();
        chars.splice(patch.start as usize..patch.end as usize, patch.text.chars());
        Some(chars.into_iter().collect())
    }

    #[test]
    fn concurrent_edits_to_separate_passages_keep_unicode_positions() {
        let base = "🫖 Café\n2. Milk";
        let local = "🫖 Café noir\n2. Milk";
        let remote = "🫖 Café\n2. Lait";
        let both = Some("🫖 Café noir\n2. Lait".to_owned());
        assert_eq!(merged(base, local, remote), both);
        assert_eq!(merged(base, remote, local), both);
        assert_eq!(merged(base, base, ""), Some(String::new()));
    }

    #[test]
    fn a_save_response_preserves_later_keystrokes_and_stops_on_conflicts() {
        let sent = "new text";
        assert_eq!(merged(sent, "new text here", "New text"), Some("New text here".to_owned()));
        assert!(merged(sent, "edited text", "other text").is_none());
        assert!(merged(sent, "new text here", "new text there").is_none());
        assert!(merged("", "one", "two").is_none());
    }
}
