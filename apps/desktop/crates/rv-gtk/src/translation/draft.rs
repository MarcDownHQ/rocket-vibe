use super::{STATE, Settings, account, available, feedback, line, load, on_tokio, provider_name, t};
use adw::prelude::*;
use gtk::glib;
use rv_core::{
    session::SessionInfo,
    translation::{Translation, language},
};
use std::{cell::RefCell, rc::Rc};

pub struct Target {
    owner: String,
    room: String,
    allowed: Box<dyn Fn() -> bool>,
}

impl Target {
    pub fn new(info: &SessionInfo, room: &str, allowed: impl Fn() -> bool + 'static) -> Self {
        Self { owner: account(info), room: room.to_owned(), allowed: Box::new(allowed) }
    }

    pub fn review(self: Rc<Self>, parent: &gtk::Box, original: String, edit: impl Fn(Option<&str>) -> bool + 'static) {
        self.review_with(parent, original, edit, async |settings, text| {
            let allow = crate::experimental_preview::enabled();
            on_tokio(async move { settings.translate(&text, allow).await }).await
        });
    }

    fn review_with(
        self: Rc<Self>,
        parent: &gtk::Box,
        original: String,
        edit: impl Fn(Option<&str>) -> bool + 'static,
        translate: impl AsyncFn(Settings, String) -> Option<Translation> + Clone + 'static,
    ) {
        let parent = parent.downgrade();
        glib::spawn_future_local(async move {
            let settings = load(&self.owner).await;
            let Some(parent) = parent.upgrade() else { return };
            if !(self.allowed)() || !edit(None) {
                return;
            }
            if settings.provider == "off" {
                let setup = adw::AlertDialog::builder().heading(t("tr.draft")).body(t("tr.setup")).build();
                setup.add_response("close", t("tr.cancel"));
                crate::widgets::present(&setup, Some(&parent));
                return;
            }
            let dialog = adw::AlertDialog::builder()
                .heading(t("tr.draft"))
                .body(format!("{} · {}", provider_name(&settings), t("tr.review")))
                .build();
            dialog.add_response("cancel", t("tr.cancel"));
            dialog.set_close_response("cancel");
            dialog.add_response("use", t("tr.use"));
            dialog.set_response_appearance("use", adw::ResponseAppearance::Suggested);
            dialog.set_response_enabled("use", false);

            let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
            let code = gtk::Entry::builder()
                .text(settings.draft_target(&self.room))
                .max_length(12)
                .width_chars(6)
                .max_width_chars(10)
                .tooltip_text(t("tr.target"))
                .build();
            let controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let title = gtk::Label::builder().label(t("tr.target")).xalign(0.).wrap(true).hexpand(true).build();
            title.set_mnemonic_widget(Some(&code));
            controls.append(&title);
            controls.append(&code);
            let preview = gtk::Button::with_label(t("tr.translate"));
            controls.append(&preview);
            column.append(&controls);
            let output = gtk::Box::new(gtk::Orientation::Vertical, 8);
            section(&output, t("tr.original"), &original);
            let results = gtk::Box::new(gtk::Orientation::Vertical, 8);
            output.append(&results);
            column.append(
                &gtk::ScrolledWindow::builder()
                    .hscrollbar_policy(gtk::PolicyType::Never)
                    .max_content_height(300)
                    .propagate_natural_height(true)
                    .child(&output)
                    .build(),
            );
            let status = feedback();
            column.append(&status);
            dialog.set_extra_child(Some(&column));

            let review = Rc::new(Review {
                dialog: dialog.downgrade(),
                target: self,
                settings,
                original,
                edit,
                results,
                status,
                translated: RefCell::default(),
            });
            let pending = review.clone();
            code.connect_changed(move |_| pending.clear());
            let pending = review.clone();
            preview.connect_clicked(move |button| {
                let translate = translate.clone();
                let (button, code, pending) = (button.clone(), code.clone(), pending.clone());
                button.set_sensitive(false);
                code.set_sensitive(false);
                glib::spawn_future_local(async move {
                    pending.preview(code.text().trim().to_lowercase(), translate).await;
                    code.set_sensitive(true);
                    button.set_sensitive(true);
                });
            });
            dialog.connect_response(Some("use"), move |_, _| {
                if review.valid()
                    && let Some(text) = review.translated.take()
                {
                    (review.edit)(Some(&text));
                }
            });
            crate::widgets::present(&dialog, Some(&parent));
        });
    }
}

fn section(column: &gtk::Box, heading: &str, text: &str) {
    let title = gtk::Label::builder().label(heading).xalign(0.).css_classes(["heading"]).build();
    column.append(&title);
    column.append(&line(text));
}

struct Review<F> {
    dialog: glib::WeakRef<adw::AlertDialog>,
    target: Rc<Target>,
    settings: Settings,
    original: String,
    edit: F,
    results: gtk::Box,
    status: gtk::Label,
    translated: RefCell<Option<String>>,
}

