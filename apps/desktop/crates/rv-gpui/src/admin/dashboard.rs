//! The Dashboard: the Workspace figures in cards, then what an administrator
//! sets for the whole server (its icon, bots, limits).

use std::sync::Arc;

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder;
use rv_core::admin::{
    EMAILS_PER_MINUTE_MAX, GIB, InstanceLimits, KindCounts, MIB, Overview, UPLOAD_QUOTA_MAX_BYTES, quota_bytes,
    quota_units, update_available,
};
use rv_core::server_icon;

use super::*;
use crate::form::{self, ButtonRow, Picker, SwitchRow, number_field, number_input};
use crate::style::readable;
use crate::ui::{Tasks, icon_button, tip};

/// Under this width the cards stand in one column.
const TWO_COLUMNS: f32 = 680.;

struct Dashboard {
    screen: Screen,
    /// None while the figures load.
    overview: Option<Result<Overview, AdminError>>,
    latest: Option<String>,
    /// Whether every account may create bots; None where there are none.
    bots: Option<bool>,
    bots_busy: bool,
    quota: Option<Quota>,
    emails: Option<Limit>,
    icon: Option<Arc<RenderImage>>,
    /// A new one drops what an earlier reading still brings.
    generation: u64,
}

struct Limit {
    input: Entity<InputState>,
    busy: bool,
}

struct Quota {
    limit: Limit,
    in_gib: bool,
}

fn quota_range(in_gib: bool) -> std::ops::RangeInclusive<i64> {
    0..=count(UPLOAD_QUOTA_MAX_BYTES / if in_gib { GIB } else { MIB })
}

const EMAILS: std::ops::RangeInclusive<i64> = 1..=EMAILS_PER_MINUTE_MAX as i64;

/// The same quota told in the other unit, rounded to a whole one.
fn converted(value: i64, to_gib: bool) -> i64 {
    let (from, to) = if to_gib { (MIB, GIB) } else { (GIB, MIB) };
    (value as f64 * from as f64 / to as f64).round() as i64
}

pub(super) fn page(screen: Screen, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut page = Dashboard {
            screen,
            overview: None,
            latest: None,
            bots: None,
            bots_busy: false,
            quota: None,
            emails: None,
            icon: None,
            generation: 0,
        };
        page.load(false, window, cx);
        page
    })
    .into()
}

impl Dashboard {
    /// The figures; Rocket.Chat's last snapshot unless `refresh` asks new ones
    /// (a full aggregation on the server: the refresh button only).
    fn load(&mut self, refresh: bool, window: &Window, cx: &mut Context<Self>) {
        self.generation += 1;
        (self.overview, self.latest, self.bots, self.quota, self.emails) = (None, None, None, None, None);
        cx.notify();
        let generation = self.generation;
        let admin = self.screen.admin.clone();
        cx.work_in(window, async move { admin.overview(refresh).await }, move |this, overview, window, cx| {
            if this.generation != generation {
                return;
            }
            if let Ok(overview) = &overview {
                let reports = overview.reports.messages.unwrap_or(0) + overview.reports.users.unwrap_or(0);
                this.screen.host.set_badge(MODERATION, (reports > 0).then(|| reports.to_string()), cx);
                this.load_rest(window, cx);
            }
            this.overview = Some(overview);
            cx.notify();
        });
    }

    fn load_rest(&mut self, window: &Window, cx: &mut Context<Self>) {
        let generation = self.generation;
        let admin = self.screen.admin.clone();
        cx.work(async move { admin.latest_version().await }, move |this, latest, cx| {
            if this.generation == generation {
                this.latest = latest;
                cx.notify();
            }
        });
        let admin = self.screen.admin.clone();
        cx.work(async move { admin.user_bots().await }, move |this, bots, cx| {
            if this.generation == generation {
                this.bots = bots.ok().flatten();
                cx.notify();
            }
        });
        let admin = self.screen.admin.clone();
        cx.work_in(window, async move { admin.instance_limits().await }, move |this, limits, window, cx| {
            if this.generation == generation
                && let Ok(Some(limits)) = limits
            {
                this.fill_limits(&limits, window, cx);
            }
        });
        self.load_icon(cx);
    }

