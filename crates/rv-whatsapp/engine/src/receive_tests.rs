//! What the cache keeps of messages as WhatsApp sends them, without a client.

use std::sync::{Arc, Mutex};

use whatsapp_rust::buffa::MessageField;
use whatsapp_rust::types::message::{EditAttribute, MessageInfo, MessageSource};
use whatsapp_rust::waproto::{codec, whatsapp as wa};

use crate::content::build;
use crate::engine::{Device, Sink};
use crate::projection::Stored;

const CHAT: &str = "120363000000000001@g.us";
const ANN: &str = "33600000001@s.whatsapp.net";
const BOB: &str = "33600000002@s.whatsapp.net";

#[derive(Default)]
struct Frames(Mutex<Vec<String>>);

impl Sink for Frames {
    fn frame(&self, frame: String) {
        self.0.lock().unwrap().push(frame);
    }
}

struct Phone(Device);

impl Phone {
    fn new() -> Self {
        let dir =
            std::env::temp_dir().join(format!("rv-receive-test-{}", crate::engine::random_token()));
        let device =
            Device::open(&dir.join("state"), &[7; 32], Arc::new(Frames::default())).unwrap();
        Self(device)
    }

    /// Receives a message; whether it counts as a new one of someone else.
    fn gets(&self, id: &str, message: &wa::Message) -> bool {
        self.gets_from(ANN, EditAttribute::Empty, id, message)
    }

    fn gets_from(&self, who: &str, edit: EditAttribute, id: &str, message: &wa::Message) -> bool {
        let (engine, runtime) = self.0.live().unwrap();
        let mut info = MessageInfo {
            source: MessageSource {
                chat: CHAT.parse().unwrap(),
                sender: who.parse().unwrap(),
                is_group: true,
                ..Default::default()
            },
            edit,
            timestamp: wacore::time::from_secs_or_now(1_700_000_000),
            ..Default::default()
        };
        info.id = id.into();
        runtime.block_on(engine.receive(message, &info, None, None))
    }

    fn kept(&self, id: &str) -> Option<Stored> {
        let (engine, _) = self.0.live().unwrap();
        engine.read_state(|p| p.load(&format!("{CHAT}:{id}")).cloned())
    }

    /// What is kept of a message: its kind and its text.
    fn row(&self, id: &str) -> Option<(String, String)> {
        self.kept(id).map(|m| (m.message.kind, m.message.text))
    }
}

fn message(set: impl FnOnce(&mut wa::Message)) -> wa::Message {
    build(set)
}

fn text(words: &str) -> wa::Message {
    message(|m| m.conversation = Some(words.into()))
}

fn wrapper(inner: wa::Message) -> MessageField<wa::message::FutureProofMessage> {
    MessageField::some(build(|w: &mut wa::message::FutureProofMessage| {
        w.message = MessageField::some(inner)
    }))
}

fn photo(caption: Option<&str>) -> wa::Message {
    let image = build(|x: &mut wa::message::ImageMessage| {
        x.mimetype = Some("image/jpeg".into());
        x.caption = caption.map(str::to_owned);
    });
    message(|m| m.image_message = MessageField::some(image))
}

#[test]
fn keep_chats_archived_changes_only_for_new_live_messages() {
    let phone = Phone::new();
    let (engine, _) = phone.0.live().unwrap();
    let archived = || {
        engine.read_state(|p| {
            p.replay()
                .iter()
                .any(|f| matches!(f, crate::wire::Frame::Archive { .. }))
        })
    };
    engine.with_state(|p| p.archive(CHAT, true, 1));
    assert!(phone.gets("1", &text("quiet")));
    assert!(archived());
    engine.with_state(|p| p.auto_unarchive = Some(true));
    assert!(!phone.gets("1", &text("duplicate")));
    assert!(archived());
    assert!(phone.gets("2", &text("new")));
    assert!(!archived());
}

fn row(kind: &str, text: &str) -> Option<(String, String)> {
    Some((kind.into(), text.into()))
}

