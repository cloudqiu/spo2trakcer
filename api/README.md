# LAN REST API v1

[OpenAPI 3.1.1 contract](openapi.yaml) for the Android upload client and Rust backend. The base URL is the HTTPS LAN endpoint advertised by the backend, including `/api/v1`. The repository's [domain contract](../docs/domain.md) defines the checkpoint vocabulary and behavior.

## Pairing

The operator dashboard issues a short-lived code and displays the UTF-8 JSON response as a QR code. A phone verifies that the origin is a LAN HTTPS endpoint, matches the TLS leaf public key to the QR fingerprint, and verifies that the certificate is valid for the advertised host before sending a claim. It saves the returned subject, device ID, and upload token in protected storage. Keep pairing codes and upload tokens out of logs, and reject redirects to a different origin.

When the same backend moves to a new IP, a fresh QR with the same public key can update the endpoint on an already enrolled phone. It keeps its device ID, token, and pending queue. A changed key requires explicit new pairing. The backend keeps the same server key when issuing a certificate for a new LAN address. A new device claims the code once. If it loses the enrollment response, the operator can issue a fresh code and revoke the unused enrollment.

The upload API derives the subject and device from the bearer token. Operator routes use a separate browser session and require a session-bound CSRF token for writes.

## Pairing codes

The operator issues a code with `POST /api/v1/admin/pairing-codes` and renders the answer as a QR code. The payload carries the LAN endpoint, the fingerprint of the server key, the code itself and the moment the code expires. The code lives five minutes and is used once: a second claim of the same code answers 409 `pairing_code_unavailable`, and so does a claim after the expiry.

A phone claims the code with `POST /api/v1/pairing/claims` and receives the subject, its time zone, the device id and the upload token. The credential only covers the ingestion of readings; it never opens the health data of the subject, the review of a checkpoint or the pairing of another phone.

A phone that already holds a device sends its `device_id` with the claim. It then gets that device back with a fresh credential instead of a second device, so a fresh QR after a change of the LAN address reconnects the phone without duplicating it. A revoked device does not come back this way; the operator pairs it again.

The operator revokes a device with `DELETE /api/v1/admin/devices/{device_id}`. The history of its readings stays.

## Operator session

The dashboard signs in with `POST /api/v1/admin/sessions`. The service answers with the `tracker_session` cookie, which is HttpOnly, SameSite=Strict and Secure, and with the write token in the body. Every operator request carries the cookie, and every operator write also sends the write token in the `X-CSRF-Token` header, so a page that is not the dashboard cannot act for the operator. `DELETE /api/v1/admin/session` ends the session and clears the cookie. A path under `/admin` that has no route answers like a refused session, so the operator routes cannot be mapped from the outside.

The operator password comes from the `SPO2_ADMIN_PASSWORD` environment variable and needs at least twelve characters. Without it the dashboard stays closed and the sign-in answers 503. The service keeps only the argon2id hash of the password, and only the hashes of the session and write tokens.

`GET /api/v1/instance` returns the identity of this backend. A phone compares it with the identity it enrolled with and refuses a different instance. The identity and its key live in the database, so a new container with the same database keeps the same identity and a new LAN address only changes the certificate.

## Upload and retries

- Send at most 100 revisions per request. The server returns one receipt per revision in the same order after committing the batch's valid changes. A malformed request body or repeated reading ID and revision within the batch returns HTTP 400 with no writes. An HTTP failure or missing receipt leaves the affected revisions pending for retry.
- The revision key is the authenticated device ID, the client-generated reading UUID, and the revision number. The first revision observed for a reading may have any positive revision number. The reading's checkpoint ID and tracking date stay fixed across its revisions.
- Revisions are processed in request order. `stored` means the revision advanced the reading when processed. An identical retry returns `duplicate`. Equality compares normalized field values, including the measurement instant, rather than the original JSON bytes.
- An unseen older revision for a known reading returns `superseded`. The server retains it for history and leaves the active candidate unchanged. The phone can remove all three acknowledged statuses from the pending queue.
- `rejected` includes an item error. Keep the local reading and surface the error for correction. Retrying an unchanged rejected item will not fix it. Reusing a revision key with different field values yields `revision_payload_mismatch`. Changing its tracking day or checkpoint under a new revision yields `reading_checkpoint_mismatch`. A measurement with an invalid IANA time zone or mismatched entry offset yields `invalid_measurement`.
- The tracking date is explicit and may differ from the local date of the measurement. SpO₂ is a percentage expressed as a JSON number with at most one decimal place of precision. Heart rate is a whole number of beats per minute. `entered_offset_minutes` is signed, with positive offsets east of UTC.

