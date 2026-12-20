use std::sync::{Arc, Mutex};

use whatsapp_rust::WAPatchName;
use whatsapp_rust::types::events::Event;
use whatsapp_rust::waproto::whatsapp::sync_action_value::{
    FavoritesAction, favorites_action::Favorite,
};

use crate::content::valid_chat;
use crate::engine::Engine;
use crate::wire::{Command, Frame};

#[derive(Default)]
pub(crate) struct Favorites {
    list: Mutex<Option<Arc<FavoritesAction>>>,
    editing: tokio::sync::Mutex<()>,
}

impl Favorites {
    pub fn observe(&self, event: &Event) {
        let list = match event {
            Event::FavoritesUpdate(update) => Some((*update.action).clone()),
            Event::Disconnected(_) | Event::LoggedOut(_) | Event::StreamReplaced(_) => None,
            Event::AppStateSyncFailed(failure)
                if failure
                    .fatal
                    .iter()
                    .chain(&failure.retryable)
                    .chain(&failure.skipped)
                    .any(|name| name == WAPatchName::RegularHigh.as_str()) =>
            {
                None
            }
            _ => return,
        };
        self.replace(list);
    }

    fn replace(&self, list: Option<FavoritesAction>) {
        *self.list.lock().expect("favorites") = list
            .filter(|list| {
                list.favorites
                    .iter()
                    .all(|f| f.id.as_deref().and_then(valid_chat).is_some())
            })
            .map(Arc::new);
    }

    fn snapshot(&self) -> Option<Arc<FavoritesAction>> {
        self.list.lock().expect("favorites").clone()
    }

    fn current(&self, base: &Arc<FavoritesAction>) -> bool {
        self.snapshot().is_some_and(|now| Arc::ptr_eq(&now, base))
    }
}

fn edit(list: &mut FavoritesAction, chat: &str, alternate: Option<&str>, present: bool) -> bool {
    let matches = |f: &Favorite| {
        f.id.as_deref()
            .is_some_and(|id| id == chat || Some(id) == alternate)
    };
    if list.favorites.iter().any(matches) == present {
        return false;
    }
    if present {
        let mut favorite = Favorite::default();
        favorite.id = Some(chat.to_owned());
        list.favorites.push(favorite);
    } else {
        list.favorites.retain(|f| !matches(f));
    }
    true
}

impl Engine {
    pub(crate) async fn refresh_favorites(&self) {
        if self.favorites.snapshot().is_none()
            && let Some(client) = self.client()
        {
            let _ = client
                .resync_app_state_collection(WAPatchName::RegularHigh)
                .await;
        }
        self.emit(self.favorites_frame().await);
    }

    pub(crate) async fn favorites_frame(&self) -> Frame {
        while let Some(list) = self.favorites.snapshot() {
            let mut chats = Vec::with_capacity(list.favorites.len());
            for entry in &list.favorites {
                if let Some(chat) = entry.id.as_deref().and_then(valid_chat) {
                    chats.push(self.canonical(&chat).await.to_string());
                }
            }
            if self.favorites.current(&list) {
                self.with_state(|p| p.favorites.clone_from(&chats));
                return Frame::Favorites {
                    chats,
                    editable: self.client().is_some_and(|c| c.is_logged_in()),
                };
            }
        }
        Frame::Favorites {
            chats: self.read_state(|p| p.favorites.clone()),
            editable: false,
        }
    }

    pub(crate) async fn favorite(&self, cmd: Command) {
        let _guard = self.favorites.editing.lock().await;
        let ok = self.change_favorite(&cmd).await.is_some();
        self.emit(self.favorites_frame().await);
        self.emit(Frame::FavoriteResult { id: cmd.id, ok });
    }

    async fn change_favorite(&self, cmd: &Command) -> Option<()> {
        let client = self.client().filter(|c| c.is_logged_in())?;
        let base = self.favorites.snapshot()?;
        let chat = self.canonical(&valid_chat(&cmd.chat)?).await.to_string();
        let other = self.alternate(&chat).await;
        let mut next = (*base).clone();
        if !edit(&mut next, &chat, other.as_deref(), cmd.present?) {
            return self.favorites.current(&base).then_some(());
        }
        client
            .set_favorites_if(next.clone(), &|| self.favorites.current(&base))
            .await
            .ok()?;
        let mut list = self.favorites.list.lock().expect("favorites");
        if list
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &base))
        {
            *list = Some(Arc::new(next));
        }
        Some(())
    }
}
