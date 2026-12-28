//! The emoji picker: search, categories, a grid. In the composer, picking
//! inserts at the cursor and leaves the picker open for the next one; for a
//! reaction, one pick closes it. The server's own emoji have a tab of their
//! own and come first in a search.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gtk::prelude::*;
pub use rv_core::emoji_picker::Pick;
use rv_core::emoji_picker::{HANDS, Preferences, TABS};
use rv_desktop::secrets;

use crate::i18n::t;

thread_local! {
    static DRAWABLE: RefCell<HashMap<&'static str, bool>> = RefCell::default();
}

/// Whether this machine's fonts draw the glyph as one emoji: not as a box,
/// nor as the pieces of a sequence they do not know.
fn drawable(widget: &impl IsA<gtk::Widget>, glyph: &'static str) -> bool {
    if let Some(known) = DRAWABLE.with_borrow(|d| d.get(glyph).copied()) {
        return known;
    }
    let measure = |text: &str| {
        let layout = widget.create_pango_layout(Some(text));
        (layout.unknown_glyphs_count(), layout.pixel_size().0)
    };
    let (_, reference) = measure("😀");
    let (unknown, width) = measure(glyph);
    let ok = unknown == 0 && width * 2 <= reference * 3;
    DRAWABLE.with_borrow_mut(|d| d.insert(glyph, ok));
    ok
}

/// The server's emoji, by name.
pub type CustomSource = Rc<dyn Fn() -> Vec<String>>;

fn custom_image(code: &str) -> Option<gtk::Widget> {
    let image = crate::markdown_view::custom_emoji(code)?;
    image.set_size_request(28, 28);
    image.set_tooltip_text(None);
    Some(image)
}

/// Which standard emoji a picker offers (a reaction picker on Rocket.Chat:
/// only those it has a name for); every one when absent.
pub type Allowed = Option<Rc<dyn Fn(&str) -> bool>>;

struct Browser {
    prefs: RefCell<Preferences>,
    custom: RefCell<Vec<String>>,
    allowed: Allowed,
    pick: Rc<dyn Fn(Pick)>,
    tab: std::cell::Cell<&'static str>,
    search: gtk::SearchEntry,
    tabs: Vec<(&'static str, gtk::ToggleButton)>,
    scroll: gtk::ScrolledWindow,
    content: gtk::Box,
    preview: gtk::Box,
    first: RefCell<Option<gtk::Button>>,
}

impl Browser {
    fn preview(&self, item: &Pick) {
        while let Some(child) = self.preview.first_child() {
            self.preview.remove(&child);
        }
        match item {
            Pick::Standard(_, glyph) => {
                self.preview.append(&gtk::Label::builder().label(*glyph).css_classes(["title-2"]).build())
            }
            Pick::Custom(code) => {
                if let Some(image) = custom_image(code) {
                    self.preview.append(&image);
                }
            }
        }
        self.preview.append(
            &gtk::Label::builder()
                .label(format!(":{}:", item.code()))
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build(),
        );
    }

    fn cell(self: &Rc<Self>, item: Pick) -> Option<gtk::Button> {
        let button =
            gtk::Button::builder().tooltip_text(format!(":{}:", item.code())).css_classes(["picker-emoji"]).build();
        match &item {
            Pick::Standard(_, glyph) => {
                if !drawable(&self.content, glyph) {
                    return None;
                }
                button.set_label(glyph);
            }
            Pick::Custom(code) => button.set_child(Some(&custom_image(code)?)),
        }
        crate::widgets::pointer(&button);
        let motion = gtk::EventControllerMotion::new();
        let (browser, hovered) = (Rc::downgrade(self), item.clone());
        motion.connect_enter(move |_, _, _| {
            if let Some(browser) = browser.upgrade() {
                browser.preview(&hovered);
            }
        });
        button.add_controller(motion);
        let (browser, focused) = (Rc::downgrade(self), item.clone());
        button.connect_has_focus_notify(move |b| {
            if b.has_focus()
                && let Some(browser) = browser.upgrade()
            {
                browser.preview(&focused);
            }
        });
        let browser = Rc::downgrade(self);
        button.connect_clicked(move |_| {
            if let Some(browser) = browser.upgrade() {
                browser.prefs.borrow_mut().record(matches!(item, Pick::Custom(_)), item.code());
                (browser.pick)(item.clone());
            }
        });
        Some(button)
    }

    fn fill(self: &Rc<Self>) {
        self.first.borrow_mut().take();
        while let Some(child) = self.preview.first_child() {
            self.preview.remove(&child);
        }
        while let Some(child) = self.content.first_child() {
            self.content.remove(&child);
        }
        let query = self.search.text();
        let tab = self.tab.get();
        let custom = self.custom.borrow();
        for (name, button) in &self.tabs {
            button.set_visible(*name != "server" || !custom.is_empty());
            button.set_active(*name == tab && query.is_empty());
        }
        let sections = self
            .prefs
            .borrow()
            .sections(tab, &query, &custom, |code| self.allowed.as_ref().is_none_or(|check| check(code)));
        for section in sections {
            let grid = gtk::FlowBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .max_children_per_line(8)
                .min_children_per_line(8)
                .homogeneous(true)
                .valign(gtk::Align::Start)
                .build();
            for item in section.cells {
                let Some(button) = self.cell(item.clone()) else { continue };
                grid.insert(&button, -1);
                if self.first.borrow().is_none() {
                    self.preview(&item);
                    self.first.replace(Some(button));
                }
            }
            if grid.first_child().is_some() {
                self.content.append(
                    &gtk::Label::builder()
                        .label(t(&format!("emoji.{}", section.name)))
                        .xalign(0.)
                        .css_classes(["caption-heading"])
                        .build(),
                );
                self.content.append(&grid);
            }
        }
        if self.first.borrow().is_none() {
            self.content.append(&gtk::Label::new(Some(t("emoji.none"))));
        }
        self.scroll.vadjustment().set_value(0.);
    }

