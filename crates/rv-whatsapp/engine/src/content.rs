//! What a WhatsApp message carries for the client, read from its protobuf:
//! text, attachment, quote and link preview. Pure, no client.

use wacore::proto_helpers::MessageExt as _;
use whatsapp_rust::Jid;
use whatsapp_rust::download::MediaType;
use whatsapp_rust::waproto::{codec, whatsapp as wa};

/// A chat the engine accepts: a person (number or LID) or a group, no device.
pub fn valid_chat(value: &str) -> Option<Jid> {
    let jid: Jid = value.parse().ok()?;
    let server = jid.server.as_str();
    let known = matches!(server, "s.whatsapp.net" | "g.us" | "lid");
    (known && !jid.user.is_empty() && jid.device == 0 && jid.agent == 0).then_some(jid)
}

pub fn is_group(jid: &str) -> bool {
    jid.ends_with("@g.us")
}

pub fn text_of(m: &wa::Message) -> &str {
    match m.conversation.as_deref() {
        Some(text) if !text.is_empty() => text,
        _ => m
            .extended_text_message
            .as_option()
            .and_then(|x| x.text.as_deref())
            .unwrap_or_default(),
    }
}

/// A link's preview, made by the sender's app (WhatsApp recipients never
/// fetch the page). `media` holds the extended text when the sender also
/// uploaded a large thumbnail.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    pub url: String,
    pub title: String,
    pub description: String,
    pub thumb: Vec<u8>,
    pub media: Vec<u8>,
}

pub fn link_of(m: &wa::Message) -> Link {
    let Some(x) = m.extended_text_message.as_option() else {
        return Link::default();
    };
    let url = x.matched_text.clone().unwrap_or_default();
    let thumb = x.jpeg_thumbnail.clone().unwrap_or_default();
    let uploaded = x
        .thumbnail_direct_path
        .as_deref()
        .is_some_and(|p| !p.is_empty());
    let title = x.title.clone().unwrap_or_default();
    if url.is_empty() || (title.is_empty() && thumb.is_empty() && !uploaded) {
        return Link::default();
    }
    let url = if url.contains("://") {
        url
    } else {
        format!("https://{url}")
    };
    let media = if uploaded {
        wrapped(build(|x: &mut wa::Message| {
            x.extended_text_message = m.extended_text_message.clone()
        }))
    } else {
        Vec::new()
    };
    Link {
        url,
        title,
        description: x.description.clone().unwrap_or_default(),
        thumb,
        media,
    }
}

/// The attachment of a message: what the timeline shows before any download
/// and the message it is fetched with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attachment {
    pub kind: &'static str,
    pub mime: String,
    pub file_name: String,
    pub size: i64,
    pub width: i64,
    pub height: i64,
    pub seconds: i64,
    pub thumb: Vec<u8>,
    pub media: Vec<u8>,
}

/// A protobuf built field by field (their structs are non-exhaustive).
pub fn build<T: Default>(set: impl FnOnce(&mut T)) -> T {
    let mut value = T::default();
    set(&mut value);
    value
}

fn wrapped(m: wa::Message) -> Vec<u8> {
    codec::message_to_vec(&m)
}

/// Whether a message of this kind has a file to fetch; the other kinds only
/// name what this client cannot draw.
pub fn is_file(kind: &str) -> bool {
    matches!(
        kind,
        "image" | "gif" | "video" | "audio" | "voice" | "document" | "sticker"
    )
}

/// A sticker drawn as vectors: its file is no picture.
fn is_lottie(x: &wa::message::StickerMessage) -> bool {
    x.is_lottie == Some(true) || x.mimetype.as_deref() == Some("application/was")
}

