use super::{me, pushed};
use crate::calling::hold::{LocalHold, Phase, Request};
use crate::calling::{CallEvent, LegLinks};
use serde_json::{Value, json};

const HOLD: &str = "https://cc.skype.com/hold";
const TRANSFER: &str = "https://cc.skype.com/transfer";
const RESUME: &str = "https://cc.skype.com/resume";

fn leg() -> LegLinks {
    LegLinks::of(&json!({"callAcceptanceAcknowledgement": {"links": {
        "callLeg": "https://cc.skype.com/leg", "hold": HOLD, "transfer": TRANSFER
    }}}))
}

fn accepted() -> Value {
    json!({"holdResponse": {"links": {"resume": RESUME}}})
}

fn start(call: &mut LocalHold) -> Request {
    let id = call.begin(true, &leg()).unwrap();
    call.prepared(id, true, &me(), &leg()).unwrap()
}

#[test]
fn placed_and_answered_calls_take_each_control_link_independently() {
    let body = json!({"callAcceptance": {"links": {
        "callLeg": "https://cc.skype.com/leg", "hold": HOLD, "transfer": TRANSFER
    }}});
    let CallEvent::Accepted { mut links, .. } = pushed("call/acceptance", body) else { panic!() };
    assert_eq!(links, leg());
    assert_eq!(links.transfer.as_deref(), Some(TRANSFER));
    let body = json!({
        "mediaAcknowledgement": {"links": {"transfer": "https://cc.skype.com/b/transfer"}},
        "links": {"callLeg": null, "hold": null, "resume": RESUME}
    });
    let CallEvent::Relinked(newer) = pushed("call/mediaAcknowledgement", body) else { panic!() };
    links.take(newer);
    links.take(LegLinks::of(&json!({"links": {"hold": "https://example.org/h", "transfer": "http://cc.skype.com/t"}})));
    assert_eq!(links, LegLinks { transfer: Some("https://cc.skype.com/b/transfer".into()), ..leg() });
    let mut call = LocalHold::default();
    assert!(call.begin(false, &links).is_none());
    assert!(call.begin(true, &LegLinks::default()).is_none());
    assert!(!call.silent());
    let id = call.begin(true, &links).unwrap();
    assert!(call.prepared(id, false, &me(), &links).is_none());
    assert_eq!(call.phase(), Phase::HoldFailed);
}

#[test]
fn waits_for_media_uses_current_leg_and_advances_on_posts_alone() {
    let mut call = LocalHold::default();
    let mut links = leg();
    let id = call.begin(true, &links).unwrap();
    assert_eq!(call.phase(), Phase::Preparing);
    assert!(call.silent());
    assert!(call.begin(true, &links).is_none());
    links.take(LegLinks::of(&json!({"links": {"hold": "https://cc.skype.com/b/hold"}})));
    let post = call.prepared(id, true, &me(), &links).unwrap();
    assert_eq!(post.url, "https://cc.skype.com/b/hold");
    assert_eq!(
        post.body,
        json!({"hold": {"holdType": "musicOnHold", "links": {
            "holdCompletion": "https://t/callAgent/e/r/call/holdCompletion/"
        }}})
    );
    assert!(call.prepared(id, true, &me(), &links).is_none());
    assert_eq!(call.phase(), Phase::Holding);
    assert!(call.reply(post.id, Ok(&accepted()), &me()).is_none());
    assert_eq!(call.phase(), Phase::Held);
    let post = call.resume(&me()).unwrap();
    assert_eq!(post.url, RESUME);
    assert_eq!(
        post.body,
        json!({"resume": {"links": {
            "resumeCompletion": "https://t/callAgent/e/r/call/resumeCompletion/"
        }}})
    );
    assert_eq!(call.phase(), Phase::Resuming);
    assert!(call.silent());
    call.reply(post.id, Ok(&Value::Null), &me());
    assert_eq!(call.phase(), Phase::Live);
    assert!(!call.silent());
    for name in ["holdCompletion", "resumeCompletion"] {
        assert!(matches!(pushed(&format!("call/{name}"), json!({(name): {"code": 0}})), CallEvent::Other));
    }
    let id = call.begin(true, &links).unwrap();
    assert_eq!(call.prepared(id, true, &me(), &links).unwrap().url, "https://cc.skype.com/b/hold");
}

#[test]
fn queues_one_resume_retries_at_saved_address_and_ignores_stale_replies() {
    let mut call = LocalHold::default();
    let id = call.begin(true, &leg()).unwrap();
    assert!(call.resume(&me()).is_none());
    let post = call.prepared(id, true, &me(), &leg()).unwrap();
    assert_eq!(post.url, HOLD);
    assert!(call.resume(&me()).is_none());
    let first = call.reply(post.id, Ok(&accepted()), &me()).unwrap();
    assert_eq!(first.url, RESUME);
    assert!(call.resume(&me()).is_none());
    assert!(call.reply(post.id, Err(410), &me()).is_none());
    call.reply(first.id, Err(0), &me());
    call.back_to_call();
    assert_eq!(call.phase(), Phase::ResumeFailed);
    assert!(call.silent());
    let retry = call.resume(&me()).unwrap();
    assert_eq!(retry.url, RESUME);
    call.reply(first.id, Ok(&Value::Null), &me());
    assert!(call.silent());
    call.reply(retry.id, Ok(&Value::Null), &me());
    assert!(!call.silent());
}

#[test]
fn refused_or_unusable_hold_stays_silent_and_drops_queued_resume() {
    let misplaced = json!({"links": {"resume": RESUME}});
    let invalid = json!({"holdResponse": {"links": {"resume": "https://cc.skype.com.example.org/r"}}});
    for result in [Err(500), Ok(&misplaced), Ok(&invalid)] {
        let mut call = LocalHold::default();
        let post = start(&mut call);
        call.resume(&me());
        assert!(call.reply(post.id, result, &me()).is_none());
        assert_eq!(call.phase(), Phase::HoldFailed);
        assert!(call.silent());
        assert!(call.resume(&me()).is_none());
        let retry = start(&mut call);
        assert!(call.reply(retry.id, Ok(&accepted()), &me()).is_none());
        assert_eq!(call.phase(), Phase::Held);
    }
    let mut call = LocalHold::default();
    let post = start(&mut call);
    call.reply(post.id, Ok(&Value::Null), &me());
    call.back_to_call();
    assert!(!call.silent());
}

#[test]
fn a_gone_leg_or_hang_up_prevents_late_replies_from_reopening_media() {
    for error in [Some(404), Some(410), None] {
        for resuming in [false, true] {
            let mut call = LocalHold::default();
            let mut post = start(&mut call);
            if resuming {
                call.reply(post.id, Ok(&accepted()), &me());
                post = call.resume(&me()).unwrap();
            }
            if let Some(status) = error {
                call.reply(post.id, Err(status), &me());
            } else {
                call.end();
            }
            call.reply(post.id, Ok(&accepted()), &me());
            assert_eq!(call.phase(), Phase::Ended);
            assert!(call.silent());
            assert!(call.begin(true, &leg()).is_none());
            assert!(call.resume(&me()).is_none());
        }
    }
}
