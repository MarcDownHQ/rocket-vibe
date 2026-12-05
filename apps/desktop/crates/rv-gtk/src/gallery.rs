//! A room's "Media and files": a grid of its images and videos, a list of
//! its other files, a page at a time as either is scrolled. Each opens
//! through the timeline's own viewer and file cards.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};
use rv_core::provider::Chat;
use rv_core::room_files::{RoomFile, RoomFileKind, RoomFilePage};

use crate::i18n::t;
use crate::{media, on_tokio, widgets};

const TILE: i32 = 112;
/// Pages read on their own while the shown tab cannot scroll yet.
const AUTOMATIC_PAGES: u32 = 4;

pub fn provider_of(chat: &Chat) -> media::Provider {
    match chat {
        Chat::Legacy(s) => media::Provider::RocketChat(s.clone()),
        Chat::Native(s) => media::Provider::Vibez(s.clone()),
        Chat::WhatsApp(s) => media::Provider::WhatsApp(s.clone()),
    }
}

struct Tab {
    stack: gtk::Stack,
    scroller: gtk::ScrolledWindow,
    more: gtk::Button,
    count: Cell<usize>,
}

impl Tab {
    fn new(content: &impl IsA<gtk::Widget>, empty: &str, icon: &str, retry: &gtk::Button) -> Rc<Tab> {
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(content)
            .build();
        let stack = gtk::Stack::new();
        stack.add_named(&gtk::Spinner::builder().spinning(true).halign(gtk::Align::Center).build(), Some("loading"));
        stack.add_named(&scroller, Some("list"));
        let empty = adw::StatusPage::builder().icon_name(icon).title(empty).build();
        let more = gtk::Button::builder()
            .label(t("gallery.more"))
            .halign(gtk::Align::Center)
            .css_classes(["pill"])
            .visible(false)
            .build();
        let shared = retry.clone();
        more.connect_clicked(move |_| shared.emit_clicked());
        empty.set_child(Some(&more));
        stack.add_named(&empty, Some("empty"));
        let failed = adw::StatusPage::builder().icon_name("dialog-warning-symbolic").title(t("gallery.failed")).build();
        let button = gtk::Button::builder()
            .label(t("gallery.retry"))
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        let shared = retry.clone();
        button.connect_clicked(move |_| shared.emit_clicked());
        failed.set_child(Some(&button));
        stack.add_named(&failed, Some("failed"));
        stack.set_visible_child_name("loading");
        Rc::new(Tab { stack, scroller, more, count: Cell::new(0) })
    }

    /// Whether more of it would show without scrolling.
    fn short(&self) -> bool {
        let adjustment = self.scroller.vadjustment();
        adjustment.upper() <= adjustment.page_size() + 1.0
    }

    fn settle(&self, loading: bool, failed: bool, more: bool) {
        let name = match (self.count.get(), failed) {
            (0, true) => "failed",
            (0, _) if loading => "loading",
            (0, _) => "empty",
            _ => "list",
        };
        self.more.set_visible(more && !loading);
        self.stack.set_visible_child_name(name);
    }
}

struct Gallery {
    chat: Chat,
    provider: media::Provider,
    rid: String,
    next: RefCell<Option<String>>,
    started: Cell<bool>,
    loading: Cell<bool>,
    failed: Cell<bool>,
    automatic: Cell<u32>,
    grid: gtk::FlowBox,
    list: gtk::ListBox,
    media: Rc<Tab>,
    files: Rc<Tab>,
    tabs: adw::ViewStack,
    dialog: glib::WeakRef<adw::Dialog>,
}

