//! What a message carries beside its text, as cards: quoted messages, files,
//! audio and video, link previews, video links, X posts and calls.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::content::{self, CardAttachment, FileAttachment, FileKind, LinkPreview, Quote, VideoLink, XPost};
use rv_core::markdown::{self, Block};
use rv_core::media::ImageAttachment;
use rv_core::native::social;
use rv_core::native::workflows::{self, WorkflowForm};
use rv_core::provider::Chat;
use rv_core::store::MessageRow;
use rv_core::x_syndication;
use rv_desktop::i18n::{call_ongoing, call_summary, t, tn};

use crate::assets::icon;
use crate::card_actions::CardActions;
use crate::files::{self, FileCard};
use crate::markdown_view::{self, BODY, Look};
use crate::media::{self, Provider};
use crate::pictures::{self, Pictures, remote, room};
use crate::player::VideoLinkCard;
use crate::rich::{self, Body, Rich};
use crate::rows::{self, RowCx, RowEvent, note, short_time};
use crate::style::{self, fs, readable};
use crate::ui::{Pressable, action_button, icon_button, tip};
use crate::video::VideoCard;
use crate::{links, social_card, viewer, widgets, workflow_forms};

/// Links of each kind shown under a message.
const LINKS: usize = 3;

/// The words of a card: a little smaller and paler than a message's.
const WORDS: Look = Look { size: 13., line: 18., color: 0xBDB7D6, ..BODY };
const CARD_TITLE: Look = Look { size: 14., line: 19., weight: style::BLACK, ..BODY };

/// A message quoted, its words ready to draw.
struct Quoted {
    quote: Quote,
    bodies: Vec<Body>,
    nested: Vec<Quoted>,
    /// The message to go to (Teams).
    jump: Option<String>,
}

/// A bot's or an integration's card, its words ready to draw.
struct Card {
    card: CardAttachment,
    pretext: Vec<Body>,
    title: Vec<Body>,
    text: Vec<Body>,
    fields: Vec<Vec<Body>>,
}

/// What a message's attachments and links say, read once per version of its row.
#[derive(Default)]
pub struct Parsed {
    above: Vec<Quoted>,
    below: Vec<Quoted>,
    pictures: Option<Pictures>,
    files: Vec<(FileAttachment, Option<Rc<Rich>>)>,
    cards: Vec<Card>,
    videos: Vec<VideoLink>,
    posts: Vec<XPost>,
    /// X itself may be asked what a post says.
    ask_x: bool,
    links: Vec<LinkPreview>,
    social: Option<social::SocialCard>,
    form: Option<WorkflowForm>,
    titled: bool,
}

impl Parsed {
    pub fn of(row: &MessageRow, chat: Option<&Chat>) -> Self {
        let Some(chat) = chat else { return Parsed::default() };
        let attachments = row.attachments.as_deref();
        let (text, urls) = (row.text.as_deref().unwrap_or_default(), row.urls.as_deref());
        let (below, above) = content::quotes(attachments).into_iter().partition::<Vec<_>, _>(|quote| quote.below);
        let quoted = |quotes: Vec<Quote>| quotes.into_iter().map(|quote| Quoted::of(quote, row, chat)).collect();
        let native = matches!(chat, Chat::Native(_));
        let form = native.then(|| workflows::row_form(row)).flatten();
        let plain = |text: &String| Rc::new(Rich::plain(text.clone()));
        Parsed {
            above: quoted(above),
            below: quoted(below),
            pictures: Some(Pictures::of(attachments, matches!(chat, Chat::Legacy(_)))),
            files: content::files(attachments)
                .into_iter()
                .map(|file| {
                    let words = file.description.as_ref().map(plain);
                    (file, words)
                })
                .collect(),
            cards: match chat {
                Chat::WhatsApp(_) => Vec::new(),
                _ => content::cards(attachments).into_iter().map(|card| Card::of(card, chat)).collect(),
            },
            videos: content::video_links(text, urls, LINKS),
            posts: content::x_posts(text, urls, LINKS),
            // Never about a link in an encrypted message: the server never saw it.
            ask_x: chat.legacy().is_some_and(|session| x_syndication::applies(&session.info))
                && row.system_type.as_deref() != Some("e2e"),
            links: content::link_previews(urls, LINKS),
            social: native.then(|| social::parse_attachment(attachments)).flatten(),
            titled: form.as_ref().is_some_and(|form| workflows::text_is_form_title(row.text.as_deref(), form)),
            form,
        }
    }

