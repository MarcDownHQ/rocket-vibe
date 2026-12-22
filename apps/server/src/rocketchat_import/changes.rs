//! What a later pass brings over beside new messages: edits, pins, reactions,
//! stars, followers, deletions and reads made on Rocket.Chat since the last
//! one, published to connected clients like any change. What people did on
//! Vibez meanwhile stands.

use std::collections::{BTreeSet, HashSet};

use chrono::{DateTime, Duration, Utc};
use mongodb::bson::{self, Document, doc};
use sqlx::{Postgres, Transaction, types::Json};

use super::messages::described_files;
use super::source::{flag, id, json, text, time};
use super::text::message_id;
use super::{Import, ImportResult};
use crate::store::{self, MESSAGE_SELECT, MessageRow};
use rv_protocol::Change;

/// Read again at the next pass, for documents dated before they were visible.
const OVERLAP: Duration = Duration::minutes(5);

/// One reading of a room.
pub(super) struct Pass {
    /// An earlier pass read the room to its end.
    pub later: bool,
    /// Rocket.Chat changes older than this are already here.
    pub since: DateTime<Utc>,
    started: DateTime<Utc>,
}

impl Pass {
    pub fn since_bson(&self) -> bson::DateTime {
        bson::DateTime::from_millis(self.since.timestamp_millis())
    }

    #[cfg(test)]
    pub fn first(since: DateTime<Utc>) -> Self {
        Pass {
            later: false,
            ..Self::later(since)
        }
    }

    #[cfg(test)]
    pub fn later(since: DateTime<Utc>) -> Self {
        Pass {
            later: true,
            since,
            started: since,
        }
    }
}

impl Import<'_> {
    pub(super) async fn pass(&self, rc_room: &str) -> ImportResult<Pass> {
        let started = self.source.now().await?;
        let last: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT changed_since FROM rc_import_passes WHERE rc_room_id=$1")
                .bind(rc_room)
                .fetch_optional(&self.app.pool)
                .await?;
        if let Some(since) = last {
            return Ok(Pass {
                later: true,
                since,
                started,
            });
        }
        // Stopped halfway, or read by a version that kept no date: what is
        // here dates from the room's creation at the earliest.
        let created: DateTime<Utc> = sqlx::query_scalar(
            "SELECT imported_at FROM rc_import_ids WHERE kind='room' AND rc_id=$1",
        )
        .bind(rc_room)
        .fetch_one(&self.app.pool)
        .await?;
        Ok(Pass {
            later: false,
            since: created - OVERLAP,
            started,
        })
    }

    pub(super) async fn finish(&self, rc_room: &str, pass: &Pass) -> ImportResult<()> {
        sqlx::query("INSERT INTO rc_import_passes(rc_room_id,changed_since) VALUES($1,$2) ON CONFLICT(rc_room_id) DO UPDATE SET changed_since=excluded.changed_since")
            .bind(rc_room)
            .bind(pass.started - OVERLAP)
            .execute(&self.app.pool)
            .await?;
        Ok(())
    }

    /// Brings an imported message up to what Rocket.Chat now holds.
    pub(super) async fn update(
        &mut self,
        room: &str,
        message: &str,
        doc: &Document,
        pass: &Pass,
    ) -> ImportResult<()> {
        // Rocket.Chat's trace of a deletion, when it is set to keep one.
        if text(doc, "t") == Some("rm") {
            return self.delete(room, message).await;
        }
        let mut tx = self.app.pool.begin().await?;
        let Some(row) = locked(&mut tx, room, message).await? else {
            return Ok(());
        };
        let mut changed = false;
        let mut mentions_removed = false;
        let edited = time(doc, "editedAt");
        if edited > row.edited_at {
            let encrypted = text(doc, "t") == Some("e2e");
            let described = described_files(doc);
            let ids: Vec<String> = described.into_iter().filter_map(id).collect();
            let files: HashSet<&str> = ids.iter().map(String::as_str).collect();
            let (body, quotes) = self.content(&mut tx, doc, encrypted, &files).await?;
            if !body.trim().is_empty() || !quotes.is_empty() || !row.files.0.is_empty() {
                mentions_removed = crate::mentions::retain(&mut tx, message, Some(&body))
                    .await
                    .map_err(|e| e.code)?;
                crate::message_actions::invalidate_views(&mut tx, room)
                    .await
                    .map_err(|e| e.code)?;
                sqlx::query(
                    "UPDATE messages SET text=$2,quote_references=$3,edited_at=$4 WHERE id=$1",
                )
                .bind(message)
                .bind(&body)
                .bind(Json(&quotes))
                .bind(edited)
                .execute(&mut *tx)
                .await?;
                if encrypted {
                    sqlx::query(
                        "UPDATE rc_import_encrypted_messages SET payload=$2 WHERE message_id=$1",
                    )
                    .bind(message)
                    .bind(json(doc))
                    .execute(&mut *tx)
                    .await?;
                }
                changed = true;
            }
        }
        // Rocket.Chat dates an unpin in `pinnedAt` too.
        let pinned = flag(doc, "pinned");
        if pinned != row.pinned && time(doc, "pinnedAt").is_some_and(|at| at >= pass.since) {
            sqlx::query("UPDATE messages SET pinned=$2 WHERE id=$1")
                .bind(message)
                .bind(pinned)
                .execute(&mut *tx)
                .await?;
            changed = true;
        }
        changed |= self.reactions(&mut tx, message, doc).await? > 0;
        changed |= self
            .stars_and_followers(&mut tx, room, message, doc, row.revision)
            .await?
            > 0;
        if !changed {
            return Ok(());
        }
        store::republish(&mut tx, room, message)
            .await
            .map_err(|e| e.code)?;
        if mentions_removed {
            crate::room_reads::message_changed(&mut tx, room)
                .await
                .map_err(|e| e.code)?;
        }
        tx.commit().await?;
        self.report.add("messages_updated");
        Ok(())
    }

    /// Deletes the imported messages Rocket.Chat moved to its trash since.
    pub(super) async fn deletions(
        &mut self,
        rc_room: &str,
        room: &str,
        pass: &Pass,
    ) -> ImportResult<()> {
        let deleted = self
            .source
            .all(
                "rocketchat__trash",
                doc! {
                    "__collection__": "message",
                    "rid": rc_room,
                    "_deletedAt": {"$gte": pass.since_bson()},
                },
                doc! {},
            )
            .await?;
        for rc in deleted.iter().filter_map(id) {
            self.delete(room, &message_id(&rc)).await?;
        }
        Ok(())
    }

    pub(super) async fn delete(&mut self, room: &str, message: &str) -> ImportResult<()> {
        let mut tx = self.app.pool.begin().await?;
        let Some(row) = locked(&mut tx, room, message).await? else {
            return Ok(());
        };
        sqlx::query("DELETE FROM rc_import_encrypted_messages WHERE message_id=$1")
            .bind(message)
            .execute(&mut *tx)
            .await?;
        crate::message_actions::write(&mut tx, room, message, &row, None, &[])
            .await
            .map_err(|e| e.code)?;
        tx.commit().await?;
        self.report.add("messages_deleted");
        Ok(())
    }

    /// Marks read what the person read on Rocket.Chat, stopping before the
    /// first message they have read on neither side.
    pub(super) async fn read_since(
        &self,
        room: &str,
        user: &str,
        until: DateTime<Utc>,
    ) -> ImportResult<()> {
        let mut tx = self.app.pool.begin().await?;
        crate::room_reads::lock_room(&mut tx, room)
            .await
            .map_err(|e| e.code)?;
        let target: Option<i64> = sqlx::query_scalar(
            "WITH ahead AS (SELECT m.position,(m.id LIKE 'rc-%' AND m.created_at<=$3) AS read,m.author_id<>$2 AS foreign_author FROM messages m JOIN room_read_states s ON s.room_id=m.room_id AND s.user_id=$2 WHERE m.room_id=$1 AND NOT m.deleted AND m.position>LEAST(s.root_position,s.reply_position)) SELECT max(position) FROM ahead WHERE read AND position<COALESCE((SELECT min(position) FROM ahead WHERE foreign_author AND NOT read),9223372036854775807)",
        )
        .bind(room)
        .bind(user)
        .bind(until)
        .fetch_one(&mut *tx)
        .await?;
        let Some(target) = target else { return Ok(()) };
        let moved = sqlx::query("UPDATE room_read_states SET root_position=GREATEST(root_position,$3),reply_position=GREATEST(reply_position,$3) WHERE room_id=$1 AND user_id=$2 AND LEAST(root_position,reply_position)<$3")
            .bind(room)
            .bind(user)
            .bind(target)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if moved > 0 {
            let revision = store::next_position(&mut tx).await.map_err(|e| e.code)?;
            sqlx::query("UPDATE room_read_states SET revision=$3 WHERE room_id=$1 AND user_id=$2")
                .bind(room)
                .bind(user)
                .bind(revision)
                .execute(&mut *tx)
                .await?;
            crate::room_reads::publish(&mut tx, room, Some(user), revision)
                .await
                .map_err(|e| e.code)?;
        }
        tx.commit().await?;
        Ok(())
    }
}

