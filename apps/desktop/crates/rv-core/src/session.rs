//! A logged-in session: REST, DDP, store, sync and outbox wired together,
//! plus the reconnection loop. Everything a UI needs, nothing it draws.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use url::Url;

use crate::actions::{self, ServerSettings};
use crate::call_record::{By, CallRecord, Direction, Fact};
use crate::completion;
use crate::ddp::{self, DdpEvent, DdpHandle, State, Timeouts};
use crate::live;
use crate::long_text::MessageLimit;
use crate::mattermost::socket::{self as live_socket, LiveEvent, LiveHandle};
use crate::mattermost::{self, Flavor};
use crate::rocketchat;
use crate::{info, media, members};

const UPDATE_AVATAR: &str = "updateAvatar";
use crate::media::MediaCache;
use crate::outbox::Outbox;
use crate::rest::{CallOptions, Credentials, RestClient, RestError, TwoFactorCode};
use crate::store::Store;
use crate::sync::Backend;
use crate::sync::{
    BULK_DELETION, HistoryPage, MY_MESSAGES, STREAM_NOTIFY_ROOM, STREAM_NOTIFY_USER, STREAM_ROOM_MESSAGES, SyncEngine,
    bulk_deleted_room,
};
use crate::thread_inbox;
use crate::uploads::{self, Uploads};

const MAX_RECONNECT_DELAY_MS: u64 = 30_000;
/// Others besides me in a group DM: Mattermost's fixed 8 members, Rocket.Chat's
/// default `DirectMesssage_maxUsers`.
pub const GROUP_DM_MAX: usize = 7;
/// Slack expires a typing frame on its own: one every few seconds keeps it up.
const TYPING_EVERY: Duration = Duration::from_secs(3);
/// How long a Teams call rings here when nothing says it stopped: its push
/// for a caller who gives up was not seen.
const TEAMS_RING_MS: i64 = 60_000;
/// The messages of one conversation counted after a gap, at most.
const MISSED_READ: i64 = 50;
/// How often Teams presence is read again besides its pushes.
const TEAMS_PRESENCE_EVERY: Duration = Duration::from_secs(120);

#[derive(Clone, PartialEq, Eq)]
pub struct SessionInfo {
    pub base_url: String,
    pub user_id: String,
    pub username: String,
    pub auth_token: String,
    /// None for legacy Rocket.Chat accounts; pinned for the native pilot.
    pub native: Option<crate::native::Identity>,
    /// Set for a Mattermost or kChat account.
    pub mattermost: Option<crate::mattermost::Flavor>,
    /// Set for a Slack account: its team and `d` cookie.
    pub slack: Option<crate::slack::SlackAccount>,
    /// Set for a Teams account: its tenant and refresh token.
    pub teams: Option<crate::teams::TeamsAccount>,
}

impl std::fmt::Debug for SessionInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionInfo")
            .field("base_url", &self.base_url)
            .field("user_id", &self.user_id)
            .field("username", &self.username)
            .field("auth_token", &"[redacted]")
            .field("native", &self.native)
            .field("mattermost", &self.mattermost)
            .field("slack", &self.slack)
            .field("teams", &self.teams)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Offline,
    Connecting,
    Online,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    Connection(Connection),
    /// The server refused our token: the session is over.
    Expired,
    /// Calls stopped reaching this account, or reach it again: `Session::calls_lost`.
    CallsLost,
    /// Who types in this room changed.
    Typing(String),
    /// Someone's presence changed.
    Presence,
    /// An upload of this room progressed.
    Upload(String),
    /// Images changed: someone's photo, or the list of custom emoji.
    Avatar,
    /// Encrypted rooms were unlocked or locked again.
    E2e,
    /// A new message from someone else that my notification preference wants shown.
    Incoming(Box<crate::notify::Incoming>),
    /// The call ringing here changed: `Session::incoming_call`.
    CallRing,
    /// The account's threads changed; with the thread that just got a reply I
    /// have not read.
    Threads(Option<String>),
    /// What the server told me alone in a room: a slash command's answer, a
    /// Mattermost "visible only to you" post with its cards (`attachments`)
    /// and the id their buttons are pressed through.
    Private {
        rid: String,
        text: String,
        attachments: Option<String>,
        post_id: Option<String>,
    },
}

/// How a discussion's card reaches its room ([`Session::open_discussion`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscussionAccess {
    /// In my list already: open it.
    Listed,
    /// A public one, joined just now and listed: open it.
    Joined,
    /// A private one I am not in: for its members only.
    MembersOnly,
}

pub fn normalize_server(input: &str) -> Option<Url> {
    let input = input.trim().trim_end_matches('/');
    let with_scheme = if input.contains("://") { input.to_owned() } else { format!("https://{input}") };
    Url::parse(&with_scheme).ok().filter(|u| u.host_str().is_some())
}

fn websocket_url(base: &Url) -> Url {
    let mut url = base.clone();
    let scheme = if base.scheme() == "http" { "ws" } else { "wss" };
    url.set_scheme(scheme).expect("ws scheme");
    url.set_path(&format!("{}/websocket", base.path().trim_end_matches('/')));
    url
}