/// The attachment of a message and its caption; none for text and for what
/// `placeholder_of` names.
pub fn attachment_of(m: &wa::Message) -> Option<(Attachment, String)> {
    if let Some(x) = m.image_message.as_option() {
        let media = wrapped(build(|x: &mut wa::Message| {
            x.image_message = m.image_message.clone()
        }));
        let a = Attachment {
            kind: "image",
            mime: x.mimetype.clone().unwrap_or_default(),
            size: x.file_length.unwrap_or_default() as i64,
            width: x.width.unwrap_or_default().into(),
            height: x.height.unwrap_or_default().into(),
            thumb: x.jpeg_thumbnail.clone().unwrap_or_default(),
            media,
            ..Attachment::default()
        };
        return Some((a, x.caption.clone().unwrap_or_default()));
    }
    let video = if m.ptv_message.is_set() {
        &m.ptv_message
    } else {
        &m.video_message
    };
    if let Some(x) = video.as_option() {
        let media = wrapped(build(|x: &mut wa::Message| x.video_message = video.clone()));
        let a = Attachment {
            kind: if x.gif_playback == Some(true) {
                "gif"
            } else {
                "video"
            },
            mime: x.mimetype.clone().unwrap_or_default(),
            size: x.file_length.unwrap_or_default() as i64,
            width: x.width.unwrap_or_default().into(),
            height: x.height.unwrap_or_default().into(),
            seconds: x.seconds.unwrap_or_default().into(),
            thumb: x.jpeg_thumbnail.clone().unwrap_or_default(),
            media,
            ..Attachment::default()
        };
        return Some((a, x.caption.clone().unwrap_or_default()));
    }
    if let Some(x) = m.audio_message.as_option() {
        let media = wrapped(build(|x: &mut wa::Message| {
            x.audio_message = m.audio_message.clone()
        }));
        let a = Attachment {
            kind: if x.ptt == Some(true) {
                "voice"
            } else {
                "audio"
            },
            mime: x.mimetype.clone().unwrap_or_default(),
            size: x.file_length.unwrap_or_default() as i64,
            seconds: x.seconds.unwrap_or_default().into(),
            media,
            ..Attachment::default()
        };
        return Some((a, String::new()));
    }
    if let Some(x) = m.document_message.as_option() {
        let media = wrapped(build(|x: &mut wa::Message| {
            x.document_message = m.document_message.clone()
        }));
        let name = x
            .file_name
            .clone()
            .filter(|n| !n.is_empty())
            .or_else(|| x.title.clone())
            .unwrap_or_default();
        let a = Attachment {
            kind: "document",
            mime: x.mimetype.clone().unwrap_or_default(),
            file_name: name,
            size: x.file_length.unwrap_or_default() as i64,
            thumb: x.jpeg_thumbnail.clone().unwrap_or_default(),
            media,
            ..Attachment::default()
        };
        return Some((a, x.caption.clone().unwrap_or_default()));
    }
    if let Some(x) = m.sticker_message.as_option().filter(|x| !is_lottie(x)) {
        let media = wrapped(build(|x: &mut wa::Message| {
            x.sticker_message = m.sticker_message.clone()
        }));
        let a = Attachment {
            kind: "sticker",
            mime: x.mimetype.clone().unwrap_or_default(),
            size: x.file_length.unwrap_or_default() as i64,
            width: x.width.unwrap_or_default().into(),
            height: x.height.unwrap_or_default().into(),
            thumb: x.png_thumbnail.clone().unwrap_or_default(),
            media,
            ..Attachment::default()
        };
        return Some((a, String::new()));
    }
    None
}

/// The lines of a placeholder that say something.
fn lines<'a>(parts: impl IntoIterator<Item = Option<&'a str>>) -> String {
    parts
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Choices offered under a text, one per line.
fn with_choices<'a>(text: String, choices: impl IntoIterator<Item = Option<&'a str>>) -> String {
    let choices = choices
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|choice| !choice.is_empty())
        .map(|choice| format!("- {choice}"));
    std::iter::once(text)
        .filter(|text| !text.is_empty())
        .chain(choices)
        .collect::<Vec<_>>()
        .join("\n")
}

/// A place on a map, as WhatsApp's own export links it.
fn map_link(latitude: Option<f64>, longitude: Option<f64>) -> Option<String> {
    Some(format!(
        "https://maps.google.com/?q={},{}",
        latitude?, longitude?
    ))
}

/// A shared contact: its name, then the numbers of its card.
fn contact_text(x: &wa::message::ContactMessage) -> String {
    let card = x.vcard.as_deref().unwrap_or_default();
    let numbers = card.lines().filter_map(|line| {
        let (field, value) = line.split_once(':')?;
        let name = field.split(';').next()?.rsplit('.').next()?;
        name.eq_ignore_ascii_case("TEL").then_some(value)
    });
    lines(std::iter::once(x.display_name.as_deref()).chain(numbers.map(Some)))
}

