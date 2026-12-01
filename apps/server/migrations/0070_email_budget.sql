-- The instance-wide outbound e-mail budget, a backstop for the SMTP provider
-- spent only by requests every narrower budget admits.
ALTER TABLE instance ADD COLUMN emails_per_minute integer NOT NULL DEFAULT 120
    CHECK (emails_per_minute BETWEEN 1 AND 10000);