    /// The text is already in a card: a GIF's, a poll's, a form step's title.
    pub fn replaces_text(&self) -> bool {
        self.titled || self.social.is_some()
    }

    /// The texts drawn over the message's own, in order.
    pub fn texts_above(&self) -> Vec<Rc<Rich>> {
        self.above.iter().flat_map(Quoted::texts).collect()
    }

    /// The texts drawn under it.
    pub fn texts_below(&self) -> Vec<Rc<Rich>> {
        let mut out: Vec<Rc<Rich>> = self.below.iter().flat_map(Quoted::texts).collect();
        out.extend(self.pictures.iter().flat_map(Pictures::texts));
        out.extend(self.files.iter().filter_map(|(_, words)| words.clone()));
        out.extend(self.cards.iter().flat_map(Card::texts));
        out
    }
}

impl Quoted {
    fn of(mut quote: Quote, row: &MessageRow, chat: &Chat) -> Self {
        let teams = chat.legacy().filter(|session| session.info.teams.is_some() && !quote.below);
        let jump = teams.and_then(|_| rv_core::teams::translate::quoted_message_id(&row.rid, &quote.link));
        if let (Some(session), Some(id)) = (teams, &jump)
            && let Some(original) = session.store.messages_by_id(std::slice::from_ref(id)).pop()
            && let Some(text) = original.text.filter(|text| !text.is_empty())
        {
            quote.text = text;
        }
        Self::read(quote, jump, chat)
    }

    fn read(mut quote: Quote, jump: Option<String>, chat: &Chat) -> Self {
        let words = !quote.unavailable && !quote.text.trim().is_empty();
        let bodies =
            if words { rows::rendered(Some(chat), quote.md.as_deref(), Some(&quote.text)) } else { Vec::new() };
        let nested = std::mem::take(&mut quote.quotes);
        let nested = nested.into_iter().filter(|_| !quote.unavailable);
        Quoted { nested: nested.map(|quote| Self::read(quote, None, chat)).collect(), bodies, jump, quote }
    }

    fn texts(&self) -> Vec<Rc<Rich>> {
        let mut out: Vec<Rc<Rich>> = self.nested.iter().flat_map(Quoted::texts).collect();
        out.extend(markdown_view::texts(&self.bodies));
        out
    }

    fn draw(&self, at: usize, depth: usize, cx_: &RowCx, window: &mut Window, cx: &mut App) -> AnyElement {
        let card = div()
            .id(("quote", at))
            .my(px(3.))
            .border_l(px(3.))
            .border_color(rgb(style::VIOLET))
            .rounded_tl(px(4.))
            .rounded_bl(px(4.))
            .rounded_tr(px(10.))
            .rounded_br(px(10.))
            .bg(rgb(if depth == 0 { style::CARD } else { style::RAISED }))
            .px(px(10.))
            .py(px(6.))
            .flex()
            .flex_col()
            .gap(px(3.))
            .text_size(fs(14.))
            .line_height(fs(20.))
            .text_color(rgb(style::TEXT));
        if self.quote.unavailable {
            return card.child(readable(t("quote.unavailable"))).into_any_element();
        }
        let nested: Vec<AnyElement> =
            self.nested.iter().enumerate().map(|(at, nested)| nested.draw(at, depth + 1, cx_, window, cx)).collect();
        let bodies = cx_.texts.bodies(&self.bodies, BODY, window, cx);
        let images = quoted_images(&self.quote.images, cx_, window, cx);
        let files = self.quote.files.iter().enumerate().map(|(at, file)| {
            let symbol = match file.kind {
                FileKind::Audio | FileKind::Video => files::symbol(file.kind),
                _ => IconName::Paperclip,
            };
            div()
                .id(("file", at))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(icon(symbol).size(px(16.)))
                .child(div().min_w_0().truncate().text_ellipsis_middle().child(readable(file.title.clone())))
        });
        card.children(self.quote.author.clone().map(|author| {
            div()
                .text_size(fs(12.5))
                .line_height(fs(17.))
                .font_weight(style::BLACK)
                .text_color(rgb(style::VIOLET))
                .child(readable(author))
        }))
        .children(nested)
        .children(bodies)
        .children(images)
        .children(files)
        .when_some(self.jump.clone(), |card, id| {
            let emit = cx_.emit.clone();
            card.pressable(Role::Button)
                .aria_label(self.quote.author.clone().unwrap_or_default())
                .cursor_pointer()
                .hover(|card| card.bg(rgb(style::RAISED)))
                .on_click(move |_, _, cx| emit.send(RowEvent::JumpTo(id.clone()), cx))
        })
        .into_any_element()
    }
}

