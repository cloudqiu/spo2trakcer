# SpO₂ Tracker

Several caregivers can use Android phones to record one person's SpO₂ and heart rate at four daily checkpoints: morning quiet, lunchtime, movement before sunset, and bedtime. Each phone supports manual entry, reminders, and local history in English and Simplified Chinese.

Readings are saved on the phone first. When the backend runs on the LAN, the caregiver scans its QR code and uploads pending readings. The backend dashboard lets a reviewer resolve conflicting submissions and see the combined trends.

## Repository layout

| Path | Purpose |
| --- | --- |
| `android/` | Kotlin and Jetpack Compose app with Room over SQLite for reading storage. |
| `backend/` | Rust service with Axum, SQLite migrations, and the Askama pages of the review dashboard |
| `api/` | [Versioned REST contract and fixtures](api/README.md) shared by Android and Rust |
| `docs/` | Project documentation, starting with the [v1 domain contract](docs/domain.md) |

The backend is a Cargo workspace. Its domain crate holds the shared vocabulary and rules and depends on neither HTTP nor storage. Docker Compose configuration will live at the repository root so the backend can be started on demand.

## Android build

Open `android/` in Android Studio, or build from PowerShell with a supported JDK (17 or 21, or Android Studio's bundled JDK if compatible with Gradle 9.1), Android SDK Platform 36, and Build Tools 36.1.0. Set `JAVA_HOME` to the selected JDK and `ANDROID_HOME` to the SDK, or let Android Studio set the SDK path in the ignored `android/local.properties`.

```powershell
Set-Location android
.\gradlew.bat assembleDebug testDebugUnitTest
```

The wrapper pins Gradle 9.1.0 and verifies its distribution checksum. The debug APK is written to `android/app/build/outputs/apk/debug/app-debug.apk`. The app targets API 36 and supports Android 8.0 (API 26) and up. API 26 provides the `java.time` APIs used for checkpoint dates and time zones.

With an Android device or emulator connected, run `.\gradlew.bat connectedDebugAndroidTest` from `android/` to exercise Room against Android's SQLite. Room exports its versioned schema to `android/app/schemas/`. Commit schema snapshots with database changes.

## Reminders

Each checkpoint has one reminder, off by default. Settings turns each one on or off independently and sets its time in the subject's tracking time zone. Changing a reminder replaces its previous schedule.

Reminders use inexact daily alarms, so Android may delay or batch them to save battery. A prompt opens that checkpoint's editor for the current tracking day. The schedule is rebuilt after a reboot, a clock change, a time-zone change, and each app start. If notification permission is denied, reminders stay scheduled but stay silent.

## Backend build

The backend is a Cargo workspace with the service in `backend/` and the domain crate in `backend/crates/domain/`. It needs a Rust toolchain (1.89 or newer) with `clippy` and `rustfmt`.

```powershell
Set-Location backend
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run
```

`Cargo.lock` pins the dependency versions. `cargo run` starts the service on `127.0.0.1:8080` and serves `GET /health` for liveness and `GET /ready` for readiness.

The service speaks HTTPS only. It issues its own certificate for the address it advertises, so a phone can check that it reached the backend it was told to trust, and it keeps that identity in the database, so a new container with the same database keeps it.

| Variable | Meaning |
| --- | --- |
| `SPO2_BIND_ADDRESS` | The address the listener binds, `127.0.0.1:8080` by default. |
| `SPO2_ADVERTISED_HOST` | The host the phones and the dashboard are told to reach. It follows the bind address, and it has to be set when the listener binds every address. |
| `SPO2_DATABASE_PATH` | The SQLite file, `data/spo2-tracker.sqlite3` by default. |
| `SPO2_LOG_FILTER` | The tracing filter, `info` by default. |
| `SPO2_ADMIN_USERNAME` | The name the operator signs in with, `operator` by default. |
| `SPO2_ADMIN_PASSWORD` | The operator password, at least twelve characters. Without it the dashboard stays closed. |
| `SPO2_SUBJECT_TIME_ZONE` | The IANA time zone of the tracked person, `UTC` by default. It decides which day a reading belongs to. |

The service creates the database file and its directory when they are missing.

The domain crate compiles on its own, so the rules never depend on the transport or the database:

```powershell
cargo build -p spo2-tracker-domain
```

## Reading upload

A paired phone uploads its pending revisions with `POST /api/v1/reading-batches` and the upload credential it holds. The batch carries at most 100 revisions, and the answer holds one receipt per revision after the batch was committed:

| Status | Meaning |
| --- | --- |
| `stored` | The revision advanced the reading. |
| `duplicate` | The very same revision was stored before, so nothing was written twice. |
| `superseded` | An older revision. It joins the history and leaves the active candidate alone. |
| `rejected` | The revision was refused, and the error says why. |

The batch is written in one transaction, so it lands completely or not at all. A refused item does not hold back the rest of the batch, while a malformed batch is refused as a whole. The answer also carries the state of every checkpoint the batch touched, so a conflicting candidate shows up as `needs_review` right away.

## Review

The dashboard lists the checkpoints that wait for a decision with `GET /api/v1/admin/conflicts?from=&through=` and loads one checkpoint with `GET /api/v1/admin/checkpoints/{checkpoint_record_id}`. A checkpoint carries its candidates, its outcome and the decisions the operator already made.

The operator decides with `POST /api/v1/admin/checkpoints/{checkpoint_record_id}/decisions`: keep one candidate, discard all of them, or enter a replacement. The request carries the `review_version` the dashboard loaded, and the backend only writes the decision while that version still holds. A decision that lost the race with another decision or with a new upload answers 409 `stale_review`, so the dashboard reloads the checkpoint before deciding again. The decisions are immutable and stay with the checkpoint, so the history of a review survives a restart.

## Dashboard

The dashboard is the operator's side of the review. It is a set of pages that the backend renders on the server, so it works without a script and every action is a form the keyboard can reach. The pages live at `/dashboard`, outside the versioned JSON API, because the contract describes the service a program talks to and the dashboard is the human side of the same use cases.

| Path | Page |
| --- | --- |
| `GET /dashboard/review` | The checkpoints that wait for a decision, with a range of tracking dates. |
| `GET /dashboard/review/{checkpoint_record_id}` | One checkpoint with its candidates, its decisions and its three actions. |
| `GET /dashboard/review/{checkpoint_record_id}/discard` | The confirmation of a discard, before anything is written. |
| `POST /dashboard/sign-in` | The sign-in form. |

The candidate table puts the readings side by side: the source of each reading, its saturation and heart rate, the moment it was measured in the time zone it was entered with, the moment the backend received it and the revision number. A reading that arrived after the last decision is marked, so the reviewer sees why the checkpoint asked again.

The operator resolves a checkpoint with one of three actions: keep one of the readings, enter a replacement, or discard all of them. Discarding asks first, and the confirmation names the checkpoint, its day and the values it discards. The readings stay in the history of the checkpoint and in the database; the checkpoint itself becomes a gap.

Every decision names the review version the page was loaded with. A decision against a page that went out of date is refused with a page that explains it and shows the readings again, so the operator decides again on the current state. The history of a checkpoint shows the decisions with their reviewer, their moment and the values they acted on.

The pages are keyboard-first: the first key press reaches a link that skips to the content, the actions are real buttons, the fields have labels, the focus is visible and nothing needs a pointer.

The session cookie and a form token protect the pages. The token of a form is derived from the session token, so the server can render it into the page while the database keeps only hashes of the credentials. The versioned API keeps its own write token in the `X-CSRF-Token` header, and both are checked against the session they belong to.

```powershell
cargo test --test dashboard_api
```

## Trends

The dashboard shows the trend of the checkpoints with `GET /dashboard/trends?from=&through=&checkpoint=`. The filter narrows the range of tracking days and the checkpoint, and the page answers with two graphs and a table of the exact values.

| Where | What it shows |
| --- | --- |
| The saturation | The accepted saturation of every day, one series per checkpoint. |
| The heart rate | The accepted heart rate of every day. |
| The values | Every checkpoint of the range with its exact values, the moment it was measured, its source and its state. |

The outcome of a checkpoint comes from the same derivation the review uses, so the graphs and the review always answer the same about a checkpoint. A reading that a phone sent and a replacement that the operator entered are both values of the trend. A day whose checkpoint waits for a decision breaks the line and is marked under the day. A discarded checkpoint is a gap as well and is left out of the graphs, but it stays in the table with its state.

The graphs are drawn by Chart.js 4.6.3, which ships with the backend in `backend/static/chart.umd.js` under the MIT license; the license texts are in `backend/static/CHARTJS-LICENSE.txt`. The page asks for nothing from the internet, so the graphs work on a network without one. The filter is a plain form that the backend answers, so it works without a script as well.

```powershell
cargo test --test trends_api
```

## Database

The service keeps its data in one SQLite file. The schema lives in `backend/migrations/` and SQLx applies it when the service starts, so a new database is complete before the first request is served. Every applied migration is recorded with its checksum in the `_sqlx_migrations` table.

The tables hold facts, not derived state:

| Table | Holds |
| --- | --- |
| `subjects` | The tracked person and their tracking time zone. |
| `devices` | The phones that upload readings, with the hash of their upload token. |
| `checkpoints` | One row per subject, tracking day, and slot, with the review version of that checkpoint. |
| `readings` | A reading and the checkpoint it belongs to. |
| `reading_revisions` | The immutable revisions of a reading, one row per revision number. |
| `review_decisions` | The operator's decisions, keeping the values they acted on. |

The outcome of a checkpoint is derived from its current candidates and its decisions by the domain rules, so the database never stores a second copy of it.

The constraints protect the data: a subject holds one checkpoint per day and slot, a reading keeps one row per revision number, the saturation stays between 0 and 100 with one decimal place, and the heart rate stays positive. `backend/tests/schema.rs` checks them against a migrated database and a populated fixture.

The migration files are checked out with LF line endings, so the checksum the service records is the same on every platform.

The database path comes from `SPO2_DATABASE_PATH` and defaults to `data/spo2-tracker.sqlite3`. The service creates the file and its directory when they are missing.

## Architecture

The project follows Domain-Driven Design and Hexagonal Architecture. Capture, transfer, reconciliation, and trends use the vocabulary in the [domain contract](docs/domain.md). Domain code owns domain rules, and application code coordinates use cases through ports. Compose, Room, HTTP, Axum, SQLx, and the dashboard are adapters at those boundaries.

Codex and DeepSeek Harness use [AGENTS.md](AGENTS.md). Claude Code loads the same guidance through [CLAUDE.md](CLAUDE.md).
