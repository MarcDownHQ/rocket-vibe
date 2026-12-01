//! Pilot limits, shared across processes in PostgreSQL where persistence matters.
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex},
};

use crate::{
    App,
    auth::hash_token,
    error::{Error, Result},
};

pub const SNAPSHOT_BYTES: usize = 8 * 1024 * 1024;
pub const SNAPSHOT_PAGE_BYTES: usize = 1024 * 1024;
pub const SNAPSHOT_TOTAL_BYTES: usize = 64 * 1024 * 1024;
pub const SNAPSHOTS_PER_USER: i64 = 4;
pub const SNAPSHOTS_TOTAL: i64 = 16;
pub const BATCH_BYTES: usize = 1024 * 1024;
pub const CURSORS_PER_USER: i64 = 512;
pub const TICKETS_PER_SESSION: i64 = 4;
pub const SOCKETS_TOTAL: usize = 128;
pub const SOCKETS_PER_SESSION: usize = 4;
/// Half the 1000 rooms a paged snapshot or a read proof admits, so no account
/// can be pushed into a state where it can no longer sync.
pub const MEMBERSHIPS_PER_USER: i64 = 500;
pub const ROOMS_CREATED_PER_MINUTE: i32 = 10;
pub const MEMBERS_ADDED_PER_MINUTE: i32 = 30;

pub(crate) async fn message_action(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user: &str,
) -> Result<()> {
    let (attempts,retry):(i32,i64)=sqlx::query_as("INSERT INTO message_action_windows(user_id,attempts,expires_at) VALUES($1,1,clock_timestamp()+interval '60 seconds') ON CONFLICT(user_id) DO UPDATE SET attempts=CASE WHEN message_action_windows.expires_at<=clock_timestamp() THEN 1 ELSE message_action_windows.attempts+1 END,expires_at=CASE WHEN message_action_windows.expires_at<=clock_timestamp() THEN clock_timestamp()+interval '60 seconds' ELSE message_action_windows.expires_at END RETURNING attempts,GREATEST(1,ceil(extract(epoch from expires_at-clock_timestamp())))::bigint")
        .bind(user).fetch_one(&mut **tx).await?;
    if attempts > 30 {
        return Err(Error::throttled("message_action_limit", retry as u64));
    }
    Ok(())
}

/// A per-account window of `max` actions a minute. Rejected attempts roll back
/// with the caller's transaction, so they never extend the window.
pub(crate) async fn actor_window(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user: &str,
    kind: &str,
    max: i32,
    code: &'static str,
) -> Result<()> {
    let (attempts, retry): (i32, i64) = sqlx::query_as("INSERT INTO bot_windows(user_id,kind,attempts,expires_at) VALUES($1,$2,1,clock_timestamp()+interval '60 seconds') ON CONFLICT(user_id,kind) DO UPDATE SET attempts=CASE WHEN bot_windows.expires_at<=clock_timestamp() THEN 1 ELSE bot_windows.attempts+1 END,expires_at=CASE WHEN bot_windows.expires_at<=clock_timestamp() THEN clock_timestamp()+interval '60 seconds' ELSE bot_windows.expires_at END RETURNING attempts,GREATEST(1,ceil(extract(epoch from expires_at-clock_timestamp())))::bigint")
        .bind(user)
        .bind(kind)
        .fetch_one(&mut **tx)
        .await?;
    if attempts > max {
        return Err(Error::throttled(code, retry as u64));
    }
    Ok(())
}

/// Refuses one more room for `user` past [`MEMBERSHIPS_PER_USER`]. Holds the
/// account's membership lock until commit; lock several accounts in id order.
pub(crate) async fn room_slot(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user: &str,
    actor: &str,
) -> Result<()> {
    if !room_available(tx, user).await? {
        return Err(Error::new(
            axum::http::StatusCode::CONFLICT,
            if user == actor {
                "membership_limit"
            } else {
                "member_membership_limit"
            },
        ));
    }
    Ok(())
}

/// Whether `user` may join one more room, holding the account's membership
/// lock until commit like [`room_slot`].
pub(crate) async fn room_available(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user: &str,
) -> sqlx::Result<bool> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('rv-memberships:'||$1,0))")
        .bind(user)
        .execute(&mut **tx)
        .await?;
    let rooms: i64 = sqlx::query_scalar("SELECT count(*) FROM members WHERE user_id=$1")
        .bind(user)
        .fetch_one(&mut **tx)
        .await?;
    Ok(rooms < MEMBERSHIPS_PER_USER)
}