fn quoted_images(images: &[ImageAttachment], cx_: &RowCx, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let Some(provider) = cx_.chat.as_ref().map(widgets::provider) else { return Vec::new() };
    images.iter().map(|image| pictures::picture(&provider, image, window, cx)).collect()
}

/// `blocks` with their lines leading to `link`, unless they have links of their own.
fn linked(mut blocks: Vec<Block>, link: &str) -> Vec<Block> {
    for block in &mut blocks {
        if let Block::Paragraph(markup) = block
            && !markup.contains("<a ")
        {
            *markup = format!("<a href=\"{}\">{markup}</a>", markdown::escape(link).replace('"', "&quot;"));
        }
    }
    blocks
}

impl Card {
    fn of(card: CardAttachment, chat: &Chat) -> Self {
        let read = |text: Option<&String>| match text {
            Some(text) => rows::rendered(Some(chat), None, Some(text)),
            None => Vec::new(),
        };
        let title = match (&card.title, &card.link) {
            (Some(title), Some(link)) => {
                let blocks = linked(rows::blocks(Some(chat), None, Some(title)), link);
                rich::bodies(&blocks, &|code| markdown_view::Texts::knows(Some(chat), code))
            }
            (title, _) => read(title.as_ref()),
        };
        Card {
            pretext: read(card.pretext.as_ref()),
            title,
            text: read(card.text.as_ref()),
            fields: card.fields.iter().map(|(_, value, _)| read(Some(value))).collect(),
            card,
        }
    }

    fn texts(&self) -> Vec<Rc<Rich>> {
        let parts = [&self.pretext, &self.title, &self.text].into_iter().chain(&self.fields);
        parts.flat_map(|bodies| markdown_view::texts(bodies)).collect()
    }

    fn draw(&self, at: usize, provider: &Provider, cx_: &RowCx, window: &mut Window, cx: &mut App) -> AnyElement {
        let pretext = cx_.texts.bodies(&self.pretext, WORDS, window, cx);
        let title = cx_.texts.bodies(&self.title, CARD_TITLE, window, cx);
        let text = cx_.texts.bodies(&self.text, WORDS, window, cx);
        let mut fields = div().flex().flex_col().gap(px(4.));
        for line in lines(&self.card.fields.iter().map(|(_, _, short)| *short).collect::<Vec<_>>()) {
            let cells: Vec<AnyElement> = line
                .map(|at| {
                    let (name, value, _) = &self.card.fields[at];
                    let words = cx_.texts.bodies(&self.fields[at], WORDS, window, cx);
                    div()
                        .id(("field", at))
                        .flex_auto()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(fs(12.))
                                .line_height(fs(17.))
                                .font_weight(style::BOLD)
                                .text_color(rgb(style::MUTED))
                                .child(readable(name.clone())),
                        )
                        .child(div().truncate().children(words))
                        .tooltip(tip(value.clone()))
                        .into_any_element()
                })
                .collect();
            fields = fields.child(div().flex().gap(px(16.)).children(cells));
        }
        let picture = self.card.icon.as_deref().map(|url| {
            let picture = media::image(provider, url, window, cx);
            div().flex_none().size(px(32.)).children(picture.map(|p| img(p).size(px(32.)).rounded(px(6.))))
        });
        let actions = (!self.card.actions.is_empty()).then(|| {
            let (post, emit, actions) = (cx_.id.to_string(), cx_.emit.clone(), self.card.actions.clone());
            let view = cx_.kept.get(&cx_.id, format!("actions:{at}"), cx, |_| CardActions::new(post, emit, actions));
            view.update(cx, |view, _| view.set(&self.card.actions));
            view
        });
        let head = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(3.))
            .children(self.card.author.clone().map(site))
            .children(title);
        let edge = self.card.color.as_deref().and_then(color).unwrap_or(rgb(0x5C5680));
        let card = link_card()
            .id(("card", at))
            .relative()
            .overflow_hidden()
            .pl(px(15.))
            .child(div().absolute().left_0().top_0().bottom_0().w(px(4.)).bg(edge))
            .child(div().flex().gap(px(8.)).children(picture).child(head))
            .children(text)
            .when(!self.card.fields.is_empty(), |card| card.child(fields))
            .children(actions);
        if pretext.is_empty() {
            return card.into_any_element();
        }
        div().flex().flex_col().gap(px(4.)).children(pretext).child(card).into_any_element()
    }
}

