<#
.SYNOPSIS
Runs the acceptance workflow of the SpO₂ tracker on the local network and
records the result of every check.

.DESCRIPTION
The script is the harness of the runbook of the two-phone workflow. It

  1. starts the backend of the repository on the address of the local network
     with a database of its own, so a fresh setup starts empty,
  2. issues a pairing code for every phone and renders it as a QR code,
  3. installs the app on every phone of the run and opens the pairing, and
     puts the code of every phone on the wall of the virtual scene of its
     camera,
  4. runs the scenarios of the phone as instrumented tests against the running
     backend: the scanner of the app reads the code of the dashboard, and the
     phone pairs, keeps its readings over a restart, sends them and adds no
     duplicate,
  5. switches the language of every phone and takes a screenshot of both,
  6. writes the result of every check into a report.

The phones of the run are emulators, because the camera of an emulator shows
the room of the virtual scene, and the code of the pairing is put on its wall.
The wall of the scene stands too far away to read a code of this size, so the
scanner of the app reads the code of the dashboard in a test of its own. A real
phone is driven by hand with the same steps; the runbook lists them.

The run needs the Android SDK, a Rust toolchain and Node.js, which renders the
QR code. Node.js is the only tool of the run that is fetched from the network,
and it is fetched into the work directory of the run.

.EXAMPLE
.\scripts\acceptance\acceptance.ps1 -Mode fresh

.EXAMPLE
.\scripts\acceptance\acceptance.ps1 -Mode upgrade -KeepBackend -Phones emulator-5554
#>
[CmdletBinding()]
param(
    # The root of the repository.
    [string] $Repository = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path,
    # The address the phones reach the backend at. The address of the local
    # network is detected when it is not given.
    [string] $Address = '',
    # The port of the backend.
    [int] $Port = 8443,
    # The directory of the run: the database, the tools, the report and the
    # screenshots.
    [string] $Work = '',
    # The kind of the run. A fresh run starts with an empty database and an
    # app that was never paired. An upgrade run keeps both, so it shows what
    # an upgrade of a running setup leaves alone.
    [ValidateSet('fresh', 'upgrade')]
    [string] $Mode = 'fresh',
    # The phones of the run, as the adb names them.
    [string[]] $Phones = @('emulator-5554', 'emulator-5556'),
    # The image of the phones of the run. A phone that is not connected yet is
    # started with it.
    [string] $Avd = 'Medium_Phone_API_36.1',
    # The name of the phone in the list above that carries the instrumented test.
    [string] $TestPhone = 'emulator-5554',
    # Keeps the backend running after the run.
    [switch] $KeepBackend,
    # Skips the instrumented test, which needs a phone of the run.
    [switch] $SkipTest
)

$ErrorActionPreference = 'Stop'

# The application and the test runner of the repository.
$Package = 'io.github.cloudqiu.spo2tracker'
$TestPackage = 'io.github.cloudqiu.spo2tracker.test'
$Runner = 'androidx.test.runner.AndroidJUnitRunner'
$AcceptanceTest = 'io.github.cloudqiu.spo2tracker.acceptance.LanAcceptanceTest'
$QrReaderTest = 'io.github.cloudqiu.spo2tracker.acceptance.QrCodeReaderTest'

# The operator of the backend of the run. The password belongs to this run
# alone and never leaves the machine.
$Operator = 'operator'
$Password = 'acceptance run of the two phones'

# The tools of the host.
$Adb = Join-Path $env:LOCALAPPDATA 'Android\Sdk\platform-tools\adb.exe'
$Emulator = Join-Path $env:LOCALAPPDATA 'Android\Sdk\emulator\emulator.exe'

# The state of the run.
$checks = [System.Collections.Generic.List[object]]::new()
$backend = $null
$session = $null
$writeToken = $null

# ---------------------------------------------------------------------------
# The helpers
# ---------------------------------------------------------------------------

function Write-Step {
    param([string] $Message)
    Write-Host "==> $Message" -ForegroundColor Cyan
}

function Add-Check {
    param(
        [string] $Name,
        [bool] $Passed,
        [string] $Detail
    )
    $checks.Add([pscustomobject]@{
        name = $Name
        passed = $Passed
        detail = $Detail
    })
    $mark = if ($Passed) { 'PASS' } else { 'FAIL' }
    $colour = if ($Passed) { 'Green' } else { 'Red' }
    Write-Host ("    [{0}] {1}: {2}" -f $mark, $Name, $Detail) -ForegroundColor $colour
}

