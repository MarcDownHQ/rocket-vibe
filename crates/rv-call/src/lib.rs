//! The signalling half of native calls (brain/architecture/native-calls.md): one
//! adapter per provider's protocol speaks to its servers and hands the media
//! engine (the voice sidecar's libwebrtc) SDP and ICE candidates. No media here.

pub mod chime;
pub mod jitsi;
pub mod mattermost;
pub mod xml;

use std::fmt;
use std::future::Future;

/// A TURN or STUN server the provider offers for this call.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IceServer {
    pub urls: Vec<String>,
    pub username: String,
    pub credential: String,
}

/// One ICE candidate as an SDP attribute value (`candidate:...`), for the media line `mid`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub mid: String,
    pub line: String,
}

/// Someone in the call other than this client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The id their media streams carry (the SDP `msid` stream id), so a remote
    /// track can be told apart; the provider's user id where it mixes the audio.
    pub id: String,
    /// Empty when the provider does not say (Chime): the app names them.
    pub name: String,
    pub muted: bool,
}

/// What a video track shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VideoKind {
    Camera,
    Screen,
}

/// A remote video the provider announced: its track, by the track's id or its
/// stream's id, and whose it is ([`Member::id`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteVideo {
    pub track: String,
    pub member: String,
    pub kind: VideoKind,
}

/// What this side sends: its camera, its screen. Each local video track
/// carries [`CallSignaling::video_stream`] as its stream id, by which an adapter
/// finds it in the local description.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LocalVideo {
    pub camera: bool,
    pub screen: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The servers to give the peer connection, before any offer.
    IceServers(Vec<IceServer>),
    /// The remote side's whole session description. Set it, create an answer, set
    /// that, and give it to [`CallSignaling::answer`]: whether it is sent is the
    /// adapter's business (a renegotiation of sources is local in Jitsi).
    Offer {
        sdp: String,
    },
    /// The engine offers (Chime): create the local offer with the microphone,
    /// set it, let ICE gathering complete, and give the local description,
    /// candidates included, to [`CallSignaling::offer`]. `relay_only` keeps the
    /// media on the provider's TURN servers.
    OfferWanted {
        relay_only: bool,
    },
    /// The remote answer to the offer given to [`CallSignaling::offer`].
    Answer {
        sdp: String,
    },
    RemoteCandidate(Candidate),
    /// How loud each member is, 0 to 1, by [`Member::id`], where the provider
    /// mixes everyone into one stream and says who speaks itself (Chime).
    Levels(Vec<(String, f32)>),
    /// Everyone else, whenever anyone joins, leaves or changes.
    Roster(Vec<Member>),
    /// Every remote video sent now, the whole list each time: a track missing
    /// from it is no longer shown.
    Videos(Vec<RemoteVideo>),
    /// A text message for the data channel [`CallSignaling::data_channel`]
    /// names, sent once it is open (Jitsi's bridge channel).
    DataMessage(String),
    /// The media session is over but this client is still in the call: close
    /// the peer connection and wait for the next [`Event::Offer`] (Jitsi's focus
    /// ends the session of a participant left alone, and offers a new one when
    /// someone comes back).
    MediaEnded,
    /// This session is gone, the reason in snake case; joining again may bring
    /// the call back.
    Ended(String),
    /// The call is over for good (the meeting ended, this attendee was removed
    /// or joined elsewhere): joining again would be refused or take it back.
    Over(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Error(message.into())
    }
}

