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

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::{SinkExt, StreamExt};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::handshake::server::Request;

    #[test]
    fn only_a_matching_upgrade_without_extra_protocols_is_accepted() {
        let key = generate_key();
        let mut headers = HeaderMap::new();
        headers.insert(CONNECTION, "keep-alive, UpGrAdE".parse().unwrap());
        headers.insert(UPGRADE, "WebSocket".parse().unwrap());
        headers.insert(SEC_WEBSOCKET_ACCEPT, derive_accept_key(key.as_bytes()).parse().unwrap());
        assert!(accepted(&headers, &key));
        assert!(!accepted(&headers, &generate_key()));
        for name in [CONNECTION, UPGRADE, SEC_WEBSOCKET_ACCEPT, SEC_WEBSOCKET_PROTOCOL, SEC_WEBSOCKET_EXTENSIONS] {
            let mut bad = headers.clone();
            bad.insert(name, "unexpected".parse().unwrap());
            assert!(!accepted(&bad, &key));
        }
        headers.append(SEC_WEBSOCKET_ACCEPT, "duplicate".parse().unwrap());
        assert!(!accepted(&headers, &key));
    }

    async fn proxy() -> (reqwest::Client, TcpListener) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy = reqwest::Proxy::all(format!("http://{}", listener.local_addr().unwrap()))
            .unwrap()
            .no_proxy(reqwest::NoProxy::from_string("127.0.0.1"));
        let http = crate::client::http_builder().http1_only().proxy(proxy).build().unwrap();
        (http, listener)
    }

    #[tokio::test]
    async fn upgrade_follows_proxy_and_bypass_and_preserves_the_peer_and_first_frame() {
        let (http, proxy) = proxy().await;
        let direct = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let local = format!("http://{}/chat", direct.local_addr().unwrap());
        for (listener, target) in [(&proxy, "http://trouter.invalid/calls"), (&direct, local.as_str())] {
            let addr = listener.local_addr().unwrap();
            let serve = async {
                let (tcp, _) = listener.accept().await.unwrap();
                let mut ws = tokio_tungstenite::accept_hdr_async(tcp, |req: &Request, response| {
                    assert_eq!(req.headers()["X-Skypetoken"], "synthetic");
                    assert_eq!(
                        req.uri().to_string(),
                        if addr == proxy.local_addr().unwrap() { target } else { "/chat" }
                    );
                    Ok(response)
                })
                .await
                .unwrap();
                ws.send(WsMessage::text("1::")).await.unwrap();
            };
            let open = async {
                let (mut socket, peer) = connect(&http, target.parse().unwrap(), "synthetic").await.unwrap();
                assert_eq!(peer, Some(addr));
                assert_eq!(socket.next().await.unwrap().unwrap(), WsMessage::text("1::"));
            };
            tokio::time::timeout(super::super::HANDSHAKE, async { tokio::join!(serve, open) }).await.unwrap();
        }
    }

    #[tokio::test]
    async fn only_origin_auth_failures_renew_the_token_and_redirects_are_not_followed() {
        let (http, listener) = proxy().await;
        for (status, expected) in
            [(401, Failed::Refused), (403, Failed::Refused), (407, FAILED), (302, FAILED), (200, FAILED)]
        {
            let serve = async {
                let (mut tcp, _) = listener.accept().await.unwrap();
                let mut lines = BufReader::new(&mut tcp).lines();
                while let Some(line) = lines.next_line().await.unwrap() {
                    if line.is_empty() {
                        break;
                    }
                }
                let reply = format!(
                    "HTTP/1.1 {status} Error\r\nLocation: http://other.invalid/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                tcp.write_all(reply.as_bytes()).await.unwrap();
            };
            let open = connect(&http, "http://trouter.invalid/chat".parse().unwrap(), "synthetic");
            let ((), result) =
                tokio::time::timeout(super::super::HANDSHAKE, async { tokio::join!(serve, open) }).await.unwrap();
            assert_eq!(result.unwrap_err(), expected);
        }
    }

    #[tokio::test]
    async fn a_refused_tunnel_gets_no_token_and_does_not_invalidate_it() {
        let (http, listener) = proxy().await;
        let serve = async {
            let (mut tcp, _) = listener.accept().await.unwrap();
            let mut lines = BufReader::new(&mut tcp).lines();
            assert_eq!(lines.next_line().await.unwrap().unwrap(), "CONNECT trouter.invalid:443 HTTP/1.1");
            while let Some(line) = lines.next_line().await.unwrap() {
                if line.is_empty() {
                    break;
                }
                assert!(!line.contains("synthetic"));
            }
            tcp.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").await.unwrap();
        };
        let open = connect(&http, "https://trouter.invalid/calls".parse().unwrap(), "synthetic");
        let ((), result) =
            tokio::time::timeout(super::super::HANDSHAKE, async { tokio::join!(serve, open) }).await.unwrap();
        assert!(matches!(result, Err(FAILED)));
    }
}