/// The message, locked after its room as every writer does; `None` when it did
/// not come over, sits elsewhere or is deleted.
async fn locked(
    tx: &mut Transaction<'_, Postgres>,
    room: &str,
    message: &str,
) -> ImportResult<Option<MessageRow>> {
    crate::room_reads::lock_room(tx, room)
        .await
        .map_err(|e| e.code)?;
    Ok(sqlx::query_as::<_, MessageRow>(&format!(
        "{MESSAGE_SELECT} WHERE m.id=$1 AND m.room_id=$2 AND NOT m.deleted FOR UPDATE OF m"
    ))
    .bind(message)
    .bind(room)
    .fetch_optional(&mut **tx)
    .await?)
}

/// Tells connected clients about new messages, as a send would.
pub(super) async fn publish(
    tx: &mut Transaction<'_, Postgres>,
    room: &str,
    messages: &[String],
) -> ImportResult<()> {
    let mut roots = BTreeSet::new();
    for message in messages {
        let row = sqlx::query_as::<_, MessageRow>(&format!("{MESSAGE_SELECT} WHERE m.id=$1"))
            .bind(message)
            .fetch_one(&mut **tx)
            .await?;
        roots.extend(row.reply_to.clone());
        store::event(
            tx,
            row.position,
            room,
            None,
            Change::MessageUpsert(row.wire()),
        )
        .await
        .map_err(|e| e.code)?;
    }
    for root in roots {
        crate::threads::refresh(tx, room, &root)
            .await
            .map_err(|e| e.code)?;
    }
    crate::room_reads::message_changed(tx, room)
        .await
        .map_err(|e| e.code)?;
    Ok(())
}
