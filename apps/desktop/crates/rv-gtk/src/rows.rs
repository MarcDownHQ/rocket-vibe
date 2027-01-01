//! One room row, one message row: widgets built from store rows.

use std::sync::Arc;

use adw::prelude::*;
use chrono::Local;
use gtk::{gdk, gio, glib, pango};
pub use rv_core::media::room_avatar_path;
use rv_core::media::{ImageAttachment, display_size, image_attachments};
use rv_core::session::Session;
use rv_core::store::{MessageRow, RoomRow};
use rv_core::timeline::is_system;
pub use rv_core::timeline::{Display, group, local};
use rv_core::{content, markdown};

use crate::i18n::{self, t, tn};
use crate::media::Watch;
use crate::widgets::{self, TileSize};
use crate::{cards, markdown_view, media};

/// What a message row asks of the page showing it.
pub enum RowEvent {
    Retry(String),
    /// The actions menu, at `(x, y)` in `anchor`'s coordinates.
    Menu {
        row: Box<MessageRow>,
        anchor: gtk::Widget,
        x: f64,
        y: f64,
        /// The link right-clicked in the text, if any.
        link: Option<String>,
    },
    JoinCall(String),
    /// A Vibez call row's button: the open room's voice, `ring` to call
    /// the other member of a direct room back.
    VoiceCall {
        ring: bool,
    },
    /// The meeting link of a call, by call id.
    CallInfo(String),
    /// Someone's profile, by username.
    Profile(String),
    React {
        id: String,
        shortcode: String,
        add: bool,
    },
    OpenThread(String),
    JumpTo(String),
    /// A card's button or menu choice (Mattermost), on the post it belongs to.
    CardAction {
        post: String,
        action: rv_core::content::CardAction,
        selected: Option<String>,
        anchor: gtk::Widget,
        done: cards::PressDone,
    },
    /// A card menu's people or channels for a search term.
    CardMenuOptions {
        source: rv_core::content::MenuSource,
        term: String,
        reply: cards::MenuReply,
    },
    /// A discussion card's Open, by the discussion's rid (Rocket.Chat).
    OpenDiscussion(String),
    /// The in-place editor: Enter saves, Escape gives up.
    SaveEdit,
    CancelEdit,
}

pub type OnRowEvent = std::rc::Rc<dyn Fn(RowEvent)>;

pub fn short_time(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    let t = local(ts);
    let today = Local::now().date_naive();
    let days = (today - t.date_naive()).num_days();
    if days == 0 {
        t.format("%H:%M").to_string()
    } else if days < 7 {
        t.format_localized("%a", i18n::locale()).to_string()
    } else {
        t.format("%d/%m/%Y").to_string()
    }
}

/// A system message reads as a sentence after its author's name.
pub fn system_line(row: &MessageRow) -> String {
    let author = row.author.as_deref().unwrap_or_default();
    match row.system_type.as_deref() {
        Some("e2e") => t("message.encrypted").to_owned(),
        Some(kind) => format!("{author} {}", i18n::system_message(kind, row.text.as_deref().unwrap_or_default())),
        None => String::new(),
    }
}

pub fn presence_dot(p: rv_core::live::Presence, classes: &[&str]) -> gtk::Widget {
    let dot = gtk::Box::builder()
        .css_classes(["presence", p.as_str()])
        .halign(gtk::Align::End)
        .valign(gtk::Align::End)
        .tooltip_text(t(&format!("presence.{}", p.as_str())))
        .build();
    for class in classes {
        dot.add_css_class(class);
    }
    dot.upcast()
}

pub fn label(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).css_classes(classes.to_vec()).build()
}

/// A gradient tile that receives the real photo once (and if) it loads.
pub fn with_photo(tile: gtk::Widget, session: Option<&Arc<Session>>, path: Option<String>) -> gtk::Widget {
    if let (Some(session), Some(path)) = (session, path) {
        let weak = tile.downgrade();
        media::load(session, &path, move |texture| {
            if let Some(tile) = weak.upgrade() {
                widgets::set_photo(&tile, texture);
            }
        });
    }
    tile
}
/// A person's photo on whichever server the account speaks to: by username
/// and photo version on Rocket.Chat and Mattermost, by file id on Vibez
/// (`version` is the one or the other).
pub fn person_photo(
    tile: gtk::Widget,
    chat: &rv_core::provider::Chat,
    username: &str,
    version: Option<String>,
) -> gtk::Widget {
    use rv_core::media::{AvatarTarget, avatar_path};
    use rv_core::provider::Chat;
    match chat {
        Chat::Legacy(s) => {
            with_photo(tile, Some(s), Some(avatar_path(AvatarTarget::User(username), version.as_deref())))
        }
        Chat::Native(s) => with_native_photo(tile, s, version),
        // Its photos are bytes from the helper, by jid.
        Chat::WhatsApp(s) => {
            if let Some(bytes) = s.photo(username)
                && let Ok(texture) = gtk::gdk::Texture::from_bytes(&glib::Bytes::from(&bytes[..]))
            {
                crate::widgets::set_photo(&tile, &texture);
            }
            tile
        }
    }
}

pub fn with_native_photo(
    tile: gtk::Widget,
    session: &Arc<rv_core::native::NativeSession>,
    id: Option<String>,
) -> gtk::Widget {
    if let Some(id) = id {
        let (weak, s) = (tile.downgrade(), session.clone());
        glib::spawn_future_local(async move {
            let key = id.clone();
            let reader = s.clone();
            let bytes = crate::on_tokio(async move {
                if let Some((room, revision)) = key.strip_prefix("room:").and_then(|v| v.split_once(':')) {
                    reader.room_avatar(room, revision).await
                } else {
                    reader.profile_avatar(&key).await
                }
            })
            .await;
            let current = if let Some((room, revision)) = id.strip_prefix("room:").and_then(|v| v.split_once(':')) {
                s.room_avatar_current(room, revision)
            } else {
                s.avatar_current(&id).unwrap_or(false)
            };
            if !current {
                return;
            }
            if let (Some(tile), Ok(bytes)) = (weak.upgrade(), bytes)
                && let Ok(texture) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes))
            {
                widgets::set_photo(&tile, &texture);
            }
        });
    }
    tile
}

/// A click on an author's photo or name opens their profile.
fn opens_profile(widget: &impl IsA<gtk::Widget>, on_event: OnRowEvent, username: &str) {
    let click = gtk::GestureClick::new();
    let username = username.to_owned();
    click.connect_released(move |_, _, _, _| on_event(RowEvent::Profile(username.clone())));
    widget.as_ref().set_cursor(gdk::Cursor::from_name("pointer", None).as_ref());
    widget.as_ref().add_controller(click);
}

pub fn room_tile(name: &str, kind: &str, encrypted: bool, size: TileSize) -> gtk::Widget {
    if encrypted {
        return widgets::icon_tile(name, "channel-secure-symbolic", size, true);
    }
    if kind == "p" {
        return widgets::icon_tile(name, "channel-secure-symbolic", size, false);
    }
    let glyph = if kind == "d" { widgets::initial(name) } else { "#".to_owned() };
    widgets::tile(name, &glyph, size, false)
}