/// Fields by line: two short ones side by side, a long one alone.
fn lines(short: &[bool]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < short.len() {
        let end = if short[at] && short.get(at + 1) == Some(&true) { at + 2 } else { at + 1 };
        out.push(at..end);
        at = end;
    }
    out
}

/// A card's colour as integrations write it: `#rgb`, `#rrggbb` or a common name.
fn color(text: &str) -> Option<Rgba> {
    let text = text.trim().to_lowercase();
    let named = match text.as_str() {
        "red" => 0xFF0000,
        "green" => 0x008000,
        "blue" => 0x0000FF,
        "yellow" => 0xFFFF00,
        "orange" => 0xFFA500,
        "purple" => 0x800080,
        "pink" => 0xFFC0CB,
        "gray" | "grey" => 0x808080,
        "black" => 0x000000,
        "white" => 0xFFFFFF,
        _ => return Rgba::try_from(text.as_str()).ok(),
    };
    Some(rgb(named))
}

/// What a link's card stands in.
pub fn link_card() -> Div {
    div()
        .self_start()
        .max_w(px(340.))
        .mt(px(4.))
        .px(px(12.))
        .py(px(10.))
        .flex()
        .flex_col()
        .gap(px(3.))
        .rounded(px(12.))
        .border_1()
        .border_color(rgb(style::BORDER))
        .bg(rgb(style::CARD))
}

fn site(text: impl Into<SharedString>) -> Div {
    div().text_size(fs(12.)).line_height(fs(17.)).text_color(rgb(style::MUTED)).child(readable(text.into()))
}

fn link_title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(fs(14.))
        .line_height(fs(19.))
        .font_weight(style::BLACK)
        .text_color(rgb(style::TEXT))
        .child(readable(text.into()))
}

fn link_words(text: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div().text_size(fs(size)).line_height(fs(size * 1.4)).text_color(rgb(color)).child(readable(text.into()))
}

/// A link the server fetched: a picture shown as such, or a card with the
/// page's title, description and picture.
fn link_preview(
    at: usize,
    preview: &LinkPreview,
    provider: &Provider,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    match preview {
        LinkPreview::Image { url } => {
            let (url, provider) = (url.clone(), provider.clone());
            remote(&provider, &url, 280., 180., window, cx)
                .mt(px(4.))
                .pressable(Role::Link)
                .aria_label(t("message.image"))
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    if url.starts_with("rv-preview:") {
                        let picture = pictures::alone(url.clone());
                        viewer::open(provider.clone(), vec![picture], 0, window, cx);
                    } else {
                        links::open_uri(&url, cx);
                    }
                })
                .into_any_element()
        }
        LinkPreview::Card { url, title, description, image, site: name } => {
            let picture = image.as_deref().map(|image| remote(provider, image, 300., 160., window, cx).mt(px(4.)));
            let to = url.clone();
            link_card()
                .id(("link", at))
                .pressable(Role::Link)
                .aria_label(title.clone().unwrap_or_else(|| url.clone()))
                .cursor_pointer()
                .children(name.clone().map(site))
                .children(title.clone().map(link_title))
                .children(description.clone().map(|words| link_words(words, 13., 0xBDB7D6).line_clamp(3)))
                .children(picture)
                .tooltip(tip(url.clone()))
                .on_click(move |_, _, cx| links::open_uri(&to, cx))
                .into_any_element()
        }
    }
}

