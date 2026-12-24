-- PushKit's token, beside the FCM one: calls to this device ring through APNs.
ALTER TABLE push_devices
    ADD COLUMN voip_token text CHECK (octet_length(voip_token) BETWEEN 1 AND 512),
    ADD COLUMN voip_sandbox boolean NOT NULL DEFAULT false;
