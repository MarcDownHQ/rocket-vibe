use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use futures_util::SinkExt;
use serde_json::{Value, json};
use tokio::sync::watch;

use super::{Page, RestError, connect, emit, next_event};

const CURSOR: &str = "rocket-vibe:cursor";

#[derive(Clone, Default)]
pub struct State {
    pub sequence: i64,
    pub cursors: BTreeMap<String, Cursor>,
}

#[derive(Clone)]
pub struct Cursor {
    pub name: String,
    pub offset: i32,
    pub seen: Instant,
}

pub struct Live {
    pub cursor: watch::Sender<Option<i32>>,
    pub updates: watch::Receiver<State>,
}

pub struct Peer {
    pub(crate) updates: watch::Sender<State>,
    cursor: watch::Receiver<Option<i32>>,
}

pub fn channel() -> (Live, Peer) {
    let (cursor, positions) = watch::channel(None);
    let (updates, state) = watch::channel(State::default());
    (Live { cursor, updates: state }, Peer { updates, cursor: positions })
}

fn signal(name: &str, offset: Option<i32>, number: u64, v2: bool) -> Value {
    let content = json!({"clientSignalSequenceNumber": number, "contents": {
        "type":CURSOR,"content":{"name":name,"offset":offset}
    }})
    .to_string();
    if v2 { json!([{"content":content}]) } else { json!([[content]]) }
}

fn receive(state: &mut State, message: &Value, me: &str) {
    let Some(id) = message["clientId"].as_str().filter(|id| *id != me && id.len() <= 256) else { return };
    let Some(content) = message["content"].as_str().filter(|s| s.len() <= 2048) else { return };
    let Ok(data) = serde_json::from_str::<Value>(content) else { return };
    if data["contents"]["type"] != CURSOR {
        return;
    }
    let cursor = &data["contents"]["content"];
    let Some(offset) = cursor["offset"].as_u64().and_then(|n| i32::try_from(n).ok()) else {
        state.cursors.remove(id);
        return;
    };
    let Some(name) = cursor["name"].as_str() else { return };
    if state.cursors.len() < 64 || state.cursors.contains_key(id) {
        state.cursors.insert(
            id.into(),
            Cursor { name: name.chars().filter(|c| !c.is_control()).take(64).collect(), offset, seen: Instant::now() },
        );
    }
}

impl Peer {
    fn event(&self, event: &[Value], client: &mut Option<String>, v2: &mut bool) {
        let Some(data) = event.get(1) else { return };
        let ops = match event[0].as_str() {
            Some("connect_document_success") => {
                *client = data["clientId"].as_str().map(str::to_owned);
                *v2 = data["supportedFeatures"]["submit_signals_v2"] == true;
                data["initialMessages"].as_array()
            }

            Some("op") => event.get(2).and_then(Value::as_array),
            Some("signal") => {
                let Some(id) = client.as_ref() else { return };
                let signals = if data.is_string() { event.get(2).unwrap_or(data) } else { data };
                self.updates.send_modify(|state| {
                    state.cursors.retain(|_, cursor| cursor.seen.elapsed() < Duration::from_secs(15));
                    for message in signals.as_array().map(Vec::as_slice).unwrap_or(std::slice::from_ref(signals)) {
                        receive(state, message, id);
                    }
                });
                None
            }
            _ => None,
        };
        if let Some(seq) = ops
            .into_iter()
            .flatten()
            .filter(|op| op["type"] == "op")
            .filter_map(|op| op["sequenceNumber"].as_i64())
            .max()
        {
            self.updates.send_modify(|state| state.sequence = state.sequence.max(seq));
        }
    }

    pub(crate) async fn follow(
        &mut self,
        http: &reqwest::Client,
        token: &str,
        push: &str,
        page: &Page,
        name: &str,
    ) -> Result<(), RestError> {
        let (mut ws, request) = connect(http, token, push, page).await?;
        let mut tick = tokio::time::interval(Duration::from_millis(200));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut client: Option<String> = None;
        let mut v2 = false;
        let mut number = 0;
        let mut last = None;
        let mut sent = Instant::now();
        let mut heard = Instant::now();
        loop {
            tokio::select! {
                _ = tick.tick() => {
                    if heard.elapsed()>Duration::from_secs(75) {
                        return Err(RestError::network("notes socket timeout".to_owned()))
                    }
                    let Some(id) = &client else {continue};
                    let offset = *self.cursor.borrow();
                    if offset != last || (offset.is_some() && sent.elapsed() >= Duration::from_secs(5)) {
                        number+=1;
                        let args = [Value::String(id.clone()), signal(name, offset, number, v2)];
                        ws.send(emit("submitSignal", &args)).await.map_err(|e| RestError::network(e.to_string()))?;
                        last=offset;
                        sent=Instant::now();
                    }
                }
                event = next_event(&mut ws,&request) => {
                    let event = event?;
                    heard=Instant::now();
                    if matches!(event.first().and_then(Value::as_str), Some("connect_document_error" | "disconnect_document" | "nack")) {
                        return Err(RestError::incomplete("notes stream disconnected"));
                    }
                    self.event(&event, &mut client, &mut v2);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_signals_are_transient_and_scoped_to_other_editors() {
        let mut state = State::default();
        for v2 in [false, true] {
            for position in [Some(5), Some(9), None] {
                let frame = signal("Zoé", position, 1, v2);
                let content = if v2 { &frame[0]["content"] } else { &frame[0][0] };
                let message = json!({"clientId":"remote","content":content});
                receive(&mut state, &message, "remote");
                assert!(state.cursors.is_empty());
                receive(&mut state, &message, "local");
                assert_eq!(state.cursors.get("remote").map(|c| c.offset), position);
                state.cursors.clear();
            }
        }
        assert_eq!(state.sequence, 0);
    }

    #[test]
    fn stream_ignores_its_join_and_tracks_the_highest_document_operation() {
        let (live, peer) = channel();
        let mut id = None;
        let mut v2 = false;
        peer.event(&[json!("connect_document_success"),json!({"clientId":"a","initialMessages":[{"sequenceNumber":8,"type":"join"}],"supportedFeatures":{"submit_signals_v2":true}})],&mut id,&mut v2);
        assert!(v2);
        assert_eq!(live.updates.borrow().sequence, 0);
        peer.event(
            &[json!("op"), json!("doc"), json!([{"type":"op","sequenceNumber":12},{"type":"op","sequenceNumber":10}])],
            &mut id,
            &mut v2,
        );
        assert_eq!(live.updates.borrow().sequence, 12);
        let cursor = signal("Zoé", Some(6), 1, true);
        peer.event(&[json!("signal"), json!([{"clientId":"b","content":cursor[0]["content"]}])], &mut id, &mut v2);
        assert_eq!(live.updates.borrow().cursors["b"].offset, 6);
        peer.event(
            &[json!("signal"), json!({"clientId":"b","content":signal("Zoé",None,2,true)[0]["content"]})],
            &mut id,
            &mut v2,
        );
        assert!(live.updates.borrow().cursors.is_empty());
    }
}
