# The manual test of the two-phone workflow

This runbook is for the test that needs a human, two physical phones and the
real network of a home. The automated run of the repository covered everything
that a machine can do with emulators. One step of the workflow cannot be done
that way: **a phone that reads the code of the pairing with its own camera**.
This runbook walks that step and the rest of the workflow on real phones, and
ends with a sheet to write the result down.

You do the run yourself: every step below says what to press, what to watch
for and what it proves.

## What this run adds to the automated one

| | The automated run | This run |
| --- | --- | --- |
| The camera of a phone reads the code of the pairing | no, the code on the wall of a virtual scene stands too far away | **yes, with the camera of a real phone** |
| The network | the address of the machine on the local network, through the loopback of the host | the real Wi-Fi of the house, through the router |
| The certificate | the certificate of the service, checked by the fingerprint of the code | the certificate of the service, seen by a browser and by the phone |
| The clock | the clock of the machine | the clock of the phone, which decides whether a code is expired |
| The two phones | two emulators | two physical phones, one for each caregiver |

Everything else is already covered by the automated run, so this run does not
repeat it for the sake of it: the checklist of this runbook points at the check
of the runbook of the LAN setup that it repeats.

## What you need

| Thing | Why |
| --- | --- |
| The machine of the backend | It holds the readings of the subject and the dashboard of the operator. |
| Two physical phones | One phone per caregiver. Android 8.0 (API 26) or newer. |
| One Wi-Fi network | The phones and the machine have to be on it, and the router must not separate them. |
| A USB cable, or a way to move the APK | To put the app on the phones. |
| The password of the operator | It is in the `.env` file of the repository. |

The app scans the code of the pairing with the scanner of Android that is part
of the app itself, so the phone needs **no Google Play Services** and no
download. The phone does need the camera permission, and it asks for it.

## Part 0: the machine, before the phones

### 0.1 The address of the network

```powershell
cd C:\Users\zhenz\Documents\src\spo2trakcer
.\scripts\lan-address.ps1
```

The script writes the address of the machine into the `.env` file. An address
that is already in the file stays as it is, so read what it prints: if it says
that the file keeps another address, run it with `-Force` when that address is
the right one. The address is the one the phones will reach, so it has to be
the address of the machine on *this* network.

### 0.2 The service

```powershell
.\scripts\start-backend.ps1 -Build
docker compose logs -f backend
```

The script detects the address of the network, writes it into the `.env`
file, starts the container and waits until the service answers its readiness
probe. It prints the address the phones are told to reach, and it says so when
that address changed since the last start. The log of the service names the
address it publishes:

```
SpO₂ tracker backend listening address=0.0.0.0:8443 advertised_host=192.168.0.109
```

### 0.3 The readiness of the service

```powershell
curl.exe -k https://127.0.0.1:8443/ready
```

The answer is `{"status":"ready"}`. The `-k` is needed because the service has
its own certificate; a browser asks the same question and asks to accept the
certificate first.

### 0.4 The port of the firewall

The firewall of the host blocks the traffic that comes from the network. Open
the port once, in a PowerShell that runs as administrator:

```powershell
New-NetFirewallRule -DisplayName 'SpO2 tracker backend' -Direction Inbound -Action Allow -Protocol TCP -LocalPort 8443 -Profile Any
New-NetFirewallHyperVRule -DisplayName 'SpO2 tracker backend' -VMCreatorId '{40E0AC32-46A5-438A-A0B2-2B479E8F2E90}' -Direction Inbound -Action Allow -Protocol TCP -LocalPorts 8443
```

### 0.5 The check that saves the whole run

Open the browser of **one phone** and go to
`https://<the address of the machine>:8443/ready`. The browser warns about the
certificate of the service; choose to go on. The answer is
`{"status":"ready"}`.

This one step proves that the phone and the machine can talk to each other over
the real network. If it fails, stop here and read the troubles at the end of
this runbook; nothing else will work until it passes. If it passes, the phone
can reach the backend.

## Part 1: the app on the phones

### 1.1 Build the app

```powershell
cd C:\Users\zhenz\Documents\src\spo2trakcer\android
.\gradlew.bat :app:assembleDebug
```

The APK is at `android\app\build\outputs\apk\debug\app-debug.apk`.

### 1.2 Put it on both phones

With a cable and USB debugging on:

```powershell
adb install -r C:\Users\zhenz\Documents\src\spo2trakcer\android\app\build\outputs\apk\debug\app-debug.apk
```

Without a cable: copy the APK to the phone and open it there. The phone asks
whether the source may install apps; allow it once.

Open the app on both phones. It shows the tabs "Today", "History" and
"Settings", and it asks for the notifications.

## Part 2: pairing with the camera

This is the step the automated run could not do.

### 2.1 Issue a code and draw it

The dashboard has the page for it: open
`https://<the address of the LAN>:8443/dashboard/pairing` after signing in,
and the page draws the code of the contract as a QR code. It hands out a new
code every time it is opened, so open it when the phone is ready.

For two phones at once, the script writes the codes and their QR codes into a
directory:

```powershell
cd C:\Users\zhenz\Documents\src\spo2trakcer
.\scripts\pairing-code.ps1 -Count 2
```

The script signs the operator in, asks the service for two codes and writes two
QR codes: `.acceptance\pairing-1.png` and `.acceptance\pairing-2.png`. Open
the first one on the screen of the machine, **full size**, and turn the screen
towards the phone.

A code holds for five minutes and can be used once. If the scan fails because
the code is old, issue a new one and scan again.

### 2.2 Pair the first phone

1. On the phone: "Settings" -> "Pair with the backend".
2. The camera opens and asks for the permission: "Allow the camera".
3. Hold the camera on the code. The phone reads the code itself, it does not
   need the text of the payload.
4. The phone says "Pairing with the backend..." and then "Paired with
   https://<the address of the machine>:8443/api/v1".
5. Give the phone its name in "Name of this phone". The name is what the
   dashboard shows next to the readings of this phone, so use "Phone A" and
   "Phone B".

### 2.3 Pair the second phone

Do the same with the second QR code, `.acceptance\pairing-2.png`, on the second
phone. Use a code of its own: a code can be used once.

### 2.4 What to check

| Check | What to watch for |
| --- | --- |
| The camera opens | The preview of the camera comes up and the permission is asked once. |
| The code is read | The phone goes on to "Pairing with the backend..." without any typing. |
| The phone is paired | "Paired with https://..." and the name of the phone. |
| The pairing survives | Force the app to stop (the list of running apps), open it again: the phone still shows the address it is paired with. |

## Part 3: a reading reaches the backend

### 3.1 Record a reading on phone A

1. "Today" -> "Morning quiet" -> "Log".
2. Fill in "SpO2 (%)" with 96 and "Heart rate (bpm)" with 70, and save.
3. The checkpoint shows 96% and 70 bpm, and "1 of 4 checkpoints logged".

### 3.2 Send it

1. "Settings" -> "Readings and the backend" -> "Send the readings".
2. The phone answers "The backend has the readings it took." and the counter
   reads "0 readings wait for the backend, 1 are there."

### 3.3 Look at the trends

Open `https://<the address of the machine>:8443/dashboard/sign-in` on the
machine, sign in with the operator and its password, and open "Trends".

Choose the range that holds today and the checkpoint "Morning quiet". The
graph shows the value of today, and the table under it names the day, the
value, the source and the state `accepted`.

The table "The values" has a filter of its own. Narrow it to "Morning quiet"
and press "Filter": the table keeps only the rows of that checkpoint, while
the graphs keep the checkpoint of the page. The foot of the table counts the
rows and names the page, and "Next page" walks through the rest with the
filter unchanged.

## Part 4: the backend is down

### 4.1 The reading waits

```powershell
docker compose stop backend
```

On phone A, log a reading of "Lunchtime" and press "Send the readings". The
phone answers "The backend could not be reached. The readings stay on this
phone." and the counter still says that one reading waits.

### 4.2 The phone restarts

Force the app to stop and open it again. The reading of "Lunchtime" is still
in "Today", and it still waits for the backend.

### 4.3 The backend comes back

```powershell
docker compose start backend
```

Press "Send the readings" again. The phone answers "The backend has the
readings it took." and the counter reads "0 readings wait for the backend, 2
are there." The trends show the value of "Lunchtime" for today as well.

## Part 5: the two phones disagree

Two caregivers may record the same checkpoint of the same day with different
values. The backend keeps both and asks the operator to decide.

### 5.1 Make the phones disagree

