//! A room's notes, as every provider that keeps them is shown: one markdown
//! document, read whole and saved whole against the revision it was read at.

pub use rv_teams::notes::live::Live;

/// The server's answer to a save made on a revision someone else replaced.
pub const CONFLICT: &str = "revision_conflict";
/// A save the page's components cannot take: a task list keeps its tasks.
pub const STRUCTURE: &str = "notes_structure";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Notes {
    pub markdown: String,
    /// Opaque; handed back on save.
    pub revision: String,
    pub editable: bool,
    /// The provider keeps no inline marks: bold, italic, strike, code and links
    /// would be stored as their literal characters.
    /// Who saved last, as the provider names them.
    pub updated_by: Option<String>,
    /// RFC 3339.
    pub updated_at: Option<String>,
}

impl Notes {
    /// When they were last saved, in milliseconds since the epoch.
    pub fn updated_ms(&self) -> Option<i64> {
        let at = chrono::DateTime::parse_from_rfc3339(self.updated_at.as_deref()?).ok()?;
        Some(at.timestamp_millis())
    }
}

impl From<rv_protocol::parity::RoomNotes> for Notes {
    fn from(notes: rv_protocol::parity::RoomNotes) -> Self {
        Notes {
            markdown: notes.body,
            revision: notes.revision,
            editable: notes.editable,
            updated_by: notes.updated_by,
            updated_at: notes.updated_at,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Change {
    pub start: i32,
    pub end: i32,
    pub text: String,
}

fn change(base: &str, edited: &str) -> Change {
    let start = base.chars().zip(edited.chars()).take_while(|(a, b)| a == b).count();
    let len = base.chars().count();
    let new_len = edited.chars().count();
    let same_end =
        base.chars().rev().zip(edited.chars().rev()).take(len.min(new_len) - start).take_while(|(a, b)| a == b).count();
    Change {
        start: start as i32,
        end: (len - same_end) as i32,
        text: edited.chars().skip(start).take(new_len - start - same_end).collect(),
    }
}

pub fn remote_change(base: &str, local: &str, remote: &str) -> Option<Change> {
    let mut incoming = change(base, remote);
    if local == base {
        return Some(incoming);
    }
    let mine = change(base, local);
    if mine.start == incoming.start {
        return None;
    }
    if mine.end <= incoming.start {
        let shift = mine.text.chars().count() as i32 - (mine.end - mine.start);
        incoming.start += shift;
        incoming.end += shift;
    } else if incoming.end > mine.start {
        return None;
    }
    Some(incoming)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vibez_notes_keep_their_revision_and_editor() {
        let notes = Notes::from(rv_protocol::parity::RoomNotes {
            room_id: "r1".into(),
            body: "# Plan".into(),
            revision: "3".into(),
            updated_by: Some("alice".into()),
            updated_at: Some("2026-11-02T10:00:00.000Z".into()),
            editable: false,
        });
        assert_eq!(notes.markdown, "# Plan");
        assert_eq!(notes.revision, "3");
        assert_eq!(notes.updated_by.as_deref(), Some("alice"));
        assert!(!notes.editable);
        assert_eq!(notes.updated_ms(), Some(1_793_613_600_000));
        assert_eq!(Notes::default().updated_ms(), None);
    }
}