pub fn open_viewer(parent: &gtk::Widget, texture: &gdk::Texture, title: &str, frames: Option<media::Frames>) {
    open_viewer_provider(parent, texture, title, frames, None)
}
pub(crate) fn open_viewer_provider(
    parent: &gtk::Widget,
    texture: &gdk::Texture,
    title: &str,
    frames: Option<media::Frames>,
    authority: Option<(media::Provider, String)>,
) {
    let page = adw::ToolbarView::new();
    page.add_top_bar(&adw::HeaderBar::new());
    let dialog = image_dialog(parent, &page);
    dialog.set_title(title);
    let picture = viewer_picture(&dialog, texture, title, frames);
    page.set_content(Some(&zoomable(&picture)));
    widgets::present(&dialog, Some(parent));
    if let Some((provider, path)) = authority {
        closes_when_withdrawn(&dialog, &picture, &provider, &path);
    }
}

fn image_dialog(parent: &gtk::Widget, page: &adw::ToolbarView) -> adw::Dialog {
    let (width, height) = parent
        .root()
        .and_downcast::<gtk::Window>()
        .map_or((1000, 760), |window| ((window.width() - 64).max(320), (window.height() - 64).max(240)));
    adw::Dialog::builder().content_width(width).content_height(height).child(page).build()
}

pub(crate) fn zoomable(picture: &gtk::Picture) -> gtk::Box {
    let view = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::External)
        .vscrollbar_policy(gtk::PolicyType::External)
        .vexpand(true)
        .child(picture)
        .build();
    let zoom = gtk::Adjustment::new(1., 1., 12., 0., 0., 0.);
    let (horizontal, vertical) = (view.hadjustment(), view.vadjustment());
    let (weak, scale) = (view.downgrade(), zoom.downgrade());
    let target = picture.downgrade();
    let resize = move || {
        let (Some(view), Some(zoom), Some(picture)) = (weak.upgrade(), scale.upgrade(), target.upgrade()) else {
            return;
        };
        let Some(frame) = picture.paintable() else { return };
        let (width, height) = (frame.intrinsic_width() as f64, frame.intrinsic_height() as f64);
        if width <= 0. || height <= 0. {
            return;
        }
        let fit = (view.hadjustment().page_size() / width).min(view.vadjustment().page_size() / height);
        let factor = fit * zoom.value();
        picture.set_size_request((width * factor).round() as i32, (height * factor).round() as i32);
    };
    for adjustment in [&horizontal, &vertical] {
        let update = resize.clone();
        let last = std::cell::Cell::new(0.);
        adjustment.connect_changed(move |axis| {
            let old = last.replace(axis.upper());
            if old != axis.upper() && old > 0. {
                let center = (axis.value() + axis.page_size() / 2.) / old;
                axis.set_value(center * axis.upper() - axis.page_size() / 2.);
            }
            update();
        });
    }
    let changed = resize.clone();
    picture.connect_paintable_notify(move |_| changed());
    zoom.connect_value_changed(move |_| resize());
    let drag = gtk::GestureDrag::new();
    let start = std::rc::Rc::new(std::cell::Cell::new((0., 0.)));
    let origin = start.clone();
    let (x, y) = (horizontal.clone(), vertical.clone());
    drag.connect_drag_begin(move |_, _, _| start.set((x.value(), y.value())));
    drag.connect_drag_update(move |_, dx, dy| {
        let (x, y) = origin.get();
        horizontal.set_value(x - dx);
        vertical.set_value(y - dy);
    });
    view.add_controller(drag);
    let wheel = gtk::EventControllerScroll::new(
        gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE,
    );
    wheel.set_propagation_phase(gtk::PropagationPhase::Capture);
    let scale = zoom.clone();
    wheel.connect_scroll(move |_, _, dy| {
        scale.set_value(scale.value() * 1.25_f64.powf(-dy));
        glib::Propagation::Stop
    });
    view.add_controller(wheel);
    let controls = gtk::Box::builder().halign(gtk::Align::Center).spacing(4).margin_top(6).margin_bottom(6).build();
    for (icon, label, factor) in [
        ("zoom-out-symbolic", "viewer.zoom_out", 0.8),
        ("zoom-in-symbolic", "viewer.zoom_in", 1.25),
        ("zoom-fit-best-symbolic", "viewer.fit", 0.),
    ] {
        let button = gtk::Button::builder().icon_name(icon).tooltip_text(t(label)).build();
        let scale = zoom.clone();
        button.connect_clicked(move |_| scale.set_value(if factor == 0. { 1. } else { scale.value() * factor }));
        controls.append(&button);
    }
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&view);
    content.append(&controls);
    content
}

/// The full-size picture of a viewer: a click beside the image closes it, a
/// right click offers to copy, save or open it elsewhere.
fn viewer_picture(
    dialog: &adw::Dialog,
    texture: &gdk::Texture,
    title: &str,
    frames: Option<media::Frames>,
) -> gtk::Picture {
    let picture = gtk::Picture::builder().paintable(texture).content_fit(gtk::ContentFit::Contain).build();
    if let Some(frames) = frames {
        media::play(&picture, frames);
    }
    let click = gtk::GestureClick::new();
    let (weak, (tw, th)) = (dialog.downgrade(), (texture.width() as f64, texture.height() as f64));
    click.connect_released(move |gesture, _, x, y| {
        let Some(picture) = gesture.widget() else { return };
        let (pw, ph) = (picture.width() as f64, picture.height() as f64);
        let scale = (pw / tw).min(ph / th);
        let (iw, ih) = (tw * scale, th * scale);
        let (left, top) = ((pw - iw) / 2.0, (ph - ih) / 2.0);
        let inside = x >= left && x <= left + iw && y >= top && y <= top + ih;
        if !inside && let Some(dialog) = weak.upgrade() {
            dialog.close();
        }
    });
    picture.add_controller(click);
    viewer_menu(&picture, texture, title);
    picture
}

fn closes_when_withdrawn(dialog: &adw::Dialog, picture: &gtk::Picture, provider: &media::Provider, path: &str) {
    let weak = dialog.downgrade();
    provider.watch(picture, path, move |widget| {
        if let Some(p) = widget.downcast_ref::<gtk::Picture>() {
            p.set_paintable(None::<&gdk::Texture>);
        }
        if let Some(dialog) = weak.upgrade() {
            dialog.close();
        }
    });
}

fn image_title(image: &ImageAttachment) -> String {
    image.alt.clone().or_else(|| image.title.clone()).unwrap_or_else(|| t("message.image").to_owned())
}

struct GalleryViewer {
    dialog: adw::Dialog,
    page: adw::ToolbarView,
    previous: gtk::Button,
    next: gtk::Button,
    provider: media::Provider,
    images: Vec<ImageAttachment>,
    at: std::cell::Cell<usize>,
}