#[test]
fn a_message_is_read_through_every_wrapper_around_it() {
    let phone = Phone::new();
    let mention = message(|m| m.group_mentioned_message = wrapper(text("@everyone lunch")));
    let spoiler = message(|m| m.spoiler_message = wrapper(text("he did it")));
    let bot = message(|m| m.bot_invoke_message = wrapper(text("@assistant hello")));
    let nested = message(|m| {
        m.document_with_caption_message = wrapper(message(|m| {
            m.group_mentioned_message = wrapper(photo(Some("deep")))
        }))
    });
    for (id, m, want) in [
        ("MENTION", mention, row("", "@everyone lunch")),
        ("SPOILER", spoiler, row("", "he did it")),
        ("BOT", bot, row("", "@assistant hello")),
        ("NESTED", nested, row("image", "deep")),
    ] {
        assert!(phone.gets(id, &m), "{id} is a new message");
        assert_eq!(phone.row(id), want, "{id}");
    }
}

#[test]
fn what_whatsapp_forgets_is_not_kept_under_any_wrapper() {
    let phone = Phone::new();
    let once = message(|m| m.view_once_message_v2 = wrapper(photo(None)));
    let mentioned = message(|m| m.group_mentioned_message = wrapper(once));
    let fading = message(|m| {
        m.spoiler_message = wrapper(message(|m| {
            m.ephemeral_message = wrapper(text("gone soon"))
        }))
    });
    let note = message(|m| {
        m.ptv_message = MessageField::some(build(|v: &mut wa::message::VideoMessage| {
            v.view_once = Some(true)
        }))
    });
    for (id, m) in [("ONCE", mentioned), ("FADING", fading), ("NOTE", note)] {
        assert!(!phone.gets(id, &m), "{id}");
        assert_eq!(phone.row(id), None, "{id}");
    }
}

#[test]
fn a_round_video_note_is_a_video_that_downloads() {
    let phone = Phone::new();
    let note = message(|m| {
        m.ptv_message = MessageField::some(build(|v: &mut wa::message::VideoMessage| {
            v.mimetype = Some("video/mp4".into());
            v.seconds = Some(9);
            v.direct_path = Some("/v/t62".into());
        }))
    });
    assert!(phone.gets("PTV", &note));
    let kept = phone.kept("PTV").unwrap();
    assert_eq!(
        (kept.message.kind.as_str(), kept.message.seconds),
        ("video", 9)
    );
    let fetched = codec::message_decode(&kept.media).unwrap();
    assert_eq!(
        fetched
            .video_message
            .as_option()
            .unwrap()
            .direct_path
            .as_deref(),
        Some("/v/t62")
    );
}

#[test]
fn what_cannot_be_drawn_is_named_with_its_words() {
    let phone = Phone::new();
    let place = message(|m| {
        m.location_message = MessageField::some(build(|x: &mut wa::message::LocationMessage| {
            x.degrees_latitude = Some(48.5);
            x.degrees_longitude = Some(-2.25);
            x.name = Some("The harbour".into());
        }))
    });
    let contact = message(|m| {
        m.contact_message = MessageField::some(build(|x: &mut wa::message::ContactMessage| {
            x.display_name = Some("Bob".into());
            x.vcard = Some(
                "BEGIN:VCARD\nFN:Bob\nitem1.TEL;waid=33600000002:+33 6 00 00 00 02\nEND:VCARD"
                    .into(),
            );
        }))
    });
    let poll = message(|m| {
        m.poll_creation_message_v3 =
            MessageField::some(build(|x: &mut wa::message::PollCreationMessage| {
                x.name = Some("Lunch?".into());
                x.options = ["Yes", "No"]
                    .map(|name| {
                        build(|o: &mut wa::message::poll_creation_message::Option| {
                            o.option_name = Some(name.into())
                        })
                    })
                    .to_vec();
            }))
    });
    let buttons = message(|m| {
        m.buttons_message = MessageField::some(build(|x: &mut wa::message::ButtonsMessage| {
            x.content_text = Some("Your parcel is here".into());
        }))
    });
    let picked = message(|m| {
        m.template_button_reply_message =
            MessageField::some(build(|x: &mut wa::message::TemplateButtonReplyMessage| {
                x.selected_display_text = Some("Deliver it".into())
            }))
    });
    let lottie = message(|m| {
        m.lottie_sticker_message = wrapper(message(|m| {
            m.sticker_message = MessageField::some(build(|x: &mut wa::message::StickerMessage| {
                x.mimetype = Some("application/was".into())
            }))
        }))
    });
    let status = message(|m| m.group_status_message_v2 = wrapper(text("for a day")));
    let music =
        message(|m| m.music_message = MessageField::some(wa::message::MusicMessage::default()));
    for (id, m, want) in [
        (
            "PLACE",
            place,
            row(
                "location",
                "The harbour\nhttps://maps.google.com/?q=48.5,-2.25",
            ),
        ),
        ("CONTACT", contact, row("contact", "Bob\n+33 6 00 00 00 02")),
        ("POLL", poll, row("poll", "Lunch?\n- Yes\n- No")),
        ("BUTTONS", buttons, row("buttons", "Your parcel is here")),
        ("PICKED", picked, row("", "Deliver it")),
        ("LOTTIE", lottie, row("animated_sticker", "")),
        ("STATUS", status, row("status", "")),
        ("MUSIC", music, row("unsupported", "")),
    ] {
        assert!(phone.gets(id, &m), "{id} is a new message");
        assert_eq!(phone.row(id), want, "{id}");
    }
}