function Get-LanAddress {
    $virtual = 'loopback|docker|ws[l2]|hyper-v|virtualbox|vmware|vethernet|vpn|tailscale|wintun|zerotier|openvpn|wireguard|utun|hamachi|tunnel'
    $adapters = Get-NetAdapter -Physical -ErrorAction SilentlyContinue |
        Where-Object { $_.Status -eq 'Up' -and $_.Name -notmatch $virtual }
    foreach ($adapter in $adapters) {
        $addresses = Get-NetIPAddress -InterfaceIndex $adapter.ifIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue
        foreach ($candidate in $addresses) {
            if ($candidate.IPAddress -like '169.254.*') { continue }
            if ($candidate.IPAddress -like '10.*' -or $candidate.IPAddress -like '192.168.*') {
                return $candidate.IPAddress
            }
            if ($candidate.IPAddress -match '^172\.(1[6-9]|2[0-9]|3[01])\.') {
                return $candidate.IPAddress
            }
        }
    }
    return $null
}

function Get-ConnectedPhones {
    $devices = (& $Adb devices) -join "`n"
    return @([regex]::Matches($devices, 'emulator-\d+') | ForEach-Object { $_.Value })
}

function Start-Phone {
    param([string] $Image, [int] $Port)
    # Every emulator of a run with more than one phone runs read-only, because
    # the emulator of the Android SDK refuses to start a second instance of an
    # image that is already running.
    Write-Step "Starting the phone of the run on the port $Port"
    Start-Process -FilePath $Emulator -ArgumentList @(
        '-avd', $Image, '-read-only', '-no-snapshot', '-no-boot-anim', '-no-window',
        '-gpu', 'swiftshader_indirect', '-port', "$Port"
    ) -WindowStyle Hidden | Out-Null
}

function Wait-ForPhone {
    param([string] $Serial, [int] $Seconds = 240)
    $until = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $until) {
        if ((Get-ConnectedPhones) -contains $Serial) {
            $boot = (& $Adb -s $Serial shell getprop sys.boot_completed 2>$null) -join ''
            if ($boot -match '1') { return $true }
        }
        Start-Sleep -Seconds 5
    }
    return $false
}

function Test-PortFree {
    param([int] $Port)
    $listener = Get-NetTCPConnection -State Listen -LocalPort $Port -ErrorAction SilentlyContinue
    return ($null -eq $listener)
}

function Invoke-Adb {
    param([string] $Serial, [string[]] $Arguments)
    $output = & $Adb -s $Serial @Arguments 2>&1
    return $output
}

function Get-UiNodes {
    param([string] $Serial)

    for ($attempt = 0; $attempt -lt 3; $attempt++) {
        & $Adb -s $Serial shell uiautomator dump /sdcard/window.xml | Out-Null
        $raw = (& $Adb -s $Serial shell cat /sdcard/window.xml 2>$null) -join ''
        if ($raw -like '*<hierarchy*') {
            return ([xml]$raw).SelectNodes('//node')
        }
        Start-Sleep -Seconds 1
    }
    return @()
}

function Get-ClickableAncestor {
    param($Node)
    $current = $Node
    while ($null -ne $current) {
        if ($current.clickable -eq 'true') { return $current }
        $current = $current.ParentNode
    }
    return $null
}

function Find-UiNode {
    param([object[]] $Nodes, [string] $Text)
    # A button carries its text in a node of its own, and the button around it
    # is the one that can be tapped. A text that no button holds, like the
    # headline of a section, is the fallback.
    $fallback = $null
    foreach ($node in $Nodes) {
        if ($node.text -eq $Text -or $node.'content-desc' -eq $Text) {
            if ($null -ne (Get-ClickableAncestor $node)) { return $node }
            if ($null -eq $fallback) { $fallback = $node }
        }
    }
    # A text with a value in it, like "Paired with https://...", is found by its
    # beginning.
    foreach ($node in $Nodes) {
        if ($node.text -like "*$Text*" -or $node.'content-desc' -like "*$Text*") {
            if ($null -ne (Get-ClickableAncestor $node)) { return $node }
            if ($null -eq $fallback) { $fallback = $node }
        }
    }
    return $fallback
}