impl GalleryViewer {
    fn show(self: &std::rc::Rc<Self>, at: usize) {
        let Some(image) = self.images.get(at) else { return };
        self.at.set(at);
        self.dialog.set_title(&format!("{} / {}", at + 1, self.images.len()));
        self.previous.set_sensitive(at > 0);
        self.next.set_sensitive(at + 1 < self.images.len());
        let (this, source, title) = (self.clone(), image.source.clone(), image_title(image));
        media::load_provider(self.provider.clone(), &image.source, move |texture| {
            if this.at.get() != at {
                return;
            }
            let frames = media::provider_frames(&this.provider, &source);
            let picture = viewer_picture(&this.dialog, texture, &title, frames);
            picture.set_tooltip_text(Some(&title));
            this.page.set_content(Some(&zoomable(&picture)));
            closes_when_withdrawn(&this.dialog, &picture, &this.provider, &source);
        });
    }

    fn step(self: &std::rc::Rc<Self>, forward: bool) {
        let at = self.at.get();
        match forward {
            true if at + 1 < self.images.len() => self.show(at + 1),
            false if at > 0 => self.show(at - 1),
            _ => {}
        }
    }
}

/// A message's images in one viewer, opened at `index`: the arrows and the
/// Left and Right keys go from one to the next.
pub(crate) fn open_gallery_viewer(
    parent: &gtk::Widget,
    provider: media::Provider,
    images: Vec<ImageAttachment>,
    index: usize,
) {
    let page = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let previous = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text(t("viewer.previous")).build();
    let next = gtk::Button::builder().icon_name("go-next-symbolic").tooltip_text(t("viewer.next")).build();
    header.pack_start(&previous);
    header.pack_start(&next);
    page.add_top_bar(&header);
    page.set_content(Some(&gtk::Spinner::builder().spinning(true).halign(gtk::Align::Center).build()));
    let dialog = image_dialog(parent, &page);
    let viewer = std::rc::Rc::new(GalleryViewer {
        dialog: dialog.clone(),
        page,
        previous: previous.clone(),
        next: next.clone(),
        provider,
        images,
        at: std::cell::Cell::new(index),
    });
    let weak = std::rc::Rc::downgrade(&viewer);
    previous.connect_clicked(move |_| {
        if let Some(v) = weak.upgrade() {
            v.step(false);
        }
    });
    let weak = std::rc::Rc::downgrade(&viewer);
    next.connect_clicked(move |_| {
        if let Some(v) = weak.upgrade() {
            v.step(true);
        }
    });
    let keys = gtk::EventControllerKey::new();
    let weak = std::rc::Rc::downgrade(&viewer);
    keys.connect_key_pressed(move |_, key, _, _| {
        let forward = match key {
            gdk::Key::Left | gdk::Key::KP_Left => false,
            gdk::Key::Right | gdk::Key::KP_Right => true,
            _ => return glib::Propagation::Proceed,
        };
        if let Some(v) = weak.upgrade() {
            v.step(forward);
        }
        glib::Propagation::Stop
    });
    dialog.add_controller(keys);
    let held = std::cell::RefCell::new(Some(viewer.clone()));
    dialog.connect_closed(move |_| drop(held.take()));
    widgets::present(&dialog, Some(parent));
    viewer.show(index);
}

/// Right click on the picture: copy it, save it, open it elsewhere.
fn viewer_menu(picture: &gtk::Picture, texture: &gdk::Texture, title: &str) {
    let actions = gio::SimpleActionGroup::new();
    let copy = gio::SimpleAction::new("copy", None);
    let (tex, target) = (texture.clone(), picture.downgrade());
    copy.connect_activate(move |_, _| {
        if let Some(picture) = target.upgrade() {
            picture.clipboard().set_texture(&tex);
        }
    });
    actions.add_action(&copy);
    let name = format!("{}.png", title.trim().replace(['/', '\\'], "_"));
    let save = gio::SimpleAction::new("save", None);
    let (tex, target, file_name) = (texture.clone(), picture.downgrade(), name.clone());
    save.connect_activate(move |_, _| {
        let Some(picture) = target.upgrade() else { return };
        let window = picture.root().and_downcast::<gtk::Window>();
        let tex = tex.clone();
        gtk::FileDialog::builder().initial_name(&file_name).build().save(
            window.as_ref(),
            None::<&gio::Cancellable>,
            move |chosen| {
                if let Some(path) = chosen.ok().and_then(|f| f.path()) {
                    let _ = tex.save_to_png(path);
                }
            },
        );
    });
    actions.add_action(&save);
    let open = gio::SimpleAction::new("open", None);
    let (tex, target) = (texture.clone(), picture.downgrade());
    open.connect_activate(move |_, _| {
        let Some(picture) = target.upgrade() else { return };
        let dir = glib::user_cache_dir().join("rocket-vibe-rs").join("viewer");
        let path = dir.join(&name);
        if std::fs::create_dir_all(&dir).is_ok() && tex.save_to_png(&path).is_ok() {
            cards::open_file(&picture, &path, || {});
        }
    });
    actions.add_action(&open);
    picture.insert_action_group("viewer", Some(&actions));
    let menu = gio::Menu::new();
    menu.append(Some(t("viewer.copy")), Some("viewer.copy"));
    menu.append(Some(t("viewer.save")), Some("viewer.save"));
    menu.append(Some(t("viewer.open")), Some("viewer.open"));
    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.set_parent(picture);
    popover.set_has_arrow(false);
    popover.set_halign(gtk::Align::Start);
    let right = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
    right.connect_pressed(move |gesture, _, x, y| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        popover.popup();
    });
    picture.add_controller(right);
}

