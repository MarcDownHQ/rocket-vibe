//! Voice media runs in the `rv-voice` sidecar, the only binary that links
//! libwebrtc, driven over JSON lines (`rv-voice-protocol`). One process per
//! connection: `connect` spawns it, it exits once disconnected, and it dies with
//! the controller (`kill_on_drop`). The UI observes a [`Snapshot`] and payload-less
//! change notifications, like the native store. Video frames arrive apart, on a
//! loopback TCP stream the controller listens on for each sidecar
//! (`rv_voice_protocol::frames`); the UI reads the latest one per track with
//! [`VoiceController::frame`].
use crate::call_record::{CallRecord, Fact, known};
use rv_protocol::voice::VoiceGrant;
use rv_teams::calling::UNKNOWN_END;
use rv_voice_protocol::frames;
pub use rv_voice_protocol::frames::LOCAL_PREVIEW;
pub use rv_voice_protocol::frames::Source as VideoSource;
use rv_voice_protocol::{Command, Event, IceServerSpec, VERSION};
pub use rv_voice_protocol::{ConnectionState, Device, Participant, ScreenKind, ScreenQuality, ScreenSource, thumbnail};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::Stdio;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::{broadcast, oneshot};

/// Microphones, then speakers.
pub type Devices = (Vec<Device>, Vec<Device>);

const BINARY: &str = if cfg!(windows) { "rv-voice.exe" } else { "rv-voice" };
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
/// How often an encrypted session checks its room's group for a new epoch.
const KEY_REFRESH: Duration = Duration::from_secs(15);

/// An encrypted room's voice key (docs/protocol/VOICE.md): exported from its
/// MLS group at `epoch`, as standard base64, whose ASCII bytes LiveKit takes.
#[derive(Clone, PartialEq, Eq)]
pub struct VoiceKey {
    pub epoch: u64,
    pub key: zeroize::Zeroizing<String>,
}
impl VoiceKey {
    pub fn new(epoch: u64, secret: &[u8]) -> Self {
        use base64::Engine;
        Self { epoch, key: zeroize::Zeroizing::new(base64::engine::general_purpose::STANDARD.encode(secret)) }
    }
}
impl std::fmt::Debug for VoiceKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceKey").field("epoch", &self.epoch).finish_non_exhaustive()
    }
}
/// Where an encrypted room's voice key comes from: the app's crypto access,
/// asked again while the session lasts. `None` when this device cannot derive
/// the current one (not welcomed, a group change not accepted yet).
pub type VoiceKeys = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Option<VoiceKey>> + Send>> + Send + Sync>;
const EXIT_TIMEOUT: Duration = Duration::from_secs(4);
/// Past this size the voice log starts over, the previous one kept beside it.
const LOG_CAP: u64 = 4 * 1024 * 1024;

static LOG: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The file the controller and its sidecars append their diagnostics to (the
/// sidecar through `RV_VOICE_LOG`), started over once past [`LOG_CAP`]; the
/// calls' records go in `calls` beside it.
pub fn set_log(path: PathBuf) {
    crate::call_record::set_dir(path.with_file_name("calls"));
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_CAP) {
        let _ = std::fs::rename(&path, path.with_extension("previous.log"));
    }
    let _ = LOG.set(path);
}

/// One line in the voice log, else on standard error.
pub(crate) fn note(line: &str) {
    use std::io::Write as _;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let line = format!("{stamp} rv-core: {line}\n");
    match LOG.get().and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok()) {
        Some(mut file) => {
            let _ = file.write_all(line.as_bytes());
        }
        None => eprint!("{line}"),
    }
}
/// The sidecar connects its frame stream right after starting.
const VIDEO_TIMEOUT: Duration = Duration::from_secs(30);

/// A frame of the room's video, or of this side's own preview: RGBA, rows packed.
#[derive(Clone, PartialEq)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub pixels: Arc<[u8]>,
    /// Grows with every frame of the session: a view redraws when it moved.
    pub serial: u64,
}
impl std::fmt::Debug for VideoFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "VideoFrame({}x{} #{})", self.width, self.height, self.serial)
    }
}

/// The latest frame of each track of one session.
#[derive(Default)]
struct Video {
    generation: u64,
    frames: HashMap<(VideoSource, String), VideoFrame>,
    serial: u64,
}

/// `RV_VOICE_BIN`, else `rv-voice` next to the running executable, else in the
/// AppImage's `bin`: sharun runs the app through its bundled loader, so the
/// current executable is that loader, and names the root in `SHARUN_DIR`.
pub fn locate() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("RV_VOICE_BIN") {
        let path = PathBuf::from(path);
        return path.is_file().then_some(path);
    }
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join(BINARY)));
    let bundled = ["SHARUN_DIR", "APPDIR"]
        .into_iter()
        .filter_map(std::env::var_os)
        .filter(|root| !root.is_empty())
        .map(|root| PathBuf::from(root).join("bin").join(BINARY));
    beside.into_iter().chain(bundled).find(|path| path.is_file())
}

/// This installation can carry voice: the sidecar ships with it.
pub fn available() -> bool {
    locate().is_some()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VoiceError {
    #[error("voice_busy")]
    Busy,
    #[error("voice_unavailable")]
    Unavailable,
    #[error("voice_sidecar_failed")]
    Spawn,
    #[error("voice_sidecar_incompatible")]
    Incompatible,
    #[error("voice_sidecar_exited")]
    Exited,
    #[error("voice_timeout")]
    Timeout,
    /// An encrypted room's grant without its key: never connected in clear.
    #[error("voice_key_unavailable")]
    Unencrypted,
}
impl VoiceError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Busy => "voice_busy",
            Self::Unavailable => "voice_unavailable",
            Self::Spawn => "voice_sidecar_failed",
            Self::Incompatible => "voice_sidecar_incompatible",
            Self::Exited => "voice_sidecar_exited",
            Self::Timeout => "voice_timeout",
            Self::Unencrypted => "voice_key_unavailable",
        }
    }
}

/// Why the last connection ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    /// This app left.
    Left,
    /// The account joined voice on another device, which took this place
    /// (LiveKit `duplicate_identity`): "moved to another device".
    MovedElsewhere,
    /// The server removed this account: membership withdrawn, another room
    /// joined, room deleted (the LiveKit reason).
    Removed(String),
    /// A failure: `connect_failed`, `sidecar_exited`, `signal_close`...
    Failed(String),
}
impl Ended {
    /// The words for why a call ended: an `i18n` key, and the raw reason for
    /// `call.end.other`, its `{reason}`.
    pub fn explained(&self) -> (&'static str, Option<&str>) {
        match self {
            Self::Left => ("call.end.left", None),
            Self::MovedElsewhere => ("call.end.elsewhere", None),
            Self::Removed(_) => ("call.end.removed", None),
            Self::Failed(reason) => match reason.as_str() {
                "connection_lost" | "connection_closed" => ("call.end.connection_lost", None),
                "connection_failed" => ("call.end.media_failed", None),
                "terminated" | "transport_replaced" | "meeting_ended" | "teams_signalling" => ("call.end.server", None),
                "connect_failed" | "refused" | "at_capacity" => ("call.end.join_failed", None),
                "remote_ended" => ("call.end.remote", None),
                "no_answer" => ("call.end.no_answer", None),
                "declined" => ("call.end.declined", None),
                "busy" => ("call.end.busy", None),
                "unavailable" => ("call.end.unavailable", None),
                "not_allowed" => ("call.end.not_allowed", None),
                "not_found" => ("call.end.not_found", None),
                "media_refused" => ("call.end.media_failed", None),
                "cancelled" => ("call.end.cancelled", None),
                "answered_elsewhere" => ("call.end.answered_elsewhere", None),
                "timed_out" => ("call.end.timed_out", None),
                "sidecar_exited" | "voice_sidecar_exited" => ("call.end.sidecar", None),
                "voice_unavailable" | "voice_sidecar_failed" | "voice_sidecar_incompatible" => {
                    ("call.end.unavailable_engine", None)
                }
                "voice_busy" => ("call.end.engine_busy", None),
                "voice_timeout" => ("call.end.timed_out", None),
                other => match other.strip_prefix(UNKNOWN_END) {
                    Some(codes) => ("call.end.teams_code", Some(codes)),
                    None => ("call.end.other", Some(other)),
                },
            },
        }
    }

    /// A call that never connected because it could not be joined: its page may
    /// take over. Not when the other side or its service ended it: opening the
    /// page would ring them again.
    pub fn is_join_failure(&self) -> bool {
        let Self::Failed(reason) = self else { return false };
        let ended_there = matches!(
            reason.as_str(),
            "remote_ended"
                | "transferred"
                | "transfer_unknown"
                | "no_answer"
                | "teams_signalling"
                | "declined"
                | "busy"
                | "unavailable"
                | "not_allowed"
                | "not_found"
                | "media_refused"
                | "cancelled"
                | "answered_elsewhere"
                | "timed_out"
        );
        !ended_there && !reason.starts_with(UNKNOWN_END)
    }

    pub fn use_meeting_page(&self, teams: bool, connected: bool) -> bool {
        !teams && !connected && self.is_join_failure()
    }

