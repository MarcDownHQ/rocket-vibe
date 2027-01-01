//! The Trouter connections of a Teams account, behind the same `LiveEvent`
//! feed the other live sockets use. Chat events arrive for every conversation
//! once the chat endpoint is registered: there is nothing to subscribe per
//! room. Calls ring on a second socket of their own: since December 2026 a
//! calling registration on the chat socket's path silences its chat pushes.
//! One actor owns each socket; the handle only sends commands.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use tokio_tungstenite::MaybeTlsStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error as WsError, Message as WsMessage};

use super::auth::Tokens;
use super::frames::{self, Frame};
use rv_provider::socket::State;
use rv_provider::socket::{LiveEvent, Sink, Stream};

const HANDSHAKE: Duration = Duration::from_secs(15);
/// Trouter closes a socket that sends nothing for its 70 s heartbeat timeout and
/// pushes no heartbeat of its own: the client sends one this often, answered by a noop.
const HEARTBEAT_EVERY: Duration = Duration::from_secs(30);
const SILENCE_MAX: Duration = Duration::from_secs(100);
/// How long a socket asked to prove itself may stay silent after a heartbeat.
const PROOF: Duration = Duration::from_secs(4);
const REGISTER_AGAIN: Duration = Duration::from_secs(40 * 60);
const REGISTRATION_TTL: u64 = 3600;
/// How long the calls socket waits before connecting again on its own after a
/// loss, each up to a fifth longer and the first one anything up to itself;
/// the chat socket's losses are the session's to retry.
const CALLS_RETRY: [Duration; 6] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(15),
    Duration::from_secs(30),
];
/// How long the calls socket holds before its next loss counts as a first one.
const CALLS_STEADY: Duration = Duration::from_secs(60);
/// How long calls may be out of reach before it is said.
const UNREACHED: Duration = Duration::from_secs(30);
/// How long before its end a calls socket is replaced.
const HANDOVER: Duration = Duration::from_secs(60);
const RETIRING: Duration = Duration::from_secs(1);
/// How often an endpoint kept online says it is active again; Teams' web app
/// reports on user input, Unified Presence turning an endpoint Away after ~5 min.
const ACTIVITY_EVERY: Duration = Duration::from_secs(150);
/// How often the wall clock is held against the monotonic one, and how far
/// ahead it must be to mean the machine slept.
const WAKE_CHECK: Duration = Duration::from_secs(5);
const SLEPT: Duration = Duration::from_secs(10);
/// How long before a registration's end its renewal gives up.
const RENEWAL_MARGIN: Duration = Duration::from_secs(60);
const RENEWAL_WAIT: Duration = Duration::from_secs(5);
const RENEWAL_WAIT_MAX: Duration = Duration::from_secs(120);
const TROUTER_HOSTS: &str = ".trouter.teams.microsoft.com";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Role {
    Chat,
    Calls,
}

impl Role {
    /// The registrar's `(appId, templateKey)` for this socket's only registration.
    fn app(self) -> (&'static str, &'static str) {
        match self {
            Role::Chat => ("TeamsCDLWebWorker", "TeamsCDLWebWorker_2.6"),
            Role::Calls => ("SkypeSpacesWeb", "SkypeSpacesWeb_2.6"),
        }
    }

    /// The client name Trouter is told (`tc.ua`), as the web app's two sockets say.
    fn client_info(self) -> String {
        let ua = match self {
            Role::Chat => "TeamsCDL",
            Role::Calls => "SkypeSpaces",
        };
        json!({"cv": "2026.10.0.1", "ua": ua, "hr": "", "v": "1415/26.10.0.0"}).to_string()
    }
}
/// The `LiveEvent` name of a pushed call; its data is the pushed request, read
/// again with [`frames::call_push`].
pub const CALL_EVENT: &str = "TeamsCall";
/// A push to a callback of a call this client placed.
pub const CALL_AGENT_EVENT: &str = "TeamsCallAgent";
/// Presence changes Unified Presence pushed: `{presence: [...]}`.
pub const PRESENCE_EVENT: &str = "TeamsPresence";
/// The chat registration made on this socket: `{trouterUri, registration}`,
/// where presence subscriptions point.
pub const REGISTERED_EVENT: &str = "TeamsRegistered";
/// Whether calls stopped reaching this account: a boolean.
pub const CALLS_LOST_EVENT: &str = "TeamsCallsLost";

enum Command {
    Open,
    Close,
    Activity,
    Prove,
}

#[derive(Clone)]
pub struct LiveHandle {
    commands: mpsc::UnboundedSender<Command>,
    calls: mpsc::UnboundedSender<Command>,
    keep_online: Arc<AtomicBool>,
}

