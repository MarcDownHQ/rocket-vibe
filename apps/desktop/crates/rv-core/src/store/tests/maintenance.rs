use super::*;

#[test]
fn retention_matches_an_independent_cut_across_mixed_rooms() {
    let mut rng = fastrand::Rng::with_seed(20261228);
    for quota in [1, 3, 7] {
        let store = Store::in_memory().unwrap();
        let mut survivors = BTreeSet::new();
        let mut notified = BTreeSet::new();
        store.write(|w| {
            for room in 0..48 {
                let rid = format!("room{room}");
                let mut confirmed = Vec::new();
                for i in 0..(room % 12) {
                    let id = format!("{rid}-{i}");
                    let ts = rng.i64(1..=4);
                    let pending = i > 0 && rng.u8(0..5) == 0;
                    let thread_id = (i > 0 && rng.u8(0..4) == 0).then(|| format!("{rid}-0"));
                    survivors.extend(thread_id.iter().cloned());
                    w.upsert_message(&Message { ts, thread_id, ..message(&id, None, i64::from(!pending), &rid) });
                    if pending {
                        survivors.insert(id);
                    } else {
                        confirmed.push((ts, id));
                    }
                }
                if confirmed.len() > quota {
                    notified.insert(rid);
                }
                confirmed.sort_unstable();
                survivors.extend(confirmed.into_iter().rev().take(quota).map(|(_, id)| id));
            }
        });
        let mut changes = store.changes();
        let before = count(&store, "messages");
        let deleted = store.write(|w| w.apply_retention(quota as i64));
        assert_eq!(deleted, before as usize - survivors.len());
        assert_eq!(changes.try_recv().unwrap().rids, notified);
        let remaining = store
            .read(|conn| {
                conn.prepare("SELECT id FROM messages")?
                    .query_map([], |row| row.get::<_, String>(0))?
                    .collect::<rusqlite::Result<BTreeSet<_>>>()
            })
            .unwrap();
        assert_eq!(remaining, survivors);
    }
}

#[test]
fn thread_index_retries_after_a_full_database_or_an_unrecorded_build() {
    let index = MIGRATIONS.iter().position(|step| step.contains("messages_thread_rid_ts")).unwrap();
    for already_built in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("account.sqlite");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        for step in &MIGRATIONS[..index] {
            conn.execute_batch(step).unwrap();
        }
        conn.pragma_update(None, "user_version", index as i64).unwrap();
        conn.execute_batch(
            "INSERT INTO messages(id, rid, ts, updated_at, author_id, thread_id) VALUES
             ('root', 'r', 1, 1, 'alice', NULL), ('reply', 'r', 2, 2, 'bob', 'root')",
        )
        .unwrap();
        if already_built {
            conn.execute_batch(MIGRATIONS[index]).unwrap();
            drop(conn);
        } else {
            conn.pragma_update(None, "max_page_count", 1).unwrap();
            let Err(error) = Store::from_connection(conn) else { panic!("index creation should run out of pages") };
            assert_eq!(error.sqlite_error_code(), Some(rusqlite::ErrorCode::DiskFull));
        }
        let conn = Connection::open(&path).unwrap();
        let version = |c: &Connection| c.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0)).unwrap();
        assert_eq!(version(&conn), index as i64);
        let store = Store::from_connection(conn).unwrap();
        assert_eq!(version(&store.conn()), MIGRATIONS.len() as i64);
        let rows = store.thread_messages("root");
        assert_eq!(rows.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["root", "reply"]);
        let reply: String = store
            .conn()
            .query_row("SELECT id FROM messages INDEXED BY messages_thread_rid_ts WHERE thread_id='root'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(reply, "reply");
    }
}