/// The posts X was asked about, so that none is asked twice at once.
#[derive(Default)]
struct Asked(HashSet<String>);

impl Global for Asked {}

/// A post on a Rocket.Chat account, whose server gets nothing from X: when it
/// has no text, X itself is asked and the row drawn again once it answers.
fn completed(post: &XPost, cx_: &RowCx, cx: &mut App) -> XPost {
    let mut post = post.clone();
    if post.text.is_some() {
        return post;
    }
    match x_syndication::cached(&post.id) {
        Some(Some(details)) => details.apply(&mut post),
        Some(None) => {}
        None if cx.default_global::<Asked>().0.insert(post.id.clone()) => {
            let (id, emit, row) = (post.id.clone(), cx_.emit.clone(), cx_.id.clone());
            cx.spawn(async move |cx| {
                let asked = id.clone();
                rv_desktop::on_tokio(async move { x_syndication::fetch(&asked).await }).await;
                cx.update(|cx| {
                    cx.default_global::<Asked>().0.remove(&id);
                    emit.resized(&row, cx);
                });
            })
            .detach();
        }
        None => {}
    }
    post
}

/// An X post: the author's photo, name and handle, the text, and its picture
/// or video's first image, as far as the server described it. The card opens
/// the post in the browser; nothing is asked of X but the images.
fn x_post(at: usize, post: &XPost, provider: &Provider, window: &mut Window, cx: &mut App) -> AnyElement {
    let handle = post.handle.as_ref().map(|handle| format!("@{handle}"));
    let name = post.name.clone().or_else(|| handle.clone()).unwrap_or_else(|| t("xpost.post").to_owned());
    let photo = match &post.avatar {
        Some(url) => remote(provider, url, 36., 36., window, cx),
        None => {
            let from = post.name.as_deref().or(post.handle.as_deref()).unwrap_or("X").trim();
            room("photo", 36., 36.).bg(rgb(0x0D0B1A)).font_weight(style::BLACK).text_color(rgb(0xBDB7D6)).child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(readable(widgets::initial(from))),
            )
        }
    };
    let picture = post.media.as_deref().map(|url| {
        remote(provider, url, 300., 169., window, cx).when(post.video, |frame| {
            frame.child(
                div().absolute().inset_0().flex().items_center().justify_center().child(widgets::play_badge(48.)),
            )
        })
    });
    let words = match &post.text {
        Some(text) => link_words(text.clone(), 13.5, style::TEXT).line_clamp(8),
        None => link_words(t("xpost.open_on_x"), 13., 0xBDB7D6),
    };
    let url = post.url.clone();
    link_card()
        .id(("x-post", at))
        .min_w(px(260.))
        .gap(px(6.))
        .pressable(Role::Link)
        .aria_label(name.clone())
        .cursor_pointer()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_none().size(px(36.)).rounded_full().overflow_hidden().child(photo))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(link_title(name).truncate())
                        .children(handle.filter(|_| post.name.is_some()).map(site)),
                )
                .child(
                    div()
                        .self_start()
                        .text_size(fs(16.))
                        .font_weight(style::BLACK)
                        .text_color(rgb(style::TEXT))
                        .child(readable("X")),
                ),
        )
        .child(words)
        .children(picture)
        .tooltip(tip(post.url.clone()))
        .on_click(move |_, _, cx| links::open_uri(&url, cx))
        .into_any_element()
}

/// The messages it quotes.
pub fn above(_: &MessageRow, parsed: &Parsed, cx_: &RowCx, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    parsed.above.iter().enumerate().map(|(at, quote)| quote.draw(at, 0, cx_, window, cx)).collect()
}

