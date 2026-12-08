-- The short-lived codes the operator issues to pair a phone.
--
-- Only the hash of the code is stored, and a code is used once: the claim writes the
-- moment it was used and the device it enrolled, so a second claim finds nothing to
-- update.

CREATE TABLE pairing_codes (
    id TEXT PRIMARY KEY NOT NULL,
    code_hash TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    claimed_at TEXT,
    claimed_device_id TEXT
);

CREATE INDEX idx_pairing_codes_expires_at ON pairing_codes (expires_at);
