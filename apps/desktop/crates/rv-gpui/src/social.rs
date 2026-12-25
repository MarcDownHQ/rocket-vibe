//! What a room can be given beside messages and files: a GIF, a sticker kept
//! on the shelf, a poll, a game night. Dialogs; no embedded browser.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use chrono::TimeZone;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::social::{CreateSocial, SaveSticker, SendImage};
use rv_core::native::{NativeSession, room_operation_id};
use rv_core::session::Session;
use rv_core::social::GifPreview;
use rv_desktop::i18n::t;

use crate::kept;
use crate::media;
use crate::style::{self, fs, readable};
use crate::ui::{self, MenuItem, Pressable, Tasks, tip};

/// The longest side of a picture in a gallery.
const THUMB: u32 = 180;
const SEARCH_DELAY: u64 = 300;
/// The longest search GIPHY takes.
const QUERY_CHARS: usize = 128;

/// The room, or its thread, something is shared in.
#[derive(Clone)]
pub enum Target {
    Native { session: Arc<NativeSession>, room: String, root: Option<String> },
    Legacy { session: Arc<Session>, room: String, root: Option<String> },
}

#[derive(Clone)]
struct Choice {
    id: String,
    title: String,
    url: String,
    preview: Option<GifPreview>,
}

impl Target {
    /// Whether anything of this can be shared there.
    pub fn offered(&self) -> bool {
        match self {
            Target::Native { session, room, .. } => {
                session.store.room_encrypted(room).is_ok_and(|encrypted| !encrypted)
                    && ["social_cards", "sticker_shelf", "giphy"].iter().any(|name| session.social_supported(name))
            }
            Target::Legacy { session, room, .. } => {
                let info = &session.info;
                info.mattermost.is_none()
                    && info.slack.is_none()
                    && info.teams.is_none()
                    && !session.store.room_encrypted(room)
            }
        }
    }

    pub fn supports_gifs(&self) -> bool {
        self.offered() && self.native().is_none_or(|session| session.social_supported("giphy"))
    }

    fn room(&self) -> &str {
        match self {
            Target::Native { room, .. } | Target::Legacy { room, .. } => room,
        }
    }

    fn root(&self) -> Option<&str> {
        match self {
            Target::Native { root, .. } | Target::Legacy { root, .. } => root.as_deref(),
        }
    }

    fn native(&self) -> Option<&Arc<NativeSession>> {
        match self {
            Target::Native { session, .. } => Some(session),
            Target::Legacy { .. } => None,
        }
    }

    async fn gifs(&self, query: &str) -> Result<Vec<Choice>, String> {
        match self {
            Target::Native { session, .. } => {
                let found = session.gifs(query).await.map_err(|e| e.to_string())?;
                Ok(found
                    .into_iter()
                    .map(|item| Choice { id: item.id, title: item.title, url: item.url, preview: None })
                    .collect())
            }
            Target::Legacy { session, room, .. } => {
                let found = session.gif_previews(room, query).await.map_err(|e| e.to_string())?;
                let choice = |item: GifPreview| Choice {
                    id: item.id.clone(),
                    title: "GIF".into(),
                    url: item.value.clone(),
                    preview: Some(item),
                };
                Ok(found.into_iter().map(choice).collect())
            }
        }
    }

    async fn stickers(&self) -> Result<Vec<Choice>, String> {
        let shelf = match self {
            Target::Native { session, .. } => session.stickers().await.map_err(|e| e.to_string())?,
            Target::Legacy { session, .. } => session.stickers().map_err(|e| e.to_string())?,
        };
        Ok(shelf.into_iter().map(|s| Choice { id: s.id, title: s.name, url: s.url, preview: None }).collect())
    }

    async fn send(&self, choice: &Choice, query: &str, operation: &str) -> Result<(), String> {
        let (title, url) = (&choice.title, &choice.url);
        match self {
            Target::Native { session, room, root } => {
                let image = SendImage {
                    operation_id: operation.into(),
                    title: title.clone(),
                    url: url.clone(),
                    reply_to: root.clone(),
                };
                session.send_image(room, &image).await.map_err(|e| e.to_string())
            }
            Target::Legacy { session, room, root } => match &choice.preview {
                Some(preview) => session.send_gif(room, query, preview, operation, root.as_deref()).await,
                None => session.send_sticker(room, title, url, operation, root.as_deref()).await,
            }
            .map_err(|e| e.to_string()),
        }
    }

