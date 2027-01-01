use std::net::SocketAddr;

use tokio_tungstenite::MaybeTlsStream;
use tokio_tungstenite::tungstenite::Error as WsError;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use super::{FAILED, Failed, HANDSHAKE};

pub(super) async fn connect(
    mut socket_url: url::Url,
    skype: &str,
) -> Result<(rv_provider::socket::Socket, Option<SocketAddr>), Failed> {
    let secure = if socket_url.scheme() == "https" { "wss" } else { "ws" };
    socket_url.set_scheme(secure).map_err(|_| FAILED)?;
    let mut request = socket_url.as_str().into_client_request().map_err(|_| FAILED)?;
    request.headers_mut().insert("X-Skypetoken", skype.parse().map_err(|_| FAILED)?);
    let (socket, _) = tokio::time::timeout(HANDSHAKE, tokio_tungstenite::connect_async(request))
        .await
        .map_err(|_| FAILED)?
        .map_err(|e| match e {
            WsError::Http(answer) if [401, 403].contains(&answer.status().as_u16()) => Failed::Refused,
            _ => FAILED,
        })?;
    let peer = match socket.get_ref() {
        MaybeTlsStream::Plain(tcp) => tcp.peer_addr().ok(),
        MaybeTlsStream::Rustls(tls) => tls.get_ref().0.peer_addr().ok(),
        _ => None,
    };
    Ok((socket, peer))
}
