use rv_core::emoji_picker::{Pick, Preferences};

#[test]
fn search_accepts_localized_words_aliases_and_glyphs() {
    let prefs = Preferences::default();
    for (query, expected) in
        [("FUSÉE", "🚀"), ("space rocket", "🚀"), ("rire", "😂"), ("cœur", "❤️"), (":+1:", "👍"), ("🚀", "🚀")]
    {
        let sections = prefs.sections("nature", query, &[], |_| true);
        let matches: Vec<_> = sections
            .iter()
            .flat_map(|group| &group.cells)
            .filter(|item| item.text().trim_end_matches('\u{fe0f}') == expected.trim_end_matches('\u{fe0f}'))
            .collect();
        assert_eq!(matches.len(), 1, "{query}");
    }
    let sections = prefs.sections("recent", ":smile:", &["custom_Smile".into(), "smile".into()], |_| true);
    assert_eq!(sections[0].name, "server");
    assert_eq!(sections[0].cells[0].code(), "smile");
    assert_eq!(sections[1].cells[0].text(), "😄");
    assert!(prefs.sections("recent", "unmatched-emoji", &[], |_| true).is_empty());
}

#[test]
fn picker_history_and_tone_are_account_local_and_honor_reaction_limits() {
    let dir = tempfile::tempdir().unwrap();
    let mut prefs = Preferences::open(dir.path(), "a");
    prefs.record(true, ":parrot:");
    prefs.record(false, "thumbsup");
    prefs.record(true, "parrot");
    prefs.set_tone(4);

    let prefs = Preferences::open(dir.path(), "a");
    let own = vec!["parrot".into()];
    let sections = prefs.sections("recent", "", &own, |_| true);
    assert_eq!(sections[0].name, "recent");
    assert_eq!(sections[0].cells.len(), 2);
    assert!(matches!(&sections[0].cells[0], Pick::Custom(code) if code == "parrot"));
    assert_eq!(sections[0].cells[1].text(), "👍🏾");
    assert_eq!(sections[1].name, "server");
    assert_eq!(sections[2].name, "people");
    let restricted = prefs.sections("recent", "", &[], |code| code == "thumbsup");
    assert_eq!(restricted[0].cells.len(), 1);
    assert_eq!(restricted[0].cells[0].text(), "👍");
    assert!(prefs.sections("recent", "", &[], |_| false).is_empty());
    assert!(prefs.sections("server", "", &[], |_| true).is_empty());

    let other = Preferences::open(dir.path(), "b");
    assert_eq!(other.tone(), 0);
    assert_eq!(other.sections("recent", "", &[], |_| true)[0].name, "people");
}

#[test]
fn server_preview_is_one_row_while_the_tab_shows_every_custom_emoji() {
    let prefs = Preferences::default();
    let own: Vec<_> = (0..24).map(|i| format!("parrot{i}")).collect();
    let landing = prefs.sections("recent", "", &own, |_| true);
    assert_eq!(landing[0].name, "server");
    assert_eq!(landing[0].cells.len(), 8);
    let server = prefs.sections("server", "", &own, |_| true);
    assert_eq!(server.len(), 1);
    assert_eq!(server[0].cells.len(), own.len());
}