    fn fill_limits(&mut self, limits: &InstanceLimits, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(bytes) = limits.upload_quota_bytes {
            let (value, in_gib) = quota_units(bytes);
            let input = number_input(count(value), quota_range(in_gib), window, cx);
            self.quota = Some(Quota { limit: Limit { input, busy: false }, in_gib });
        }
        if let Some(emails) = limits.emails_per_minute {
            let input = number_input(i64::from(emails), EMAILS, window, cx);
            self.emails = Some(Limit { input, busy: false });
        }
        cx.notify();
    }

    fn load_icon(&mut self, cx: &mut Context<Self>) {
        if !self.screen.admin.icon_supported() {
            return;
        }
        let info = self.screen.admin.info().clone();
        cx.work(async move { server_icon::fetch(&info).await }, |this, icon, cx| {
            this.icon = match icon {
                server_icon::Icon::Image(bytes) => crate::media::decode_icon(&bytes),
                _ => None,
            };
            cx.notify();
        });
    }

    fn set_icon(&mut self, png: Option<Vec<u8>>, window: &Window, cx: &mut Context<Self>) {
        let (admin, said) =
            (self.screen.admin.clone(), if png.is_some() { "admin.icon_saved" } else { "admin.icon_removed" });
        cx.work_in(window, async move { admin.set_icon(png).await }, move |this, answer, window, cx| {
            toast(answer.as_ref().map_or_else(error_text, |()| t(said)), window, cx);
            this.load_icon(cx);
            crate::window::with(cx, |app, _, cx| app.rail.update(cx, |rail, cx| rail.reload_icons(cx)));
        });
    }

