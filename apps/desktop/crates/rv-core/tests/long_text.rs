mod common;

use std::time::Duration;

use common::{FakeHttp, Request, Response, dropped, respond};
use rv_core::long_text::MessageLimit;
use rv_core::session::{Session, SessionInfo};
use rv_core::uploads::Refusal;

fn info(url: &str) -> SessionInfo {
    SessionInfo {
        base_url: url.to_owned(),
        user_id: "me".into(),
        username: "me".into(),
        auth_token: "tok".into(),
        native: None,
        mattermost: None,
        slack: None,
        teams: None,
    }
}

fn server(types: &'static str) -> impl Fn(&Request) -> Response {
    move |request| {
        let path = request.path();
        if path.ends_with("/settings.public") {
            respond(
                200,
                &format!(
                    r#"{{"success":true,"settings":[{{"_id":"FileUpload_MediaTypeWhiteList","value":"{types}"}},{{"_id":"Message_MaxAllowedSize","value":5000}}]}}"#
                ),
            )
        } else if path.ends_with("/websocket") || path.contains("/rooms.media") {
            dropped()
        } else {
            respond(200, r#"{"success":true}"#)
        }
    }
}

const LINK: &str = "[ ](https://chat.example.org/channel/general?msg=abc)";

async fn wait_for_limit(session: &Session) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while session.store.message_limit().is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the session reads the server's limit");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_send_over_the_limit_goes_as_a_file() {
    let server = FakeHttp::start(server("")).await;
    let dir = tempfile::tempdir().unwrap();
    let session = Session::start(info(server.url.as_str()), &dir.path().join("account.sqlite")).unwrap();
    wait_for_limit(&session).await;
    let words = "é".repeat(5001);
    let text = format!("{LINK} {words}");
    let limit = MessageLimit { units: 5000, as_file: true };
    assert_eq!(session.too_long("room", &text), Some(limit));
    assert_eq!(session.too_long("room", &"é".repeat(5000)), None);
    assert_eq!(session.too_long("room", &"\u{1F600}".repeat(2501)), Some(limit));

    let id = session.outbox.enqueue("room", &text, Some("root"));
    assert_eq!(session.failed_too_long(&id), None, "still on its way");
    session.store.write(|w| w.mark_outbox_failed(&id, "refused"));
    assert_eq!(session.failed_too_long(&id), Some(limit));
    session.resend_as_file(&id, &dir.path().join("outgoing")).await.unwrap();

    let queued = session.store.uploads("room");
    assert_eq!(queued.len(), 1);
    assert_eq!((queued[0].name.as_str(), queued[0].mime.as_str()), ("message.txt", "text/plain"));
    assert_eq!((queued[0].caption.as_deref(), queued[0].tmid.as_deref()), (Some(LINK), Some("root")));
    assert_eq!(std::fs::read_to_string(&queued[0].path).unwrap(), words);
    assert!(session.store.messages_by_id(std::slice::from_ref(&id)).is_empty());
    assert!(session.store.failed_outbox(&id).is_none());
    session.shutdown();
    session.store.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_file_leaves_the_failed_send() {
    let server = FakeHttp::start(server("image/*")).await;
    let dir = tempfile::tempdir().unwrap();
    let session = Session::start(info(server.url.as_str()), &dir.path().join("account.sqlite")).unwrap();
    wait_for_limit(&session).await;
    let id = session.outbox.enqueue("room", "long", None);
    session.store.write(|w| w.mark_outbox_failed(&id, "refused"));
    let outgoing = dir.path().join("outgoing");
    let refused = session.resend_as_file(&id, &outgoing).await;
    assert_eq!(refused, Err(Refusal::TypeNotAllowed { mime: "text/plain".into() }));
    assert!(session.store.failed_outbox(&id).is_some());
    assert!(session.store.uploads("room").is_empty());
    assert_eq!(std::fs::read_dir(&outgoing).unwrap().count(), 0);
    session.shutdown();
    session.store.close();
}
