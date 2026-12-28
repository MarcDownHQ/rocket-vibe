use std::collections::{HashMap, HashSet};
use std::fs;

use rv_core::rooms::Badge;
use rv_core::session::SessionInfo;
use rv_desktop::secrets::account_key;
use rv_desktop::server_rail::{adjacent_slot, initialize_visibility, other_badge};

#[test]
fn compact_for_new_profiles_only() {
    let dir = std::env::temp_dir().join(format!("rv-rail-switcher-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let hidden = dir.join("hide-server-rail");
    initialize_visibility(&dir);
    assert!(hidden.exists());
    for name in ["active-account", "server-rail-order"] {
        let marker = dir.join(name);
        fs::write(&marker, "server|user").unwrap();
        initialize_visibility(&dir);
        assert!(hidden.exists());
        fs::remove_file(&hidden).unwrap();
        initialize_visibility(&dir);
        assert!(!hidden.exists());
        fs::remove_file(marker).unwrap();
        fs::File::create_new(&hidden).unwrap();
    }
    fs::remove_file(hidden).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn aggregate_only_counts_other_signed_in_unmuted_accounts() {
    let muted = HashSet::from(["muted".to_string()]);
    let disabled = HashSet::from(["disabled".to_string()]);
    let badges = HashMap::from([
        ("open".to_string(), Badge::Count(7)),
        ("muted".to_string(), Badge::Count(10)),
        ("disabled".to_string(), Badge::Count(5)),
        ("old".to_string(), Badge::Count(99)),
        ("bob".to_string(), Badge::Count(2)),
        ("eve".to_string(), Badge::Count(3)),
        ("dan".to_string(), Badge::Dot),
    ]);
    let aggregate = |keys: &[&str]| other_badge(keys.iter().copied(), Some("open"), &disabled, &muted, &badges);
    assert_eq!(aggregate(&["open", "muted", "disabled", "new"]), Badge::None);
    assert_eq!(aggregate(&["open", "muted", "disabled", "dan"]), Badge::Dot);
    assert_eq!(aggregate(&["open", "muted", "disabled", "dan", "bob", "eve"]), Badge::Count(5));
}

#[test]
fn cycling_wraps_and_skips_disabled_accounts_on_the_same_server() {
    let accounts = ["alice", "bob", "carol", "dan"].map(|user| SessionInfo {
        base_url: "https://chat.example.com".into(),
        user_id: user.into(),
        username: user.into(),
        auth_token: String::new(),
        native: None,
        mattermost: None,
        slack: None,
        teams: None,
    });
    let keys = accounts.each_ref().map(account_key);
    let disabled = HashSet::from([keys[1].clone()]);
    assert_eq!(adjacent_slot(&accounts, Some(&keys[0]), &disabled, false), Some(2));
    assert_eq!(adjacent_slot(&accounts, Some(&keys[0]), &disabled, true), Some(3));
    assert_eq!(adjacent_slot(&accounts, Some(&keys[3]), &disabled, false), Some(0));
    assert_eq!(adjacent_slot(&accounts[..2], Some(&keys[0]), &disabled, false), None);
    assert_eq!(adjacent_slot(&accounts, None, &disabled, false), None);
}
