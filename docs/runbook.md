# The runbook of the LAN setup

This runbook is the companion of the [README](../README.md) for the operator of a
LAN setup. The README describes every part of the tracker: the backend, the app,
the contract, the dashboard and the backup. This runbook holds

- the checklist of the two-phone workflow and the result of the acceptance run
  of this repository,
- the test with two physical phones and the real network of a home, which a
  human does, in [the manual test](manual-test.md),
- the troubles that a normal LAN causes and what to do about them,
- the two languages of the app.

## The workflow

Two caregivers record one person from two phones. Every phone keeps its own
readings until they are sent to the backend of the LAN, and the backend shows
the combined trends of the subject. A caregiver may record a value that another
caregiver recorded differently; the backend asks the operator to decide, and the
operator keeps one of the values, enters a value of their own or discards all
of them.

The parts of the workflow that belong to one phone are the capture of a reading,
the outbox that waits for the backend and the pairing of the phone. The parts
that belong to the backend are the reconciliation of the candidates and the
trends.

## What a run needs

| Thing | Why |
| --- | --- |
| A machine on the LAN that runs the backend | It holds the readings of the subject and the dashboard of the operator. |
| One phone per caregiver | Every phone keeps its own readings until they are sent. |
| The operator of the dashboard | It issues the pairing codes and decides about the readings that disagree. |

The backend speaks HTTPS only and issues its own certificate, so a phone
trusts the backend it paired with and nothing else. A phone that is on a
different network than the backend cannot reach it, so both have to be on the
same LAN.

## The fresh setup

A fresh setup starts with an empty database and an app that was never paired.

1. **Prepare the machine of the backend.** Copy the settings and let the script
   of the repository write the address of the LAN into them:

   ```powershell
   Copy-Item .env.example .env
   .\scripts\lan-address.ps1
   ```

   The address is not optional: the phones need an address they can reach.

2. **Start the backend.** The container is the documented way, and the script of
   the repository starts it, refreshes the address of the LAN and waits until
   the service answers:

   ```powershell
   .\scripts\start-backend.ps1 -Build
   ```

   The script prints the address the phones are told to reach, and it warns when
   that address changed since the last start. `-Build` builds the image again,
   for a start after the code changed. The log of the service names the address
   it publishes, and the loopback answers before a phone does:

   ```powershell
   docker compose logs -f backend
   curl.exe -k https://127.0.0.1:8443/ready
   ```

   The certificate of the service is its own, so a client has to accept it and
   `curl` does that with `-k`. A phone does not need to: it checks the
   fingerprint of the QR code against the certificate of the service.

3. **Open the port of the LAN.** The firewall of the host blocks the traffic
   that comes from the network, so the port of the service is opened with two
   commands in a PowerShell that runs as administrator:

   ```powershell
   New-NetFirewallRule -DisplayName 'SpO2 tracker backend' -Direction Inbound -Action Allow -Protocol TCP -LocalPort 8443 -Profile Any
   New-NetFirewallHyperVRule -DisplayName 'SpO2 tracker backend' -VMCreatorId '{40E0AC32-46A5-438A-A0B2-2B479E8F2E90}' -Direction Inbound -Action Allow -Protocol TCP -LocalPorts 8443
   ```

   The first command opens the port in the firewall of the system and the second
   one in the firewall of the virtual machine of the Windows Subsystem for
   Linux, which holds the published port of the container.