    pub fn from_reason(reason: &str) -> Self {
        match reason {
            "client_initiated" => Self::Left,
            "duplicate_identity" => Self::MovedElsewhere,
            "participant_removed" | "room_deleted" | "room_closed" | "removed" => Self::Removed(reason.into()),
            other => Self::Failed(other.into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferAction {
    Choose,
    Cancel,
    Send { target: String, name: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferPhase {
    Available,
    Preparing,
    Choosing,
    Waiting,
    Calling,
    Failed,
    Transferred,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallTransfer {
    pub peer: String,
    pub phase: TransferPhase,
    pub target_name: Option<String>,
}

impl CallTransfer {
    pub fn pending(&self) -> bool {
        matches!(self.phase, TransferPhase::Waiting | TransferPhase::Calling)
    }

    pub fn finished(&self) -> bool {
        matches!(self.phase, TransferPhase::Transferred | TransferPhase::Unknown)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldAction {
    Hold,
    Resume,
    Back,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldPhase {
    Live,
    Holding,
    Held,
    Resuming,
    HoldFailed,
    ResumeFailed,
    Replaced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallHold {
    pub phase: HoldPhase,
    pub since: Option<std::time::Instant>,
    pub share_ended: bool,
    pub can_hold: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// The native room whose session this is; None when not connected.
    pub room: Option<String>,
    pub state: ConnectionState,
    /// Everyone connected, this account included (`local`), as LiveKit sees them.
    pub participants: Vec<Participant>,
    /// False in a read-only room for a plain member: listening only.
    pub can_publish: bool,
    /// Frames are end-to-end encrypted with the room's group key.
    pub encrypted: bool,
    /// The user's choices; they carry over to the next connection.
    pub microphone: bool,
    pub deafened: bool,
    /// This side's camera and screen share, as asked: off at each connection,
    /// and again when the sidecar reports it could not keep them.
    pub camera: bool,
    pub sharing: bool,
    /// Whether whoever carries this call took the share ([`Self::share`]), what
    /// is shared (`None`: picked in the system's own picker), and who took it over.
    pub share_accepted: bool,
    pub screen_sound: bool,
    pub share_source: Option<ScreenSource>,
    pub share_taken_by: Option<String>,
    /// What a call carried natively lets this side send (camera, screen), once
    /// joined; `None` for a Vibez room, which sends both.
    pub call_video: Option<(bool, bool)>,
    pub call_progress: Option<rv_teams::calling::Progress>,
    pub last_participant: bool,
    pub remote_hold: Option<String>,
    pub local_hold: bool,
    pub call_hold: Option<CallHold>,
    pub call_transfer: Option<CallTransfer>,
    pub ended: Option<Ended>,
    /// The last command failure the sidecar reported (`device_not_found`...).
    pub error: Option<String>,
    /// Monotonic reminder count for this call; presentation consumes changes.
    pub muted_speech: u64,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            room: None,
            state: ConnectionState::Disconnected,
            participants: vec![],
            can_publish: false,
            encrypted: false,
            microphone: true,
            deafened: false,
            camera: false,
            sharing: false,
            share_accepted: false,
            screen_sound: false,
            share_source: None,
            share_taken_by: None,
            call_video: None,
            call_progress: None,
            last_participant: false,
            remote_hold: None,
            local_hold: false,
            call_hold: None,
            call_transfer: None,
            ended: None,
            error: None,
            muted_speech: 0,
        }
    }
}
/// How far this side's screen share is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Share {
    #[default]
    Off,
    /// Asked for: nothing captured yet, or not taken by the call yet.
    Starting,
    On,
}

/// Why a call ended this side's share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ShareEnd {
    Refused,
    Held,
    /// Someone else shares now, by name when known.
    Taken(Option<String>),
}

impl Snapshot {
    pub fn share(&self) -> Share {
        match self.sharing {
            false => Share::Off,
            true if self.share_accepted && self.local().is_some_and(|p| p.screen) => Share::On,
            true => Share::Starting,
        }
    }

    pub fn sharing_live(&self) -> bool {
        self.ended.is_none() && self.state == ConnectionState::Connected && self.share() == Share::On
    }

    fn can_share_sound(&self) -> bool {
        cfg!(any(windows, target_os = "linux")) && self.state == ConnectionState::Connected && self.share() == Share::On
    }

    pub fn screen_sound_action(&self) -> Option<&'static str> {
        use crate::i18n::t;
        if !self.can_share_sound() {
            return None;
        }
        Some(t(if self.screen_sound {
            if self.microphone && !self.deafened { "voice_share.sound_stop" } else { "voice_share.sound_paused" }
        } else if self.error.as_deref() == Some("screen_audio_unavailable") {
            "voice_share.sound_retry"
        } else if cfg!(windows) && self.share_source.as_ref().is_some_and(|s| s.kind == ScreenKind::Window) {
            "voice_share.sound_window"
        } else {
            "voice_share.sound_start"
        }))
    }

    /// What this side shares, in words, for as long as it does.
    pub fn share_label(&self) -> Option<String> {
        use crate::i18n::{t, tf};
        match self.share() {
            Share::Off => None,
            Share::Starting => Some(t("voice_share.starting").to_owned()),
            Share::On => Some(match &self.share_source {
                None => t("voice_share.on").to_owned(),
                Some(source) if source.kind == rv_voice_protocol::ScreenKind::Window => {
                    tf("voice_share.on_window", &[("name", &source.title)])
                }
                Some(_) => t("voice_share.on_screen").to_owned(),
            }),
        }
    }

    /// Why this side's share did not start or stopped by itself, in words.
    pub fn share_notice(&self) -> Option<String> {
        use crate::i18n::{t, tf};
        if self.error.as_deref() == Some("screen_taken")
            && let Some(name) = &self.share_taken_by
        {
            return Some(tf("voice_share.taken_by", &[("name", name)]));
        }
        self.share_refusal().map(|key| t(key).to_owned())
    }

    pub fn ringing(&self) -> bool {
        self.call_progress == Some(rv_teams::calling::Progress::Ringing)
            && matches!(self.state, ConnectionState::Connecting | ConnectionState::Connected)
            && self.ended.is_none()
    }

    pub fn transfer_peer(&self) -> Option<&str> {
        let transfer = self.call_transfer.as_ref()?;
        (self.ended.is_none() && transfer.phase == TransferPhase::Choosing).then_some(&transfer.peer)
    }

    pub fn transfer_button(&self) -> Option<&'static str> {
        let key = match self.call_transfer.as_ref()?.phase {
            TransferPhase::Available => "call.transfer",
            TransferPhase::Failed => "call.hold_retry",
            _ => return None,
        };
        Some(crate::i18n::t(key))
    }

    pub fn can_cancel_transfer(&self) -> bool {
        matches!(self.call_transfer.as_ref().map(|t| t.phase), Some(TransferPhase::Preparing | TransferPhase::Choosing))
    }

    pub fn transfer_label(&self) -> Option<String> {
        let transfer = self.call_transfer.as_ref()?;
        let key = match transfer.phase {
            TransferPhase::Waiting => "call.transferring",
            TransferPhase::Calling => "call.transfer_calling",
            TransferPhase::Failed => "call.transfer_failed",
            TransferPhase::Transferred => "call.transferred",
            TransferPhase::Unknown => "call.transfer_unknown",
            _ => return None,
        };
        Some(crate::i18n::tf(key, &[("name", transfer.target_name.as_deref().unwrap_or_default())]))
    }

    pub fn hold_button(&self, action: HoldAction) -> Option<&'static str> {
        let hold = self.call_hold?;
        if self.ended.is_some() || self.call_transfer.as_ref().is_some_and(|t| t.pending() || t.finished()) {
            return None;
        }
        let key = match (hold.phase, action) {
            (HoldPhase::Live, HoldAction::Hold) if hold.can_hold && self.state == ConnectionState::Connected => {
                "call.hold"
            }
            (HoldPhase::Holding | HoldPhase::Held, HoldAction::Resume) => "call.resume",
            (HoldPhase::ResumeFailed, HoldAction::Resume) => "call.hold_retry",
            (HoldPhase::HoldFailed, HoldAction::Hold) if hold.can_hold => "call.hold_retry",
            (HoldPhase::HoldFailed | HoldPhase::Replaced, HoldAction::Back) => "call.hold_back",
            _ => return None,
        };
        Some(crate::i18n::t(key))
    }

    pub fn hold_label(&self) -> Option<String> {
        use crate::i18n::{t, tf};
        let hold = self.call_hold.filter(|_| self.ended.is_none())?;
        Some(match hold.phase {
            HoldPhase::Live => return None,
            HoldPhase::Holding => t("call.holding").to_owned(),
            HoldPhase::Held => {
                let seconds = hold.since.map_or(0, |at| at.elapsed().as_secs());
                let time = format!("{}:{:02}", seconds / 60, seconds % 60);
                tf("call.on_hold", &[("time", &time)])
            }
            HoldPhase::Resuming => t("call.resuming").to_owned(),
            HoldPhase::HoldFailed => match self.room.as_deref().filter(|name| !name.trim().is_empty()) {
                Some(name) => tf("call.hold_failed", &[("name", name)]),
                None => t("call.hold_failed_unknown").to_owned(),
            },
            HoldPhase::ResumeFailed => t("call.resume_failed").to_owned(),
            HoldPhase::Replaced => t("call.hold_replaced").to_owned(),
        })
    }

    pub fn call_controls(&self) -> (bool, bool) {
        if self.local_hold {
            return (false, false);
        }
        let (camera, screen) = self.call_video.unwrap_or_default();
        (camera, screen && self.remote_hold.is_none())
    }

    pub fn progress_label(&self) -> Option<&str> {
        use rv_teams::calling::Progress;
        if self.call_progress.is_none() && self.state == ConnectionState::Connected && self.ended.is_none() {
            if self.last_participant {
                return Some(crate::i18n::t("call.lastParticipant"));
            }
            return self.remote_hold.as_deref();
        }
        Some(crate::i18n::t(match self.call_progress? {
            Progress::Ringing => "call.ringing",
            Progress::Forwarded => "call.forwarded",
            Progress::Voicemail => "call.voicemail",
        }))
    }

    /// [`Self::share_notice`] as a string's key, naming nobody; a picker closed
    /// without a choice says nothing.
    pub fn share_refusal(&self) -> Option<&'static str> {
        match self.error.as_deref()? {
            "screen_unavailable" => Some("voice_session.screen_unavailable"),
            "screen_unchosen" => Some("voice_session.screen_unchosen"),
            "screen_blank" => Some("voice_share.blank"),
            "screen_ended" => Some("voice_share.ended"),
            "screen_held" => Some("voice_share.held"),
            "screen_hold_requested" => Some("call.hold_share_stopped"),
            "screen_taken" => Some("voice_share.taken"),
            _ => None,
        }
    }

    pub fn local(&self) -> Option<&Participant> {
        self.participants.iter().find(|p| p.local)
    }
    pub fn moved_elsewhere(&self) -> bool {
        self.ended == Some(Ended::MovedElsewhere)
    }
    /// Connected with nobody else in the call: this account on another device is no company.
    pub fn alone(&self) -> bool {
        let me = self.local().map(|p| p.identity.as_str());
        self.state == ConnectionState::Connected
            && self.ended.is_none()
            && self.participants.iter().all(|p| p.local || Some(p.identity.as_str()) == me)
    }
    /// The hold music plays while alone in a call that rings nobody (the
    /// ringback has the floor then), unless it was turned off.
    pub fn hold_music(&self, ringing: bool, enabled: bool) -> bool {
        enabled && !ringing && !self.local_hold && self.alone()
    }
    fn end(&mut self, ended: Ended) {
        note(&format!("session ended: {ended:?}"));
        self.room = None;
        self.state = ConnectionState::Disconnected;
        self.participants.clear();
        self.camera = false;
        self.sharing = false;
        self.call_progress = None;
        self.last_participant = false;
        self.remote_hold = None;
        self.local_hold = false;
        self.call_hold = None;
        self.call_transfer = self.call_transfer.take().filter(CallTransfer::finished);
        self.ended = Some(ended);
    }
}

struct Shared {
    snapshot: Snapshot,
    input: Option<String>,
    output: Option<String>,
    /// A screen's sound carries this call's voices too (off: the apps' sound only).
    share_call: bool,
    share_id: u64,
    hold_request: u64,
    peer_hold: Option<String>,
    hide_peer_hold: bool,
    hold_ack: Option<oneshot::Sender<()>>,
    /// Whether a share counts only once the call's provider took it.
    external_call: bool,
    screen_sound: Option<tokio::sync::watch::Sender<bool>>,
    /// What the last list of screens and windows named.
    listed: Vec<ScreenSource>,
    /// Who waits for the sidecar's lists, by sidecar generation (several may ask at once).
    devices: Vec<(u64, oneshot::Sender<Devices>)>,
    screens: Vec<(u64, oneshot::Sender<Vec<ScreenSource>>)>,
    /// This side's listening choices, sent to each sidecar as it starts.
    listening: Listening,
}

impl Shared {
    fn screen_presenter(&self) -> Option<&str> {
        if !self.external_call || self.snapshot.sharing {
            return None;
        }
        self.snapshot.participants.iter().find(|p| !p.local && p.screen).map(|p| p.identity.as_str())
    }
}

/// How this side hears the call and is heard: each person's volume (and a
/// mute for this side only), the microphone's and the speakers' volumes, the
/// noise remover. 1.0 is as sent.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Listening {
    pub people: HashMap<String, PersonVolume>,
    pub input_volume: f32,
    pub output_volume: f32,
    pub noise_suppression: bool,
}
impl Default for Listening {
    fn default() -> Self {
        Self { people: HashMap::new(), input_volume: 1.0, output_volume: 1.0, noise_suppression: true }
    }
}
impl Listening {
    fn commands(&self) -> Vec<Command> {
        let mut commands: Vec<Command> = self
            .people
            .iter()
            .map(|(identity, p)| Command::SetParticipantVolume {
                identity: identity.clone(),
                volume: p.volume,
                muted: p.muted,
            })
            .collect();
        commands.push(Command::SetInputVolume { volume: self.input_volume });
        commands.push(Command::SetOutputVolume { volume: self.output_volume });
        commands.push(Command::SetNoiseSuppression { enabled: self.noise_suppression });
        commands
    }
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PersonVolume {
    pub volume: f32,
    pub muted: bool,
}
impl Default for PersonVolume {
    fn default() -> Self {
        Self { volume: 1.0, muted: false }
    }
}

/// The record of the session's call, and of the call the next session is for.
#[derive(Default)]
struct Records {
    current: Option<CallRecord>,
    next: Option<CallRecord>,
}

struct Sidecar {
    generation: u64,
    child: Child,
    stdin: ChildStdin,
}

struct Inner {
    program: Option<PathBuf>,
    args: Vec<String>,
    shared: Mutex<Shared>,
    changes: broadcast::Sender<()>,
    hold_actions: broadcast::Sender<HoldAction>,
    transfer_actions: broadcast::Sender<(String, TransferAction)>,
    process: tokio::sync::Mutex<Option<Sidecar>>,
    generation: AtomicU64,
    key_refresh: Duration,
    video: Mutex<Video>,
    /// The microphone's level (`f32` bits), apart from the snapshot: it moves
    /// ten times a second and only a meter reads it.
    input_level: AtomicU32,
    /// An external call's local offer, from the sidecar to whoever signals it.
    local_offer: tokio::sync::watch::Sender<Option<LocalOffer>>,
    /// Its local answers to the offers given to it, in order.
    local_answers: broadcast::Sender<String>,
    /// What arrives on an external call's data channel.
    data: broadcast::Sender<Vec<u8>>,
    /// The pictures and packets that came of the screen a media server sends.
    shared_screen: tokio::sync::watch::Sender<(u64, u64)>,
    records: Mutex<Records>,
    /// How often this side left, a call still being prepared included.
    leaves: tokio::sync::watch::Sender<u64>,
}

/// Where a call's preparation began, for whoever prepares it to stop once this side leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attempt(u64);

/// An external call's local offer: `restart` restarts the connection's ICE,
/// `fresh` comes from a new peer connection taking the call over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalOffer {
    pub sdp: String,
    pub restart: bool,
    pub fresh: bool,
}

/// A Jitsi Meet call to carry natively: where its conference is and as whom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JitsiCall {
    pub websocket: String,
    pub domain: String,
    pub muc: String,
    pub focus: String,
    pub room: String,
    pub display_name: String,
    pub token: Option<String>,
}

/// The call behind a meeting URL when its host runs Jitsi Meet (its
/// `config.js` names an XMPP domain), with kMeet's `jwt` query as the token;
/// `None` for any other provider, or when the host does not answer within
/// five seconds.
pub async fn discover_jitsi(meeting_url: &str, display_name: &str) -> Option<JitsiCall> {
    let parsed = url::Url::parse(meeting_url).ok()?;
    if parsed.scheme() != "https" {
        return None;
    }
    let config_url = format!("https://{}/config.js", parsed.host_str()?);
    let client = reqwest::Client::builder().timeout(Duration::from_secs(5)).build().ok()?;
    let response = client.get(config_url).send().await.ok()?.error_for_status().ok()?;
    let config_js = response.text().await.ok()?;
    if !rv_call::jitsi::Config::is_jitsi(&config_js) {
        return None;
    }
    let token = meeting_token(&parsed);
    let c = rv_call::jitsi::Config::from_meeting(meeting_url, &config_js, display_name, token)?;
    Some(JitsiCall {
        websocket: c.websocket,
        domain: c.domain,
        muc: c.muc,
        focus: c.focus,
        room: c.room,
        display_name: c.display_name,
        token: c.token,
    })
}

/// An Amazon Chime meeting to carry natively (a Slack huddle): the attendee's
/// credentials the provider handed out.
#[derive(Clone, PartialEq, Eq)]
pub struct ChimeCall {
    pub signaling_url: String,
    pub audio_host: String,
    pub attendee_id: String,
    pub join_token: String,
    pub origin: String,
}

impl std::fmt::Debug for ChimeCall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChimeCall").field("signaling_url", &self.signaling_url).finish_non_exhaustive()
    }
}