/// A rejected reservation is rolled back, so it neither extends the window nor
/// locks out unrelated accounts. No key is shared by every client: one address
/// (an IPv6 /64) can only exhaust its own and the names it tries, and the
/// password-hashing semaphore bounds the CPU the admitted attempts cost.
pub async fn login_attempt(app: &App, username: &str, peer: Option<IpAddr>) -> Result<()> {
    auth_attempt(app, username, peer, None).await
}

pub async fn invitation_attempt(
    app: &App,
    username: &str,
    peer: Option<IpAddr>,
    token: &str,
) -> Result<()> {
    auth_attempt(app, username, peer, Some(("invite", token))).await
}

pub async fn recovery_attempt(
    app: &App,
    username: &str,
    peer: Option<IpAddr>,
    token: &str,
) -> Result<()> {
    auth_attempt(app, username, peer, Some(("recovery", token))).await
}

pub(crate) async fn auth_attempt(
    app: &App,
    username: &str,
    peer: Option<IpAddr>,
    invitation: Option<(&str, &str)>,
) -> Result<()> {
    let mut tx = app.pool.begin().await?;
    let mut keys = vec![(format!("user:{}", hash_token(username)), 10)];
    if let Some(peer) = peer {
        keys.push((
            format!(
                "ip:{}",
                hash_token(&crate::client_address::limit_subject(peer))
            ),
            30,
        ));
    }
    if let Some((kind, token)) = invitation {
        keys.push((format!("{kind}:{}", hash_token(token)), 10));
    }
    for (key, maximum) in keys {
        let (attempts, retry): (i32, i64) = sqlx::query_as(
            "INSERT INTO login_windows(key,attempts,expires_at) VALUES($1,1,now()+interval '60 seconds') \
             ON CONFLICT(key) DO UPDATE SET \
               attempts=CASE WHEN login_windows.expires_at<=now() THEN 1 ELSE login_windows.attempts+1 END, \
               expires_at=CASE WHEN login_windows.expires_at<=now() THEN now()+interval '60 seconds' ELSE login_windows.expires_at END \
             RETURNING attempts, greatest(1,ceil(extract(epoch FROM expires_at-now())))::bigint",
        ).bind(key).fetch_one(&mut *tx).await?;
        if attempts > maximum {
            return Err(Error::throttled("auth_rate_limited", retry as u64));
        }
    }
    // Cleaning on admission prevents an idle janitor or a busy CLI from allowing
    // arbitrary keys to accumulate. Rows another admission holds are skipped, so
    // two cleanups never wait on each other's windows.
    sqlx::query("DELETE FROM login_windows WHERE key IN (SELECT key FROM login_windows WHERE expires_at<=now() LIMIT 1000 FOR UPDATE SKIP LOCKED)")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Default)]
pub struct SocketSlots(Mutex<HashMap<String, usize>>);

impl SocketSlots {
    fn available(slots: &HashMap<String, usize>, session: &str) -> Result<()> {
        if slots.values().sum::<usize>() >= SOCKETS_TOTAL
            || slots.get(session).copied().unwrap_or_default() >= SOCKETS_PER_SESSION
        {
            return Err(Error::throttled("socket_limit", 5));
        }
        Ok(())
    }

    /// Report a full socket budget on the authenticated ticket endpoint so
    /// browser / mobile WebSocket APIs can receive and honor Retry-After.
    pub fn check(&self, session: &str) -> Result<()> {
        Self::available(&self.0.lock().expect("socket slots lock"), session)
    }

    pub fn acquire(self: &Arc<Self>, session: &str) -> Result<SocketSlot> {
        let mut slots = self.0.lock().expect("socket slots lock");
        Self::available(&slots, session)?;
        *slots.entry(session.to_owned()).or_default() += 1;
        Ok(SocketSlot {
            slots: self.clone(),
            session: session.to_owned(),
        })
    }
}

/// Owned by the upgrade future, then the stream; cancellation also releases it.
pub struct SocketSlot {
    slots: Arc<SocketSlots>,
    session: String,
}

