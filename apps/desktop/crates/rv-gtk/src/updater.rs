//! A newer release of the app, offered in a card. Finding and installing it
//! is `rv_desktop::updater`.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;
use rv_core::update::{Platform, Release};
use rv_desktop::updater::{Installed, dismiss, install, offered, relaunch, running_file};
pub use rv_desktop::updater::{automatic, can_relaunch, check, exec_if_relaunching, set_automatic};

use crate::i18n::{t, tf};

type Presenter = Rc<dyn Fn(Release)>;

thread_local! {
    static PRESENTER: RefCell<Option<Presenter>> = RefCell::default();
}

/// Where an offered release is shown; set once by the window.
pub fn set_presenter(present: impl Fn(Release) + 'static) {
    PRESENTER.with_borrow_mut(|p| *p = Some(Rc::new(present)));
}

pub fn present(release: Release) {
    if let Some(present) = PRESENTER.with_borrow(Clone::clone) {
        present(release);
    }
}

/// At startup: the cached offer at once, a fresh check when one is due.
pub fn startup() {
    let _ = running_file();
    if !automatic() {
        return;
    }
    let (shown, due) = offered();
    if let Some(release) = shown.clone() {
        present(release);
    }
    if !due {
        return;
    }
    glib::spawn_future_local(async move {
        if let Err(e) = check().await {
            eprintln!("Update check failed: {e}");
            return;
        }
        if let Some(release) = offered().0.filter(|r| shown.as_ref() != Some(r)) {
            present(release);
        }
    });
}

/// Installs `release` and opens what is left to the user; `progress` runs here.
async fn install_here(
    widget: &gtk::Widget,
    release: &Release,
    progress: impl Fn(f64) + 'static,
) -> Result<Installed, String> {
    let (sender, receiver) = async_channel::unbounded::<f64>();
    let shown = glib::spawn_future_local(async move {
        while let Ok(fraction) = receiver.recv().await {
            progress(fraction);
        }
    });
    let installed = install(release, move |fraction| {
        let _ = sender.try_send(fraction);
    })
    .await;
    let _ = shown.await;
    match &installed {
        Ok(Installed::Page) => crate::cards::open_uri(widget, &release.page),
        Ok(Installed::Package(package)) => {
            let (shown, page) = (widget.clone(), release.page.clone());
            crate::cards::open_file(widget, package, move || crate::cards::open_uri(&shown, &page));
        }
        Ok(Installed::Image(image)) => crate::cards::open_file(widget, image, || {}),
        _ => {}
    }
    installed
}

/// The card offering `release`. `quit` closes the app for a restart or the installer.
pub fn card(release: Release, quit: Rc<dyn Fn()>, close: Rc<dyn Fn()>) -> gtk::Widget {
    let title = gtk::Label::builder()
        .label(tf("update.available", &[("version", &release.version)]))
        .xalign(0.0)
        .wrap(true)
        .hexpand(true)
        .css_classes(["update-title"])
        .build();
    let dismiss_button = gtk::Button::builder()
        .icon_name("window-close-symbolic")
        .tooltip_text(t("update.later"))
        .valign(gtk::Align::Start)
        .css_classes(["flat", "circular", "update-close"])
        .build();
    let top = gtk::Box::builder().spacing(6).build();
    top.append(&title);
    top.append(&dismiss_button);
    let bar = gtk::ProgressBar::builder().visible(false).build();
    let install_label =
        if Platform::current() == Some(Platform::MacosArm64) { t("update.download") } else { t("update.install") };
    let install_button = gtk::Button::builder().label(install_label).css_classes(["update-install"]).build();
    let notes = gtk::Button::builder().label(t("update.notes")).css_classes(["flat", "update-notes"]).build();
    let buttons = gtk::Box::builder().spacing(6).build();
    buttons.append(&install_button);
    buttons.append(&notes);
    let card =
        gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).css_classes(["update-card"]).build();
    card.append(&top);
    card.append(&bar);
    card.append(&buttons);

    let page = release.page.clone();
    notes.connect_clicked(move |button| crate::cards::open_uri(button, &page));
    let version = release.version.clone();
    dismiss_button.connect_clicked(move |_| {
        dismiss(&version);
        close();
    });
    let replaced = Rc::new(std::cell::Cell::new(false));
    install_button.connect_clicked(glib::clone!(
        #[weak]
        card,
        #[weak]
        title,
        #[weak]
        bar,
        move |button| {
            if replaced.get() {
                if relaunch() {
                    quit();
                }
                return;
            }
            button.set_sensitive(false);
            bar.set_visible(true);
            bar.set_fraction(0.0);
            title.set_label(&tf("update.downloading", &[("percent", "0")]));
            let (release, quit, replaced, button) = (release.clone(), quit.clone(), replaced.clone(), button.clone());
            glib::spawn_future_local(async move {
                let progress = glib::clone!(
                    #[weak]
                    bar,
                    #[weak]
                    title,
                    move |fraction: f64| {
                        bar.set_fraction(fraction);
                        let percent = format!("{}", (fraction * 100.0).round() as u32);
                        title.set_label(&tf("update.downloading", &[("percent", &percent)]));
                    }
                );
                let outcome = install_here(card.upcast_ref(), &release, progress).await;
                bar.set_visible(false);
                button.set_sensitive(true);
                match outcome {
                    Ok(Installed::Replaced) => {
                        replaced.set(true);
                        title.set_label(t("update.installed"));
                        button.set_label(t("update.restart"));
                    }
                    Ok(Installed::InstallerStarted) => quit(),
                    Ok(Installed::Image(_)) => title.set_label(t("update.dmg")),
                    Ok(Installed::Package(_)) => title.set_label(t("update.package")),
                    Ok(Installed::Page) => title.set_label(&tf("update.available", &[("version", &release.version)])),
                    Err(e) => {
                        eprintln!("Update failed: {e}");
                        title.set_label(t("update.failed"));
                    }
                }
            });
        }
    ));
    card.upcast()
}