pub fn image_provider(session: media::Provider, image: &ImageAttachment) -> gtk::Widget {
    let (w, h) = display_size(image.width, image.height, 120, 360, 300);
    let frame = widgets::media_frame(w, h, &["image-attachment"]);
    frame.set_cursor(gdk::Cursor::from_name("pointer", None).as_ref());
    frame.set_margin_top(4);
    let weak = frame.downgrade();
    let (source, sized) = (image.source.clone(), image.width.is_some());
    let animation_provider = session.clone();
    media::load_provider(session.clone(), &image.source, move |texture| {
        let Some(frame) = weak.upgrade() else { return };
        if !sized && let Some(sizer) = frame.child().and_downcast::<crate::sizer::Sizer>() {
            let (w, h) = display_size(Some(texture.width().into()), Some(texture.height().into()), 120, 360, 300);
            sizer.set_size(w, h);
        }
        let picture =
            gtk::Picture::builder().paintable(texture).content_fit(gtk::ContentFit::Cover).can_shrink(true).build();
        frame.add_overlay(&picture);
        let weak = picture.downgrade();
        animation_provider.watch(&frame, &source, move |_| {
            if let Some(p) = weak.upgrade() {
                p.set_paintable(None::<&gdk::Texture>);
            }
        });
        if let Some(frames) = media::provider_frames(&animation_provider, &source) {
            media::play(&picture, frames);
        }
    });
    let click = gtk::GestureClick::new();
    let (session, source) = (session.clone(), image.source.clone());
    if let Some(alt) = &image.alt {
        frame.set_tooltip_text(Some(alt));
    }
    let title = image.alt.clone().or_else(|| image.title.clone()).unwrap_or_else(|| t("message.image").to_owned());
    click.connect_released(move |gesture, _, _, _| {
        let Some(widget) = gesture.widget() else { return };
        let title = title.clone();
        let frames = media::provider_frames(&session, &source);
        let authority = (session.clone(), source.clone());
        media::load_provider(session.clone(), &source, move |texture| {
            open_viewer_provider(&widget, texture, &title, frames, Some(authority))
        });
    });
    frame.add_controller(click);
    let Some(link) = &image.link else { return frame.upcast() };
    let shown = image.title.as_deref().unwrap_or(link);
    let title = gtk::Label::builder()
        .use_markup(true)
        .label(format!("<a href=\"{}\">{}</a>", glib::markup_escape_text(link), glib::markup_escape_text(shown)))
        .xalign(0.0)
        .ellipsize(pango::EllipsizeMode::End)
        .css_classes(["attachment-title"])
        .build();
    if link.starts_with("rv-file:") {
        title.connect_activate_link(|_, _| glib::Propagation::Stop);
    }
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_top(4).build();
    column.append(&title);
    column.append(&frame);
    column.upcast()
}

/// Width of a message's gallery, and the space between its pictures.
const GALLERY_WIDTH: i32 = 360;
const GALLERY_GAP: i32 = 4;

/// A message's images: two or more of its own pictures as one gallery, the
/// others one by one with their caption.
fn append_images(column: &gtk::Box, provider: &media::Provider, attachments: Option<&str>, captions: bool) {
    let (gallery, others) = rv_core::media::split_gallery(image_attachments(attachments));
    if !gallery.is_empty() {
        column.append(&gallery_widget(provider.clone(), gallery));
    }
    for image in others {
        column.append(&image_provider(provider.clone(), &image));
        if captions && let Some(caption) = &image.description {
            let caption = label(caption, &["message-body"]);
            caption.set_wrap(true);
            column.append(&caption);
        }
    }
}

/// Several pictures in a grid (`rv_core::media::gallery`), each opening the
/// viewer that goes through all of them.
pub fn gallery_widget(provider: media::Provider, images: Vec<ImageAttachment>) -> gtk::Widget {
    let Some((tiles, height)) = rv_core::media::gallery(images.len(), GALLERY_WIDTH, GALLERY_GAP) else {
        return gtk::Box::new(gtk::Orientation::Vertical, 0).upcast();
    };
    let grid = gtk::Fixed::builder().halign(gtk::Align::Start).margin_top(4).css_classes(["image-gallery"]).build();
    grid.set_size_request(GALLERY_WIDTH, height);
    for tile in tiles {
        let image = &images[tile.image];
        let frame = widgets::media_frame(tile.width, tile.height, &["image-attachment", "gallery-tile"]);
        frame.set_size_request(tile.width, tile.height);
        frame.set_cursor(gdk::Cursor::from_name("pointer", None).as_ref());
        if let Some(alt) = &image.alt {
            frame.set_tooltip_text(Some(alt));
        }
        let weak = frame.downgrade();
        let (watch, source, more) = (provider.clone(), image.source.clone(), tile.more);
        media::load_provider(provider.clone(), &image.source, move |texture| {
            let Some(frame) = weak.upgrade() else { return };
            let picture =
                gtk::Picture::builder().paintable(texture).content_fit(gtk::ContentFit::Cover).can_shrink(true).build();
            frame.add_overlay(&picture);
            if more > 0 {
                frame.add_overlay(
                    &gtk::Label::builder().label(format!("+{more}")).css_classes(["gallery-more"]).build(),
                );
            }
            if let Some(frames) = media::provider_frames(&watch, &source) {
                media::play(&picture, frames);
            }
            let weak = picture.downgrade();
            watch.watch(&frame, &source, move |_| {
                if let Some(p) = weak.upgrade() {
                    p.set_paintable(None::<&gdk::Texture>);
                }
            });
        });
        let click = gtk::GestureClick::new();
        let (provider, images, index) = (provider.clone(), images.clone(), tile.image);
        click.connect_released(move |gesture, _, _, _| {
            if let Some(widget) = gesture.widget() {
                open_gallery_viewer(&widget, provider.clone(), images.clone(), index);
            }
        });
        frame.add_controller(click);
        grid.put(&frame, tile.x as f64, tile.y as f64);
    }
    grid.upcast()
}

