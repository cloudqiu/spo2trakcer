# SpO₂ Tracker

Several caregivers can use Android phones to record one person's SpO₂ and heart rate at four daily checkpoints: morning quiet, lunchtime, movement before sunset, and bedtime. Each phone supports manual entry, reminders, and local history in English and Simplified Chinese.

Readings are saved on the phone first. When the backend runs on the LAN, the caregiver scans its QR code and uploads pending readings. The backend dashboard lets a reviewer resolve conflicting submissions and see the combined trends.

## Repository layout

| Path | Purpose |
| --- | --- |
| `android/` | Kotlin and Jetpack Compose app with Room over SQLite for reading storage. |
| `backend/` | Rust service with Axum, SQLite migrations, and the review dashboard |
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

The backend is a Cargo workspace with the service in `backend/` and the domain crate in `backend/crates/domain/`. It needs a Rust toolchain (1.80 or newer) with `clippy` and `rustfmt`.

```powershell
Set-Location backend
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run
```

`Cargo.lock` pins the dependency versions. `cargo run` starts the service on `127.0.0.1:8080` and serves `GET /health` for liveness and `GET /ready` for readiness. Configuration comes from `SPO2_BIND_ADDRESS`, `SPO2_DATABASE_PATH`, and `SPO2_LOG_FILTER`.

The domain crate compiles on its own, so the rules never depend on the transport or the database:

```powershell
cargo build -p spo2-tracker-domain
```

## Architecture

The project follows Domain-Driven Design and Hexagonal Architecture. Capture, transfer, reconciliation, and trends use the vocabulary in the [domain contract](docs/domain.md). Domain code owns domain rules, and application code coordinates use cases through ports. Compose, Room, HTTP, Axum, SQLx, and the dashboard are adapters at those boundaries.

Codex and DeepSeek Harness use [AGENTS.md](AGENTS.md). Claude Code loads the same guidance through [CLAUDE.md](CLAUDE.md).