4. **Issue a pairing code for every phone.** The operator signs in at
   `https://<the address of the LAN>:8443/dashboard/sign-in` and opens
   `/dashboard/pairing`, which draws the payload of the contract as a QR code.
   The script below asks the service for the same payload, for a run with
   several phones at once:

   ```powershell
   $session = New-Object Microsoft.PowerShell.Commands.WebRequestSession
   $body = @{ username = 'operator'; password = $env:SPO2_ADMIN_PASSWORD } | ConvertTo-Json
   $answer = Invoke-RestMethod -Uri https://127.0.0.1:8443/api/v1/admin/sessions `
       -Method Post -ContentType 'application/json' -Body $body -SessionVariable session -SkipCertificateCheck
   $payload = Invoke-RestMethod -Uri https://127.0.0.1:8443/api/v1/admin/pairing-codes `
       -Method Post -WebSession $session -Headers @{ 'x-csrf-token' = $answer.csrf_token } -SkipCertificateCheck
   $payload | ConvertTo-Json -Compress
   ```

   The payload carries the address of the backend, the fingerprint of its key,
   the claim itself and the moment the code expires. A code holds for five
   minutes and can be used once, so every phone gets a code of its own.

5. **Pair every phone.** The caregiver opens "Settings" and "Pair with the
   backend" on the phone and holds the camera on the code. The phone checks the
   fingerprint of the code against the certificate of the backend, keeps the
   credential in the keystore of the phone and shows the address it is paired
   with.

6. **Record and send.** The caregiver records a reading on "Today" and taps
   "Send the readings". The phone shows how many readings wait for the backend
   and how many the backend has taken.

7. **Look at the trends.** The operator opens "Trends" of the dashboard and
   sees the values of the days, the gaps and the checkpoints that wait for a
   decision.

## An upgrade or a restart

Nothing of the workflow has to be done again after an upgrade of the app or a
restart of the backend.

| What was restarted | What happens | What to do |
| --- | --- | --- |
| The backend | The container starts again with the same database, the same identity and the same certificate. | Nothing. A phone that is paired keeps its credential. |
| The app of a phone | The readings of the phone are in its own database and the credential of the phone is in its keystore. | Nothing. The phone shows its readings and sends them again when it is asked. |
| The machine of the backend | The address of the LAN may change. | Run `.\scripts\start-backend.ps1`, which refreshes the address and restarts the service, then issue a fresh code for every phone. A code of the same backend at the new address keeps the device of the phone and the readings that wait. |

The identity of the backend lives in its database, so a new container with the
same database keeps the same certificate and the same pairing codes.

## The checklist of the workflow

Every check of the list is repeatable. The scenario of the backend is a test of
the repository, the scenario of the phone is a test of the repository, and the
harness of the run puts the two together.

| # | Check | How it is checked | A fresh setup | An upgrade or a restart |
| --- | --- | --- | --- | --- |
| 1 | The backend starts on the address of the LAN and answers. | The harness waits for `/ready`. | passed | passed |
| 2 | The operator signs in and issues a pairing code for every phone. | The harness signs in and asks for the codes. | passed | passed |
| 3 | The payload of a code becomes a QR code. | The harness renders the payload of the contract as an image. | passed | passed |
| 4 | The app is on every phone of the run. | A fresh run installs the app on an empty phone, an upgrade updates the app of the phone. | passed | passed, the app kept its readings and its pairing |
| 5 | The phone opens the pairing and the camera of the phone runs. | The harness opens the pairing and puts the code on the wall of the virtual scene of the camera. | passed | passed |
| 6 | The scanner of the app reads the code of the dashboard. | The scanner of the app reads the QR code of the payload of the contract. | passed | passed |
| 7 | The phone pairs and keeps the credential in its keystore. | The phone claims the code and reads its registration again. | passed | passed |
| 8 | The code of another backend is refused. | The phone is given a code with another fingerprint. | passed | passed |
| 9 | A reading that waits for the backend survives the restart of the phone. | The phone saves a reading while the backend is down and opens its database again. | passed | passed |
| 10 | The backend takes the reading. | The phone sends the reading and the backend answers `stored`. | passed | passed |
| 11 | A repeated upload adds no duplicate. | The phone sends the very same revision again and the backend answers `duplicate`. | passed | passed |
| 12 | Two phones disagree and the checkpoint waits for a decision. | The scenario of the backend sends two different values for one checkpoint. | passed | passed |
| 13 | All three outcomes of a review appear in the trends. | The scenario of the backend keeps a candidate, discards the candidates and enters a replacement, and the trends answer with `accepted`, `discarded` and `accepted` with the source `manual`. | passed | passed |
| 14 | The whole workflow survives a restart of the backend. | The scenario of the backend opens the database again and finds the same readings and the same decisions. | passed | passed |
| 15 | The app speaks English and Simplified Chinese. | The harness switches the language of the phone and takes a screenshot of both. | passed | passed |

The checks 12, 13 and 14 are the scenario of the backend, the checks 6 to 11
are the scenario of the phone, and the rest is the harness of the run. The
harness counts 12 checks of its own and answers with the outcome of the two
scenarios as it runs them.

### The result of the run

The run of this repository was made on a machine of a LAN with the address
`192.168.0.111`, with two emulators of the image `Medium_Phone_API_36.1` as
the two phones, and with the backend of the repository as a service of the LAN.

| Run | Result |
| --- | --- |
| A fresh setup, `-Mode fresh` | 12 of 12 checks passed |
| An upgrade of the same setup, `-Mode upgrade` | 12 of 12 checks passed |

The fresh run started with an empty database and with an app that was never
paired. The upgrade run took the database of the fresh run, started the backend
again with it and updated the app of the phones without touching their data, so
the days of the fresh run were still in the trends of the upgrade run.

Both runs answered with the same state of the days: 61 days of the trends, 1 of
them carries a reading and 0 of them wait for a decision. The reading is the one
the phone of the test sent, and it was still there after the upgrade of the app.

The evidence of the run is in the work directory of the run: the report of every
check in `.acceptance/report-fresh.json` and `.acceptance/report-upgrade.json`,
the outcome of the instrumented tests in `.acceptance/instrumented-*.txt` and a
screenshot of every step in `.acceptance/screenshots/`.

### The commands of the checks

```powershell
# The scenario of the backend: two phones, a repeated upload, the three
# outcomes of a review and a restart of the service.
cargo test --manifest-path backend\Cargo.toml --test two_phones