impl LiveHandle {
    /// Opens what is closed, at once whatever either socket was waiting for.
    pub fn open(&self) {
        let _ = self.commands.send(Command::Open);
        let _ = self.calls.send(Command::Open);
    }

    /// Voluntary close: never reported as `Lost`.
    pub fn close(&self) {
        let _ = self.commands.send(Command::Close);
        let _ = self.calls.send(Command::Close);
    }

    /// Has both sockets prove they still reach Trouter: one that stays silent
    /// is replaced at once.
    pub fn prove(&self) {
        let _ = self.commands.send(Command::Prove);
        let _ = self.calls.send(Command::Prove);
    }

    /// Whether this endpoint keeps saying it is active, holding my status
    /// online while the account is connected; said on the socket at once.
    pub fn set_keep_online(&self, on: bool) {
        self.keep_online.store(on, Ordering::SeqCst);
        let _ = self.commands.send(Command::Activity);
    }
}

pub fn spawn(tokens: Arc<Tokens>) -> (LiveHandle, mpsc::UnboundedReceiver<LiveEvent>) {
    let (commands, rx) = mpsc::unbounded_channel();
    let (calls, calls_rx) = mpsc::unbounded_channel();
    let (events, events_rx) = mpsc::unbounded_channel();
    let keep_online = Arc::new(AtomicBool::new(true));
    let (reached, reach) = watch::channel(true);
    tokio::spawn(tell_reach(reach, events.clone()));
    let reached = Arc::new(reached);
    let actor = |role| Actor {
        role,
        reached: reached.clone(),
        tokens: tokens.clone(),
        events: events.clone(),
        keep_online: keep_online.clone(),
        epid: endpoint_id(),
    };
    tokio::spawn(actor(Role::Chat).run(rx));
    tokio::spawn(actor(Role::Calls).run(calls_rx));
    (LiveHandle { commands, calls, keep_online }, events_rx)
}

/// Says when calls have been out of reach for [`UNREACHED`], then when they are back.
async fn tell_reach(mut reached: watch::Receiver<bool>, events: mpsc::UnboundedSender<LiveEvent>) {
    let mut lost = false;
    loop {
        let up = *reached.borrow_and_update();
        if up == lost {
            if !up {
                match tokio::time::timeout(UNREACHED, reached.changed()).await {
                    Ok(Ok(())) => continue,
                    Ok(Err(_)) => return,
                    Err(_) => {}
                }
            }
            lost = !up;
            let (name, data) = (CALLS_LOST_EVENT.to_owned(), Value::Bool(lost));
            let _ = events.send(LiveEvent::Event { name, data, broadcast: Value::Null });
        }
        if reached.changed().await.is_err() {
            return;
        }
    }
}

/// How long to wait before the calls socket's next attempt.
#[derive(Default)]
struct Backoff {
    failures: usize,
    since: Option<Instant>,
}

impl Backoff {
    fn registered(&mut self, now: Instant) {
        self.since = Some(now);
    }

    /// The wait after a loss or a failed attempt, `jitter` between 0 and 1.
    fn lost(&mut self, now: Instant, jitter: f64) -> Duration {
        if self.since.take().is_some_and(|since| now.saturating_duration_since(since) >= CALLS_STEADY) {
            self.failures = 0;
        }
        let wait = CALLS_RETRY[self.failures.min(CALLS_RETRY.len() - 1)];
        self.failures += 1;
        if self.failures == 1 { wait.mul_f64(jitter) } else { wait.mul_f64(1. + jitter / 5.) }
    }
}

async fn at(when: Option<Instant>) {
    match when {
        Some(when) => tokio::time::sleep_until(when).await,
        None => std::future::pending().await,
    }
}

fn jitter() -> f64 {
    let mut b = [0u8; 1];
    getrandom::fill(&mut b).map_or(1., |()| f64::from(b[0]) / 255.)
}

/// A fresh version-4 UUID naming this connection's endpoint.
pub(crate) fn endpoint_id() -> Option<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).ok()?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Some(format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]))
}

fn registration(id: &str, surl: &str, (app, template): (&str, &str), ttl: u64) -> Value {
    json!({
        "clientDescription": {
            "appId": app, "aesKey": "", "languageId": "en-US", "platform": "chrome",
            "templateKey": template, "platformUIVersion": "49/26.10.0.0",
        },
        "registrationId": id,
        "nodeId": "",
        "transports": {"TROUTER": [{"context": "", "path": surl, "ttl": ttl.min(REGISTRATION_TTL)}]},
    })
}