    fn change_icon(&mut self, window: &Window, cx: &mut Context<Self>) {
        let (this, host) = (cx.weak_entity(), self.screen.host.clone());
        self.screen.host.pick_file(
            t("admin.icon_change"),
            move |path, window, cx| {
                host.work(
                    async move {
                        tokio::task::spawn_blocking(move || square_png(&path, server_icon::RC_SIDE))
                            .await
                            .ok()
                            .flatten()
                    },
                    move |png, window, cx| match png {
                        Some(png) => {
                            let _ = this.update(cx, |this, cx| this.set_icon(Some(png), window, cx));
                        }
                        None => toast(t("admin.icon_error_image"), window, cx),
                    },
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
    }

    fn remove_icon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        confirm(
            t("admin.icon_remove_title"),
            t("admin.icon_remove_body"),
            t("admin.icon_remove"),
            true,
            form::act(cx, |this, window, cx| this.set_icon(None, window, cx)),
            window,
            cx,
        );
    }

    fn set_bots(&mut self, on: bool, window: &Window, cx: &mut Context<Self>) {
        self.bots_busy = true;
        cx.notify();
        let admin = self.screen.admin.clone();
        cx.work_in(window, async move { admin.set_user_bots(on).await }, move |this, answer, window, cx| {
            this.bots_busy = false;
            this.bots = Some(answer.unwrap_or_else(|error| {
                toast(error_text(&error), window, cx);
                !on
            }));
            cx.notify();
        });
    }

    fn change_unit(&mut self, in_gib: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(quota) = &mut self.quota else { return };
        let value = form::number(&quota.limit.input, quota_range(quota.in_gib), cx).unwrap_or(0);
        quota.in_gib = in_gib;
        quota.limit.input = number_input(converted(value, in_gib), quota_range(in_gib), window, cx);
        cx.notify();
    }

    fn save_quota(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(quota) = &mut self.quota else { return };
        let bytes = form::number(&quota.limit.input, quota_range(quota.in_gib), cx)
            .and_then(|value| u64::try_from(value).ok())
            .and_then(|value| quota_bytes(value, quota.in_gib));
        let Some(bytes) = bytes else { return toast(t("admin.upload_quota_invalid"), window, cx) };
        quota.limit.busy = true;
        self.save_limits(Some(bytes), None, window, cx);
    }

    fn save_emails(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(limit) = &mut self.emails else { return };
        let Some(wanted) = form::number(&limit.input, EMAILS, cx).and_then(|value| u32::try_from(value).ok()) else {
            return toast(t("admin.emails_per_minute_invalid"), window, cx);
        };
        limit.busy = true;
        self.save_limits(None, Some(wanted), window, cx);
    }

    fn save_limits(&mut self, quota: Option<u64>, emails: Option<u32>, window: &Window, cx: &mut Context<Self>) {
        cx.notify();
        let admin = self.screen.admin.clone();
        let answer = async move { admin.set_instance_limits(quota, emails).await };
        cx.work_in(window, answer, move |this, answer, window, cx| {
            match quota {
                Some(_) => this.quota.iter_mut().for_each(|quota| quota.limit.busy = false),
                None => this.emails.iter_mut().for_each(|limit| limit.busy = false),
            }
            match answer {
                Ok(now) => {
                    // The other limit may be half typed: only the saved one is filled again.
                    let saved = InstanceLimits {
                        upload_quota_bytes: quota.map(|bytes| now.upload_quota_bytes.unwrap_or(bytes)),
                        emails_per_minute: emails.map(|count| now.emails_per_minute.unwrap_or(count)),
                    };
                    this.fill_limits(&saved, window, cx);
                    toast(t("admin.limit_saved"), window, cx);
                }
                Err(error) => toast(error_text(&error), window, cx),
            }
            cx.notify();
        });
    }

    fn deployment(&self, o: &Overview, cx: &Context<Self>) -> Group {
        let latest = self.latest.as_ref().map(|found| {
            let newer = update_available(&o.version, found);
            div()
                .text_size(fs(12.))
                .map(|label| {
                    if newer {
                        label
                            .text_color(rgb(style::AWAY))
                            .font_weight(style::BOLD)
                            .child(readable(tf("admin.update_available", &[("version", found)])))
                    } else {
                        label.text_color(rgb(style::MUTED)).child(readable(t("admin.up_to_date")))
                    }
                })
                .into_any_element()
        });
        let mut version = Row::new("version", t("admin.version")).value(o.version.clone());
        if let Some(latest) = latest {
            version = version.suffix(latest);
        }
        let refresh = icon_button("refresh", IconName::RefreshCw, t("admin.refresh_figures"))
            .on_click(cx.listener(|this, _, window, cx| this.load(true, window, cx)));
        let mut group = Group::titled(t("admin.deployment")).suffix(refresh);
        if let Some(as_of) = &o.as_of {
            group = group.description(tf("admin.as_of", &[("date", &date_time(as_of))]));
        }
        group
            .child(version)
            .children(o.uptime_seconds.map(|uptime| figure("uptime", "admin.uptime", duration(uptime))))
            .child(figure("database", "admin.database", o.database.clone()))
            .children(o.migration.clone().map(|value| figure("migration", "admin.migration", value)))
            .children(o.runtime.clone().map(|value| figure("runtime", "admin.runtime", value)))
            .children(o.instance_id.as_deref().map(instance_row))
    }

    fn reports(&self, o: &Overview) -> Group {
        let host = self.screen.host.clone();
        Group::titled(t("admin.reports"))
            .child(figure("messages", "admin.reported_messages", known(o.reports.messages)))
            .child(figure("users", "admin.reported_users", known(o.reports.users)))
            .child(
                ButtonRow::new("open-moderation", t("admin.open_moderation"), move |window, cx| {
                    host.select(MODERATION, window, cx);
                })
                .end_icon(IconName::ChevronRight),
            )
    }

    /// The server's icon, which the rails of every app show.
    fn icon_card(&self, cx: &Context<Self>) -> Option<Group> {
        if !self.screen.admin.icon_supported() {
            return None;
        }
        let title = if self.icon.is_some() { "admin.icon_current" } else { "admin.icon_none" };
        let mut row = Row::new("icon", t(title));
        if let Some(picture) = self.icon.clone() {
            row = row.prefix(img(picture).flex_none().size(px(44.)).rounded(px(14.)));
        }
        row = row.suffix(
            Button::new("change")
                .label(t("admin.icon_change"))
                .on_click(cx.listener(|this, _, window, cx| this.change_icon(window, cx))),
        );
        if self.icon.is_some() {
            row = row.suffix(
                Button::new("remove")
                    .danger()
                    .label(t("admin.icon_remove"))
                    .on_click(cx.listener(|this, _, window, cx| this.remove_icon(window, cx))),
            );
        }
        Some(Group::titled(t("admin.icon_title")).description(t("admin.icon_hint")).child(row))
    }

    fn bots_card(&self, cx: &Context<Self>) -> Option<Group> {
        let change = cx.listener(|this, on: &bool, window, cx| this.set_bots(*on, window, cx));
        Some(
            Group::titled(t("admin.bots")).child(
                SwitchRow::new("user-bots", t("admin.user_bots"), self.bots?, change)
                    .subtitle(t("admin.user_bots_hint"))
                    .disabled(self.bots_busy),
            ),
        )
    }

    /// The upload quota per account and the e-mail budget, each saved on its own.
    fn limits_card(&self, cx: &Context<Self>) -> Option<Group> {
        if self.quota.is_none() && self.emails.is_none() {
            return None;
        }
        let save = |busy: bool| icon_button("save", IconName::Check, t("actions.save")).disabled(busy);
        let quota = self.quota.as_ref().map(|quota| {
            let unit = cx.listener(|this, at: &usize, window, cx| this.change_unit(*at == 1, window, cx));
            Row::new("upload-quota", t("admin.upload_quota"))
                .subtitle(t("admin.upload_quota_hint"))
                .wraps()
                .suffix(number_field(&quota.limit.input, t("admin.upload_quota"), quota.limit.busy).w(px(104.)))
                .suffix(div().flex_none().w(px(72.)).child(Picker::new(
                    "unit",
                    t("admin.upload_quota"),
                    [t("admin.unit_mib"), t("admin.unit_gib")],
                    usize::from(quota.in_gib),
                    unit,
                )))
                .suffix(save(quota.limit.busy).on_click(cx.listener(|this, _, window, cx| this.save_quota(window, cx))))
        });
        let emails = self.emails.as_ref().map(|limit| {
            Row::new("emails", t("admin.emails_per_minute"))
                .subtitle(t("admin.emails_per_minute_hint"))
                .wraps()
                .suffix(number_field(&limit.input, t("admin.emails_per_minute"), limit.busy).w(px(104.)))
                .suffix(save(limit.busy).on_click(cx.listener(|this, _, window, cx| this.save_emails(window, cx))))
        });
        Some(Group::titled(t("admin.limits")).children(quota).children(emails))
    }

    fn cards(&self, cx: &Context<Self>) -> Vec<Group> {
        let o = match &self.overview {
            None => return vec![Group::new().child(note("loading", t("crypto.loading")))],
            Some(Err(error)) => return vec![Group::new().child(note("error", error_text(error)))],
            Some(Ok(overview)) => overview,
        };
        let uploads = Group::titled(t("admin.uploads"))
            .child(figure("count", "admin.uploads_count", o.uploads.count.to_string()))
            .child(figure("size", "admin.uploads_size", rv_core::content::human_size(count(o.uploads.bytes))));
        let mut cards = vec![
            self.deployment(o, cx),
            users_card(o),
            kinds_card("admin.cat.rooms", &o.rooms),
            kinds_card("admin.messages", &o.messages),
            uploads,
            self.reports(o),
        ];
        cards.extend(self.icon_card(cx));
        cards.extend(self.bots_card(cx));
        cards.extend(self.limits_card(cx));
        cards
    }
}

fn figure(id: &'static str, key: &str, value: String) -> Row {
    Row::new(id, t(key)).value(value)
}

/// A figure, "–" when the server would not say.
fn known(value: Option<u64>) -> String {
    value.map_or_else(|| t("admin.unknown").to_owned(), |v| v.to_string())
}

fn duration(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds % 86_400 / 3600, seconds % 3600 / 60);
    if days > 0 {
        tf("admin.days", &[("d", &days.to_string()), ("h", &hours.to_string())])
    } else if hours > 0 {
        tf("admin.hours", &[("h", &hours.to_string()), ("m", &minutes.to_string())])
    } else {
        tf("admin.minutes", &[("m", &minutes.to_string())])
    }
}

/// An instance id (a long hexadecimal string) shown short, whole in its
/// tooltip, with a button copying it.
fn instance_row(id: &str) -> Row {
    let shown =
        if id.chars().count() > 12 { format!("{}…", id.chars().take(12).collect::<String>()) } else { id.to_owned() };
    Row::new("instance", t("admin.instance"))
        .suffix(div().id("instance-id").text_color(rgb(style::NAME)).tooltip(tip(id.to_owned())).child(readable(shown)))
        .suffix(form::copy_button("copy-instance", id.to_owned()))
}

fn users_card(o: &Overview) -> Group {
    let users = &o.users;
    let presences = [
        (Presence::Online, users.online),
        (Presence::Away, users.away),
        (Presence::Busy, users.busy),
        (Presence::Offline, users.offline),
    ];
    Group::titled(t("admin.cat.users"))
        .child(figure("total", "admin.total", users.total.to_string()))
        .child(figure("active", "admin.active", users.active.to_string()))
        .child(figure("deactivated", "admin.deactivated", users.deactivated.to_string()))
        .child(figure("admins", "admin.admins", known(users.admins)))
        .children(presences.map(|(status, value)| {
            Row::new(status.key(), presence_text(status))
                .prefix(widgets::presence_dot(presence(status)))
                .value(value.to_string())
        }))
}

fn kinds_card(title: &str, counts: &KindCounts) -> Group {
    let rows = [
        ("admin.total", Some(counts.total)),
        ("admin.public", Some(counts.public)),
        ("admin.private", Some(counts.private)),
        ("admin.direct", Some(counts.direct)),
        ("admin.discussions", counts.discussions),
        ("admin.encrypted", counts.encrypted),
    ];
    Group::titled(t(title))
        .children(rows.into_iter().filter_map(|(key, value)| Some(figure(key, key, value?.to_string()))))
}

/// An image file as a PNG square of `side` pixels, upright, its center kept.
fn square_png(path: &std::path::Path, side: u32) -> Option<Vec<u8>> {
    use image::ImageDecoder;
    let mut decoder = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        picture.apply_orientation(orientation);
    }
    let edge = picture.width().min(picture.height());
    let square = picture.crop_imm((picture.width() - edge) / 2, (picture.height() - edge) / 2, edge, edge);
    let square = square.resize_exact(side, side, image::imageops::FilterType::Triangle);
    let mut bytes = std::io::Cursor::new(Vec::new());
    square.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
    Some(bytes.into_inner())
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wide = form::page_width(window) >= TWO_COLUMNS;
        let cards = self.cards(cx);
        let column = || div().flex_1().min_w_0().flex().flex_col().gap(px(30.));
        let board = div().w_full().max_w(px(1000.)).mx_auto().pt(px(30.)).pb(px(36.)).px(px(24.)).flex().gap(px(30.));
        if !wide {
            return board.child(column().children(cards.into_iter().enumerate().map(|(at, card)| keyed(at, card))));
        }
        // Left, right, left: read across, and no row leaves a hole.
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for (at, card) in cards.into_iter().enumerate() {
            if at % 2 == 0 { &mut left } else { &mut right }.push(keyed(at, card));
        }
        board.items_start().child(column().children(left)).child(column().children(right))
    }
}