impl Drop for SocketSlot {
    fn drop(&mut self) {
        let mut slots = self.slots.0.lock().expect("socket slots lock");
        let count = slots.get_mut(&self.session).expect("reserved socket slot");
        *count -= 1;
        if *count == 0 {
            slots.remove(&self.session);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_reservations_are_bounded_and_released() {
        let slots = Arc::new(SocketSlots::default());
        let mut guards = Vec::new();
        for _ in 0..SOCKETS_PER_SESSION {
            guards.push(slots.acquire("same").unwrap());
        }
        assert!(slots.acquire("same").is_err());
        guards.pop();
        guards.push(slots.acquire("same").unwrap());
        for n in guards.len()..SOCKETS_TOTAL {
            guards.push(slots.acquire(&format!("{n}")).unwrap());
        }
        assert!(slots.acquire("different").is_err());
        drop(guards);
        assert!(slots.0.lock().unwrap().is_empty());
        assert!(slots.acquire("different").is_ok());
    }

    async fn account(app: &App, name: &str) -> crate::auth::Account {
        crate::auth::create_user(app, name, "limits-test-password".into(), false)
            .await
            .unwrap();
        let session = crate::auth::login(app, name.into(), "limits-test-password".into())
            .await
            .unwrap();
        crate::auth::authenticate(app, &hash_token(&session.token))
            .await
            .unwrap()
    }

    fn room(name: &str, private: bool) -> rv_protocol::CreateRoom {
        rv_protocol::CreateRoom {
            operation_id: None,
            name: name.into(),
            private,
            voice: false,
        }
    }

    async fn reopen_windows(app: &App) {
        sqlx::query("UPDATE bot_windows SET expires_at=clock_timestamp()-interval '1 second'")
            .execute(&app.pool)
            .await
            .unwrap();
    }

    #[sqlx::test]
    async fn room_creation_and_member_additions_are_rate_limited_per_actor(pool: sqlx::PgPool) {
        let app = App::from_pool(pool).await.unwrap();
        let owner = account(&app, "owner").await;
        let other = account(&app, "other").await;
        let mut rooms = vec![];
        for n in 0..ROOMS_CREATED_PER_MINUTE {
            rooms.push(
                crate::store::create_room(&app, &owner, room(&format!("r{n}"), false))
                    .await
                    .unwrap(),
            );
        }
        let refused = crate::store::create_room(&app, &owner, room("over", false))
            .await
            .unwrap_err();
        assert_eq!(refused.code, "room_rate_limited");
        assert_eq!(
            crate::store::direct(&app, &owner, &other.id)
                .await
                .unwrap_err()
                .code,
            "room_rate_limited"
        );
        crate::store::create_room(&app, &other, room("theirs", false))
            .await
            .unwrap();
        reopen_windows(&app).await;
        crate::store::create_room(&app, &owner, room("again", false))
            .await
            .unwrap();
        let target = &rooms[0].id;
        let mut people = vec![];
        for n in 0..=MEMBERS_ADDED_PER_MINUTE {
            people.push(
                crate::auth::create_user(
                    &app,
                    &format!("member{n}"),
                    "limits-test-password".into(),
                    false,
                )
                .await
                .unwrap(),
            );
        }
        for person in &people[..MEMBERS_ADDED_PER_MINUTE as usize] {
            crate::store::membership(&app, &owner, target, &person.id, false)
                .await
                .unwrap();
        }
        crate::store::membership(&app, &owner, target, &people[0].id, false)
            .await
            .unwrap();
        let last = &people[MEMBERS_ADDED_PER_MINUTE as usize];
        assert_eq!(
            crate::store::membership(&app, &owner, target, &last.id, false)
                .await
                .unwrap_err()
                .code,
            "member_rate_limited"
        );
        let session =
            crate::auth::login(&app, last.username.clone(), "limits-test-password".into())
                .await
                .unwrap();
        let last = crate::auth::authenticate(&app, &hash_token(&session.token))
            .await
            .unwrap();
        crate::store::join_public(&app, &last, target)
            .await
            .unwrap();
    }

    #[sqlx::test]
    async fn no_account_is_joined_or_added_past_its_room_cap(pool: sqlx::PgPool) {
        let app = App::from_pool(pool).await.unwrap();
        let owner = account(&app, "owner").await;
        let full = account(&app, "full").await;
        let open = crate::store::create_room(&app, &owner, room("open", false))
            .await
            .unwrap();
        let private = crate::store::create_room(&app, &owner, room("private", true))
            .await
            .unwrap();
        sqlx::query("INSERT INTO rooms(id,name,kind) SELECT 'seed-'||n,'Seed','public' FROM generate_series(1,$1) n")
            .bind(MEMBERSHIPS_PER_USER)
            .execute(&app.pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO members(room_id,user_id,role) SELECT 'seed-'||n,$1,'member' FROM generate_series(1,$2) n")
            .bind(&full.id)
            .bind(MEMBERSHIPS_PER_USER)
            .execute(&app.pool)
            .await
            .unwrap();
        let code = |e: crate::error::Error| e.code;
        assert_eq!(
            code(
                crate::store::create_room(&app, &full, room("mine", false))
                    .await
                    .unwrap_err()
            ),
            "membership_limit"
        );
        assert_eq!(
            code(
                crate::store::join_public(&app, &full, &open.id)
                    .await
                    .unwrap_err()
            ),
            "membership_limit"
        );
        assert_eq!(
            code(
                crate::store::membership(&app, &owner, &private.id, &full.id, false)
                    .await
                    .unwrap_err()
            ),
            "member_membership_limit"
        );
        assert_eq!(
            code(
                crate::store::direct(&app, &owner, &full.id)
                    .await
                    .unwrap_err()
            ),
            "member_membership_limit"
        );
        assert_eq!(
            code(
                crate::store::direct(&app, &full, &owner.id)
                    .await
                    .unwrap_err()
            ),
            "membership_limit"
        );
        crate::store::join_public(&app, &full, "seed-1")
            .await
            .unwrap();
        sqlx::query("DELETE FROM members WHERE room_id='seed-1'")
            .execute(&app.pool)
            .await
            .unwrap();
        crate::store::join_public(&app, &full, &open.id)
            .await
            .unwrap();
        let rooms: i64 = sqlx::query_scalar("SELECT count(*) FROM members WHERE user_id=$1")
            .bind(&full.id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
        assert_eq!(rooms, MEMBERSHIPS_PER_USER);
    }
    async fn fill(app: &App, user: &str, rooms: i64) {
        sqlx::query("INSERT INTO rooms(id,name,kind) SELECT 'seed-'||n,'Seed','public' FROM generate_series(1,$1) n ON CONFLICT DO NOTHING")
            .bind(rooms)
            .execute(&app.pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO members(room_id,user_id,role) SELECT 'seed-'||n,$1,'member' FROM generate_series(1,$2) n")
            .bind(user)
            .bind(rooms)
            .execute(&app.pool)
            .await
            .unwrap();
    }

    #[sqlx::test]
    async fn operator_commands_respect_the_room_cap(pool: sqlx::PgPool) {
        use crate::operator::{Command, apply};
        let app = App::from_pool(pool).await.unwrap();
        let owner = account(&app, "owner").await;
        let full = account(&app, "full").await;
        fill(&app, &full.id, MEMBERSHIPS_PER_USER).await;
        let create = |owner: &str, name: &str| Command::CreateRoom {
            owner: owner.into(),
            name: name.into(),
            private: true,
            voice: false,
        };
        assert_eq!(
            apply(&app, &crate::auth::random_token(), create(&full.id, "mine"))
                .await
                .unwrap_err()
                .code,
            "member_membership_limit"
        );
        let room = apply(
            &app,
            &crate::auth::random_token(),
            create(&owner.id, "theirs"),
        )
        .await
        .unwrap();
        let member = |expected: &str, role: &str| Command::Member {
            room: room.subject_id.clone(),
            user: full.id.clone(),
            expected: expected.into(),
            role: Some(role.into()),
        };
        assert_eq!(
            apply(
                &app,
                &crate::auth::random_token(),
                member(&room.applied_revision, "member")
            )
            .await
            .unwrap_err()
            .code,
            "member_membership_limit"
        );
        sqlx::query("DELETE FROM members WHERE room_id='seed-1'")
            .execute(&app.pool)
            .await
            .unwrap();
        let added = apply(
            &app,
            &crate::auth::random_token(),
            member(&room.applied_revision, "member"),
        )
        .await
        .unwrap();
        apply(
            &app,
            &crate::auth::random_token(),
            member(&added.applied_revision, "moderator"),
        )
        .await
        .unwrap();
        let rooms: i64 = sqlx::query_scalar("SELECT count(*) FROM members WHERE user_id=$1")
            .bind(&full.id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
        assert_eq!(rooms, MEMBERSHIPS_PER_USER);
        let mut tx = app.pool.begin().await.unwrap();
        assert!(!room_available(&mut tx, &full.id).await.unwrap());
        assert!(room_available(&mut tx, &owner.id).await.unwrap());
    }
}
