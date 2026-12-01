//! The account index the macOS and Windows keychains need: every writer of
//! either app goes through one lock, so concurrent writers keep every key.

use rv_core::account_index;

#[test]
fn keys_are_added_and_removed_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("rocket-vibe-rs");
    assert!(account_index::read(&config).is_empty());
    for key in ["https://a/|u1", "logout|https://a/|u1|00", "logout|https://a/|u1|ff"] {
        account_index::edit(&config, |all| all.push(key.into())).unwrap();
    }
    account_index::edit(&config, |all| all.retain(|k| k != "logout|https://a/|u1|00")).unwrap();
    assert_eq!(account_index::read(&config), ["https://a/|u1", "logout|https://a/|u1|ff"]);
}

#[test]
fn concurrent_writers_lose_no_key() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().to_path_buf();
    let writers: Vec<_> = (0..8)
        .map(|w| {
            let config = config.clone();
            std::thread::spawn(move || {
                for i in 0..25 {
                    account_index::edit(&config, |all| all.push(format!("logout|https://a/|u{w}|{i:02x}"))).unwrap();
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    let mut keys = account_index::read(&config);
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), 200);
}
