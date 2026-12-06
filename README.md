# SpO₂ Tracker

Several caregivers can use Android phones to record one person's SpO₂ and heart rate at four daily checkpoints: morning quiet, lunchtime, movement before sunset, and bedtime. Each phone supports manual entry, reminders, and local history in English and Simplified Chinese.

Readings are saved on the phone first. When the backend runs on the LAN, the caregiver scans its QR code and uploads pending readings. The backend dashboard lets a reviewer resolve conflicting submissions and see the combined trends.

## Repository layout

| Path | Purpose |
| --- | --- |
| `android/` | Kotlin and Jetpack Compose app, with Room over SQLite |
| `backend/` | Rust service, REST API, SQLite migrations, and the review dashboard |
| `api/` | [Versioned REST contract and fixtures](api/README.md) shared by Android and Rust |
| `docs/` | Project documentation, starting with the [v1 domain contract](docs/domain.md) |

The Android and backend directories will be introduced by their scaffold tickets. Docker Compose configuration will live at the repository root so the backend can be started on demand.

## Architecture

The project follows Domain-Driven Design and Hexagonal Architecture. Capture, transfer, reconciliation, and trends use the vocabulary in the [domain contract](docs/domain.md). Domain code owns domain rules, and application code coordinates use cases through ports. Compose, Room, HTTP, Axum, SQLx, and the dashboard are adapters at those boundaries.

Codex and DeepSeek Harness use [AGENTS.md](AGENTS.md). Claude Code loads the same guidance through [CLAUDE.md](CLAUDE.md).