fn poll_text(x: &wa::message::PollCreationMessage) -> String {
    with_choices(
        x.name.clone().unwrap_or_default(),
        x.options.iter().map(|o| o.option_name.as_deref()),
    )
}

fn interactive_text(x: &wa::message::InteractiveMessage) -> String {
    lines([
        x.header.as_option().and_then(|h| h.title.as_deref()),
        x.header.as_option().and_then(|h| h.subtitle.as_deref()),
        x.body.as_option().and_then(|b| b.text.as_deref()),
        x.footer.as_option().and_then(|f| f.text.as_deref()),
    ])
}

fn hydrated_text(x: &wa::message::template_message::HydratedFourRowTemplate) -> String {
    use wa::__buffa::oneof::message::template_message::hydrated_four_row_template::Title;
    let title = match &x.title {
        Some(Title::HydratedTitleText(title)) => Some(title.as_str()),
        _ => None,
    };
    lines([
        title,
        x.hydrated_content_text.as_deref(),
        x.hydrated_footer_text.as_deref(),
    ])
}

fn template_text(x: &wa::message::TemplateMessage) -> String {
    use wa::__buffa::oneof::message::template_message::Format;
    match (x.hydrated_template.as_option(), &x.format) {
        (Some(hydrated), _) => hydrated_text(hydrated),
        (None, Some(Format::HydratedFourRowTemplate(hydrated))) => hydrated_text(hydrated),
        (None, Some(Format::InteractiveMessageTemplate(interactive))) => {
            interactive_text(interactive)
        }
        _ => String::new(),
    }
}

/// What a message with buttons, a list or a template says, and its choices.
fn buttons_text(m: &wa::Message) -> Option<String> {
    if let Some(x) = m.buttons_message.as_option() {
        use wa::__buffa::oneof::message::buttons_message::Header;
        let title = match &x.header {
            Some(Header::Text(title)) => Some(title.as_str()),
            _ => None,
        };
        return Some(with_choices(
            lines([title, x.content_text.as_deref(), x.footer_text.as_deref()]),
            x.buttons.iter().map(|b| {
                b.button_text
                    .as_option()
                    .and_then(|t| t.display_text.as_deref())
            }),
        ));
    }
    if let Some(x) = m.list_message.as_option() {
        return Some(with_choices(
            lines([
                x.title.as_deref(),
                x.description.as_deref(),
                x.footer_text.as_deref(),
            ]),
            x.sections
                .iter()
                .flat_map(|s| s.rows.iter().map(|r| r.title.as_deref())),
        ));
    }
    if let Some(x) = m.template_message.as_option() {
        return Some(template_text(x));
    }
    if let Some(x) = m.interactive_message.as_option() {
        return Some(interactive_text(x));
    }
    let x = m.highly_structured_message.as_option()?;
    Some(
        x.hydrated_hsm
            .as_option()
            .map(template_text)
            .unwrap_or_default(),
    )
}

/// The words someone picked in a message with buttons, or an assistant's
/// answer: text, under another field.
fn answer_text(m: &wa::Message) -> String {
    use wa::__buffa::oneof::message::buttons_response_message::Response;
    let button = m
        .buttons_response_message
        .as_option()
        .and_then(|x| match &x.response {
            Some(Response::SelectedDisplayText(text)) => Some(text.as_str()),
            _ => None,
        });
    let list = m.list_response_message.as_option();
    let rich = m.rich_response_message.as_option();
    lines(
        [
            button,
            list.and_then(|x| x.title.as_deref()),
            list.and_then(|x| x.description.as_deref()),
            m.template_button_reply_message
                .as_option()
                .and_then(|x| x.selected_display_text.as_deref()),
            m.interactive_response_message
                .as_option()
                .and_then(|x| x.body.as_option())
                .and_then(|b| b.text.as_deref()),
            m.question_response_message
                .as_option()
                .and_then(|x| x.text.as_deref()),
        ]
        .into_iter()
        .chain(
            rich.into_iter()
                .flat_map(|x| x.submessages.iter().map(|s| s.message_text.as_deref())),
        ),
    )
}