pub fn room_widget_with_presence(
    r: &RoomRow,
    session: Option<&Arc<Session>>,
    native_presence: Option<rv_core::live::Presence>,
) -> gtk::Widget {
    room_widget(r, session, native_presence, None, None)
}
pub fn native_room_widget(r: &RoomRow, session: &Arc<rv_core::native::NativeSession>) -> gtk::Widget {
    room_widget(r, None, session.room_presence(&r.rid), Some(session), None)
}
/// A WhatsApp conversation: its photo comes as a texture from the helper's bytes.
pub fn whatsapp_room_widget(r: &RoomRow, photo: Option<&gdk::Texture>) -> gtk::Widget {
    room_widget(r, None, None, None, photo)
}
fn room_widget(
    r: &RoomRow,
    session: Option<&Arc<Session>>,
    native_presence: Option<rv_core::live::Presence>,
    native: Option<&Arc<rv_core::native::NativeSession>>,
    photo: Option<&gdk::Texture>,
) -> gtk::Widget {
    let unread = r.unread > 0 || r.alert;
    let status = r.dm_other_uid.as_deref().and_then(|uid| session?.status_emoji(uid));
    let name = label(&status.map_or_else(|| r.name.clone(), |e| format!("{} {e}", r.name)), &["room-name"]);
    name.set_hexpand(true);
    name.set_ellipsize(pango::EllipsizeMode::End);
    let time = label(&short_time(r.last_ts), &["room-time"]);
    let system = r.last_type.as_deref().filter(|kind| *kind != "e2e");
    let clear = r.last_encrypted.as_deref().zip(session).and_then(|(raw, s)| s.decrypt(&r.rid, raw));
    let preview = match (&r.last_message, r.encrypted) {
        _ if let Some(text) = &clear => label(&rv_core::runs::preview(text), &["room-preview"]),
        // A Vibez call is a voice ring, not Rocket.Chat's video meeting.
        _ if native.is_some() && system == Some("videoconf") => label(t("voice_session.call"), &["room-preview"]),
        // Its outcome, standing alone: "📞 Missed call", "📞 Call · 12 min".
        _ if let Some(summary) =
            system.and_then(|kind| i18n::call_summary(kind, r.last_message.as_deref().unwrap_or_default())) =>
        {
            label(&summary, &["room-preview"])
        }
        _ if let Some(kind) = system => {
            let param = r.last_message.as_deref().unwrap_or_default();
            let author = r.last_author.as_deref().unwrap_or_default();
            label(format!("{author} {}", i18n::system_message(kind, param)).trim(), &["room-preview"])
        }
        // A quote previews by its own words; a forward (no words) says it is one.
        (Some(m), _) => match rv_core::actions::preview_words(m) {
            Some(words) => label(&rv_core::runs::preview(words), &["room-preview"]),
            None => label(t("rooms.quoted_message"), &["room-preview"]),
        },
        (None, true) => label(t("rooms.encrypted"), &["room-preview", "encrypted"]),
        (None, false) => label("", &["room-preview"]),
    };
    preview.set_hexpand(true);
    preview.set_ellipsize(pango::EllipsizeMode::End);
    preview.set_single_line_mode(true);
    if unread {
        for l in [&name, &time, &preview] {
            l.add_css_class("unread");
        }
    }

    let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    if r.voice {
        let icon = gtk::Image::builder()
            .icon_name("audio-volume-high-symbolic")
            .css_classes(["voice-channel-icon"])
            .tooltip_text(t("voice_session.channel"))
            .build();
        top.append(&icon);
    }
    top.append(&name);
    top.append(&time);
    let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    bottom.append(&preview);
    if r.unread > 0 {
        bottom.append(&widgets::unread_badge(r.unread, r.mentions));
    }

    let column = gtk::Box::new(gtk::Orientation::Vertical, 2);
    column.set_hexpand(true);
    column.set_valign(gtk::Align::Center);
    column.append(&top);
    column.append(&bottom);

    let row = gtk::Box::builder().spacing(12).margin_top(9).margin_bottom(9).margin_start(10).margin_end(10).build();
    let unlocked = session.is_some_and(|s| s.e2e_unlocked());
    let tile = room_tile(&r.name, &r.kind, r.encrypted && !unlocked, TileSize::Room);
    let tile = match (native, photo) {
        (Some(native), _) => with_native_photo(tile, native, r.avatar_etag.clone()),
        (None, Some(photo)) => {
            widgets::set_photo(&tile, photo);
            tile
        }
        (None, None) => with_photo(tile, session, rv_core::media::room_photo(r, unlocked)),
    };
    let presence =
        native_presence.or_else(|| r.dm_other_uid.as_deref().zip(session).and_then(|(uid, s)| s.presence(uid)));
    let tile = match presence {
        Some(p) => {
            let holder = gtk::Overlay::builder().child(&tile).build();
            holder.add_overlay(&presence_dot(p, &["presence-badge"]));
            holder.upcast()
        }
        None => tile,
    };
    tile.set_valign(gtk::Align::Center);
    row.append(&tile);
    row.append(&column);
    row.upcast()
}

fn editor(shared: &gtk::TextBuffer, on_event: OnRowEvent, post: bool) -> gtk::Widget {
    let subject = gtk::Entry::builder().placeholder_text(t("composer.subject")).build();
    let body = if post {
        let original = shared.text(&shared.start_iter(), &shared.end_iter(), true);
        let (title, content) = rv_core::teams::translate::post_parts(&original).unwrap_or(("", &original));
        subject.set_text(title);
        let body = gtk::TextBuffer::new(None);
        body.set_text(content);
        let sync = glib::clone!(
            #[weak]
            body,
            #[weak]
            subject,
            #[strong]
            shared,
            move || {
                let content = body.text(&body.start_iter(), &body.end_iter(), true);
                shared.set_text(&rv_core::teams::translate::post_draft(&subject.text(), &content));
            }
        );
        let update = sync.clone();
        body.connect_changed(move |_| update());
        subject.connect_changed(move |_| sync());
        body
    } else {
        shared.clone()
    };
    let buffer = &body;
    let text = gtk::TextView::builder()
        .buffer(buffer)
        .wrap_mode(gtk::WrapMode::WordChar)
        .accepts_tab(false)
        .hexpand(true)
        .build();
    let keys = gtk::EventControllerKey::new();
    let on_key = on_event.clone();
    keys.connect_key_pressed(move |_, key, _, state| match key {
        gdk::Key::Return | gdk::Key::KP_Enter if !state.contains(gdk::ModifierType::SHIFT_MASK) => {
            on_key(RowEvent::SaveEdit);
            glib::Propagation::Stop
        }
        gdk::Key::Escape => {
            on_key(RowEvent::CancelEdit);
            glib::Propagation::Stop
        }
        _ => glib::Propagation::Proceed,
    });
    text.add_controller(keys);
    let cancel = gtk::Button::builder().label(t("actions.cancel")).css_classes(["flat", "edit-button"]).build();
    crate::widgets::pointer(&cancel);
    let save = gtk::Button::builder().label(t("actions.save")).css_classes(["edit-button", "save"]).build();
    crate::widgets::pointer(&save);
    let on_cancel = on_event.clone();
    cancel.connect_clicked(move |_| on_cancel(RowEvent::CancelEdit));
    save.connect_clicked(move |_| on_event(RowEvent::SaveEdit));
    let hint = label(t("edit.hint"), &["message-note"]);
    hint.set_hexpand(true);
    let buttons = gtk::Box::builder().spacing(6).build();
    buttons.append(&hint);
    buttons.append(&cancel);
    buttons.append(&save);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&text)
        .css_classes(["edit-field"])
        .build();
    // List rows get their minimum height: the scroller's minimum follows the text, up to a cap.
    let fit = glib::clone!(
        #[weak]
        text,
        #[weak]
        scroll,
        move || {
            let width = scroll.width();
            if width > 0 {
                let (_, natural, _, _) = text.measure(gtk::Orientation::Vertical, width);
                scroll.set_min_content_height(natural.clamp(24, 200));
            }
        }
    );
    let on_edit = fit.clone();
    buffer.connect_changed(move |_| {
        glib::idle_add_local_once(on_edit.clone());
    });
    scroll.hadjustment().connect_changed(move |_| fit());
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(2).build();
    if post {
        column.append(&subject);
    }
    column.append(&scroll);
    column.append(&buttons);
    text.connect_map(|text| {
        let text = text.clone();
        glib::idle_add_local_once(move || {
            text.grab_focus();
            let buffer = text.buffer();
            buffer.place_cursor(&buffer.end_iter());
        });
    });
    column.upcast()
}

pub fn day_label(ts: i64) -> String {
    let day = local(ts).date_naive();
    let today = Local::now().date_naive();
    match (today - day).num_days() {
        0 => t("day.today").to_owned(),
        1 => t("day.yesterday").to_owned(),
        _ => local(ts).format_localized("%A %-d %B %Y", i18n::locale()).to_string(),
    }
}