/// Opens it over `parent`. `local`: the files already at hand (a Vibez
/// private room's open view), shown as they are instead of asking the account.
/// `export`: "Export chat" in its header, for a room with no information dialog.
pub fn open(
    parent: &impl IsA<gtk::Widget>,
    chat: Chat,
    rid: &str,
    local: Option<Vec<RoomFile>>,
    export: Option<Rc<dyn Fn()>>,
) {
    let grid = gtk::FlowBox::builder()
        .homogeneous(true)
        .selection_mode(gtk::SelectionMode::None)
        .min_children_per_line(3)
        .max_children_per_line(8)
        .column_spacing(4)
        .row_spacing(4)
        .valign(gtk::Align::Start)
        .margin_start(8)
        .margin_end(8)
        .margin_top(8)
        .margin_bottom(8)
        .css_classes(["gallery-grid"])
        .build();
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .valign(gtk::Align::Start)
        .margin_start(8)
        .margin_end(8)
        .margin_top(8)
        .margin_bottom(8)
        .css_classes(["gallery-files"])
        .build();
    let retry = gtk::Button::new();
    let media_tab = Tab::new(&grid, t("gallery.no_media"), "image-x-generic-symbolic", &retry);
    let files_tab = Tab::new(&list, t("gallery.no_files"), "text-x-generic-symbolic", &retry);
    let tabs = adw::ViewStack::new();
    tabs.add_titled_with_icon(&media_tab.stack, Some("media"), t("gallery.media"), "image-x-generic-symbolic");
    tabs.add_titled_with_icon(&files_tab.stack, Some("files"), t("gallery.files"), "folder-documents-symbolic");
    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(
        &adw::ViewSwitcher::builder().stack(&tabs).policy(adw::ViewSwitcherPolicy::Wide).build(),
    ));
    if let Some(export) = export {
        let button = gtk::Button::builder()
            .icon_name("document-save-symbolic")
            .tooltip_text(t("export.action"))
            .css_classes(["flat"])
            .build();
        button.connect_clicked(move |_| export());
        header.pack_start(&button);
    }
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&tabs));
    let dialog = adw::Dialog::builder()
        .title(t("gallery.title"))
        .content_width(560)
        .content_height(640)
        .child(&view)
        .css_classes(["room-gallery"])
        .build();
    let gallery = Rc::new(Gallery {
        provider: provider_of(&chat),
        chat,
        rid: rid.to_owned(),
        next: RefCell::new(None),
        started: Cell::new(false),
        loading: Cell::new(false),
        failed: Cell::new(false),
        automatic: Cell::new(0),
        grid,
        list,
        media: media_tab,
        files: files_tab,
        tabs,
        dialog: dialog.downgrade(),
    });
    let weak = Rc::downgrade(&gallery);
    retry.connect_clicked(move |_| {
        if let Some(gallery) = weak.upgrade() {
            gallery.automatic.set(0);
            gallery.load();
        }
    });
    for tab in [&gallery.media, &gallery.files] {
        let weak = Rc::downgrade(&gallery);
        tab.scroller.connect_edge_reached(move |_, edge| {
            if edge == gtk::PositionType::Bottom
                && let Some(gallery) = weak.upgrade()
            {
                gallery.automatic.set(0);
                gallery.load();
            }
        });
    }
    let weak = Rc::downgrade(&gallery);
    gallery.tabs.connect_visible_child_notify(move |_| {
        if let Some(gallery) = weak.upgrade() {
            gallery.automatic.set(0);
            gallery.fill_shown();
        }
    });
    let keep = gallery.clone();
    dialog.connect_closed(move |_| {
        keep.next.replace(None);
        keep.started.set(true);
    });
    widgets::present(&dialog, Some(parent));
    match local {
        Some(files) => {
            gallery.started.set(true);
            gallery.add(RoomFilePage { files, next: None });
        }
        None => gallery.load(),
    }
}

impl Gallery {
    fn shown(&self) -> &Rc<Tab> {
        if self.tabs.visible_child_name().as_deref() == Some("files") { &self.files } else { &self.media }
    }

    fn settle(&self) {
        let (loading, failed, more) = (self.loading.get(), self.failed.get(), self.next.borrow().is_some());
        self.media.settle(loading, failed, more);
        self.files.settle(loading, failed, more);
    }

    fn load(self: &Rc<Self>) {
        if self.loading.get() || self.dialog.upgrade().is_none() {
            return;
        }
        let cursor = self.next.borrow().clone();
        if self.started.get() && cursor.is_none() {
            return;
        }
        self.started.set(true);
        self.loading.set(true);
        self.failed.set(false);
        self.settle();
        let (chat, rid, weak) = (self.chat.clone(), self.rid.clone(), Rc::downgrade(self));
        glib::spawn_future_local(async move {
            let page = on_tokio(async move { chat.room_files(&rid, cursor.as_deref()).await }).await;
            let Some(gallery) = weak.upgrade() else { return };
            gallery.loading.set(false);
            match page {
                Ok(page) => gallery.add(page),
                Err(_) => {
                    gallery.failed.set(true);
                    gallery.settle();
                }
            }
        });
    }