1. On phone A, log "Morning quiet" of **yesterday** with 96 and 70.
2. On phone B, log "Morning quiet" of **yesterday** with 92 and 74.
3. Send the readings on both phones.

### 5.2 The checkpoint waits for a decision

Open "Pending reviews" in the dashboard. The checkpoint of yesterday is
there, and the list names the versions that wait with their source and their
values. Open the review: the page lays every version of that piece of data side
by side, one column per version and one row per field, and marks the fields the
versions disagree on.

### 5.3 The three decisions

Use three different days, and make the phones disagree on each of them.

| Decision | What to press | What to expect |
| --- | --- | --- |
| Keep one version | Pick the version of Phone A and press "Keep the chosen version" | The page says "The accepted reading is 96 and 70 at ...". The trends show the kept value, the source is the phone and the state is `accepted`. |
| Discard the readings | "Look at the discard before doing it", then the discard | The page says "The readings were discarded. They stay visible in the history." The trends leave that day out and the line of the graph breaks at it. The state is `discarded`. |
| Enter a replacement | "Enter the replacement", fill in 95 and 72 and the moment | The trends show 95 and 72 for that day, the source is "manual" and the state is `accepted`. |

### 5.4 What to check

| Check | What to watch for |
| --- | --- |
| The disagreement waits | The mark under the day in the graph, and the checkpoint in "Pending reviews". |
| The kept value | The value of the phone that was kept, with the phone as the source. |
| The discarded day | A gap in the line of the graph; the day is left out of the graph. |
| The replacement | The value of the operator, with the source "manual". |
| The history | Every decision stays in the "History" of the checkpoint, with the moment, the operator and the action. |

## Part 6: a repeated upload adds no duplicate

### 6.1 Two phones, one value

Have both phones record the **same** value for the same checkpoint of the same
day and send both. The trends show **one** reading for that day, not two, and
the counter of the phone does not grow.

### 6.2 The same revision twice

The phone forgets a reading as soon as the backend confirms it, so a repeated
upload only happens when the phone does not learn the answer of a transfer that
the backend has taken. To try it by hand, press "Send the readings" and put
the phone into airplane mode at the same moment:

- if the reading shows up in the trends and the phone still waits, press "Send
  the readings" again. The backend answers that the revision is a duplicate,
  the counter of the phone does not grow, and the trends still show one
  reading.
- if the transfer never left the phone, the phone keeps waiting and nothing is
  wrong.

This path is covered for certain by the automated tests
(`cargo test --manifest-path backend\Cargo.toml --test two_phones` and the
instrumented test of the phone), so a failed attempt here is not a defect of
the app.

## Part 7: an upgrade of the app

### 7.1 Replace the app

Install the new APK over the old one (with the cable: `adb install -r ...`;
without: open the new APK on the phone and confirm the update).

### 7.2 What to check

| Check | What to watch for |
| --- | --- |
| The readings stay | The readings of the phone are still in "Today" and "History". |
| The pairing stays | "Settings" still shows "Paired with https://...". |
| The phone can still send | "Send the readings" answers "The backend has the readings it took." |

### 7.3 The machine restarts

```powershell
docker compose restart backend
```

The identity of the service lives in its database, so the phone keeps its
pairing and its readings, and it sends without a new code. This is the case
the runbook of the LAN setup calls a restart.

## Part 8: the two languages

### 8.1 Switch the language

On both phones: "Settings" -> "Language" -> the Chinese entry. The app follows
at once: the tabs, the checkpoints, the settings and the reminders are in
Chinese. Then switch back to "Follow system".

### 8.2 What to check

| Check | What to watch for |
| --- | --- |
| The texts follow | "Today", "History", "Settings", the checkpoints and the reminders change language. |
| The choice stays | The app still shows the chosen language after a restart of the app and after a restart of the phone. |
| The ids do not change | The checkpoints are still `morning_quiet`, `lunchtime`, `movement` and `sleep_time` in the dashboard. |
| The readings mean the same | A reading taken in one language shows the same value in the trends of the other phone. |

### 8.3 The dashboard

Open the dashboard on the machine of the backend, in a browser whose language
is Chinese: the pages follow it. The switch in the header changes the language
either way.

| Check | What to watch for |
| --- | --- |
| The pages follow the browser | The navigation reads 待复核, 趋势 and 配对手机. |
| The choice stays | Pick "简体中文" and open another page: it is in Chinese. |
| The browser decides again | Pick "Follow the browser" and reload: the pages take the language of the browser again. |
| The data does not change | The checkpoint ids (`morning_quiet` and the others), the dates and the values stay as they are; only the words change. |