    /// Keeps a picture on the shelf.
    async fn save(&self, choice: &Choice, operation: &str) -> Result<(), String> {
        let name: String = choice.title.chars().take(100).collect();
        match self {
            Target::Native { session, .. } => {
                let sticker = SaveSticker { operation_id: operation.into(), name, url: choice.url.clone() };
                session.save_sticker(&sticker).await.map_err(|e| e.to_string())
            }
            Target::Legacy { session, .. } => {
                session.save_sticker(operation, &name, &choice.url).map_err(|e| e.to_string())
            }
        }
    }

    async fn remove(&self, id: &str) -> Result<(), String> {
        match self {
            Target::Native { session, .. } => session.remove_sticker(id).await.map_err(|e| e.to_string()),
            Target::Legacy { session, .. } => session.remove_sticker(id).map_err(|e| e.to_string()),
        }
    }

    /// A picture's bytes: a Vibez shelf's come from the server, the rest by their link.
    async fn bytes(&self, choice: &Choice, shelf: bool) -> Option<Vec<u8>> {
        match self {
            Target::Native { session, .. } if shelf => session.sticker_image(&choice.id).await.ok().map(|m| m.bytes),
            _ => rv_core::social::image_bytes(&choice.url).await.ok(),
        }
    }
}

/// What to share: a menu over the composer's button.
pub fn menu(at: Point<Pixels>, target: Target, window: &mut Window, cx: &mut App) {
    let mut items = vec![MenuItem::heading(t("social.share_something"))];
    if target.native().is_some_and(|session| session.can_social(target.room())) {
        for (icon, night, words) in
            [(IconName::ChartColumn, false, "social.poll"), (IconName::Gamepad2, true, "social.game")]
        {
            let target = target.clone();
            items.push(MenuItem::new(icon, t(words), move |window, cx| create(target.clone(), night, window, cx)));
        }
    }
    let shelf = target.clone();
    items.push(MenuItem::new(IconName::Sticker, t("social.shelf"), move |window, cx| {
        open_shelf(shelf.clone(), window, cx);
    }));
    if target.supports_gifs() {
        items.push(MenuItem::new(IconName::ImagePlay, "GIF · Powered By GIPHY", move |window, cx| {
            gif_gallery(target.clone(), "", None, window, cx);
        }));
    }
    ui::popup(at, Anchor::BottomLeft, move |_, _| ui::menu_rows(&items), window, cx);
}

/// The pictures of a gallery, by choice id, None while they load or when there is none.
#[derive(Default)]
struct Pictures(HashMap<String, Arc<RenderImage>>);

trait Gallery: Sized + 'static {
    fn pictures(&mut self) -> &mut Pictures;

    fn load_pictures(&mut self, target: &Target, choices: &[Choice], shelf: bool, cx: &mut Context<Self>) {
        for choice in choices.iter().filter(|choice| !choice.url.is_empty()).cloned() {
            if self.pictures().0.contains_key(&choice.id) {
                continue;
            }
            let (target, id) = (target.clone(), choice.id.clone());
            cx.work(
                async move {
                    let bytes = target.bytes(&choice, shelf).await?;
                    tokio::task::spawn_blocking(move || media::decode(&bytes, THUMB)).await.ok().flatten()
                },
                move |this, picture, cx| {
                    if let Some(picture) = picture {
                        this.pictures().0.insert(id, picture);
                        cx.notify();
                    }
                },
            );
        }
    }
}

impl Pictures {
    fn view(&self, choice: &Choice) -> Div {
        div()
            .h(px(140.))
            .w_full()
            .rounded(px(8.))
            .bg(rgb(style::SIDEBAR))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .children(self.0.get(&choice.id).map(|picture| {
                img(ImageSource::Render(picture.clone()))
                    .id(SharedString::from(format!("picture-{}", choice.id)))
                    .size_full()
                    .object_fit(ObjectFit::Contain)
            }))
    }
}

fn problem(words: &SharedString, error: bool) -> Option<Div> {
    let line = div().text_size(fs(13.)).text_color(rgb(if error { style::DANGER } else { style::MUTED }));
    (!words.is_empty()).then(|| line.child(readable(words.clone())))
}