The answer also carries the state of every checkpoint the batch touched. A checkpoint whose candidates agree on their values and their instant is `accepted`, and a checkpoint with candidates that differ is `needs_review`. A conflicting candidate therefore moves the checkpoint into review, and the backend never chooses between competing candidates by upload order. Every stored reading stays in the history, so the operator can see both sources. A candidate that advances its reading moves the review version of the checkpoint, so a reviewer has to load it again before deciding. The review version counts the candidates that advanced a reading: it starts at one and moves with every submission that changes the candidate set.

## Review and trends

Load the conflict list by inclusive tracking-date range, then fetch an individual checkpoint. A checkpoint carries its candidates, the outcome they lead to, its review version and the decisions the operator already made. The review version is an opaque token: send it back exactly as it was returned.

The dashboard submits that token as `expected_review_version` with exactly one action: keep one candidate, discard all of them, or enter a replacement. The backend writes the decision in the same transaction and only while the version still holds, so a decision that lost the race with another decision or with a new upload is refused. The answer is the updated checkpoint. On HTTP 409, reload the current checkpoint before submitting a decision again.

Load the trend of one checkpoint with `GET /api/v1/admin/trends?from=&through=&checkpoint_id=`. The operator session is required, and `checkpoint_id` names exactly one checkpoint of the range.

Trends return every tracking date in the requested range for one checkpoint, including empty dates. Plot values only for an `accepted` outcome. Use the state of each gap to distinguish missing, needs review, and discarded. Label a manually entered replacement with `source: manual`.

## Request errors

Non-success responses use `application/problem+json`. Every error body carries `type`, `title`, `status` and `code`. Match on `code` for behavior and use localized UI text on Android. `detail` is optional human-readable context.

| HTTP | Code | Handling |
| --- | --- | --- |
| 400 | `invalid_request` | Correct malformed JSON, invalid fields, duplicated revision keys, or the date range. |
| 401 | `unauthorized` | Sign in again, reconnect, or pair with a fresh code when the device credential has been revoked. |
| 403 | `forbidden` | Access is outside credential scope or the operator write token is invalid. |
| 404 | `not_found` | Reload the list when the requested resource is unavailable. |
| 409 | `pairing_code_unavailable` | Ask the operator to issue a fresh QR code. |
| 409 | `stale_review` | Reload the current candidates and review version. |
| 409 | `checkpoint_not_in_review` | Reload the checkpoint's current outcome. |
| 413 | `batch_too_large` | Split the upload into smaller batches. |
| 503 | `temporarily_unavailable` | Retry when the service is available, using the same revision IDs. |

## Fixtures

The JSON fixtures use synthetic data. They group wire bodies by scenario so both clients can load the same examples.

| Fixture | OpenAPI schemas and expected behavior |
| --- | --- |
| [Pairing](fixtures/pairing.json) | `qr` matches `PairingQr`, `request` matches `PairingClaim`, and `response` matches `DeviceEnrollment`. |
| [Upload](fixtures/upload.json) | Submit `request` (`ReadingBatch`). The first response is `first_response` (`UploadResult`). Retrying the same request yields `retry_response`. `conflicting_request` comes from a second device and answers with `conflicting_response`, whose checkpoint is `needs_review`. |
| [Out-of-order revision](fixtures/upload-out-of-order.json) | After `current_request` is stored, send `late_request`. Its `late_response` acknowledges the older revision without replacing the active candidate. |
| [Conflict review](fixtures/review.json) | `list` is a `ConflictList` and `checkpoint` is a `CheckpointView`. Each entry in `requests` is an independent `ReviewRequest` for that snapshot. In a separate run, upload the second device's `intervening_upload` (`ReadingBatch`), then submit the original keep request and expect `stale_response` (`Problem`). |
| [Operator session](fixtures/session.json) | `request` matches `SignInRequest` and `response` matches `OperatorSession`. The session cookie is set with the response. |
| [Trends](fixtures/trends.json) | A `TrendSeries` demonstrating an accepted device reading, all three gap states, and a manual replacement. |
