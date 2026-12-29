//! Vibez photos: by file id for a person, `room:<rid>:<revision>` for a room.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::*;
use rv_core::native::NativeSession;

use crate::media;

#[derive(Default)]
struct Photos {
    known: HashMap<String, (Option<Arc<RenderImage>>, Instant)>,
    waiting: HashMap<String, HashSet<EntityId>>,
}

impl Global for Photos {}

fn room(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix("room:")?.split_once(':')
}

fn current(session: &NativeSession, id: &str) -> bool {
    match room(id) {
        Some((rid, revision)) => session.room_avatar_current(rid, revision),
        None => session.avatar_current(id).unwrap_or(false),
    }
}

pub fn image(session: &Arc<NativeSession>, id: &str, window: &Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    let key = format!("{}:{}:{id}", session.info.base_url, session.info.user_id);
    let photos = cx.default_global::<Photos>();
    if let Some((photo, checked)) = photos.known.get_mut(&key) {
        if checked.elapsed().as_millis() > 500 {
            *checked = Instant::now();
            if !current(session, id) {
                photos.known.remove(&key);
                return None;
            }
        }
        return photo.clone();
    }
    let first = !photos.waiting.contains_key(&key);
    photos.waiting.entry(key.clone()).or_default().insert(window.current_view());
    if !first {
        return None;
    }
    let (session, id) = (session.clone(), id.to_owned());
    cx.spawn(async move |cx| {
        let (reader, asked) = (session.clone(), id.clone());
        let photo = rv_desktop::on_tokio(async move {
            let bytes = match room(&asked) {
                Some((rid, revision)) => reader.room_avatar(rid, revision).await,
                None => reader.profile_avatar(&asked).await,
            };
            let bytes = bytes.ok()?;
            tokio::task::spawn_blocking(move || media::decode(&bytes, 512)).await.ok().flatten()
        })
        .await;
        cx.update(|cx| {
            let photo = photo.filter(|_| current(&session, &id));
            let photos = cx.default_global::<Photos>();
            photos.known.insert(key.clone(), (photo, Instant::now()));
            for view in photos.waiting.remove(&key).unwrap_or_default() {
                cx.notify(view);
            }
        });
    })
    .detach();
    None
}