/// What travels beside messages and shows nothing of its own: keys, edits,
/// votes, pins, receipts of statuses.
fn is_silent(m: &wa::Message) -> bool {
    let mut rest = m.clone();
    macro_rules! drop_fields {
        ($($field:ident),+ $(,)?) => { $(rest.$field = Default::default();)+ };
    }
    drop_fields!(
        conversation,
        extended_text_message,
        sender_key_distribution_message,
        fast_ratchet_key_sender_key_distribution_message,
        call,
        chat,
        protocol_message,
        device_sent_message,
        message_context_info,
        reaction_message,
        enc_reaction_message,
        sticker_sync_rmr_message,
        poll_update_message,
        poll_add_option_message,
        poll_creation_option_image_message,
        keep_in_chat_message,
        pin_in_chat_message,
        scheduled_call_edit_message,
        message_history_bundle,
        message_history_notice,
        enc_event_response_message,
        event_cover_image,
        secret_encrypted_message,
        album_message,
        limit_sharing_message,
        status_notification_message,
        status_question_answer_message,
        status_quoted_message,
        status_sticker_interaction_message,
        status_link_preview_metadata,
        group_root_key_share,
        root_secret_distribute_message,
        split_payment_update_message,
        request_location_update_message,
        bot_platform_registration_success_message,
        acp2_setting_message,
        vpc_request_message,
    );
    codec::message_to_vec(&rest).is_empty()
}

/// What a message this client cannot draw is, and what it says in words; its
/// kind is empty when the words are the whole message. None for what is not a
/// message to read.
pub fn placeholder_of(m: &wa::Message) -> Option<(&'static str, String)> {
    let answer = answer_text(m);
    if !answer.is_empty() {
        return Some(("", answer));
    }
    if let Some(text) = buttons_text(m) {
        return Some(("buttons", text));
    }
    if let Some(x) = m.location_message.as_option() {
        let link = map_link(x.degrees_latitude, x.degrees_longitude);
        let kind = if x.is_live == Some(true) {
            "live_location"
        } else {
            "location"
        };
        let text = lines([
            x.name.as_deref(),
            x.address.as_deref(),
            x.comment.as_deref(),
            link.as_deref(),
        ]);
        return Some((kind, text));
    }
    if let Some(x) = m.live_location_message.as_option() {
        let link = map_link(x.degrees_latitude, x.degrees_longitude);
        return Some((
            "live_location",
            lines([x.caption.as_deref(), link.as_deref()]),
        ));
    }
    if let Some(x) = m.contact_message.as_option() {
        return Some(("contact", contact_text(x)));
    }
    if let Some(x) = m.contacts_array_message.as_option() {
        let cards: Vec<String> = x.contacts.iter().map(contact_text).collect();
        return Some(("contact", lines(cards.iter().map(|c| Some(c.as_str())))));
    }
    let polls = [
        &m.poll_creation_message,
        &m.poll_creation_message_v2,
        &m.poll_creation_message_v3,
        &m.poll_creation_message_v5,
        &m.poll_creation_message_v6,
    ];
    if let Some(x) = polls.into_iter().find_map(|p| p.as_option()) {
        return Some(("poll", poll_text(x)));
    }
    if let Some(x) = [
        &m.poll_result_snapshot_message,
        &m.poll_result_snapshot_message_v3,
    ]
    .into_iter()
    .find_map(|p| p.as_option())
    {
        return Some(("poll", lines([x.name.as_deref()])));
    }
    if let Some(x) = m.event_message.as_option() {
        let place = x.location.as_option();
        return Some((
            "event",
            lines([
                x.name.as_deref(),
                x.description.as_deref(),
                place.and_then(|p| p.name.as_deref()),
                x.join_link.as_deref(),
            ]),
        ));
    }
    if let Some(x) = m.event_invite_message.as_option() {
        return Some((
            "event",
            lines([
                x.event_title.as_deref(),
                x.caption.as_deref(),
                x.location_name.as_deref(),
                x.call_link.as_deref(),
            ]),
        ));
    }
    if let Some(x) = m.group_invite_message.as_option() {
        return Some((
            "invite",
            lines([x.group_name.as_deref(), x.caption.as_deref()]),
        ));
    }
    if let Some(x) = m.newsletter_admin_invite_message.as_option() {
        return Some((
            "invite",
            lines([x.newsletter_name.as_deref(), x.caption.as_deref()]),
        ));
    }
    if let Some(x) = m.newsletter_follower_invite_message_v2.as_option() {
        return Some((
            "invite",
            lines([x.newsletter_name.as_deref(), x.caption.as_deref()]),
        ));
    }
    if let Some(x) = m.scheduled_call_creation_message.as_option() {
        return Some(("call", lines([x.title.as_deref()])));
    }
    if m.call_log_messsage.is_set() || m.bcall_message.is_set() {
        return Some(("call", String::new()));
    }
    if let Some(x) = m.product_message.as_option() {
        let product = x.product.as_option();
        return Some((
            "order",
            lines([
                product.and_then(|p| p.title.as_deref()),
                product.and_then(|p| p.description.as_deref()),
                x.body.as_deref(),
                x.footer.as_deref(),
            ]),
        ));
    }
    if let Some(x) = m.order_message.as_option() {
        return Some((
            "order",
            lines([x.order_title.as_deref(), x.message.as_deref()]),
        ));
    }
    if let Some(x) = m.invoice_message.as_option() {
        return Some(("payment", lines([x.note.as_deref()])));
    }
    let notes = [
        m.request_payment_message
            .as_option()
            .map(|x| &x.note_message),
        m.send_payment_message.as_option().map(|x| &x.note_message),
    ];
    if let Some(note) = notes.into_iter().flatten().next() {
        let note = note.as_option().map(|n| text_of(base_of(n)));
        return Some(("payment", lines([note])));
    }
    if let Some(x) = m.split_payment_message.as_option() {
        return Some(("payment", lines([x.description.as_deref()])));
    }
    if m.decline_payment_request_message.is_set()
        || m.cancel_payment_request_message.is_set()
        || m.payment_invite_message.is_set()
        || m.payment_reminder_message.is_set()
        || m.payment_details_message.is_set()
    {
        return Some(("payment", String::new()));
    }
    if let Some(x) = m.sticker_pack_message.as_option() {
        return Some(("sticker_pack", lines([x.name.as_deref()])));
    }
    if m.sticker_message.is_set() {
        return Some(("animated_sticker", String::new()));
    }
    if m.group_status_message.is_set()
        || m.group_status_message_v2.is_set()
        || m.group_status_mention_message.is_set()
        || m.status_mention_message.is_set()
        || m.status_add_yours.is_set()
    {
        return Some(("status", String::new()));
    }
    (!is_silent(m)).then(|| ("unsupported", String::new()))
}