#[test]
fn what_is_not_a_message_stays_silent() {
    let phone = Phone::new();
    let key = message(|m| {
        m.sender_key_distribution_message = MessageField::some(Default::default());
        m.message_context_info = MessageField::some(Default::default());
    });
    let vote = message(|m| m.poll_update_message = MessageField::some(Default::default()));
    let pin = message(|m| m.pin_in_chat_message = MessageField::some(Default::default()));
    let secret = message(|m| m.secret_encrypted_message = MessageField::some(Default::default()));
    for (id, m) in [
        ("EMPTY", wa::Message::default()),
        ("KEY", key),
        ("VOTE", vote),
        ("PIN", pin),
        ("SECRET", secret),
    ] {
        assert!(!phone.gets(id, &m), "{id}");
        assert_eq!(phone.row(id), None, "{id}");
    }
}

fn edit(target: &str, edited: wa::Message) -> wa::Message {
    use wa::message::protocol_message::Type;
    let protocol = build(|p: &mut wa::message::ProtocolMessage| {
        p.r#type = Some(Type::MESSAGE_EDIT);
        p.key = MessageField::some(build(|k: &mut wa::MessageKey| k.id = Some(target.into())));
        p.edited_message = MessageField::some(edited);
    });
    message(|m| m.protocol_message = MessageField::some(protocol))
}

#[test]
fn an_edited_caption_replaces_the_one_kept() {
    let phone = Phone::new();
    phone.gets("PHOTO", &photo(Some("Mondya")));
    phone.gets("E1", &edit("PHOTO", photo(Some("Monday"))));
    assert_eq!(phone.row("PHOTO"), row("image", "Monday"));
    assert!(phone.kept("PHOTO").unwrap().message.edited);
    phone.gets("E2", &edit("PHOTO", photo(None)));
    assert_eq!(
        phone.row("PHOTO"),
        row("image", ""),
        "the caption was removed"
    );
}

#[test]
fn only_an_admin_revokes_someone_else_s_message() {
    use wa::message::protocol_message::Type;
    let revoke = |target: &str| {
        let protocol = build(|p: &mut wa::message::ProtocolMessage| {
            p.r#type = Some(Type::REVOKE);
            p.key = MessageField::some(build(|k: &mut wa::MessageKey| k.id = Some(target.into())));
        });
        message(|m| m.protocol_message = MessageField::some(protocol))
    };
    let phone = Phone::new();
    let deleted = |id: &str| phone.kept(id).unwrap().message.deleted;
    phone.gets("M1", &text("first"));
    phone.gets("M2", &text("second"));

    phone.gets_from(BOB, EditAttribute::SenderRevoke, "R1", &revoke("M1"));
    phone.gets_from(BOB, EditAttribute::Empty, "R2", &revoke("M1"));
    assert!(!deleted("M1"), "a member is not the author");
    phone.gets_from(BOB, EditAttribute::AdminRevoke, "R3", &revoke("M1"));
    assert!(deleted("M1"));
    phone.gets_from(ANN, EditAttribute::SenderRevoke, "R4", &revoke("M2"));
    assert!(deleted("M2"));
}
