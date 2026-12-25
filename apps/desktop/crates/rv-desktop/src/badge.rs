//! The unread count of every signed-in account, for the app's icon: the open
//! one's room list, the others' unread state from the background.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use rv_core::rooms::Badge;

thread_local! {
    static SHOWN: Cell<Option<Badge>> = const { Cell::new(None) };
    static OPEN: Cell<Badge> = const { Cell::new(Badge::None) };
    static OPEN_KEY: RefCell<Option<String>> = const { RefCell::new(None) };
    static ACCOUNTS: RefCell<HashMap<String, Badge>> = RefCell::default();
    /// Muted accounts (`rv_core::account_mute`): their count is held back.
    static MUTED: RefCell<std::collections::HashSet<String>> = RefCell::default();
}

/// The muted accounts now, the open one included.
pub fn set_muted(keys: std::collections::HashSet<String>) {
    MUTED.replace(keys);
}

/// The open account's badge, from its room list.
pub fn set(badge: Badge) {
    OPEN.set(badge);
}

/// Which account is open: its own badge comes from `set`.
pub fn set_open(key: Option<String>) {
    if OPEN_KEY.replace(key.clone()) != key {
        OPEN.set(Badge::None);
    }
}

/// An account's badge from the background, or None once it is gone.
pub fn set_account(key: &str, badge: Option<Badge>) {
    ACCOUNTS.with_borrow_mut(|accounts| match badge {
        Some(badge) => accounts.insert(key.to_owned(), badge),
        None => accounts.remove(key),
    });
}

/// The count to show and whether a dot stands for plain unread, once that changed.
pub fn changed() -> Option<(i64, bool)> {
    let open = OPEN_KEY.with_borrow(Clone::clone);
    let muted = MUTED.with_borrow(Clone::clone);
    let others = ACCOUNTS.with_borrow(|accounts| {
        accounts
            .iter()
            .filter(|(key, _)| open.as_deref() != Some(key.as_str()) && !muted.contains(key.as_str()))
            .map(|(_, b)| *b)
            .collect::<Vec<_>>()
    });
    let own = if open.as_ref().is_some_and(|key| muted.contains(key)) { Badge::None } else { OPEN.get() };
    let badge = Badge::merge(std::iter::once(own).chain(others));
    if SHOWN.replace(Some(badge)) == Some(badge) {
        return None;
    }
    Some(match badge {
        Badge::Count(n) => (n, false),
        Badge::Dot => (0, true),
        Badge::None => (0, false),
    })
}