/// What an edit makes of the text it changes: a message's words, or a photo,
/// video or document's caption, which an edit may also empty.
pub fn edited_text(p: &wa::message::ProtocolMessage) -> Option<String> {
    let edited = base_of(p.edited_message.as_option()?);
    let text = text_of(edited);
    if !text.is_empty() {
        return Some(text.to_owned());
    }
    attachment_of(edited).map(|(_, caption)| caption)
}

/// The context (quoted message) of whichever kind of message carries one.
pub fn context_of(m: &wa::Message) -> Option<&wa::ContextInfo> {
    m.context_info()
}

/// The message one wrapper down, when it carries nothing of its own. The
/// wrappers left out (a status, a poll's picture) are not a chat's message.
fn inside(m: &wa::Message) -> Option<&wa::Message> {
    macro_rules! first_of {
        ($($wrapper:ident),+ $(,)?) => {
            None$(.or_else(|| m.$wrapper.as_option().and_then(|w| w.message.as_option())))+
        };
    }
    first_of!(
        device_sent_message,
        ephemeral_message,
        view_once_message,
        view_once_message_v2,
        view_once_message_v2_extension,
        document_with_caption_message,
        edited_message,
        associated_child_message,
        group_mentioned_message,
        spoiler_message,
        lottie_sticker_message,
        audio_sticker_message,
        bot_invoke_message,
        bot_forwarded_message,
        bot_task_message,
        question_message,
        question_reply_message,
        poll_creation_message_v4,
        limit_sharing_message,
        comment_message,
    )
}

/// A message and every one its wrappers hold, the outermost first.
fn layers(m: &wa::Message) -> impl Iterator<Item = &wa::Message> {
    std::iter::successors(Some(m), |m| inside(m))
}

/// The message itself under its wrappers, however many and in any order.
pub fn base_of(m: &wa::Message) -> &wa::Message {
    layers(m).last().unwrap_or(m)
}

