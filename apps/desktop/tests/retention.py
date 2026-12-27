"""Compare post-sync SQLite retention with the original query from the repository root."""

import re
import sqlite3
import statistics
import subprocess
import time
from pathlib import Path


STORE = Path("apps/desktop/crates/rv-core/src/store.rs")
BASE = "00c48c83515f094adf2efade5ed09726dc8ce253"


def queries(source):
    body = source.split("pub fn apply_retention(", 1)[1].split("pub fn purge_rooms_except(", 1)[0]
    rooms, delete = re.findall(r'"((?:SELECT|DELETE) [^"]+)"', body.replace("\\\n", ""))
    return rooms, delete


def fixture(source, over):
    db = sqlite3.connect(":memory:")
    db.executescript(source.split('const SCHEMA: &str = r#"', 1)[1].split('"#;', 1)[0])
    migrations = source.split("const MIGRATIONS: &[&str] = &[", 1)[1].split("];", 1)[0]
    for sql in re.findall(r'"([^"]+)"', migrations):
        db.executescript(sql)

    def messages():
        for i in range(510):
            for room in range(400 if i < 500 else over):
                root = f"m{room:08d}00000000" if i % 40 == 35 else None
                updated = 0 if i == 2 and room % 7 == 0 else i + 1
                yield f"m{room:08d}{i:08d}", f"r{room:016d}", i // 2, root, updated, "x" * 160

    with db:
        db.executemany(
            "INSERT INTO messages(id,rid,ts,thread_id,updated_at,text,author_id) VALUES(?,?,?,?,?,?,'alice')",
            messages(),
        )
    return db


def compare(db, variants):
    samples = [[], []]
    results = []
    for run in range(8):
        for index in (run % 2, 1 - run % 2):
            rooms, delete = variants[index]
            db.execute("SAVEPOINT bench")
            start = time.perf_counter_ns()
            touched = sorted(db.execute(rooms, (500,)))
            gone = db.execute(delete, (500,)).rowcount if touched else 0
            elapsed = (time.perf_counter_ns() - start) / 1e6
            if run:
                samples[index].append(elapsed)
            else:
                results.append((touched, gone, list(db.execute("SELECT rowid FROM messages ORDER BY rowid"))))
            db.execute("ROLLBACK TO bench")
            db.execute("RELEASE bench")
    assert results[0] == results[1], "Different room notifications, delete count or surviving rows"
    return statistics.median(samples[0]), statistics.median(samples[1]), gone


if __name__ == "__main__":
    source = STORE.read_text()
    original = subprocess.check_output(["git", "show", f"{BASE}:{STORE.as_posix()}"], text=True)
    variants = queries(original), queries(source)
    print(f"SQLite {sqlite3.sqlite_version}, 400 rooms of 500 messages, seven paired runs after warm-up")
    for over in (0, 4, 200, 400):
        db = fixture(source, over)
        before, after, gone = compare(db, variants)
        print(f"{over:3} rooms with ten extra rows, {gone:4} deleted, {before:.2f} -> {after:.2f} ms")
        db.close()