/// A Mattermost Calls plugin call to carry natively: the channel's, joined on the
/// account's own token.
#[derive(Clone, PartialEq, Eq)]
pub struct MattermostCall {
    pub server: String,
    pub token: String,
    pub channel_id: String,
    pub user_id: String,
    pub ice_servers: Vec<rv_voice_protocol::IceServerSpec>,
    /// What the plugin lets a member send besides the microphone.
    pub screen: bool,
    pub camera: bool,
}

impl std::fmt::Debug for MattermostCall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MattermostCall").field("channel_id", &self.channel_id).finish_non_exhaustive()
    }
}

/// A call the sidecar carries itself, whatever the provider's protocol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeCall {
    Jitsi(JitsiCall),
    Chime(ChimeCall),
    Mattermost(MattermostCall),
}

/// kMeet's join token, carried by its meeting URL as `?jwt=`.
fn meeting_token(meeting: &url::Url) -> Option<String> {
    meeting.query_pairs().find(|(k, _)| k == "jwt").map(|(_, v)| v.into_owned()).filter(|t| !t.is_empty())
}

#[derive(Default)]
pub struct TeamsCalls {
    current: Mutex<Weak<Inner>>,
    switching: tokio::sync::Mutex<()>,
}

#[derive(Clone)]
pub struct ActiveTeamsCall(Weak<Inner>);

impl TeamsCalls {
    pub fn active(&self) -> Option<ActiveTeamsCall> {
        let current = self.current.lock().unwrap().clone();
        let inner = current.upgrade()?;
        let active = inner.shared.lock().unwrap().snapshot.room.is_some();
        active.then_some(ActiveTeamsCall(current))
    }

    pub fn prepare(self: &Arc<Self>, voice: &VoiceController, replace: Option<ActiveTeamsCall>) -> VoiceController {
        VoiceController {
            inner: voice.inner.clone(),
            teams: Some(TeamsStart { calls: self.clone(), replace, attempt: voice.attempt() }),
        }
    }
}

#[derive(Clone)]
struct TeamsStart {
    calls: Arc<TeamsCalls>,
    replace: Option<ActiveTeamsCall>,
    attempt: Attempt,
}