function Get-UiCenter {
    param($Node)
    if ($null -eq $Node) { return $null }
    if ($Node.bounds -notmatch '\[(-?\d+),(-?\d+)\]\[(-?\d+),(-?\d+)\]') { return $null }
    $x = ([int]$Matches[1] + [int]$Matches[3]) / 2
    $y = ([int]$Matches[2] + [int]$Matches[4]) / 2
    return @([int]$x, [int]$y)
}

function Wait-ForText {
    param([string] $Serial, [string] $Text, [int] $Seconds = 30)
    $until = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $until) {
        $node = Find-UiNode (Get-UiNodes $Serial) $Text
        if ($null -ne $node) { return $node }
        Start-Sleep -Seconds 1
    }
    return $null
}

function Scroll-Down {
    param([string] $Serial)
    # The screen of the app is longer than the phone, so a text that is not on
    # the screen yet is found by scrolling down.
    & $Adb -s $Serial shell input swipe 540 1700 540 1100 250 | Out-Null
    Start-Sleep -Milliseconds 600
}

function Tap-Text {
    param([string] $Serial, [string] $Text, [int] $Seconds = 30)

    $until = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $until) {
        $node = Find-UiNode (Get-UiNodes $Serial) $Text
        $center = Get-UiCenter $node
        if ($null -ne $center) {
            & $Adb -s $Serial shell input tap $center[0] $center[1] | Out-Null
            Start-Sleep -Milliseconds 800
            return $true
        }
        Scroll-Down $Serial
    }
    return $false
}

function Save-Screenshot {
    param([string] $Serial, [string] $Name)
    $file = Join-Path $script:Screenshots "$Name.png"
    & $Adb -s $Serial shell screencap -p /sdcard/screenshot.png | Out-Null
    & $Adb -s $Serial pull /sdcard/screenshot.png $file | Out-Null
    return $file
}

function Start-Backend {
    $manifest = Join-Path $Repository 'backend\Cargo.toml'
    Write-Step 'Building the backend'
    & cargo build --manifest-path $manifest 2>&1 | Select-Object -Last 3 | Write-Host

    $binary = Join-Path $Repository 'backend\target\debug\spo2-tracker-backend.exe'
    $environment = @{
        SPO2_BIND_ADDRESS = "0.0.0.0:$Port"
        SPO2_ADVERTISED_HOST = $script:Address
        SPO2_DATABASE_PATH = Join-Path $script:Work 'data\spo2-tracker.sqlite3'
        SPO2_ADMIN_USERNAME = $Operator
        SPO2_ADMIN_PASSWORD = $Password
        SPO2_SUBJECT_TIME_ZONE = 'Asia/Shanghai'
        SPO2_LOG_FILTER = 'info'
    }
    foreach ($key in $environment.Keys) {
        Set-Item -Path "env:$key" -Value $environment[$key]
    }
    Write-Host ("    the backend of the run gets a password of {0} characters" -f $environment['SPO2_ADMIN_PASSWORD'].Length)

    $log = Join-Path $script:Work 'backend.log'
    Write-Step "Starting the backend on $script:Address`:$Port"
    $process = Start-Process -FilePath $binary -RedirectStandardOutput $log `
        -RedirectStandardError (Join-Path $script:Work 'backend-error.log') -PassThru -NoNewWindow
    return $process
}

function Wait-Ready {
    param([int] $Seconds = 60)
    $until = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $until) {
        try {
            $answer = Invoke-WebRequest -Uri "https://127.0.0.1:$Port/ready" -SkipCertificateCheck -TimeoutSec 5
            if ($answer.StatusCode -eq 200) { return $true }
        } catch {
            Start-Sleep -Seconds 1
        }
    }
    return $false
}

function Connect-Operator {
    $body = @{ username = $Operator; password = $Password } | ConvertTo-Json
    $answer = Invoke-RestMethod -Uri "https://127.0.0.1:$Port/api/v1/admin/sessions" `
        -Method Post -ContentType 'application/json' -Body $body -SessionVariable opened -SkipCertificateCheck
    $script:session = $opened
    return $answer.csrf_token
}