    fn add(self: &Rc<Self>, page: RoomFilePage) {
        for file in page.files {
            if file.is_media() {
                self.grid.append(&media_tile(&self.provider, &file));
                self.media.count.set(self.media.count.get() + 1);
            } else {
                self.list.append(&file_row(&self.provider, &file));
                self.files.count.set(self.files.count.get() + 1);
            }
        }
        self.next.replace(page.next);
        self.settle();
        self.fill_shown();
    }

    /// Reads on while the shown tab does not fill its height, a few pages at
    /// most: an empty tab then offers more (REST is rate-limited).
    fn fill_shown(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            let Some(gallery) = weak.upgrade() else { return };
            let empty = gallery.shown().count.get() == 0;
            if gallery.next.borrow().is_none()
                || gallery.loading.get()
                || gallery.failed.get()
                || gallery.automatic.get() >= AUTOMATIC_PAGES
            {
                return;
            }
            if empty || gallery.shown().short() {
                gallery.automatic.set(gallery.automatic.get() + 1);
                gallery.load();
            }
        });
    }
}

fn media_tile(provider: &media::Provider, file: &RoomFile) -> gtk::Widget {
    let frame = widgets::media_frame(TILE, TILE, &["gallery-tile"]);
    frame.set_halign(gtk::Align::Fill);
    frame.set_cursor(gdk::Cursor::from_name("pointer", None).as_ref());
    frame.set_tooltip_text(Some(&format!("{}\n{}", file.name, file.detail())));
    if file.kind == RoomFileKind::Image {
        let weak = frame.downgrade();
        let shown = file.thumbnail.clone().unwrap_or_else(|| file.source.clone());
        media::load_provider(provider.clone(), &shown, move |texture| {
            let Some(frame) = weak.upgrade() else { return };
            let picture =
                gtk::Picture::builder().paintable(texture).content_fit(gtk::ContentFit::Cover).can_shrink(true).build();
            frame.add_overlay(&picture);
        });
    } else {
        let play = gtk::Image::builder()
            .icon_name("media-playback-start-symbolic")
            .pixel_size(32)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .css_classes(["gallery-play"])
            .build();
        frame.add_overlay(&play);
    }
    let click = gtk::GestureClick::new();
    let (provider, file) = (provider.clone(), file.clone());
    click.connect_released(move |gesture, _, _, _| {
        let Some(widget) = gesture.widget() else { return };
        open_media(&widget, &provider, &file);
    });
    frame.add_controller(click);
    frame.upcast()
}

/// An image in the timeline's viewer; a video in the timeline's player card.
fn open_media(widget: &gtk::Widget, provider: &media::Provider, file: &RoomFile) {
    if file.kind == RoomFileKind::Image {
        let (widget, title, source) = (widget.clone(), file.name.clone(), file.source.clone());
        let frames = media::provider_frames(provider, &source);
        let authority = (provider.clone(), source.clone());
        media::load_provider(provider.clone(), &source, move |texture| {
            crate::rows::open_viewer_provider(&widget, texture, &title, frames, Some(authority))
        });
        return;
    }
    let card = crate::cards::file_provider(provider.clone(), &file.attachment());
    card.set_margin_start(12);
    card.set_margin_end(12);
    card.set_margin_top(12);
    card.set_margin_bottom(12);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&card));
    let title = if file.name.is_empty() { t("gallery.video").to_owned() } else { file.name.clone() };
    let dialog = adw::Dialog::builder().title(title).content_width(520).child(&view).build();
    widgets::present(&dialog, Some(widget));
}

fn file_row(provider: &media::Provider, file: &RoomFile) -> gtk::Widget {
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .margin_top(4)
        .margin_bottom(4)
        .css_classes(["gallery-file"])
        .build();
    column.append(&crate::cards::file_provider(provider.clone(), &file.attachment()));
    let detail = crate::rows::label(&file.detail(), &["file-detail"]);
    detail.set_margin_start(4);
    column.append(&detail);
    gtk::ListBoxRow::builder().activatable(false).child(&column).build().upcast()
}