impl TeamsStart {
    async fn switch(&self, next: &VoiceController, answering: bool) -> Result<(), VoiceError> {
        let current = self.calls.current.lock().unwrap().clone();
        if let Some(inner) = current.upgrade().filter(|inner| !Arc::ptr_eq(inner, &next.inner)) {
            let previous = VoiceController { inner, teams: None };
            if previous.snapshot().room.is_some() {
                if !answering || self.replace.as_ref().is_none_or(|old| !old.0.ptr_eq(&current)) {
                    return Err(VoiceError::Busy);
                }
                previous.disconnect().await;
            } else {
                previous.close().await;
            }
        }
        if next.left(self.attempt) {
            return Err(VoiceError::Exited);
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct VoiceController {
    inner: Arc<Inner>,
    teams: Option<TeamsStart>,
}
impl Default for VoiceController {
    fn default() -> Self {
        Self::new()
    }
}
impl VoiceController {
    /// Spawns the sidecar `locate` finds at each connection.
    pub fn new() -> Self {
        Self::build(None, vec![])
    }
    /// A given sidecar program and arguments (tests).
    pub fn with_sidecar(program: PathBuf, args: Vec<String>) -> Self {
        Self::build(Some(program), args)
    }
    fn build(program: Option<PathBuf>, args: Vec<String>) -> Self {
        let (changes, _) = broadcast::channel(64);
        Self {
            teams: None,
            inner: Arc::new(Inner {
                program,
                args,
                shared: Mutex::new(Shared {
                    snapshot: Snapshot::default(),
                    input: None,
                    output: None,
                    share_call: false,
                    share_id: 0,
                    hold_request: 0,
                    peer_hold: None,
                    hide_peer_hold: false,
                    hold_ack: None,
                    external_call: false,
                    screen_sound: None,
                    listed: vec![],
                    devices: vec![],
                    screens: vec![],
                    listening: Listening::default(),
                }),
                changes,
                hold_actions: broadcast::channel(16).0,
                transfer_actions: broadcast::channel(16).0,
                process: tokio::sync::Mutex::new(None),
                generation: AtomicU64::new(0),
                key_refresh: KEY_REFRESH,
                video: Mutex::default(),
                input_level: AtomicU32::new(0),
                local_offer: tokio::sync::watch::channel(None).0,
                local_answers: broadcast::channel(8).0,
                data: broadcast::channel(64).0,
                shared_screen: tokio::sync::watch::channel((0, 0)).0,
                records: Mutex::default(),
                leaves: tokio::sync::watch::channel(0).0,
            }),
        }
    }
    /// How often an encrypted session asks for its group's key (tests shorten it).
    pub fn with_key_refresh(mut self, every: Duration) -> Self {
        if let Some(inner) = Arc::get_mut(&mut self.inner) {
            inner.key_refresh = every;
        }
        self
    }
    pub fn changes(&self) -> broadcast::Receiver<()> {
        self.inner.changes.subscribe()
    }
    /// A call's preparation begins, before its session: a later [`Self::disconnect`] calls it off.
    pub fn attempt(&self) -> Attempt {
        Attempt(*self.inner.leaves.borrow())
    }
    pub(crate) fn left(&self, attempt: Attempt) -> bool {
        self.attempt() != attempt
    }
    /// What `work` gives; `None` as soon as this side leaves, `work` then dropped.
    pub(crate) async fn unless_left<T>(&self, attempt: Attempt, work: impl Future<Output = T>) -> Option<T> {
        let mut leaves = self.inner.leaves.subscribe();
        tokio::select! {
            biased;
            _ = leaves.wait_for(|now| Attempt(*now) != attempt) => None,
            done = work => Some(done),
        }
    }
    /// Closes what an attempt opened, the snapshot saying this side left.
    pub(crate) async fn call_off(&self) {
        self.inner.update(|s| {
            if s.snapshot.ended.is_none() {
                s.snapshot.end(Ended::Left);
            }
        });
        self.close().await;
    }
    /// Takes what the next session's media does into `record`.
    pub fn record_next(&self, record: &CallRecord) {
        self.inner.records.lock().unwrap().next = Some(record.clone());
    }
    pub(crate) fn call_progress(&self, progress: Option<rv_teams::calling::Progress>) {
        self.inner.update(|s| s.snapshot.call_progress = progress);
    }

    pub fn confirm_transfer(&self, peer: &str, target: String, name: String) {
        if self.snapshot().transfer_peer() == Some(peer) {
            let _ = self.inner.transfer_actions.send((peer.to_owned(), TransferAction::Send { target, name }));
        }
    }

    pub fn transfer_action(&self, action: TransferAction) {
        let snapshot = self.snapshot();
        if let Some(transfer) = snapshot.call_transfer
            && snapshot.ended.is_none()
            && matches!(
                (&action, transfer.phase),
                (TransferAction::Choose, TransferPhase::Available | TransferPhase::Failed)
                    | (
                        TransferAction::Cancel,
                        TransferPhase::Preparing | TransferPhase::Choosing | TransferPhase::Failed
                    )
                    | (TransferAction::Send { .. }, TransferPhase::Choosing | TransferPhase::Failed)
            )
        {
            let _ = self.inner.transfer_actions.send((transfer.peer, action));
        }
    }

    pub(crate) fn transfer_actions(&self) -> broadcast::Receiver<(String, TransferAction)> {
        self.inner.transfer_actions.subscribe()
    }

    pub(crate) fn transfer_status(&self, status: Option<CallTransfer>) {
        self.inner.update(|s| {
            if s.snapshot.ended.is_none() {
                s.snapshot.call_transfer = status;
            }
        });
    }

    pub fn hold_action(&self, action: HoldAction) {
        if self.snapshot().hold_button(action).is_some() {
            let _ = self.inner.hold_actions.send(action);
        }
    }

    pub(crate) fn hold_actions(&self) -> broadcast::Receiver<HoldAction> {
        self.inner.hold_actions.subscribe()
    }

    pub(crate) fn hold_status(&self, status: Option<CallHold>, hide_peer: bool) -> bool {
        self.inner.update(|s| {
            if s.snapshot.ended.is_some() {
                return false;
            }
            s.snapshot.call_hold = status;
            let reveal = s.hide_peer_hold && !hide_peer && s.peer_hold.is_some();
            s.hide_peer_hold = hide_peer;
            s.snapshot.remote_hold = if hide_peer { None } else { s.peer_hold.clone() };
            reveal
        })
    }

    pub(crate) fn hiding_peer_hold(&self) -> bool {
        self.inner.shared.lock().unwrap().hide_peer_hold
    }

    pub(crate) fn remote_hold(&self, label: Option<String>) -> bool {
        self.inner.update(|s| {
            s.peer_hold = label;
            s.snapshot.remote_hold = if s.hide_peer_hold { None } else { s.peer_hold.clone() };
            s.snapshot.remote_hold.is_some()
        })
    }

    pub(crate) fn last_participant(&self, alone: bool) {
        self.inner.update(|s| s.snapshot.last_participant = alone);
    }

    pub fn snapshot(&self) -> Snapshot {
        self.inner.shared.lock().unwrap().snapshot.clone()
    }

    pub fn screen_presenter(&self) -> Option<String> {
        self.inner.shared.lock().unwrap().screen_presenter().map(str::to_owned)
    }

    pub fn is_external_call(&self) -> bool {
        self.inner.shared.lock().unwrap().external_call
    }

    /// The latest frame of someone's camera or screen in the current session
    /// (this side's own included, as a preview), None when it shows nothing.
    pub fn frame(&self, identity: &str, source: VideoSource) -> Option<VideoFrame> {
        let video = self.inner.video.lock().unwrap();
        if video.generation != self.inner.generation.load(Ordering::SeqCst) {
            return None;
        }
        video.frames.get(&(source, identity.to_owned())).cloned()
    }
    /// Replaces any current connection with the grant's room. Returns once the
    /// sidecar took the command; the outcome arrives through the snapshot.
    /// An encrypted grant needs `key`, then follows the group's new keys from `keys`.
    pub async fn connect(
        &self,
        grant: &VoiceGrant,
        key: Option<VoiceKey>,
        keys: Option<VoiceKeys>,
    ) -> Result<(), VoiceError> {
        let key = match (grant.e2ee, key) {
            (true, None) => return Err(VoiceError::Unencrypted),
            (true, key) => key,
            (false, _) => None,
        };
        let connect = Command::Connect {
            url: grant.url.clone(),
            token: grant.token.clone(),
            e2ee_key: key.as_ref().map(|k| k.key.to_string()),
        };
        self.start(grant.room_id.clone(), grant.can_publish, key, keys, connect).await
    }

    /// Joins a Jitsi Meet call natively (Rocket.Chat's Jitsi provider): the
    /// sidecar speaks its signalling itself. `label` names the call in the
    /// snapshot's `room`. Audio only.
    pub async fn connect_jitsi(&self, label: &str, call: &JitsiCall) -> Result<(), VoiceError> {
        let connect = Command::ConnectJitsi {
            websocket: call.websocket.clone(),
            domain: call.domain.clone(),
            muc: call.muc.clone(),
            focus: call.focus.clone(),
            room: call.room.clone(),
            display_name: call.display_name.clone(),
            token: call.token.clone(),
        };
        self.start(label.to_owned(), true, None, None, connect).await
    }

    /// Joins an Amazon Chime meeting natively (a Slack huddle): audio, the
    /// others' cameras and screens, this side's camera.
    pub async fn connect_chime(&self, label: &str, call: &ChimeCall) -> Result<(), VoiceError> {
        let connect = Command::ConnectChime {
            signaling_url: call.signaling_url.clone(),
            audio_host: call.audio_host.clone(),
            attendee_id: call.attendee_id.clone(),
            join_token: call.join_token.clone(),
            origin: call.origin.clone(),
        };
        self.start(label.to_owned(), true, None, None, connect).await
    }

    /// Starts a call whose signalling the app speaks itself (Teams), camera and
    /// screen included: the offer comes from [`Self::local_offer`], each later one
    /// through [`Self::local_offers`], the rest goes through the `remote_*` methods.
    /// `data_channel` names a data channel the offer opens, spoken through
    /// [`Self::send_data`] and [`Self::data`]; `receive_videos` receive-only
    /// video sections come with the camera's. With `video_up_front` the first
    /// offer carries the camera's and the screen's sections, and starting or
    /// stopping either makes no new offer.
    pub async fn connect_external(
        &self,
        label: &str,
        identity: &str,
        data_channel: Option<&str>,
        receive_videos: usize,
        video_up_front: bool,
        ice_servers: Vec<IceServerSpec>,
    ) -> Result<(), VoiceError> {
        self.inner.local_offer.send_replace(None);
        let connect = Command::ConnectExternal {
            identity: identity.to_owned(),
            answering: false,
            video: true,
            data_channel: data_channel.map(str::to_owned),
            receive_videos,
            video_up_front,
            ice_servers,
        };
        self.start(label.to_owned(), true, None, None, connect).await
    }

    /// Starts a call whose signalling the app speaks itself, the other side offering
    /// first (an incoming Teams call): no local offer, [`Self::answer_remote_offer`] answers.
    pub async fn connect_external_answering(
        &self,
        label: &str,
        identity: &str,
        ice_servers: Vec<IceServerSpec>,
    ) -> Result<(), VoiceError> {
        self.inner.local_offer.send_replace(None);
        let connect = Command::ConnectExternal {
            identity: identity.to_owned(),
            answering: true,
            video: true,
            data_channel: None,
            receive_videos: 0,
            video_up_front: false,
            ice_servers,
        };
        self.start(label.to_owned(), true, None, None, connect).await
    }

    /// The external call's local offer, once the sidecar gathered it; `None` when
    /// it does not come in time.
    pub async fn local_offer(&self) -> Option<String> {
        let mut offers = self.inner.local_offer.subscribe();
        let offer = tokio::time::timeout(Duration::from_secs(15), offers.wait_for(Option::is_some)).await.ok()?.ok()?;
        offer.as_ref().map(|o| o.sdp.clone())
    }

    /// Gives an offer from the other side of an external call: the answer, once
    /// made; `None` when it does not come in time.
    pub async fn answer_remote_offer(&self, sdp: &str) -> Option<String> {
        self.answer_offer(Command::RemoteOffer { sdp: sdp.to_owned(), fresh: false, data_channel: None }).await
    }

    pub async fn answer_fresh_offer(&self, sdp: &str, data_channel: Option<&str>) -> Option<String> {
        let command =
            Command::RemoteOffer { sdp: sdp.to_owned(), fresh: true, data_channel: data_channel.map(str::to_owned) };
        self.answer_offer(command).await
    }

    async fn answer_offer(&self, command: Command) -> Option<String> {
        let mut answers = self.inner.local_answers.subscribe();
        self.command(command).await;
        tokio::time::timeout(Duration::from_secs(15), answers.recv()).await.ok()?.ok()
    }

    /// The external call's offers from now on: the sidecar offers again when this
    /// side's camera or screen starts or stops, or to restart its connection.
    pub fn local_offers(&self) -> tokio::sync::watch::Receiver<Option<LocalOffer>> {
        self.inner.local_offer.subscribe()
    }

    /// The other side refused this side's last offer: the sidecar goes back to
    /// what was negotiated before it.
    pub async fn offer_rejected(&self) {
        self.command(Command::OfferRejected { again: false }).await;
    }

    /// [`Self::offer_rejected`], then a new offer of what this side sends now.
    pub async fn offer_again(&self) {
        self.command(Command::OfferRejected { again: true }).await;
    }

    /// Whether the external call's other side can be reached, and answer: the
    /// sidecar restarts a cut connection only while it can.
    pub async fn signalling(&self, up: bool) {
        self.command(Command::Signalling { up }).await;
    }

    /// An offer of a new peer connection, for a call that goes on with someone
    /// else; `None` when it does not come in time.
    pub async fn new_offer(&self) -> Option<String> {
        let mut offers = self.inner.local_offer.subscribe();
        offers.mark_unchanged();
        self.command(Command::NewOffer).await;
        let fresh = async {
            while offers.changed().await.is_ok() {
                if let Some(offer) = offers.borrow_and_update().as_ref().filter(|offer| offer.fresh) {
                    return Some(offer.sdp.clone());
                }
            }
            None
        };
        tokio::time::timeout(Duration::from_secs(15), fresh).await.ok()?
    }

    pub async fn remote_answer(&self, sdp: &str) {
        self.command(Command::RemoteAnswer { sdp: sdp.to_owned() }).await;
    }

    /// A binary message on the external call's data channel, sent once it is open.
    pub async fn send_data(&self, data: Vec<u8>) {
        self.command(Command::SendData { data }).await;
    }

    /// What arrives on the external call's data channel from now on.
    pub fn data(&self) -> broadcast::Receiver<Vec<u8>> {
        self.inner.data.subscribe()
    }

    /// What a media server wants of this side's shared screen ([`Command::ScreenWanted`]).
    pub async fn screen_wanted(&self, blocks: Option<u32>, rate: Option<u32>, bits: Option<u32>, fresh: bool) {
        self.command(Command::ScreenWanted { blocks, rate, bits, fresh }).await;
    }

    /// The pictures and the packets that came of the others' shared screen, told
    /// about every second while a media server is asked for one.
    pub fn shared_screen(&self) -> tokio::sync::watch::Receiver<(u64, u64)> {
        self.inner.shared_screen.subscribe()
    }

    /// The videos the other side of an external call sends now.
    pub async fn remote_videos(&self, videos: Vec<rv_voice_protocol::RemoteVideo>) {
        self.command(Command::RemoteVideos { videos }).await;
    }

    /// Starts a call whose audio another process carries as raw PCM (a WhatsApp
    /// call, the engine's socket at `address`); who is in it comes through
    /// [`Self::remote_roster`], its end through [`Self::remote_ended`]. Audio only.
    pub async fn connect_pcm(&self, label: &str, address: &str) -> Result<(), VoiceError> {
        let connect = Command::ConnectPcm { address: address.to_owned() };
        self.start(label.to_owned(), true, None, None, connect).await
    }

    pub async fn remote_roster(&self, members: Vec<rv_voice_protocol::RemoteMember>) {
        self.command(Command::RemoteRoster { members }).await;
    }

    pub async fn remote_ended(&self, reason: &str) {
        self.command(Command::RemoteEnded { reason: reason.to_owned() }).await;
    }

    /// A call over before its media was connected: its window shows `reason`.
    pub(crate) async fn over_early(&self, reason: &str) {
        self.inner.update(|s| s.snapshot.end(Ended::from_reason(reason)));
        self.close().await;
    }

    /// Joins a Mattermost channel's call natively (the Calls plugin).
    pub async fn connect_mattermost(&self, label: &str, call: &MattermostCall) -> Result<(), VoiceError> {
        let connect = Command::ConnectMattermost {
            server: call.server.clone(),
            token: call.token.clone(),
            channel_id: call.channel_id.clone(),
            user_id: call.user_id.clone(),
            ice_servers: call.ice_servers.clone(),
            screen: call.screen,
            camera: call.camera,
        };
        self.start(label.to_owned(), true, None, None, connect).await
    }

    /// Joins a call the sidecar carries itself.
    pub async fn connect_native(&self, label: &str, call: &NativeCall) -> Result<(), VoiceError> {
        match call {
            NativeCall::Jitsi(jitsi) => self.connect_jitsi(label, jitsi).await,
            NativeCall::Chime(chime) => self.connect_chime(label, chime).await,
            NativeCall::Mattermost(call) => self.connect_mattermost(label, call).await,
        }
    }

    async fn start(
        &self,
        room: String,
        can_publish: bool,
        key: Option<VoiceKey>,
        keys: Option<VoiceKeys>,
        connect: Command,
    ) -> Result<(), VoiceError> {
        let _switch = match &self.teams {
            Some(start) => Some(start.calls.switching.lock().await),
            None => None,
        };
        let mut process = self.inner.process.lock().await;
        // A new generation first: the old sidecar's last words are ignored.
        let generation = self.inner.generation.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut records = self.inner.records.lock().unwrap();
            records.current = records.next.take();
        }
        if let Some(old) = process.take() {
            stop(old).await;
        }
        *self.inner.video.lock().unwrap() = Video { generation, ..Video::default() };
        // Frames come back on a loopback port only this sidecar knows the token of.
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await.ok();
        let video = listener.and_then(|l| Some((l.local_addr().ok()?.to_string(), l)));
        let token = video_token();
        let (sound, requested) = tokio::sync::watch::channel(false);
        let commands = self.inner.update(|s| {
            s.peer_hold = None;
            s.hide_peer_hold = false;
            s.external_call = matches!(connect, Command::ConnectExternal { .. });
            s.screen_sound = s.external_call.then_some(sound);
            s.listed.clear();
            s.snapshot = Snapshot {
                room: Some(room.clone()),
                state: ConnectionState::Connecting,
                can_publish,
                encrypted: key.is_some(),
                microphone: s.snapshot.microphone,
                deafened: s.snapshot.deafened,
                ..Snapshot::default()
            };
            let mut commands: Vec<_> = video
                .iter()
                .map(|(address, _)| Command::Video { address: address.clone(), token: token.clone() })
                .collect();
            commands.extend(s.listening.commands());
            commands.extend(s.input.iter().map(|d| Command::SetInput { device: d.clone() }));
            commands.extend(s.output.iter().map(|d| Command::SetOutput { device: d.clone() }));
            commands.push(Command::SetMicrophone { enabled: s.snapshot.microphone });
            commands.push(Command::SetDeafened { deafened: s.snapshot.deafened });
            commands.push(connect.clone());
            commands
        });
        let started = async {
            let (child, stdin, lines) = self.inner.spawn().await?;
            let mut sidecar = Sidecar { generation, child, stdin };
            if let Some(start) = &self.teams {
                if self.left(start.attempt) {
                    return Err(VoiceError::Exited);
                }
                start.switch(self, matches!(connect, Command::ConnectExternal { answering: true, .. })).await?;
            }
            for command in &commands {
                send(&mut sidecar.stdin, command).await?;
            }
            Ok::<_, VoiceError>((sidecar, lines))
        }
        .await;
        match started {
            Ok((sidecar, lines)) => {
                tokio::spawn(read(Arc::downgrade(&self.inner), generation, lines));
                if matches!(connect, Command::ConnectExternal { .. }) {
                    tokio::spawn(screen_sound(Arc::downgrade(&self.inner), generation, requested));
                }
                if let Some((_, listener)) = video {
                    tokio::spawn(receive(Arc::downgrade(&self.inner), generation, listener, token));
                }
                *process = Some(sidecar);
                if let Some(start) = &self.teams {
                    *start.calls.current.lock().unwrap() = Arc::downgrade(&self.inner);
                }
                if let (Some(key), Some(keys)) = (key, keys) {
                    let every = self.inner.key_refresh;
                    tokio::spawn(follow(Arc::downgrade(&self.inner), generation, key.epoch, keys, every));
                }
                Ok(())
            }
            Err(error) => {
                self.inner.update(|s| {
                    if self.inner.generation.load(Ordering::SeqCst) == generation {
                        s.snapshot.end(Ended::Failed(error.code().into()));
                    }
                });
                Err(error)
            }
        }
    }
    /// Leaves the room; the snapshot ends at once, the sidecar a little later.
    pub async fn disconnect(&self) {
        self.inner.leaves.send_modify(|leaves| *leaves += 1);
        self.close().await;
    }
    /// [`Self::disconnect`] for a call that failed, which this side did not leave.
    pub(crate) async fn close(&self) {
        let mut process = self.inner.process.lock().await;
        self.inner.generation.fetch_add(1, Ordering::SeqCst);
        self.inner.video.lock().unwrap().frames.clear();
        self.inner.input_level.store(0, Ordering::Relaxed);
        self.inner.update(|s| {
            if s.snapshot.room.is_some() {
                s.snapshot.end(Ended::Left);
            }
            s.devices.clear();
            s.screens.clear();
        });
        if let Some(old) = process.take() {
            stop(old).await;
        }
    }
    pub async fn set_call_held(&self, held: bool) -> Result<(), VoiceError> {
        let generation = self.inner.generation.load(Ordering::SeqCst);
        let mut process = self.inner.process.lock().await;
        let sidecar = process.as_mut().filter(|s| s.generation == generation).ok_or(VoiceError::Exited)?;
        let (tx, rx) = oneshot::channel();
        let request = self.inner.update(|s| {
            if !s.external_call || s.snapshot.room.is_none() {
                return Err(VoiceError::Unavailable);
            }
            if held {
                s.snapshot.local_hold = true;
                if std::mem::take(&mut s.snapshot.sharing) {
                    s.snapshot.error = Some("screen_hold_requested".into());
                    s.snapshot.share_accepted = false;
                }
            }
            s.hold_request += 1;
            s.hold_ack = Some(tx);
            Ok(s.hold_request)
        })?;
        let acknowledged = async {
            send(&mut sidecar.stdin, &Command::SetCallHeld { held, request }).await?;
            rx.await.map_err(|_| VoiceError::Exited)
        };
        let result =
            tokio::time::timeout(Duration::from_secs(1), acknowledged).await.unwrap_or(Err(VoiceError::Timeout));
        if result.is_err() {
            // An older sidecar can reject the command while still sending live media.
            let _ = sidecar.child.start_kill();
        } else if !held {
            self.inner.update(|s| s.snapshot.local_hold = false);
        }
        result
    }

    pub async fn set_microphone(&self, enabled: bool) {
        self.inner.update(|s| s.snapshot.microphone = enabled);
        self.command(Command::SetMicrophone { enabled }).await;
    }
    pub async fn set_deafened(&self, deafened: bool) {
        self.inner.update(|s| s.snapshot.deafened = deafened);
        self.command(Command::SetDeafened { deafened }).await;
    }
    /// The default camera on or off, in the current session only.
    pub async fn set_camera(&self, enabled: bool) {
        if !self.wanted(|s| s.camera = enabled) {
            return;
        }
        self.command(Command::SetCamera { enabled }).await;
    }
    /// Shares a screen or a window (`source` from [`Self::screens`]). None is
    /// for a system that asks by itself, and refused elsewhere. The
    /// room's one share must be claimed from the server first:
    /// `NativeSession::share_screen` does both.
    pub async fn start_screen_share(&self, source: Option<String>, quality: Option<ScreenQuality>) {
        self.start_screen_share_replacing(source, quality, None).await;
    }

    pub async fn start_screen_share_replacing(
        &self,
        source: Option<String>,
        quality: Option<ScreenQuality>,
        presenter: Option<String>,
    ) {
        if let Some(start) = self.prepare_screen_share(source, quality, presenter) {
            start.await;
        }
    }

    pub fn prepare_screen_share(
        &self,
        source: Option<String>,
        quality: Option<ScreenQuality>,
        presenter: Option<String>,
    ) -> Option<impl Future<Output = ()> + Send + 'static + use<>> {
        let (with_call, share_id) = self.inner.update(|s| {
            if s.snapshot.room.is_none()
                || s.snapshot.sharing
                || s.snapshot.remote_hold.is_some()
                || s.snapshot.local_hold
                || s.screen_presenter() != presenter.as_deref()
            {
                return None;
            }
            let first_share = s.snapshot.state == ConnectionState::Connecting && presenter.is_none();
            if s.external_call && s.snapshot.state != ConnectionState::Connected && !first_share {
                return None;
            }
            s.snapshot.sharing = true;
            s.snapshot.share_accepted = !s.external_call;
            s.snapshot.share_source = s.listed.iter().find(|listed| Some(&listed.id) == source.as_ref()).cloned();
            s.snapshot.share_taken_by = None;
            s.snapshot.error = None;
            s.share_id += 1;
            Some((s.share_call, s.share_id))
        })?;
        let voice = self.clone();
        Some(async move {
            let mut process = voice.inner.process.lock().await;
            let Some(sidecar) = process.as_mut() else { return };
            {
                let s = voice.inner.shared.lock().unwrap();
                if s.share_id != share_id || !s.snapshot.sharing {
                    return;
                }
            }
            voice.inner.record("own share", &[Fact::Word("asked")]);
            let _ = send(&mut sidecar.stdin, &Command::StartScreenShare { with_call, source, quality }).await;
        })
    }
    /// What the session can share: screens, then windows, empty where the
    /// system picks (Wayland). Their thumbnails then come through
    /// [`Self::frame`] under [`thumbnail`]`(id)`, source screen.
    pub async fn screens(&self) -> Result<Vec<ScreenSource>, VoiceError> {
        let mut process = self.inner.process.lock().await;
        let Some(sidecar) = process.as_mut() else { return Err(VoiceError::Unavailable) };
        let (tx, rx) = oneshot::channel();
        self.inner.shared.lock().unwrap().screens.push((sidecar.generation, tx));
        send(&mut sidecar.stdin, &Command::ListScreens).await?;
        drop(process);
        tokio::time::timeout(HELLO_TIMEOUT, rx).await.map_err(|_| VoiceError::Timeout)?.map_err(|_| VoiceError::Exited)
    }
    pub fn toggle_screen_sound(&self) {
        self.inner.update(|s| {
            if s.external_call && s.snapshot.can_share_sound() {
                s.snapshot.screen_sound = !s.snapshot.screen_sound;
                if s.snapshot.error.as_deref() == Some("screen_audio_unavailable") {
                    s.snapshot.error = None;
                }
            }
        });
    }

    /// The listening choices, as last set.
    pub fn listening(&self) -> Listening {
        self.inner.shared.lock().unwrap().listening.clone()
    }
    /// Choices kept from an earlier run, before any session (the app's saved file).
    pub fn restore_listening(&self, listening: Listening) {
        self.inner.update(|s| s.listening = listening);
    }
    /// How loud someone plays here, 0.0 to 2.0, and whether they are muted for
    /// this side only. Kept for later connections.
    pub async fn set_person_volume(&self, identity: &str, volume: PersonVolume) {
        let volume = PersonVolume { volume: volume.volume.clamp(0.0, 2.0), ..volume };
        self.inner.update(|s| s.listening.people.insert(identity.into(), volume));
        // Not in the snapshot, yet shown (muted here): the views redraw.
        let _ = self.inner.changes.send(());
        let command =
            Command::SetParticipantVolume { identity: identity.into(), volume: volume.volume, muted: volume.muted };
        self.command(command).await;
    }
    pub async fn set_input_volume(&self, volume: f32) {
        let volume = volume.clamp(0.0, 2.0);
        self.inner.update(|s| s.listening.input_volume = volume);
        self.command(Command::SetInputVolume { volume }).await;
    }
    pub async fn set_output_volume(&self, volume: f32) {
        let volume = volume.clamp(0.0, 2.0);
        self.inner.update(|s| s.listening.output_volume = volume);
        self.command(Command::SetOutputVolume { volume }).await;
    }
    pub async fn set_noise_suppression(&self, enabled: bool) {
        self.inner.update(|s| s.listening.noise_suppression = enabled);
        self.command(Command::SetNoiseSuppression { enabled }).await;
    }
    /// The microphone's level after processing, 0.0 to 1.0; 0.0 outside a session.
    pub fn input_level(&self) -> f32 {
        f32::from_bits(self.inner.input_level.load(Ordering::Relaxed))
    }
    /// Whether a screen's sound carries this call's voices too (for recording
    /// or streaming the whole call; the others then hear themselves). Off by
    /// default; applies to the next share.
    pub fn set_share_call(&self, on: bool) {
        self.inner.shared.lock().unwrap().share_call = on;
    }
    pub fn share_call(&self) -> bool {
        self.inner.shared.lock().unwrap().share_call
    }
    /// The user read why their share stopped ([`Snapshot::share_notice`]).
    pub fn dismiss_share_notice(&self) {
        self.inner.update(|s| {
            if s.snapshot.share_refusal().is_some() {
                s.snapshot.error = None;
            }
        });
    }

    /// The call's provider took this side's share.
    pub(crate) fn share_accepted(&self) {
        self.inner.update(|s| s.snapshot.share_accepted = s.snapshot.sharing);
    }

    /// The call goes on over a connection its share is yet to be taken on.
    pub(crate) fn share_unsettled(&self) {
        self.inner.update(|s| s.snapshot.share_accepted &= !s.external_call);
    }

    /// Ends this side's share, which nothing but the user starts again.
    pub(crate) async fn end_share(&self, why: ShareEnd) {
        let (code, word) = match &why {
            ShareEnd::Refused => ("screen_unavailable", "refused by Teams"),
            ShareEnd::Held => ("screen_held", "stopped by a hold"),
            ShareEnd::Taken(_) => ("screen_taken", "stopped by someone else's"),
        };
        let ended = self.inner.update(|s| {
            let ended = std::mem::take(&mut s.snapshot.sharing);
            if ended {
                s.snapshot.error = Some(code.into());
                s.snapshot.share_taken_by = if let ShareEnd::Taken(name) = why { name } else { None };
            }
            ended
        });
        if ended {
            self.inner.record("own share", &[Fact::Word(word)]);
            self.command(Command::StopScreenShare).await;
        }
    }

    pub async fn stop_screen_share(&self) {
        if self.wanted(|s| s.sharing = false) {
            self.inner.record("own share", &[Fact::Word("stopped here")]);
            self.command(Command::StopScreenShare).await;
        }
    }
    /// A video wish applies to a session only.
    fn wanted(&self, change: impl FnOnce(&mut Snapshot)) -> bool {
        self.inner.update(|s| {
            let connected = s.snapshot.room.is_some() && !s.snapshot.local_hold;
            if connected {
                change(&mut s.snapshot);
                // A new attempt: its failure, even the same as before, is news.
                s.snapshot.error = None;
            }
            connected
        })
    }
    /// A device id from `devices`, empty for the system default; kept for later connections.
    pub async fn select_input(&self, device: &str) {
        self.inner.update(|s| s.input = Some(device.into()));
        self.command(Command::SetInput { device: device.into() }).await;
    }
    pub async fn select_output(&self, device: &str) {
        self.inner.update(|s| s.output = Some(device.into()));
        self.command(Command::SetOutput { device: device.into() }).await;
    }
    /// The selected devices (`None`: never chosen, the system default).
    pub fn selected_devices(&self) -> (Option<String>, Option<String>) {
        let shared = self.inner.shared.lock().unwrap();
        (shared.input.clone(), shared.output.clone())
    }
    /// Microphones and speakers: from the running sidecar, else from a short-lived one.
    pub async fn devices(&self) -> Result<Devices, VoiceError> {
        let mut process = self.inner.process.lock().await;
        // A session that ended took its sidecar with it.
        if process.as_mut().is_some_and(|s| !matches!(s.child.try_wait(), Ok(None))) {
            *process = None;
        }
        if let Some(sidecar) = process.as_mut() {
            let (tx, rx) = oneshot::channel();
            self.inner.shared.lock().unwrap().devices.push((sidecar.generation, tx));
            send(&mut sidecar.stdin, &Command::ListDevices).await?;
            drop(process);
            return tokio::time::timeout(HELLO_TIMEOUT, rx)
                .await
                .map_err(|_| VoiceError::Timeout)?
                .map_err(|_| VoiceError::Exited);
        }
        drop(process);
        let (mut child, mut stdin, mut lines) = self.inner.spawn().await?;
        send(&mut stdin, &Command::ListDevices).await?;
        let found = tokio::time::timeout(HELLO_TIMEOUT, async {
            while let Ok(Some(line)) = lines.next_line().await {
                if let Ok(Event::Devices { inputs, outputs }) = serde_json::from_str(&line) {
                    return Ok((inputs, outputs));
                }
            }
            Err(VoiceError::Exited)
        })
        .await
        .map_err(|_| VoiceError::Timeout)?;
        drop(stdin);
        if tokio::time::timeout(EXIT_TIMEOUT, child.wait()).await.is_err() {
            let _ = child.kill().await;
        }
        found
    }
    async fn command(&self, command: Command) {
        command_to(&self.inner, None, command).await;
    }
}

async fn command_to(inner: &Inner, generation: Option<u64>, command: Command) {
    let mut process = inner.process.lock().await;
    if let Some(sidecar) = process.as_mut()
        && generation.is_none_or(|g| g == sidecar.generation)
    {
        // A dead sidecar is reported by its reader; nothing to add here.
        let _ = send(&mut sidecar.stdin, &command).await;
    }
}

/// While the encrypted session `generation` lasts: a member or device added or
/// removed moves the group to a new epoch, whose key replaces the current one.
async fn follow(inner: Weak<Inner>, generation: u64, mut epoch: u64, keys: VoiceKeys, every: Duration) {
    let live = |inner: &Weak<Inner>| inner.upgrade().filter(|i| i.generation.load(Ordering::SeqCst) == generation);
    loop {
        tokio::time::sleep(every).await;
        if live(&inner).is_none() {
            return;
        }
        let Some(next) = keys().await else { continue };
        let Some(current) = live(&inner) else { return };
        if next.epoch != epoch {
            epoch = next.epoch;
            command_to(&current, Some(generation), Command::SetKey { key: next.key.to_string() }).await;
        }
    }
}

impl Inner {
    fn record(&self, step: &'static str, facts: &[Fact]) {
        if let Some(record) = &self.records.lock().unwrap().current {
            record.step(step, facts);
        }
    }