/// For the `password` 2FA method the server wants the SHA-256 hex of the password.
pub fn two_factor_code(method: &str, input: &str) -> TwoFactorCode {
    let code = if method == "password" {
        Sha256::digest(input.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
    } else {
        input.trim().to_owned()
    };
    TwoFactorCode { code, method: method.to_owned() }
}

pub async fn login(
    server: &Url,
    user: &str,
    password: &str,
    two_factor: Option<TwoFactorCode>,
) -> Result<SessionInfo, RestError> {
    login_as(server, crate::native::ServerKind::Auto, user, password, two_factor).await
}

/// `login` under the user's choice of server kind (`native::probe_as`).
/// Slack, never found by probing, takes the `xoxc` token as `user` and the
/// `d` cookie as `password`.
pub async fn login_as(
    server: &Url,
    kind: crate::native::ServerKind,
    user: &str,
    password: &str,
    two_factor: Option<TwoFactorCode>,
) -> Result<SessionInfo, RestError> {
    use crate::native::ServerKind;
    if kind == ServerKind::Slack {
        return crate::slack::login(user, password, None).await;
    }
    if kind == ServerKind::Teams {
        return Err(crate::slack::not_supported("Teams password sign-in"));
    }
    if kind == ServerKind::Kchat || (kind == ServerKind::Auto && mattermost::is_kchat_host(server)) {
        return mattermost::login_kchat(server, password).await;
    }
    if kind == ServerKind::Mattermost {
        return mattermost::login(server, user, password, two_factor).await;
    }
    if let Some(discovery) = crate::native::probe_as(server, kind).await.map_err(crate::native::rest_error)? {
        return crate::native::login(server, &discovery, user, password).await.map_err(crate::native::rest_error);
    }
    if kind == ServerKind::Auto && mattermost::probe(server).await.is_some() {
        return mattermost::login(server, user, password, two_factor).await;
    }
    let rest = RestClient::new(server.clone());
    let options = CallOptions {
        anonymous: true,
        two_factor,
        body: Some(json!({"user": user, "password": password})),
        ..Default::default()
    };
    let response = rest.post("login", options).await?;
    let data = response.get("data").unwrap_or(&Value::Null);
    let field = |pointer: &str| data.pointer(pointer).and_then(Value::as_str).unwrap_or_default().to_owned();
    let info = SessionInfo {
        mattermost: None,
        slack: None,
        teams: None,
        base_url: server.to_string().trim_end_matches('/').to_owned(),
        user_id: field("/userId"),
        username: field("/me/username"),
        auth_token: field("/authToken"),
        native: None,
    };
    if info.auth_token.is_empty() || info.user_id.is_empty() {
        return Err(RestError {
            status: 200,
            message: "Unexpected login response.".into(),
            error: None,
            error_type: None,
            understood: false,
            two_factor: None,
            request_id: None,
            retry_after: None,
            details: None,
            nothing_sent: false,
        });
    }
    Ok(info)
}

/// `users.2fa.sendEmailCode`: needed when the email challenge says no code was generated yet.
pub async fn request_email_code(server: &Url, user: &str) -> Result<(), RestError> {
    let rest = RestClient::new(server.clone());
    let options = CallOptions { anonymous: true, body: Some(json!({"emailOrUsername": user})), ..Default::default() };
    rest.post("users.2fa.sendEmailCode", options).await.map(|_| ())
}

pub struct Session {
    pub info: SessionInfo,
    pub store: Arc<Store>,
    pub rest: RestClient,
    pub sync: Arc<SyncEngine>,
    pub outbox: Arc<Outbox>,
    pub media: Arc<MediaCache>,
    pub uploads: Arc<Uploads>,
    transport: Transport,
    events: broadcast::Sender<SessionEvent>,
    /// The live connection as last announced: a window switching back to an
    /// account already connected reads it, no change being announced then.
    connection: Mutex<Connection>,
    calls_lost: AtomicBool,
    current_room: Mutex<Option<(String, String)>>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
    /// The runtime the session was made on: the UI thread calls in from outside it.
    runtime: tokio::runtime::Handle,
    /// Set by `shutdown`: a reconnection timer never reopens a session closed
    /// while it slept.
    closed: AtomicBool,
    settings: tokio::sync::OnceCell<ServerSettings>,
    /// `permissions.listAll` (ours only) and my global roles, fetched once.
    access: tokio::sync::OnceCell<(Vec<actions::PermissionRoles>, Vec<String>)>,
    commands: tokio::sync::OnceCell<Vec<crate::commands::Command>>,
    typing: Mutex<live::Typing>,
    /// When I last said I was typing, per room (Slack).
    typing_sent: Mutex<HashMap<String, Instant>>,
    call_available: Mutex<Option<bool>>,
    /// Who each Mattermost Calls session is, by session id: its user id.
    plugin_call_people: Mutex<HashMap<String, String>>,
    /// Photo versions learnt from `updateAvatar`, by username.
    avatars: Mutex<HashMap<String, String>>,
    /// `desktopNotifications` from `me`, kept current by set_preference.
    notification_preference: Mutex<String>,
    /// My highlight words, from `me`.
    highlights: Mutex<Vec<String>>,
    /// Open from the loss of the connection until what came meanwhile is announced.
    gap: Mutex<Option<crate::missed::Gap>>,
    /// Set by the first connection: only a later one has a gap behind it.
    connected_once: AtomicBool,
    /// None until `users.presence` answered once; it only lists who is not offline.
    presence: Mutex<live::PresenceState>,
    /// My private key once unlocked, and the room keys unwrapped with it (by key id).
    e2e: Mutex<Option<E2eUnlocked>>,
    /// Custom emoji: shortcode (name or alias) → image path.
    custom_emoji: Mutex<HashMap<String, String>>,
    custom_emoji_names: Mutex<Vec<String>>,
    once: tokio::sync::OnceCell<()>,
    /// Rooms whose edits were caught up on this connection.
    synced: Arc<Mutex<std::collections::HashSet<String>>>,
    /// Calls started in direct rooms, and the one ringing (`crate::call_ring`).
    rings: Mutex<crate::call_ring::Rings>,
    /// Pushes to the callbacks of the Teams calls placed here.
    pub(crate) teams_call_pushes: broadcast::Sender<(tokio::time::Instant, Value)>,
    /// The Teams calls ringing here that can be answered natively, by room: the
    /// call's id, its caller and what answering takes.
    pub(crate) teams_answerable: Mutex<HashMap<String, (String, String, crate::teams::frames::Answering)>>,
    /// The record of the Teams call ringing here, until it is answered or over.
    pub(crate) teams_ringing: Mutex<HashMap<String, Ringing>>,
    pub(crate) teams_calls: Arc<crate::voice::TeamsCalls>,
}

pub(crate) struct Ringing {
    pub(crate) replace: Option<crate::voice::ActiveTeamsCall>,
    call_id: String,
    pub(crate) record: CallRecord,
}

/// Exponential back-off from 1 s to `MAX_RECONNECT_DELAY_MS`, with up to 1 s of jitter.
fn reconnect_delay(attempt: u32) -> u64 {
    let base = (1000u64 << attempt.min(5)).min(MAX_RECONNECT_DELAY_MS);
    (base + fastrand::u64(0..1000)).min(MAX_RECONNECT_DELAY_MS)
}

/// Rocket.Chat's DDP, the socket of a Mattermost or kChat account, or the
/// live feed of a Slack account.
#[derive(Clone)]
enum Transport {
    Ddp(DdpHandle),
    Live(LiveHandle),
    Slack(crate::slack::live::LiveHandle),
    Teams(crate::teams::live::LiveHandle),
}

impl Transport {
    fn open(&self, token: &str) {
        match self {
            Transport::Ddp(ddp) => ddp.open(token),
            Transport::Live(live) => live.open(),
            Transport::Slack(live) => live.open(),
            Transport::Teams(live) => live.open(),
        }
    }

    fn close(&self) {
        match self {
            Transport::Ddp(ddp) => ddp.close(),
            Transport::Live(live) => live.close(),
            Transport::Slack(live) => live.close(),
            Transport::Teams(live) => live.close(),
        }
    }

    /// Mattermost pushes every event of the account: nothing to subscribe per room.
    fn subscribe(&self, name: &str, key: &str) {
        if let Transport::Live(live) = self
            && let Some(room) = key.strip_suffix(&format!("/{}", live::USER_ACTIVITY))
        {
            live.watch(Some(room));
        }
        if let Transport::Ddp(ddp) = self {
            ddp.subscribe(name, key);
        }
    }

    fn unsubscribe(&self, name: &str, key: &str) {
        if let Transport::Live(live) = self
            && key.ends_with(&format!("/{}", live::USER_ACTIVITY))
        {
            live.watch(None);
        }
        if let Transport::Ddp(ddp) = self {
            ddp.unsubscribe(name, key);
        }
    }

    async fn subscriptions_armed(&self) {
        if let Transport::Ddp(ddp) = self {
            ddp.subscriptions_armed().await;
        }
    }
}

enum Feed {
    Ddp(tokio::sync::mpsc::UnboundedReceiver<DdpEvent>),
    Live(tokio::sync::mpsc::UnboundedReceiver<LiveEvent>),
}

struct E2eUnlocked {
    key: crate::e2e::PrivateKey,
    /// The same key as its JWK, for the keychain.
    jwk: String,
    rooms: HashMap<String, (String, Vec<u8>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnlockError {
    Server(Box<RestError>),
    Key(crate::e2e::E2eError),
}

/// The server's sign-out. kChat's token belongs to Infomaniak and Slack's to
/// the browser it came from: never revoked from here, so always settled.
/// Anything but success or a refused token (offline, a 5xx while the server
/// restarts, the rate limit) is worth another try.
/// How many stored messages a room's local "Media and files" reads.
const LOCAL_ROOM_FILES: i64 = 5000;

async fn server_logout(rest: &RestClient, info: &SessionInfo) -> bool {
    if info.slack.is_some() || info.teams.is_some() {
        return true;
    }
    let answer = match info.mattermost {
        Some(Flavor::Kchat) => return true,
        Some(Flavor::Mattermost) => rest.post("users/logout", CallOptions::default()).await,
        None => rest.post("logout", CallOptions::default()).await,
    };
    answer.as_ref().map_or_else(crate::rest::is_token_rejected, |_| true)
}

/// The keychain key of a sign-out kept for replay, beside the account's own
/// (`<server>|<user id>`), so signing in again to the same account never meets
/// it, and one per session: a second sign-out of the same account kept offline
/// never replaces the first, whose token the server still honours.
pub fn pending_logout_key(account_key: &str, auth_token: &str) -> String {
    let digest: String = Sha256::digest(auth_token.as_bytes()).iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("logout|{account_key}|{digest}")
}

/// The secret kept for a sign-out to replay: the session's, marked, so that
/// neither app lists it as an account (`is_pending_logout`).
pub fn pending_logout_secret(info: &SessionInfo) -> Value {
    let mut secret = info.secret();
    secret["pendingLogout"] = json!(true);
    secret
}

pub fn is_pending_logout(secret: &Value) -> bool {
    secret.get("pendingLogout").and_then(Value::as_bool) == Some(true)
}

/// An account's REST client and sync engine over `store`, a Teams account's
/// tokens being given: requests only, no socket and no outbox.
pub(crate) fn engine(
    info: &SessionInfo,
    base: Url,
    store: Arc<Store>,
    teams: Option<Arc<crate::teams::auth::Tokens>>,
) -> (RestClient, Arc<SyncEngine>) {
    let rest = match (&info.slack, info.mattermost) {
        _ if teams.is_some() => RestClient::teams(base),
        (Some(account), _) => crate::slack::client(info, account),
        (None, Some(flavor)) => mattermost::client(base, Some(flavor)),
        (None, None) => RestClient::new(base),
    };
    rest.set_credentials(Some(Credentials { auth_token: info.auth_token.clone(), user_id: info.user_id.clone() }));
    let (me, uid) = (&info.username, &info.user_id);
    let sync = Arc::new(match (teams, &info.slack, info.mattermost) {
        (Some(tokens), ..) => SyncEngine::for_teams(store, rest.clone(), tokens, me, uid),
        (None, Some(_), _) => SyncEngine::for_slack(store, rest.clone(), me, uid),
        (None, None, Some(flavor)) => SyncEngine::for_mattermost(store, rest.clone(), me, uid, flavor),
        (None, None, None) => SyncEngine::new(store, rest.clone(), me, uid),
    });
    (rest, sync)
}

impl Session {
    /// Must run inside a tokio runtime.
    /// A sign-out the network interrupted, replayed from the session kept
    /// aside: true once settled, so the entry can go.
    pub async fn replay_logout(info: &SessionInfo) -> bool {
        // A WhatsApp unlink is never deferred: there is no server sign-out to replay.
        if crate::whatsapp::is_whatsapp(info) {
            return true;
        }
        if info.slack.is_some() || info.teams.is_some() {
            return true;
        }
        let Ok(base) = info.base_url.parse::<Url>() else { return true };
        let rest = match info.mattermost {
            Some(flavor) => mattermost::client(base, Some(flavor)),
            None => RestClient::new(base),
        };
        rest.set_credentials(Some(Credentials { auth_token: info.auth_token.clone(), user_id: info.user_id.clone() }));
        server_logout(&rest, info).await
    }

    pub fn start(info: SessionInfo, db_path: &Path) -> rusqlite::Result<Arc<Session>> {
        // A native or WhatsApp account must never enter the Rocket.Chat REST/DDP engine.
        if info.native.is_some() || crate::whatsapp::is_whatsapp(&info) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let teams = crate::teams::session(&info).map(|session| crate::teams::auth::Tokens::new(&session));
        static CALLS: std::sync::LazyLock<Arc<crate::voice::TeamsCalls>> = std::sync::LazyLock::new(Arc::default);
        Self::start_with_calls(info, db_path, teams, CALLS.clone())
    }

    /// An independent client with its own call state and supplied Teams tokens.
    pub fn start_on(
        info: SessionInfo,
        db_path: &Path,
        teams: Option<Arc<crate::teams::auth::Tokens>>,
    ) -> rusqlite::Result<Arc<Session>> {
        Self::start_with_calls(info, db_path, teams, Arc::default())
    }

    fn start_with_calls(
        info: SessionInfo,
        db_path: &Path,
        teams: Option<Arc<crate::teams::auth::Tokens>>,
        teams_calls: Arc<crate::voice::TeamsCalls>,
    ) -> rusqlite::Result<Arc<Session>> {
        let base: Url = info.base_url.parse().expect("stored base URL");
        let store = Arc::new(Store::open(db_path)?);
        let flavor = info.mattermost;
        let (rest, sync) = engine(&info, base.clone(), store.clone(), teams.clone());
        let outbox = Arc::new(Outbox::new(store.clone(), rest.clone(), sync.clone(), &info.user_id, &info.username));
        let (transport, incoming) = match (info.slack.as_ref(), flavor) {
            _ if teams.is_some() => {
                let (live, events) = crate::teams::live::spawn(teams.clone().expect("Teams tokens"));
                (Transport::Teams(live), Feed::Live(events))
            }
            (Some(account), _) => {
                let (live, events) = crate::slack::live::spawn(
                    rest.clone(),
                    account.team_id.clone(),
                    info.user_id.clone(),
                    account.cookie.clone(),
                );
                (Transport::Slack(live), Feed::Live(events))
            }
            (None, Some(flavor)) => {
                let dialect = if flavor == Flavor::Kchat {
                    live_socket::Dialect::Kchat
                } else {
                    live_socket::Dialect::Mattermost
                };
                let (live, events) = live_socket::spawn(dialect, rest.clone(), info.auth_token.clone());
                (Transport::Live(live), Feed::Live(events))
            }
            (None, None) => {
                let (ddp, ddp_events) = ddp::spawn(websocket_url(&base), Timeouts::default());
                ddp.subscribe(STREAM_NOTIFY_USER, &format!("{}/subscriptions-changed", info.user_id));
                ddp.subscribe(STREAM_NOTIFY_USER, &format!("{}/rooms-changed", info.user_id));
                ddp.subscribe(STREAM_NOTIFY_USER, &format!("{}/{}", info.user_id, live::PRIVATE_MESSAGE));
                ddp.subscribe(STREAM_ROOM_MESSAGES, MY_MESSAGES);
                ddp.subscribe(live::STREAM_NOTIFY_LOGGED, live::USER_STATUS);
                ddp.subscribe(live::STREAM_NOTIFY_LOGGED, UPDATE_AVATAR);
                (Transport::Ddp(ddp), Feed::Ddp(ddp_events))
            }
        };
        let (events, _) = broadcast::channel(32);

        let media = Arc::new(match sync.backend() {
            Backend::Mattermost(mm) => MediaCache::for_mattermost(rest.clone(), mm.directory.clone()),
            Backend::Slack(slack) => MediaCache::for_slack(rest.clone(), slack.directory.clone()),
            Backend::Teams(teams) => MediaCache::for_teams(rest.clone(), teams.clone()),
            Backend::RocketChat => MediaCache::new(rest.clone()),
        });
        let uploads = Arc::new(Uploads::new(store.clone(), rest.clone(), sync.clone()));
        let session = Arc::new(Session {
            info,
            store,
            rest,
            sync,
            outbox,
            media,
            uploads,
            transport,
            events,
            connection: Mutex::new(Connection::Offline),
            calls_lost: AtomicBool::new(false),
            current_room: Mutex::new(None),
            tasks: Mutex::default(),
            runtime: tokio::runtime::Handle::current(),
            closed: AtomicBool::new(false),
            settings: tokio::sync::OnceCell::new(),
            access: tokio::sync::OnceCell::new(),
            commands: tokio::sync::OnceCell::new(),
            typing: Mutex::default(),
            typing_sent: Mutex::default(),
            call_available: Mutex::default(),
            plugin_call_people: Mutex::default(),
            avatars: Mutex::default(),
            notification_preference: Mutex::new("default".to_owned()),
            highlights: Mutex::default(),
            gap: Mutex::default(),
            connected_once: AtomicBool::new(false),
            rings: Mutex::default(),
            teams_call_pushes: broadcast::channel(1024).0,
            teams_answerable: Mutex::default(),
            teams_ringing: Mutex::default(),
            teams_calls,
            e2e: Mutex::default(),
            custom_emoji: Mutex::default(),
            custom_emoji_names: Mutex::default(),
            once: tokio::sync::OnceCell::new(),
            synced: Arc::default(),
            presence: Mutex::default(),
        });
        let weak = Arc::downgrade(&session);
        session.outbox.set_encryptor(move |rid, payload| weak.upgrade()?.encrypt(rid, payload));
        let weak = Arc::downgrade(&session);
        session.uploads.set_encryptor(move |rid, payload| weak.upgrade()?.encrypt(rid, payload));
        let listener = match incoming {
            Feed::Ddp(events) => tokio::spawn(Self::listen(Arc::downgrade(&session), events)),
            Feed::Live(events) => tokio::spawn(Self::listen_live(Arc::downgrade(&session), events)),
        };
        let watcher = tokio::spawn(Self::watch_token(Arc::downgrade(&session), session.rest.token_rejected()));
        let progress = tokio::spawn(Self::forward_uploads(Arc::downgrade(&session), session.uploads.changes()));
        session.tasks.lock().unwrap().extend([listener, watcher, progress]);
        if matches!(session.backend(), Backend::Teams(_)) {
            let presence = tokio::spawn(Self::refresh_presence(Arc::downgrade(&session)));
            let retries = tokio::spawn(Outbox::keep_retrying(Arc::downgrade(&session.outbox)));
            session.tasks.lock().unwrap().extend([presence, retries]);
        }
        if let Some(teams) = teams {
            let refused = tokio::spawn(Self::watch_teams(Arc::downgrade(&session), teams.refused()));
            session.tasks.lock().unwrap().push(refused);
        }

        if let (Backend::Teams(teams), Transport::Teams(live)) = (session.backend(), &session.transport) {
            teams.set_live(Some(live.clone()));
        }
        session.transport.open(&session.info.auth_token);
        // The read the user sees: not sequenced behind the socket negotiation.
        session.spawn_catch_up();
        Ok(session)
    }

    /// Which server family this session speaks to; match on it, exhaustively.
    pub(crate) fn backend(&self) -> Backend<'_> {
        self.sync.backend()
    }

    pub fn events(&self) -> broadcast::Receiver<SessionEvent> {
        self.events.subscribe()
    }

    /// The live connection now (`SessionEvent::Connection` announces its changes).
    pub fn connection(&self) -> Connection {
        *self.connection.lock().unwrap()
    }

    /// Whether the account is connected and calls still do not reach it
    /// (`SessionEvent::CallsLost` announces its changes).
    pub fn calls_lost(&self) -> bool {
        self.calls_lost.load(Ordering::SeqCst) && self.connection() == Connection::Online
    }

    pub fn current_room(&self) -> Option<(String, String)> {
        self.current_room.lock().unwrap().clone()
    }

    async fn listen(session: std::sync::Weak<Session>, mut events: tokio::sync::mpsc::UnboundedReceiver<DdpEvent>) {
        let mut attempt: u32 = 0;
        while let Some(event) = events.recv().await {
            let Some(s) = session.upgrade() else { return };
            match event {
                DdpEvent::Changed { collection, key, args } => s.apply_live(&collection, &key, &args),
                DdpEvent::State(state) => {
                    let c = match state {
                        State::Authenticated => Connection::Online,
                        State::Closed => Connection::Offline,
                        _ => Connection::Connecting,
                    };
                    *s.connection.lock().unwrap() = c;
                    let _ = s.events.send(SessionEvent::Connection(c));
                }
                DdpEvent::Authenticated => {
                    attempt = 0;
                    s.connected_once.store(true, Ordering::SeqCst);
                    s.synced.lock().unwrap().clear();
                    // The read that GUARANTEES: started once the server armed our
                    // subscriptions, so nothing falls between the two transports.
                    let s2 = s.clone();
                    tokio::spawn(async move {
                        s2.transport.subscriptions_armed().await;
                        s2.catch_up().await;
                    });
                }
                DdpEvent::Lost => {
                    s.connection_lost();
                    s.reconnect_after(reconnect_delay(attempt));
                    attempt += 1;
                }
            }
        }
    }

    async fn listen_live(
        session: std::sync::Weak<Session>,
        mut events: tokio::sync::mpsc::UnboundedReceiver<LiveEvent>,
    ) {
        let mut attempt: u32 = 0;
        // Applying a chat event may read the server: a ring behind it cannot wait.
        let (teams_chat, queue) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(Self::apply_teams(session.clone(), queue));
        while let Some(event) = events.recv().await {
            let Some(s) = session.upgrade() else { return };
            match event {
                LiveEvent::Event { name, data, broadcast } => match s.backend() {
                    Backend::Slack(_) => s.apply_slack(&name, &data).await,
                    Backend::Teams(_) if name == crate::teams::live::CALL_EVENT => s.teams_call(&data),
                    Backend::Teams(_) if name == crate::teams::live::CALL_AGENT_EVENT => {
                        let _ = s.teams_call_pushes.send((tokio::time::Instant::now(), data));
                    }
                    Backend::Teams(_) if name == crate::teams::live::CALLS_LOST_EVENT => {
                        s.calls_lost.store(data == true, Ordering::SeqCst);
                        let _ = s.events.send(SessionEvent::CallsLost);
                    }
                    Backend::Teams(teams) if name == crate::teams::live::REGISTERED_EVENT => {
                        teams.set_presence_route(&data);
                        let teams = teams.clone();
                        tokio::spawn(async move {
                            teams.announce_endpoint().await;
                            s.load_presence().await;
                        });
                    }
                    Backend::Teams(_) if name == crate::teams::live::PRESENCE_EVENT => {
                        for (uid, presence) in crate::teams::service::presence_rows(&data) {
                            s.presence.lock().unwrap().update(uid, presence);
                        }
                        let _ = s.events.send(SessionEvent::Presence);
                    }
                    Backend::Teams(teams) => {
                        if let Some((rid, who, on)) = teams.typing_event(&name, &data) {
                            s.typing.lock().unwrap().apply(&rid, &who, on, Instant::now());
                            let _ = s.events.send(SessionEvent::Typing(rid.clone()));
                            if on {
                                let weak = Arc::downgrade(&s);
                                tokio::spawn(async move {
                                    tokio::time::sleep(live::TYPING_EXPIRY + Duration::from_millis(100)).await;
                                    if let Some(s) = weak.upgrade() {
                                        let _ = s.events.send(SessionEvent::Typing(rid));
                                    }
                                });
                            }
                        } else {
                            let _ = teams_chat.send((name, data));
                        }
                    }
                    _ => s.apply_mattermost(&name, &data, &broadcast).await,
                },
                LiveEvent::State(state) => {
                    if let Backend::Teams(teams) = s.backend() {
                        match state {
                            State::Authenticated => teams.set_socket(true),
                            State::Closed => teams.set_socket(false),
                            _ => {}
                        }
                    }
                    let c = match state {
                        State::Authenticated => Connection::Online,
                        State::Closed => Connection::Offline,
                        _ => Connection::Connecting,
                    };
                    *s.connection.lock().unwrap() = c;
                    let _ = s.events.send(SessionEvent::Connection(c));
                }
                LiveEvent::Authenticated => {
                    attempt = 0;
                    s.connected_once.store(true, Ordering::SeqCst);
                    tokio::spawn(async move { s.catch_up().await });
                }
                LiveEvent::Lost => {
                    s.connection_lost();
                    s.reconnect_after(reconnect_delay(attempt));
                    attempt += 1;
                }
            }
        }
    }

    async fn apply_teams(
        session: std::sync::Weak<Session>,
        mut events: tokio::sync::mpsc::UnboundedReceiver<(String, Value)>,
    ) {
        while let Some((name, data)) = events.recv().await {
            let Some(s) = session.upgrade() else { return };
            let Backend::Teams(teams) = s.backend() else { return };
            if let Some(m) = teams.apply_event(&name, &data).await
                && let Some(incoming) = s.incoming_message(&m, None)
            {
                let _ = s.events.send(SessionEvent::Incoming(Box::new(incoming)));
            }
        }
    }

    /// Reopens the transport after `delay` ms. The timer is tracked, so
    /// `shutdown` cancels it; one that raced the shutdown sees `closed` and
    /// stays shut, rather than signing a closed account back in.
    fn reconnect_after(self: &Arc<Self>, delay: u64) {
        let session = Arc::downgrade(self);
        let retry = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(delay)).await;
            if let Some(s) = session.upgrade()
                && !s.closed.load(Ordering::SeqCst)
            {
                s.transport.open(&s.info.auth_token);
            }
        });
        let mut tasks = self.tasks.lock().unwrap();
        if self.closed.load(Ordering::SeqCst) {
            retry.abort();
            return;
        }
        tasks.retain(|t| !t.is_finished());
        tasks.push(retry);
    }

    /// One Mattermost event, in arrival order: typing and presence here, the
    /// rest into the store.
    async fn apply_mattermost(self: &Arc<Self>, name: &str, data: &Value, broadcast: &Value) {
        let Backend::Mattermost(mm) = self.backend() else { return };
        let mm = mm.clone();
        let field =
            |v: &Value, key: &str| v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
        match name {
            "typing" => {
                let (Some(rid), Some(uid)) =
                    (field(broadcast, "channel_id").or_else(|| field(data, "channel_id")), field(data, "user_id"))
                else {
                    return;
                };
                if uid == self.info.user_id {
                    return;
                }
                mm.directory.ensure(&self.rest, [uid.clone()]).await;
                let user = mm.directory.username(&uid).unwrap_or(uid);
                self.typing.lock().unwrap().apply(&rid, &user, true, Instant::now());
                let _ = self.events.send(SessionEvent::Typing(rid.clone()));
                let weak = Arc::downgrade(self);
                tokio::spawn(async move {
                    tokio::time::sleep(live::TYPING_EXPIRY + Duration::from_millis(100)).await;
                    if let Some(s) = weak.upgrade() {
                        let _ = s.events.send(SessionEvent::Typing(rid));
                    }
                });
            }
            "scheduled_absence_updated" if self.info.mattermost == Some(mattermost::Flavor::Kchat) => {
                mm.state.lock().unwrap().update(data);
                let _ = self.events.send(SessionEvent::Presence);
            }
            "status_change" => {
                let presence = field(data, "status").as_deref().and_then(mattermost::actions::presence);
                if let (Some(uid), Some(presence)) = (field(data, "user_id"), presence) {
                    self.presence.lock().unwrap().update(uid, presence);
                    let _ = self.events.send(SessionEvent::Presence);
                }
            }
            "ephemeral_message" => {
                if let Some(note) = mm.ephemeral(data).await {
                    let _ = self.events.send(SessionEvent::Private {
                        rid: note.rid,
                        text: note.text,
                        attachments: note.attachments,
                        post_id: Some(note.post_id),
                    });
                }
            }
            "thread_updated" => {
                let thread = data.get("thread").and_then(|t| match t.as_str() {
                    Some(json) => serde_json::from_str(json).ok(),
                    None => Some(t.clone()),
                });
                let unread =
                    thread.as_ref().filter(|t: &&Value| t.get("unread_replies").and_then(Value::as_i64) > Some(0));
                let root = unread.and_then(|t| t.get("id")).and_then(Value::as_str).map(str::to_owned);
                let _ = self.events.send(SessionEvent::Threads(root));
            }
            "thread_read_changed" | "thread_follow_changed" => {
                let _ = self.events.send(SessionEvent::Threads(None));
            }
            _ => {
                if let Some(signal) = mm.call_signal(name, data) {
                    self.call_signal(signal);
                }
                if let Some(heard) = mm.apply_event(name, data, broadcast).await
                    && let Some(incoming) = self.incoming_message(&heard.message, heard.for_me)
                {
                    let _ = self.events.send(SessionEvent::Incoming(Box::new(incoming)));
                }
            }
        }
    }

    /// One Slack RTM frame: typing here, the rest into the store.
    async fn apply_slack(self: &Arc<Self>, name: &str, frame: &Value) {
        let Backend::Slack(slack) = self.backend() else { return };
        let slack = slack.clone();
        if matches!(name, "user_change" | "user_status_changed") {
            let raw = &frame["user"];
            if let Some(mut updated) = crate::slack::directory::User::from_json(raw) {
                if name == "user_status_changed"
                    && let Some(mut known) = slack.directory.user(&updated.id)
                {
                    known.status = updated.status;
                    updated = known;
                }
                slack.directory.remember(updated);
                let _ = self.events.send(SessionEvent::Avatar);
                let _ = self.events.send(SessionEvent::Presence);
            }
            return;
        }
        if name == "user_typing" {
            let field = |key: &str| frame.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
            let (Some(rid), Some(uid)) = (field("channel"), field("user")) else { return };
            if uid == self.info.user_id {
                return;
            }
            slack.directory.ensure(&self.rest, [uid.clone()]).await;
            let user = slack.directory.username(&uid).unwrap_or(uid);
            self.typing.lock().unwrap().apply(&rid, &user, true, Instant::now());
            let _ = self.events.send(SessionEvent::Typing(rid.clone()));
            let weak = Arc::downgrade(self);
            tokio::spawn(async move {
                tokio::time::sleep(live::TYPING_EXPIRY + Duration::from_millis(100)).await;
                if let Some(s) = weak.upgrade() {
                    let _ = s.events.send(SessionEvent::Typing(rid));
                }
            });
            return;
        }
        if name == "presence_change" || name == "manual_presence_change" {
            let Some(status) = frame.get("presence").and_then(Value::as_str).and_then(slack_presence) else { return };
            let ids: Vec<String> = match frame.get("users").and_then(Value::as_array) {
                Some(users) => users.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
                None if name == "manual_presence_change" => vec![self.info.user_id.clone()],
                None => frame.get("user").and_then(Value::as_str).map(str::to_owned).into_iter().collect(),
            };
            let mut presence = self.presence.lock().unwrap();
            ids.into_iter().for_each(|uid| presence.update(uid, status));
            drop(presence);
            let _ = self.events.send(SessionEvent::Presence);
            return;
        }
        // Read back over REST: off the frame queue, so a rate-limited read
        // never holds the messages behind it.
        if matches!(
            name,
            "reaction_added"
                | "reaction_removed"
                | "pin_added"
                | "pin_removed"
                | "im_created"
                | "channel_joined"
                | "group_joined"
                | "mpim_open"
                | "im_open"
                | "channel_unarchive"
                | "group_unarchive"
                | "pref_change"
        ) {
            let (name, frame) = (name.to_owned(), frame.clone());
            tokio::spawn(async move { slack.apply_event(&name, &frame).await });
            return;
        }
        let thread = (name == "message").then(|| crate::slack::threads::frame_root(frame)).flatten();
        if let Some(heard) = slack.apply_event(name, frame).await
            && let Some(incoming) = self.incoming_message(&heard.message, heard.for_me)
        {
            let _ = self.events.send(SessionEvent::Incoming(Box::new(incoming)));
        }
        if thread.is_some() {
            let _ = self.events.send(SessionEvent::Threads(thread));
        }
    }

    /// Says I am typing in `rid`, where the account's protocol carries it
    /// (Slack's RTM, at most every few seconds); a no-op elsewhere.
    /// Whether this account holds my status online while connected, in the
    /// background too ("Keep my status online"). Teams only: the other servers
    /// already count a connected client as online.
    pub fn set_keep_online(self: &Arc<Self>, on: bool) {
        let (Backend::Teams(teams), Transport::Teams(live)) = (self.backend(), &self.transport) else { return };
        teams.set_keep_online(on);
        live.set_keep_online(on);
        let teams = teams.clone();
        self.runtime.spawn(async move { teams.announce_endpoint().await });
    }

    pub fn keeps_online(&self) -> Option<bool> {
        match self.backend() {
            Backend::Teams(teams) => Some(teams.keeps_online()),
            _ => None,
        }
    }

    pub fn set_typing(self: &Arc<Self>, rid: &str, active: bool) {
        if let Backend::Teams(teams) = self.backend() {
            {
                let mut sent = self.typing_sent.lock().unwrap();
                if !active {
                    sent.remove(rid);
                } else {
                    let now = Instant::now();
                    if sent.get(rid).is_some_and(|at| now.duration_since(*at) < TYPING_EVERY) {
                        return;
                    }
                    sent.insert(rid.to_owned(), now);
                }
            }
            let (teams, rid) = (teams.clone(), rid.to_owned());
            self.runtime.spawn(async move {
                let _ = teams.set_typing(&rid, active).await;
            });
            return;
        }
        let mut sent = self.typing_sent.lock().unwrap();
        if !active {
            sent.remove(rid);
            return;
        }
        let now = Instant::now();
        if sent.get(rid).is_some_and(|at| now.duration_since(*at) < TYPING_EVERY) {
            return;
        }
        sent.insert(rid.to_owned(), now);
        match &self.transport {
            Transport::Slack(live) => live.typing(rid),
            Transport::Live(live) if self.info.mattermost == Some(mattermost::Flavor::Kchat) => live.typing(rid, None),
            _ => {}
        }
    }

    fn apply_live(self: &Arc<Self>, collection: &str, key: &str, args: &[Value]) {
        if collection == live::STREAM_NOTIFY_LOGGED && key == live::USER_STATUS {
            if let Some((uid, presence)) = live::presence_event(args) {
                self.presence.lock().unwrap().update(uid, presence);
                let _ = self.events.send(SessionEvent::Presence);
            }
            return;
        }
        if collection == STREAM_NOTIFY_USER && key == format!("{}/{}", self.info.user_id, live::PRIVATE_MESSAGE) {
            if let Some((rid, text)) = live::private_message(args) {
                let _ = self.events.send(SessionEvent::Private { rid, text, attachments: None, post_id: None });
            }
            return;
        }
        if collection == live::STREAM_NOTIFY_LOGGED && key == UPDATE_AVATAR {
            match info::avatar_change(args) {
                Some(info::AvatarChange::User { username, etag }) => {
                    let etag = etag.unwrap_or_else(|| media::NO_PHOTO.to_owned());
                    self.store.write(|w| w.set_dm_avatar(None, &username, &etag));
                    self.avatars.lock().unwrap().insert(username, etag);
                    let _ = self.events.send(SessionEvent::Avatar);
                }
                Some(info::AvatarChange::Room { rid, etag }) => {
                    let etag = etag.unwrap_or_else(|| media::NO_PHOTO.to_owned());
                    self.store.write(|w| w.set_room_avatar(&rid, &etag));
                }
                None => {}
            }
            return;
        }
        if collection == STREAM_NOTIFY_ROOM
            && let Some(rid) = key.strip_suffix(&format!("/{}", live::USER_ACTIVITY))
        {
            if let Some((user, typing)) = live::activity_event(args) {
                self.typing.lock().unwrap().apply(rid, &user, typing, Instant::now());
                let _ = self.events.send(SessionEvent::Typing(rid.to_owned()));
                if typing {
                    let (weak, rid) = (Arc::downgrade(self), rid.to_owned());
                    tokio::spawn(async move {
                        tokio::time::sleep(live::TYPING_EXPIRY + Duration::from_millis(100)).await;
                        if let Some(s) = weak.upgrade() {
                            let _ = s.events.send(SessionEvent::Typing(rid));
                        }
                    });
                }
            }
            return;
        }
        if collection == STREAM_ROOM_MESSAGES
            && let Some(signal) =
                args.first().and_then(crate::normalize::to_message).as_ref().and_then(crate::call_ring::signal_of)
        {
            self.call_signal(signal);
        }
        let incoming = (collection == STREAM_ROOM_MESSAGES).then(|| self.incoming(args)).flatten();
        self.sync.apply_event(collection, key, args);
        if let Some(rid) = bulk_deleted_room(collection, key, args) {
            let (sync, rid) = (self.sync.clone(), rid.to_owned());
            tokio::spawn(async move { sync.catch_up_bulk_deletion(&rid).await });
        }
        if let Some(incoming) = incoming {
            let _ = self.events.send(SessionEvent::Incoming(Box::new(incoming)));
        }
    }

    /// A message nobody showed us yet, from someone else, that the preference wants.
    fn incoming(&self, args: &[Value]) -> Option<crate::notify::Incoming> {
        let raw = args.first()?;
        let m = crate::normalize::to_message(raw)?;
        // Before the label is read: a first message from someone names them.
        self.store.write(|w| w.note_author(raw));
        if m.author_id == self.info.user_id
            || m.edited_at.is_some()
            || (m.system_type.is_some() && m.system_type.as_deref() != Some("e2e"))
            || self.store.has_message(&m.id)
        {
            return None;
        }
        self.incoming_message(&m, self.addressed(&m))
    }

    /// What Rocket.Chat's message text does not tell: a thread I follow, a
    /// highlight word of mine. Always None elsewhere, where the server says.
    fn addressed(&self, m: &crate::normalize::Message) -> Option<bool> {
        if !matches!(self.backend(), Backend::RocketChat) {
            return None;
        }
        let followed = m.thread_id.as_ref().is_some_and(|root| {
            self.store.messages_by_id(std::slice::from_ref(root)).iter().any(|r| r.followed_by(&self.info.user_id))
        });
        let highlighted =
            m.system_type.is_none() && crate::notify::highlighted(m.text.as_deref(), &self.highlights.lock().unwrap());
        (followed || highlighted).then_some(true)
    }

    fn connection_lost(&self) {
        if self.connected_once.load(Ordering::SeqCst) {
            self.open_gap();
        }
    }

    /// From here on, what the live connection does not bring is announced by
    /// `announce_missed`. A gap already open keeps its older start.
    fn open_gap(&self) {
        let rooms = self.store.rooms();
        self.gap.lock().unwrap().get_or_insert_with(|| crate::missed::Gap::new(&rooms));
    }

    /// Announces what the gap hid, once the room list is read again: one
    /// notification per conversation (`missed`).
    async fn announce_missed(&self) {
        let rooms = self.store.rooms();
        let moved: Vec<(crate::store::RoomRow, i64, bool)> = {
            let gap = self.gap.lock().unwrap();
            let Some(gap) = gap.as_ref() else { return };
            let account = self.notification_preference.lock().unwrap().clone();
            gap.moved(&rooms)
                .into_iter()
                .map(|r| (r.clone(), gap.since(&r.rid).unwrap_or(0), gap.mentioned(r)))
                .filter(|(r, _, mentioned)| {
                    let (own, silenced) = self.store.room_notifications(&r.rid);
                    match crate::notify::room_preference(&account, own.as_deref(), silenced) {
                        "all" => true,
                        "nothing" => false,
                        _ => r.kind == "d" || *mentioned || matches!(self.backend(), Backend::Teams(_)),
                    }
                })
                .take(crate::missed::ROOMS)
                .collect()
        };
        let mut found = Vec::new();
        for (room, since, mentioned) in moved {
            if self.sync.load_history(&room.rid, &room.kind, None).await.is_err() {
                continue;
            }
            let unread = if room.unread > 0 { room.unread } else { MISSED_READ };
            let limit = if since == 0 { unread } else { MISSED_READ };
            let messages: Vec<crate::normalize::Message> = self
                .store
                .messages_after(&room.rid, since, limit)
                .into_iter()
                .filter(|r| r.outbox_status.is_none())
                .map(crate::missed::message)
                .filter(|m| m.author_id != self.info.user_id)
                .filter(|m| m.system_type.as_deref().is_none_or(|kind| kind == "e2e"))
                .collect();
            let mut wanted: Vec<_> = messages.iter().filter_map(|m| self.announcement(m, self.addressed(m))).collect();
            if wanted.is_empty() && mentioned {
                wanted.extend(messages.last().and_then(|m| self.announcement(m, Some(true))));
            }
            found.extend(wanted);
        }
        let gap = {
            let mut gap = self.gap.lock().unwrap();
            if self.connection() != Connection::Online {
                return;
            }
            gap.take()
        };
        let Some(gap) = gap else { return };
        for incoming in crate::missed::gathered(found.into_iter().filter(|i| !gap.heard(&i.id))) {
            let _ = self.events.send(SessionEvent::Incoming(Box::new(incoming)));
        }
    }

    /// A new message from someone else, when my preference wants it shown.
    /// `for_me`: the server's own word on whether it is addressed to me.
    fn incoming_message(&self, m: &crate::normalize::Message, for_me: Option<bool>) -> Option<crate::notify::Incoming> {
        if let Some(gap) = self.gap.lock().unwrap().as_mut() {
            gap.hear(&m.id);
        }
        self.announcement(m, for_me)
    }

    fn announcement(&self, m: &crate::normalize::Message, for_me: Option<bool>) -> Option<crate::notify::Incoming> {
        let (room_name, kind) = self.store.room_name(&m.rid)?;
        let encrypted = m.system_type.as_deref() == Some("e2e");
        let incoming = crate::notify::Incoming {
            rid: m.rid.clone(),
            id: m.id.clone(),
            author: self.person_label(&m.author_id).or_else(|| m.author_name.clone()).unwrap_or_default(),
            room_name,
            direct: kind == "d",
            body: (!encrypted).then(|| self.spelled_mentions(crate::notify::body_of(m))),
            mentions_me: for_me.unwrap_or_else(|| crate::notify::mentions_me(m, &self.mention_self())),
            avatar: m.author_name.as_deref().filter(|u| !u.is_empty()).map(|u| self.user_avatar(u)),
            image: (!encrypted)
                .then(|| media::image_attachments(m.attachments.as_deref()).into_iter().next())
                .flatten()
                .map(|i| i.source),
        };
        let account = self.notification_preference.lock().unwrap().clone();
        let (own, silenced) = self.store.room_notifications(&m.rid);
        let preference = crate::notify::room_preference(&account, own.as_deref(), silenced);
        crate::notify::wanted(preference, &incoming).then_some(incoming)
    }

    /// Who is typing in the room right now, me left out: under my username,
    /// or my real name where the server makes clients announce that.
    pub fn typing(&self, rid: &str) -> Vec<String> {
        let mine = self.store.person_name(&self.info.user_id);
        let mut who = self.typing.lock().unwrap().who(rid, &self.info.username, Instant::now());
        // Only where the server names people by their real name: elsewhere it
        // could be someone else's username.
        if self.store.real_names() {
            who.retain(|name| Some(name) != mine.as_ref());
        }
        who
    }

    pub fn presence(&self, uid: &str) -> Option<live::Presence> {
        if let Backend::Mattermost(mm) = self.backend()
            && mm.directory.is_bot(uid)
        {
            return None;
        }
        let presence = self.presence.lock().unwrap();
        if matches!(self.backend(), Backend::Teams(_)) {
            return presence.reported(uid);
        }
        let status = presence.status(uid);
        if let Backend::Mattermost(mm) = self.backend()
            && status != Some(live::Presence::Busy)
            && mm.state.lock().unwrap().absent(uid, chrono::Utc::now().timestamp_millis())
        {
            return Some(live::Presence::Away);
        }
        status
    }

    async fn load_presence(&self) {
        let started = self.presence.lock().unwrap().revision();
        let (list, partial) = match self.backend() {
            Backend::Mattermost(mm) => {
                if self.info.mattermost == Some(mattermost::Flavor::Kchat) {
                    let _ = mm.load_absences().await;
                }
                let mut ids: Vec<String> = self.store.rooms().into_iter().filter_map(|r| r.dm_other_uid).collect();
                ids.push(self.info.user_id.clone());
                ids.sort();
                ids.dedup();
                let Ok(list) = mattermost::actions::statuses(&self.rest, &ids).await else { return };
                (list, true)
            }
            Backend::Teams(teams) => {
                let mut ids: Vec<String> = self.store.rooms().into_iter().filter_map(|r| r.dm_other_uid).collect();
                ids.retain(|uid| uid != &self.info.user_id);
                ids.sort();
                ids.dedup();
                ids.insert(0, self.info.user_id.clone());
                let mut rows = Vec::new();
                for batch in ids.chunks(100) {
                    rows.extend(teams.get_presence(batch).await);
                }
                (rows, true)
            }
            Backend::Slack(_) => {
                let Transport::Slack(live) = &self.transport else { return };
                let mut ids: Vec<String> = self.store.rooms().into_iter().filter_map(|r| r.dm_other_uid).collect();
                ids.push(self.info.user_id.clone());
                ids.sort();
                ids.dedup();
                live.presence(ids);
                let me =
                    self.rest.post("users.getPresence", CallOptions::params([("user", self.info.user_id.as_str())]));
                let Ok(me) = me.await else { return };
                let Some(status) = me.get("presence").and_then(Value::as_str).and_then(slack_presence) else { return };
                (vec![(self.info.user_id.clone(), status)], true)
            }
            Backend::RocketChat => {
                let Ok(list) = rocketchat::actions::presence(&self.rest).await else { return };
                (list, false)
            }
        };
        self.presence.lock().unwrap().snapshot(started, list, partial);
        let _ = self.events.send(SessionEvent::Presence);
    }

    /// Whether the server has a video-conference provider. A "no" is kept for
    /// the session; a network failure or a refused token says nothing about it.
    pub async fn call_available(&self) -> bool {
        match self.backend() {
            Backend::Mattermost(_) if self.info.mattermost == Some(mattermost::Flavor::Kchat) => return true,
            Backend::Mattermost(_) => {}
            Backend::Slack(_) | Backend::Teams(_) => return true,
            Backend::RocketChat => {}
        }
        if let Some(known) = *self.call_available.lock().unwrap() {
            return known;
        }
        let probe = match self.backend() {
            Backend::Mattermost(_) => mattermost::calls::version(&self.rest).await.map(|_| ()),
            _ => rocketchat::actions::video_conference(&self.rest).await.map(|_| ()),
        };
        match probe {
            Ok(_) => {
                self.call_available.lock().unwrap().replace(true);
                true
            }
            Err(e) => {
                if e.status != 0 && e.status != 401 {
                    self.call_available.lock().unwrap().replace(false);
                }
                false
            }
        }
    }

    /// Whether a call can be started in this room: the server's calls; any
    /// Teams room.
    pub async fn room_callable(&self, rid: &str) -> bool {
        if matches!(self.backend(), Backend::Teams(_)) {
            return true;
        }
        if matches!(self.backend(), Backend::Mattermost(_)) && self.info.mattermost != Some(mattermost::Flavor::Kchat) {
            return self.call_available().await && mattermost::calls::enabled(&self.rest, rid).await;
        }
        self.call_available().await
    }

    /// A person's photo, with its version when a change was announced.
    pub fn user_avatar(&self, username: &str) -> String {
        let etag = self.avatars.lock().unwrap().get(username).cloned();
        media::avatar_path(media::AvatarTarget::User(username), etag.as_deref())
    }

    pub async fn room_info(&self, rid: &str) -> Result<info::RoomInfo, RestError> {
        match self.backend() {
            Backend::Mattermost(_) => mattermost::actions::room_info(&self.rest, rid).await,
            Backend::Slack(slack) => {
                slack.room_info(rid).ok_or_else(|| RestError::incomplete("room info: unknown room"))
            }
            Backend::Teams(teams) => teams.room_info(rid).await,
            Backend::RocketChat => rocketchat::actions::room_info(&self.rest, rid).await,
        }
    }

    pub async fn room_by_name(&self, name: &str) -> Result<info::RoomInfo, RestError> {
        match self.backend() {
            Backend::Mattermost(_) => mattermost::actions::room_by_name(&self.rest, name).await,
            Backend::Slack(slack) => {
                slack.room_by_name(name).ok_or_else(|| RestError::incomplete("room info: unknown room"))
            }
            Backend::Teams(_) => Err(crate::slack::not_supported("room info")),
            Backend::RocketChat => rocketchat::actions::room_by_name(&self.rest, name).await,
        }
    }

    /// By username, or by id when `by_id`.
    pub async fn profile(&self, key: &str, by_id: bool) -> Result<info::Profile, RestError> {
        let profile = match self.backend() {
            Backend::Mattermost(mm) => return mattermost::actions::profile(&self.rest, mm, key, by_id).await,
            Backend::Slack(slack) => {
                return slack.profile(key, by_id).await.ok_or_else(|| RestError::incomplete("profile: unknown person"));
            }
            Backend::Teams(teams) => return teams.profile(key, by_id).await,
            Backend::RocketChat => rocketchat::actions::profile(&self.rest, key, by_id).await?,
        };
        self.store.write(|w| {
            let now = chrono::Utc::now().timestamp_millis();
            w.note_handle(&profile.id, &profile.username, now);
            w.note_person(&profile.id, profile.name.as_deref(), now);
        });
        if let Some(etag) = &profile.avatar_etag {
            self.store.write(|w| w.set_dm_avatar(Some(&profile.id), &profile.username, etag));
            self.avatars.lock().unwrap().insert(profile.username.clone(), etag.clone());
        }
        Ok(profile)
    }

    pub async fn search(&self, rid: &str, text: &str) -> Result<Vec<crate::normalize::Message>, RestError> {
        self.sync.search(rid, text).await
    }

    /// A page of the room's whole history for an export, never stored, and
    /// the cursor of the page before it; None at the first message.
    pub async fn export_page(
        &self,
        rid: &str,
        cursor: Option<&str>,
    ) -> Result<(Vec<crate::normalize::Message>, Option<String>), RestError> {
        let kind = match self.backend() {
            Backend::RocketChat => {
                self.store.room_kind(rid).ok_or_else(|| RestError::incomplete("export: unknown room"))?
            }
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => String::new(),
        };
        self.sync.export_page(rid, &kind, cursor).await
    }

    /// The room's "Media and files", a page from `cursor`. Rocket.Chat and
    /// Mattermost list them on the server; Slack, Teams, an encrypted
    /// Rocket.Chat room and a kChat server that refuses the search read the
    /// stored messages, in one page.
    pub async fn room_files(
        &self,
        rid: &str,
        cursor: Option<&str>,
    ) -> Result<crate::room_files::RoomFilePage, RestError> {
        let local = || {
            if cursor.is_some() {
                return crate::room_files::RoomFilePage::default();
            }
            let rows: Vec<_> =
                self.store.attachment_messages(rid, LOCAL_ROOM_FILES).into_iter().map(|r| self.open_row(r)).collect();
            crate::room_files::RoomFilePage { files: crate::room_files::of_rows(&rows), next: None }
        };
        match self.backend() {
            Backend::Mattermost(mm) => match mattermost::actions::room_files(&self.rest, mm, rid, cursor).await {
                Err(_) if mm.kchat() => Ok(local()),
                result => result,
            },
            Backend::Slack(_) | Backend::Teams(_) => Ok(local()),
            Backend::RocketChat if self.store.room_encrypted(rid) => Ok(local()),
            Backend::RocketChat => {
                let kind =
                    self.store.room_kind(rid).ok_or_else(|| RestError::incomplete("room files: unknown room"))?;
                rocketchat::actions::room_files(&self.rest, &kind, rid, cursor).await
            }
        }
    }

    /// Opens my private key with the E2E password. The password is not kept;
    /// the key is, by the app, through `e2e_export`.
    pub async fn e2e_unlock(&self, password: &str) -> Result<(), UnlockError> {
        // Rocket.Chat's E2EE only: Mattermost has no encrypted rooms.
        match self.backend() {
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => {
                return Err(UnlockError::Server(RestError::incomplete("e2e: not on this server").into()));
            }
            Backend::RocketChat => {}
        }
        let keys = self
            .rest
            .get("e2e.fetchMyKeys", CallOptions::default())
            .await
            .map_err(|e| UnlockError::Server(e.into()))?;
        let private = keys.get("private_key").and_then(Value::as_str).unwrap_or_default();
        let (key, jwk) =
            crate::e2e::unlock_private_key_jwk(private, password, &self.info.user_id).map_err(UnlockError::Key)?;
        self.unlocked_with(key, jwk);
        Ok(())
    }

    /// Unlocks with a key kept from an earlier session. False when it does not import.
    pub fn e2e_resume(&self, jwk: &str) -> bool {
        if self.e2e_unlocked() {
            return true;
        }
        let Ok(key) = crate::e2e::import_private_key(jwk) else { return false };
        self.unlocked_with(key, jwk.to_owned());
        true
    }

    /// My private key as a JWK, while unlocked.
    pub fn e2e_export(&self) -> Option<String> {
        self.e2e.lock().unwrap().as_ref().map(|u| u.jwk.clone())
    }

    fn unlocked_with(&self, key: crate::e2e::PrivateKey, jwk: String) {
        self.e2e.lock().unwrap().replace(E2eUnlocked { key, jwk, rooms: HashMap::new() });
        let _ = self.events.send(SessionEvent::E2e);
        let (outbox, uploads) = (self.outbox.clone(), self.uploads.clone());
        tokio::spawn(async move { outbox.process().await });
        tokio::spawn(async move { uploads.process().await });
    }

    pub fn e2e_lock(&self) {
        if self.e2e.lock().unwrap().take().is_some() {
            let _ = self.events.send(SessionEvent::E2e);
        }
    }

    pub fn e2e_unlocked(&self) -> bool {
        self.e2e.lock().unwrap().is_some()
    }

    /// The room's key id and AES key, when unlocked and my wrapped copy opens.
    fn room_key(&self, rid: &str) -> Option<(String, Vec<u8>)> {
        let mut guard = self.e2e.lock().unwrap();
        let unlocked = guard.as_mut()?;
        let wrapped = self.store.e2e_key(rid)?;
        let kid = crate::e2e::key_id(&wrapped).to_owned();
        if unlocked.rooms.get(rid).is_none_or(|(known, _)| *known != kid) {
            let key = crate::e2e::room_key(&wrapped, &unlocked.key).ok()?;
            unlocked.rooms.insert(rid.to_owned(), (kid, key));
        }
        unlocked.rooms.get(rid).cloned()
    }

    /// An encrypted `content` of the room in clear, when unlocked and the key fits.
    pub fn decrypt(&self, rid: &str, content: &str) -> Option<String> {
        self.decrypt_payload(rid, content).map(|p| p.text)
    }

    /// The text of an encrypted `content`, and the attachments of a file.
    pub fn decrypt_payload(&self, rid: &str, content: &str) -> Option<crate::e2e::Payload> {
        crate::e2e::decrypt_payload(content, &self.room_key(rid)?.1).ok()
    }

    /// A row as it reads: an encrypted one opened when unlocked (its text, and
    /// the attachments of a file, whose keys the media cache learns), closed
    /// when locked. My message still in the outbox keeps its own text.
    pub fn open_row(&self, mut row: crate::store::MessageRow) -> crate::store::MessageRow {
        if row.system_type.as_deref() != Some(crate::normalize::ENCRYPTED_TYPE) {
            return row;
        }
        let Some(raw) = row.encrypted_raw.as_deref() else { return row };
        let payload = self.decrypt_payload(&row.rid, raw);
        let attachments = payload.as_ref().and_then(|p| p.attachments.as_ref());
        if let Some(attachments) = attachments {
            self.media.learn_keys(attachments);
        }
        row.attachments = attachments.map(Value::to_string);
        row.text = payload.map(|p| p.text);
        row
    }

    /// A payload encrypted under the room's current key, or None while locked.
    pub fn encrypt(&self, rid: &str, payload: &Value) -> Option<Value> {
        let (kid, key) = self.room_key(rid)?;
        crate::e2e::encrypt_message(payload, &key, &kid).ok()
    }

    /// How a person shows when not by username: on Mattermost their name
    /// under the account's name format, then their custom status emoji; on
    /// Rocket.Chat their real name when the server shows real names
    /// (`UI_Use_Real_Name`). None for someone shown by username.
    pub fn person_label(&self, uid: &str) -> Option<String> {
        let mattermost = match self.backend() {
            Backend::Mattermost(mm) => mm,
            Backend::Teams(teams) => return teams.directory.name(uid),
            Backend::Slack(slack) => {
                let name = slack.directory.display_name(uid)?;
                return Some(match slack.directory.status_emoji(uid) {
                    Some(emoji) => format!("{name} {emoji}"),
                    None => name,
                });
            }
            Backend::RocketChat => return self.store.real_names().then(|| self.store.person_name(uid)).flatten(),
        };
        let directory = &mattermost.directory;
        let name = directory.display_name(uid);
        let emoji = directory.status_emoji(uid);
        if name.is_none() && emoji.is_none() {
            return None;
        }
        let name = name.or_else(|| directory.username(uid))?;
        Some(match emoji {
            Some(emoji) => format!("{name} {emoji}"),
            None => name,
        })
    }

    /// Who reacted, as the room names people: the directory's name on
    /// Mattermost and Slack, the name Rocket.Chat stored beside the username
    /// (`stored`) when it shows real names, else the username. The setting is
    /// read once, when the namer is made.
    pub fn reactor_names(&self) -> impl Fn(&str, &str) -> String + '_ {
        let real_names = self.store.real_names();
        move |username, stored| self.reactor_name_with(username, stored, real_names)
    }

    fn reactor_name_with(&self, username: &str, stored: &str, real_names: bool) -> String {
        let shown = match self.backend() {
            Backend::Mattermost(mm) => mm.directory.name_of(username),
            Backend::Slack(slack) => slack.directory.name_of(username),
            Backend::Teams(teams) => teams.directory.name(username),
            Backend::RocketChat => (real_names && !stored.is_empty()).then(|| stored.to_owned()),
        };
        shown.unwrap_or_else(|| username.to_owned())
    }

    /// The "Seen" line under my latest message of a room, where the provider
    /// tells how far the others read (Teams' consumption horizons); None elsewhere.
    pub fn read_receipt(
        &self,
        rid: &str,
        rows: &[crate::store::MessageRow],
    ) -> Option<crate::native::receipts::Receipt> {
        match self.backend() {
            Backend::Teams(teams) => {
                let direct = self.store.room_kind(rid).as_deref() == Some("d");
                teams.read_receipt(rid, rows, direct)
            }
            _ => None,
        }
    }

    /// The word a mention of me is written as: my username, my object id on Teams.
    pub fn mention_self(&self) -> String {
        match self.backend() {
            Backend::Teams(_) => {
                crate::teams::translate::mention_token(&self.info.user_id).unwrap_or(&self.info.username).to_owned()
            }
            _ => self.info.username.clone(),
        }
    }

    /// A text with Teams' mention tokens spelled as the names they stand for.
    fn spelled_mentions(&self, text: String) -> String {
        match self.backend() {
            Backend::Teams(teams) => crate::teams::translate::spell_mentions(&text, |t| teams.directory.by_token(t)),
            _ => text,
        }
    }

    /// A message's text as its edit box shows it: a Teams mention token spelled
    /// as the name it stands for, which the edit sends back as a mention.
    pub fn edit_text(&self, text: &str) -> String {
        match self.backend() {
            Backend::Teams(teams) => teams.directory.editable(text),
            _ => text.to_owned(),
        }
    }

    /// A message's words as copying them gives, without the quote they answer:
    /// on Teams, people by name and no backslash the words never had.
    pub fn copy_text(&self, text: &str) -> Option<String> {
        let words = crate::actions::copyable_text(Some(text))?;
        Some(match self.backend() {
            Backend::Teams(_) => rv_teams::marks::unescape(&self.spelled_mentions(words.to_owned())),
            _ => words.to_owned(),
        })
    }

    /// The name a mention of `username` shows: its display name on Mattermost
    /// and kChat, as their apps do, the person a Teams mention token stands
    /// for; None keeps the username.
    pub fn mention_name(&self, username: &str) -> Option<String> {
        match self.backend() {
            Backend::Mattermost(mm) => mm.directory.name_of(username),
            Backend::Teams(teams) => teams.directory.by_token(username),
            Backend::RocketChat => self.store.mention_name(username),
            _ => None,
        }
    }

    /// The account's conversation list settings, kept on the server (Mattermost and kChat).
    pub async fn sidebar_settings(&self) -> Result<mattermost::actions::SidebarSettings, RestError> {
        match self.backend() {
            Backend::RocketChat | Backend::Slack(_) | Backend::Teams(_) => {
                return Err(RestError::incomplete("sidebar settings: not on this server"));
            }
            Backend::Mattermost(_) => {}
        }
        mattermost::actions::sidebar_settings(&self.rest).await
    }

    /// The server's `preferences_changed` that follows moves the list.
    pub async fn set_sidebar_settings(
        &self,
        name_format: Option<mattermost::directory::NameFormat>,
        dm_limit: Option<usize>,
    ) -> Result<(), RestError> {
        match self.backend() {
            Backend::RocketChat | Backend::Slack(_) | Backend::Teams(_) => {
                return Err(RestError::incomplete("sidebar settings: not on this server"));
            }
            Backend::Mattermost(_) => {}
        }
        mattermost::actions::set_sidebar_settings(&self.rest, &self.info.user_id, name_format, dm_limit).await
    }

    /// A Mattermost person's custom status emoji, while it lasts.
    pub fn status_emoji(&self, uid: &str) -> Option<String> {
        match self.backend() {
            Backend::Mattermost(mm) => mm.directory.status_emoji(uid),
            Backend::Slack(slack) => slack.directory.status_emoji(uid),
            Backend::Teams(_) => None,
            Backend::RocketChat => None,
        }
    }

    /// The server path of a custom emoji's image.
    pub fn custom_emoji(&self, code: &str) -> Option<String> {
        self.custom_emoji.lock().unwrap().get(code).cloned()
    }

    /// Every custom emoji, once each, by name.
    pub fn custom_emoji_names(&self) -> Vec<String> {
        self.custom_emoji_names.lock().unwrap().clone()
    }

    /// Custom shortcodes starting with `prefix`, sorted.
    pub fn custom_emoji_codes(&self, prefix: &str) -> Vec<String> {
        let mut codes: Vec<String> =
            self.custom_emoji.lock().unwrap().keys().filter(|k| k.starts_with(prefix)).cloned().collect();
        codes.sort();
        codes
    }

    pub async fn me(&self) -> Result<crate::account::Me, RestError> {
        match self.backend() {
            Backend::Mattermost(_) => mattermost::actions::me(&self.rest).await,
            Backend::Slack(_) | Backend::Teams(_) => Err(crate::slack::not_supported("me")),
            Backend::RocketChat => rocketchat::actions::me(&self.rest).await,
        }
    }

    /// Both at once: `users.setStatus` clears whichever one is left out.
    pub async fn set_status(&self, status: &str, message: &str) -> Result<(), RestError> {
        let started = self.presence.lock().unwrap().revision();
        match self.backend() {
            Backend::Mattermost(_) => {
                mattermost::actions::set_status(&self.rest, &self.info.user_id, status, message).await?
            }
            Backend::Teams(_) => return Err(crate::slack::not_supported("status")),
            Backend::Slack(_) => {
                let profile = serde_json::json!({"status_text": message}).to_string();
                self.rest.post("users.profile.set", CallOptions::params([("profile", profile)])).await?;
                if let Some(chosen) = live::Presence::parse(status) {
                    set_slack_presence(&self.rest, chosen).await?;
                }
            }
            Backend::RocketChat => rocketchat::actions::set_status(&self.rest, status, message).await?,
        }
        if let Some(status) = live::Presence::parse(status) {
            self.confirm_activity(started, status);
        }
        Ok(())
    }

    pub async fn set_activity(&self, status: &str) -> Result<String, RestError> {
        let chosen = live::Presence::parse(status).ok_or_else(|| RestError::incomplete("Invalid activity."))?;
        let started = self.presence.lock().unwrap().revision();
        let confirmed = match self.backend() {
            Backend::Mattermost(_) => mattermost::actions::set_activity(&self.rest, &self.info.user_id, chosen).await?,
            Backend::Slack(_) => set_slack_presence(&self.rest, chosen).await?,
            Backend::Teams(teams) => {
                teams.set_presence(crate::teams::actions::presence_availability(chosen)).await?;
                chosen
            }
            Backend::RocketChat => {
                let before = self.me().await?;
                if self.closed.load(Ordering::Acquire) {
                    return Err(RestError::incomplete("Session closed."));
                }
                rocketchat::actions::set_status(&self.rest, status, &before.status_text).await?;
                chosen
            }
        };
        let retained = self.confirm_activity(started, confirmed);
        Ok(retained.as_str().to_owned())
    }

    fn confirm_activity(&self, started: u64, status: live::Presence) -> live::Presence {
        let retained = self.presence.lock().unwrap().confirm(started, self.info.user_id.clone(), status);
        let _ = self.events.send(SessionEvent::Presence);
        retained
    }

    /// `password` is the plain current password (hashed here) when username
    /// or email change; a 2FA challenge comes back as the error's `two_factor`.
    pub async fn update_basic_info(
        &self,
        data: serde_json::Map<String, Value>,
        password: Option<&str>,
        two_factor: Option<TwoFactorCode>,
    ) -> Result<(), RestError> {
        match self.backend() {
            Backend::Mattermost(_) => mattermost::actions::update_basic_info(&self.rest, &data, password).await,
            Backend::Slack(_) | Backend::Teams(_) => Err(crate::slack::not_supported("profile")),
            Backend::RocketChat => {
                let hashed = password.map(|p| two_factor_code("password", p).code);
                rocketchat::actions::update_basic_info(&self.rest, data, hashed, two_factor).await
            }
        }
    }

    pub async fn set_avatar(&self, file: &Path, mime: &str) -> Result<(), RestError> {
        let bytes = tokio::fs::read(file).await.map_err(|e| RestError::incomplete(&e.to_string()))?;
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "avatar".into());
        let path = match self.backend() {
            Backend::Mattermost(_) => format!("users/{}/image", self.info.user_id),
            Backend::Slack(_) | Backend::Teams(_) => return Err(crate::slack::not_supported("avatar")),
            Backend::RocketChat => "users.setAvatar".to_owned(),
        };
        self.rest.upload(&path, "image", bytes, &name, mime, Vec::new(), |_, _| {}).await.map(|_| ())
    }

    /// Rocket.Chat expects a complete data URI, not a multipart upload or bare base64.
    pub async fn set_room_avatar(&self, rid: &str, file: &Path, mime: &str) -> Result<String, RestError> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        self.member_room(rid)?;
        if !matches!(mime, "image/png" | "image/jpeg") {
            return Err(RestError::incomplete("invalid avatar type"));
        }
        let size = tokio::fs::metadata(file).await.map_err(|e| RestError::incomplete(&e.to_string()))?.len();
        if size == 0 || size > 2 * 1024 * 1024 {
            return Err(RestError::incomplete("avatar too large"));
        }
        let bytes = tokio::fs::read(file).await.map_err(|e| RestError::incomplete(&e.to_string()))?;
        let data = format!("data:{mime};base64,{}", STANDARD.encode(bytes));
        let mut fields = serde_json::Map::new();
        fields.insert("roomAvatar".into(), json!(data));
        rocketchat::actions::save_room_settings(&self.rest, rid, fields).await?;
        // The server publishes its etag 500 ms later. Refresh locally now; its
        // updateAvatar event will replace this cache-busting nonce afterwards.
        let etag = format!("rv-local-{:032x}", fastrand::u128(..));
        self.store.write(|w| w.set_room_avatar(rid, &etag));
        let _ = self.events.send(SessionEvent::Avatar);
        Ok(media::avatar_path(media::AvatarTarget::Room(rid), Some(&etag)))
    }

    pub async fn reset_avatar(&self) -> Result<(), RestError> {
        match self.backend() {
            Backend::Mattermost(_) => {
                let path = format!("users/{}/image", self.info.user_id);
                self.rest.delete(&path, CallOptions::default()).await.map(|_| ())
            }
            Backend::Slack(_) | Backend::Teams(_) => Err(crate::slack::not_supported("avatar")),
            Backend::RocketChat => rocketchat::actions::reset_avatar(&self.rest).await,
        }
    }

    pub async fn set_preference(&self, key: &str, value: Value) -> Result<(), RestError> {
        match (self.backend(), value.as_str()) {
            (Backend::Mattermost(_), Some(v)) if key == "desktopNotifications" => {
                mattermost::actions::set_desktop_notifications(&self.rest, v).await?
            }
            (Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_), _) => {
                return Err(RestError::incomplete(&format!("{key}: not on this server")));
            }
            (Backend::RocketChat, _) => rocketchat::actions::set_preference(&self.rest, key, &value).await?,
        }
        if key == "desktopNotifications"
            && let Some(v) = value.as_str()
        {
            *self.notification_preference.lock().unwrap() = v.to_owned();
        }
        Ok(())
    }

    pub async fn spotlight(&self, query: &str) -> Result<Vec<crate::rooms::Found>, RestError> {
        match self.backend() {
            Backend::Mattermost(mm) => mattermost::actions::spotlight(&self.rest, mm, query).await,
            Backend::Slack(slack) => slack.spotlight(query).await,
            Backend::Teams(teams) => teams.spotlight(query).await,
            Backend::RocketChat => rocketchat::actions::spotlight(&self.rest, query).await,
        }
    }

    /// The mentions that address a whole room here, as typed after `@`, in
    /// the order the server's own composer offers them.
    pub fn special_mentions(&self, rid: &str) -> completion::Specials<'static> {
        let names: &'static [&'static str] = match self.backend() {
            Backend::RocketChat => &["all", "here"],
            Backend::Mattermost(_) => &["channel", "all", "here"],
            Backend::Slack(_) => &["channel", "here"],
            Backend::Teams(_) if rv_teams::translate::everyone_room(rid) => &[rv_teams::translate::EVERYONE],
            Backend::Teams(_) => &[],
        };
        completion::Specials { names, first: matches!(self.backend(), Backend::Teams(_)) }
    }

    /// People the server finds for `@query` in a room, for what the room's
    /// recent authors cannot answer: its members (Rocket.Chat channels and
    /// groups, Mattermost and kChat, Teams), else the server's people search.
    pub async fn mention_people(&self, rid: &str, query: &str) -> Result<Vec<completion::Person>, RestError> {
        let users = |found: Vec<crate::rooms::Found>| -> Vec<completion::Person> {
            found
                .into_iter()
                .filter_map(|f| match f {
                    crate::rooms::Found::User { username, name, .. } => Some(completion::Person::named(username, name)),
                    crate::rooms::Found::Room { .. } => None,
                })
                .collect()
        };
        match self.backend() {
            Backend::Teams(teams) => teams.mention_people(rid, query).await,
            Backend::Mattermost(mm) => mattermost::actions::mention_people(&self.rest, mm, rid, query).await,
            Backend::RocketChat if matches!(self.store.room_kind(rid).as_deref(), Some("c" | "p")) => {
                let page = rocketchat::actions::members(&self.rest, rid, query, 0).await?;
                Ok(page.members.into_iter().map(|m| completion::Person::named(m.username, m.name)).collect())
            }
            Backend::RocketChat if query.trim().is_empty() => Ok(Vec::new()),
            Backend::RocketChat => Ok(users(rocketchat::actions::spotlight(&self.rest, query).await?)),
            Backend::Slack(_) if query.trim().is_empty() => Ok(Vec::new()),
            Backend::Slack(slack) => Ok(users(slack.spotlight(query).await?)),
        }
    }

    /// The DM with this user, created if needed; returns its rid once the
    /// store has it, so it can be opened at once.
    pub async fn open_dm(&self, username: &str) -> Result<String, RestError> {
        let rid = match self.backend() {
            Backend::Mattermost(mm) => {
                let rid = mattermost::actions::open_dm(&self.rest, mm, &self.info.user_id, username).await?;
                mm.reveal(&rid);
                rid
            }
            Backend::Slack(slack) => return slack.open_direct(&[username.to_owned()]).await,
            Backend::Teams(teams) => return teams.open_direct(username).await,
            Backend::RocketChat => rocketchat::actions::open_dm(&self.rest, username).await?,
        };
        self.sync.catch_up_global().await?;
        Ok(rid)
    }

    /// Every server opens a direct conversation with several people.
    pub fn group_dms_supported(&self) -> bool {
        true
    }

    /// The direct conversation with these people and me, created if needed:
    /// its rid. Two to `GROUP_DM_MAX` others.
    pub async fn open_group_dm(&self, usernames: &[String]) -> Result<String, RestError> {
        if usernames.len() < 2 || usernames.len() > GROUP_DM_MAX {
            return Err(RestError::incomplete("group dm: 2 to 7 people"));
        }
        let rid = match self.backend() {
            Backend::Mattermost(mm) => {
                let rid = mattermost::actions::open_group_dm(&self.rest, mm, &self.info.user_id, usernames).await?;
                mm.reveal(&rid);
                rid
            }
            Backend::Slack(slack) => return slack.open_direct(usernames).await,
            Backend::Teams(teams) => return teams.open_group(usernames).await,
            Backend::RocketChat => rocketchat::actions::open_group_dm(&self.rest, usernames).await?,
        };
        self.sync.catch_up_global().await?;
        Ok(rid)
    }

    pub async fn join_channel(&self, rid: &str) -> Result<(), RestError> {
        match self.backend() {
            Backend::Mattermost(_) => mattermost::actions::join(&self.rest, &self.info.user_id, rid).await?,
            Backend::Teams(teams) => return teams.open_meeting(rid).await,
            Backend::Slack(_) => return Err(crate::slack::not_supported("join")),
            Backend::RocketChat => rocketchat::actions::join(&self.rest, rid).await?,
        }
        self.sync.catch_up_global().await
    }

    pub async fn mark_read(&self, rid: &str) {
        let _ = match self.backend() {
            Backend::Mattermost(_) => mattermost::actions::mark_read(&self.rest, rid).await,
            Backend::Slack(slack) => slack.mark_read(rid).await,
            Backend::Teams(teams) => teams.mark_read(rid).await,
            Backend::RocketChat => rocketchat::actions::mark_read(&self.rest, rid).await,
        };
    }

    async fn forward_uploads(session: std::sync::Weak<Session>, mut changes: broadcast::Receiver<String>) {
        loop {
            match changes.recv().await {
                Ok(rid) => {
                    let Some(s) = session.upgrade() else { return };
                    let _ = s.events.send(SessionEvent::Upload(rid));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return,
            }
        }
    }

    /// Checks the file against the server's rules, queues it and starts sending.
    pub async fn attach(
        self: &Arc<Self>,
        rid: &str,
        file: &std::path::Path,
        name: &str,
        mime: &str,
        caption: Option<&str>,
        temporary: bool,
    ) -> Result<(), uploads::Refusal> {
        self.attach_in(rid, None, file, name, mime, caption, temporary).await
    }

    /// `attach`, answering the thread `tmid` when there is one.
    #[allow(clippy::too_many_arguments)] // The file, its caption and where it goes.
    pub async fn attach_in(
        self: &Arc<Self>,
        rid: &str,
        tmid: Option<&str>,
        file: &std::path::Path,
        name: &str,
        mime: &str,
        caption: Option<&str>,
        temporary: bool,
    ) -> Result<(), uploads::Refusal> {
        if let Backend::Teams(_) = self.backend()
            && let Some(extension) = crate::teams::translate::blocked_extension(name)
        {
            return Err(uploads::Refusal::TypeNotAllowed { mime: format!(".{extension}") });
        }
        let size = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
        uploads::validate(self.settings().await, size, mime, self.store.room_encrypted(rid))?;
        self.uploads.enqueue(rid, &file.to_string_lossy(), name, mime, caption, temporary, tmid);
        let uploads = self.uploads.clone();
        tokio::spawn(async move { uploads.process().await });
        Ok(())
    }

    /// Teams pushes presence only for the people subscribed, and a missed
    /// push would stay wrong until the next reconnection: read again now and
    /// then. The room list and the open room catch up too: Trouter drops a
    /// push now and then without saying so (seen with Teams open beside this
    /// app), and the room showed it only once reopened, its row never.
    async fn refresh_presence(session: std::sync::Weak<Session>) {
        loop {
            tokio::time::sleep(TEAMS_PRESENCE_EVERY).await;
            let Some(s) = session.upgrade() else { return };
            if *s.connection.lock().unwrap() == Connection::Online {
                if let Backend::Teams(teams) = s.backend() {
                    teams.announce_endpoint().await;
                }
                s.load_presence().await;
                s.open_gap();
                let listed = s.sync.catch_up_global().await.is_ok();
                if let Some((rid, _)) = s.current_room() {
                    let _ = s.sync.catch_up_room(&rid).await;
                }
                if listed {
                    s.announce_missed().await;
                }
            }
        }
    }

    async fn watch_token(session: std::sync::Weak<Session>, mut rejected: broadcast::Receiver<String>) {
        loop {
            let token = match rejected.recv().await {
                Ok(token) => token,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return,
            };
            let Some(s) = session.upgrade() else { return };
            if token == s.info.auth_token {
                let _ = s.events.send(SessionEvent::Expired);
                return;
            }
        }
    }

    async fn watch_teams(session: std::sync::Weak<Session>, mut refused: tokio::sync::watch::Receiver<bool>) {
        if refused.wait_for(|refused| *refused).await.is_ok()
            && let Some(s) = session.upgrade()
        {
            let _ = s.events.send(SessionEvent::Expired);
        }
    }

    /// Reads the room list again (`catch_up_global`) and nothing else: what
    /// a background account needs for its rail dot.
    pub fn spawn_refresh_rooms(self: &Arc<Self>) {
        let s = self.clone();
        self.runtime.spawn(async move {
            let _ = s.sync.catch_up_global().await;
        });
    }

    pub fn spawn_catch_up(self: &Arc<Self>) {
        let s = self.clone();
        self.runtime.spawn(async move { s.catch_up().await });
    }

    async fn catch_up(&self) {
        let listed = self.sync.catch_up_global().await.is_ok();
        if listed {
            self.outbox.process().await;
            self.uploads.process().await;
        }
        self.load_presence().await;
        self.once.get_or_init(|| self.once_per_session()).await;
        if let Some((rid, kind)) = self.current_room() {
            let _ = self.sync.load_history(&rid, &kind, None).await;
            if self.sync.catch_up_room(&rid).await.is_ok() {
                self.synced.lock().unwrap().insert(rid);
            }
        }
        if listed {
            self.announce_missed().await;
        }
    }

    /// What does not change from one reconnection to the next: read once,
    /// the REST budget being ten calls a minute.
    async fn once_per_session(&self) {
        match self.backend() {
            Backend::Mattermost(_) => {
                if let Ok(index) = mattermost::actions::custom_emojis(&self.rest).await {
                    *self.custom_emoji_names.lock().unwrap() = crate::emoji::custom_names(&index);
                    self.custom_emoji.lock().unwrap().extend(index);
                    let _ = self.events.send(SessionEvent::Avatar);
                }
                if let Ok(me) = self.me().await {
                    *self.notification_preference.lock().unwrap() = me.desktop_notifications;
                }
                let _ = self.sync.reconcile_rooms().await;
                self.retain();
                return;
            }
            Backend::Teams(teams) => {
                if let Ok(index) = teams.service.custom_emojis().await {
                    *self.custom_emoji_names.lock().unwrap() = crate::emoji::custom_names(&index);
                    self.custom_emoji.lock().unwrap().extend(index);
                    let _ = self.events.send(SessionEvent::Avatar);
                }
                let _ = self.sync.reconcile_rooms().await;
                self.retain();
                return;
            }
            Backend::Slack(slack) => {
                let _ = slack.load_saved().await;
                if let Ok(index) = slack.custom_emojis().await {
                    *self.custom_emoji_names.lock().unwrap() = crate::emoji::custom_names(&index);
                    self.custom_emoji.lock().unwrap().extend(index);
                    let _ = self.events.send(SessionEvent::Avatar);
                }
                let _ = self.sync.reconcile_rooms().await;
                self.retain();
                return;
            }
            Backend::RocketChat => {}
        }
        let _ = self.refresh_custom_emojis().await;
        // People by real name or username, as the server's own clients show them.
        let ids = format!("UI_Use_Real_Name,{}", crate::long_text::SETTINGS);
        if let Ok(settings) = self.rest.get("settings.public", CallOptions::params([("_id", ids)])).await
            && let Some(list) = settings.get("settings").and_then(Value::as_array)
        {
            let on = list
                .iter()
                .find(|s| s.get("_id").and_then(Value::as_str) == Some("UI_Use_Real_Name"))
                .map(|s| s.get("value").and_then(Value::as_bool) == Some(true));
            let limit = MessageLimit::from_settings(list);
            self.store.write(|w| {
                if let Some(on) = on {
                    w.set_real_names(on);
                }
                w.set_message_limit(limit);
            });
        }
        if let Ok(me) = self.me().await {
            let now = chrono::Utc::now().timestamp_millis();
            self.store.write(|w| w.note_person(&self.info.user_id, Some(&me.name), now));
            *self.notification_preference.lock().unwrap() = me.desktop_notifications;
            *self.highlights.lock().unwrap() = me.highlights;
        }
        let _ = self.sync.reconcile_rooms().await;
        self.retain();
    }

    /// The store keeps each room's newest messages, after the catch-up (trimming
    /// first would download them again); the room's history pages back from the
    /// server past them.
    fn retain(&self) {
        self.store.write(|w| w.apply_retention(crate::store::MESSAGES_KEPT_PER_ROOM));
    }

    /// Reads the Rocket.Chat server's custom emoji again and REPLACES the
    /// index, so a deleted one goes too; answers the list as received.
    pub async fn refresh_custom_emojis(&self) -> Result<Value, RestError> {
        // Mattermost's custom emoji are read once per session by `MmSync`; its
        // server has no `emoji-custom.list`, which used to answer a 404 here.
        match self.backend() {
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => {
                return Err(RestError::incomplete("custom emoji: not on this server"));
            }
            Backend::RocketChat => {}
        }
        let list = self.rest.get("emoji-custom.list", CallOptions::default()).await?;
        let index = crate::emoji::custom_index(&list);
        *self.custom_emoji_names.lock().unwrap() = crate::emoji::custom_names(&index);
        *self.custom_emoji.lock().unwrap() = index.into_iter().collect();
        let _ = self.events.send(SessionEvent::Avatar);
        Ok(list)
    }

    /// On Slack also reads the list again: its socket may be the very thing
    /// that cannot come up, and the REST catch-up does not depend on it.
    pub fn reconnect_now(self: &Arc<Self>) {
        self.transport.open(&self.info.auth_token);
        if matches!(self.transport, Transport::Slack(_)) {
            self.spawn_catch_up();
        }
    }

    /// The open room's own subscriptions (deletions, typing) go with it.
    fn stop_hearing(&self, rid: &str) {
        self.transport.unsubscribe(STREAM_NOTIFY_ROOM, &format!("{rid}/deleteMessage"));
        self.transport.unsubscribe(STREAM_NOTIFY_ROOM, &format!("{rid}/{BULK_DELETION}"));
        self.transport.unsubscribe(STREAM_NOTIFY_ROOM, &format!("{rid}/{}", live::USER_ACTIVITY));
        self.typing.lock().unwrap().clear(rid);
    }

    /// No room open any more (one marked unread while open is left): its
    /// deletions and typing are no longer heard, a catch-up reloads nothing.
    pub fn close_room(&self) {
        let previous = self.current_room.lock().unwrap().take();
        if let Some((old, _)) = previous {
            self.stop_hearing(&old);
        }
    }

    /// Switches the open room and loads its latest page.
    pub async fn open_room(&self, rid: &str, kind: &str) -> Result<HistoryPage, RestError> {
        if let Transport::Slack(live) = &self.transport {
            live.activity();
        }
        self.enter_room(rid, kind, true).await
    }

    /// The room opened behind a thread: live and loaded, but nobody is reading
    /// it yet, so it stays unread.
    pub async fn open_room_unread(&self, rid: &str, kind: &str) -> Result<HistoryPage, RestError> {
        self.enter_room(rid, kind, false).await
    }

    async fn enter_room(&self, rid: &str, kind: &str, read: bool) -> Result<HistoryPage, RestError> {
        let previous = self.current_room.lock().unwrap().replace((rid.to_owned(), kind.to_owned()));
        if let Some((old, _)) = previous {
            self.stop_hearing(&old);
        }
        // Deletions are not on `__my_messages__`: they stay per room.
        self.transport.subscribe(STREAM_NOTIFY_ROOM, &format!("{rid}/deleteMessage"));
        self.transport.subscribe(STREAM_NOTIFY_ROOM, &format!("{rid}/{BULK_DELETION}"));
        self.transport.subscribe(STREAM_NOTIFY_ROOM, &format!("{rid}/{}", live::USER_ACTIVITY));
        let rest = self.rest.clone();
        let body = CallOptions::body(json!({"rid": rid}));
        let mattermost = match self.backend() {
            Backend::Mattermost(_) if read => Some(true),
            Backend::RocketChat if read => Some(false),
            _ => None,
        };
        let room = rid.to_owned();
        if let Some(mattermost) = mattermost {
            tokio::spawn(async move {
                if mattermost {
                    let _ = mattermost::actions::mark_read(&rest, &room).await;
                } else {
                    let _ = rest.post("subscriptions.read", body).await;
                }
            });
        }
        let page = self.sync.load_history(rid, kind, None).await;
        if read {
            let room = rid.to_owned();
            match self.backend() {
                Backend::Slack(slack) => {
                    let slack = slack.clone();
                    tokio::spawn(async move { slack.mark_read(&room).await });
                }
                Backend::Teams(teams) => {
                    let teams = teams.clone();
                    tokio::spawn(async move { teams.mark_read(&room).await });
                }
                Backend::RocketChat | Backend::Mattermost(_) => {}
            }
        }
        let caught_up = self.synced.lock().unwrap().contains(rid);
        if caught_up && matches!(self.backend(), Backend::RocketChat) {
            let (sync, rid) = (self.sync.clone(), rid.to_owned());
            tokio::spawn(async move {
                let _ = sync.catch_up_deletions(&rid).await;
            });
        } else if !caught_up || matches!(self.backend(), Backend::Mattermost(_)) {
            let (sync, rid) = (self.sync.clone(), rid.to_owned());
            let synced = self.synced.clone();
            tokio::spawn(async move {
                if sync.catch_up_room(&rid).await.is_ok() {
                    synced.lock().unwrap().insert(rid);
                }
            });
        }
        page
    }

    pub async fn send(&self, rid: &str, text: &str) {
        let text = crate::compose::fenced(text.trim());
        if text.is_empty() {
            return;
        }
        self.outbox.enqueue(rid, &text, None);
        self.outbox.process().await;
    }

    pub async fn retry(&self, id: &str) {
        self.outbox.retry(id);
        self.outbox.process().await;
    }

    /// Signs this session out on the server. The local state is logged out
    /// whatever the server says; true once the sign-out is SETTLED (done, or
    /// moot: the server already refuses the token), false when it could not be
    /// reached. The caller then keeps the session aside and replays it at the
    /// next start (`replay_logout`, `pending_logout_secret`), as mobile does:
    /// otherwise the server session stays open until it expires.
    pub async fn logout(&self) -> bool {
        self.shutdown();
        server_logout(&self.rest, &self.info).await
    }

    /// The server's public settings, read once per session.
    pub async fn settings(&self) -> &ServerSettings {
        self.settings
            .get_or_init(|| async {
                match self.backend() {
                    Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => {
                        ServerSettings { site_url: Some(self.info.base_url.clone()), ..ServerSettings::from_list(&[]) }
                    }
                    Backend::RocketChat => ServerSettings::fetch(&self.rest).await,
                }
            })
            .await
    }

    /// The message-action permissions I hold in the room: from my global roles
    /// and my roles there. None when the server could not be asked.
    pub async fn permissions(&self, rid: &str) -> Option<Vec<String>> {
        let (permissions, global) = self.access().await?;
        let mut roles = global.clone();
        roles.extend(self.store.room_roles(rid));
        Some(actions::granted(permissions, &roles))
    }

    /// My global roles (`me.roles`: `admin`, `user`...); None when the server
    /// could not be asked.
    pub async fn roles(&self) -> Option<Vec<String>> {
        self.access().await.map(|(_, roles)| roles.clone())
    }

    async fn access(&self) -> Option<&(Vec<actions::PermissionRoles>, Vec<String>)> {
        match self.backend() {
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => {
                return None;
            }
            Backend::RocketChat => {}
        }
        self.access
            .get_or_try_init(|| async {
                let (all, me) = tokio::try_join!(
                    self.rest.get("permissions.listAll", CallOptions::default()),
                    self.rest.get("me", CallOptions::default()),
                )?;
                let roles = me
                    .get("roles")
                    .and_then(Value::as_array)
                    .map(|r| r.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default();
                Ok::<_, RestError>((actions::permission_roles(&all), roles))
            })
            .await
            .ok()
    }

    /// The server's slash commands, read once per session.
    pub async fn commands(&self) -> Result<&[crate::commands::Command], RestError> {
        let commands = self
            .commands
            .get_or_try_init(|| async {
                match self.backend() {
                    Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => {
                        return Ok(Vec::new());
                    }
                    Backend::RocketChat => {}
                }
                let list = self.rest.get("commands.list", CallOptions::params([("count", "0")])).await?;
                Ok::<_, RestError>(crate::commands::parse_list(&list, crate::i18n::current()))
            })
            .await?;
        Ok(commands)
    }

    /// Runs `text` as a slash command when it names one the server knows;
    /// None when it is a message to send. Its answer, if any, comes as
    /// `SessionEvent::Private`. A text command (`/shrug`) is written here and
    /// sent as a message, which an encrypted room accepts.
    pub async fn run_command(&self, rid: &str, text: &str, thread_id: Option<&str>) -> Option<Result<(), RestError>> {
        let (name, params) = crate::commands::split(text)?;
        let known = self.commands().await.ok()?.iter().any(|c| c.name == name);
        if !known {
            return None;
        }
        match crate::commands::text(name, params) {
            Some(crate::commands::Run::Message(message)) => {
                self.send_in(rid, &message, thread_id).await;
                return Some(Ok(()));
            }
            Some(crate::commands::Run::Done) => return Some(Ok(())),
            None => {}
        }
        let mut body = json!({
            "command": name,
            "roomId": rid,
            "params": params,
            "triggerId": format!("{:016x}", fastrand::u64(..)),
        });
        if let Some(tmid) = thread_id {
            body["tmid"] = json!(tmid);
        }
        Some(self.rest.post("commands.run", CallOptions::body(body)).await.map(|_| ()))
    }

    /// The permalink the server recognises: built on `Site_Url`, else on our base URL.
    pub async fn permalink(&self, kind: &str, slug: Option<&str>, rid: &str, msg_id: &str) -> String {
        match self.backend() {
            Backend::Mattermost(_) => {
                return mattermost::actions::permalink(&self.info.base_url, msg_id);
            }
            Backend::Slack(_) => return crate::slack::sync::SlackSync::permalink(&self.info.base_url, rid, msg_id),
            Backend::Teams(_) => return crate::teams::translate::permalink(rid, msg_id),
            Backend::RocketChat => {}
        }
        let base = self.settings().await.site_url.clone().unwrap_or_else(|| self.info.base_url.clone());
        actions::permalink(&base, kind, slug, rid, msg_id)
    }

    /// Whether a message can be forwarded to another room: Rocket.Chat only
    /// (its server builds the quote of a permalink), not Mattermost and kChat.
    /// The message actions the current provider supports, over the server's
    /// own rules: Teams has no saves.
    /// Whether the room header offers message search: not Teams yet.
    pub fn search_available(&self) -> bool {
        true
    }

    /// Whether starting a direct conversation is offered: every server kind now.
    pub fn direct_messages_available(&self) -> bool {
        true
    }

    /// What the server offers on a message of `rid`: a Teams chat answers by
    /// quote only, threads being a channel's.
    pub fn provider_actions(&self, rid: &str) -> crate::actions::ProviderActions {
        match self.backend() {
            Backend::Teams(_) => crate::actions::ProviderActions {
                quotes: true,
                threads: rv_teams::translate::is_channel(rid),
                pins: true,
                stars: false,
            },
            Backend::RocketChat | Backend::Mattermost(_) | Backend::Slack(_) => {
                crate::actions::ProviderActions::default()
            }
        }
    }

    pub fn forwarding_available(&self) -> bool {
        match self.backend() {
            Backend::RocketChat => true,
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => false,
        }
    }

    /// Forwards a message of the room `(kind, slug, rid)` to `target`: its
    /// permalink alone, the quote a reply starts with, through the outbox like
    /// any send; the server attaches the original for the target's members.
    pub async fn forward(
        &self,
        kind: &str,
        slug: Option<&str>,
        rid: &str,
        msg_id: &str,
        target: &str,
    ) -> Result<(), RestError> {
        if !self.forwarding_available() {
            return Err(RestError::incomplete("forward: not on this server"));
        }
        let link = self.permalink(kind, slug, rid, msg_id).await;
        self.send(target, &actions::quote(&link, "")).await;
        Ok(())
    }

    pub async fn react(&self, msg_id: &str, shortcode: &str, add: bool) -> Result<(), RestError> {
        match self.backend() {
            Backend::Mattermost(_) => {
                return mattermost::actions::react(&self.rest, &self.info.user_id, msg_id, shortcode, add).await;
            }
            Backend::Slack(slack) => return slack.react(msg_id, shortcode, add).await,
            Backend::Teams(teams) => return teams.react(msg_id, shortcode, add).await,
            Backend::RocketChat => {}
        }
        actions::react(&self.rest, msg_id, shortcode, add).await
    }

    pub async fn edit(&self, rid: &str, msg_id: &str, text: &str) -> Result<(), RestError> {
        let text = &crate::compose::fenced(text);
        match self.backend() {
            Backend::Mattermost(mm) => {
                let post = mattermost::actions::edit(&self.rest, msg_id, text).await?;
                mm.ingest(&[post]);
                return Ok(());
            }
            Backend::Slack(slack) => return slack.edit(msg_id, text).await,
            Backend::Teams(teams) => return teams.edit(msg_id, text).await,
            Backend::RocketChat => {}
        }
        let doc = if self.store.message_type(msg_id).as_deref() == Some(crate::normalize::ENCRYPTED_TYPE) {
            let content = self
                .encrypt(rid, &serde_json::json!({"msg": text}))
                .ok_or_else(|| RestError::incomplete("chat.update: room key unavailable"))?;
            actions::edit_encrypted(&self.rest, rid, msg_id, content, crate::e2e::mentions(text)).await?
        } else {
            actions::edit(&self.rest, rid, msg_id, text).await?
        };
        if doc.is_object() {
            self.sync.ingest_messages(std::slice::from_ref(&doc));
        }
        Ok(())
    }

    pub async fn delete(&self, rid: &str, msg_id: &str) -> Result<(), RestError> {
        if self.outbox.discard(msg_id) {
            // Rocket.Chat keeps the client id: a send marked failed may still have landed.
            if matches!(self.backend(), Backend::RocketChat) {
                let _ = actions::delete(&self.rest, rid, msg_id).await;
            }
            return Ok(());
        }
        match self.backend() {
            Backend::Mattermost(_) => mattermost::actions::delete(&self.rest, msg_id).await?,
            Backend::Slack(slack) => slack.delete(msg_id).await?,
            Backend::Teams(teams) => teams.delete(msg_id).await?,
            Backend::RocketChat => actions::delete(&self.rest, rid, msg_id).await?,
        }
        self.store.write(|w| w.delete_message(msg_id));
        Ok(())
    }

    /// Stars a room, or takes the star away: it moves to the Favorites section.
    pub async fn set_favorite(&self, rid: &str, on: bool) -> Result<(), RestError> {
        match self.backend() {
            Backend::Mattermost(mm) => {
                mattermost::actions::favorite(&self.rest, mm.me(), rid, on).await?;
                mm.note_favorite(rid, on);
            }
            Backend::Slack(_) | Backend::Teams(_) => return Err(crate::slack::not_supported("favorite")),
            Backend::RocketChat => {
                actions::favorite(&self.rest, rid, on).await?;
            }
        }
        self.store.write(|w| w.set_favorite(rid, on));
        Ok(())
    }

    /// A card's button, or a menu's choice, on Mattermost and kChat; elsewhere cards have none.
    pub async fn press_card_action(
        &self,
        post_id: &str,
        action: &crate::content::CardAction,
        selected: Option<&str>,
    ) -> Result<crate::content::ActionAnswer, RestError> {
        match self.backend() {
            Backend::Mattermost(mm) => mm.press_action(post_id, &action.id, action.cookie.as_deref(), selected).await,
            _ => Err(RestError::incomplete("card buttons are Mattermost's")),
        }
    }

    /// The people or channels a card menu of room `rid` offers for `term`, as (label, value).
    pub async fn card_menu_options(
        &self,
        rid: &str,
        source: &crate::content::MenuSource,
        term: &str,
    ) -> Result<Vec<(String, String)>, RestError> {
        match self.backend() {
            Backend::Mattermost(_) => mattermost::actions::menu_options(&self.rest, rid, source, term).await,
            _ => Err(RestError::incomplete("card menus are Mattermost's")),
        }
    }

    pub async fn pin(&self, msg_id: &str) -> Result<(), RestError> {
        match self.backend() {
            Backend::Mattermost(mm) => {
                mm.ingest(&[mattermost::actions::pin(&self.rest, msg_id, true).await?]);
                return Ok(());
            }
            Backend::Slack(slack) => return slack.pin(msg_id, true).await,
            Backend::Teams(teams) => return teams.set_pinned(msg_id, true).await,
            Backend::RocketChat => {}
        }
        actions::pin(&self.rest, msg_id).await?;
        self.refresh_message(msg_id).await;
        Ok(())
    }

    pub async fn unpin(&self, msg_id: &str) -> Result<(), RestError> {
        match self.backend() {
            Backend::Mattermost(mm) => {
                mm.ingest(&[mattermost::actions::pin(&self.rest, msg_id, false).await?]);
                return Ok(());
            }
            Backend::Slack(slack) => return slack.pin(msg_id, false).await,
            Backend::Teams(teams) => return teams.set_pinned(msg_id, false).await,
            Backend::RocketChat => {}
        }
        actions::unpin(&self.rest, msg_id).await?;
        self.refresh_message(msg_id).await;
        Ok(())
    }

    pub async fn star(&self, msg_id: &str, on: bool) -> Result<(), RestError> {
        match self.backend() {
            Backend::Mattermost(mm) => {
                mattermost::actions::flag(&self.rest, &self.info.user_id, msg_id, on).await?;
                mm.set_flagged(&[msg_id.to_owned()], on).await;
                return Ok(());
            }
            Backend::Slack(slack) => return slack.save(msg_id, on).await,
            Backend::Teams(_) => return Err(crate::slack::not_supported("save")),
            Backend::RocketChat => {}
        }
        actions::star(&self.rest, msg_id, on).await?;
        self.refresh_message(msg_id).await;
        Ok(())
    }

    /// The server's copy of a message, stored: the stream does not always
    /// carry a change of its pin or its stars.
    async fn refresh_message(&self, msg_id: &str) {
        if let Ok(response) = self.rest.get("chat.getMessage", CallOptions::params([("msgId", msg_id)])).await
            && let Some(doc) = response.get("message")
        {
            self.sync.ingest_messages(std::slice::from_ref(doc));
        }
    }

    /// A room's pinned messages, or the ones I starred there, newest first; stored as they come.
    pub async fn marked(&self, rid: &str, starred: bool) -> Result<Vec<crate::store::MessageRow>, RestError> {
        match self.backend() {
            Backend::Mattermost(mm) => {
                let posts = if starred {
                    mattermost::actions::flagged(&self.rest, rid).await?
                } else {
                    mattermost::actions::pinned(&self.rest, rid).await?
                };
                if starred {
                    mm.note_flagged(&posts);
                }
                mm.ensure_authors(&posts).await;
                mm.ingest(&posts);
                let ids: Vec<String> =
                    posts.iter().filter_map(|p| p.get("id").and_then(Value::as_str)).map(str::to_owned).collect();
                return Ok(self.store.messages_by_id(&ids));
            }
            Backend::Slack(slack) => {
                let ids = slack.marked(rid, starred).await?;
                return Ok(self.store.messages_by_id(&ids));
            }
            Backend::Teams(_) if starred => return Err(crate::slack::not_supported("saved")),
            Backend::Teams(teams) => {
                let ids = teams.pinned(rid).await?;
                return Ok(self.store.messages_by_id(&ids));
            }
            Backend::RocketChat => {}
        }
        let docs = actions::marked(&self.rest, rid, starred).await?;
        self.sync.ingest_messages(&docs);
        let ids: Vec<String> =
            docs.iter().filter_map(|d| d.get("_id").and_then(Value::as_str)).map(str::to_owned).collect();
        Ok(self.store.messages_by_id(&ids))
    }

    /// The room has a Notes tab: a Slack conversation's canvas, a Teams chat's
    /// Loop page once it exists.
    pub fn notes_available(&self, rid: &str) -> bool {
        match self.backend() {
            Backend::Slack(_) => true,
            Backend::Teams(teams) => teams.notes_page(rid).is_some(),
            _ => false,
        }
    }

    pub fn live_notes(&self, rid: &str) -> Option<crate::notes::Live> {
        let Backend::Teams(teams) = self.backend() else { return None };
        let page = teams.notes_page(rid)?;
        let teams = teams.clone();
        let (live, peer) = rv_teams::notes::live::channel();
        self.runtime.spawn(async move { teams.service.follow_notes(page, peer).await });
        Some(live)
    }

    pub async fn room_notes(&self, rid: &str) -> Result<crate::notes::Notes, RestError> {
        match self.backend() {
            Backend::Slack(slack) => slack.notes(rid).await,
            Backend::Teams(teams) => teams.notes(rid).await,
            _ => Err(crate::slack::not_supported("notes")),
        }
    }

    /// Saves the notes whole over `revision`; a newer version answers the
    /// error [`crate::notes::CONFLICT`].
    pub async fn save_room_notes(
        &self,
        rid: &str,
        markdown: &str,
        revision: &str,
    ) -> Result<crate::notes::Notes, RestError> {
        match self.backend() {
            Backend::Slack(slack) => slack.save_notes(rid, markdown, revision).await,
            Backend::Teams(teams) => teams.save_notes(rid, markdown, revision).await,
            _ => Err(crate::slack::not_supported("notes")),
        }
    }

    /// Whether the server lists a room's threads and lets me follow one:
    /// Rocket.Chat only, Mattermost and kChat have no such list.
    pub fn threads_available(&self) -> bool {
        match self.backend() {
            Backend::RocketChat => true,
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => false,
        }
    }

    /// One page of the room's threads (every one, or the ones I follow), the
    /// most recently answered first, with how many there are in all; the
    /// roots are stored as they come.
    pub async fn threads(
        &self,
        rid: &str,
        following: bool,
        offset: u32,
        count: u32,
    ) -> Result<(Vec<crate::store::MessageRow>, u32), RestError> {
        if !self.threads_available() {
            return Err(RestError::incomplete("threads: not on this server"));
        }
        let (docs, total) = actions::threads(&self.rest, rid, following, offset, count).await?;
        self.sync.ingest_messages(&docs);
        let ids: Vec<String> =
            docs.iter().filter_map(|d| d.get("_id").and_then(Value::as_str)).map(str::to_owned).collect();
        Ok((self.store.messages_by_id(&ids), total))
    }

    /// Follows a thread or stops following it. The root's followers change
    /// locally at once; the server's copy of the root follows on the stream.
    pub async fn follow_thread(&self, root: &str, on: bool) -> Result<(), RestError> {
        match self.backend() {
            Backend::Mattermost(mm) => {
                let rows = self.store.messages_by_id(&[root.to_owned()]);
                let rid = rows.first().map(|r| r.rid.clone()).unwrap_or_default();
                mattermost::threads::follow(mm, &rid, root, on).await
            }
            Backend::Slack(slack) => {
                crate::slack::threads::follow(slack, root, on).await?;
                let _ = self.events.send(SessionEvent::Threads(None));
                Ok(())
            }
            Backend::RocketChat => {
                actions::follow_thread(&self.rest, root, on).await?;
                self.store.write(|w| w.set_thread_follower(root, &self.info.user_id, on));
                Ok(())
            }
            Backend::Teams(_) => Err(RestError::incomplete("follow: not on this server")),
        }
    }

    /// Whether the account lists its threads across its rooms.
    pub fn thread_inbox_available(&self) -> bool {
        match self.backend() {
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => true,
            Backend::RocketChat => false,
        }
    }

    /// Whether the list is read again by itself, no event telling that it
    /// changed: on returning to the app, and on a timer while it is on screen.
    pub fn thread_inbox_polled(&self) -> bool {
        match self.backend() {
            Backend::Slack(_) | Backend::Teams(_) => true,
            Backend::Mattermost(_) | Backend::RocketChat => false,
        }
    }

    pub async fn teams_activity(&self) -> Result<Vec<crate::teams::threads::Notification>, RestError> {
        let Backend::Teams(teams) = self.backend() else { return Err(RestError::incomplete("Expected Teams")) };
        crate::teams::threads::activity(teams).await
    }

    pub async fn thread_inbox(
        &self,
        filter: thread_inbox::Filter,
        cursor: Option<&str>,
    ) -> Result<thread_inbox::Page, RestError> {
        let mut page = match self.backend() {
            Backend::Mattermost(mm) => mattermost::threads::page(mm, filter, cursor).await?,
            Backend::Slack(slack) => crate::slack::threads::page(slack, filter, cursor).await?,
            Backend::Teams(teams) => crate::teams::threads::page(teams, filter, cursor).await?,
            Backend::RocketChat => {
                return Err(RestError::incomplete("thread inbox: not on this server"));
            }
        };
        for person in page.entries.iter_mut().flat_map(|e| e.participants.iter_mut()) {
            person.label = self.person_label(&person.id).unwrap_or_default();
        }
        Ok(page)
    }

    pub async fn thread_totals(&self) -> Result<thread_inbox::Totals, RestError> {
        match self.backend() {
            Backend::Mattermost(_) => mattermost::threads::totals(&self.rest).await,
            Backend::Slack(slack) => crate::slack::threads::totals(slack).await,
            Backend::Teams(teams) => crate::teams::threads::totals(teams).await,
            Backend::RocketChat => Ok(thread_inbox::Totals::default()),
        }
    }

    /// I read the thread up to now.
    pub async fn mark_thread_read(&self, rid: &str, root: &str) -> Result<(), RestError> {
        match self.backend() {
            Backend::Mattermost(mm) => {
                let at = self.store.messages_by_id(&[root.to_owned()]).first().and_then(|r| r.thread_last);
                let at = at.unwrap_or_default().max(chrono::Utc::now().timestamp_millis());
                mattermost::threads::mark_read(mm, rid, root, at).await
            }
            Backend::Slack(slack) => {
                if crate::slack::threads::mark_read(slack, rid, root).await? {
                    let _ = self.events.send(SessionEvent::Threads(None));
                }
                Ok(())
            }
            Backend::Teams(teams) => {
                if crate::teams::threads::mark_read(teams, rid, root).await {
                    let _ = self.events.send(SessionEvent::Threads(None));
                }
                Ok(())
            }
            Backend::RocketChat => Ok(()),
        }
    }

    pub async fn mark_all_threads_read(&self) -> Result<(), RestError> {
        match self.backend() {
            Backend::Mattermost(_) => mattermost::threads::mark_all_read(&self.rest).await,
            Backend::Slack(slack) => crate::slack::threads::mark_all_read(slack).await,
            Backend::Teams(teams) => {
                crate::teams::threads::mark_all_read(teams).await?;
                let _ = self.events.send(SessionEvent::Threads(None));
                Ok(())
            }
            Backend::RocketChat => Ok(()),
        }
    }

    /// Whether I can follow a thread and see that I do, from the thread itself.
    pub fn thread_follow_available(&self) -> bool {
        match self.backend() {
            Backend::RocketChat | Backend::Mattermost(_) | Backend::Slack(_) => true,
            Backend::Teams(_) => false,
        }
    }

    /// Whether I follow it, by the server's answer where the root does not say.
    pub async fn thread_following(&self, rid: &str, root: &str) -> Result<bool, RestError> {
        match self.backend() {
            Backend::Mattermost(mm) => mattermost::threads::following(mm, rid, root).await,
            Backend::Slack(slack) => crate::slack::threads::following(slack, root).await,
            Backend::RocketChat | Backend::Teams(_) => Ok(self
                .store
                .messages_by_id(&[root.to_owned()])
                .first()
                .is_some_and(|r| r.followed_by(&self.info.user_id))),
        }
    }

    /// Whether the room list can mark a room unread or read: Rocket.Chat only
    /// (`subscriptions.unread`), not offered on Mattermost and kChat.
    pub fn unread_marks_available(&self) -> bool {
        match self.backend() {
            Backend::RocketChat => true,
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => false,
        }
    }

    /// Makes the room unread from its last message, as the official clients'
    /// "Mark as unread". The badge shows at once; the server's subscription,
    /// on the stream, then sets it as it is.
    pub async fn mark_unread(&self, rid: &str) -> Result<(), RestError> {
        if !self.unread_marks_available() {
            return Err(RestError::incomplete("mark unread: not on this server"));
        }
        actions::mark_unread(&self.rest, rid).await?;
        self.store.write(|w| w.set_unread_mark(rid, true));
        Ok(())
    }

    /// The room list's "Mark as read": every message and thread of the room,
    /// the badge going at once. Unlike [`Session::mark_read`], a failure is told.
    pub async fn mark_room_read(&self, rid: &str) -> Result<(), RestError> {
        if !self.unread_marks_available() {
            return Err(RestError::incomplete("mark read: not on this server"));
        }
        actions::mark_read(&self.rest, rid).await?;
        self.store.write(|w| w.set_unread_mark(rid, false));
        Ok(())
    }

    /// Whether a room can have notifications of its own (`rooms.saveNotification`):
    /// Rocket.Chat only, not offered on Mattermost and kChat.
    pub fn room_notifications_available(&self) -> bool {
        match self.backend() {
            Backend::RocketChat => true,
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => false,
        }
    }

    /// The room's own notification choice: `default` (the account's), `all`,
    /// `mentions` or `nothing`, desktop and push together. Shown at once; the
    /// server's subscription, on the stream, then confirms it.
    pub async fn room_notifications(&self, rid: &str, level: &str) -> Result<(), RestError> {
        if !self.room_notifications_available() {
            return Err(RestError::incomplete("room notifications: not on this server"));
        }
        let (_, silenced) = self.store.room_notifications(rid);
        actions::room_notifications(&self.rest, rid, level, silenced).await?;
        self.store.write(|w| w.set_room_notifications(rid, (level != "default").then_some(level)));
        Ok(())
    }

    /// Writes a server file to `dest`, through a temporary name so a failed
    /// transfer never leaves a truncated file where a complete one is expected.
    pub async fn download_to(&self, path_or_url: &str, dest: &std::path::Path) -> Result<(), RestError> {
        self.download_with_progress(path_or_url, dest, |_| {}).await
    }

    /// The file streamed to disk, reporting the bytes received; a file of an
    /// encrypted room is deciphered once whole.
    pub async fn download_with_progress(
        &self,
        path_or_url: &str,
        dest: &std::path::Path,
        progress: impl Fn(u64) + Send,
    ) -> Result<(), RestError> {
        let written = |e: std::io::Error| RestError::incomplete(&format!("{}: {e}", dest.display()));
        let partial = crate::partial::sibling(dest).map_err(written)?.0;
        let teams_share = matches!(self.backend(), Backend::Teams(_))
            && (crate::teams::translate::is_graph_share(path_or_url)
                || crate::teams::translate::is_teams_image(path_or_url));
        let result = async {
            if teams_share {
                let Backend::Teams(teams) = self.backend() else { unreachable!() };
                teams.download_file(path_or_url, &partial, progress).await?;
            } else {
                self.rest.download_protected(path_or_url, &partial, progress).await?;
            }
            if self.media.encrypted(path_or_url) {
                let bytes = self.media.open(path_or_url, std::fs::read(&partial).map_err(written)?)?;
                std::fs::write(&partial, bytes).map_err(written)?;
            }
            std::fs::rename(&partial, dest).map_err(written)
        }
        .await;
        if result.is_err() {
            let _ = std::fs::remove_file(&partial);
        }
        result
    }

    pub async fn start_call(&self, rid: &str) -> Result<String, RestError> {
        match self.backend() {
            Backend::Mattermost(_) if self.info.mattermost != Some(mattermost::Flavor::Kchat) => {
                return Ok(format!("{}{rid}", mattermost::translate::PLUGIN_CALL));
            }
            Backend::Mattermost(mm) => {
                return mm.meeting(Some(rid), None).await;
            }
            Backend::Teams(teams) => return teams.call_url(rid, self.teams_tenant()).await,
            Backend::Slack(_) => {
                let team = self.info.slack.as_ref().map(|a| a.team_id.as_str()).unwrap_or_default();
                return crate::slack::translate::huddle_url(team, rid)
                    .ok_or_else(|| RestError::incomplete("huddle: not a Slack room"));
            }
            Backend::RocketChat => {}
        }
        let call_id = actions::start_call(&self.rest, rid).await?;
        actions::join_call(&self.rest, &call_id).await
    }

    pub fn teams_call_answerable(&self, rid: &str) -> bool {
        matches!(self.backend(), Backend::Teams(_)) && self.teams_answerable.lock().unwrap().contains_key(rid)
    }

    pub fn teams_call_possible(&self, rid: &str) -> bool {
        let Backend::Teams(teams) = self.backend() else { return false };
        teams.call_targets(rid).is_some() || teams.thread_call(rid)
    }

    /// Whether this Teams room's call, started or joined, is its thread's own: a
    /// channel's or a meeting's, which the app joins itself.
    pub fn teams_thread_call(&self, rid: &str) -> bool {
        matches!(self.backend(), Backend::Teams(teams) if teams.thread_call(rid))
    }

    /// Joins the huddle a call id names (starting it when none runs), for
    /// the voice sidecar to carry: its Chime credentials.
    pub async fn join_huddle(&self, call_id: &str) -> Result<crate::voice::ChimeCall, RestError> {
        let Backend::Slack(slack) = self.backend() else { return Err(RestError::incomplete("huddle: not Slack")) };
        let channel = crate::slack::translate::huddle_channel(call_id)
            .ok_or_else(|| RestError::incomplete("huddle: no channel"))?;
        let media = slack.service.join_huddle(&channel).await?;
        Ok(crate::voice::ChimeCall {
            signaling_url: media.signaling_url,
            audio_host: media.audio_host,
            attendee_id: media.attendee_id,
            join_token: media.join_token,
            origin: "https://app.slack.com".to_owned(),
        })
    }

    /// Joins a Mattermost channel's call (the Calls plugin), for the voice sidecar
    /// to carry: the server, this session's token and the plugin's ICE servers.
    pub async fn join_mattermost_call(&self, call_id: &str) -> Result<crate::voice::MattermostCall, RestError> {
        let channel = call_id
            .strip_prefix(mattermost::translate::PLUGIN_CALL)
            .ok_or_else(|| RestError::incomplete("call: not a Mattermost call"))?;
        let credentials = self.rest.credentials().ok_or_else(|| RestError::incomplete("call: signed out"))?;
        let media = mattermost::calls::media(&self.rest).await;
        Ok(crate::voice::MattermostCall {
            server: self.rest.base().as_str().trim_end_matches('/').to_owned(),
            token: credentials.auth_token.clone(),
            channel_id: channel.to_owned(),
            user_id: self.info.user_id.clone(),
            ice_servers: media.ice_servers,
            screen: media.screen,
            camera: media.camera,
        })
    }

    /// Someone in a Mattermost call, by the session id the call gives them.
    pub fn plugin_call_person_name(&self, session: &str) -> Option<String> {
        let Backend::Mattermost(mm) = self.backend() else { return None };
        let user = self.plugin_call_people.lock().unwrap().get(session).cloned()?;
        mm.directory.display_name(&user)
    }

    /// Reads who is in a channel's Mattermost call, and their users.
    pub async fn ensure_plugin_call_people(&self, call_id: &str) {
        let Backend::Mattermost(mm) = self.backend() else { return };
        let Some(channel) = call_id.strip_prefix(mattermost::translate::PLUGIN_CALL) else { return };
        let people = mattermost::calls::sessions(&self.rest, channel).await;
        let users: Vec<String> = people.iter().map(|(_, user)| user.clone()).collect();
        self.plugin_call_people.lock().unwrap().extend(people);
        mm.directory.ensure(&self.rest, users).await;
    }

    /// A huddle attendee's name, from the Slack user behind its external id.
    pub fn huddle_person_name(&self, external_id: &str) -> Option<String> {
        let Backend::Slack(slack) = self.backend() else { return None };
        let user = crate::slack::translate::huddle_person(external_id);
        slack.directory.display_name(user).or_else(|| slack.directory.username(user))
    }

    /// Reads the Slack users behind these huddle attendees into the directory.
    pub async fn ensure_huddle_people(&self, external_ids: Vec<String>) {
        let Backend::Slack(slack) = self.backend() else { return };
        let users = external_ids.iter().map(|e| crate::slack::translate::huddle_person(e).to_owned());
        slack.service.ensure_people(users).await;
    }

    /// The session cookie a huddle's call window starts with, on a Slack account.
    pub fn huddle_cookie(&self) -> Option<zeroize::Zeroizing<String>> {
        self.info.slack.as_ref().map(|account| account.cookie.clone())
    }

    /// A Slack huddle's page in an app window signed in with this session,
    /// so it needs no sign-in of its own; answers the browser used.
    pub async fn open_huddle_window(&self, url: &str) -> Result<std::path::PathBuf, RestError> {
        let account = self.info.slack.as_ref().ok_or_else(|| RestError::incomplete("huddle: not a Slack account"))?;
        crate::slack::browser_login::open_signed_in(url, &account.cookie)
            .await
            .map_err(|e| RestError::incomplete(&format!("huddle window: {}", e.code)))
    }

    /// The call ringing here, started by the other member of a direct room.
    pub fn incoming_call(&self) -> Option<crate::call_ring::IncomingCall> {
        self.rings.lock().unwrap().current().cloned()
    }

    /// Answered or ignored here: it rings no more.
    pub fn dismiss_call(&self) {
        if let Some(call) = self.incoming_call() {
            if let Some(ringing) = self.teams_ringing.lock().unwrap().get(&call.rid) {
                ringing.record.step("prompt closed here", &[]);
            }
            self.finish_ring(&call.message_id, false);
        }
    }

    pub(crate) fn finish_ring(&self, id: &str, missed: bool) {
        let now = chrono::Utc::now().timestamp_millis();
        let (changed, notices) = self.rings.lock().unwrap().finish_ring(id, now, missed);
        for call in notices {
            let incoming = crate::notify::Incoming {
                rid: if call.rid.starts_with(crate::call_ring::TEAMS_RING_PREFIX) { String::new() } else { call.rid },
                id: call.message_id,
                author: call.caller_name.unwrap_or_default(),
                direct: true,
                body: Some(crate::i18n::t("voice_call.missed").to_owned()),
                ..Default::default()
            };
            let _ = self.events.send(SessionEvent::Incoming(Box::new(incoming)));
        }
        if changed {
            let _ = self.events.send(SessionEvent::CallRing);
        }
    }

    fn ringing_over(&self, id: &str, by: By, reason: &str) {
        self.teams_ringing.lock().unwrap().retain(|_, ringing| {
            if ringing.call_id != id {
                return true;
            }
            ringing.record.end(by, reason, None);
            false
        });
        self.teams_answerable.lock().unwrap().retain(|_, (message, ..)| message != id);
    }

    pub async fn decline_call_notice(&self, call_id: &str) -> Option<String> {
        let result = self.decline_call(call_id).await;
        (result.is_err() && self.info.teams.is_some()).then(|| crate::i18n::t("call.decline_failed").to_owned())
    }

    /// Declines a ringing call. kChat: its conference's `decline`. Rocket.Chat:
    /// `video-conference.cancel`, which only its licensed direct calls accept.
    /// Teams: the `reject` link its ring carried.
    pub async fn decline_call(&self, call_id: &str) -> Result<(), RestError> {
        let call = self.incoming_call().filter(|c| c.call_id == call_id);
        if let Some(call) = &call {
            self.ringing_over(&call.message_id, By::User, "declined");
            self.finish_ring(&call.message_id, false);
        }
        let decline = call.and_then(|c| c.decline);
        if call_id.starts_with(mattermost::translate::PLUGIN_CALL) {
            return Ok(());
        }
        match self.backend() {
            Backend::Mattermost(_) => mattermost::actions::decline_conference(&self.rest, call_id).await,
            Backend::Teams(teams) => match decline {
                Some(link) => teams.service.decline_call(&link).await,
                None => Ok(()),
            },
            Backend::Slack(_) => Err(crate::slack::not_supported("calls")),
            Backend::RocketChat => actions::cancel_call(&self.rest, call_id).await,
        }
    }

    fn teams_call(self: &Arc<Self>, envelope: &Value) {
        use crate::teams::frames::CallPush;
        crate::teams_call::debug_ring(envelope);
        match crate::teams::frames::call_push(envelope) {
            Some(CallPush::Ring(ring)) => {
                let ring = *ring;
                let me = self.info.user_id.as_str();
                if ring.caller_mri == me {
                    return;
                }
                let rid = ring.thread.clone().or_else(|| {
                    (!ring.multi_party).then(|| crate::teams::translate::one_on_one_id(me, &ring.caller_mri)).flatten()
                });
                let replace = self.teams_calls.active();
                let mut rings = self.rings.lock().unwrap();
                let rid = rid
                    .filter(|_| replace.is_none())
                    .filter(|rid| {
                        !self.teams_ringing.lock().unwrap().contains_key(rid)
                            && !self.teams_answerable.lock().unwrap().contains_key(rid)
                    })
                    .unwrap_or_else(|| format!("{}{}", crate::call_ring::TEAMS_RING_PREFIX, ring.call_id));
                let answerable = ring.answer.is_some();
                let decline_only = !answerable && !self.teams_call_possible(&rid);
                let mut name = ring.caller_name.as_deref().unwrap_or_default().trim().to_owned();
                if let Some(number) = ring.caller_mri.strip_prefix("4:").filter(|n| !name.contains(*n)) {
                    name = if name.is_empty() { number.to_owned() } else { format!("{name} ({number})") };
                }
                if name.is_empty() {
                    name = crate::i18n::t("call.unknown_caller").to_owned();
                }
                if ring.multi_party || ring.thread.is_some() {
                    name.push_str(" · ");
                    name.push_str(crate::i18n::t("call.group_ring"));
                }
                let expires = tokio::time::Instant::now() + Duration::from_millis(TEAMS_RING_MS as u64);
                let call = crate::call_ring::IncomingCall {
                    message_id: ring.call_id,
                    rid: rid.clone(),
                    call_id: rid,
                    caller_id: ring.caller_mri,
                    caller_name: Some(name),
                    decline_only,
                    end_and_answer: replace.is_some(),
                    until: chrono::Utc::now().timestamp_millis() + TEAMS_RING_MS,
                    decline: ring.reject,
                };
                use crate::call_ring::RingStatus;
                let status = rings.ring(call.clone());
                if status == RingStatus::Duplicate {
                    return;
                }
                let record = CallRecord::begin(Direction::Incoming);
                record.step(
                    "rings",
                    &[
                        Fact::Word(if ring.multi_party || ring.thread.is_some() { "group" } else { "1:1" }),
                        Fact::Word(if answerable { "can be answered here" } else { "cannot be answered here" }),
                    ],
                );
                self.teams_ringing
                    .lock()
                    .unwrap()
                    .insert(call.rid.clone(), Ringing { call_id: call.message_id.clone(), record, replace });
                if let Some(answer) = ring.answer {
                    self.teams_answerable
                        .lock()
                        .unwrap()
                        .insert(call.rid.clone(), (call.message_id.clone(), call.caller_id.clone(), answer));
                }
                drop(rings);
                if status == RingStatus::Showing {
                    let _ = self.events.send(SessionEvent::CallRing);
                }
                let weak = Arc::downgrade(self);
                let expiry = tokio::spawn(async move {
                    tokio::time::sleep_until(expires).await;
                    let Some(s) = weak.upgrade() else { return };
                    s.ringing_over(&call.message_id, By::App, "no_answer");
                    s.finish_ring(&call.message_id, true);
                });
                let mut tasks = self.tasks.lock().unwrap();
                tasks.retain(|t| !t.is_finished());
                tasks.push(expiry);
            }
            Some(CallPush::Moved { call_id, answered_elsewhere }) => {
                let _ = self.teams_call_pushes.send((tokio::time::Instant::now(), envelope.clone()));
                if let Some(id) = call_id.or_else(|| self.incoming_call().map(|call| call.message_id)) {
                    self.ringing_over(&id, By::Teams, "stopped ringing");
                    self.finish_ring(&id, !answered_elsewhere);
                }
            }
            None => {}
        }
    }

    fn call_signal(self: &Arc<Self>, signal: crate::call_ring::CallSignal) {
        use crate::call_ring::CallSignal;
        let now = chrono::Utc::now().timestamp_millis();
        match &signal {
            CallSignal::Over { message_id } => {
                if self.rings.lock().unwrap().over(message_id) {
                    let _ = self.events.send(SessionEvent::CallRing);
                }
            }
            CallSignal::Call { message_id, author_id, ts, .. } => {
                if self.info.mattermost == Some(mattermost::Flavor::Kchat)
                    && self.presence(&self.info.user_id) == Some(live::Presence::Busy)
                {
                    return;
                }
                if !self.rings.lock().unwrap().admit(message_id, author_id, *ts, &self.info.user_id, now) {
                    return;
                }
                let session = self.clone();
                let ring = tokio::spawn(async move { session.ring(signal).await });
                let mut tasks = self.tasks.lock().unwrap();
                tasks.retain(|t| !t.is_finished());
                tasks.push(ring);
            }
        }
    }

    /// The server's record of a call: Rocket.Chat's `video-conference.info`,
    /// None on Mattermost, where the post is the record.
    async fn call_check(&self, call_id: &str) -> Result<Option<crate::call_ring::CallCheck>, RestError> {
        match self.backend() {
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => return Ok(None),
            Backend::RocketChat => {}
        }
        let info = self.rest.get("video-conference.info", CallOptions::params([("callId", call_id)])).await?;
        crate::call_ring::rocketchat_check(&info).map(Some).ok_or_else(|| RestError::incomplete("no call record"))
    }

    /// Rings a call from the other member of a direct room until it is over,
    /// answered elsewhere or `RING_MS` passed.
    async fn ring(self: Arc<Self>, signal: crate::call_ring::CallSignal) {
        use crate::call_ring::{CallSignal, RING_CHECK_MS};
        let CallSignal::Call { rid, call_id, .. } = &signal else { return };
        let Some((peer, name)) = self
            .store
            .rooms()
            .into_iter()
            .find(|r| &r.rid == rid && r.kind == "d")
            .and_then(|r| Some((r.dm_other_uid?, r.name)))
            .or_else(|| {
                let Backend::Mattermost(mm) = self.backend() else { return None };
                let caller = mm.state.lock().unwrap().group_caller(call_id)?;
                let name = mm.directory.username(&caller).unwrap_or_else(|| caller.clone());
                Some((caller, name))
            })
        else {
            return;
        };
        let Ok(check) = self.call_check(call_id).await else { return };
        let me = self.info.user_id.clone();
        let now = || chrono::Utc::now().timestamp_millis();
        let decided =
            self.rings.lock().unwrap().decide(&signal, Some((&peer, Some(&name))), check.as_ref(), &me, now());
        let Some(call) = decided else { return };
        let _ = self.events.send(SessionEvent::CallRing);
        let weak = Arc::downgrade(&self);
        drop(self);
        loop {
            let wait = (call.until - now()).clamp(0, RING_CHECK_MS as i64) as u64;
            tokio::time::sleep(Duration::from_millis(wait)).await;
            let Some(s) = weak.upgrade() else { return };
            if s.rings.lock().unwrap().current().is_none_or(|c| c.message_id != call.message_id) {
                return;
            }
            let ended = now() >= call.until
                || (check.is_some() && matches!(s.call_check(&call.call_id).await, Ok(Some(c)) if c.ended(&me)));
            if ended {
                if s.rings.lock().unwrap().stop_if(|c| c.message_id == call.message_id) {
                    let _ = s.events.send(SessionEvent::CallRing);
                }
                return;
            }
        }
    }

    pub async fn finish_meeting(&self, link: &str) {
        if let Backend::Mattermost(mm) = self.backend()
            && self.info.mattermost == Some(mattermost::Flavor::Kchat)
        {
            let _ = mm.finish_meeting(link).await;
        }
    }

    pub async fn join_call(&self, call_id: &str) -> Result<String, RestError> {
        if call_id.starts_with(mattermost::translate::PLUGIN_CALL) {
            return Ok(call_id.to_owned());
        }
        match self.backend() {
            Backend::Mattermost(mm) => {
                return mm.meeting(None, Some(call_id)).await;
            }
            Backend::Slack(_) => return slack_call(call_id),
            Backend::Teams(teams) => return teams.join_url(call_id, self.teams_tenant()).await,
            Backend::RocketChat => {}
        }
        actions::join_call(&self.rest, call_id).await
    }

    /// The Teams account's tenant, which the conversation links carry.
    pub(crate) fn teams_tenant(&self) -> &str {
        self.info.teams.as_ref().map(|a| a.tenant_id.as_str()).unwrap_or_default()
    }

    /// The meeting's link to share, without anyone's token.
    pub async fn call_link(&self, call_id: &str) -> Result<String, RestError> {
        if call_id.starts_with(mattermost::translate::PLUGIN_CALL) {
            return Err(RestError::incomplete("call: a Mattermost call has no link of its own"));
        }
        match self.backend() {
            Backend::Mattermost(_) => {
                return mattermost::actions::answer_conference(&self.rest, call_id)
                    .await
                    .map(|url| crate::call::meeting_link(&url));
            }
            Backend::Slack(_) => return slack_call(call_id),
            Backend::Teams(teams) => return teams.join_url(call_id, self.teams_tenant()).await,
            Backend::RocketChat => {}
        }
        let url = match actions::call_url(&self.rest, call_id).await? {
            Some(url) => url,
            None => actions::join_call(&self.rest, call_id).await?,
        };
        Ok(crate::call::meeting_link(&url))
    }

    /// The root (`chat.getThreadMessages` never returns it) then every reply,
    /// by full pages: `count: 0` depends on `API_Allow_Infinite_Count`.
    pub async fn load_thread(&self, root_id: &str) -> Result<(), RestError> {
        match self.backend() {
            Backend::Mattermost(mm) => {
                return mm.load_thread(root_id).await;
            }
            Backend::Slack(slack) => return slack.load_thread(root_id).await,
            Backend::Teams(teams) => return teams.load_thread(root_id).await,
            Backend::RocketChat => {}
        }
        const PAGE: usize = 100;
        const MAX_PAGES: usize = 20;
        if let Ok(root) = self.rest.get("chat.getMessage", CallOptions::params([("msgId", root_id)])).await
            && let Some(doc) = root.get("message")
        {
            self.sync.ingest_messages(std::slice::from_ref(doc));
        }
        for page in 0..MAX_PAGES {
            let options = CallOptions::params([
                ("tmid", root_id.to_owned()),
                ("count", PAGE.to_string()),
                ("offset", (page * PAGE).to_string()),
            ]);
            let response = self.rest.get("chat.getThreadMessages", options).await?;
            let batch = response.get("messages").and_then(Value::as_array).cloned().unwrap_or_default();
            self.sync.ingest_messages(&batch);
            if batch.len() < PAGE {
                break;
            }
        }
        Ok(())
    }

    /// Sends into a thread when `thread_id` is set.
    pub async fn send_in(&self, rid: &str, text: &str, thread_id: Option<&str>) {
        self.send_reply(rid, text, thread_id, false).await;
    }

    /// `send_in`, a thread reply also sent to the room when `shown` (`tshow`,
    /// only where [`Session::also_in_room_available`]).
    pub async fn send_reply(&self, rid: &str, text: &str, thread_id: Option<&str>, shown: bool) {
        let text = crate::compose::fenced(text.trim());
        if text.is_empty() {
            return;
        }
        let shown = shown && self.also_in_room_available();
        self.outbox.enqueue_reply(rid, &text, thread_id, shown);
        self.outbox.process().await;
    }

    /// Whether a thread reply can also be sent to the room (`tshow`):
    /// Rocket.Chat only.
    pub fn also_in_room_available(&self) -> bool {
        match self.backend() {
            Backend::RocketChat => true,
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => false,
        }
    }

    /// The stored messages of every room whose words contain `term`
    /// (ignoring ASCII case), newest first, [`store::SEARCH_LIMIT`] at most,
    /// opened as the rooms show them. Encrypted ones count once unlocked:
    /// their words are never stored, so they are read here.
    ///
    /// [`store::SEARCH_LIMIT`]: crate::store::SEARCH_LIMIT
    pub fn search_local(&self, term: &str) -> Vec<crate::store::MessageRow> {
        let term = term.trim();
        if term.is_empty() {
            return Vec::new();
        }
        let limit = crate::store::SEARCH_LIMIT;
        let mut found: Vec<crate::store::MessageRow> =
            self.store.search_messages(term, limit).into_iter().map(|row| self.open_row(row)).collect();
        if self.e2e_unlocked() {
            let needle = term.to_ascii_lowercase();
            found.extend(
                self.store
                    .sealed_messages()
                    .into_iter()
                    .map(|row| self.open_row(row))
                    .filter(|row| row.text.as_deref().is_some_and(|text| text.to_ascii_lowercase().contains(&needle))),
            );
        }
        found.sort_by(|a, b| b.ts.cmp(&a.ts).then_with(|| b.id.cmp(&a.id)));
        found.dedup_by(|a, b| a.id == b.id);
        found.truncate(limit as usize);
        found
    }

    /// The account's Activity view from its stored messages (`activity::gather`).
    pub fn activity(&self) -> crate::activity::Activity {
        let me = crate::activity::Me { id: &self.info.user_id, username: &self.info.username };
        let rows = self
            .store
            .activity_candidates(me.id, crate::activity::CANDIDATES)
            .into_iter()
            .map(|row| self.open_row(row))
            .collect();
        let mut activity = crate::activity::gather(rows, me, &self.store.my_threads(me.id), &self.store.rooms());
        // People named as the room list and the timeline name them.
        let real_names = self.store.real_names();
        for item in &mut activity.items {
            item.author_label = self.person_label(&item.message.author_id);
            if item.reactors.is_empty() {
                continue;
            }
            let names = crate::activity::reaction_names(item.message.reactions.as_deref());
            for reactor in &mut item.reactors {
                let stored = names.get(reactor.as_str()).map_or("", String::as_str);
                *reactor = self.reactor_name_with(reactor, stored, real_names);
            }
        }
        activity
    }

    /// Whether rooms have invite links and discussions here: Rocket.Chat only.
    pub fn discussions_available(&self) -> bool {
        match self.backend() {
            Backend::RocketChat => true,
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => false,
        }
    }

    /// Whether I may share an invite link to the room: a channel or private
    /// group of a Rocket.Chat server, where my roles (global and in the room)
    /// grant `create-invite-links`. False when that could not be asked.
    pub async fn can_invite(&self, rid: &str) -> bool {
        if !self.discussions_available() || !matches!(self.store.room_kind(rid).as_deref(), Some("c" | "p")) {
            return false;
        }
        self.permissions(rid).await.is_some_and(|granted| granted.iter().any(|p| p == actions::INVITE_PERMISSION))
    }

    /// The room's invite link to share, valid 7 days for any number of uses:
    /// the direct one on `Site_Url` (else our base URL).
    pub async fn invite_link(&self, rid: &str) -> Result<String, RestError> {
        let id = match self.backend() {
            Backend::RocketChat => rocketchat::actions::find_or_create_invite(&self.rest, rid).await?,
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => {
                return Err(RestError::incomplete("invite: not on this server"));
            }
        };
        let base = self.settings().await.site_url.clone().unwrap_or_else(|| self.info.base_url.clone());
        Ok(actions::invite_link(&base, &id))
    }

    /// Whether I may still write in the room while it is read-only: my
    /// global and room roles grant `post-readonly` (Rocket.Chat; the server
    /// lets those post). False when that could not be asked.
    pub async fn may_post_read_only(&self, rid: &str) -> bool {
        match self.backend() {
            Backend::RocketChat => {}
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => return false,
        }
        self.permissions(rid).await.is_some_and(|g| g.iter().any(|p| p == actions::POST_READONLY_PERMISSION))
    }

    /// Whether a room's members, their roles and its settings can be
    /// managed from here (Rocket.Chat, a channel or private group).
    pub fn members_available(&self, rid: &str) -> bool {
        match self.backend() {
            Backend::RocketChat => matches!(self.store.room_kind(rid).as_deref(), Some("c" | "p")),
            Backend::Teams(_) => matches!(self.store.room_kind(rid).as_deref(), Some("c" | "p")),
            Backend::Mattermost(_) | Backend::Slack(_) => false,
        }
    }

    /// The room's kind when its members can be managed here.
    fn member_room(&self, rid: &str) -> Result<String, RestError> {
        match self.backend() {
            Backend::RocketChat => {}
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => {
                return Err(RestError::incomplete("members: not on this server"));
            }
        }
        self.store
            .room_kind(rid)
            .filter(|k| k == "c" || k == "p")
            .ok_or_else(|| RestError::incomplete("members: not a channel or group"))
    }

    /// A page of the room's members, owners and moderators first, `filter`
    /// searched by the server; read each time, never stored.
    pub async fn room_members(&self, rid: &str, filter: &str, offset: u32) -> Result<members::MemberPage, RestError> {
        if let Backend::Teams(teams) = self.backend() {
            return teams.members(rid).await;
        }
        self.member_room(rid)?;
        rocketchat::actions::members(&self.rest, rid, filter, offset).await
    }

    /// What my global and room roles let me do on others in the room
    /// (`set-moderator`, `set-owner`, `remove-user`); nothing when that
    /// could not be asked.
    pub async fn member_rights(&self, rid: &str) -> members::MemberRights {
        // Teams exposes the roster read-only: no add, remove or role change.
        if !self.members_available(rid) || matches!(self.backend(), Backend::Teams(_)) {
            return members::MemberRights::default();
        }
        self.permissions(rid).await.map(|g| members::MemberRights::from_granted(&g)).unwrap_or_default()
    }

    /// Whether my roles grant `edit-room`: the room's texts and read-only flag.
    pub async fn can_edit_room(&self, rid: &str) -> bool {
        self.members_available(rid)
            && !matches!(self.backend(), Backend::Teams(_))
            && self.permissions(rid).await.is_some_and(|g| g.iter().any(|p| p == members::EDIT_ROOM))
    }

    /// What the room's settings editor may change here, None when it is not
    /// offered: Rocket.Chat what `edit-room` grants, Mattermost, kChat and
    /// Slack a channel's name, Teams a channel's name.
    pub async fn editable_settings(&self, rid: &str) -> Option<members::EditableSettings> {
        let channel = matches!(self.store.room_kind(rid).as_deref(), Some("c" | "p"));
        match self.backend() {
            Backend::RocketChat => self.can_edit_room(rid).await.then_some(members::EditableSettings::ALL),
            Backend::Mattermost(_) | Backend::Slack(_) => channel.then_some(members::EditableSettings::NAME),
            Backend::Teams(teams) => teams.renamable(rid).then_some(members::EditableSettings::NAME),
        }
    }

    /// Gives (`put`) or takes a room role from `user_id`.
    pub async fn set_member_role(
        &self,
        rid: &str,
        user_id: &str,
        role: members::Role,
        put: bool,
    ) -> Result<(), RestError> {
        let kind = self.member_room(rid)?;
        rocketchat::actions::set_member_role(&self.rest, &kind, rid, user_id, role, put).await
    }

    /// Removes `user_id` from the room.
    pub async fn remove_member(&self, rid: &str, user_id: &str) -> Result<(), RestError> {
        let kind = self.member_room(rid)?;
        rocketchat::actions::remove_member(&self.rest, &kind, rid, user_id).await
    }

    /// Saves what changed between `before` and `after`; false when nothing
    /// did, and nothing was sent.
    pub async fn save_room_settings(
        &self,
        rid: &str,
        before: &members::RoomSettings,
        after: &members::RoomSettings,
    ) -> Result<bool, RestError> {
        let name = members::renamed(before, after).map_err(RestError::incomplete)?;
        match self.backend() {
            Backend::RocketChat => {
                self.member_room(rid)?;
                let Some(fields) = members::settings_changes(before, after) else { return Ok(false) };
                rocketchat::actions::save_room_settings(&self.rest, rid, fields).await?;
            }
            Backend::Mattermost(_) => {
                let Some(name) = &name else { return Ok(false) };
                mattermost::actions::rename(&self.rest, rid, name).await?;
            }
            Backend::Slack(slack) => {
                let Some(name) = &name else { return Ok(false) };
                slack.rename(rid, name).await?;
            }
            Backend::Teams(teams) => {
                let Some(name) = &name else { return Ok(false) };
                teams.rename(rid, name, self.teams_tenant()).await?;
            }
        }
        if let Some(name) = name {
            self.store.write(|w| w.set_room_display_name(rid, &name));
        }
        Ok(true)
    }

    /// Creates a discussion of `prid` named `name`, from the message `pmid`
    /// when there is one, with a first message `reply`; stored and listed
    /// before it returns, so it opens at once. Its rid.
    pub async fn create_discussion(
        &self,
        prid: &str,
        name: &str,
        pmid: Option<&str>,
        reply: Option<&str>,
    ) -> Result<String, RestError> {
        // The server takes an empty name and makes a nameless room.
        let name = name.trim();
        if name.is_empty() {
            return Err(RestError::incomplete("discussion: no name"));
        }
        let room = match self.backend() {
            Backend::RocketChat => rocketchat::actions::create_discussion(&self.rest, prid, name, pmid, reply).await?,
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => {
                return Err(RestError::incomplete("discussion: not on this server"));
            }
        };
        let rid = room.get("_id").and_then(Value::as_str).unwrap_or_default().to_owned();
        self.sync.ingest_room(&room);
        self.sync.catch_up_global().await?;
        Ok(rid)
    }

    /// Whether this account creates channels and private groups from the app:
    /// Rocket.Chat only (Mattermost and kChat channels are made on their own
    /// servers' clients). The server still checks `create-c` / `create-p`.
    pub fn channels_creatable(&self) -> bool {
        match self.backend() {
            Backend::RocketChat => true,
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => false,
        }
    }

    /// Creates a channel named `name`, or a private group when `private`, with
    /// me as its owner and only member; stored and listed before it returns, so
    /// it opens at once. Its rid. A refusal reads through
    /// `rocketchat::actions::creation_refusal`.
    pub async fn create_channel(&self, name: &str, private: bool) -> Result<String, RestError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(RestError::incomplete("channel: no name"));
        }
        let room = match self.backend() {
            Backend::RocketChat => rocketchat::actions::create_channel(&self.rest, name, private).await?,
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => {
                return Err(RestError::incomplete("channel: not on this server"));
            }
        };
        let rid = room.get("_id").and_then(Value::as_str).unwrap_or_default().to_owned();
        self.sync.ingest_room(&room);
        // The room exists once the server answered: a failed catch-up must not
        // call it a failure (a retry would say the name is taken). The stream
        // and the next catch-up bring its subscription.
        let _ = self.sync.catch_up_global().await;
        Ok(rid)
    }

    /// Reaches a discussion from its card: listed already, or joined when it
    /// belongs to a public channel; one of a private group is for its members.
    pub async fn open_discussion(&self, drid: &str) -> Result<DiscussionAccess, RestError> {
        match self.backend() {
            Backend::RocketChat => {}
            Backend::Mattermost(_) | Backend::Slack(_) | Backend::Teams(_) => {
                return Err(RestError::incomplete("discussion: not on this server"));
            }
        }
        if self.store.listed(drid) {
            return Ok(DiscussionAccess::Listed);
        }
        let kind = match rocketchat::actions::room_info(&self.rest, drid).await {
            Ok(info) => info.kind,
            // Refused (not a member, gone): no way in from here.
            Err(e) if e.status != 0 && e.status != 429 && e.status < 500 => return Ok(DiscussionAccess::MembersOnly),
            Err(e) => return Err(e),
        };
        if kind != "c" {
            return Ok(DiscussionAccess::MembersOnly);
        }
        rocketchat::actions::join(&self.rest, drid).await?;
        self.sync.catch_up_global().await?;
        Ok(DiscussionAccess::Joined)
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    pub fn shutdown(&self) {
        let mut tasks = self.tasks.lock().unwrap();
        self.closed.store(true, Ordering::SeqCst);
        if let Backend::Teams(teams) = self.backend() {
            teams.set_live(None);
        }
        self.transport.close();
        for task in tasks.drain(..) {
            task.abort();
        }
    }
}

