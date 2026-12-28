use rv_ffi::writing::{NotesFormat, format_message, format_notes};

#[test]
fn message_marks_preserve_scalar_selections_and_leave_notes_markdown_alone() {
    let draft = "👋 café";
    for (action, message, note) in
        [(NotesFormat::Bold, "👋 *café*", "👋 **café**"), (NotesFormat::Strike, "👋 ~café~", "👋 ~~café~~")]
    {
        let formatted = format_message(draft.into(), 2, 6, action);
        assert_eq!((formatted.text.as_str(), formatted.start, formatted.end), (message, 3, 7));
        let restored = format_message(formatted.text, formatted.start, formatted.end, action);
        assert_eq!((restored.text.as_str(), restored.start, restored.end), (draft, 2, 6));
        let notes = format_notes(draft.into(), 2, 6, action);
        assert_eq!((notes.text.as_str(), notes.start, notes.end), (note, 4, 8));
    }
}
