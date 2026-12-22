-- Later passes of the Rocket.Chat import. A room whose messages were read to
-- the end is only asked for what Rocket.Chat changed since.
CREATE TABLE rc_import_passes (
    rc_room_id TEXT PRIMARY KEY,
    changed_since TIMESTAMPTZ NOT NULL
);

-- Memberships the import has made: someone who left the room on Vibez is not
-- added again by the next pass.
CREATE TABLE rc_import_members (
    room_id TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    PRIMARY KEY (room_id, user_id)
);
INSERT INTO rc_import_members(room_id, user_id)
    SELECT m.room_id, m.user_id FROM members m
    WHERE EXISTS(SELECT 1 FROM rc_import_ids i WHERE i.kind='room' AND i.vibez_id=m.room_id)
      AND EXISTS(SELECT 1 FROM rc_import_ids i WHERE i.kind='user' AND i.vibez_id=m.user_id);