/// Where Unified Presence pushes for the registration at `surl`.
fn presence_uri(surl: &str) -> String {
    format!("{}/unifiedPresenceService", surl.trim_end_matches('/'))
}

/// An `https` URL on one of Trouter's hosts.
fn trouter_url(raw: &str) -> Option<url::Url> {
    let url = url::Url::parse(raw).ok()?;
    let host = url.host_str()?;
    (url.scheme() == "https" && url.username().is_empty() && host.ends_with(TROUTER_HOSTS)).then_some(url)
}

/// The machine slept between two looks at the clocks: the wall clock moved
/// further than the monotonic one, and the socket may be long dead.
struct Clocks {
    wall: SystemTime,
    mono: Instant,
}

impl Clocks {
    fn now() -> Self {
        Clocks { wall: SystemTime::now(), mono: Instant::now() }
    }

    fn slept(&self, now: &Clocks) -> bool {
        let wall = now.wall.duration_since(self.wall).unwrap_or_default();
        wall.saturating_sub(now.mono.saturating_duration_since(self.mono)) > SLEPT
    }
}

enum Ended {
    Closed,
    Lost,
    /// Lost to a sleep: worth connecting again at once.
    Slept,
    /// Found dead when asked to prove itself: replaced at once, by the socket's own actor.
    Silent,
    Dropped,
}

/// Why no socket was opened or registered: a refused Skype token is worth a new one.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Failed {
    Refused,
    Other { retry_after: Option<u64> },
}

impl Failed {
    fn status(response: &reqwest::Response) -> Option<Self> {
        match response.status().as_u16() {
            200..300 => None,
            401 | 403 => Some(Failed::Refused),
            _ => Some(Failed::Other { retry_after: super::auth::retry_after(response.headers()) }),
        }
    }
}

const FAILED: Failed = Failed::Other { retry_after: None };

/// The wait before renewing again a registration that has `left` to live;
/// None when that would outlive it.
fn renewal_pause(failed: &Failed, wait: Duration, left: Duration) -> Option<Duration> {
    let pause = match failed {
        Failed::Other { retry_after: Some(seconds) } => Duration::from_secs(*seconds).max(wait),
        _ => wait,
    };
    (pause + RENEWAL_MARGIN < left).then_some(pause)
}

struct Socket {
    sink: Sink,
    stream: Stream,
    place: Place,
    peer: Option<SocketAddr>,
}

