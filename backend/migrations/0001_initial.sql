-- The initial schema for the LAN backend.
--
-- The tables hold facts: the subject, its devices, the checkpoints of its tracking days, the
-- immutable revisions of each reading, and the operator's review decisions. The outcome of a
-- checkpoint is derived from its current candidates and its decisions by the domain rules, so
-- the database never stores a second copy of it.

CREATE TABLE subjects (
    id TEXT PRIMARY KEY NOT NULL,
    tracking_time_zone TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE devices (
    id TEXT PRIMARY KEY NOT NULL,
    subject_id TEXT NOT NULL REFERENCES subjects (id) ON DELETE CASCADE,
    label TEXT NOT NULL,
    upload_token_hash TEXT NOT NULL,
    created_at TEXT NOT NULL,
    revoked_at TEXT
);

CREATE UNIQUE INDEX idx_devices_upload_token ON devices (upload_token_hash);
CREATE INDEX idx_devices_subject ON devices (subject_id);

CREATE TABLE checkpoints (
    id TEXT PRIMARY KEY NOT NULL,
    subject_id TEXT NOT NULL REFERENCES subjects (id) ON DELETE CASCADE,
    tracking_date TEXT NOT NULL,
    checkpoint_id TEXT NOT NULL,
    review_version INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    CONSTRAINT checkpoints_day_slot_unique UNIQUE (subject_id, tracking_date, checkpoint_id),
    CONSTRAINT checkpoints_slot_known CHECK (
        checkpoint_id IN ('morning_quiet', 'lunchtime', 'movement', 'sleep_time')
    ),
    CONSTRAINT checkpoints_review_version CHECK (review_version >= 1)
);

CREATE INDEX idx_checkpoints_subject_date ON checkpoints (subject_id, tracking_date);

-- A reading belongs to one device and one checkpoint, and keeps both for its whole life.
CREATE TABLE readings (
    device_id TEXT NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    reading_id TEXT NOT NULL,
    checkpoint_id TEXT NOT NULL REFERENCES checkpoints (id) ON DELETE CASCADE,
    created_at TEXT NOT NULL,
    CONSTRAINT readings_primary_key PRIMARY KEY (device_id, reading_id)
);

CREATE INDEX idx_readings_checkpoint ON readings (checkpoint_id);

-- The revision key is the device, the reading and the revision number, so a repeated
-- revision can never be stored twice and an older revision can never replace a newer one.
CREATE TABLE reading_revisions (
    device_id TEXT NOT NULL,
    reading_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    spo2_percent REAL NOT NULL,
    heart_rate_bpm INTEGER NOT NULL,
    measured_at TEXT NOT NULL,
    entered_time_zone TEXT NOT NULL,
    entered_offset_minutes INTEGER NOT NULL,
    recorded_at TEXT NOT NULL,
    CONSTRAINT reading_revisions_primary_key PRIMARY KEY (device_id, reading_id, revision),
    CONSTRAINT reading_revisions_reading FOREIGN KEY (device_id, reading_id)
        REFERENCES readings (device_id, reading_id) ON DELETE CASCADE,
    CONSTRAINT reading_revisions_number CHECK (revision >= 1),
    CONSTRAINT reading_revisions_spo2 CHECK (spo2_percent >= 0.0 AND spo2_percent <= 100.0),
    CONSTRAINT reading_revisions_spo2_precision CHECK (
        ABS(spo2_percent * 10.0 - ROUND(spo2_percent * 10.0)) < 0.000001
    ),
    CONSTRAINT reading_revisions_heart_rate CHECK (heart_rate_bpm > 0)
);

-- The operator's decisions are immutable and keep the submitted values they acted on.
CREATE TABLE review_decisions (
    id TEXT PRIMARY KEY NOT NULL,
    checkpoint_id TEXT NOT NULL REFERENCES checkpoints (id) ON DELETE CASCADE,
    reviewer_id TEXT NOT NULL,
    reviewer_label TEXT NOT NULL,
    action TEXT NOT NULL,
    candidate_reading_id TEXT,
    spo2_percent REAL,
    heart_rate_bpm INTEGER,
    measured_at TEXT,
    entered_time_zone TEXT,
    entered_offset_minutes INTEGER,
    reviewed_version INTEGER NOT NULL,
    decided_at TEXT NOT NULL,
    CONSTRAINT review_decisions_action CHECK (
        action IN ('keep_candidate', 'discard_all', 'enter_replacement')
    ),
    CONSTRAINT review_decisions_payload CHECK (
        (action = 'keep_candidate' AND candidate_reading_id IS NOT NULL)
        OR (action = 'discard_all' AND candidate_reading_id IS NULL)
        OR (
            action = 'enter_replacement'
            AND candidate_reading_id IS NULL
            AND spo2_percent IS NOT NULL
            AND heart_rate_bpm IS NOT NULL
            AND measured_at IS NOT NULL
            AND entered_time_zone IS NOT NULL
            AND entered_offset_minutes IS NOT NULL
        )
    ),
    CONSTRAINT review_decisions_reviewed_version CHECK (reviewed_version >= 1)
);

CREATE INDEX idx_review_decisions_checkpoint ON review_decisions (checkpoint_id, decided_at);