    /// The first picture of a shared screen, and its last.
    fn record_picture(&self, header: &frames::Header, first: bool) {
        if header.source != VideoSource::Screen || header.identity.starts_with(&thumbnail("")) {
            return;
        }
        let step = if header.identity == LOCAL_PREVIEW { "own share" } else { "their share" };
        if header.width == 0 {
            if !first {
                self.record(step, &[Fact::Word("no more pictures")]);
            }
        } else if first {
            self.record(step, &[Fact::Word("first picture"), Fact::Size(header.width, header.height)]);
        }
    }

    /// Applies a change and notifies when the snapshot moved.
    fn update<T>(&self, change: impl FnOnce(&mut Shared) -> T) -> T {
        let mut shared = self.shared.lock().unwrap();
        let before = shared.snapshot.clone();
        let result = change(&mut shared);
        if shared.snapshot.screen_sound && !shared.snapshot.can_share_sound() {
            shared.snapshot.screen_sound = false;
        }
        if before.screen_sound != shared.snapshot.screen_sound
            && let Some(sound) = &shared.screen_sound
        {
            sound.send_replace(shared.snapshot.screen_sound);
        }
        if shared.snapshot.room.is_none() {
            shared.hold_ack = None;
            shared.screen_sound = None;
        }
        let moved = shared.snapshot != before;
        drop(shared);
        if moved {
            let _ = self.changes.send(());
        }
        result
    }
    async fn spawn(&self) -> Result<(Child, ChildStdin, Lines<BufReader<ChildStdout>>), VoiceError> {
        let program = self.program.clone().or_else(locate).ok_or(VoiceError::Unavailable)?;
        let mut command = tokio::process::Command::new(program);
        command
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true);
        // A screen's sound leaves out the app's own sounds (cues, ringtone) with the call.
        command.env("RV_VOICE_APP_PID", std::process::id().to_string());
        if let Some(log) = LOG.get().filter(|_| std::env::var_os("RV_VOICE_LOG").is_none()) {
            command.env("RV_VOICE_LOG", log);
        }
        // The GTK app has no console: without this, Windows opens one for the sidecar.
        #[cfg(windows)]
        command.creation_flags(0x0800_0000);
        let mut child = command.spawn().map_err(|_| VoiceError::Spawn)?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(VoiceError::Spawn);
        };
        let mut lines = BufReader::new(stdout).lines();
        let hello = tokio::time::timeout(HELLO_TIMEOUT, lines.next_line())
            .await
            .map_err(|_| VoiceError::Timeout)?
            .ok()
            .flatten()
            .ok_or(VoiceError::Exited)?;
        match serde_json::from_str(&hello) {
            Ok(Event::Hello { version: VERSION, .. }) => Ok((child, stdin, lines)),
            _ => Err(VoiceError::Incompatible),
        }
    }
    fn apply(&self, generation: u64, event: Event) {
        self.update(|s| {
            if let Event::Devices { inputs, outputs } = event {
                for (_, tx) in s.devices.extract_if(.., |(owner, _)| *owner == generation) {
                    let _ = tx.send((inputs.clone(), outputs.clone()));
                }
                return;
            }
            if let Event::Screens { screens } = event {
                s.listed.clone_from(&screens);
                for (_, tx) in s.screens.extract_if(.., |(owner, _)| *owner == generation) {
                    let _ = tx.send(screens.clone());
                }
                return;
            }
            if let Event::InputLevel { level } = event {
                if self.generation.load(Ordering::SeqCst) == generation {
                    self.input_level.store(level.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
                }
                return;
            }
            if self.generation.load(Ordering::SeqCst) != generation || s.snapshot.room.is_none() {
                return;
            }
            match event {
                Event::Media { sample } => {
                    if let Some(record) = &self.records.lock().unwrap().current {
                        record.sample(&sample, !s.snapshot.microphone);
                    }
                }
                Event::SharedScreen { pictures, packets } => {
                    self.shared_screen.send_replace((pictures, packets));
                }
                Event::MediaState { state } => self.record("media connection", &[Fact::Word(state.as_str())]),
                Event::State { state } => s.snapshot.state = state,
                Event::Participants { participants } => s.snapshot.participants = participants,
                Event::MutedSpeech => {
                    if s.snapshot.state == ConnectionState::Connected
                        && !s.snapshot.local_hold
                        && s.snapshot.can_publish
                        && (!s.snapshot.microphone || s.snapshot.deafened)
                    {
                        s.snapshot.muted_speech = s.snapshot.muted_speech.saturating_add(1);
                    }
                }
                Event::CallHeld { request } => {
                    if request == s.hold_request
                        && let Some(tx) = s.hold_ack.take()
                    {
                        let _ = tx.send(());
                    }
                }
                Event::CallVideo { camera, screen } => s.snapshot.call_video = Some((camera, screen)),
                Event::Disconnected { reason } => s.snapshot.end(Ended::from_reason(&reason)),
                Event::Error { code } => {
                    // The sidecar gave up on a capture: the wish follows.
                    match code.as_str() {
                        "camera_unavailable" | "camera_ended" => s.snapshot.camera = false,
                        "screen_audio_unavailable" => s.snapshot.screen_sound = false,
                        "screen_unchosen" | "screen_unavailable" | "screen_cancelled" | "screen_ended"
                        | "screen_blank" => {
                            s.snapshot.sharing = false;
                        }
                        "video_declined" => {
                            s.snapshot.camera = false;
                            s.snapshot.sharing = false;
                        }
                        _ => {}
                    }
                    self.record("media engine", &[Fact::Word(known(&code))]);
                    s.snapshot.error = Some(code);
                }
                Event::LocalOffer { sdp, restart, fresh } => {
                    self.local_offer.send_replace(Some(LocalOffer { sdp, restart, fresh }));
                }
                Event::LocalAnswer { sdp } => {
                    let _ = self.local_answers.send(sdp);
                }
                Event::Data { data } => {
                    let _ = self.data.send(data);
                }
                Event::Hello { .. } | Event::Devices { .. } | Event::Screens { .. } | Event::InputLevel { .. } => {}
            }
        });
    }
    fn exited(&self, generation: u64) {
        self.update(|s| {
            s.devices.retain(|(owner, _)| *owner != generation);
            s.screens.retain(|(owner, _)| *owner != generation);
            if self.generation.load(Ordering::SeqCst) == generation && s.snapshot.room.is_some() {
                s.snapshot.end(Ended::Failed("sidecar_exited".into()));
            }
        });
    }
}

