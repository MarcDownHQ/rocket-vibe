-- Live e-mail recovery receipts are bounded per client (an IPv4 address or an
-- IPv6 /64) and per target account, rather than by one instance-wide count.
ALTER TABLE email_recovery_requests
    ADD COLUMN client_hash text CHECK(client_hash ~ '^[0-9a-f]{64}$'),
    ADD COLUMN target_hash text CHECK(target_hash ~ '^[0-9a-f]{64}$');
CREATE INDEX email_recovery_requests_client ON email_recovery_requests(client_hash, expires_at)
    WHERE client_hash IS NOT NULL;
CREATE INDEX email_recovery_requests_target ON email_recovery_requests(target_hash, expires_at)
    WHERE target_hash IS NOT NULL;
