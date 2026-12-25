//! The administration's Custom emoji category: the server's emoji, each with
//! its image, name and aliases and a delete button, and "Add" opening a form
//! (name, aliases, image file). rv-core's `Admin` does the work for both
//! providers and refreshes the session's index, so pickers follow at once.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::InputState;
use gpui_kit::*;
use rv_core::admin::{Admin, AdminEmoji, AdminError, EMOJI_BYTES};
use rv_desktop::i18n::{t, tf};

use crate::admin::{chat_of, error_text};
use crate::assets::icon;
use crate::form::{self, ButtonRow, Group, Host, PageId, Row, TextRow};
use crate::ui::{Tasks, confirm, icon_button, toast};

const SIDE: f32 = 32.;

struct Emojis {
    admin: Admin,
    host: Host,
    /// None until the server answered.
    list: Option<Result<Vec<AdminEmoji>, AdminError>>,
}

pub fn page(admin: Admin, host: &Host, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut page = Emojis { admin, host: host.clone(), list: None };
        page.load(cx);
        page
    })
    .into()
}

impl Emojis {
    fn load(&mut self, cx: &mut Context<Self>) {
        let admin = self.admin.clone();
        cx.work(async move { admin.emojis().await }, |this, list, cx| {
            this.list = Some(list);
            cx.notify();
        });
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = cx.weak_entity();
        let form = cx.new(|cx| Form::new(self.admin.clone(), self.host.clone(), list, window, cx));
        let id = self.host.push(t("admin.emoji_add"), form.clone(), cx);
        form.update(cx, |form, _| form.page = Some(id));
    }

    fn delete(&self, emoji: &AdminEmoji, window: &mut Window, cx: &mut Context<Self>) {
        let emoji = emoji.clone();
        let body = tf("admin.emoji_delete_body", &[("name", &emoji.name)]);
        let run = form::act(cx, move |this: &mut Self, window, cx| {
            let (admin, emoji) = (this.admin.clone(), emoji.clone());
            cx.work_in(window, async move { admin.delete_emoji(&emoji).await }, |this, answer, window, cx| {
                toast(answer.as_ref().map_or_else(error_text, |()| t("admin.emoji_deleted")), window, cx);
                this.load(cx);
            });
        });
        confirm(t("admin.emoji_delete_title"), body, t("admin.emoji_delete"), true, run, window, cx);
    }

    fn row(&self, at: usize, emoji: &AdminEmoji, window: &Window, cx: &mut Context<Self>) -> Row {
        let aliases: Vec<String> = emoji.aliases.iter().map(|alias| format!(":{alias}:")).collect();
        let mut row = Row::new(("emoji", at), format!(":{}:", emoji.name)).subtitle(aliases.join(" "));
        let picture = crate::markdown_view::server_emoji(Some(&chat_of(&self.admin)), &emoji.name, window, cx);
        if let Some(picture) = picture {
            row = row.prefix(img(picture).flex_none().size(px(SIDE)).object_fit(ObjectFit::Contain));
        }
        let gone = emoji.clone();
        row.suffix(
            icon_button("delete", IconName::Trash, t("admin.emoji_delete"))
                .danger()
                .ghost()
                .on_click(cx.listener(move |this, _, window, cx| this.delete(&gone, window, cx))),
        )
    }
}

impl Render for Emojis {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let add = icon_button("add", IconName::Plus, t("admin.emoji_add"))
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        let group = Group::titled(t("admin.cat.emoji")).description(t("admin.emoji_hint")).suffix(add);
        let list = self.list.take();
        let group = match &list {
            None => group,
            Some(Err(error)) => group.child(Row::new("error", error_text(error))),
            Some(Ok(list)) if list.is_empty() => group.child(Row::new("empty", t("admin.emoji_empty"))),
            Some(Ok(list)) => {
                let rows: Vec<Row> =
                    list.iter().enumerate().map(|(at, emoji)| self.row(at, emoji, window, cx)).collect();
                group.children(rows)
            }
        };
        self.list = list;
        form::page().child(group)
    }
}

/// The creation form, pushed over the list; it leaves once added.
struct Form {
    admin: Admin,
    host: Host,
    list: WeakEntity<Emojis>,
    page: Option<PageId>,
    name: Entity<InputState>,
    aliases: Entity<InputState>,
    file: Option<PathBuf>,
    preview: Option<Arc<RenderImage>>,
    busy: bool,
}