pub fn message_widget(
    d: &Display,
    my_id: &str,
    session: Option<&Arc<Session>>,
    editing: Option<&gtk::TextBuffer>,
    on_event: OnRowEvent,
) -> gtk::Widget {
    message_from_provider(d, my_id, session, None, Sessionless::default(), editing, on_event)
}
/// What a provider with no session here (WhatsApp) brings to its rows: the
/// author's photo as a texture, and where attachments come from.
#[derive(Default)]
pub struct Sessionless<'a> {
    pub photo: Option<&'a gdk::Texture>,
    pub media: Option<media::Provider>,
}
pub fn provider_message_widget(
    d: &Display,
    my_id: &str,
    sessionless: Sessionless,
    editing: Option<&gtk::TextBuffer>,
    on_event: OnRowEvent,
) -> gtk::Widget {
    message_from_provider(d, my_id, None, None, sessionless, editing, on_event)
}
pub fn native_message_widget(
    d: &Display,
    my_id: &str,
    session: &Arc<rv_core::native::NativeSession>,
    editing: Option<&gtk::TextBuffer>,
    on_event: OnRowEvent,
) -> gtk::Widget {
    message_from_provider(d, my_id, None, Some(session), Sessionless::default(), editing, on_event)
}
fn message_from_provider(
    d: &Display,
    my_id: &str,
    session: Option<&Arc<Session>>,
    native: Option<&Arc<rv_core::native::NativeSession>>,
    sessionless: Sessionless,
    editing: Option<&gtk::TextBuffer>,
    on_event: OnRowEvent,
) -> gtk::Widget {
    let Sessionless { photo, media: media_provider } = sessionless;
    let row = &d.row;
    let outer = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .margin_start(16)
        .margin_end(16)
        .margin_top(if d.show_header { 12 } else { 0 })
        .build();

    if d.show_day {
        let day = gtk::Box::builder().spacing(10).margin_top(10).margin_bottom(6).build();
        for part in 0..3 {
            if part == 1 {
                day.append(&label(&day_label(row.ts), &["day-label"]));
            } else {
                let line =
                    gtk::Box::builder().css_classes(["day-line"]).hexpand(true).valign(gtk::Align::Center).build();
                day.append(&line);
            }
        }
        outer.append(&day);
    }

    let is_call = row
        .system_type
        .as_deref()
        .is_some_and(|kind| kind == "videoconf" || kind == "videoconf-ended" || kind.starts_with("rv-call"));
    if d.new_marker {
        let marker = gtk::Box::builder().spacing(6).margin_top(8).margin_bottom(4).build();
        marker.append(&widgets::sparkle());
        marker.append(&label(t("room.new_messages"), &["new-marker"]));
        marker.append(&gtk::Box::builder().css_classes(["new-line"]).hexpand(true).valign(gtk::Align::Center).build());
        outer.append(&marker);
    }

    // A discussion born here: its card, in place of the sentence (Rocket.Chat).
    if row.system_type.as_deref() == Some("discussion-created")
        && let Some(drid) = row.discussion_id.as_deref().filter(|_| session.is_some())
    {
        let card = cards::discussion(row, drid, on_event.clone());
        card.set_margin_start(44);
        card.set_margin_top(4);
        card.set_margin_bottom(4);
        outer.set_widget_name(&row.id);
        outer.append(&card);
        return outer.upcast();
    }
    if is_system(row) && !is_call {
        let system = label(&system_line(row), &["system-message"]);
        system.set_wrap(true);
        system.set_margin_start(44);
        system.set_margin_top(2);
        system.set_margin_bottom(2);
        outer.append(&system);
        return outer.upcast();
    }

    let author = row.author.clone().unwrap_or_default();
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let post = session.is_some_and(|s| s.info.teams.is_some())
        && rv_core::teams::translate::is_channel(&row.rid)
        && row.thread_id.is_none()
        && !is_call;
    let parts = row.text.as_deref().filter(|_| post).and_then(rv_core::teams::translate::post_parts);
    if post {
        line.add_css_class("teams-post");
    }
    let header = d.show_header || post;
    if header && let Some(alias) = &row.alias {
        let tile = widgets::tile(alias, &widgets::initial(alias), TileSize::Message, false);
        line.append(&with_photo(tile, session, row.alias_avatar.clone()));
    } else if header {
        let tile = widgets::tile(&author, &widgets::initial(&author), TileSize::Message, false);
        let tile = with_photo(
            tile,
            session,
            session
                .filter(|_| !author.is_empty())
                .map(|s| s.user_avatar(if s.info.teams.is_some() { &row.author_id } else { &author })),
        );
        let tile = if let Some(native) = native {
            let id = native.store.profile_identity(&row.author_id).ok().flatten().and_then(|p| p.avatar_file_id);
            with_native_photo(tile, native, id)
        } else {
            if let Some(photo) = photo {
                widgets::set_photo(&tile, photo);
            }
            tile
        };
        opens_profile(&tile, on_event.clone(), &author);
        line.append(&tile);
    } else {
        let gutter = gtk::Label::builder()
            .label(if d.gutter_time { local(row.ts).format("%H:%M").to_string() } else { String::new() })
            .css_classes(["gutter-time"])
            .width_request(34)
            .valign(gtk::Align::Start)
            .margin_top(4)
            .build();
        line.append(&gutter);
    }

    let column = gtk::Box::new(gtk::Orientation::Vertical, 2);
    column.set_hexpand(true);
    if header {
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        let shown = row
            .alias
            .clone()
            .or_else(|| session.and_then(|s| s.person_label(&row.author_id)))
            .unwrap_or_else(|| author.clone());
        let name = label(&shown, &["author"]);
        if row.author_id == my_id && row.alias.is_none() {
            name.add_css_class("mine");
        }
        if row.alias.is_none() {
            opens_profile(&name, on_event.clone(), &author);
        }
        header.append(&name);
        if row.author_bot {
            let bot = widgets::bot_badge();
            bot.set_valign(gtk::Align::Center);
            header.append(&bot);
        }
        let time = label(&local(row.ts).format("%H:%M").to_string(), &["message-time"]);
        name.set_valign(gtk::Align::BaselineCenter);
        time.set_valign(gtk::Align::BaselineCenter);
        header.append(&time);
        column.append(&header);
    }

    let pending = row.outbox_status.as_deref() == Some("pending");
    let failed = row.outbox_status.as_deref() == Some("failed");
    let me = session.map(|s| s.info.username.clone()).unwrap_or_default();
    let mention_name = |username: &str| session.and_then(|s| s.mention_name(username));
    let ctx = markdown::Context { me: &me, names: Some(&mention_name) };
    let press: cards::PressAction = {
        let (on_event, searching, post) = (on_event.clone(), on_event.clone(), row.id.clone());
        std::rc::Rc::new(cards::CardHandlers {
            press: Box::new(move |action, selected, anchor, done| {
                on_event(RowEvent::CardAction { post: post.clone(), action, selected, anchor, done })
            }),
            search: Box::new(move |source, term, reply| searching(RowEvent::CardMenuOptions { source, term, reply })),
        })
    };
    let encrypted = row.system_type.as_deref() == Some("e2e");
    let form = native.and_then(|_| rv_core::native::workflows::row_form(row));
    // A form step's text is its title, which the card shows already.
    let titled = form.as_ref().is_some_and(|f| rv_core::native::workflows::text_is_form_title(row.text.as_deref(), f));
    let blocks = if is_call
        || titled
        || native.is_some() && rv_core::native::social::parse_attachment(row.attachments.as_deref()).is_some()
    {
        Vec::new()
    } else if encrypted {
        // Opened by the list (`Session::open_row`): in clear when unlocked.
        match &row.text {
            Some(text) => markdown::render(None, Some(text), &ctx),
            None => {
                vec![markdown::Block::Paragraph(format!("<i>{}</i>", markdown::escape(t("message.encrypted_locked"))))]
            }
        }
    } else {
        if let Some((_, body)) = parts {
            markdown::render(None, Some(body), &ctx)
        } else {
            markdown::render(row.md.as_deref(), row.text.as_deref(), &ctx)
        }
    };
    let quote_provider = session
        .map(|s| media::Provider::RocketChat(s.clone()))
        .or_else(|| native.map(|s| media::Provider::Vibez(s.clone())))
        .or_else(|| media_provider.clone());
    let (below, above): (Vec<_>, Vec<_>) =
        content::quotes(row.attachments.as_deref()).into_iter().partition(|q| q.below);
    for mut q in above {
        if let Some(session) = session.filter(|s| s.info.teams.is_some())
            && let Some(id) = rv_core::teams::translate::quoted_message_id(&row.rid, &q.link)
        {
            if let Some(original) = session.store.messages_by_id(std::slice::from_ref(&id)).pop()
                && let Some(text) = original.text.filter(|t| !t.is_empty())
            {
                q.text = text;
            }
            let card = cards::quote(quote_provider.as_ref(), &q, &ctx);
            card.set_can_target(false);
            let jump = gtk::Button::builder().child(&card).css_classes(["flat"]).build();
            widgets::pointer(&jump);
            let open = on_event.clone();
            jump.connect_clicked(move |_| open(RowEvent::JumpTo(id.clone())));
            column.append(&jump);
        } else {
            column.append(&cards::quote(quote_provider.as_ref(), &q, &ctx));
        }
    }
    let state: &[&str] = match (pending, failed) {
        (true, _) => &["pending"],
        (_, true) => &["failed"],
        _ => &[],
    };
    if editing.is_none()
        && let Some((title, _)) = parts
        && !title.is_empty()
    {
        column.append(
            &gtk::Label::builder()
                .label(title)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .selectable(true)
                .xalign(0.0)
                .css_classes(["title-3"])
                .margin_top(6)
                .margin_bottom(6)
                .build(),
        );
    }
    match editing {
        Some(buffer) => column.append(&editor(buffer, on_event.clone(), post)),
        None if !blocks.is_empty() => column.append(&markdown_view::view(&blocks, state)),
        None => {}
    }
    if editing.is_none() {
        if let Some(s) = session
            && !s.store.room_encrypted(&row.rid)
        {
            crate::translation::attach(&column, &s.info, row);
        } else if let Some(s) = native
            && matches!(s.store.room_encrypted(&row.rid), Ok(false))
        {
            crate::translation::attach(&column, &s.info, row);
        } else if let Some(media::Provider::WhatsApp(s)) = &media_provider {
            crate::translation::attach(&column, &s.info, row);
        }
    }
    for q in below {
        column.append(&cards::quote(quote_provider.as_ref(), &q, &ctx));
    }
    if let Some(session) = session {
        append_images(&column, &media::Provider::RocketChat(session.clone()), row.attachments.as_deref(), true);
        for f in content::files(row.attachments.as_deref()) {
            column.append(&cards::file(session, &f));
        }
        let provider = media::Provider::RocketChat(session.clone());
        for card in content::cards(row.attachments.as_deref()) {
            column.append(&cards::attachment_card(&card, &ctx, Some(&press), Some(&provider)));
        }
        for video in content::video_links(row.text.as_deref().unwrap_or_default(), row.urls.as_deref(), 3) {
            column.append(&cards::video_link(session, &row.id, &video));
        }
        // Never about a link in an encrypted message: the server never saw it.
        let ask_x = rv_core::x_syndication::applies(&session.info) && !encrypted;
        for post in content::x_posts(row.text.as_deref().unwrap_or_default(), row.urls.as_deref(), 3) {
            column.append(&if ask_x {
                cards::x_post_asking_x(provider.clone(), post)
            } else {
                cards::x_post(provider.clone(), &post)
            });
        }
        for preview in content::link_previews(row.urls.as_deref(), 3) {
            column.append(&cards::link_preview(session, &preview));
        }
    }
    // A provider with no session (WhatsApp): its images and files, fetched on demand.
    if let Some(provider) = media_provider.filter(|_| session.is_none() && native.is_none()) {
        append_images(&column, &provider, row.attachments.as_deref(), false);
        for file in content::files(row.attachments.as_deref()) {
            column.append(&cards::file_provider(provider.clone(), &file));
        }
        for video in content::video_links(row.text.as_deref().unwrap_or_default(), row.urls.as_deref(), 3) {
            column.append(&cards::video_link_provider(provider.clone(), &row.id, &video));
        }
        for post in content::x_posts(row.text.as_deref().unwrap_or_default(), row.urls.as_deref(), 3) {
            column.append(&cards::x_post(provider.clone(), &post));
        }
        for preview in content::link_previews(row.urls.as_deref(), 3) {
            column.append(&cards::link_preview_provider(provider.clone(), &preview));
        }
    }
    if let Some(native) = native {
        let provider = media::Provider::Vibez(native.clone());
        if let Some(value) = rv_core::native::social::parse_attachment(row.attachments.as_deref()) {
            column.append(&crate::social::card(native, row, value, on_event.clone()));
        }
        append_images(&column, &provider, row.attachments.as_deref(), false);
        for file in content::files(row.attachments.as_deref()) {
            column.append(&cards::file_provider(provider.clone(), &file));
        }
        for card in content::cards(row.attachments.as_deref()) {
            column.append(&cards::attachment_card(&card, &ctx, Some(&press), Some(&provider)));
        }
        for video in content::video_links(row.text.as_deref().unwrap_or_default(), row.urls.as_deref(), 3) {
            column.append(&cards::video_link_provider(provider.clone(), &row.id, &video));
        }
        for post in content::x_posts(row.text.as_deref().unwrap_or_default(), row.urls.as_deref(), 3) {
            column.append(&cards::x_post(provider.clone(), &post));
        }
        for preview in content::link_previews(row.urls.as_deref(), 3) {
            column.append(&cards::link_preview_provider(provider.clone(), &preview));
        }
        if let Some(form) = form {
            column.append(&crate::workflow_forms::card(native, &row.rid, &row.id, form, my_id));
        }
    }
    if let Some(native) = native.filter(|_| is_call) {
        let kind = row.system_type.as_deref().unwrap_or_default();
        let param = row.text.as_deref().unwrap_or_default();
        column.append(&cards::voice_call(kind, param, native.voice_supported(), on_event.clone()));
    } else if row.system_type.as_deref() == Some("videoconf-ended") {
        let param = row.text.as_deref().unwrap_or_default();
        column.append(&cards::voice_call("videoconf-ended", param, false, on_event.clone()));
    } else if is_call {
        column.append(&cards::call(row.call_id.as_deref(), on_event.clone()));
    }

    // Without a session (a provider pilot) my reactions are listed under my id.
    let me = match (session, native) {
        (Some(s), _) => s.info.username.as_str(),
        (None, Some(n)) => n.info.username.as_str(),
        (None, None) => my_id,
    };
    let reactions = rv_core::actions::reactions(row.reactions.as_deref(), me);
    if !reactions.is_empty() {
        let chips = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .column_spacing(6)
            .row_spacing(6)
            .max_children_per_line(24)
            .halign(gtk::Align::Start)
            .margin_top(4)
            .build();
        for reaction in reactions {
            let chip = gtk::Button::builder()
                .css_classes(if reaction.mine { vec!["reaction", "mine"] } else { vec!["reaction"] })
                .build();
            let code = reaction.shortcode.trim_matches(':');
            // A glyph with no shortcode (WhatsApp sends any emoji) is keyed by itself.
            let glyph = rv_core::emoji::unicode(&reaction.shortcode)
                .map(str::to_owned)
                .or_else(|| (!code.is_empty() && !code.is_ascii()).then(|| code.to_owned()));
            match glyph {
                Some(glyph) => chip.set_label(&format!("{glyph} {}", reaction.count)),
                None => {
                    let content = gtk::Box::builder().spacing(4).build();
                    match markdown_view::custom_emoji(code) {
                        Some(image) => content.append(&image),
                        None => content.append(&gtk::Label::new(Some(&reaction.shortcode))),
                    }
                    content.append(&gtk::Label::new(Some(&reaction.count.to_string())));
                    chip.set_child(Some(&content));
                }
            }
            // Who reacted, named at the first hover (GTK asks again on every motion),
            // so a row drawn before its names were known still names them.
            chip.set_has_tooltip(true);
            let (session, me, shown) = (session.cloned(), me.to_owned(), reaction.clone());
            let text = std::cell::OnceCell::new();
            chip.connect_query_tooltip(move |_, _, _, _, tooltip| {
                tooltip.set_text(Some(text.get_or_init(|| match &session {
                    Some(session) => rv_core::actions::reactors_text(&shown, &me, session.reactor_names()),
                    None => rv_core::actions::reactors_text(&shown, &me, rv_core::actions::stored_reactor),
                })));
                true
            });
            let (on_event, id) = (on_event.clone(), row.id.clone());
            chip.connect_clicked(move |_| {
                on_event(RowEvent::React { id: id.clone(), shortcode: reaction.shortcode.clone(), add: !reaction.mine })
            });
            crate::widgets::pointer(&chip);
            if let Some(content) = chip.child() {
                content.set_can_target(false);
            }
            chips.insert(&chip, -1);
            if let Some(wrapper) = chip.parent() {
                crate::widgets::pointer(&wrapper);
            }
        }
        column.append(&chips);
    }

    if row.edited || pending || failed || row.thread_count > 0 || (post && !pending && !failed) {
        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        if row.thread_count > 0 || (post && !pending && !failed) {
            let n = row.thread_count;
            let chip = gtk::Button::builder()
                .child(&widgets::with_icon(
                    "chat-message-new-symbolic",
                    &gtk::Label::new(Some(&if n == 0 {
                        t("actions.reply_thread").to_owned()
                    } else if row.thread_unread > 0 {
                        format!("{} · {}", tn("message.replies", n), tn("message.replies_new", row.thread_unread))
                    } else {
                        tn("message.replies", n)
                    })),
                    &[],
                ))
                .css_classes(["thread-chip"])
                .margin_top(3)
                .build();
            crate::widgets::pointer(&chip);
            let (on_event, id) = (on_event.clone(), row.id.clone());
            chip.connect_clicked(move |_| on_event(RowEvent::OpenThread(id.clone())));
            footer.append(&chip);
        }
        if row.edited {
            footer.append(&label(t("message.edited"), &["message-note"]));
        }
        if pending {
            footer.append(&label(t("message.sending"), &["message-note"]));
        }
        if failed {
            let retry = gtk::Button::builder().label(t("message.failed")).css_classes(["flat", "retry"]).build();
            crate::widgets::pointer(&retry);
            let (on_event, id) = (on_event.clone(), row.id.clone());
            retry.connect_clicked(move |_| on_event(RowEvent::Retry(id.clone())));
            footer.append(&retry);
        }
        column.append(&footer);
    }
    // Read receipt: under my latest message of the room's timeline only.
    if let Some(seen) = &d.seen {
        column.append(&label(seen, &["message-note", "read-receipt"]));
    }

    // An icon, not "⋯": that glyph is missing from many systems' fonts (WSLg).
    let more = gtk::Button::builder()
        .icon_name("view-more-horizontal-symbolic")
        .css_classes(["flat", "row-more"])
        .valign(gtk::Align::Start)
        .tooltip_text(t("actions.more"))
        .build();
    crate::widgets::pointer(&more);
    if rv_core::actions::has_actions(row.system_type.as_deref(), row.text.as_deref()) {
        let (on_menu, menu_row) = (on_event.clone(), row.clone());
        more.connect_clicked(move |button| {
            let (w, h) = (button.width() as f64, button.height() as f64);
            let anchor = button.clone().upcast();
            on_menu(RowEvent::Menu { row: Box::new(menu_row.clone()), anchor, x: w / 2.0, y: h, link: None });
        });
        // On the text, taken before it: its own menu (cut, paste, delete) never shows.
        let on_text = gtk::GestureClick::builder()
            .button(gdk::BUTTON_SECONDARY)
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        let (on_menu, menu_row, target) = (on_event.clone(), row.clone(), outer.clone());
        on_text.connect_pressed(move |gesture, _, x, y| {
            let anchor: gtk::Widget = target.clone().upcast();
            if !markdown_view::is_text_at(&anchor, x, y) {
                return;
            }
            gesture.set_state(gtk::EventSequenceState::Claimed);
            let link = markdown_view::link_at_point(&anchor, x, y);
            on_menu(RowEvent::Menu { row: Box::new(menu_row.clone()), anchor, x, y, link });
        });
        outer.add_controller(on_text);
        let right_click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        let (on_menu, menu_row, target) = (on_event, row.clone(), outer.clone());
        right_click.connect_pressed(move |gesture, _, x, y| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            let anchor = target.clone().upcast();
            on_menu(RowEvent::Menu { row: Box::new(menu_row.clone()), anchor, x, y, link: None });
        });
        outer.add_controller(right_click);
    } else {
        // Keeps its room, so the column is as wide as its neighbours'.
        more.set_child_visible(false);
    }
    line.append(&column);
    line.append(&more);
    outer.set_widget_name(&row.id);
    outer.add_css_class("message");
    outer.append(&line);
    outer.upcast()
}