/// A Slack huddle's call id is its page in Slack's web app: only such a page opens.
/// Slack's two presences: `active` is online, anything else away.
fn slack_presence(presence: &str) -> Option<live::Presence> {
    match presence {
        "active" => Some(live::Presence::Online),
        "away" => Some(live::Presence::Away),
        _ => None,
    }
}

/// Slack only knows automatic and away: busy and offline are away there.
async fn set_slack_presence(rest: &RestClient, chosen: live::Presence) -> Result<live::Presence, RestError> {
    let (value, confirmed) = match chosen {
        live::Presence::Online => ("auto", live::Presence::Online),
        _ => ("away", live::Presence::Away),
    };
    rest.post("users.setPresence", CallOptions::params([("presence", value)])).await?;
    Ok(confirmed)
}

fn slack_call(call_id: &str) -> Result<String, RestError> {
    crate::slack::translate::huddle_page(call_id).ok_or_else(|| RestError::incomplete("huddle: not a Slack page"))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn teams_session() -> (Arc<Session>, tempfile::TempDir, tokio::net::TcpListener) {
        use crate::teams::auth::{Endpoints, Routes, Tokens};
        // Takes connections and never answers one.
        let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", silent.local_addr().unwrap());
        let info = SessionInfo {
            base_url: crate::teams::auth::ORIGIN.into(),
            user_id: "8:orgid:00000000-0000-4000-8000-0000000000aa".into(),
            username: "Me".into(),
            auth_token: String::new(),
            native: None,
            mattermost: None,
            slack: None,
            teams: Some(crate::teams::auth::TeamsAccount {
                tenant_id: "00000000-0000-4000-8000-000000000001".into(),
                refresh: zeroize::Zeroizing::new("synthetic".into()),
            }),
        };
        let routes = Routes { chat: format!("{base}/chat"), aggregator: format!("{base}/csa"), ..Default::default() };
        let tokens = Tokens::preset_on(
            &crate::teams::session(&info).unwrap(),
            Endpoints::on(&base),
            routes,
            "skype",
            "aggregator",
        );
        let dir = tempfile::tempdir().unwrap();
        let session = Session::start_on(info, &dir.path().join("a.db"), Some(tokens)).unwrap();
        (session, dir, silent)
    }

    #[tokio::test]
    async fn a_ring_does_not_wait_for_the_message_before_it() {
        let (session, _dir, _silent) = teams_session().await;
        let mut rings = session.teams_call_pushes.subscribe();
        let (live, events) = tokio::sync::mpsc::unbounded_channel();
        let listener = tokio::spawn(Session::listen_live(Arc::downgrade(&session), events));
        let event = |name: &str, data: Value| LiveEvent::Event { name: name.to_owned(), data, broadcast: Value::Null };
        let message = json!({"id": "100", "messagetype": "Text", "content": "hello", "from": "8:orgid:bob",
            "conversationid": "19:unknown@thread.v2"});
        live.send(event("NewMessage", message)).unwrap();
        live.send(event(crate::teams::live::CALL_AGENT_EVENT, json!({"ring": true}))).unwrap();
        let ring = tokio::time::timeout(Duration::from_secs(3), rings.recv()).await.expect("the ring waited");
        assert_eq!(ring.unwrap().1, json!({"ring": true}));
        listener.abort();
        session.shutdown();
    }

    #[tokio::test]
    async fn teams_rings_without_a_conversation_and_keeps_each_invitations_links() {
        use base64::Engine;
        let (session, _dir, _silent) = teams_session().await;
        let unknown = crate::i18n::t("call.unknown_caller");
        let group = format!("Ada · {}", crate::i18n::t("call.group_ring"));
        for (id, caller, name, multi, shown) in [
            ("phone", "4:+15550100", Some("Front desk"), false, "Front desk (+15550100)"),
            ("personal", "8:live:.cid.0a1b", None, false, unknown),
            ("group", "8:orgid:caller", Some("Ada"), true, &group),
            ("no-attach", "4:123", None, false, "123"),
        ] {
            let attach = (id != "no-attach").then(|| format!("https://x/attach/{id}"));
            let reject = format!("https://x/reject/{id}");
            let gp = json!({
                "callNotification": {
                    "from": {"id": caller, "displayName": name},
                    "links": {"attach": attach, "reject": reject}
                },
                "conversationInvitation": {"conversationController": "https://x/conv/1", "isMultiParty": multi},
                "debugContent": {"callId": id}
            });
            let body = json!({"evt": 107, "gp": base64::engine::general_purpose::STANDARD.encode(gp.to_string())});
            session.teams_call(&json!({"id": 1, "body": body.to_string()}));
            let call = session.incoming_call().unwrap();
            assert_eq!(call.message_id, id);
            assert_eq!(call.rid, format!("teams-ring:{id}"));
            assert_eq!(call.call_id, call.rid);
            assert_eq!(call.caller_name.as_deref(), Some(shown));
            assert_eq!(call.decline, Some(reject));
            assert_eq!(call.decline_only, attach.is_none());
            assert_eq!(session.teams_answerable.lock().unwrap().get(&call.rid).map(|a| a.2.attach.clone()), attach);
            assert!(session.join_call(&call.rid).await.is_err());
            let _ = session.decline_call(&call.rid).await;
            assert!(session.incoming_call().is_none());
            assert!(!session.teams_call_answerable(&call.rid));
        }
        session.shutdown();
    }

    fn pushed(body: Value) -> Value {
        json!({"id": 1, "body": body.to_string()})
    }

    fn invite(session: &Session, id: &str) -> Value {
        use base64::Engine;
        let gp = json!({
            "callNotification": {
                "from": {"id": "8:orgid:00000000-0000-4000-8000-0000000000bb", "displayName": id},
                "to": {"id": session.info.user_id, "participantId": "rung"},
                "links": {"attach": format!("https://x/{id}/attach"), "reject": format!("https://x/{id}/reject")}
            },
            "conversationInvitation": {"conversationController": "https://x/conv/1", "isMultiParty": false},
            "debugContent": {"callId": id}
        });
        pushed(json!({"evt": 107, "gp": base64::engine::general_purpose::STANDARD.encode(gp.to_string())}))
    }

    fn moved(evt: i64, id: &str) -> Value {
        use base64::Engine;
        use std::io::Write;
        let mut zip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        zip.write_all(json!({"correlationId": id}).to_string().as_bytes()).unwrap();
        pushed(json!({"evt": evt, "cp": base64::engine::general_purpose::STANDARD.encode(zip.finish().unwrap())}))
    }

    #[tokio::test(start_paused = true)]
    async fn teams_rings_for_one_minute_unless_picked_up_earlier() {
        let (session, _dir, _silent) = teams_session().await;
        let advance = |seconds| tokio::time::advance(Duration::from_secs(seconds));
        session.teams_call(&invite(&session, "first"));
        let first = session.incoming_call().unwrap();
        advance(50).await;
        tokio::task::yield_now().await;
        assert_eq!(session.incoming_call(), Some(first.clone()));
        session.teams_call(&moved(115, "first"));
        assert!(session.incoming_call().is_none());
        assert!(!session.teams_call_answerable(&first.rid));

        session.teams_call(&invite(&session, "second"));
        let second = session.incoming_call().unwrap();
        advance(59).await;
        tokio::task::yield_now().await;
        assert!(session.teams_call_answerable(&second.rid));
        session.teams_call(&invite(&session, "second"));
        assert_eq!(session.incoming_call(), Some(second.clone()));
        advance(1).await;
        tokio::task::yield_now().await;
        assert!(session.incoming_call().is_none());
        assert!(!session.teams_call_answerable(&second.rid));
        session.shutdown();
    }

    #[tokio::test]
    async fn teams_waiting_invitation_keeps_its_links_and_only_a_missed_one_notifies() {
        let (session, _dir, _silent) = teams_session().await;
        let mut events = session.events();
        session.teams_call(&invite(&session, "one"));
        let first = session.incoming_call().unwrap();
        assert_eq!(events.try_recv(), Ok(SessionEvent::CallRing));
        session.teams_call(&invite(&session, "two"));
        session.teams_call(&invite(&session, "two"));
        session.teams_call(&invite(&session, "three"));
        session.teams_call(&invite(&session, "four"));
        session.teams_call(&moved(115, "three"));
        assert!(events.try_recv().is_err());
        session.teams_call(&moved(116, "four"));
        session.teams_call(&moved(116, "four"));
        let SessionEvent::Incoming(missed) = events.try_recv().unwrap() else { panic!("missing notice") };
        assert_eq!(missed.author, "four");
        assert_eq!(missed.body.as_deref(), Some(crate::i18n::t("voice_call.missed")));
        assert!(events.try_recv().is_err());
        assert_eq!(session.incoming_call().unwrap(), first);
        assert_eq!(session.teams_answerable.lock().unwrap()[&first.rid].2.attach, "https://x/one/attach");
        session.teams_call(&moved(116, "one"));
        assert_eq!(events.try_recv(), Ok(SessionEvent::CallRing));
        let next = session.incoming_call().unwrap();
        assert_eq!(next.message_id, "two");
        assert_ne!(first.rid, next.rid);
        assert_eq!(next.decline.as_deref(), Some("https://x/two/reject"));
        assert_eq!(session.teams_answerable.lock().unwrap()[&next.rid].2.attach, "https://x/two/attach");
        session.finish_ring("one", false);
        assert_eq!(session.incoming_call().unwrap(), next);
        assert_eq!(
            session.decline_call_notice(&next.call_id).await.as_deref(),
            Some(crate::i18n::t("call.decline_failed"))
        );
        assert!(session.incoming_call().is_none());
        assert!(session.teams_answerable.lock().unwrap().is_empty());
        assert_eq!(events.try_recv(), Ok(SessionEvent::CallRing));
        assert!(events.try_recv().is_err());
        session.shutdown();
    }

    #[tokio::test]
    async fn teams_does_not_ring_again_after_pickup_elsewhere_or_a_late_invite() {
        let (session, _dir, _silent) = teams_session().await;
        session.teams_call(&invite(&session, "one"));
        let room = session.incoming_call().unwrap().rid;
        assert!(session.teams_call_answerable(&room));
        session.teams_call(&moved(116, "two"));
        assert!(session.incoming_call().is_some());
        session.teams_call(&moved(115, "one"));
        assert!(session.incoming_call().is_none());
        session.teams_call(&invite(&session, "one"));
        session.teams_call(&invite(&session, "two"));
        assert!(session.incoming_call().is_none());
        assert!(!session.teams_call_answerable(&room));
        session.teams_call(&invite(&session, "three"));
        assert_eq!(session.incoming_call().unwrap().message_id, "three");
        session.shutdown();
    }

    #[test]
    fn server_input_is_normalized() {
        assert_eq!(normalize_server("chat.example.com/").unwrap().as_str(), "https://chat.example.com/");
        assert_eq!(normalize_server(" http://localhost:3000 ").unwrap().as_str(), "http://localhost:3000/");
        assert!(normalize_server("").is_none());
    }

    #[test]
    fn websocket_url_follows_scheme_and_path() {
        assert_eq!(websocket_url(&"https://a.b/chat".parse().unwrap()).as_str(), "wss://a.b/chat/websocket");
        assert_eq!(websocket_url(&"http://localhost:3000".parse().unwrap()).as_str(), "ws://localhost:3000/websocket");
    }

    #[test]
    fn password_method_hashes() {
        assert_eq!(
            two_factor_code("password", "secret").code,
            "2bb80d537b1da3e38bd30361aa855686bde0eacd7162fef6a25fe97bf527a25b"
        );
        assert_eq!(two_factor_code("totp", " 123456 ").code, "123456");
    }
}