impl Form {
    fn new(admin: Admin, host: Host, list: WeakEntity<Emojis>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        let aliases = cx.new(|cx| InputState::new(window, cx));
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        Form { admin, host, list, page: None, name, aliases, file: None, preview: None, busy: false }
    }

    fn choose(&mut self, window: &Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        self.host.pick_file(
            t("admin.emoji_choose"),
            move |path, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.file = Some(path.clone());
                    this.preview = None;
                    cx.notify();
                    let read = async move {
                        let shown = path.clone();
                        let picture = tokio::task::spawn_blocking(move || {
                            let bytes = std::fs::read(shown).ok()?;
                            crate::media::decode(&bytes, 128)
                        });
                        (path, picture.await.ok().flatten())
                    };
                    cx.work_in(window, read, |this, (path, picture), _, cx| {
                        if this.file.as_ref() == Some(&path) {
                            this.preview = picture;
                            cx.notify();
                        }
                    });
                });
            },
            window,
            cx,
        );
    }

    fn ready(&self, cx: &App) -> bool {
        !self.busy && self.file.is_some() && !self.name.read(cx).value().trim().is_empty()
    }

    fn submit(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(path) = self.file.clone().filter(|_| self.ready(cx)) else { return };
        self.busy = true;
        cx.notify();
        let (admin, name, aliases) =
            (self.admin.clone(), self.name.read(cx).value().to_string(), self.aliases.read(cx).value().to_string());
        let (this, list, host, page) = (cx.weak_entity(), self.list.clone(), self.host.clone(), self.page);
        self.host.work(
            async move { create(&admin, &name, &aliases, path).await },
            move |answer, window, cx| match answer {
                Ok(()) => {
                    toast(t("admin.emoji_added"), window, cx);
                    if let Some(page) = page {
                        host.pop_if(page, cx);
                    }
                    let _ = list.update(cx, |list, cx| list.load(cx));
                }
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.busy = false;
                        cx.notify();
                    });
                    toast(error_text(&error), window, cx);
                }
            },
            window,
            cx,
        );
    }
}

async fn create(admin: &Admin, name: &str, aliases: &str, path: PathBuf) -> Result<(), AdminError> {
    let size = tokio::fs::metadata(&path).await.map_err(|_| AdminError::new("failed"))?.len();
    if size > EMOJI_BYTES as u64 {
        return Err(AdminError::new("emoji_image_too_large"));
    }
    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let bytes = tokio::fs::read(&path).await.map_err(|_| AdminError::new("failed"))?;
    let mime = image::guess_format(&bytes).map_or("application/octet-stream", |format| format.to_mime_type());
    admin.create_emoji(name, aliases, &file_name, mime, bytes).await
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chosen = self.file.as_ref().and_then(|path| path.file_name()).map(|n| n.to_string_lossy().into_owned());
        let mut image = Row::new("image", t("admin.emoji_image"))
            .subtitle(chosen.unwrap_or_else(|| t("admin.emoji_image_hint").to_owned()))
            .suffix(
                Button::new("choose")
                    .label(t("admin.emoji_choose"))
                    .on_click(cx.listener(|this, _, window, cx| this.choose(window, cx))),
            );
        if self.file.is_some() {
            image = image.prefix(div().flex_none().size(px(SIDE)).flex().items_center().justify_center().child(
                match self.preview.clone() {
                    Some(picture) => img(picture).size(px(SIDE)).object_fit(ObjectFit::Contain).into_any_element(),
                    None => icon(IconName::Image).size(px(20.)).into_any_element(),
                },
            ));
        }
        let submit = form::act(cx, |this: &mut Self, window, cx| this.submit(window, cx));
        form::page()
            .child(
                Group::new()
                    .child(TextRow::new("name", t("admin.emoji_name"), &self.name))
                    .child(TextRow::new("aliases", t("admin.emoji_aliases"), &self.aliases))
                    .child(image),
            )
            .child(
                Group::new()
                    .child(ButtonRow::new("add", t("admin.emoji_add"), submit).suggested().disabled(!self.ready(cx))),
            )
    }
}
