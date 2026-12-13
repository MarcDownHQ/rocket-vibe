use super::{c_char, owned, text};
use rv_voice_mobile::{
    Denoiser,
    call::{Call, Command},
};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};

static CALLS: LazyLock<Mutex<HashMap<i64, Arc<Call>>>> = LazyLock::new(Mutex::default);
static NEXT: AtomicI64 = AtomicI64::new(1);

fn start(config: &Value) -> Option<Call> {
    let s = |k: &str| config[k].as_str();
    match s("kind")? {
        "jitsi" => Call::start(
            s("meeting")?,
            s("config")?,
            s("name")?,
            s("token").map(str::to_owned),
        ),
        "chime" => Call::start_chime(rv_call::chime::Config {
            signaling_url: s("url")?.into(),
            audio_host: s("audio")?.into(),
            attendee_id: s("attendee")?.into(),
            join_token: s("token")?.into(),
            origin: s("origin")?.into(),
        }),
        "mattermost" => Call::start_mattermost(
            rv_call::mattermost::Config {
                server: s("server")?.into(),
                token: s("token")?.into(),
                channel_id: s("channel")?.into(),
                user_id: s("user")?.into(),
                screen: config["screen"].as_bool()?,
                camera: config["camera"].as_bool()?,
            },
            s("ice")?,
        ),
        _ => None,
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rv_call_open(input: *const c_char) -> i64 {
    std::panic::catch_unwind(|| {
        let session = start(&serde_json::from_str(unsafe { text(input)? }).ok()?)?;
        let handle = NEXT.fetch_add(1, Ordering::Relaxed);
        CALLS.lock().ok()?.insert(handle, Arc::new(session));
        Some(handle)
    })
    .ok()
    .flatten()
    .unwrap_or(0)
}

fn lookup(id: i64) -> Option<Arc<Call>> {
    CALLS.lock().ok()?.get(&id).cloned()
}

#[unsafe(no_mangle)]
extern "C" fn rv_call_poll(id: i64) -> *mut c_char {
    owned(lookup(id).and_then(|c| c.next(Duration::from_millis(200))))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rv_call_command(
    id: i64,
    kind: *const c_char,
    a: *const c_char,
    b: *const c_char,
) {
    let Some(call) = lookup(id) else { return };
    let (Some(kind), Some(a), Some(b)) = (unsafe { text(kind) }, unsafe { text(a) }, unsafe {
        text(b)
    }) else {
        return;
    };
    call.send(match kind {
        "offer" => Command::Offer(a.into()),
        "answer" => Command::Answer(a.into()),
        "candidate" => Command::Candidate(rv_call::Candidate {
            mid: a.into(),
            line: b.into(),
        }),
        "muted" => Command::Muted(a == "1"),
        "video" => Command::Video(rv_call::LocalVideo {
            camera: a == "1",
            screen: b == "1",
        }),
        "remoteVideo" => Command::RemoteVideo {
            track: a.into(),
            stream: b.into(),
        },
        "share" => Command::Share(a == "1"),
        "shareOffer" => Command::ShareOffer(a.into()),
        "leave" => {
            if let Ok(mut calls) = CALLS.lock() {
                calls.remove(&id);
            }
            Command::Leave
        }
        _ => return,
    })
}

#[unsafe(no_mangle)]
extern "C" fn rv_noise_open() -> *mut Denoiser {
    Box::into_raw(Box::default())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rv_noise_apply(state: *mut Denoiser, pcm: *mut i16) -> f32 {
    // Swift owns one state for the lifetime of the processing delegate and
    // hands over exactly one writable 10 ms mono frame on the audio thread.
    unsafe { (*state).process(std::slice::from_raw_parts_mut(pcm, 480)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rv_noise_close(state: *mut Denoiser) {
    drop(unsafe { Box::from_raw(state) })
}
