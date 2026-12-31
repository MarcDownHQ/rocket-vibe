//! The "Voice" group: which microphone and speakers the `rv-voice` sidecar
//! opens, the noise remover, and (Windows and Linux, whose sidecar captures a
//! screen's sound) whether that sound carries the call's voices; and the
//! "Calls" group, every account's: the hold music while alone. The choices
//! are this machine's, kept in the config dir like the language
//! (`rv_core::voice_prefs`, which the SwiftUI app reads too), and handed to
//! each native session's voice controller; so are the listening choices made
//! in a call (volumes, people muted here) and a share's last quality.

use std::sync::Arc;

use adw::prelude::*;
use gtk::glib;
use rv_core::native::NativeSession;
use rv_core::voice::Device;
use rv_desktop::voice::{choose_device, chosen_device, device_labels, hold_music, prefs, save_listening};

use crate::i18n::t;
use crate::{on_tokio, runtime};

/// The hold music switch, for every account whose calls the sidecar carries, and
/// the last calls' record to copy.
pub fn calls_group() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(t("call_settings.title")).build();
    let hold = adw::SwitchRow::builder()
        .title(t("call_settings.hold_music"))
        .subtitle(t("call_settings.hold_music_hint"))
        .active(hold_music())
        .build();
    hold.add_css_class("hold-music");
    hold.connect_active_notify(|row| prefs().set_hold_music(row.is_active()));
    group.add(&hold);
    let report = adw::ActionRow::builder()
        .title(t("call_settings.report"))
        .subtitle(t("call_settings.report_hint"))
        .activatable(true)
        .build();
    report.add_css_class("call-report");
    report.add_suffix(&gtk::Image::from_icon_name("edit-copy-symbolic"));
    report.connect_activated(|row| {
        let copied = rv_core::call_record::report().inspect(|report| row.clipboard().set_text(report));
        row.set_subtitle(t(if copied.is_some() { "actions.copied" } else { "call_settings.report_none" }));
    });
    group.add(&report);
    group
}

/// The microphones or the speakers once the sidecar listed them; `fill` gets
/// the labels and the current choice.
fn listed(session: &Arc<NativeSession>, fill: impl FnOnce(Option<(Vec<Device>, Vec<Device>)>) + 'static) {
    let lister = session.clone();
    glib::spawn_future_local(async move {
        match on_tokio(async move { lister.voice().devices().await }).await {
            Ok(devices) => fill(Some(devices)),
            Err(error) => {
                eprintln!("voice: devices not listed: {}", error.code());
                fill(None);
            }
        }
    });
}

/// A dropdown of the microphones (`input`) or the speakers, for the call's menu.
pub fn device_dropdown(session: &Arc<NativeSession>, input: bool) -> gtk::DropDown {
    let dropdown = gtk::DropDown::from_strings(&[t("voice_settings.loading")]);
    dropdown.set_sensitive(false);
    let (weak, session) = (dropdown.downgrade(), session.clone());
    listed(&session.clone(), move |devices| {
        let Some(dropdown) = weak.upgrade() else { return };
        let Some((inputs, outputs)) = devices else {
            dropdown.set_model(Some(&gtk::StringList::new(&[t("voice_settings.failed")])));
            return;
        };
        let devices = if input { inputs } else { outputs };
        let labels = device_labels(&devices);
        dropdown.set_model(Some(&gtk::StringList::new(&labels.iter().map(String::as_str).collect::<Vec<_>>())));
        dropdown.set_selected(chosen_device(&session, &devices, input) as u32);
        dropdown.set_sensitive(true);
        dropdown.connect_selected_notify(move |d| choose_device(&session, &devices, input, d.selected() as usize));
    });
    dropdown
}

/// Input and output dropdowns, filled once the sidecar listed the devices.
pub fn group(session: Arc<NativeSession>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(t("voice_settings.title")).build();
    let row = |key: &str| {
        adw::ComboRow::builder().title(t(key)).subtitle(t("voice_settings.loading")).sensitive(false).build()
    };
    let (input, output) = (row("voice_settings.input"), row("voice_settings.output"));
    input.add_css_class("voice-input-device");
    output.add_css_class("voice-output-device");
    group.add(&input);
    group.add(&output);
    let noise = adw::SwitchRow::builder()
        .title(t("voice_settings.noise"))
        .subtitle(t("voice_settings.noise_hint"))
        .active(session.voice().listening().noise_suppression)
        .build();
    let noisy = session.clone();
    noise.connect_active_notify(move |row| {
        let (session, on) = (noisy.clone(), row.is_active());
        runtime().spawn(async move {
            session.voice().set_noise_suppression(on).await;
            save_listening(&session);
        });
    });
    group.add(&noise);
    if cfg!(any(windows, target_os = "linux")) {
        let share_call = adw::SwitchRow::builder()
            .title(t("voice_settings.share_call"))
            .subtitle(t("voice_settings.share_call_hint"))
            .active(session.voice().share_call())
            .build();
        let voice = session.voice().clone();
        share_call.connect_active_notify(move |row| {
            prefs().set_share_call(row.is_active());
            voice.set_share_call(row.is_active());
        });
        group.add(&share_call);
    }
    let weak = (input.downgrade(), output.downgrade());
    listed(&session.clone(), move |devices| {
        let (Some(input), Some(output)) = (weak.0.upgrade(), weak.1.upgrade()) else { return };
        match devices {
            Some((inputs, outputs)) => {
                fill(&input, inputs, true, session.clone());
                fill(&output, outputs, false, session);
            }
            None => {
                input.set_subtitle(t("voice_settings.failed"));
                output.set_subtitle(t("voice_settings.failed"));
            }
        }
    });
    group
}

fn fill(row: &adw::ComboRow, devices: Vec<Device>, input: bool, session: Arc<NativeSession>) {
    let labels = device_labels(&devices);
    row.set_model(Some(&gtk::StringList::new(&labels.iter().map(String::as_str).collect::<Vec<_>>())));
    row.set_selected(chosen_device(&session, &devices, input) as u32);
    row.set_subtitle("");
    row.set_sensitive(true);
    row.connect_selected_notify(move |row| choose_device(&session, &devices, input, row.selected() as usize));
}
