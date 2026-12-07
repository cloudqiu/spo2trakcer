//! The database schema: the migrations that build it, the constraints that protect it
//! and the integrity of a populated store.

use sqlx::{Row, SqlitePool};

use spo2_tracker_backend::adapters::persistence::Store;

const FIXTURE: &str = include_str!("fixtures/populated.sql");

/// A database that only holds the migrated schema.
async fn migrated_database() -> SqlitePool {
    Store::open_in_memory()
        .await
        .expect("the migrations apply to an empty database")
        .pool()
        .clone()
}

/// A database that holds the migrated schema and the fixture.
async fn populated_database() -> SqlitePool {
    let pool = migrated_database().await;
    sqlx::raw_sql(FIXTURE)
        .execute(&pool)
        .await
        .expect("the fixture fits the schema");
    pool
}

/// The message the database sent with the failure.
fn reason(error: &sqlx::Error) -> String {
    match error {
        sqlx::Error::Database(database) => database.message().to_string(),
        other => other.to_string(),
    }
}

#[tokio::test]
async fn records_every_applied_migration_with_its_checksum() {
    let pool = migrated_database().await;

    let row = sqlx::query("SELECT version, checksum, success FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .expect("the migration is recorded");

    assert_eq!(row.get::<i64, _>("version"), 1);
    assert_eq!(row.get::<i64, _>("success"), 1);

    let checksum = row.get::<Vec<u8>, _>("checksum");
    assert_eq!(checksum.len(), 48, "the checksum is a sha384 digest");
    let checksum = checksum
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert!(
        checksum
            .chars()
            .all(|character| character.is_ascii_hexdigit()),
        "the checksum is hexadecimal: {checksum}"
    );
}

#[tokio::test]
async fn a_populated_database_passes_the_integrity_checks() {
    let pool = populated_database().await;

    let integrity = sqlx::query_scalar::<_, String>("PRAGMA integrity_check")
        .fetch_all(&pool)
        .await
        .expect("the integrity check runs");
    assert_eq!(integrity, vec!["ok".to_string()]);

    let violations = sqlx::query("PRAGMA foreign_key_check")
        .fetch_all(&pool)
        .await
        .expect("the foreign key check runs");
    assert!(
        violations.is_empty(),
        "every reference points at an existing row"
    );
}

#[tokio::test]
async fn rejects_a_second_checkpoint_for_the_same_day_and_slot() {
    let pool = populated_database().await;

    let error = sqlx::query(
        "INSERT INTO checkpoints (id, subject_id, tracking_date, checkpoint_id, review_version, created_at, updated_at)          VALUES ('checkpoint-3', 'subject-1', '2026-01-02', 'morning_quiet', 1, '2026-01-02T00:00:00Z', '2026-01-02T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .expect_err("a day and a slot hold one checkpoint");

    assert!(
        reason(&error).contains("UNIQUE constraint failed"),
        "the day and the slot are unique: {error}"
    );
}

#[tokio::test]
async fn rejects_an_unknown_checkpoint_slot() {
    let pool = populated_database().await;

    let error = sqlx::query(
        "INSERT INTO checkpoints (id, subject_id, tracking_date, checkpoint_id, review_version, created_at, updated_at)          VALUES ('checkpoint-3', 'subject-1', '2026-01-03', 'evening', 1, '2026-01-03T00:00:00Z', '2026-01-03T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .expect_err("only the known slots are allowed");

    assert!(
        reason(&error).contains("CHECK constraint failed"),
        "the slot is one of the known ones: {error}"
    );
}

#[tokio::test]
async fn rejects_a_second_revision_of_the_same_reading() {
    let pool = populated_database().await;

    let error = sqlx::query(
        "INSERT INTO reading_revisions (device_id, reading_id, revision, spo2_percent, heart_rate_bpm,          measured_at, entered_time_zone, entered_offset_minutes, recorded_at)          VALUES ('device-1', 'reading-1', 2, 98.0, 70, '2026-01-02T07:40:00+08:00', 'Asia/Shanghai', 480, '2026-01-02T07:41:00Z')",
    )
    .execute(&pool)
    .await
    .expect_err("a revision number is stored once");

    assert!(
        reason(&error).contains("UNIQUE constraint failed"),
        "the revision number is unique: {error}"
    );
}

#[tokio::test]
async fn a_revision_keeps_the_checkpoint_of_its_reading() {
    let pool = populated_database().await;

    let row = sqlx::query(
        "SELECT c.tracking_date, c.checkpoint_id          FROM reading_revisions r          JOIN readings g ON g.device_id = r.device_id AND g.reading_id = r.reading_id          JOIN checkpoints c ON c.id = g.checkpoint_id          WHERE r.device_id = 'device-1' AND r.reading_id = 'reading-1' AND r.revision = 2",
    )
    .fetch_one(&pool)
    .await
    .expect("the revision joins its reading");

    assert_eq!(row.get::<String, _>("tracking_date"), "2026-01-02");
    assert_eq!(row.get::<String, _>("checkpoint_id"), "morning_quiet");
}

#[tokio::test]
async fn rejects_a_spo2_value_out_of_range() {
    let pool = populated_database().await;

    let error = sqlx::query(
        "INSERT INTO reading_revisions (device_id, reading_id, revision, spo2_percent, heart_rate_bpm,          measured_at, entered_time_zone, entered_offset_minutes, recorded_at)          VALUES ('device-1', 'reading-2', 2, 101.0, 70, '2026-01-02T12:40:00+08:00', 'Asia/Shanghai', 480, '2026-01-02T12:41:00Z')",
    )
    .execute(&pool)
    .await
    .expect_err("the saturation stays in the physiological range");

    assert!(
        reason(&error).contains("CHECK constraint failed"),
        "the saturation is between zero and one hundred: {error}"
    );
}

#[tokio::test]
async fn rejects_a_heart_rate_of_zero() {
    let pool = populated_database().await;

    let error = sqlx::query(
        "INSERT INTO reading_revisions (device_id, reading_id, revision, spo2_percent, heart_rate_bpm,          measured_at, entered_time_zone, entered_offset_minutes, recorded_at)          VALUES ('device-1', 'reading-2', 2, 95.0, 0, '2026-01-02T12:40:00+08:00', 'Asia/Shanghai', 480, '2026-01-02T12:41:00Z')",
    )
    .execute(&pool)
    .await
    .expect_err("a heart rate is positive");

    assert!(
        reason(&error).contains("CHECK constraint failed"),
        "the heart rate is positive: {error}"
    );
}

#[tokio::test]
async fn rejects_a_revision_number_below_one() {
    let pool = populated_database().await;

    let error = sqlx::query(
        "INSERT INTO reading_revisions (device_id, reading_id, revision, spo2_percent, heart_rate_bpm,          measured_at, entered_time_zone, entered_offset_minutes, recorded_at)          VALUES ('device-1', 'reading-2', 0, 95.0, 70, '2026-01-02T12:40:00+08:00', 'Asia/Shanghai', 480, '2026-01-02T12:41:00Z')",
    )
    .execute(&pool)
    .await
    .expect_err("the revisions are numbered from one");

    assert!(
        reason(&error).contains("CHECK constraint failed"),
        "the revision number is at least one: {error}"
    );
}

#[tokio::test]
async fn rejects_a_revision_of_an_unknown_reading() {
    let pool = populated_database().await;

    let error = sqlx::query(
        "INSERT INTO reading_revisions (device_id, reading_id, revision, spo2_percent, heart_rate_bpm,          measured_at, entered_time_zone, entered_offset_minutes, recorded_at)          VALUES ('device-1', 'reading-9', 1, 95.0, 70, '2026-01-02T12:40:00+08:00', 'Asia/Shanghai', 480, '2026-01-02T12:41:00Z')",
    )
    .execute(&pool)
    .await
    .expect_err("a revision belongs to a reading");

    assert!(
        reason(&error).contains("FOREIGN KEY constraint failed"),
        "the revision belongs to a stored reading: {error}"
    );
}
