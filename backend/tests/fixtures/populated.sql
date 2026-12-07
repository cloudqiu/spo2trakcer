-- A populated database, used by the schema tests.
--
-- It holds one subject, one device, two checkpoints of the same tracking day, two readings
-- and the revisions and decisions that belong to them.

INSERT INTO subjects (id, tracking_time_zone, created_at) VALUES
    ('subject-1', 'Asia/Shanghai', '2026-01-01T00:00:00Z');

INSERT INTO devices (id, subject_id, label, upload_token_hash, created_at) VALUES
    ('device-1', 'subject-1', 'Left wrist', 'token-hash-1', '2026-01-01T00:00:00Z');

INSERT INTO checkpoints (id, subject_id, tracking_date, checkpoint_id, review_version, created_at, updated_at)
VALUES
    ('checkpoint-1', 'subject-1', '2026-01-02', 'morning_quiet', 1, '2026-01-02T00:00:00Z', '2026-01-02T00:00:00Z'),
    ('checkpoint-2', 'subject-1', '2026-01-02', 'lunchtime', 2, '2026-01-02T00:00:00Z', '2026-01-02T13:00:00Z');

INSERT INTO readings (device_id, reading_id, checkpoint_id, created_at) VALUES
    ('device-1', 'reading-1', 'checkpoint-1', '2026-01-02T07:35:00Z'),
    ('device-1', 'reading-2', 'checkpoint-2', '2026-01-02T12:35:00Z');

INSERT INTO reading_revisions (
    device_id, reading_id, revision, spo2_percent, heart_rate_bpm,
    measured_at, entered_time_zone, entered_offset_minutes, recorded_at
) VALUES
    ('device-1', 'reading-1', 1, 96.0, 70, '2026-01-02T07:30:00+08:00', 'Asia/Shanghai', 480, '2026-01-02T07:35:00Z'),
    ('device-1', 'reading-1', 2, 97.0, 72, '2026-01-02T07:32:00+08:00', 'Asia/Shanghai', 480, '2026-01-02T07:36:00Z'),
    ('device-1', 'reading-2', 1, 91.5, 80, '2026-01-02T12:30:00+08:00', 'Asia/Shanghai', 480, '2026-01-02T12:35:00Z');

INSERT INTO review_decisions (
    id, checkpoint_id, reviewer_id, reviewer_label, action, candidate_reading_id,
    spo2_percent, heart_rate_bpm, measured_at, entered_time_zone, entered_offset_minutes,
    reviewed_version, decided_at
) VALUES
    ('decision-1', 'checkpoint-2', 'reviewer-1', 'Operator', 'discard_all', NULL,
     NULL, NULL, NULL, NULL, NULL, 2, '2026-01-02T13:00:00Z');
