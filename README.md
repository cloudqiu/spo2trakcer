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
| `docker-compose.yml` | The backend as a service of the local network, with its database in `data/` |

The backend is a Cargo workspace. Its domain crate holds the shared vocabulary and rules and depends on neither HTTP nor storage. The Docker Compose configuration lives at the repository root, so the backend can be started on demand.

## Android build

Open `android/` in Android Studio, or build from PowerShell with a supported JDK (17 or 21, or Android Studio's bundled JDK if compatible with Gradle 9.1), Android SDK Platform 36, and Build Tools 36.1.0. Set `JAVA_HOME` to the selected JDK and `ANDROID_HOME` to the SDK, or let Android Studio set the SDK path in the ignored `android/local.properties`.

```powershell
Set-Location android
.\gradlew.bat assembleDebug testDebugUnitTest
```

The wrapper pins Gradle 9.1.0 and verifies its distribution checksum. The debug APK is written to `android/app/build/outputs/apk/debug/app-debug.apk`. The app targets API 36 and supports Android 8.0 (API 26) and up. API 26 provides the `java.time` APIs used for checkpoint dates and time zones.

With an Android device or emulator connected, run `.\gradlew.bat connectedDebugAndroidTest` from `android/` to exercise Room against Android's SQLite. Room exports its versioned schema to `android/app/schemas/`. Commit schema snapshots with database changes.

### Release build

A release build is signed with the key of the person who owns the app, and the key never comes with the repository. Create one once, keep it outside the repository, and tell the build where it is:

```powershell
keytool -genkeypair -v -keystore $env:USERPROFILE\spo2-release.jks -alias spo2 -keyalg RSA -keysize 4096 -validity 10000
```

Copy `android/keystore.properties.example` to `android/keystore.properties` and fill in the values, or set the same names in the environment:

```properties
SPO2_KEYSTORE_PATH=C:\Users\<you>\spo2-release.jks
SPO2_KEYSTORE_PASSWORD=the password of the key store
SPO2_KEY_ALIAS=spo2
SPO2_KEY_PASSWORD=the password of the key
```

The settings file and every key are ignored by the repository. Then:

```powershell
Set-Location android
.\gradlew.bat assembleRelease
```

The signed APK is written to `android/app/build/outputs/apk/release/app-release.apk`. Without the settings of the key the build still works and stays unsigned (`app-release-unsigned.apk`), so a clone of the repository builds everywhere.

## Reminders

Each checkpoint has one reminder, off by default. Settings turns each one on or off independently and sets its time in the subject's tracking time zone. Changing a reminder replaces its previous schedule.

Reminders use inexact daily alarms, so Android may delay or batch them to save battery. A prompt opens that checkpoint's editor for the current tracking day. The schedule is rebuilt after a reboot, a clock change, a time-zone change, and each app start. If notification permission is denied, reminders stay scheduled but stay silent.

## Language

The app speaks English and Simplified Chinese. Settings has a language section with "Follow system", "English" and "简体中文". The choice belongs to the phone, so it survives a restart, and the app and the reminders follow it. The checkpoints keep their ids in every language, so a reading means the same thing to the backend whichever language the caregiver reads. The dashboard of the operator speaks the same two languages; it has a switch of its own, described in [Dashboard](#dashboard).

## Pairing a phone

The phone talks to the backend over the LAN, so it has to be paired with it first. The operator opens "Pair a phone" in the dashboard (`/dashboard/pairing`), which hands out a code and draws it as a QR code. The phone reads that code under "Pair with the backend" in Settings.

The page draws the payload of the contract itself, so the phone reads the very same code as the versioned API hands out. A code holds for five minutes and can be used once, and the page hands out a new one every time it is opened. For a run with several phones at once, `scripts/pairing-code.ps1` writes the codes and their QR codes into a directory.

The camera of the phone needs the permission to scan the code. The model of the scanner is part of the app, so a code is read without a download and without a connection to the internet.

The code carries the address of the backend, the fingerprint of its key and the claim itself. The phone checks the fingerprint against the key of the certificate of the backend and refuses a code of another backend, because the readings of the subject would go to the wrong place. A new code of the same backend at another address is accepted: the phone keeps its device and the readings that wait for an upload and only takes the new address.

The credential of the device is kept in the protected storage of the phone: every value is encrypted with a key of the keystore of the phone, so neither the credential nor the address lies in plain text on the disk.

```powershell
Set-Location android
.\gradlew.bat testDebugUnitTest --tests "io.github.cloudqiu.spo2tracker.domain.PairingTest"
.\gradlew.bat testDebugUnitTest --tests "io.github.cloudqiu.spo2tracker.application.PairingUseCasesTest"
.\gradlew.bat testDebugUnitTest --tests "io.github.cloudqiu.spo2tracker.adapters.pairing.QrPayloadParserTest"
```

The storage of the credential needs the keystore of the phone, so it is checked on a device or an emulator:

```powershell
Set-Location android
.\gradlew.bat connectedDebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.class=io.github.cloudqiu.spo2tracker.adapters.pairing.EncryptedPairingRepositoryTest
```

## Backfill

A caregiver who was away, or who simply forgot, can still record the days that have passed. History carries a "Log a past reading" button that opens the catch-up screen: one row per day of the last thirty days and one cell per checkpoint. A cell holds the reading of that day, or an empty frame for a day that has none. Tapping a cell opens the editor of that day with its measurement date already on it, so only the values are missing.

The days come from the readings the phone keeps, so the screen never offers a day of the future and never hides a reading the phone already holds. The checkpoint date of a reading that exists stays what it is, so a backfilled reading keeps its own day and a change of an old reading never moves it.

## Sending the readings

The readings wait on the phone until they are sent to the backend. Today and Settings show how many readings wait and how many the backend has taken, and a button sends them.

The phone sends the readings that wait in batches, with the credential it got when it paired. The backend answers one receipt per revision, and the phone forgets only the revisions the backend has taken. A refused revision and a revision the backend does not mention stay on the phone. A transfer that does not happen — no network, a backend that is down — changes nothing, so the next try sends the same readings with the same ids and the backend recognises them as the ones it already has.

```powershell
Set-Location android
.\gradlew.bat testDebugUnitTest --tests "io.github.cloudqiu.spo2tracker.application.UploadUseCasesTest"
.\gradlew.bat testDebugUnitTest --tests "io.github.cloudqiu.spo2tracker.adapters.upload.UploadPayloadTest"
```

The outbox of the phone lives in its own database, so it is checked on a device or an emulator:

```powershell
Set-Location android
.\gradlew.bat connectedDebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.class=io.github.cloudqiu.spo2tracker.adapters.persistence.PendingUploadRepositoryTest
```

## Acceptance run

The [runbook](docs/runbook.md) holds the checklist of the two-phone workflow, the result of the acceptance run of this repository, the troubles of a normal LAN and the two languages of the app.

The steps that need two physical phones and the real network of a home, among them the camera that reads the code of the pairing, are in [the manual test](docs/manual-test.md).

The checks of the checklist are repeatable. The scenario of the backend is a test of the repository, the scenario of the phone is a test of the repository, and the harness of the run puts the two together:

```powershell
cargo test --manifest-path backend\Cargo.toml --test two_phones

Set-Location android
.\gradlew.bat connectedDebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.class=io.github.cloudqiu.spo2tracker.acceptance.LanAcceptanceTest
Set-Location ..

.\scripts\acceptance\acceptance.ps1
```

The last command starts the backend of the run on the address of the local network with a database of its own, issues a pairing code for every phone of the run, renders every code as a QR code, pairs the phones with the code, runs the scenario of the phone against the running backend and writes the result of every check into `.acceptance/report-<mode>.json`. The mode `fresh` starts with an empty database and with an app that was never paired, the mode `upgrade` keeps the database of the run and the data of the phones.

The run needs the port of the backend free, so the service of the operator has to be stopped first:

```powershell
docker compose stop backend
```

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

The service speaks HTTPS only. It issues its own certificate for the address it advertises, so a phone can check that it reached the backend it was told to trust, and it keeps that identity in the database, so a new container with the same database keeps it. A certificate of a certificate authority, one that a browser accepts without a warning, is read from two files instead: see [a certificate the phones already trust](#a-certificate-the-phones-already-trust).

| Variable | Meaning |
| --- | --- |
| `SPO2_BIND_ADDRESS` | The address the listener binds, `127.0.0.1:8080` by default. |
| `SPO2_ADVERTISED_HOST` | The host the phones and the dashboard are told to reach. It follows the bind address, and it has to be set when the listener binds every address. The start script of the repository writes it. |
| `SPO2_DATABASE_PATH` | The SQLite file, `data/spo2-tracker.sqlite3` by default. |
| `SPO2_LOG_FILTER` | The tracing filter, `info` by default. |
| `SPO2_ADMIN_USERNAME` | The name the operator signs in with, `operator` by default. |
| `SPO2_ADMIN_PASSWORD` | The operator password, at least twelve characters. Without it the dashboard stays closed. |
| `SPO2_SUBJECT_TIME_ZONE` | The IANA time zone of the tracked person, `UTC` by default. It decides which day a reading belongs to. |
| `SPO2_TLS_CERTIFICATE_PATH` | The certificate the listener serves, with `SPO2_TLS_PRIVATE_KEY_PATH`, when a client on the host keeps it current. Empty by default, so the service issues its own. |

The service creates the database file and its directory when they are missing.

The domain crate compiles on its own, so the rules never depend on the transport or the database:

```powershell
cargo build -p spo2-tracker-domain
```

## Running the backend with Docker Compose

The service can run as a container, so the machine that keeps the data needs no Rust toolchain. `backend/Dockerfile` builds the backend in one stage with the pinned toolchain and copies the binary into a small image that carries the trust store, a client for the readiness probe and the SQLite command line. `docker-compose.yml` at the repository root starts the service, publishes it on the port of the `.env` file and keeps its database in `data/`.

### Prepare the settings

The settings live in a `.env` file next to the compose file. It holds the password of the operator, so it is never committed, and `.env.example` is the template for it.

```powershell
Copy-Item .env.example .env
.\scripts\lan-address.ps1
```

The script finds the address of the local network and writes it as `SPO2_ADVERTISED_HOST`. It looks at the adapters of real hardware only, so the virtual adapters of Docker, Hyper-V, VMware and VirtualBox and the tunnel of a proxy are left out. An address that is already in the `.env` file is a manual override and stays as it is; `.\scripts\lan-address.ps1 -Force` replaces it with the detected one. `scripts/lan-address.sh` does the same on Linux and macOS. The start script below runs the same detection on every start, so a start through it cannot advertise an address that is not there any more.

The address is not optional: the listener binds every address of the container, and the phones need an address they can reach. Without it the service refuses to start and says so.

Set the password of the operator in the `.env` file before the first start. It needs at least twelve characters, and without it the dashboard stays closed:

```
SPO2_ADMIN_PASSWORD=a long pass phrase
```

### Start the service

```powershell
.\scripts\start-backend.ps1
```

The script detects the address of the LAN, writes it into the `.env` file when it differs from the one that is there, starts the container with Docker Compose and waits until the service answers its readiness probe. It then prints the address the phones are told to reach, and it warns when that address changed since the last start. A value that is set by hand and is not a plain address, a name for example, stays as it is: the script only refreshes an address. `-Build` builds the image before it starts, for a start after the code changed:

```powershell
.\scripts\start-backend.ps1 -Build
```

`docker compose up -d --build` starts the same service without the refresh of the address, for a machine whose address is fixed.

The container listens on every address of the container and the host publishes the same port, so the address in the QR code names the port a phone can reach. The service needs a moment to apply the migrations and to issue its certificate, and the log names the address it publishes:

```powershell
docker compose logs -f backend
curl.exe -k https://127.0.0.1:8443/ready
```

The loopback is enough on the machine of the backend, because Docker Desktop does not send the traffic of its own host to the published address of a container. The certificate of the service is its own, so a client has to accept it, and `curl` does that with `-k`. A phone does not need to: it checks the fingerprint of the QR code against the certificate of the service.

The QR code of a pairing code carries the address of the LAN, for example `https://192.168.0.107:8443/api/v1`. The address comes from DHCP unless the router keeps it for the machine, so it can change between two starts, and a code that was issued before the change names an address that is not there any more. The start script above refreshes it on every start; after a start by hand, `.\scripts\lan-address.ps1 -Force` and a restart do the same. Either way, issue a fresh pairing code after the change. The service keeps its identity in the database, so a phone that is paired already only needs the new address.

### A certificate the phones already trust

The certificate the service issues for itself is enough for the phone, which pins the key of the code it was paired with, and for `curl -k`, but a browser shows a warning for it. A certificate of Let's Encrypt is free and removes the warning. An authority issues certificates for names only, never for an address of a private network, so the backend is published under a name, and the name points at the address of the LAN.

A subdomain of [DuckDNS](https://www.duckdns.org/) is free, and its zone answers the challenge of the authority without a public address of the machine:

1. Sign in at duckdns.org, create a subdomain, for example `spo2-home`, and copy the token of the account. Write the token as the only line of `certs/duckdns.token`. The directory is not committed, and the token never passes a command line.
2. Set the name as the address of the service in `.env`. The start script keeps a name that is set by hand, because it only refreshes an address:

   ```
   SPO2_ADVERTISED_HOST=spo2-home.duckdns.org
   ```

3. Obtain the certificate, which restarts the service with it:

   ```powershell
   .\scripts\certificate.ps1
   ```

The script takes the key of the instance out of the database and asks the authority for a certificate for that key, so the fingerprint of the key in the pairing code does not change: a phone that is paired keeps trusting the service, and a fresh pairing code only hands over the new name. The script then checks that the certificate covers the name and carries that key, writes `certs/fullchain.pem` and `certs/instance.key`, and names them in `.env` as `SPO2_TLS_CERTIFICATE_PATH` and `SPO2_TLS_PRIVATE_KEY_PATH`. Those are the paths inside the container, where the `certs` directory of the host is mounted read-only. Without them the service issues its own certificate, as it did before.

The client of the authority is [lego](https://github.com/go-acme/lego), which the script downloads into `certs/bin` on the first run. A renewal is the same command: the client renews from 63 days before the certificate expires, and `-Force` renews before that. The service reads the two files when it starts, so a new certificate is served after a restart, which the script does; a run that changed nothing leaves the service running.

`scripts/renew-certificate.ps1` runs that command and appends what happened to `certs/renewal.log`, so a renewal that failed is read afterwards. The task that calls it belongs to the machine, and a run every four weeks never misses the window of 63 days. On a machine behind a proxy the task names it, because a task has no shell environment to inherit:

    pwsh -NoProfile -File scripts\renew-certificate.ps1 -Proxy http://127.0.0.1:7897

The service is published on the port of the listener and on 443, so a browser that is given the name alone reaches it. On the machine that runs the container the name is also put into the `hosts` file, as `127.0.0.1 spo2-tracker.duckdns.org`: the host cannot reach its own published address of the network, and there the name would otherwise leave through the tunnel of a proxy.

The record of DuckDNS has to carry the address of the local network, because that is where the name resolves. `.\scripts\update-duckdns.ps1` sends the detected address, and the start script runs it on every start while `certs/duckdns.token` is there, so a name follows DHCP like the address itself. Behind a proxy `HTTPS_PROXY` has to name it, because duckdns.org is not reachable directly from such a machine.

The name appears in the public logs of the certificate authority, and it resolves to an address of the private network, so the service stays unreachable from the internet.

### Stop the service

```powershell
docker compose stop
```

The container stops and the data stays in `data/`. `docker compose down` removes the container and the network and leaves the data alone as well. `docker compose up -d --force-recreate` replaces the container with a new one, and the readings, the decisions, the migration history and the identity of the service stay, because all of them live in the database of `data/`.

On a Linux host the container runs as the user `10001`, so the `data` directory has to belong to that user, or to the account named by `SPO2_UID` and `SPO2_GID` in the `.env` file.

### The firewall of the host

The ports of the service have to be open for the phones on the network: the port of the listener, and 443 for a browser that is given the name alone. On Windows the firewall of the system and the firewall of the virtual machine of Docker Desktop both block the traffic that comes from the network by default, so the ports are opened with two commands in a PowerShell that runs as administrator:

```powershell
New-NetFirewallRule -DisplayName 'SpO2 tracker backend' -Direction Inbound -Action Allow -Protocol TCP -LocalPort 443,8443 -Profile Any
New-NetFirewallHyperVRule -DisplayName 'SpO2 tracker backend' -VMCreatorId '{40E0AC32-46A5-438A-A0B2-2B479E8F2E90}' -Direction Inbound -Action Allow -Protocol TCP -LocalPorts 443,8443
```

The first command opens the port in the firewall of the system and the second one in the firewall of the virtual machine of the Windows Subsystem for Linux, which holds the published port. When the second command is refused, the whole virtual machine can be opened instead, which is wider than the port alone:

```powershell
Set-NetFirewallHyperVVMSetting -Name '{40E0AC32-46A5-438A-A0B2-2B479E8F2E90}' -DefaultInboundAction Allow
```

On a Linux host the ports are opened with `sudo ufw allow 8443/tcp` and `sudo ufw allow 443/tcp`.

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
| `GET /dashboard/review/{checkpoint_record_id}` | One checkpoint with its versions side by side, its decisions and its three actions. |
| `GET /dashboard/review/{checkpoint_record_id}/discard` | The confirmation of a discard, before anything is written. |
| `GET /dashboard/pairing` | The pairing code of the contract, drawn as a QR code for a phone. |
| `GET /dashboard/language?to=en\|zh\|auto` | The switch of the language: remembers the choice, or hands it back to the browser. |
| `POST /dashboard/sign-in` | The sign-in form. |

The page of a checkpoint lays every version of that piece of data side by side: one column per version and one row per field — the saturation, the heart rate, the moment it was measured, the moment the backend received it and the revision number. The version is headed by the phone it came from, and a version that arrived after the last decision is marked, so the reviewer sees why the checkpoint asked again.

The fields the versions disagree on are marked in the row, and a version whose value stands out — one that fewer than half of the versions share — is marked in its cell. The operator picks the version that is right with a radio button and keeps it with one button; the other versions stay in the history of the checkpoint. The list of the checkpoints that wait names the versions of every one of them with their source and their values, so the operator sees what conflicts before opening the page.

The operator resolves a checkpoint with one of three actions: keep one of the versions, enter a replacement, or discard all of them. Discarding asks first, and the confirmation names the checkpoint, its day and the values it discards. The readings stay in the history of the checkpoint and in the database; the checkpoint itself becomes a gap.

Every decision names the review version the page was loaded with. A decision against a page that went out of date is refused with a page that explains it and shows the readings again, so the operator decides again on the current state. The history of a checkpoint shows the decisions with their reviewer, their moment and the values they acted on.

The dashboard speaks English and Simplified Chinese. Every page carries a switch in its header with "Follow the browser", "English" and "简体中文": a page follows the `Accept-Language` header until the operator chooses a language, and the choice is remembered in a cookie of the dashboard, so the next page keeps it. The words live in one catalog of the HTTP adapter (`backend/src/adapters/http/text.rs`), and both languages fill the same fields, so a message cannot exist in one language only.

The pages are keyboard-first: the first key press reaches a link that skips to the content, the actions are real buttons, the fields have labels, the focus is visible and nothing needs a pointer.

The whole look of the pages lives in one stylesheet, `backend/static/dashboard.css`. It follows the theme of the browser, so the pages are light or dark with it, and the tables of the readings scroll sideways on a narrow screen instead of breaking the page.

The session cookie and a form token protect the pages. The token of a form is derived from the session token, so the server can render it into the page while the database keeps only hashes of the credentials. The versioned API keeps its own write token in the `X-CSRF-Token` header, and both are checked against the session they belong to.

```powershell
cargo test --test dashboard_api
```

## Trends

The dashboard shows the trend of the checkpoints with `GET /dashboard/trends?from=&through=&checkpoint=`. That filter narrows the range of tracking days and the checkpoint of the graphs, and the page answers with two graphs and a table of the exact values. The table carries a filter of its own — `values_from`, `values_through` and `values_checkpoint` — and `page` walks through it, 25 rows at a time. A filter the page cannot read falls back to the filter of the graphs and says why, and the links of the pages keep both filters.

| Where | What it shows |
| --- | --- |
| The saturation | The accepted saturation of every day, one series per checkpoint. |
| The heart rate | The accepted heart rate of every day. |
| The values | Every checkpoint of its own filter with its exact values, the moment it was measured, its source and its state, 25 rows per page. |

The outcome of a checkpoint comes from the same derivation the review uses, so the graphs and the review always answer the same about a checkpoint. A reading that a phone sent and a replacement that the operator entered are both values of the trend. A day whose checkpoint waits for a decision breaks the line and is marked under the day. A discarded checkpoint is a gap as well and is left out of the graphs, but it stays in the table with its state.

The graphs are drawn by Chart.js 4.6.3, which ships with the backend in `backend/static/chart.umd.js` under the MIT license; the license texts are in `backend/static/CHARTJS-LICENSE.txt`. The page asks for nothing from the internet, so the graphs work on a network without one. Both filters are plain forms that the backend answers, and the pages of the table are plain links, so the page works without a script as well.

The QR code of the pairing page is drawn by QR Code Generator 2.0.4, which ships with the backend in `backend/static/qrcode.js` under the MIT license; its license text is in `backend/static/QRCODE-GENERATOR-LICENSE.txt`.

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

## Backup and restore

The database is one SQLite file, so a backup is a copy of it. The copy is made by SQLite itself while the service runs, so it is a consistent copy and not a file that was written half way:

```powershell
docker compose exec backend sqlite3 /data/spo2-tracker.sqlite3 ".backup '/tmp/spo2-tracker-backup.sqlite3'"
New-Item -ItemType Directory -Force backups
docker compose cp backend:/tmp/spo2-tracker-backup.sqlite3 ./backups/spo2-tracker-2026-12-06.sqlite3
```

The file is copied to the host by the Docker client, so the backup belongs to the account of the host and is readable without the container.

Restoring a backup replaces the database of the service, so the service is stopped first:

```powershell
docker compose stop backend
docker compose cp ./backups/spo2-tracker-2026-12-06.sqlite3 backend:/data/spo2-tracker.sqlite3
docker compose run --rm --no-deps --user root --entrypoint sh backend -c "rm -f /data/spo2-tracker.sqlite3-wal /data/spo2-tracker.sqlite3-shm && chown 10001:10001 /data/spo2-tracker.sqlite3"
docker compose start backend
```

The copy replaces the file, drops the write-ahead log of the old database and gives the file back to the user of the service. The service applies the migrations it is missing when it starts again, so a backup of an older version can be restored as well.

The identity of the service lives in the database too, so a restored backup keeps the same instance, the same certificate and the same pairing codes of the backup.

## Architecture

The project follows Domain-Driven Design and Hexagonal Architecture. Capture, transfer, reconciliation, and trends use the vocabulary in the [domain contract](docs/domain.md). Domain code owns domain rules, and application code coordinates use cases through ports. Compose, Room, HTTP, Axum, SQLx, and the dashboard are adapters at those boundaries.

Codex and DeepSeek Harness use [AGENTS.md](AGENTS.md). Claude Code loads the same guidance through [CLAUDE.md](CLAUDE.md).