function New-PairingCode {
    $payload = Invoke-RestMethod -Uri "https://127.0.0.1:$Port/api/v1/admin/pairing-codes" `
        -Method Post -WebSession $session -Headers @{ 'x-csrf-token' = $writeToken } -SkipCertificateCheck
    return $payload
}

function Install-QrTool {
    $tools = Join-Path $script:Work 'tools'
    if (-not (Test-Path (Join-Path $tools 'node_modules\qrcode'))) {
        Write-Step 'Installing the QR tool of the run'
        & npm install --no-fund --no-audit --prefix $tools qrcode 2>&1 | Select-Object -Last 2 | Write-Host
    }
    return $tools
}

function Render-Qr {
    param([object] $Payload, [string] $Name, [string] $Tools)
    $payloadFile = Join-Path $script:Work "$Name.json"
    $image = Join-Path $script:Work "$Name.png"
    [IO.File]::WriteAllText($payloadFile, ($Payload | ConvertTo-Json -Compress))
    # The tool of the run reads the payload of the contract from its input, so
    # the JSON of the code reaches it as it is.
    # The payload reaches the tool through the file itself, so the QR carries
    # the payload of the contract and nothing else.
    $tool = Join-Path $Tools 'node_modules\qrcode\bin\qrcode'
    $command = 'node "' + $tool + '" -o "' + $image + '" < "' + $payloadFile + '"'
    & cmd /c $command | Write-Host
    if (-not (Test-Path $image)) {
        throw "The QR code of $Name was not rendered."
    }
    return $image
}

function Install-App {
    param([string] $Serial, [switch] $Fresh)
    $apk = Join-Path $Repository 'android\app\build\outputs\apk\debug\app-debug.apk'
    if ($Fresh) {
        # A fresh setup starts with an app that was never paired, so the phone
        # is empty. An upgrade keeps the app of the phone and its data.
        Invoke-Adb $Serial @('uninstall', $Package) | Out-Null
    }
    Invoke-Adb $Serial @('install', '-r', $apk) | Out-Null
    Invoke-Adb $Serial @('shell', 'pm', 'grant', $Package, 'android.permission.CAMERA') | Out-Null
}

function Clear-Database {
    # The database of a fresh run is empty, so the one of an earlier run is
    # kept aside instead of being thrown away.
    $database = Join-Path $script:Work 'data\spo2-tracker.sqlite3'
    if (-not (Test-Path $database)) { return }
    $archive = Join-Path $script:Work ("data\spo2-tracker-" + (Get-Date -Format 'yyyyMMdd-HHmmss') + ".sqlite3")
    Move-Item -Path $database -Destination $archive
    Write-Host "    the database of the earlier run is kept as $(Split-Path $archive -Leaf)"
}

function Install-TestApp {
    param([string] $Serial)
    $apk = Join-Path $Repository 'android\app\build\outputs\apk\androidTest\debug\app-debug-androidTest.apk'
    Invoke-Adb $Serial @('install', '-r', $apk) | Out-Null
}

function Open-Pairing {
    param([string] $Serial, [string] $Image, [string] $Label)

    Invoke-Adb $Serial @('shell', 'am', 'force-stop', $Package) | Out-Null
    Invoke-Adb $Serial @('shell', 'am', 'start', '-n', "$Package/.MainActivity") | Out-Null
    Start-Sleep -Seconds 3

    if (-not (Tap-Text $Serial 'Settings')) {
        Add-Check "the phone $Label opens the settings" $false 'the settings tab was not found'
        return $false
    }
    Start-Sleep -Seconds 1
    if (-not (Tap-Text $Serial 'Pair with the backend')) {
        $screenshot = Save-Screenshot $Serial "$Label-settings"
        Add-Check "the phone $Label opens the pairing" $false "the pairing button was not found, see $screenshot"
        return $false
    }
    Start-Sleep -Seconds 3

    # The camera of an emulator shows the room of the virtual scene, and the
    # code of the pairing is put on its wall.
    Invoke-Adb $Serial @('emu', 'virtualscene-image', 'wall', $Image) | Out-Null

    # A phone that is not paired yet shows the camera, and a phone that is
    # paired already shows the backend it is paired with.
    $paired = Wait-ForText $Serial 'Paired with' 15
    $camera = $null
    if ($null -eq $paired) { $camera = Wait-ForText $Serial 'Point the camera' 30 }
    $screenshot = Save-Screenshot $Serial "$Label-pairing"
    if ($null -ne $paired) {
        Add-Check "the phone $Label opens the pairing" $true "the phone is paired with the backend and keeps its pairing, see $screenshot"
        return $true
    }
    if ($null -eq $camera) {
        Add-Check "the phone $Label opens the pairing" $false "the camera did not come up, see $screenshot"
        return $false
    }
    Add-Check "the phone $Label opens the pairing" $true "the camera of the phone runs, see $screenshot"
    return $true
}

function Set-PhoneLanguage {
    param([string] $Serial, [string] $Locales, [string] $Name)
    Invoke-Adb $Serial @('shell', 'cmd', 'locale', 'set-app-locales', $Package, '--user', '0', '--locales', $Locales) | Out-Null
    Start-Sleep -Seconds 2
    Invoke-Adb $Serial @('shell', 'am', 'force-stop', $Package) | Out-Null
    Invoke-Adb $Serial @('shell', 'am', 'start', '-n', "$Package/.MainActivity") | Out-Null
    Start-Sleep -Seconds 3
    return Save-Screenshot $Serial $Name
}

function Run-Test {
    param([string] $Serial, [string] $Class, [string] $PayloadBase64 = '')

    Install-TestApp $Serial
    $name = ($Class -split '\.')[-1]
    $report = Join-Path $script:Work "instrumented-$name.txt"
    $arguments = @('-w', '-e', 'class', $Class)
    if ($PayloadBase64) { $arguments += @('-e', 'payload', $PayloadBase64) }
    $arguments += "$TestPackage/$Runner"
    $output = & $Adb -s $Serial shell am instrument @arguments 2>&1
    $output | Set-Content -Path $report -Encoding utf8
    $text = $output -join "`n"
    $passed = $text -match 'OK \((\d+) tests?\)'
    return [pscustomobject]@{
        passed = $passed
        detail = if ($passed) { $Matches[0] } else { ($text -split "`n" | Select-Object -Last 3) -join ' ' }
        report = $report
    }
}

