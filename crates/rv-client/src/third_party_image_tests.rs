use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[test]
fn routes_name_the_message_or_shelf_entry_never_a_url() {
    assert_eq!(
        card_image_path("m_1-a").as_deref(),
        Some("/api/v1/messages/m_1-a/card-image")
    );
    assert_eq!(
        sticker_image_path("s1").as_deref(),
        Some("/api/v1/stickers/s1/image")
    );
    for bad in [
        "",
        "a/b",
        "https://example.org/a.gif",
        "a b",
        &"x".repeat(129),
    ] {
        assert_eq!(card_image_path(bad), None);
        assert_eq!(sticker_image_path(bad), None);
    }
}

#[test]
fn only_the_relayed_image_types_are_accepted() {
    assert_eq!(image_media_type("image/gif"), Some("image/gif"));
    assert_eq!(image_media_type("IMAGE/WEBP; q=1"), Some("image/webp"));
    assert_eq!(image_media_type("image/svg+xml"), None);
    assert_eq!(image_media_type("text/html"), None);
}

async fn serve(reply: &'static [u8]) -> (String, tokio::task::JoinHandle<String>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        let mut buffer = [0; 1024];
        while !request.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = socket.read(&mut buffer).await.unwrap();
            if n == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..n]);
        }
        socket.write_all(reply).await.unwrap();
        socket.shutdown().await.unwrap();
        String::from_utf8_lossy(&request).into_owned()
    });
    (base, task)
}

#[tokio::test]
async fn a_card_image_is_read_from_the_server_with_the_session_bearer() {
    let (base, request) = serve(
        b"HTTP/1.1 200 OK\r\ncontent-type: image/gif\r\ncontent-length: 6\r\nconnection: close\r\n\r\nGIF89a",
    )
    .await;
    let client = NativeClient::new(&base).unwrap();
    client.update_token("token".into());
    let image = client.card_image("m1").await.unwrap();
    assert_eq!(image.bytes, b"GIF89a");
    assert_eq!(image.media_type, "image/gif");
    let request = request.await.unwrap().to_ascii_lowercase();
    assert!(request.starts_with("get /api/v1/messages/m1/card-image http/1.1"));
    assert!(request.contains("authorization: bearer token"));
}

#[tokio::test]
async fn a_sticker_image_of_another_type_is_refused() {
    let (base, request) = serve(
        b"HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: 2\r\nconnection: close\r\n\r\nhi",
    )
    .await;
    let client = NativeClient::new(&base).unwrap();
    client.update_token("token".into());
    assert!(matches!(
        client.sticker_image("s1").await,
        Err(Error::InvalidImage)
    ));
    assert!(
        request
            .await
            .unwrap()
            .starts_with("GET /api/v1/stickers/s1/image ")
    );
}

#[tokio::test]
async fn no_request_leaves_for_an_invalid_id() {
    let client = NativeClient::new("http://127.0.0.1:9").unwrap();
    client.update_token("token".into());
    assert!(matches!(
        client.card_image("../x").await,
        Err(Error::InvalidUrl)
    ));
}