/// Whether WhatsApp itself forgets the message: view-once or disappearing,
/// whichever layer says so.
pub fn is_fleeting(m: &wa::Message) -> bool {
    layers(m).any(|m| m.is_ephemeral() || m.is_view_once())
        || base_of(m)
            .ptv_message
            .as_option()
            .is_some_and(|v| v.view_once == Some(true))
        || context_of(base_of(m))
            .and_then(|c| c.expiration)
            .unwrap_or(0)
            != 0
}

/// The WhatsApp id of the album a photo or video belongs to, from the
/// association it carries on itself or on a wrapper around it.
pub fn album_of(m: &wa::Message) -> Option<&str> {
    use wa::message_association::AssociationType;
    layers(m)
        .filter_map(|m| m.message_context_info.as_option())
        .filter_map(|c| c.message_association.as_option())
        .find(|a| a.association_type == Some(AssociationType::MEDIA_ALBUM))
        .and_then(|a| a.parent_message_key.as_option())
        .and_then(|k| k.id.as_deref())
        .filter(|id| !id.is_empty())
}

/// What an album announces before its items: how many photos and videos.
pub fn album_size(m: &wa::Message) -> Option<(i64, i64)> {
    m.album_message.as_option().map(|a| {
        (
            a.expected_image_count.unwrap_or_default().into(),
            a.expected_video_count.unwrap_or_default().into(),
        )
    })
}

/// What WhatsApp sends most, named as people expect.
fn extension_of(mime: &str) -> &'static str {
    match mime.split(';').next().unwrap_or_default().trim() {
        "image/jpeg" => ".jpg",
        "image/png" => ".png",
        "image/webp" => ".webp",
        "image/gif" => ".gif",
        "video/mp4" => ".mp4",
        "audio/ogg" => ".ogg",
        "audio/mpeg" => ".mp3",
        "audio/mp4" => ".m4a",
        "application/pdf" => ".pdf",
        "text/plain" => ".txt",
        "application/zip" => ".zip",
        _ => "",
    }
}

/// The file name an attachment is kept under: the message id, made safe, and
/// an extension from its name or type.
pub fn media_file(id: &str, kind: &str, mime: &str, name: &str) -> String {
    let safe: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    safe + &media_extension(kind, mime, name)
}

/// An attachment's extension, dot included: from its name, else its type, else its kind.
pub fn media_extension(kind: &str, mime: &str, name: &str) -> String {
    let from_name = std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty() && e.len() < 8)
        .map(|e| format!(".{e}"));
    from_name.unwrap_or_else(|| {
        let ext = extension_of(mime);
        let ext = if ext.is_empty() {
            match kind {
                "image" => ".jpg",
                "video" | "gif" => ".mp4",
                "voice" | "audio" => ".ogg",
                "sticker" => ".webp",
                _ => "",
            }
        } else {
            ext
        };
        ext.to_owned()
    })
}

/// What an outgoing file is sent as, from its type: a voice note only when the
/// app recorded it (Ogg/Opus), a video only as MP4, anything else a document.
pub fn outgoing_kind(mime: &str, voice: bool) -> (&'static str, MediaType) {
    let base = mime.split(';').next().unwrap_or_default().trim();
    match base {
        "audio/ogg" if voice => ("voice", MediaType::Audio),
        "image/jpeg" | "image/png" | "image/webp" => ("image", MediaType::Image),
        "video/mp4" => ("video", MediaType::Video),
        _ if base.starts_with("audio/") => ("audio", MediaType::Audio),
        _ => ("document", MediaType::Document),
    }
}

/// An Ogg stream's length: the last page's granule position at Opus's 48 kHz.
pub fn ogg_seconds(data: &[u8]) -> i64 {
    let Some(last) = data.windows(4).rposition(|w| w == b"OggS") else {
        return 0;
    };
    let Some(granule) = data.get(last + 6..last + 14) else {
        return 0;
    };
    let granule = u64::from_le_bytes(granule.try_into().expect("8 bytes"));
    if granule == u64::MAX {
        0
    } else {
        (granule / 48_000) as i64
    }
}

