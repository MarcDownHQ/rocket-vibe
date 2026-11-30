use super::*;
use rv_protocol::{
    CreateRoom,
    social::{SaveSticker, SendImage},
};
use sqlx::PgPool;

struct Fixture {
    app: App,
    owner: auth::Account,
    stranger: auth::Account,
    hash: String,
    room: String,
}
async fn account(app: &App, name: &str) -> (auth::Account, String) {
    auth::create_user(app, name, "test-password-2026".into(), false)
        .await
        .unwrap();
    let session = auth::login(app, name.into(), "test-password-2026".into())
        .await
        .unwrap();
    let hash = auth::hash_token(&session.token);
    (auth::authenticate(app, &hash).await.unwrap(), hash)
}
async fn fixture(pool: PgPool) -> Fixture {
    let app = App::from_pool(pool).await.unwrap();
    let (owner, hash) = account(&app, "owner").await;
    let (stranger, _) = account(&app, "stranger").await;
    let room = crate::store::create_room(
        &app,
        &owner,
        CreateRoom {
            name: "Cards".into(),
            private: true,
            operation_id: Some("card-room".into()),
            voice: false,
        },
    )
    .await
    .unwrap()
    .id;
    Fixture {
        app,
        owner,
        stranger,
        hash,
        room,
    }
}
fn known(url: &str) -> &'static [u8] {
    remember(
        url,
        Some(Image {
            bytes: Bytes::from_static(b"GIF89a-card"),
            media_type: "image/gif",
        }),
    );
    b"GIF89a-card"
}
async fn body(response: Response) -> Bytes {
    axum::body::to_bytes(response.into_body(), 1024)
        .await
        .unwrap()
}

#[sqlx::test]
async fn serves_a_card_image_to_members_only(pool: PgPool) {
    let f = fixture(pool).await;
    let url = "https://cards.example/member.gif";
    let expected = known(url);
    let message = crate::social::image(
        &f.app,
        &f.owner,
        &f.room,
        SendImage {
            operation_id: "card-image".into(),
            title: "Card".into(),
            url: url.into(),
            reply_to: None,
        },
    )
    .await
    .unwrap();
    let response = card_response(&f.app, &f.owner, &f.hash, &message.id)
        .await
        .unwrap();
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/gif");
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        response.headers()[header::X_CONTENT_TYPE_OPTIONS],
        "nosniff"
    );
    assert_eq!(body(response).await, expected);
    let refused = card_response(&f.app, &f.stranger, &f.hash, &message.id)
        .await
        .unwrap_err();
    assert_eq!(refused.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn names_no_image_for_other_messages(pool: PgPool) {
    let f = fixture(pool).await;
    let plain = crate::store::send(
        &f.app,
        &f.owner,
        &f.room,
        rv_protocol::SendMessage {
            operation_id: "plain".into(),
            text: "https://cards.example/plain.gif".into(),
            reply_to: None,
            also_in_room: false,
            quotes: vec![],
            files: vec![],
            cards: vec![],
        },
    )
    .await
    .unwrap();
    for id in [plain.id.as_str(), "unknown-message", "../stickers"] {
        let refused = card_response(&f.app, &f.owner, &f.hash, id)
            .await
            .unwrap_err();
        assert_eq!(refused.status, StatusCode::NOT_FOUND, "{id}");
    }
}

#[sqlx::test]
async fn serves_a_shelf_sticker_to_its_owner_only(pool: PgPool) {
    let f = fixture(pool).await;
    let url = "https://cards.example/shelf.gif";
    let expected = known(url);
    crate::social::save_sticker(
        &f.app,
        &f.owner,
        SaveSticker {
            operation_id: "shelf-sticker".into(),
            name: "Shelf".into(),
            url: url.into(),
        },
    )
    .await
    .unwrap();
    let response = sticker_response(&f.app, &f.owner, "shelf-sticker")
        .await
        .unwrap();
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/gif");
    assert_eq!(body(response).await, expected);
    let refused = sticker_response(&f.app, &f.stranger, "shelf-sticker")
        .await
        .unwrap_err();
    assert_eq!(refused.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_refused_image_is_remembered_and_the_cache_stays_bounded() {
    let refused = "https://127.0.0.1/blocked.png";
    assert_eq!(
        fetched(refused).await.err().unwrap().status,
        StatusCode::BAD_GATEWAY
    );
    assert!(matches!(cached(refused), Some(None)));
    let large = Bytes::from(vec![0u8; 3 * 1024 * 1024]);
    for index in 0..16 {
        remember(
            &format!("https://bounded.example/{index}.png"),
            Some(Image {
                bytes: large.clone(),
                media_type: "image/png",
            }),
        );
    }
    let total: usize = CACHE
        .lock()
        .unwrap()
        .values()
        .filter_map(|entry| entry.image.as_ref())
        .map(|image| image.bytes.len())
        .sum();
    assert!(total <= CACHE_BYTES);
}