fn labelled(label: &'static str, field: &Entity<InputState>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div().text_size(fs(12.5)).font_weight(style::BOLD).text_color(rgb(style::MUTED)).child(readable(t(label))),
        )
        .child(Input::new(field).aria_label(t(label)))
}

pub type Sent = Rc<dyn Fn(&mut Window, &mut App)>;

struct Picked {
    choice: Choice,
    /// What was searched when it was found.
    query: String,
    /// The same send, or save, tried again carries the same id.
    send: String,
    save: String,
    saved: bool,
    saving: bool,
}

/// The GIF search. A choice stays here until Send (or Return) sends it.
struct Gifs {
    target: Target,
    search: Entity<InputState>,
    found: Vec<Choice>,
    pictures: Pictures,
    picked: Option<Picked>,
    status: SharedString,
    failed: bool,
    asked: u64,
    busy: bool,
    sent: Option<Sent>,
}

impl Gallery for Gifs {
    fn pictures(&mut self) -> &mut Pictures {
        &mut self.pictures
    }
}

pub fn gif_gallery(target: Target, query: &str, sent: Option<Sent>, window: &mut Window, cx: &mut App) {
    let query: String = query.chars().take(QUERY_CHARS).collect();
    let view = cx.new(|cx| {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("social.search_gifs")).default_value(query));
        cx.subscribe_in(&search, window, |this: &mut Gifs, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => this.search(SEARCH_DELAY, cx),
            InputEvent::PressEnter { .. } => this.send(window, cx),
            _ => {}
        })
        .detach();
        let mut this = Gifs {
            target,
            search,
            found: Vec::new(),
            pictures: Pictures::default(),
            picked: None,
            status: SharedString::default(),
            failed: false,
            asked: 0,
            busy: false,
            sent,
        };
        this.search(0, cx);
        this
    });
    let search = view.read(cx).search.clone();
    ui::dialog("GIF", 720., view, window, cx);
    search.update(cx, |search, cx| search.focus(window, cx));
}

impl Gifs {
    fn say(&mut self, words: impl Into<SharedString>, failed: bool, cx: &mut Context<Self>) {
        self.status = words.into();
        self.failed = failed;
        cx.notify();
    }

    fn search(&mut self, delay: u64, cx: &mut Context<Self>) {
        self.asked += 1;
        let asked = self.asked;
        self.picked = None;
        self.found.clear();
        self.say(t("social.searching"), false, cx);
        cx.later(delay, move |this, cx| {
            if this.asked != asked {
                return;
            }
            let query: String = this.search.read(cx).value().chars().take(QUERY_CHARS).collect();
            let target = this.target.clone();
            cx.work(async move { target.gifs(&query).await }, move |this, found, cx| {
                if this.asked != asked {
                    return;
                }
                match found {
                    Ok(found) => {
                        this.say(if found.is_empty() { t("social.no_gifs_found") } else { "" }, false, cx);
                        this.load_pictures(&this.target.clone(), &found, false, cx);
                        this.found = found;
                    }
                    Err(error) => this.say(error, true, cx),
                }
            });
        });
    }

    fn pick(&mut self, choice: Choice, cx: &mut Context<Self>) {
        self.picked = match self.picked.take() {
            Some(picked) if picked.choice.id == choice.id => None,
            _ => Some(Picked {
                choice,
                query: self.search.read(cx).value().to_string(),
                send: room_operation_id(),
                save: room_operation_id(),
                saved: false,
                saving: false,
            }),
        };
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picked) = self.picked.as_ref().filter(|_| !self.busy) else { return };
        let (target, choice) = (self.target.clone(), picked.choice.clone());
        let (query, operation) = (picked.query.clone(), picked.send.clone());
        self.busy = true;
        cx.notify();
        cx.work_in(window, async move { target.send(&choice, &query, &operation).await }, |this, done, window, cx| {
            this.busy = false;
            match done {
                Ok(()) => {
                    window.close_dialog(cx);
                    if let Some(sent) = this.sent.clone() {
                        // The composer may be asked while this view is busy.
                        window.defer(cx, move |window, cx| sent(window, cx));
                    }
                }
                Err(error) => this.say(error, true, cx),
            }
        });
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(picked) = &mut self.picked else { return };
        picked.saving = true;
        let (target, choice, operation) = (self.target.clone(), picked.choice.clone(), picked.save.clone());
        let expected = operation.clone();
        cx.work(async move { target.save(&choice, &operation).await }, move |this, done, cx| {
            let Some(picked) = this.picked.as_mut().filter(|picked| picked.save == expected) else { return };
            picked.saving = false;
            picked.saved = done.is_ok();
            if let Err(error) = done {
                this.say(error, true, cx);
            }
            cx.notify();
        });
        cx.notify();
    }
}

