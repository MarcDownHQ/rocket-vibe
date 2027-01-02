use super::me;
use crate::calling::LegLinks;
use crate::calling::hold::{LocalHold, Phase as HoldPhase};
use crate::calling::transfer::{BlindTransfer, Phase, Request};
use serde_json::{Value, json};

const PEER: Option<&str> = Some("8:orgid:bea");
const TARGET: &str = "8:orgid:cal";
const URL: &str = "https://cc.skype.com/transfer";

fn leg() -> LegLinks {
    LegLinks::of(&json!({"links": {"hold": "https://cc.skype.com/hold", "transfer": URL}}))
}

fn hold(success: bool) -> LocalHold {
    let mut hold = LocalHold::default();
    let id = hold.begin(true, &leg()).unwrap();
    hold.prepared(id, true, &me(), &leg()).unwrap();
    let reply = json!({"holdResponse": {"links": {"resume": "https://cc.skype.com/resume"}}});
    hold.reply(id, if success { Ok(&reply) } else { Err(403) }, &me());
    hold
}

fn start() -> (BlindTransfer, LocalHold, Request) {
    let mut transfer = BlindTransfer::default();
    let held = hold(true);
    let request = transfer.begin(&me(), PEER, &leg(), &held, TARGET, 0).unwrap();
    (transfer, held, request)
}

fn push(request: &Request, name: &str, content: Value) -> Value {
    let url = &request.body["callTransfer"]["links"][name];
    json!({"url": url, "body": {(name): content}})
}

fn accept(request: &Request) -> Value {
    push(request, "transferAcceptance", json!({}))
}

fn complete(request: &Request, body: Value) -> Value {
    push(request, "transferCompletion", body)
}

#[test]
fn one_private_request_then_acceptance_and_completion() {
    let (mut transfer, held, post) = start();
    let base = format!("https://t/callAgent/e/{}/call", post.id);
    assert_eq!(post.url, URL);
    assert_eq!(
        post.body,
        json!({"callTransfer": {
            "target": {"id": TARGET},
            "transferor": {"details": {"id": "8:orgid:me", "endpointId": "e", "participantId": "p", "languageId": "en-US"},
                "authorizationToken": null},
            "links": {"transferAcceptance": format!("{base}/transferAcceptance/"),
                "transferCompletion": format!("{base}/transferCompletion/")},
            "transferContext": {"customContext": {"callDetails": {}}}
        }})
    );
    assert!(transfer.begin(&me(), PEER, &leg(), &held, TARGET, 200).is_none());
    assert_eq!(transfer.phase(), Phase::Waiting);
    assert_eq!(transfer.push(&accept(&post), 1000), Some(Phase::Calling));
    assert_eq!(transfer.push(&accept(&post), 2000), None);
    assert_eq!(transfer.deadline_ms(), Some(61_000));
    assert_eq!(transfer.push(&complete(&post, json!({"code": 0})), 9000), Some(Phase::Transferred));
    assert_eq!(transfer.peer_ended(), None);
    assert_eq!(transfer.leave(), None);
    assert_eq!(transfer.deadline_ms(), None);
    assert!(held.silent());
}

#[test]
fn failures_keep_the_call_held_and_resumable() {
    for body in [
        json!({"code": 480}),
        json!({"code": 409}),
        json!({}),
        json!({"code": "0"}),
        json!({"code": null}),
        json!({"code": false}),
    ] {
        let (mut transfer, mut held, post) = start();
        if body["code"] == 480 {
            transfer.push(&accept(&post), 1000);
        }
        assert_eq!(transfer.push(&complete(&post, body), 3000), Some(Phase::Failed));
        assert_eq!(held.phase(), HoldPhase::Held);
        assert!(held.silent());
        assert!(held.resume(&me()).is_some());
    }
}

#[test]
fn unanswered_attempt_and_missing_result_have_different_deadlines() {
    let (mut transfer, held, post) = start();
    assert_eq!(transfer.expire(29_999), None);
    assert_eq!(transfer.push(&accept(&post), 30_000), Some(Phase::Failed));
    assert!(held.silent());
    let retry = transfer.begin(&me(), PEER, &leg(), &held, TARGET, 31_000).unwrap();
    assert_eq!(transfer.push(&accept(&retry), 32_000), Some(Phase::Calling));
    assert_eq!(transfer.expire(91_999), None);
    assert_eq!(transfer.expire(92_000), Some(Phase::Unknown));
    assert_eq!(transfer.expire(93_000), None);
    assert_eq!(transfer.push(&complete(&retry, json!({"code": 0})), 94_000), None);
}

#[test]
fn stale_requests_and_pushes_cannot_finish_a_retry_or_a_different_call() {
    let (mut transfer, held, post) = start();
    assert_eq!(transfer.refused(&post.id), Some(Phase::Failed));
    let retry = transfer.begin(&me(), PEER, &leg(), &held, TARGET, 500).unwrap();
    let stale = complete(&post, json!({"code": 0}));
    assert_eq!(transfer.refused(&post.id), None);
    assert_eq!(transfer.push(&stale, 1000), None);
    assert_eq!(transfer.push(&accept(&post), 2000), None);
    assert_eq!(transfer.push(&accept(&retry), 3000), Some(Phase::Calling));
    assert_eq!(transfer.leave(), Some(Phase::Ended));
    let late = complete(&retry, json!({"code": 0}));
    assert_eq!(transfer.push(&late, 4000), None);
    let (mut other, _, _) = start();
    assert_eq!(other.push(&late, 4000), None);
    assert_eq!(other.phase(), Phase::Waiting);
}

#[test]
fn only_an_accepted_transfer_survives_the_peer_leaving() {
    let (mut transfer, _, _) = start();
    assert_eq!(transfer.peer_ended(), Some(Phase::Ended));
    let (mut transfer, _, post) = start();
    transfer.push(&accept(&post), 1000);
    assert_eq!(transfer.peer_ended(), Some(Phase::Transferred));
    assert_eq!(transfer.peer_ended(), None);
}

#[test]
fn transfer_requires_a_held_pair_and_a_different_work_account() {
    let mut transfer = BlindTransfer::default();
    let held = hold(true);
    for target in ["8:orgid:ME", "8:orgid:bea", "4:+15550111", "28:bot", "", "8:orgid:", "8:orgid:cal/other"] {
        assert!(transfer.begin(&me(), PEER, &leg(), &held, target, 0).is_none());
    }
    for unavailable in [None, Some("https://example.org/transfer".to_owned())] {
        let leg = LegLinks { transfer: unavailable, ..leg() };
        assert!(transfer.begin(&me(), PEER, &leg, &held, TARGET, 0).is_none());
    }
    assert!(transfer.begin(&me(), None, &leg(), &held, TARGET, 0).is_none());
    assert!(transfer.begin(&me(), PEER, &leg(), &hold(false), TARGET, 0).is_none());
    assert_eq!(transfer.phase(), Phase::Idle);
}
