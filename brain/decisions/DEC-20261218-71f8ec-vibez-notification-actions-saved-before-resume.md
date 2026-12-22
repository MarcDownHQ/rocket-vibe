# DEC-20261218-71f8ec A Vibez notification's click or reply is saved before its account resumes

**Kind** Rule

**Status** active

**Who** unknown, implemented by the implementing agent in 74c787e1a and 43ec7eaa8.

**When** 2026-10-03

**What** On the desktop a Vibez notification is created from the same SQLite transaction and cursor as the message projection, carries a stable OS key (account scope and room, no bearer), and the latest explicit click or a typed reply is written durably before the account resumes or any HTTP call runs; a reservation fences slow keyring callbacks and an acknowledgement never removes a newer click.

**Why** A notification acted on while the app is cold must not be lost to a slow keychain or a failing resume, must not be raised twice when catch-up replays a message, and must not put a token into the OS notification store.

**Where** `apps/desktop/crates/rv-core/src/native/notifications.rs#save_notification_reply` `apps/desktop/crates/rv-core/src/native/notifications.rs#notification_key` `apps/desktop/crates/rv-core/src/native/notification_navigation.rs#NavigationQueue` `apps/desktop/crates/rv-core/src/native/store/notifications.rs#remember_notification`

**Tests** `apps/desktop/crates/rv-core/tests/native_notifications.rs`

**Evidence** 74c787e1a (native notifications, 2026-10-03), 43ec7eaa8 (persisted offline notification navigation, 2026-10-03). Do not disturb is recorded separately ("Do not disturb silences, it does not defer"). Who asked for the durability is not recorded.

**Revisit** When the OS notification APIs used by GTK and SwiftUI can carry a durable action payload themselves, drop the local queue.
