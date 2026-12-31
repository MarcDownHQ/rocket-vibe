//! Which microphone and speakers the `rv-voice` sidecar opens, the noise
//! remover, and (Windows and Linux, whose sidecar captures a screen's sound)
//! whether that sound carries the call's voices; and, for every account, the
//! hold music while alone in a call. The choices are this machine's
//! (`rv_core::voice_prefs`) and are handed to each native session's voice
//! controller.

use rv_core::voice::Device;
use rv_core::voice_prefs::VoicePrefs;

use super::*;
use crate::assets::icon;
use crate::form::{Row, SwitchRow};
use crate::ui::{Tasks, fire, toast};

/// The voice choices in the config dir.
pub fn prefs() -> VoicePrefs {
    VoicePrefs::new(rv_desktop::config_dir())
}

/// Device names as shown: the system default first, then each device, two
/// devices of the same name told apart by a number.
pub fn device_labels(devices: &[Device]) -> Vec<String> {
    let mut labels = vec![t("voice_settings.default").to_owned()];
    for (index, device) in devices.iter().enumerate() {
        let before = devices[..index].iter().filter(|d| d.name == device.name).count();
        labels.push(if before == 0 { device.name.clone() } else { format!("{} ({})", device.name, before + 1) });
    }
    labels
}

/// A device's position in `device_labels`; a saved device missing now
/// (unplugged) shows the default without forgetting the choice.
pub fn chosen_device(session: &NativeSession, devices: &[Device], input: bool) -> usize {
    let (selected_input, selected_output) = session.voice().selected_devices();
    let chosen =
        if input { selected_input } else { selected_output }.or_else(|| prefs().device(input)).unwrap_or_default();
    devices.iter().position(|d| d.id == chosen).map_or(0, |i| i + 1)
}

/// The device at `position` of `device_labels` chosen: saved, and handed to the controller.
pub fn choose_device(session: &Arc<NativeSession>, devices: &[Device], input: bool, position: usize) {
    let id = match position {
        0 => String::new(),
        n => match devices.get(n - 1) {
            Some(device) => device.id.clone(),
            None => return,
        },
    };
    prefs().set_device(input, &id);
    let session = session.clone();
    fire(async move {
        if input {
            session.voice().select_input(&id).await;
        } else {
            session.voice().select_output(&id).await;
        }
    });
}

fn copy_report(window: &mut Window, cx: &mut App) {
    let copied = match rv_core::call_record::report() {
        Some(report) => {
            cx.write_to_clipboard(ClipboardItem::new_string(report));
            "actions.copied"
        }
        None => "call_settings.report_none",
    };
    toast(t(copied), window, cx);
}

struct Voice {
    session: Option<Arc<NativeSession>>,
    /// The microphones and the speakers, once the sidecar listed them.
    devices: Option<Result<(Side, Side), ()>>,
    noise: bool,
}

struct Side {
    devices: Vec<Device>,
    chosen: usize,
}

impl Side {
    fn new(session: &NativeSession, devices: Vec<Device>, input: bool) -> Self {
        Side { chosen: chosen_device(session, &devices, input), devices }
    }
}

pub(super) fn page(_: &Host, session: Option<Arc<NativeSession>>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<Voice>| {
        if let Some(s) = session.clone() {
            cx.work_in(window, async move { (s.voice().devices().await, s) }, |this, (devices, session), _, cx| {
                this.devices = Some(match devices {
                    Ok((inputs, outputs)) => {
                        Ok((Side::new(&session, inputs, true), Side::new(&session, outputs, false)))
                    }
                    Err(error) => {
                        eprintln!("voice: devices not listed: {}", error.code());
                        Err(())
                    }
                });
                cx.notify();
            });
        }
        let noise = session.as_ref().is_some_and(|s| s.voice().listening().noise_suppression);
        Voice { session, devices: None, noise }
    })
    .into()
}

impl Voice {
    fn side(&self, input: bool, cx: &Context<Self>) -> ChoiceRow {
        let (id, title) =
            if input { ("input", t("voice_settings.input")) } else { ("output", t("voice_settings.output")) };
        let side = match &self.devices {
            Some(Ok((inputs, outputs))) => Ok(if input { inputs } else { outputs }),
            Some(Err(())) => Err("voice_settings.failed"),
            None => Err("voice_settings.loading"),
        };
        match side {
            Err(key) => ChoiceRow::new(id, title, [""], 0, |_, _, _| {}).subtitle(t(key)).disabled(true),
            Ok(side) => ChoiceRow::new(
                id,
                title,
                device_labels(&side.devices),
                side.chosen,
                cx.listener(move |this, at: &usize, _, cx| {
                    let (Some(session), Some(Ok((inputs, outputs)))) = (&this.session, &mut this.devices) else {
                        return;
                    };
                    let side = if input { inputs } else { outputs };
                    side.chosen = *at;
                    choose_device(session, &side.devices, input, *at);
                    cx.notify();
                }),
            ),
        }
    }

    fn devices(&self, session: &NativeSession, cx: &Context<Self>) -> Group {
        let noise = cx.listener(|this, on: &bool, _, cx| {
            let Some(session) = this.session.clone() else { return };
            this.noise = *on;
            cx.notify();
            let on = *on;
            fire(async move {
                session.voice().set_noise_suppression(on).await;
                prefs().save_listening(session.voice());
            });
        });
        let group =
            Group::titled(t("voice_settings.title")).child(self.side(true, cx)).child(self.side(false, cx)).child(
                SwitchRow::new("noise", t("voice_settings.noise"), self.noise, noise)
                    .subtitle(t("voice_settings.noise_hint")),
            );
        if !cfg!(any(windows, target_os = "linux")) {
            return group;
        }
        let share = cx.listener(|this, on: &bool, _, cx| {
            prefs().set_share_call(*on);
            if let Some(session) = &this.session {
                session.voice().set_share_call(*on);
            }
            cx.notify();
        });
        group.child(
            SwitchRow::new("share-call", t("voice_settings.share_call"), session.voice().share_call(), share)
                .subtitle(t("voice_settings.share_call_hint")),
        )
    }
}

impl Render for Voice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hold = cx.listener(|_, on: &bool, _, cx| {
            prefs().set_hold_music(*on);
            cx.notify();
        });
        form::page().children(self.session.as_ref().map(|session| self.devices(session, cx))).child(
            Group::titled(t("call_settings.title"))
                .child(
                    SwitchRow::new("hold-music", t("call_settings.hold_music"), prefs().hold_music(), hold)
                        .subtitle(t("call_settings.hold_music_hint")),
                )
                .child(
                    Row::new("call-report", t("call_settings.report"))
                        .subtitle(t("call_settings.report_hint"))
                        .wraps()
                        .suffix(icon(IconName::Copy).size(px(16.)))
                        .on_click(copy_report),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn devices_of_one_name_are_told_apart() {
        let device = |id: &str, name: &str| Device { id: id.into(), name: name.into(), default: false };
        let devices = [device("a", "Screen"), device("b", "Screen"), device("c", "Headset")];
        assert_eq!(device_labels(&devices)[1..], ["Screen", "Screen (2)", "Headset"]);
    }
}