impl Render for Gifs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let picked = self.picked.as_ref().map(|picked| picked.choice.id.clone());
        let tiles: Vec<AnyElement> = self
            .found
            .iter()
            .enumerate()
            .map(|(at, choice)| {
                let chosen = picked.as_ref() == Some(&choice.id);
                let taken = choice.clone();
                div()
                    .id(("gif", at))
                    .pressable(Role::Button)
                    .aria_label(choice.title.clone())
                    .w(relative(0.32))
                    .p(px(4.))
                    .rounded(px(12.))
                    .border_2()
                    .border_color(rgb(if chosen { style::PINK } else { style::CARD }))
                    .hover(|tile| tile.bg(rgb(style::BORDER)))
                    .cursor_pointer()
                    .tooltip(tip(choice.title.clone()))
                    .child(self.pictures.view(choice))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.busy {
                            this.pick(taken.clone(), cx);
                        }
                    }))
                    .into_any_element()
            })
            .collect();
        let (saved, saving) = self.picked.as_ref().map_or((false, false), |p| (p.saved, p.saving));
        let none = self.picked.is_none();
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .min_h_0()
            .child(Input::new(&self.search).disabled(self.busy))
            .children(problem(&self.status, self.failed))
            .child(
                div()
                    .id("gifs")
                    .h(px(330.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .content_start()
                    .gap(px(8.))
                    .children(tiles),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(fs(12.5))
                            .text_color(rgb(style::MUTED))
                            .child(readable("Powered By GIPHY")),
                    )
                    .child(
                        Button::new("gif-save")
                            .label(t(if saved { "social.saved" } else { "social.save_to_sticker_shelf" }))
                            .disabled(none || saved || saving)
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    )
                    .child(
                        ui::busy(Button::new("gif-send").primary().label(t("social.send")), self.busy)
                            .when(none, |button| button.disabled(true))
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                    ),
            )
    }
}

/// My stickers: send one, take it off, add one by its link.
struct Shelf {
    target: Target,
    name: Entity<InputState>,
    link: Entity<InputState>,
    /// Each with the id its send carries.
    stickers: Vec<(Choice, String)>,
    pictures: Pictures,
    error: SharedString,
    loaded: bool,
    busy: bool,
    asked: u64,
    /// The same sticker added again carries the same id.
    attempts: HashMap<(String, String), String>,
}

impl Gallery for Shelf {
    fn pictures(&mut self) -> &mut Pictures {
        &mut self.pictures
    }
}

fn open_shelf(target: Target, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let name = cx.new(|cx| InputState::new(window, cx));
        cx.observe(&name, |_: &mut Shelf, _, cx| cx.notify()).detach();
        let mut this = Shelf {
            target,
            name,
            link: cx.new(|cx| InputState::new(window, cx)),
            stickers: Vec::new(),
            pictures: Pictures::default(),
            error: SharedString::default(),
            loaded: false,
            busy: false,
            asked: 0,
            attempts: HashMap::new(),
        };
        this.load(cx);
        this
    });
    ui::dialog(t("social.shelf"), 600., view, window, cx);
}

impl Shelf {
    fn load(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        let (asked, target) = (self.asked, self.target.clone());
        cx.work(async move { target.stickers().await }, move |this, found, cx| {
            if this.asked != asked {
                return;
            }
            this.loaded = true;
            match found {
                Ok(found) => {
                    this.error = SharedString::default();
                    this.load_pictures(&this.target.clone(), &found, true, cx);
                    this.stickers = found.into_iter().map(|choice| (choice, room_operation_id())).collect();
                }
                Err(error) => this.error = error.into(),
            }
            cx.notify();
        });
    }