    fn tones(self: &Rc<Self>) -> gtk::MenuButton {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let popover = gtk::Popover::builder().child(&row).build();
        let tone = gtk::MenuButton::builder()
            .label(HANDS[0])
            .tooltip_text(t("emoji.tone"))
            .popover(&popover)
            .css_classes(["flat"])
            .build();
        for (index, hand) in HANDS.iter().enumerate() {
            let button = gtk::Button::builder().label(*hand).css_classes(["picker-emoji"]).build();
            let (browser, menu) = (Rc::downgrade(self), tone.downgrade());
            button.connect_clicked(move |_| {
                if let (Some(browser), Some(menu)) = (browser.upgrade(), menu.upgrade()) {
                    browser.prefs.borrow_mut().set_tone(index);
                    menu.set_label(HANDS[index]);
                    menu.popdown();
                    browser.fill();
                }
            });
            row.append(&button);
        }
        tone
    }
}

pub fn button(pick: impl Fn(&str) + 'static, custom: CustomSource, account: Rc<RefCell<String>>) -> gtk::MenuButton {
    let popover = picker(move |chosen| pick(&chosen.text()), Some(custom), false, None, Some(account));
    gtk::MenuButton::builder()
        .icon_name("face-smile-symbolic")
        .popover(&popover)
        .css_classes(["flat", "emoji-button"])
        .valign(gtk::Align::End)
        .build()
}

pub fn popover(
    pick: impl Fn(Pick) + 'static,
    custom: Option<CustomSource>,
    once: bool,
    allowed: Allowed,
) -> gtk::Popover {
    picker(pick, custom, once, allowed, None)
}

fn picker(
    pick: impl Fn(Pick) + 'static,
    custom: Option<CustomSource>,
    once: bool,
    allowed: Allowed,
    account: Option<Rc<RefCell<String>>>,
) -> gtk::Popover {
    let popover = gtk::Popover::builder().css_classes(["emoji-picker"]).build();
    let closing = popover.downgrade();
    let pick: Rc<dyn Fn(Pick)> = Rc::new(move |chosen| {
        if once && let Some(popover) = closing.upgrade() {
            popover.popdown();
        }
        pick(chosen);
    });
    let content = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_height(270)
        .min_content_width(344)
        .child(&content)
        .build();
    let tabs = gtk::Box::builder().homogeneous(true).build();
    let browser = Rc::new(Browser {
        prefs: RefCell::default(),
        custom: RefCell::default(),
        allowed,
        pick,
        tab: std::cell::Cell::new("recent"),
        search: gtk::SearchEntry::builder().placeholder_text(t("emoji.search")).build(),
        tabs: TABS
            .into_iter()
            .map(|name| {
                let icon = match name {
                    "server" => "network-server-symbolic".into(),
                    "activity" => "emoji-activities-symbolic".into(),
                    _ => format!("emoji-{name}-symbolic"),
                };
                let button = gtk::ToggleButton::builder()
                    .icon_name(icon)
                    .tooltip_text(t(&format!("emoji.{name}")))
                    .css_classes(["flat", "picker-tab"])
                    .build();
                tabs.append(&button);
                (name, button)
            })
            .collect(),
        scroll,
        content,
        preview: gtk::Box::builder().spacing(8).hexpand(true).build(),
        first: RefCell::default(),
    });
    for &(name, ref button) in &browser.tabs {
        let weak = Rc::downgrade(&browser);
        button.connect_clicked(move |_| {
            if let Some(browser) = weak.upgrade() {
                browser.tab.set(name);
                if browser.search.text().is_empty() {
                    browser.fill();
                } else {
                    browser.search.set_text("");
                }
            }
        });
    }
    let weak = Rc::downgrade(&browser);
    browser.search.connect_changed(move |_| {
        if let Some(browser) = weak.upgrade() {
            browser.fill();
        }
    });
    let weak = Rc::downgrade(&browser);
    browser.search.connect_activate(move |_| {
        if let Some(browser) = weak.upgrade()
            && let Some(button) = browser.first.borrow().clone()
        {
            button.emit_clicked();
        }
    });
    let weak = popover.downgrade();
    browser.search.connect_stop_search(move |_| {
        if let Some(popup) = weak.upgrade() {
            popup.popdown();
        }
    });
    let keys = gtk::EventControllerKey::new();
    let weak = Rc::downgrade(&browser);
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Down
            && let Some(browser) = weak.upgrade()
            && let Some(first) = browser.first.borrow().as_ref()
        {
            first.grab_focus();
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
    browser.search.add_controller(keys);
    let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
    column.append(&browser.search);
    column.append(&tabs);
    column.append(&browser.scroll);
    column.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let tone = browser.tones();
    footer.append(&browser.preview);
    footer.append(&tone);
    column.append(&footer);
    popover.set_child(Some(&column));
    popover.connect_show(move |_| {
        let active = account.as_ref().map(|a| a.borrow().clone()).or_else(secrets::active).unwrap_or_default();
        browser.prefs.replace(Preferences::open(&rv_desktop::config_dir(), &active));
        tone.set_label(HANDS[browser.prefs.borrow().tone()]);
        browser.custom.replace(custom.as_ref().map(|f| f()).unwrap_or_default());
        browser.tab.set("recent");
        if browser.search.text().is_empty() {
            browser.fill();
        } else {
            browser.search.set_text("");
        }
        browser.search.grab_focus();
    });
    popover
}
