-- Each account's live uploads are bounded by an administrator's setting, and a
-- deleted message's files leave both quotas: their object is released to the
-- collector, the row stays as the upload's record.
ALTER TABLE instance ADD COLUMN upload_quota_bytes bigint NOT NULL DEFAULT 5368709120
    CHECK (upload_quota_bytes >= 0);
ALTER TABLE uploads ADD COLUMN reclaimed_at timestamptz;
ALTER TABLE uploads ADD CONSTRAINT uploads_reclaimed CHECK (
    reclaimed_at IS NULL OR (state='completed' AND object_id IS NULL AND NOT encrypted)
);
CREATE INDEX uploads_quota ON uploads(user_id) WHERE reclaimed_at IS NULL AND state IN ('prepared','ready','completed');