async fn screen_sound(inner: Weak<Inner>, generation: u64, mut requested: tokio::sync::watch::Receiver<bool>) {
    while requested.changed().await.is_ok() {
        let Some(inner) = inner.upgrade() else { return };
        let mut process = inner.process.lock().await;
        let Some(sidecar) = process.as_mut().filter(|s| s.generation == generation) else { return };
        let enabled = *requested.borrow_and_update();
        let _ = send(&mut sidecar.stdin, &Command::SetScreenSound { enabled }).await;
    }
}

async fn read(inner: Weak<Inner>, generation: u64, mut lines: Lines<BufReader<ChildStdout>>) {
    loop {
        let line = lines.next_line().await;
        let Some(inner) = inner.upgrade() else { return };
        match line {
            Ok(Some(line)) => {
                if let Ok(event) = serde_json::from_str(&line) {
                    inner.apply(generation, event);
                }
            }
            _ => return inner.exited(generation),
        }
    }
}

/// 32 random hex characters; a sidecar's frame stream opens with them.
fn video_token() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        // No secret, no stream: a token nobody can send never matches.
        return String::new();
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The sidecar's frame stream for session `generation`: the latest frame of each
/// track, kept until the track ends or the session does.
async fn receive(inner: Weak<Inner>, generation: u64, listener: TcpListener, token: String) {
    let Ok(Ok((mut stream, _))) = tokio::time::timeout(VIDEO_TIMEOUT, listener.accept()).await else { return };
    drop(listener);
    if token.is_empty() || !handshake(&mut stream, &token).await {
        return;
    }
    loop {
        let Ok(length) = stream.read_u32_le().await else { return };
        if length > frames::MAX_MESSAGE {
            return;
        }
        let mut body = vec![0u8; length as usize];
        if stream.read_exact(&mut body).await.is_err() {
            return;
        }
        let Some((header, pixels)) = frames::parse(&body) else { return };
        let Some(inner) = inner.upgrade() else { return };
        let mut video = inner.video.lock().unwrap();
        if video.generation != generation {
            return;
        }
        let first = !video.frames.keys().any(|(source, who)| *source == header.source && *who == header.identity);
        inner.record_picture(&header, first);
        let key = (header.source, header.identity);
        if header.width == 0 {
            video.frames.remove(&key);
            continue;
        }
        video.serial += 1;
        let frame =
            VideoFrame { width: header.width, height: header.height, pixels: pixels.into(), serial: video.serial };
        video.frames.insert(key, frame);
    }
}

