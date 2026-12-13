# V1 domain contract

V1 tracks one person. Multiple caregivers can record readings on their own Android phones. Each phone maintains local history and queues readings for upload. The backend maintains the combined history used by the dashboard.

## Shared vocabulary

| Term | Meaning |
| --- | --- |
| Subject | The person whose SpO₂ and heart rate are tracked. The subject has a configured tracking time zone. |
| Recorder | A person entering a reading. A paired device has a stable identity and a display label for attribution. |
| Tracking day | A calendar date in the subject's tracking time zone. |
| Checkpoint | One of the four named measurement contexts on a tracking day. Its identity is the subject, date, and checkpoint ID. |
| Reading | A manually entered pair of values for one spot measurement. It includes SpO₂ as a percentage, heart rate in beats per minute, and the measurement time. |
| Reading revision | An immutable version of a device's reading. An edit keeps the reading ID and increments the revision number. |
| Candidate | The current submitted revision of a reading that can represent a checkpoint. |
| Version | One candidate of a checkpoint as the operator sees it: the same piece of data as one phone reported it. |
| Review decision | The operator's choice to keep one candidate, discard all current candidates, or enter a replacement reading. |
| Checkpoint outcome | The accepted reading for a checkpoint, if any. Possible states are missing, accepted, needs review, and discarded. |

## Checkpoints

| ID | English | 简体中文 | V1 context |
| --- | --- | --- | --- |
| `morning_quiet` | Morning quiet | 晨间静息 | A quiet spot reading after waking. |
| `lunchtime` | Lunchtime | 午餐时间 | A spot reading around lunch. |
| `movement` | Movement | 活动时段 | A spot reading associated with activity before sunset. |
| `sleep_time` | Sleep time | 睡前 | A spot reading at bedtime. |

Checkpoint IDs are stable across languages and appear in storage and API payloads. The recorder selects the checkpoint. Configurable local reminders prompt entry, while the selected checkpoint and tracking day determine where the reading appears.

**Open product decision:** Define the moment for the movement reading, such as immediately after activity or after a fixed recovery interval. Until that choice is made, use the general Movement label and leave the timing to the recorder.

## Tracking date and measurement time

- Store the measurement instant in UTC and retain the time zone used to enter it. Use an IANA time-zone ID for the subject's tracking zone and retain the UTC offset chosen at entry so an ambiguous local time has one specific interpretation.
- Default the tracking date to the measurement date in the subject's tracking time zone. Allow the recorder to select a different tracking date explicitly, such as the preceding evening's bedtime checkpoint when a reading was taken after midnight.
- Persist the selected tracking date with the reading revision. Upload time, phone time-zone changes, and later subject time-zone changes leave that assignment intact.
- Store measurement time and tracking date separately. For example, a bedtime reading taken at 00:20 on December 7 can belong to December 6 when the recorder explicitly selects that date. Its original measurement time remains 00:20 on December 7.

## Use cases and boundaries

| Area | Application behavior | Adapters |
| --- | --- | --- |
| Capture | Validate a spot reading, save it and its pending upload together, and provide per-phone checkpoint history. An edit creates a revision of the same reading. | Android Compose and ViewModel, Room, system clock, notifications |
| Transfer | Pair a phone to the backend for the shared subject. Send pending revisions with their stable IDs. Mark a revision uploaded after the backend acknowledges a durable commit. | Android QR scanner and HTTPS client, backend Axum routes, SQLite |
| Reconciliation | Accept a sole candidate. Queue competing candidates for human review. Keep one, discard all, or enter a replacement while preserving submissions and review history. | SQLx repository and authenticated dashboard |
| Trends | Query checkpoint outcomes by date and checkpoint. Show separate SpO₂ and heart-rate series, with gaps for missing, unresolved, and discarded checkpoints. | Rust read adapters and dashboard graphs, Android local-history adapter |

### Transfer and review invariants

- The backend acknowledges an identical retry for the same reading ID and revision without inserting another candidate. A changed payload under the same ID and revision is rejected. An older revision cannot replace a newer one.
- Distinct devices can submit candidates for the same checkpoint. Equivalent values and measurement instants can share an accepted outcome while retaining both source records. Candidates with different values or measurement instants require review. The backend never chooses between competing candidates based on upload order.
- Two versions of the same checkpoint disagree on the fields they differ in: the saturation, the heart rate, or the measurement instant. The time zone of a reading is the context of its recorder and not a field, so two phones may report one reading in different local times without a disagreement. The dashboard lays the versions out side by side, one column per version and one row per field, and marks the fields they disagree on.
- A review action applies to a specific snapshot of the candidates. If another submission changes that snapshot before the decision commits, require the reviewer to reload it. A later divergent submission reopens review and preserves the earlier decision in history.
- A manual replacement includes both values and its measurement time. It has reviewer attribution and appears in trends under that checkpoint. A discard decision preserves the submitted revisions and yields a gap in the combined trend.

## Dependency direction

UI and HTTP adapters call application use cases. Use cases coordinate domain objects through application-owned ports for persistence, clocks, notifications, and communication. Infrastructure implements those ports, and each application's entry point wires the implementations together. Domain code owns checkpoint identities, reading validation, and reconciliation rules independently of platform, HTTP, or database types. The Android and Rust implementations share the API contract and fixtures as their interoperability boundary.
