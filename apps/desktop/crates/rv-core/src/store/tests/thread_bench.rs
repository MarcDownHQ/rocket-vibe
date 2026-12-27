use super::*;
use std::time::Instant;

fn median_ms(mut run: impl FnMut()) -> f64 {
    run();
    let mut samples = [0.0; 5];
    for sample in &mut samples {
        let start = Instant::now();
        run();
        *sample = start.elapsed().as_secs_f64() * 1000.0;
    }
    samples.sort_by(f64::total_cmp);
    samples[2]
}

fn seed(store: &Store, rooms: i64, size: i64) {
    let conn = store.conn();
    conn.execute_batch("DROP INDEX messages_thread_rid_ts").unwrap();
    conn.execute(
        "WITH RECURSIVE
           room(r) AS (VALUES(0) UNION ALL SELECT r+1 FROM room WHERE r+1 < ?1),
           item(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM item WHERE i+1 < ?2)
         INSERT INTO messages(id, rid, ts, updated_at, author_id, text, thread_id)
         SELECT printf('r%d:%d', r, i), 'r'||r, 1700000000000+i+r*117, 1, 'user'||(i%90), printf('%0135d', i),
                CASE WHEN i%10 IN (1,2) THEN printf('r%d:%d', r, i-i%10) END
         FROM room CROSS JOIN item",
        params![rooms, size],
    )
    .unwrap();
}

fn bytes(store: &Store) -> i64 {
    store
        .conn()
        .query_row("SELECT page_count * page_size FROM pragma_page_count, pragma_page_size", [], |r| r.get(0))
        .unwrap()
}

#[test]
#[ignore = "large SQLite fixtures, run explicitly with --ignored --nocapture"]
fn thread_index_costs() {
    let batch: Vec<_> = (0..100)
        .map(|i| Message {
            id: format!("r0:{i}"),
            rid: "r0".into(),
            ts: 1_700_000_000_000 + i,
            updated_at: 1,
            author_id: format!("user{}", i % 90),
            text: Some(format!("{i:0135}")),
            thread_id: matches!(i % 10, 1 | 2).then(|| format!("r0:{}", i - i % 10)),
            ..Default::default()
        })
        .collect();
    println!("SQLite {} (ms, warm medians)", rusqlite::version());
    for (rooms, size) in [(10, 100), (20, 5000), (1000, 500)] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("bench.sqlite")).unwrap();
        seed(&store, rooms, size);
        let replay = |recount| {
            store.write(|w| {
                for message in &batch {
                    w.upsert_message(message);
                }
                if recount {
                    w.recount_threads("r0");
                }
            });
        };
        println!("{rooms} rooms x {size}");
        for indexed in [false, true] {
            if indexed {
                let before = bytes(&store);
                let step = MIGRATIONS.iter().find(|step| step.contains("messages_thread_rid_ts")).unwrap();
                let start = Instant::now();
                store.conn().execute_batch(step).unwrap();
                let ms = start.elapsed().as_secs_f64() * 1000.0;
                println!("build {ms:.2} ms, +{} bytes on {before}", bytes(&store) - before);
            }
            let part = median_ms(|| assert!(!store.took_part("r0:0", "absent")));
            let thread = median_ms(|| assert_eq!(store.thread_messages("r0:0").len(), 3));
            let room = median_ms(|| assert_eq!(store.messages("r0", 50).len(), 50));
            let recount = median_ms(|| store.write(|w| w.recount_threads("r0")));
            let write = median_ms(|| replay(false));
            assert_eq!(store.thread_messages("r0:0")[0].thread_count, 0);
            let reconnect = median_ms(|| replay(true));
            let rows = store.thread_messages("r0:0");
            assert_eq!((rows[0].thread_count, rows[0].thread_last), (2, Some(batch[2].ts)));
            println!(
                "indexed={indexed} part={part:.3} thread={thread:.3} room={room:.3} recount={recount:.3} \
                 write={write:.3} reconnect={reconnect:.3}"
            );
        }
    }
}
