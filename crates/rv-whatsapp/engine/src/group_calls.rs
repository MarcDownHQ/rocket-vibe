use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use wacore::time::Instant;

use wacore::types::group_call::{GROUP_CALL_MAX_REMOTE_PARTICIPANTS, GroupCallParticipant};
use whatsapp_rust::{
    Jid, async_channel,
    voip::{CallHandle, VideoFrame},
};

use crate::call_video::Down;
use crate::engine::Engine;
use crate::wire::{Call, Command, Frame, Person};

impl Engine {
    async fn group_targets(&self, group: &Jid) -> Option<Vec<Jid>> {
        let client = self.ready()?;
        let info = client.groups().routing_info(group).await.ok()?;
        let own = [client.lid()?.to_non_ad(), client.pn()?.to_non_ad()];
        let mut seen = HashSet::new();
        Some(
            info.participants
                .iter()
                .map(Jid::to_non_ad)
                .filter(|jid| !own.contains(jid) && seen.insert(jid.clone()))
                .collect(),
        )
    }

    pub(crate) async fn call_members(&self, cmd: Command) {
        let mut people = Vec::new();
        if let Some(group) =
            crate::content::valid_chat(&cmd.chat).filter(|_| crate::content::is_group(&cmd.chat))
            && let Some(targets) = self.group_targets(&group).await
        {
            for jid in targets {
                let id = jid.to_string();
                let canonical = self.canonical(&jid).await.to_string();
                let name = self.read_state(|p| p.name_of(&canonical, Some(&id)));
                people.push(Person { jid: id, name });
            }
            people.sort_by_cached_key(|person| person.name.to_lowercase());
        }
        self.emit(Frame::Found { id: cmd.id, people });
    }

    pub(crate) async fn selected_members(
        &self,
        group: &Jid,
        selected: &[String],
    ) -> Option<Vec<Jid>> {
        if !(1..=GROUP_CALL_MAX_REMOTE_PARTICIPANTS).contains(&selected.len()) {
            return None;
        }
        let targets = self.group_targets(group).await?;
        select(targets, selected)
    }
}

fn select(targets: Vec<Jid>, selected: &[String]) -> Option<Vec<Jid>> {
    let ids: HashSet<_> = selected.iter().map(String::as_str).collect();
    let chosen: Vec<_> = targets
        .into_iter()
        .filter(|jid| ids.contains(jid.to_string().as_str()))
        .collect();
    (chosen.len() == selected.len() && !chosen.is_empty()).then_some(chosen)
}

#[derive(Default)]
struct Roster {
    people: HashMap<Jid, String>,
    devices: HashMap<Jid, (Jid, Option<u32>)>,
}

impl Roster {
    fn add(&mut self, p: &GroupCallParticipant, id: String, own: &[Jid]) {
        let jid = p.jid.to_non_ad();
        if !p.is_connected()
            || own.contains(&jid)
            || p.pn
                .as_ref()
                .is_some_and(|pn| own.contains(&pn.to_non_ad()))
        {
            return;
        }
        self.people.insert(jid.clone(), id);
        for device in &p.devices {
            self.devices
                .insert(device.jid.clone(), (jid.clone(), device.pid));
        }
    }

    fn identify(&self, sender: &Jid, device: &Jid, pid: Option<u32>) -> Option<&str> {
        let (user, current) = self.devices.get(device)?;
        if *user != sender.to_non_ad() || (current.is_some() && pid != *current) {
            return None;
        }
        self.people.get(user).map(String::as_str)
    }
}

struct Stream {
    device: Jid,
    pid: Option<u32>,
    last: Instant,
}