impl<F: Fn(Option<&str>) -> bool> Review<F> {
    fn valid(&self) -> bool {
        (self.target.allowed)()
            && (self.edit)(None)
            && STATE.with_borrow(|state| {
                state.configs.get(&self.target.owner).is_some_and(|p| available(p.clone()) == self.settings)
            })
    }

    fn clear(&self) {
        self.translated.take();
        if let Some(dialog) = self.dialog.upgrade() {
            dialog.set_response_enabled("use", false);
        }
        while let Some(child) = self.results.first_child() {
            self.results.remove(&child);
        }
        self.status.set_text("");
    }

    async fn preview(&self, target: String, translate: impl AsyncFn(Settings, String) -> Option<Translation>) {
        self.clear();
        if !language(&target) || !self.valid() {
            self.status.set_text(t("tr.unverified"));
            return;
        }
        self.status.set_text(t("tr.loading"));
        let request = Settings { target, ..self.settings.clone() };
        let result = request
            .round_trip(&self.original, async |settings, text| {
                if !self.dialog.upgrade().is_some_and(|d| d.is_mapped()) || !self.valid() {
                    return None;
                }
                translate(settings, text).await
            })
            .await;
        let Some((forward, back)) = result.filter(|_| self.valid()) else {
            self.status.set_text(t("tr.unverified"));
            return;
        };
        let Some(dialog) = self.dialog.upgrade().filter(|d| d.is_mapped()) else { return };
        self.status.set_text("");
        section(&self.results, &format!("{} → {}", forward.source, forward.target), &forward.text);
        section(&self.results, &format!("{} · {} → {}", t("tr.back"), forward.target, forward.source), &back.text);
        self.translated.replace(Some(forward.text));
        dialog.set_response_enabled("use", true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle() {
        let context = glib::MainContext::default();
        context.block_on(glib::timeout_future(std::time::Duration::from_millis(300)));
    }

    fn find<W: IsA<gtk::Widget>>(root: &gtk::Widget, matches: &impl Fn(&W) -> bool) -> Option<W> {
        if let Some(item) = root.downcast_ref::<W>().filter(|item| matches(item)) {
            return Some(item.clone());
        }
        std::iter::successors(root.first_child(), |w| w.next_sibling()).find_map(|child| find(&child, matches))
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn preview_does_not_replace_the_draft_until_confirmed() {
        adw::init().unwrap();
        let parent = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let window = adw::Window::builder().content(&parent).default_width(680).default_height(680).build();
        window.present();
        let info = rv_core::whatsapp::account_info("test", "1@s.whatsapp.net", "Me");
        let target = Rc::new(Target::new(&info, "room", || true));
        let mut settings =
            Settings { provider: "libre".into(), endpoint: "https://example.test".into(), ..Settings::default() };
        settings.rules.insert("room".into(), "fr".into());
        STATE.with_borrow_mut(|s| s.configs.insert(target.owner.clone(), settings));
        let draft = Rc::new(RefCell::new("Hello".to_owned()));
        for confirm in [false, true] {
            let editor = draft.clone();
            target.clone().review_with(
                &parent,
                "Hello".into(),
                move |value| {
                    if let Some(text) = value {
                        editor.replace(text.to_owned());
                    }
                    true
                },
                async |settings, text| {
                    let (source, result) = match (settings.target.as_str(), text.as_str()) {
                        ("fr", "Hello") => ("en", "Bonjour"),
                        ("en", "Bonjour") => ("fr", "Good morning"),
                        _ => return None,
                    };
                    Some(Translation { source: source.into(), target: settings.target, text: result.into() })
                },
            );
            settle();
            let dialog = window.visible_dialog().and_downcast::<adw::AlertDialog>().unwrap();
            let button = |label: &str| {
                find(dialog.upcast_ref(), &|b: &gtk::Button| b.label().as_deref() == Some(label)).unwrap()
            };
            assert!(!dialog.is_response_enabled("use"));
            button(t("tr.translate")).emit_clicked();
            settle();
            for text in ["Hello", "Bonjour", "Good morning"] {
                assert!(find(dialog.upcast_ref(), &|l: &gtk::Label| l.text() == text && l.is_mapped()).is_some());
            }
            assert!(dialog.is_response_enabled("use"));
            assert_eq!(draft.borrow().as_str(), "Hello");
            if confirm {
                button(t("tr.use")).emit_clicked();
            } else {
                let code = find(dialog.upcast_ref(), &|_: &gtk::Entry| true).unwrap();
                code.set_text("de");
                assert!(!dialog.is_response_enabled("use"));
                dialog.close();
            }
            settle();
            assert_eq!(draft.borrow().as_str(), if confirm { "Bonjour" } else { "Hello" });
        }
        window.close();
    }
}