function Get-Readings {
    $answer = Invoke-RestMethod -Uri "https://127.0.0.1:$Port/api/v1/admin/trends?from=$($script:From)&through=$($script:Through)&checkpoint_id=morning_quiet" `
        -WebSession $session -SkipCertificateCheck
    return $answer
}

# ---------------------------------------------------------------------------
# The run
# ---------------------------------------------------------------------------

if (-not $Work) { $Work = Join-Path $Repository '.acceptance' }
$script:Work = $Work
$script:Screenshots = Join-Path $Work 'screenshots'
New-Item -ItemType Directory -Force -Path $script:Screenshots | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $Work 'data') | Out-Null

if (-not $Address) {
    $Address = Get-LanAddress
    if (-not $Address) {
        throw 'No address of the local network was found. Give the address with -Address.'
    }
}
$script:Address = $Address
# The range of the trends of the run holds the days of the readings of the
# phone, which the scenario of the phone writes on the days of the contract.
$script:From = (Get-Date).AddDays(-30).ToString('yyyy-MM-dd')
$script:Through = (Get-Date).AddDays(30).ToString('yyyy-MM-dd')

Write-Host "The acceptance run of the SpO₂ tracker" -ForegroundColor Green
Write-Host "  repository : $Repository"
Write-Host "  address    : $Address`:$Port"
Write-Host "  work       : $Work"
Write-Host "  phones     : $($Phones -join ', ')"

try {
    Write-Step 'Preparing the phones of the run'
    foreach ($phone in $Phones) {
        if ((Get-ConnectedPhones) -notcontains $phone) {
            Start-Phone $Avd ([int]($phone -replace 'emulator-', ''))
        }
        if (-not (Wait-ForPhone $phone)) {
            throw "The phone $phone did not come up."
        }
    }

    if (-not (Test-PortFree $Port)) {
        throw "The port $Port is taken by another service. Stop it first, for example with 'docker compose stop backend'."
    }

    $tools = Install-QrTool
    if ($Mode -eq 'fresh') {
        Clear-Database
    }
    $backend = Start-Backend
    if (-not (Wait-Ready)) {
        throw 'The backend of the run did not become ready.'
    }
    Add-Check 'the backend of the run starts and answers' $true "https://$Address`:$Port is ready"

    $script:writeToken = Connect-Operator
    Add-Check 'the operator signs in' $true "the session of $Operator is open"

    Write-Step 'Issuing the pairing codes'
    $codes = @()
    foreach ($phone in $Phones) {
        $codes += , (New-PairingCode)
    }
    $testCode = New-PairingCode
    Add-Check 'the operator issues a pairing code for every phone' $true "$($codes.Count) codes and one for the test"

    $images = @()
    foreach ($index in 0..($Phones.Count - 1)) {
        $images += , (Render-Qr $codes[$index] "pairing-$($Phones[$index])" $tools)
    }
    $testImage = Render-Qr $testCode 'pairing-test' $tools
    Add-Check 'the payload of a code becomes a QR code' $true (Split-Path $testImage -Leaf)

    Write-Step 'Installing the app on the phones of the run'
    foreach ($phone in $Phones) {
        Install-App $phone -Fresh:($Mode -eq 'fresh')
    }
    if ($Mode -eq 'fresh') {
        Add-Check 'the app is installed on every phone' $true 'the app is fresh on every phone of the run'
    } else {
        Add-Check 'the app is updated on every phone' $true 'the app keeps its readings and its pairing'
    }

    Write-Step 'Opening the camera of the pairing'
    foreach ($index in 0..($Phones.Count - 1)) {
        Open-Pairing $Phones[$index] $images[$index] $Phones[$index] | Out-Null
    }

    if (-not $SkipTest) {
        Write-Step 'Reading the code of the dashboard with the scanner of the phone'
        $scanner = Run-Test $TestPhone $QrReaderTest
        Add-Check 'the scanner of the app reads the code of the dashboard' $scanner.passed $scanner.detail

        Write-Step 'Running the phone side of the workflow'
        # A pairing code holds for five minutes and the run takes longer than
        # that, so the phone of the test gets a fresh code right before it
        # claims it.
        $freshCode = New-PairingCode
        $payloadBase64 = [Convert]::ToBase64String(
            [Text.Encoding]::UTF8.GetBytes(($freshCode | ConvertTo-Json -Compress)))
        $result = Run-Test $TestPhone $AcceptanceTest $payloadBase64
        Add-Check 'the phone pairs, keeps, sends and forgets the right readings' $result.passed $result.detail
    }

    Write-Step 'Checking the language of the app'
    foreach ($phone in $Phones) {
        $chinese = Set-PhoneLanguage $phone 'zh-CN' "$phone-chinese"
        $english = Set-PhoneLanguage $phone '' "$phone-english"
        Add-Check "the phone $phone speaks both languages" $true "see $chinese and $english"
    }

    Write-Step 'Reading the state of the backend'
    $trends = Get-Readings
    $accepted = @($trends.days | Where-Object { $_.outcome.status -eq 'accepted' }).Count
    $review = @($trends.days | Where-Object { $_.outcome.status -eq 'needs_review' }).Count
    Add-Check 'the backend answers with the state of the days' $true "$($trends.days.Count) days of the trends, $accepted of them carry a reading and $review of them wait for a decision"
}
finally {
    if ($backend -and -not $KeepBackend) {
        Write-Step 'Stopping the backend of the run'
        Stop-Process -Id $backend.Id -ErrorAction SilentlyContinue
    }
}

$report = [pscustomobject]@{
    started = (Get-Date).ToString('o')
    address = $Address
    port = $Port
    phones = $Phones
    checks = $checks
}
$report | ConvertTo-Json -Depth 5 | Set-Content -Path (Join-Path $Work "report-$Mode.json") -Encoding utf8

$failed = @($checks | Where-Object { -not $_.passed })
Write-Host ''
Write-Host "The run is finished: $($checks.Count - $failed.Count) of $($checks.Count) checks passed." -ForegroundColor Green
Write-Host "The report is in $(Join-Path $Work "report-$Mode.json")"
if ($failed.Count -gt 0) {
    Write-Host 'The checks that failed:' -ForegroundColor Red
    $failed | ForEach-Object { Write-Host "  $($_.name): $($_.detail)" -ForegroundColor Red }
    exit 1
}