/// A provider's call signalling, as the media engine drives it.
pub trait CallSignaling {
    /// The next thing the engine must act on; `None` once the session is gone.
    fn next_event(&mut self) -> impl Future<Output = Option<Event>> + Send;
    /// The local description answering the last [`Event::Offer`].
    fn answer(&mut self, sdp: &str) -> impl Future<Output = Result<(), Error>> + Send;
    /// The local offer, after [`Event::OfferWanted`].
    fn offer(&mut self, _sdp: &str) -> impl Future<Output = Result<(), Error>> + Send {
        async { Err(Error::new("this provider offers itself")) }
    }
    /// A local ICE candidate, as the peer connection gathers it.
    fn local_candidate(&mut self, candidate: Candidate) -> impl Future<Output = Result<(), Error>> + Send;
    fn set_muted(&mut self, muted: bool) -> impl Future<Output = Result<(), Error>> + Send;
    fn leave(&mut self) -> impl Future<Output = ()> + Send;
    /// The stream id this client's own tracks must carry (`msid`).
    fn local_id(&self) -> &str;
    /// Whether a session lost on the way can be joined again by this adapter.
    fn rejoinable(&self) -> bool {
        true
    }
    fn restarts_ice(&self) -> bool {
        false
    }
    /// A data channel the offer must open, by its label (Mattermost's SFU sends no
    /// one's media until it is open).
    fn data_channel(&self) -> Option<&str> {
        None
    }
    /// Whether what arrives on that data channel goes to the app (Teams' is
    /// spoken by the app).
    fn forwards_data(&self) -> bool {
        false
    }
    /// That data channel's subprotocol.
    fn data_protocol(&self) -> &'static str {
        ""
    }
    /// Whether this provider takes this side's camera, or its screen: the
    /// engine sends only what it may. Remote videos are shown whatever this says.
    fn can_send(&self, _kind: VideoKind) -> bool {
        false
    }
    /// Whose and what a remote video track is, from its own ids, for a provider
    /// that names it there rather than in [`Event::Videos`].
    fn video_of(&self, _track: &str, _stream: &str) -> Option<(String, VideoKind)> {
        None
    }
    /// Whether the provider's offers carry this side's own sending sections
    /// (Jitsi): a local track then goes on the first unused one. Otherwise it
    /// gets a section of its own, never one the server opened for another's
    /// track.
    fn offers_local_sections(&self) -> bool {
        false
    }
    /// Whether this kind of local track goes on the first unused section (as
    /// [`CallSignaling::offers_local_sections`] says for every kind) rather than
    /// on one of its own: Teams sends the camera on the section that receives
    /// the other side's, a shared screen on a section of its own.
    fn reuses_section(&self, _kind: VideoKind) -> bool {
        self.offers_local_sections()
    }
    /// Whether an offer waits for the previous one's answer: the app carries
    /// this provider's signalling and answers one offer at a time (Teams).
    fn offers_in_turn(&self) -> bool {
        false
    }
    /// Whether this side's offers receive video: its video sections keep
    /// receiving, and an offer with none asks for one (Teams' camera section
    /// both sends and receives). Otherwise libwebrtc's legacy offer options
    /// leave receiving out of every video section this side offers.
    fn offers_to_receive_video(&self) -> bool {
        false
    }
    /// How many receive-only video sections this side's offers must carry, one
    /// per remote video the provider sends when asked on a section of its own
    /// (Chime). Sections added stay: an offer with more than this many leaves
    /// the rest unused.
    fn receive_videos(&self) -> usize {
        0
    }
    /// Whether the first offer carries this side's camera and screen sections,
    /// both sending and receiving, before either has a track: a capture
    /// starting or stopping then only swaps its track, with no new offer, the
    /// app telling the provider what is sent its own way (a Teams group call).
    fn video_up_front(&self) -> bool {
        false
    }
    /// Whether an offer or an answer leaves once each relay answered or failed,
    /// and soon in any case, for a provider that takes no candidate later and
    /// rings only once it has the offer (Teams).
    fn leaves_early(&self) -> bool {
        false
    }
    /// The relays this call's peer connection starts with, before the session's
    /// own [`Event::IceServers`] could say.
    fn ice_servers(&self) -> Vec<IceServer> {
        Vec::new()
    }
    /// The stream id a local video track carries; the microphone's by default.
    fn video_stream(&self, _kind: VideoKind) -> String {
        self.local_id().to_owned()
    }
    /// This side's camera or screen started or stopped: the engine already
    /// attached or detached the track. The adapter renegotiates as its provider
    /// does ([`Event::OfferWanted`] where the client offers, [`Event::Offer`]
    /// where it answers) and tells the call who sends what.
    fn set_video(&mut self, _video: LocalVideo) -> impl Future<Output = Result<(), Error>> + Send {
        async { Ok(()) }
    }
    /// Whether this side's screen goes as a session of its own, from
    /// [`CallSignaling::screen_session`], rather than on this one's peer
    /// connection.
    fn screen_apart(&self) -> bool {
        false
    }
    /// A session of its own for this side's screen (Chime's `#content`
    /// attendee), joining as it is made: a peer connection of its own sends the
    /// screen alone, what it receives unused, and it is left when the share
    /// stops. [`CallSignaling::set_video`] tells this session once it sends.
    fn screen_session(&self) -> Option<Self>
    where
        Self: Sized,
    {
        None
    }
}

/// An SDP with these gathered candidates in their media sections, for a
/// provider that takes no trickle: each goes at the end of the section whose
/// `a=mid` it names, the first section when it names none.
pub fn sdp_with_candidates(sdp: &str, candidates: &[Candidate]) -> String {
    let mut sections: Vec<Vec<&str>> = vec![Vec::new()];
    for line in sdp.lines() {
        if line.starts_with("m=") {
            sections.push(Vec::new());
        }
        sections.last_mut().expect("never empty").push(line);
    }
    let mut out = String::with_capacity(sdp.len());
    for (at, section) in sections.iter().enumerate() {
        for line in section {
            out.push_str(line);
            out.push_str("\r\n");
        }
        if at == 0 {
            continue;
        }
        let mid = section.iter().find_map(|l| l.strip_prefix("a=mid:"));
        for candidate in candidates {
            if mid == Some(candidate.mid.as_str()) || (candidate.mid.is_empty() && at == 1) {
                out.push_str("a=");
                out.push_str(&candidate.line);
                out.push_str("\r\n");
            }
        }
    }
    out
}

/// Random lowercase hex, for ids the protocols want unique.
pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    let _ = getrandom::fill(&mut buf);
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_land_in_the_section_they_name() {
        let sdp = "v=0\r\ns=-\r\nm=audio 9 X 111\r\na=mid:0\r\nm=video 9 X 96\r\na=mid:1\r\n";
        let candidates = [
            Candidate { mid: "0".into(), line: "candidate:1 1 udp 5 1.2.3.4 9 typ relay".into() },
            Candidate { mid: "1".into(), line: "candidate:2 1 udp 5 1.2.3.5 9 typ relay".into() },
        ];
        assert_eq!(
            sdp_with_candidates(sdp, &candidates),
            "v=0\r\ns=-\r\nm=audio 9 X 111\r\na=mid:0\r\na=candidate:1 1 udp 5 1.2.3.4 9 typ relay\r\n\
             m=video 9 X 96\r\na=mid:1\r\na=candidate:2 1 udp 5 1.2.3.5 9 typ relay\r\n"
        );
    }

    #[test]
    fn a_candidate_naming_no_section_goes_in_the_first() {
        let sdp = "v=0\r\nm=audio 9 X 111\r\na=mid:0\r\n";
        let got = sdp_with_candidates(sdp, &[Candidate { mid: String::new(), line: "candidate:1".into() }]);
        assert!(got.ends_with("a=mid:0\r\na=candidate:1\r\n"), "{got}");
    }
}
