//! Where an account's database lives and how its session starts, whichever
//! kind of server it speaks to.

use std::path::PathBuf;

use rv_core::provider::Chat;
use rv_core::session::{Session, SessionInfo};

use crate::secrets;

pub fn data_dir() -> PathBuf {
    let dir = glib::user_data_dir().join("rocket-vibe-rs");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn database_path(info: &SessionInfo) -> PathBuf {
    // A WhatsApp account keeps its own sealed state (`whatsapp::state_location`).
    if let Some(state) = rv_core::whatsapp::state_id(&info.base_url) {
        return rv_core::whatsapp::state_location(&data_dir(), state).0;
    }
    if info.native.is_some() {
        return data_dir().join(rv_core::native::database_name(info));
    }
    let url: url::Url = info.base_url.parse().expect("base URL");
    let host = match url.port() {
        Some(port) => format!("{}_{port}", url.host_str().unwrap_or_default()),
        None => url.host_str().unwrap_or_default().to_owned(),
    };
    data_dir().join(format!("{host}-{}.sqlite", info.user_id))
}

/// An account's session, on the runtime: Rocket.Chat, Mattermost and kChat
/// unlock their encrypted rooms with the key the keychain kept.
pub fn start_chat(info: &SessionInfo) -> Result<Chat, String> {
    if rv_core::whatsapp::is_whatsapp(info) {
        let session = rv_core::whatsapp_session::WaSession::start(
            info.clone(),
            rv_core::whatsapp::Runner::from_env(),
            data_dir(),
            secrets::whatsapp_keys(),
        );
        return Ok(session.into());
    }
    let path = database_path(info);
    if info.native.is_some() {
        return rv_core::native::NativeSession::start_with_credentials(
            info.clone(),
            &path,
            Some(secrets::native_credentials()),
        )
        .map(Chat::from)
        .map_err(|e| e.to_string());
    }
    let session = Session::start(info.clone(), &path).map_err(|e| e.to_string())?;
    if info.teams.is_some() {
        session.set_keep_online(rv_core::keep_online::kept(&crate::config_dir(), &secrets::account_key(info)));
    }
    let resumed = session.clone();
    tokio::spawn(async move {
        if let Some(jwk) = secrets::e2e_key(&resumed.info).await {
            resumed.e2e_resume(&jwk);
        }
    });
    Ok(session.into())
}