/// The first web link of a text, as typed: WhatsApp's matchedText.
pub fn first_link(text: &str) -> Option<&str> {
    const LEAD: &[char] = &['(', '[', '{', '\'', '*', '_', '~'];
    const TRAIL: &[char] = &['.', ',', ';', ':', '!', '?', ']', '}', '\'', '*', '_', '~'];
    for token in text.split(|c: char| c.is_whitespace() || "<>\"".contains(c)) {
        let mut token = token.trim_start_matches(LEAD).trim_end_matches(TRAIL);
        // A closing parenthesis ends the link unless the link opened one.
        while token.ends_with(')') && token.matches('(').count() < token.matches(')').count() {
            token = token[..token.len() - 1].trim_end_matches(TRAIL);
        }
        let lower = token.to_ascii_lowercase();
        if !lower.starts_with("https://")
            && !lower.starts_with("http://")
            && !lower.starts_with("www.")
        {
            continue;
        }
        let full = with_scheme(token);
        let host = full
            .split("://")
            .nth(1)
            .unwrap_or_default()
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default();
        let host = host.rsplit('@').next().unwrap_or_default();
        let host = host.split(':').next().unwrap_or_default();
        if host.contains('.') {
            return Some(token);
        }
    }
    None
}

pub fn with_scheme(link: &str) -> String {
    if link.contains("://") {
        link.to_owned()
    } else {
        format!("https://{link}")
    }
}