    fn send(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((choice, operation)) = self.stickers.get(at).cloned().filter(|_| !self.busy) else { return };
        let target = self.target.clone();
        self.busy = true;
        cx.notify();
        cx.work_in(window, async move { target.send(&choice, "", &operation).await }, |this, done, window, cx| {
            this.busy = false;
            match done {
                Ok(()) => window.close_dialog(cx),
                Err(error) => this.error = error.into(),
            }
            cx.notify();
        });
    }

    fn change<F>(&mut self, work: F, cx: &mut Context<Self>)
    where
        F: Future<Output = Result<(), String>> + Send + 'static,
    {
        self.busy = true;
        cx.notify();
        cx.work(work, |this, done, cx| {
            this.busy = false;
            match done {
                Ok(()) => this.load(cx),
                Err(error) => this.error = error.into(),
            }
            cx.notify();
        });
    }

    fn remove(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some((choice, _)) = self.stickers.get(at).cloned() else { return };
        let target = self.target.clone();
        self.change(async move { target.remove(&choice.id).await }, cx);
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let (title, url) = (self.name.read(cx).value().to_string(), self.link.read(cx).value().trim().to_owned());
        let id = self.attempts.entry((title.clone(), url.clone())).or_insert_with(room_operation_id).clone();
        let target = self.target.clone();
        self.change(async move { target.save(&Choice { id: id.clone(), title, url, preview: None }, &id).await }, cx);
    }
}

impl Render for Shelf {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wanted = self.name.read(cx).value().trim().to_lowercase();
        let rows: Vec<AnyElement> = self
            .stickers
            .iter()
            .enumerate()
            .filter(|(_, (choice, _))| choice.title.to_lowercase().contains(&wanted))
            .map(|(at, (choice, _))| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(div().flex_none().w(px(180.)).child(self.pictures.view(choice)))
                    .child(div().flex_1().min_w_0().truncate().child(readable(choice.title.clone())))
                    .child(
                        Button::new(("sticker-remove", at))
                            .ghost()
                            .label(t("social.remove"))
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, _, cx| this.remove(at, cx))),
                    )
                    .child(
                        Button::new(("sticker-send", at))
                            .primary()
                            .label(t("social.send"))
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, window, cx| this.send(at, window, cx))),
                    )
                    .into_any_element()
            })
            .collect();
        let empty = self.loaded && rows.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .min_h_0()
            .child(labelled("social.search_name", &self.name))
            .child(labelled("social.image_link", &self.link))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("sticker-refresh")
                            .label(t("social.search_refresh"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
                    )
                    .child(
                        Button::new("sticker-add")
                            .label(t("social.add"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.add(cx))),
                    ),
            )
            .children(problem(&self.error, true))
            .child(
                div()
                    .id("stickers")
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .when(empty, |list| {
                        list.child(div().text_color(rgb(style::MUTED)).child(readable(t("social.empty"))))
                    })
                    .children(rows),
            )
    }
}

/// A poll, or a game night (`night`), being written.
struct Create {
    session: Arc<NativeSession>,
    room: String,
    root: Option<String>,
    night: bool,
    title: Entity<InputState>,
    details: Entity<InputState>,
    date: Entity<InputState>,
    multiple: bool,
    error: SharedString,
    busy: bool,
    /// The same card posted again carries the same id.
    attempts: HashMap<String, String>,
}

fn create(target: Target, night: bool, window: &mut Window, cx: &mut App) {
    let Some(session) = target.native().cloned() else { return };
    let tomorrow = (chrono::Local::now() + chrono::Duration::days(1)).format("%Y-%m-%d 20:00").to_string();
    let view = cx.new(|cx| Create {
        session,
        room: target.room().to_owned(),
        root: target.root().map(str::to_owned),
        night,
        title: cx.new(|cx| InputState::new(window, cx)),
        details: cx.new(|cx| InputState::new(window, cx)),
        date: cx.new(|cx| InputState::new(window, cx).default_value(if night { tomorrow } else { String::new() })),
        multiple: false,
        error: SharedString::default(),
        busy: false,
        attempts: HashMap::new(),
    });
    let (form, title, details, date) = {
        let view = view.read(cx);
        (view.form(), view.title.clone(), view.details.clone(), view.date.clone())
    };
    kept::keep(&form, "title", &title, window, cx);
    kept::keep(&form, "details", &details, window, cx);
    kept::keep(&form, "date", &date, window, cx);
    ui::dialog(t(if night { "social.game" } else { "social.poll" }), 520., view, window, cx);
    title.update(cx, |title, cx| title.focus(window, cx));
}