async fn handshake(stream: &mut TcpStream, token: &str) -> bool {
    let mut head = [0u8; 5];
    if tokio::time::timeout(HELLO_TIMEOUT, stream.read_exact(&mut head)).await.is_err()
        || head[..4] != frames::MAGIC[..]
    {
        return false;
    }
    let mut sent = vec![0u8; head[4] as usize];
    stream.read_exact(&mut sent).await.is_ok() && sent == token.as_bytes()
}

async fn send(stdin: &mut ChildStdin, command: &Command) -> Result<(), VoiceError> {
    let mut line = serde_json::to_vec(command).map_err(|_| VoiceError::Exited)?;
    line.push(b'\n');
    stdin.write_all(&line).await.map_err(|_| VoiceError::Exited)?;
    stdin.flush().await.map_err(|_| VoiceError::Exited)
}

/// Asks the sidecar to leave, then kills it if it lingers.
async fn stop(mut sidecar: Sidecar) {
    let _ = send(&mut sidecar.stdin, &Command::Disconnect).await;
    if tokio::time::timeout(EXIT_TIMEOUT, sidecar.child.wait()).await.is_err() {
        let _ = sidecar.child.kill().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(identity: &str, local: bool) -> Participant {
        Participant {
            identity: identity.into(),
            local,
            muted: false,
            deafened: false,
            speaking: false,
            level: 0.0,
            camera: false,
            screen: false,
            name: None,
        }
    }

    #[test]
    fn only_a_connected_accepted_local_picture_is_live() {
        let mut call = Snapshot {
            state: ConnectionState::Connected,
            sharing: true,
            participants: vec![person("me", true), Participant { screen: true, ..person("peer", false) }],
            ..Default::default()
        };
        call.share_accepted = true;
        assert!(!call.sharing_live());
        call.share_accepted = false;
        call.participants[0].screen = true;
        assert!(!call.sharing_live());
        call.share_accepted = true;
        assert!(call.sharing_live());
        call.state = ConnectionState::Reconnecting;
        assert!(!call.sharing_live());
        call.state = ConnectionState::Connected;
        call.sharing = false;
        assert!(!call.sharing_live());
        call.sharing = true;
        call.ended = Some(Ended::Left);
        assert!(!call.sharing_live());
    }

    #[tokio::test]
    async fn a_changed_presenter_rejects_the_request_before_the_call_can_minimize() {
        let voice = VoiceController::with_sidecar(PathBuf::from("unused"), vec![]);
        voice.inner.update(|s| {
            s.external_call = true;
            s.snapshot.room = Some("call".into());
            s.snapshot.state = ConnectionState::Connected;
            s.snapshot.participants.push(Participant { screen: true, ..person("bob", false) });
        });
        let previous = voice.screen_presenter();
        voice.inner.update(|s| s.snapshot.participants[0].identity = "cat".into());
        assert!(voice.prepare_screen_share(None, None, previous).is_none());
        assert!(!voice.snapshot().sharing);
        let request = voice.prepare_screen_share(None, None, voice.screen_presenter()).unwrap();
        assert_eq!(voice.snapshot().share(), Share::Starting);
        assert!(voice.prepare_screen_share(None, None, None).is_none());
        request.await;
    }

    #[tokio::test]
    async fn a_first_share_can_start_while_connecting_but_a_takeover_must_wait() {
        let voice = VoiceController::with_sidecar(PathBuf::from("unused"), vec![]);
        voice.inner.update(|s| {
            s.external_call = true;
            s.snapshot.room = Some("call".into());
            s.snapshot.state = ConnectionState::Connecting;
            s.snapshot.participants.push(Participant { screen: true, ..person("bob", false) });
        });
        let presenter = voice.screen_presenter();
        assert_eq!(presenter.as_deref(), Some("bob"));
        voice.start_screen_share(None, None).await;
        assert!(!voice.snapshot().sharing);
        voice.start_screen_share_replacing(None, None, presenter).await;
        assert!(!voice.snapshot().sharing);

        voice.inner.update(|s| s.snapshot.participants.clear());
        voice.start_screen_share(None, None).await;
        assert_eq!(voice.snapshot().share(), Share::Starting);
    }

    #[test]
    fn the_hold_music_plays_alone_once_connected_and_stops_for_company() {
        let mut s = Snapshot {
            room: Some("r1".into()),
            state: ConnectionState::Connecting,
            participants: vec![person("me", true)],
            ..Snapshot::default()
        };
        assert!(!s.hold_music(false, true), "never while connecting");
        s.state = ConnectionState::Connected;
        assert!(s.hold_music(false, true));
        assert!(!s.hold_music(true, true), "the ringback has the floor");
        assert!(!s.hold_music(false, false), "turned off");
        s.participants.push(person("me", false));
        assert!(s.hold_music(false, true), "this account on another device is no company");
        s.participants.push(person("bob", false));
        assert!(!s.hold_music(false, true));
        s.participants.retain(|p| p.identity != "bob");
        assert!(s.hold_music(false, true), "everyone else gone: it plays again");
        s.state = ConnectionState::Reconnecting;
        assert!(!s.hold_music(false, true));
        s.state = ConnectionState::Connected;
        s.end(Ended::Left);
        assert!(!s.hold_music(false, true), "never after the call ended");
    }

    #[test]
    fn a_kmeet_meeting_carries_its_token_and_a_plain_jitsi_one_none() {
        let kmeet = url::Url::parse("https://kmeet.infomaniak.com/abc-def?jwt=a.b%2Bc.d").unwrap();
        assert_eq!(meeting_token(&kmeet).as_deref(), Some("a.b+c.d"));
        let jitsi = url::Url::parse("https://meet.barrut.me/RocketChatX#config.startWithAudioMuted=true").unwrap();
        assert_eq!(meeting_token(&jitsi), None);
        assert_eq!(meeting_token(&url::Url::parse("https://kmeet.infomaniak.com/r?jwt=").unwrap()), None);
    }

    #[test]
    fn muted_speech_ignores_stale_unmuted_and_disconnected_sidecars() {
        let voice = VoiceController::with_sidecar(PathBuf::from("unused"), vec![]);
        voice.inner.update(|s| {
            s.snapshot.room = Some("r1".into());
            s.snapshot.state = ConnectionState::Connected;
            s.snapshot.can_publish = true;
            s.snapshot.microphone = false;
        });
        voice.inner.apply(0, Event::MutedSpeech);
        assert_eq!(voice.snapshot().muted_speech, 1);
        voice.inner.apply(1, Event::MutedSpeech);
        assert_eq!(voice.snapshot().muted_speech, 1);
        voice.inner.update(|s| s.snapshot.microphone = true);
        voice.inner.apply(0, Event::MutedSpeech);
        assert_eq!(voice.snapshot().muted_speech, 1);
        voice.inner.update(|s| {
            s.snapshot.microphone = false;
            s.snapshot.can_publish = false;
        });
        voice.inner.apply(0, Event::MutedSpeech);
        assert_eq!(voice.snapshot().muted_speech, 1);
        voice.inner.update(|s| {
            s.snapshot.can_publish = true;
            s.snapshot.end(Ended::Left);
        });
        voice.inner.apply(0, Event::MutedSpeech);
        assert_eq!(voice.snapshot().muted_speech, 1);
    }

    #[test]
    fn reasons_map_to_what_the_ui_says() {
        assert_eq!(Ended::from_reason("duplicate_identity"), Ended::MovedElsewhere);
        assert_eq!(Ended::from_reason("client_initiated"), Ended::Left);
        assert_eq!(Ended::from_reason("participant_removed"), Ended::Removed("participant_removed".into()));
        assert_eq!(Ended::from_reason("signal_close"), Ended::Failed("signal_close".into()));
    }

    #[test]
    fn a_native_call_ending_is_explained() {
        assert_eq!(Ended::from_reason("connection_lost").explained(), ("call.end.connection_lost", None));
        assert_eq!(Ended::from_reason("transport_replaced").explained(), ("call.end.server", None));
        assert_eq!(Ended::from_reason("connection_failed").explained(), ("call.end.media_failed", None));
        assert_eq!(Ended::from_reason("client_initiated").explained(), ("call.end.left", None));
        assert_eq!(Ended::from_reason("weird").explained(), ("call.end.other", Some("weird")));
    }

    #[tokio::test]
    async fn a_missing_sidecar_is_unavailable() {
        let voice = VoiceController::with_sidecar(PathBuf::from("/nonexistent/rv-voice"), vec![]);
        let grant = VoiceGrant {
            room_id: "r1".into(),
            url: "wss://lk".into(),
            token: "t".into(),
            expires_at: "2026-10-06T12:05:00Z".into(),
            can_publish: true,
            ring: None,
            e2ee: false,
        };
        assert_eq!(voice.connect(&grant, None, None).await, Err(VoiceError::Spawn));
        let snapshot = voice.snapshot();
        assert_eq!(snapshot.room, None);
        assert_eq!(snapshot.ended, Some(Ended::Failed("voice_sidecar_failed".into())));
    }
}
