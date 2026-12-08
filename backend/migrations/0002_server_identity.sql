-- The identity of this backend and the certificates it serves.
--
-- The instance id and the private key are created once and never change, so a phone that
-- enrolled with this instance recognises it after the container is recreated from the same
-- database. A certificate is issued per advertised host from that one key, so a change of
-- LAN address keeps the identity while the certificate matches the new address.

CREATE TABLE server_identity (
    instance_id TEXT PRIMARY KEY NOT NULL,
    private_key_pem TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE server_certificates (
    subject_host TEXT PRIMARY KEY NOT NULL,
    instance_id TEXT NOT NULL REFERENCES server_identity (instance_id) ON DELETE CASCADE,
    certificate_pem TEXT NOT NULL,
    issued_at TEXT NOT NULL,
    expires_at TEXT NOT NULL
);

CREATE INDEX idx_server_certificates_instance ON server_certificates (instance_id);