/// A date typed as `YYYY-MM-DD HH:MM`, my time: None when it is none, an
/// empty one standing for "no date".
fn typed_date(text: &str) -> Option<Option<String>> {
    if text.trim().is_empty() {
        return Some(None);
    }
    let naive = chrono::NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M").ok()?;
    Some(Some(chrono::Local.from_local_datetime(&naive).earliest()?.to_rfc3339()))
}

/// The options of a poll, typed on one line between bars.
fn options(text: &str) -> Vec<String> {
    text.split('|').map(|option| option.trim().to_owned()).filter(|option| !option.is_empty()).collect()
}

impl Create {
    /// What `kept` knows it by.
    fn form(&self) -> String {
        format!("social {} {} {}", self.night, self.room, self.root.as_deref().unwrap_or_default())
    }

    fn post(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (title, details) = (self.title.read(cx).value().trim().to_owned(), self.details.read(cx).value());
        let date = typed_date(&self.date.read(cx).value()).filter(|date| date.is_some() || !self.night);
        let Some(date) = date else {
            self.error = t("social.check_the_date_and_time").into();
            return cx.notify();
        };
        let reply_to = self.root.clone();
        let card = |operation_id: String| {
            if self.night {
                CreateSocial::GameNight {
                    operation_id,
                    title: title.clone(),
                    starts_at: date.clone().unwrap_or_default(),
                    description: details.to_string(),
                    reply_to: reply_to.clone(),
                }
            } else {
                CreateSocial::Poll {
                    operation_id,
                    question: title.clone(),
                    options: options(&details),
                    multiple: self.multiple,
                    closes_at: date.clone(),
                    reply_to: reply_to.clone(),
                }
            }
        };
        let key = serde_json::to_string(&card(String::new())).unwrap_or_default();
        let id = self.attempts.get(&key).cloned().unwrap_or_else(room_operation_id);
        let card = card(id.clone());
        self.attempts.insert(key, id);
        let (session, room) = (self.session.clone(), self.room.clone());
        self.busy = true;
        cx.notify();
        cx.work_in(window, async move { session.create_social(&room, &card).await }, |this, done, window, cx| {
            this.busy = false;
            match done {
                Ok(()) => {
                    kept::forget(&this.form(), cx);
                    window.close_dialog(cx);
                }
                Err(error) => this.error = error.to_string().into(),
            }
            cx.notify();
        });
    }
}

impl Render for Create {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (details, date) = if self.night {
            ("social.details_more", "social.date_in_your_timezone_yyyy_mm_dd_hh_mm")
        } else {
            ("social.options_separated_by", "social.optional_closing_time_yyyy_mm_dd_hh_mm")
        };
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(labelled("social.title_question", &self.title))
            .child(labelled(details, &self.details))
            .child(labelled(date, &self.date))
            .when(!self.night, |form| {
                form.child(
                    Checkbox::new("poll-multiple").label(t("social.multiple_choices")).checked(self.multiple).on_click(
                        cx.listener(|this, checked: &bool, _, cx| {
                            this.multiple = *checked;
                            cx.notify();
                        }),
                    ),
                )
            })
            .children(problem(&self.error, true))
            .child(
                div().flex().justify_end().child(
                    ui::busy(Button::new("social-post").primary().label(t("social.post")), self.busy)
                        .on_click(cx.listener(|this, _, window, cx| this.post(window, cx))),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_closing_date_may_be_left_out_but_not_misspelt() {
        assert_eq!(typed_date("  "), Some(None));
        assert!(typed_date("2027-02-30 20:00").is_none());
        assert!(typed_date("tomorrow").is_none());
        let typed = typed_date(" 2027-01-12 20:00 ").flatten().unwrap();
        assert!(typed.starts_with("2027-01-12T20:00:00"));
    }

    #[test]
    fn a_poll_s_options_are_cut_at_the_bars() {
        assert_eq!(options("Chess | Go||  "), ["Chess", "Go"]);
    }
}