pub(crate) async fn forward(
    engine: Arc<Engine>,
    handle: CallHandle,
    peer: async_channel::Receiver<VideoFrame>,
    down: async_channel::Sender<Down>,
) {
    let Some(client) = engine.client() else {
        return;
    };
    let own: Vec<_> = [client.lid(), client.pn()]
        .into_iter()
        .flatten()
        .map(|j| j.to_non_ad())
        .collect();
    let mut roster = Roster::default();
    let mut transaction = None;
    let mut streams = HashMap::<String, Stream>::new();
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    loop {
        tokio::select! {
            _ = tick.tick() => {
                let Some(state) = handle.group_state() else { return };
                let Some(update) = state.snapshot() else { continue };
                if transaction != Some(update.transaction_id) {
                    transaction = Some(update.transaction_id);
                    roster = Roster::default();
                    for participant in &update.participants {
                        let id = engine.canonical(&participant.jid).await.to_string();
                        roster.add(participant, id, &own);
                    }
                    let mut members: Vec<_> = roster.people.values().cloned().collect();
                    members.sort();
                    members.dedup();
                    engine.emit(Frame::Call { call: Call {
                        id: handle.call_id().to_owned(), from: String::new(),
                        group: update.group_jid.as_ref().map(ToString::to_string).unwrap_or_default(),
                        video: update.media == "video", state: "roster".into(),
                        members: Some(members),
                        audio: String::new(), reason: String::new(),
                    }});
                }
                let mut stopped = Vec::new();
                streams.retain(|id, stream| {
                    let live = stream.last.elapsed() < Duration::from_secs(3)
                        && roster.devices.get(&stream.device).is_some_and(|(user, pid)|
                            roster.people.get(user) == Some(id) && (pid.is_none() || *pid == stream.pid));
                    if !live { stopped.push(id.clone()); }
                    live
                });
                for id in stopped {
                    if down.send(Down::Stopped(id)).await.is_err() { return; }
                }
            }
            frame = peer.recv() => {
                let Ok(frame) = frame else { return };
                let (Some(sender), Some(device)) = (frame.sender, frame.device) else { continue };
                let Some(id) = roster.identify(&sender, &device, frame.pid) else { continue };
                if let Some(stream) = streams.get(id)
                    && (stream.device != device || stream.pid != frame.pid) {
                    if !frame.keyframe { continue; }
                    if down.send(Down::Stopped(id.to_owned())).await.is_err() { return; }
                }
                streams.insert(id.to_owned(), Stream { device, pid: frame.pid, last: Instant::now() });
                let _ = down.try_send(Down::Picture {
                    member: Some(id.to_owned()), keyframe: frame.keyframe, orientation: frame.orientation,
                    timestamp: frame.timestamp, data: frame.data,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wacore::types::group_call::GroupCallDevice;

    #[test]
    fn invite_only_the_confirmed_subset_and_never_fill_missing_slots() {
        let a = Jid::pn("111");
        let b = Jid::pn("222");
        let targets = vec![a.clone(), b.clone()];
        assert_eq!(select(targets.clone(), &[b.to_string()]), Some(vec![b]));
        assert!(select(targets.clone(), &[]).is_none());
        assert!(select(targets.clone(), &[a.to_string(), a.to_string()]).is_none());
        assert!(select(targets, &[a.to_string(), Jid::pn("333").to_string()]).is_none());
    }

    #[test]
    fn pictures_require_a_connected_remote_sender_and_the_current_device_and_pid() {
        let user: Jid = "222@lid".parse().unwrap();
        let device: Jid = "222:1@lid".parse().unwrap();
        let mut endpoint = GroupCallDevice::new(device.clone());
        endpoint.pid = Some(8);
        let mut participant = GroupCallParticipant::new(user.clone(), vec![endpoint]);
        let mut roster = Roster::default();
        roster.add(&participant, "bo".into(), &[]);
        assert!(roster.people.is_empty());
        participant.state = Some("connected".into());
        roster.add(&participant, "bo".into(), std::slice::from_ref(&user));
        assert!(roster.people.is_empty());
        roster.add(&participant, "bo".into(), &[]);
        assert_eq!(roster.identify(&user, &device, Some(8)), Some("bo"));
        assert_eq!(roster.identify(&user, &device, Some(9)), None);
        assert_eq!(roster.identify(&user, &user, Some(8)), None);
        assert_eq!(roster.identify(&Jid::pn("111"), &device, Some(8)), None);
    }
}
