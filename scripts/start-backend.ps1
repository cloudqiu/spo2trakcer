<#
.SYNOPSIS
Starts the backend of the local network and keeps the address it advertises current.

.DESCRIPTION
The backend tells the phones which address to reach, and the pairing code carries that
address. It is the address of the machine on the local network, so a machine that takes
its address from DHCP can get another one: the code would then name an address that is
not there any more, the phone would fail to reach the service, and the service could not
say so, because a container only sees its own interfaces.

The script detects the address of the local network, writes it into the .env file when it
differs from what is there, starts the service with Docker Compose and waits until the
service answers its readiness probe. Starting the service this way cannot advertise a
stale address.

A value that is not a plain IPv4 address is a name that a person set on purpose, so the
script keeps it: the detection only manages the address that DHCP moves.

.PARAMETER Build
Builds the image of the service before it starts, for a start after the code changed.

.EXAMPLE
.\scripts\start-backend.ps1

.EXAMPLE
.\scripts\start-backend.ps1 -Build
#>
[CmdletBinding()]
param(
    [string] $EnvFile = (Join-Path $PSScriptRoot '..' '.env'),
    [int] $TimeoutSeconds = 180,
    [switch] $Build
)

$ErrorActionPreference = 'Stop'

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$compose = Join-Path $repo 'docker-compose.yml'

# Reads a value out of the environment file.
function Read-EnvValue {
    param([string] $Path, [string] $Name)

    if (-not (Test-Path $Path)) { return $null }
    foreach ($line in [System.IO.File]::ReadAllLines($Path)) {
        $trimmed = $line.Trim()
        if ($trimmed.StartsWith($Name + '=')) {
            return $trimmed.Substring($Name.Length + 1).Trim()
        }
    }
    return $null
}

# Tells whether a value is a plain IPv4 address, the kind the detection manages.
function Test-Ipv4Address {
    param([string] $Value)

    $parsed = $null
    if (-not [System.Net.IPAddress]::TryParse($Value, [ref]$parsed)) { return $false }
    return $parsed.AddressFamily -eq [System.Net.Sockets.AddressFamily]::InterNetwork
}

$port = Read-EnvValue -Path $EnvFile -Name 'SPO2_PORT'
if (-not $port) { $port = '8443' }

# The address the service advertises before the refresh, so the script can say whether
# anything changed.
$before = Read-EnvValue -Path $EnvFile -Name 'SPO2_ADVERTISED_HOST'

# A name that a person set on purpose is a manual override, so the detection leaves it
# alone. The detection manages an address, and an empty value asks for one.
if ($before -and -not (Test-Ipv4Address -Value $before)) {
    $address = $before
    Write-Output ("The .env file keeps the address that is set by hand: " + $address)
} else {
    # The detection lives in one place, so the script and a hand run agree. A machine
    # without an address of the local network makes the script of the detection stop with
    # an error.
    try {
        & (Join-Path $PSScriptRoot 'lan-address.ps1') -EnvFile $EnvFile -Force | Out-Null
    } catch {
        Write-Error "The address of the local network could not be found: $($_.Exception.Message)"
        exit 1
    }

    $address = Read-EnvValue -Path $EnvFile -Name 'SPO2_ADVERTISED_HOST'
    if (-not $address) {
        Write-Error "The .env file $EnvFile carries no SPO2_ADVERTISED_HOST. Set it by hand."
        exit 1
    }
}

if (-not (Read-EnvValue -Path $EnvFile -Name 'SPO2_ADMIN_PASSWORD')) {
    Write-Output 'The .env file carries no SPO2_ADMIN_PASSWORD, so the dashboard stays closed.'
}

# The service reads the address when it starts, so a changed address means a new container.
Write-Output 'Starting the backend...'
$arguments = @('compose', '--file', $compose, 'up', '-d')
if ($Build) { $arguments += '--build' }
& docker @arguments
if ($LASTEXITCODE -ne 0) {
    Write-Error 'Docker Compose could not start the service. Is Docker Desktop running?'
    exit 1
}

# The host does not reach its own address of the local network through Docker, so the
# readiness probe asks the loopback.
$deadline = (Get-Date).AddSeconds($TimeoutSeconds)
$ready = $false
while (-not $ready -and (Get-Date) -lt $deadline) {
    $answer = & curl.exe -k -s -m 5 "https://127.0.0.1:$port/ready" 2>$null
    if ($LASTEXITCODE -eq 0 -and $answer -match '"status"\s*:\s*"ready"') {
        $ready = $true
        break
    }
    Start-Sleep -Milliseconds 500
}

if (-not $ready) {
    Write-Error "The service did not become ready within $TimeoutSeconds seconds. Look at the log with: docker compose logs backend"
    exit 1
}

# A name under duckdns.org is what a phone resolves, so the record of DuckDNS has to carry
# the address of the local network, which DHCP moves. A missing token or a failed request
# only warns: the service itself is up, and the next start repairs the record.
$updateRecord = Join-Path $PSScriptRoot 'update-duckdns.ps1'
$tokenFile = Join-Path (Join-Path $repo 'certs') 'duckdns.token'
if (($address -match '\.duckdns\.org$') -and (Test-Path $tokenFile)) {
    try {
        & $updateRecord -EnvFile $EnvFile
    } catch {
        Write-Warning ("The record of DuckDNS was not updated: " + $_.Exception.Message)
    }
}

$endpoint = 'https://' + $address + ':' + $port + '/api/v1'
Write-Output ''
Write-Output ("The service is ready and tells the phones to reach " + $endpoint)
if ($before -and $before -ne $address) {
    Write-Output ("The address of this machine changed from " + $before + " to " + $address + ", so a pairing code")
    Write-Output 'that was issued before names an address that is not there any more. Issue a fresh code.'
}
Write-Output ("Dashboard:    https://127.0.0.1:$port/dashboard/sign-in")
Write-Output ("Pairing page: https://127.0.0.1:$port/dashboard/pairing")