/// Everything else, under its text.
pub fn below(row: &MessageRow, parsed: &Parsed, cx_: &RowCx, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let Some(chat) = &cx_.chat else { return Vec::new() };
    let provider = widgets::provider(chat);
    let mut out: Vec<AnyElement> = Vec::new();
    for (at, quote) in parsed.below.iter().enumerate() {
        out.push(quote.draw(parsed.above.len() + at, 0, cx_, window, cx));
    }
    if let (Chat::Native(session), Some(card)) = (chat, &parsed.social) {
        out.push(social_card::draw(session, row, card, cx_, cx));
    }
    if let Some(pictures) = &parsed.pictures {
        out.extend(pictures.draw(&provider, cx_, window, cx));
    }
    for (file, words) in &parsed.files {
        out.push(file_card(file, words.as_ref(), &provider, cx_, window, cx));
    }
    for (at, card) in parsed.cards.iter().enumerate() {
        out.push(card.draw(at, &provider, cx_, window, cx));
    }
    for video in &parsed.videos {
        let (from, shown) = (provider.clone(), video.clone());
        let card = cx_.kept.get(&cx_.id, format!("video:{}", video.url), cx, |_| VideoLinkCard::new(Some(from), shown));
        out.push(div().self_start().max_w_full().child(card).into_any_element());
    }
    for (at, post) in parsed.posts.iter().enumerate() {
        let post = if parsed.ask_x { completed(post, cx_, cx) } else { post.clone() };
        out.push(x_post(at, &post, &provider, window, cx));
    }
    for (at, preview) in parsed.links.iter().enumerate() {
        out.push(link_preview(at, preview, &provider, window, cx));
    }
    if let (Chat::Native(session), Some(form)) = (chat, &parsed.form) {
        out.push(workflow_forms::card(session, row, form, &cx_.me));
    }
    out.extend(call(row, chat, cx_));
    out
}

fn file_card(
    file: &FileAttachment,
    words: Option<&Rc<Rich>>,
    provider: &Provider,
    cx_: &RowCx,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (from, shown, key) = (provider.clone(), file.clone(), format!("file:{}", file.url));
    let words = words.map(|words| cx_.texts.text(words, BODY, window, cx));
    if file.kind == FileKind::Video {
        let card = cx_.kept.get(&cx_.id, key, cx, |cx| VideoCard::new(from, shown, window, cx));
        return div().flex().flex_col().gap(px(6.)).child(card).children(words).into_any_element();
    }
    let card = cx_.kept.get(&cx_.id, key, cx, |cx| FileCard::new(from, shown, cx));
    link_card().self_stretch().max_w_full().gap(px(6.)).child(card).children(words).into_any_element()
}

fn call_card(id: &'static str) -> Stateful<Div> {
    link_card().id(id).max_w_full().flex_row().items_center().gap(px(12.))
}

fn call_title(words: impl Into<SharedString>, color: u32) -> Div {
    div()
        .min_w_0()
        .text_size(fs(14.))
        .line_height(fs(19.))
        .font_weight(style::BLACK)
        .text_color(rgb(color))
        .child(readable(words.into()))
}

/// A discussion born in the room (`discussion-created`): "Discussion", its
/// name when it has one, how many messages and when the last one came, Open.
pub fn discussion(row: &MessageRow, rid: &str, cx_: &RowCx, _: &mut Window, _: &mut App) -> AnyElement {
    let kind = match row.author.as_deref().filter(|author| !author.is_empty()) {
        Some(author) => format!("{} · {author}", t("discussion.kind")),
        None => t("discussion.kind").to_owned(),
    };
    let mut summary = tn("discussion.messages", row.discussion_count);
    if let Some(last) = row.discussion_last {
        summary = format!("{summary} · {}", short_time(last));
    }
    let name = row.text.as_deref().map(str::trim).filter(|name| !name.is_empty());
    let (emit, rid) = (cx_.emit.clone(), rid.to_owned());
    call_card("discussion")
        .child(
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(icon(IconName::MessageSquarePlus).size(px(14.)).text_color(rgb(style::MUTED)))
                        .child(note(kind)),
                )
                .children(name.map(|name| call_title(name.to_owned(), style::TITLE)))
                .child(note(summary)),
        )
        .child(
            action_button("open", t("discussion.open"))
                .on_click(move |_, _, cx| emit.send(RowEvent::OpenDiscussion(rid.clone()), cx)),
        )
        .into_any_element()
}