/// Two cards hold rows of the same name: each has a space of its own.
fn keyed(at: usize, card: Group) -> impl IntoElement {
    div().id(("card", at)).child(card)
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_quota_keeps_its_size_in_the_other_unit() {
        assert_eq!(converted(2048, true), 2);
        assert_eq!(converted(2, false), 2048);
        assert_eq!(converted(100, true), 0);
        assert_eq!(quota_range(true), 0..=50);
        assert_eq!(quota_range(false), 0..=51_200);
    }

    #[test]
    fn an_icon_becomes_a_centered_square() {
        let dir = std::env::temp_dir().join(format!("rv-gpui-icon-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("icon.png");
        let mut wide = image::RgbaImage::from_pixel(300, 100, image::Rgba([255, 0, 0, 255]));
        for x in 100..200 {
            for y in 0..100 {
                wide.put_pixel(x, y, image::Rgba([0, 255, 0, 255]));
            }
        }
        wide.save(&file).unwrap();
        let square = image::load_from_memory(&square_png(&file, 192).unwrap()).unwrap().into_rgba8();
        assert_eq!(square.dimensions(), (192, 192));
        assert!(square.pixels().all(|pixel| pixel.0 == [0, 255, 0, 255]));
        std::fs::write(&file, b"no picture").unwrap();
        assert!(square_png(&file, 192).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