/// The digits of a phone number as typed (+33 6 12 34 56 78), when it is one.
pub fn phone_digits(query: &str) -> Option<String> {
    let mut digits = String::new();
    for c in query.chars() {
        match c {
            '0'..='9' => digits.push(c),
            '+' | ' ' | '-' | '.' | '(' | ')' => {}
            _ => return None,
        }
    }
    (6..=15).contains(&digits.len()).then_some(digits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_link_is_taken_as_typed() {
        for (text, want) in [
            ("see https://example.org/a.", Some("https://example.org/a")),
            ("(www.example.org/x) and more", Some("www.example.org/x")),
            (
                "https://en.wikipedia.org/wiki/Go_(game), ok",
                Some("https://en.wikipedia.org/wiki/Go_(game)"),
            ),
            ("no link here, or a file.txt", None),
            ("http://localhost:8080 is no page", None),
            (
                "two: https://a.example.com https://b.example",
                Some("https://a.example.com"),
            ),
        ] {
            assert_eq!(first_link(text), want, "{text}");
        }
    }

    #[test]
    fn chats_are_people_or_groups_without_a_device() {
        assert!(valid_chat("33612345678@s.whatsapp.net").is_some());
        assert!(valid_chat("120363000000000000@g.us").is_some());
        assert!(valid_chat("123456789@lid").is_some());
        assert!(valid_chat("33612345678:3@s.whatsapp.net").is_none());
        assert!(valid_chat("status@broadcast").is_none());
        assert!(valid_chat("nonsense").is_none());
    }

    #[test]
    fn files_are_named_from_their_id_and_type() {
        assert_eq!(
            media_file("a@s.whatsapp.net:AB", "image", "image/jpeg", ""),
            "a_s_whatsapp_net_AB.jpg"
        );
        assert_eq!(
            media_file(
                "x:1",
                "document",
                "application/octet-stream",
                "report.final.docx"
            ),
            "x_1.docx"
        );
        assert_eq!(media_file("x:1", "voice", "", ""), "x_1.ogg");
        assert_eq!(media_file("x:1", "document", "", "noext"), "x_1");
    }

    #[test]
    fn outgoing_files_and_voice_notes() {
        assert_eq!(outgoing_kind("audio/ogg; codecs=opus", true).0, "voice");
        assert_eq!(outgoing_kind("audio/ogg", false).0, "audio");
        assert_eq!(outgoing_kind("video/quicktime", false).0, "document");
        assert_eq!(outgoing_kind("image/png", false).0, "image");
        let mut ogg = b"OggS\0\0".to_vec();
        ogg.extend_from_slice(&(48_000u64 * 7).to_le_bytes());
        assert_eq!(ogg_seconds(&ogg), 7);
    }

    #[test]
    fn phone_numbers_as_typed() {
        assert_eq!(
            phone_digits("+33 6 12-34.56 (78)").as_deref(),
            Some("33612345678")
        );
        assert_eq!(phone_digits("12345"), None);
        assert_eq!(phone_digits("alice"), None);
    }

    #[test]
    fn an_attachment_keeps_what_fetches_it() {
        let image = build(|x: &mut wa::message::ImageMessage| {
            x.mimetype = Some("image/jpeg".into());
            x.caption = Some("look".into());
            x.width = Some(4);
        });
        let m = build(|x: &mut wa::Message| {
            x.image_message = whatsapp_rust::buffa::MessageField::some(image)
        });
        let (a, caption) = attachment_of(&m).unwrap();
        assert_eq!((a.kind, caption.as_str(), a.width), ("image", "look", 4));
        let back = codec::message_decode(&a.media).unwrap();
        assert_eq!(
            back.image_message.as_option().unwrap().caption.as_deref(),
            Some("look")
        );
        assert!(
            attachment_of(&build(
                |x: &mut wa::Message| x.conversation = Some("hi".into())
            ))
            .is_none()
        );
    }

    #[test]
    fn a_link_needs_something_to_show() {
        let bare = build(|x: &mut wa::message::ExtendedTextMessage| {
            x.matched_text = Some("www.a.org".into())
        });
        let m = build(|x: &mut wa::Message| {
            x.extended_text_message = whatsapp_rust::buffa::MessageField::some(bare.clone())
        });
        assert_eq!(link_of(&m), Link::default());
        let mut titled = bare;
        titled.title = Some("A".into());
        let m = build(|x: &mut wa::Message| {
            x.extended_text_message = whatsapp_rust::buffa::MessageField::some(titled)
        });
        let link = link_of(&m);
        assert_eq!(
            (
                link.url.as_str(),
                link.title.as_str(),
                link.media.is_empty()
            ),
            ("https://www.a.org", "A", true)
        );
    }

    fn photo(caption: &str) -> wa::Message {
        let image = build(|x: &mut wa::message::ImageMessage| {
            x.mimetype = Some("image/jpeg".into());
            x.caption = Some(caption.into());
        });
        build(|x: &mut wa::Message| {
            x.image_message = whatsapp_rust::buffa::MessageField::some(image)
        })
    }

    fn parent_key(id: &str) -> wa::MessageKey {
        build(|k: &mut wa::MessageKey| k.id = Some(id.into()))
    }

    #[test]
    fn an_album_item_names_its_album_as_a_phone_sends_it() {
        let association = build(|a: &mut wa::MessageAssociation| {
            a.association_type = Some(wa::message_association::AssociationType::MEDIA_ALBUM);
            a.parent_message_key = whatsapp_rust::buffa::MessageField::some(parent_key("ALBUM1"));
        });
        let mut item = photo("first");
        item.message_context_info =
            whatsapp_rust::buffa::MessageField::some(build(|c: &mut wa::MessageContextInfo| {
                c.message_association = whatsapp_rust::buffa::MessageField::some(association)
            }));
        assert_eq!(album_of(&item), Some("ALBUM1"));
        assert_eq!(attachment_of(base_of(&item)).unwrap().1, "first");
        assert_eq!(album_of(&photo("alone")), None);
    }

    #[test]
    fn an_album_item_wrapped_as_whatsapp_web_sends_it_is_read_whole() {
        let item =
            wacore::proto_helpers::wrap_as_album_child(photo("wrapped"), parent_key("ALBUM2"));
        assert!(attachment_of(&item).is_none());
        assert_eq!(album_of(&item), Some("ALBUM2"));
        let (a, caption) = attachment_of(base_of(&item)).unwrap();
        assert_eq!((a.kind, caption.as_str()), ("image", "wrapped"));
    }

    #[test]
    fn another_association_is_not_an_album() {
        let association = build(|a: &mut wa::MessageAssociation| {
            a.association_type = Some(wa::message_association::AssociationType::MOTION_PHOTO);
            a.parent_message_key = whatsapp_rust::buffa::MessageField::some(parent_key("P"));
        });
        let mut item = photo("");
        item.message_context_info =
            whatsapp_rust::buffa::MessageField::some(build(|c: &mut wa::MessageContextInfo| {
                c.message_association = whatsapp_rust::buffa::MessageField::some(association)
            }));
        assert_eq!(album_of(&item), None);
    }

    #[test]
    fn an_album_announces_its_photos_and_videos() {
        let album = build(|x: &mut wa::Message| {
            x.album_message = whatsapp_rust::buffa::MessageField::some(build(
                |a: &mut wa::message::AlbumMessage| {
                    a.expected_image_count = Some(3);
                    a.expected_video_count = Some(1);
                },
            ))
        });
        assert_eq!(album_size(&album), Some((3, 1)));
        assert_eq!(album_size(&photo("")), None);
        assert!(text_of(&album).is_empty() && attachment_of(&album).is_none());
    }
}
