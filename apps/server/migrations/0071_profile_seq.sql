-- profile_version is a random UUID, so clients cannot tell an older stamp from
-- a newer one; profile_seq orders them, bumped under the same row lock.
ALTER TABLE users ADD COLUMN profile_seq bigint NOT NULL DEFAULT 1;

CREATE OR REPLACE FUNCTION rotate_profile_version() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.profile_seq := OLD.profile_seq;
    IF (NEW.username,NEW.display_name,NEW.bio,NEW.status_text,NEW.chosen_status,NEW.avatar_file_id)
       IS DISTINCT FROM (OLD.username,OLD.display_name,OLD.bio,OLD.status_text,OLD.chosen_status,OLD.avatar_file_id) THEN
        NEW.profile_version := gen_random_uuid()::text;
        NEW.profile_seq := OLD.profile_seq + 1;
    END IF;
    IF (NEW.preferred_language,NEW.clock_24h,NEW.push_enabled,NEW.push_mentions_only,NEW.desktop_notifications,
        NEW.quiet_start,NEW.quiet_end,NEW.quiet_zone,NEW.muted_until,NEW.share_reads)
       IS DISTINCT FROM (OLD.preferred_language,OLD.clock_24h,OLD.push_enabled,OLD.push_mentions_only,OLD.desktop_notifications,
        OLD.quiet_start,OLD.quiet_end,OLD.quiet_zone,OLD.muted_until,OLD.share_reads) THEN
        NEW.preferences_version := gen_random_uuid()::text;
    END IF;
    RETURN NEW;
END;
$$;