/// The address this machine would reach `peer` from now, `None` without a
/// network: a datagram socket is given its route, and nothing is sent.
fn home(peer: SocketAddr) -> Option<IpAddr> {
    let any = if peer.is_ipv4() { IpAddr::from(Ipv4Addr::UNSPECIFIED) } else { Ipv6Addr::UNSPECIFIED.into() };
    let socket = UdpSocket::bind((any, 0)).ok()?;
    socket.connect(peer).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// Where Trouter receives for this socket.
#[derive(Clone)]
struct Place {
    epid: String,
    surl: String,
    expires: Option<Instant>,
}

impl Place {
    fn ttl(&self) -> u64 {
        self.expires
            .map_or(REGISTRATION_TTL, |end| end.saturating_duration_since(Instant::now()).as_secs())
            .min(REGISTRATION_TTL)
    }

    /// When the socket taking over from this one is opened.
    fn handover(&self) -> Option<Instant> {
        let end = self.expires?;
        end.checked_sub(HANDOVER.min(end.saturating_duration_since(Instant::now()) / 2))
    }
}

/// What one look at the socket leaves to do.
enum Step {
    Go,
    Lost,
    Prove,
    Silent,
    /// The socket taking over, `None` when it could not be opened.
    Next(Option<Socket>),
}

struct Actor {
    role: Role,
    /// Whether calls reach this account, or are not wanted.
    reached: Arc<watch::Sender<bool>>,
    tokens: Arc<Tokens>,
    events: mpsc::UnboundedSender<LiveEvent>,
    keep_online: Arc<AtomicBool>,
    epid: Option<String>,
}

impl Actor {
    fn emit(&self, event: LiveEvent) {
        let _ = self.events.send(event);
    }

    /// The socket's state, the session's to follow: the chat socket's only.
    fn emit_state(&self, event: LiveEvent) {
        if self.role == Role::Chat {
            self.emit(event);
        }
    }

    fn reach(&self, up: bool) {
        if self.role == Role::Calls {
            self.reached.send_if_modified(|was| std::mem::replace(was, up) != up);
        }
    }

    async fn run(self, mut commands: mpsc::UnboundedReceiver<Command>) {
        let mut wanted = false;
        let mut backoff = Backoff::default();
        loop {
            if !wanted {
                match commands.recv().await {
                    None => return,
                    Some(Command::Open) => wanted = true,
                    Some(Command::Close | Command::Activity | Command::Prove) => continue,
                }
            }
            self.emit_state(LiveEvent::State(State::Connecting));
            self.reach(false);
            let ended = match self.connect().await {
                Some(socket) => self.serve(socket, &mut commands, &mut backoff).await,
                None => Ended::Lost,
            };
            self.emit_state(LiveEvent::State(State::Closed));
            self.reach(matches!(ended, Ended::Dropped | Ended::Closed));
            match ended {
                Ended::Dropped => return,
                Ended::Closed => wanted = false,
                Ended::Lost | Ended::Slept if self.role == Role::Chat => {
                    self.emit(LiveEvent::Lost);
                    wanted = false;
                }
                Ended::Silent if self.role == Role::Chat => self.emit(LiveEvent::Lost),
                Ended::Slept | Ended::Silent => {}
                Ended::Lost => {
                    let pause = tokio::time::sleep(backoff.lost(Instant::now(), jitter()));
                    tokio::pin!(pause);
                    loop {
                        tokio::select! {
                            _ = &mut pause => break,
                            command = commands.recv() => match command {
                                None => return,
                                Some(Command::Close) => {
                                    self.reach(true);
                                    wanted = false;
                                    break;
                                }
                                Some(Command::Open | Command::Prove) => break,
                                Some(Command::Activity) => {}
                            },
                        }
                    }
                }
            }
        }
    }

    /// An `https` URL on one of Trouter's hosts.
    fn trouter_url(&self, raw: &str) -> Option<url::Url> {
        trouter_url(raw).or_else(|| url::Url::parse(raw).ok().filter(|url| self.tokens.endpoints().stands_in(url)))
    }

    /// Opens the socket; a refused Skype token is renewed once.
    async fn connect(&self) -> Option<Socket> {
        for attempt in 0..2 {
            let (skype, routes) = self.tokens.chat().await.ok()?;
            match self.open(&skype, &routes.trouter).await {
                Ok(socket) => return Some(socket),
                Err(Failed::Refused) if attempt == 0 => self.tokens.forget_skype(&skype).await,
                Err(_) => return None,
            }
        }
        None
    }

    async fn open(&self, skype: &str, trouter: &str) -> Result<Socket, Failed> {
        rv_provider::tls::ensure_provider();
        let base = self.trouter_url(trouter).ok_or(FAILED)?;
        let epid = self.epid.clone().or_else(endpoint_id).ok_or(FAILED)?;
        let client_info = self.role.client_info();
        let mut allocate = base.join("/v4/a").map_err(|_| FAILED)?;
        allocate.query_pairs_mut().append_pair("epid", &epid).append_pair("tc", &client_info);
        let http = super::client::http();
        let allocated = http
            .post(allocate)
            .header("X-Skypetoken", skype)
            .header("content-type", "text/plain")
            .send()
            .await
            .map_err(|_| FAILED)?;
        if let Some(failed) = Failed::status(&allocated) {
            return Err(failed);
        }
        let answer: Value = allocated.json().await.map_err(|_| FAILED)?;
        self.handshake(&http, skype, epid, client_info, &answer).await
    }

    async fn handshake(
        &self,
        http: &reqwest::Client,
        skype: &str,
        epid: String,
        client_info: String,
        answer: &Value,
    ) -> Result<Socket, Failed> {
        let expires = crate::translate::int_of(answer, "ttl")
            .filter(|n| *n > 0)
            .and_then(|seconds| Instant::now().checked_add(Duration::from_secs(seconds as u64)));
        let place = |key: &str| answer.get(key).and_then(Value::as_str).and_then(|raw| self.trouter_url(raw));
        let socketio = place("socketio").ok_or(FAILED)?;
        let surl = place("surl").ok_or(FAILED)?.to_string();
        let params = answer.get("connectparams").and_then(Value::as_object).ok_or(FAILED)?.clone();
        let mut query: Vec<(String, String)> =
            params.iter().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_owned()))).collect();
        let con_num = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or_else(|_| "0".to_owned(), |d| d.as_millis().to_string());
        query.extend([
            ("v".into(), "v4".into()),
            ("tc".into(), client_info),
            ("timeout".into(), "40".into()),
            ("auth".into(), "true".into()),
            ("epid".into(), epid.clone()),
            ("cor_id".into(), endpoint_id().ok_or(FAILED)?),
            ("con_num".into(), format!("{con_num}_1")),
        ]);
        let mut handshake = socketio.join("socket.io/1/").map_err(|_| FAILED)?;
        handshake.query_pairs_mut().extend_pairs(&query);
        let shaken = tokio::time::timeout(HANDSHAKE, http.get(handshake).header("X-Skypetoken", skype).send())
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or(FAILED)?;
        if let Some(failed) = Failed::status(&shaken) {
            return Err(failed);
        }
        let text = tokio::time::timeout(HANDSHAKE, shaken.text()).await.ok().and_then(Result::ok).ok_or(FAILED)?;
        let sid = text
            .split(':')
            .next()
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
            .ok_or(FAILED)?;
        let mut socket_url = socketio.join(&format!("socket.io/1/websocket/{sid}")).map_err(|_| FAILED)?;
        let secure = if socket_url.scheme() == "https" { "wss" } else { "ws" };
        socket_url.set_scheme(secure).map_err(|_| FAILED)?;
        socket_url.query_pairs_mut().extend_pairs(&query);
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
        let (mut sink, mut stream) = socket.split();
        let connected = tokio::time::timeout(HANDSHAKE, async {
            while let Some(Ok(WsMessage::Text(text))) = stream.next().await {
                if frames::parse(text.as_str()) == Frame::Connect {
                    return sink
                        .send(WsMessage::text(frames::authenticate(skype, &Value::Object(params.clone()))))
                        .await
                        .is_ok();
                }
            }
            false
        })
        .await
        .unwrap_or(false);
        if connected { Ok(Socket { sink, stream, place: Place { epid, surl, expires }, peer }) } else { Err(FAILED) }
    }

    /// Asks the registrar to route this account's chat events, or its calls,
    /// to the socket, under the socket's endpoint id as the web app does; a
    /// refused Skype token is renewed once.
    async fn register(&self, place: &Place) -> Result<(), Failed> {
        let ttl = place.ttl();
        if ttl == 0 {
            return Err(FAILED);
        }
        for attempt in 0..2 {
            let (skype, routes) = self.tokens.chat().await.map_err(|_| FAILED)?;
            match self.register_app(&skype, &routes.registrar, place, ttl).await {
                Err(Failed::Refused) if attempt == 0 => self.tokens.forget_skype(&skype).await,
                Err(failed) => return Err(failed),
                Ok(()) => break,
            }
        }
        if self.role == Role::Chat {
            let data = json!({
                "trouterUri": presence_uri(&place.surl),
                "registration": place.epid,
                "keepOnline": self.keep_online.load(Ordering::SeqCst),
            });
            self.emit(LiveEvent::Event { name: REGISTERED_EVENT.to_owned(), data, broadcast: Value::Null });
        }
        Ok(())
    }

    async fn register_app(&self, skype: &str, registrar: &str, place: &Place, ttl: u64) -> Result<(), Failed> {
        let registrar = url::Url::parse(registrar).map_err(|_| FAILED)?;
        let body = registration(&place.epid, &place.surl, self.role.app(), ttl);
        let request = super::client::http().post(registrar).header("X-Skypetoken", skype).json(&body);
        let answer = request.send().await.map_err(|_| FAILED)?;
        Failed::status(&answer).map_or(Ok(()), Err)
    }

    /// Renews the registration for as long as it can be: one that fails is
    /// tried again while the held one still lives. Returns once it cannot.
    async fn keep_registered(&self, place: Place) {
        let mut end = Instant::now() + Duration::from_secs(place.ttl());
        loop {
            tokio::time::sleep(REGISTER_AGAIN.min(end.saturating_duration_since(Instant::now()) * 2 / 3)).await;
            let mut wait = RENEWAL_WAIT;
            loop {
                let renewed = Instant::now() + Duration::from_secs(place.ttl());
                let Err(failed) = self.register(&place).await else { break end = renewed };
                let left = end.saturating_duration_since(Instant::now());
                let Some(pause) = renewal_pause(&failed, wait, left) else { return };
                tokio::time::sleep(pause).await;
                wait = (wait * 2).min(RENEWAL_WAIT_MAX);
            }
        }
    }

    /// A socket registered in the place of the one still open.
    async fn successor(&self) -> Option<Socket> {
        let socket = self.connect().await?;
        self.register(&socket.place).await.ok().map(|()| socket)
    }

    /// Takes what the replaced socket already brought, then closes it.
    async fn retire(&self, mut socket: Socket) {
        let until = Instant::now() + RETIRING;
        while let Ok(Some(Ok(WsMessage::Text(text)))) = tokio::time::timeout_at(until, socket.stream.next()).await {
            self.frame(&mut socket.sink, text.as_str()).await;
        }
        let _ = socket.sink.close().await;
    }

    async fn serve(
        &self,
        mut socket: Socket,
        commands: &mut mpsc::UnboundedReceiver<Command>,
        backoff: &mut Backoff,
    ) -> Ended {
        if self.register(&socket.place).await.is_err() {
            return Ended::Lost;
        }
        self.emit_state(LiveEvent::State(State::Authenticated));
        self.emit_state(LiveEvent::Authenticated);
        self.reach(true);
        backoff.registered(Instant::now());
        if !self.report_activity(&mut socket.sink).await {
            return Ended::Lost;
        }
        let mut last_traffic = Instant::now();
        let mut check = tokio::time::interval(HEARTBEAT_EVERY);
        let mut activity = tokio::time::interval_at(Instant::now() + ACTIVITY_EVERY, ACTIVITY_EVERY);
        let mut wake = tokio::time::interval(WAKE_CHECK);
        let mut clocks = Clocks::now();
        let renewal = self.keep_registered(socket.place.clone());
        tokio::pin!(renewal);
        let mut handover = socket.place.handover().filter(|_| self.role == Role::Calls);
        let mut successor: Option<Pin<Box<dyn Future<Output = Option<Socket>> + Send + '_>>> = None;
        let mut gone = false;
        let mut proof: Option<Instant> = None;
        let mut from = socket.peer.and_then(home);
        loop {
            let step = tokio::select! {
                command = commands.recv() => match command {
                    None => {
                        let _ = socket.sink.close().await;
                        return Ended::Dropped;
                    }
                    Some(Command::Close) => {
                        let _ = socket.sink.close().await;
                        return Ended::Closed;
                    }
                    Some(Command::Open) => Step::Go,
                    Some(Command::Activity) if gone || self.report_activity(&mut socket.sink).await => Step::Go,
                    Some(Command::Activity) => Step::Lost,
                    Some(Command::Prove) => Step::Prove,
                },
                frame = socket.stream.next(), if !gone => match frame {
                    Some(Ok(WsMessage::Text(text))) => {
                        last_traffic = Instant::now();
                        proof = None;
                        if self.frame(&mut socket.sink, text.as_str()).await { Step::Go } else { Step::Lost }
                    }
                    Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => Step::Lost,
                    Some(Ok(_)) => {
                        proof = None;
                        Step::Go
                    }
                },
                _ = check.tick(), if !gone => {
                    let silent = last_traffic.elapsed() > SILENCE_MAX;
                    if silent || socket.sink.send(WsMessage::text(frames::HEARTBEAT)).await.is_err() {
                        Step::Lost
                    } else {
                        Step::Go
                    }
                }
                _ = at(proof), if !gone => Step::Silent,
                _ = activity.tick(), if !gone => {
                    if self.keep_online.load(Ordering::SeqCst) && !self.report_activity(&mut socket.sink).await {
                        Step::Lost
                    } else {
                        Step::Go
                    }
                }
                _ = at(socket.place.expires), if !gone => Step::Lost,
                // Renewed while its successor registers, the old address could be the one kept.
                _ = &mut renewal, if successor.is_none() => Step::Lost,
                _ = at(handover), if successor.is_none() => {
                    successor = Some(Box::pin(self.successor()));
                    Step::Go
                }
                next = async {
                    match successor.as_mut() {
                        Some(next) => next.await,
                        None => std::future::pending().await,
                    }
                } => Step::Next(next),
                _ = wake.tick() => {
                    let now = Clocks::now();
                    if clocks.slept(&now) {
                        return Ended::Slept;
                    }
                    clocks = now;
                    let before = std::mem::replace(&mut from, socket.peer.and_then(home));
                    if from.is_some() && from != before { Step::Prove } else { Step::Go }
                }
            };
            match step {
                Step::Go => {}
                Step::Prove if gone || proof.is_some() => {}
                Step::Prove => {
                    proof = Some(Instant::now() + PROOF);
                    if socket.sink.send(WsMessage::text(frames::HEARTBEAT)).await.is_err() {
                        proof = Some(Instant::now());
                    }
                }
                Step::Lost | Step::Silent if successor.is_some() => {
                    gone = true;
                    self.reach(false);
                }
                Step::Lost => return Ended::Lost,
                Step::Silent => return Ended::Silent,
                Step::Next(None) if gone => return Ended::Lost,
                Step::Next(None) => {
                    successor = None;
                    handover = Some(Instant::now() + RENEWAL_WAIT);
                }
                Step::Next(Some(next)) => {
                    successor = None;
                    handover = next.place.handover();
                    renewal.set(self.keep_registered(next.place.clone()));
                    let old = std::mem::replace(&mut socket, next);
                    if !std::mem::take(&mut gone) {
                        self.retire(old).await;
                    }
                    last_traffic = Instant::now();
                    proof = None;
                    from = socket.peer.and_then(home);
                    self.reach(true);
                }
            }
        }
    }

    /// Says on the socket whether this endpoint is active; false when it can
    /// no longer be written.
    /// The calls socket says nothing, as the web app's does.
    async fn report_activity(&self, sink: &mut Sink) -> bool {
        if self.role == Role::Calls {
            return true;
        }
        let cv = endpoint_id().unwrap_or_default();
        let frame = frames::user_activity(self.keep_online.load(Ordering::SeqCst), &cv);
        sink.send(WsMessage::text(frame)).await.is_ok()
    }

    /// Answers one frame; false when the socket can no longer be written.
    async fn frame(&self, sink: &mut Sink, text: &str) -> bool {
        match frames::parse(text) {
            Frame::Heartbeat => sink.send(WsMessage::text(frames::HEARTBEAT)).await.is_ok(),
            Frame::Event { name, ack } => {
                if let Some(id) = ack
                    && sink.send(WsMessage::text(frames::ack(&id))).await.is_err()
                {
                    return false;
                }
                if name == "trouter.message_loss" {
                    if let Some(reply) = frames::processed_message_loss(text)
                        && sink.send(WsMessage::text(reply)).await.is_err()
                    {
                        return false;
                    }
                    self.emit_state(LiveEvent::Authenticated);
                }
                true
            }
            Frame::Request { envelope, ack } => {
                if let Some(reply) = frames::reply(&envelope)
                    && sink.send(WsMessage::text(reply)).await.is_err()
                {
                    return false;
                }
                if let Some(id) = ack
                    && sink.send(WsMessage::text(frames::ack(&id))).await.is_err()
                {
                    return false;
                }
                if envelope.get("url").and_then(Value::as_str).is_some_and(|u| u.contains("/callAgent/")) {
                    self.emit(LiveEvent::Event {
                        name: CALL_AGENT_EVENT.to_owned(),
                        data: envelope,
                        broadcast: Value::Null,
                    });
                } else if let Some((name, data)) = frames::chat_event(&envelope) {
                    self.emit(LiveEvent::Event { name, data, broadcast: Value::Null });
                } else if let Some(data) = frames::presence_push(&envelope) {
                    self.emit(LiveEvent::Event { name: PRESENCE_EVENT.to_owned(), data, broadcast: Value::Null });
                } else if frames::call_push(&envelope).is_some() {
                    self.emit(LiveEvent::Event { name: CALL_EVENT.to_owned(), data: envelope, broadcast: Value::Null });
                } else if std::env::var("RV_CALL_DEBUG").as_deref() == Ok("1") {
                    let url = envelope.get("url").and_then(Value::as_str).unwrap_or("");
                    let path: Vec<&str> = url.split('?').next().unwrap_or("").rsplit('/').take(3).collect();
                    let body = super::calling::pushed_body(&envelope);
                    let keys: Vec<&str> =
                        body.as_object().map(|o| o.keys().map(String::as_str).collect()).unwrap_or_default();
                    eprintln!("teams call: unclaimed push {path:?} {keys:?}");
                }
                true
            }
            Frame::Connect | Frame::Other => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presence_is_pushed_under_the_registration_path() {
        assert_eq!(
            presence_uri("https://pub-ent-euno-13-f.trouter.teams.microsoft.com:3443/v4/f/KcH2/"),
            "https://pub-ent-euno-13-f.trouter.teams.microsoft.com:3443/v4/f/KcH2/unifiedPresenceService"
        );
    }

    #[test]
    fn calls_have_a_socket_and_registration_of_their_own() {
        let chat =
            registration("a", "https://x.trouter.teams.microsoft.com/v4/f/p/", Role::Chat.app(), REGISTRATION_TTL);
        let calls =
            registration("b", "https://y.trouter.teams.microsoft.com/v4/f/q/", Role::Calls.app(), REGISTRATION_TTL);
        assert_eq!(registration("a", "url", Role::Chat.app(), 7200)["transports"]["TROUTER"][0]["ttl"], 3600);
        assert_eq!(registration("a", "url", Role::Chat.app(), 90)["transports"]["TROUTER"][0]["ttl"], 90);
        assert_eq!(chat["clientDescription"]["appId"], "TeamsCDLWebWorker");
        assert_eq!(calls["clientDescription"]["appId"], "SkypeSpacesWeb");
        assert_eq!(calls["clientDescription"]["templateKey"], "SkypeSpacesWeb_2.6");
        assert_eq!(calls["transports"]["TROUTER"][0]["path"], "https://y.trouter.teams.microsoft.com/v4/f/q/");
        let ua = |role: Role| serde_json::from_str::<Value>(&role.client_info()).unwrap()["ua"].clone();
        assert_eq!((ua(Role::Chat), ua(Role::Calls)), (json!("TeamsCDL"), json!("SkypeSpaces")));
    }

    #[test]
    fn a_wall_clock_running_ahead_means_the_machine_slept() {
        let before = Clocks::now();
        let after = |wall: u64, mono: u64| Clocks {
            wall: before.wall + Duration::from_secs(wall),
            mono: before.mono + Duration::from_secs(mono),
        };
        assert!(!before.slept(&after(5, 5)));
        assert!(!before.slept(&after(40, 38)));
        assert!(before.slept(&after(3600, 5)));
        assert!(!before.slept(&Clocks { wall: before.wall - Duration::from_secs(60), mono: before.mono }));
    }

    #[test]
    fn home_is_the_address_a_peer_is_reached_from() {
        assert_eq!(home(([127, 0, 0, 1], 443).into()), Some(Ipv4Addr::LOCALHOST.into()));
    }

    #[test]
    fn a_renewal_that_fails_is_tried_again_while_the_registration_lives() {
        let seconds = Duration::from_secs;
        assert_eq!(renewal_pause(&FAILED, seconds(5), seconds(1200)), Some(seconds(5)));
        let told = Failed::Other { retry_after: Some(90) };
        assert_eq!(renewal_pause(&told, seconds(5), seconds(1200)), Some(seconds(90)));
        assert_eq!(renewal_pause(&told, seconds(5), seconds(120)), None);
        assert_eq!(renewal_pause(&Failed::Refused, seconds(5), seconds(60)), None);
    }

    #[test]
    fn a_lost_calls_socket_comes_back_at_once_then_ever_later() {
        let seconds = Duration::from_secs_f64;
        let now = Instant::now();
        let mut backoff = Backoff::default();
        backoff.registered(now);
        let waits = |backoff: &mut Backoff, jitter| (0..7).map(|_| backoff.lost(now, jitter)).collect::<Vec<_>>();
        assert_eq!(waits(&mut backoff, 0.), [0., 2., 4., 8., 15., 30., 30.].map(seconds));
        backoff.registered(now);
        assert_eq!(backoff.lost(now + seconds(59.), 0.), seconds(30.), "it did not hold");
        backoff.registered(now);
        assert_eq!(backoff.lost(now + seconds(60.), 1.), seconds(1.));
        assert_eq!(backoff.lost(now, 1.), seconds(2.4));
    }

    #[tokio::test(start_paused = true)]
    async fn calls_out_of_reach_for_half_a_minute_are_said_to_be() {
        let (reached, reach) = watch::channel(true);
        let (events, mut said) = mpsc::unbounded_channel();
        tokio::spawn(tell_reach(reach, events));
        let lost = |lost| {
            Ok(LiveEvent::Event { name: CALLS_LOST_EVENT.into(), data: Value::Bool(lost), broadcast: Value::Null })
        };
        let wait = |seconds| tokio::time::sleep(Duration::from_secs(seconds));
        wait(60).await;
        reached.send_replace(false);
        wait(29).await;
        reached.send_replace(true);
        wait(60).await;
        assert!(said.try_recv().is_err(), "nothing was lost for long");
        reached.send_replace(false);
        wait(29).await;
        assert!(said.try_recv().is_err());
        wait(2).await;
        assert_eq!(said.try_recv(), lost(true));
        wait(60).await;
        assert!(said.try_recv().is_err(), "said once");
        reached.send_replace(true);
        wait(1).await;
        assert_eq!(said.try_recv(), lost(false));
    }

    #[test]
    fn endpoint_ids_are_v4_uuids() {
        let id = endpoint_id().unwrap();
        assert_eq!((id.len(), &id[14..15]), (36, "4"));
        assert_ne!(id, endpoint_id().unwrap());
    }

    #[test]
    fn only_trouter_hosts_are_reached() {
        assert!(trouter_url("https://pub-ent-euno-13-t.trouter.teams.microsoft.com:443/").is_some());
        assert!(trouter_url("https://go-eu.trouter.teams.microsoft.com/v3/c").is_some());
        for bad in [
            "http://go-eu.trouter.teams.microsoft.com/",
            "https://trouter.teams.microsoft.com.evil.example/",
            "https://user@go.trouter.teams.microsoft.com/",
            "https://evil.example/",
        ] {
            assert!(trouter_url(bad).is_none(), "{bad}");
        }
    }
}