# The scenario of the phone, against a backend that runs on the LAN. The
# payload of the pairing code comes from the operator as the base64 of the
# JSON of the contract.
Set-Location android
.\gradlew.bat connectedDebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.class=io.github.cloudqiu.spo2tracker.acceptance.LanAcceptanceTest

# The scanner of the app reads the code of the dashboard.
.\gradlew.bat connectedDebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.class=io.github.cloudqiu.spo2tracker.acceptance.QrCodeReaderTest

# The whole run: the backend, the codes, the QR codes, the phones, the tests
# and the report.
.\scripts\acceptance\acceptance.ps1 -Mode fresh
.\scripts\acceptance\acceptance.ps1 -Mode upgrade
```

The harness needs the port of the backend free, so the service of the operator
has to be stopped first:

```powershell
docker compose stop backend
```

The run writes its report into `.acceptance/report-<mode>.json` and takes a
screenshot of every step into `.acceptance/screenshots/`.

## The troubles of a LAN

| What the caregiver sees | Why | What to do |
| --- | --- | --- |
| "The backend could not be reached" when the phone sends its readings. | The phone is not on the same network as the backend, or the port is closed. | Check that the phone is on the LAN of the backend and that the firewall of the host opens the port. |
| "This QR code belongs to another backend." | The code was issued by another backend, or the service was replaced by a new one with a new identity. | Issue a fresh code of the backend of the LAN. |
| "This QR code has expired." | A code holds for five minutes. | Issue a fresh code. |
| "This QR code was already used or has expired." | The code was claimed already, or the phone was paired with it before. | Issue a fresh code for every phone. |
| The pairing works, but the readings never arrive. | The address of the backend changed, or the backend is not running. | Check the address in the code and the state of the service with `/ready`. |
| The dashboard asks for the password again. | The password of the operator changed, or the service started with a new database. | Set `SPO2_ADMIN_PASSWORD` in the `.env` file and start the service again. |
| The graphs of the dashboard stay empty. | The phone has not sent its readings yet, or the days of the range carry no checkpoint. | Send the readings on the phone and widen the range of the filter. |
| The phone is paired, but the readings wait for ever. | The credential of the phone was revoked, or the service was replaced by one with a new identity. | Pair the phone again with a fresh code. |

Two troubles of the LAN are worth their own note:

- **The address of the machine changes.** The service tells the phones an
  address, and a phone that cannot reach it keeps its readings. Run
  `.\scripts\start-backend.ps1`, which refreshes the address and restarts the
  service, and issue a fresh code. The phone keeps its device and the readings
  that wait, because the fingerprint of the key of the service did not change.
- **The port of the service is closed.** The firewall of the host blocks the
  traffic that comes from the network. On Windows both the firewall of the
  system and the firewall of the virtual machine of the Windows Subsystem for
  Linux have to be opened, on Linux `sudo ufw allow 8443/tcp` is enough.

## The two languages

The app speaks English and Simplified Chinese. Settings has a language section
with "Follow system", "English" and "简体中文". The choice belongs to the phone,
so it survives a restart, and the app and the reminders follow it.

| What changes with the language | What does not change |
| --- | --- |
| The texts of the app, of the settings, of the reminders and of the dashboard. | The ids of the checkpoints: `morning_quiet`, `lunchtime`, `movement`, `sleep_time`. |
| The dates and the times of the readings. | The readings themselves and the way they are sent. |
| The names the languages give themselves. | The pairing and the credential of the phone. |

A caregiver may read in one language and the other in another language: the
backend stores the readings and not the language they were entered in, so a
reading means the same thing to the reviewer whichever language it was
recorded in.

The dashboard speaks the same two languages, and it chooses for itself: its
header carries a switch with "Follow the browser", "English" and "简体中文".
Without a choice the pages follow the `Accept-Language` header of the browser,
and a choice is remembered in a cookie of the dashboard, so it touches neither
the app nor the readings.

## What was not checked here

The acceptance run of this repository used two emulators instead of two
physical phones. The camera of an emulator shows the room of the virtual scene,
and the code of the pairing on its wall stands too far away to be read, so the
run did not scan a code with the camera of an emulator. The camera of the phone
came up on the screen of the phone and the screenshots of the run show it, and
the scanner of the app read the code of the dashboard, but the reading of a
code by the camera of a physical phone is the one step of the workflow that the
run could not do.

The run checked the backend of the repository as a service of the LAN, not the
container of the Docker Compose file, because the run needs the port of the
service free. The container carries the same service and the same settings, so
the only difference of the two is the way the service is started.