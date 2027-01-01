use std::net::SocketAddr;

use futures_util::stream::{SplitSink, SplitStream};
use reqwest::header::{
    CONNECTION, HeaderMap, SEC_WEBSOCKET_ACCEPT, SEC_WEBSOCKET_EXTENSIONS, SEC_WEBSOCKET_KEY, SEC_WEBSOCKET_PROTOCOL,
    SEC_WEBSOCKET_VERSION, UPGRADE,
};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::{client::generate_key, derive_accept_key};
use tokio_tungstenite::tungstenite::protocol::Role;

use super::{FAILED, Failed, WsMessage};

type Connection = WebSocketStream<reqwest::Upgraded>;
pub(super) type Sink = SplitSink<Connection, WsMessage>;
pub(super) type Stream = SplitStream<Connection>;

fn accepted(headers: &HeaderMap, key: &str) -> bool {
    let token = |name, expected: &str| {
        headers
            .get_all(name)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .any(|part| part.trim().eq_ignore_ascii_case(expected))
    };
    let mut accept = headers.get_all(SEC_WEBSOCKET_ACCEPT).iter();
    token(CONNECTION, "upgrade")
        && token(UPGRADE, "websocket")
        && accept.next().is_some_and(|value| value == &derive_accept_key(key.as_bytes()))
        && accept.next().is_none()
        && !headers.contains_key(SEC_WEBSOCKET_EXTENSIONS)
        && !headers.contains_key(SEC_WEBSOCKET_PROTOCOL)
}

pub(super) async fn connect(
    http: &reqwest::Client,
    url: url::Url,
    skype: &str,
) -> Result<(Connection, Option<SocketAddr>), Failed> {
    let key = generate_key();
    let response = http
        .get(url)
        .header(CONNECTION, "Upgrade")
        .header(UPGRADE, "websocket")
        .header(SEC_WEBSOCKET_VERSION, "13")
        .header(SEC_WEBSOCKET_KEY, &key)
        .header("X-Skypetoken", skype)
        .send()
        .await
        .map_err(|_| FAILED)?;
    match response.status().as_u16() {
        101 if accepted(response.headers(), &key) => {}
        401 | 403 => return Err(Failed::Refused),
        _ => return Err(FAILED),
    }
    let peer = response.remote_addr();
    let upgraded = response.upgrade().await.map_err(|_| FAILED)?;
    let socket = WebSocketStream::from_raw_socket(upgraded, Role::Client, None).await;
    Ok((socket, peer))
}