/// The row of a call: a meeting to join, or a Vibez call's outcome.
fn call(row: &MessageRow, chat: &Chat, cx_: &RowCx) -> Option<AnyElement> {
    let kind = row.system_type.as_deref().filter(|_| rows::is_call(row))?;
    let param = row.text.as_deref().unwrap_or_default();
    if let Chat::Native(session) = chat {
        return Some(voice_call(kind, param, session.voice_supported(), cx_));
    }
    if kind == "videoconf-ended" {
        return Some(voice_call(kind, param, false, cx_));
    }
    let join = row.call_id.clone().map(|id| {
        let (emit, asking, about) = (cx_.emit.clone(), cx_.emit.clone(), id.clone());
        [
            action_button("join", t("message.join"))
                .on_click(move |_, _, cx| emit.send(RowEvent::JoinCall(id.clone()), cx))
                .into_any_element(),
            icon_button("info", IconName::Info, t("call.info"))
                .on_click(move |_, _, cx| asking.send(RowEvent::CallInfo(about.clone()), cx))
                .into_any_element(),
        ]
    });
    let title = call_title(t("message.call"), style::TITLE);
    let card = call_card("call").child(icon(IconName::Video).size(px(16.)).text_color(rgb(style::TITLE))).child(title);
    Some(card.children(join.into_iter().flatten()).into_any_element())
}

/// What a call row offers: nothing, to join a call still going, or to call
/// back. A row without an outcome (`rv-call`, or an older `videoconf`) has
/// nothing to join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Offer {
    Nothing,
    Join,
    CallBack,
}

fn offer(kind: &str, param: &str, joinable: bool) -> Offer {
    if !joinable || !kind.starts_with("rv-call-") {
        Offer::Nothing
    } else if call_ongoing(kind, param) {
        Offer::Join
    } else {
        Offer::CallBack
    }
}

/// A Vibez direct call's row (`rv-call-<state>`): its outcome and, once over,
/// how long it lasted. `joinable`: this installation carries voice.
fn voice_call(kind: &str, param: &str, joinable: bool, cx_: &RowCx) -> AnyElement {
    let summary = call_summary(kind, param).unwrap_or_else(|| t("voice_session.call").to_owned());
    let color = if kind == "rv-call-missed" { style::DANGER } else { style::TITLE };
    let offer = offer(kind, param, joinable);
    let emit = cx_.emit.clone();
    call_card("call")
        .child(call_title(summary, color))
        .when(offer != Offer::Nothing, |card| {
            let words = t(if offer == Offer::Join { "message.join" } else { "voice_call.back" });
            card.child(action_button("answer", words).on_click(move |_, _, cx| {
                emit.send(RowEvent::VoiceCall { ring: offer == Offer::CallBack }, cx);
            }))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn short_fields_go_two_by_line() {
        assert_eq!(lines(&[true, true, true, false, true]), [0..2, 2..3, 3..4, 4..5]);
        assert!(lines(&[]).is_empty());
    }

    #[test]
    fn a_card_takes_the_colour_its_integration_wrote() {
        assert_eq!(color("#FF6B81"), Some(rgb(0xFF6B81)));
        assert_eq!(color(" Red "), Some(rgb(0xFF0000)));
        assert_eq!(color("good"), None);
    }

    #[test]
    fn a_title_leads_to_its_link_unless_it_has_one() {
        let lines = |markup: &str| linked(vec![Block::Paragraph(markup.into())], "https://a.example/?q=\"&b");
        assert_eq!(
            lines("Build"),
            [Block::Paragraph("<a href=\"https://a.example/?q=&quot;&amp;b\">Build</a>".into())]
        );
        let own = "<a href=\"https://b.example\">B</a>";
        assert_eq!(lines(own), [Block::Paragraph(own.into())]);
    }

    #[test]
    fn a_call_is_joined_or_called_back_only_with_an_outcome_and_voice() {
        assert_eq!(offer("rv-call-answered", "754", true), Offer::CallBack);
        assert_eq!(offer("rv-call-ringing", "", true), Offer::Join);
        assert_eq!(offer("rv-call-missed", "", false), Offer::Nothing);
        assert_eq!(offer("rv-call", "", true), Offer::Nothing);
    }
}