## The sheet to write down

Fill this sheet while the run goes, and keep it with the result of the
automated run.

| # | Check | How it was checked | Result | Note |
| --- | --- | --- | --- | --- |
| 1 | The machine answers on its own address | `/ready` on 127.0.0.1 | | |
| 2 | The phone reaches the machine over the network | `/ready` in the browser of a phone | | |
| 3 | The camera of the phone reads the code | The pairing of phone A | | |
| 4 | The phone is paired and keeps the pairing | "Paired with ..." and a restart of the app | | |
| 5 | Both phones are paired | The pairing of phone B | | |
| 6 | A reading reaches the backend | "Send the readings" and the trends | | |
| 7 | A reading waits while the backend is down | The counter of the phone | | |
| 8 | The reading survives a restart of the phone | "Today" after the restart | | |
| 9 | The reading arrives when the backend is back | The counter and the trends | | |
| 10 | Two phones disagree and the checkpoint waits | "Pending reviews" | | |
| 11 | A version is kept | "Keep the chosen version" and the trends | | |
| 12 | The readings are discarded | The discard and the gap in the graph | | |
| 13 | A replacement is entered | "Enter the replacement" and the trends | | |
| 14 | A repeated upload adds no duplicate | Two phones with one value | | |
| 15 | The app survives an upgrade | The new APK over the old one | | |
| 16 | The service restarts and the phone keeps its pairing | `docker compose restart backend` | | |
| 17 | The app speaks both languages | The language section | | |

Write down as well:

- the date and the time of the run,
- the model of both phones and their Android version,
- the name of the network and the address of the machine,
- the version of the app (the commit it was built from),
- anything that did not behave as this runbook says.

## The troubles of a real network

| What happens | Why | What to do |
| --- | --- | --- |
| The browser of the phone cannot open `/ready` | The phone is on the mobile data or on another network, or the router separates the devices from each other. | Put the phone on the same Wi-Fi as the machine and try again. Some routers have "client isolation" or "AP isolation" and it has to be turned off. |
| The browser warns about the certificate every time | The service has its own certificate. | Let the browser go on to the page. The app does not ask: it checks the fingerprint of the key against the fingerprint of the code. |
| The phone says the code has expired | A code holds for five minutes, and the service compares the moment of the expiry with the clock of the phone. | Issue a new code. If it keeps happening, the clock of the phone is wrong: set the time to automatic. |
| The phone says the code was already used or has expired | The code was claimed already, or the phone was paired with it before. | Issue a code of its own for every phone. |
| The phone says the code belongs to another backend | The code was issued by another service, or the service was replaced by one with a new identity. | Issue a code of the service of this machine. |
| The camera reads nothing | The code is too small on the screen, the screen scales it, or the room is too dark. | Show the PNG at full size, fill a third of the frame with it and hold the phone straight. |
| The phone says the backend could not be reached | The phone cannot reach the service: the wrong network, the closed port or the service is down. | Check `/ready` in the browser of the phone first, then the service with `docker compose ps`. |
| The phone says the backend refused the readings | The service answered with an error, for example because the phone is not paired. | Pair the phone again with a fresh code. |
| The phone says the credential is not valid any more | The credential was revoked, or the service was replaced by one with a new identity. | Pair the phone again with a fresh code. |
| The reminders do not come | The battery saver of the phone holds the app back, and the notifications are off. | Allow the notifications and take the app out of the battery saver. The reminders are approximate anyway. |
| The trends show nothing | The range of the filter does not hold the day, or the phone has not sent its readings. | Widen the range and send the readings on the phone. |

## Cleaning up

```powershell
docker compose stop backend                            # stop the service
adb uninstall io.github.cloudqiu.spo2tracker           # take the app off the phones
```

The readings of the run stay in `data\spo2-tracker.sqlite3` of the repository.
Move that file aside to start over with an empty database:

```powershell
docker compose stop backend
Move-Item data\spo2-tracker.sqlite3 data\spo2-tracker-<the date>.sqlite3
.\scripts\start-backend.ps1
```

The identity of the service lives in that file too, so a fresh database means a
fresh certificate and new pairing codes for every phone.
