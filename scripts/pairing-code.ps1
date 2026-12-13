<#
.SYNOPSIS
Issues a pairing code of the backend of the local network and writes it as a QR code.

.DESCRIPTION
The dashboard has no page that issues a pairing code, so a caregiver who pairs a
phone by hand needs another way to get one. This script signs the operator in,
asks the service for a code and renders the payload of the contract as a QR
code that a phone can scan with its camera.

A code holds for five minutes and can be used once, so issue the code right
before the caregiver holds the camera on the screen.

.EXAMPLE
.\scripts\pairing-code.ps1 -Count 2

#>
[CmdletBinding()]
param(
    # The root of the repository.
    [string] $Repository = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path,
    # The directory the codes and the QR codes are written into.
    [string] $Work = '',
    # The name of the files of the codes.
    [string] $Name = 'pairing',
    # The number of codes, one for every phone.
    [int] $Count = 1
)

$ErrorActionPreference = 'Stop'

# The settings of the service of the repository.
$settings = Join-Path $Repository '.env'
if (-not (Test-Path $settings)) {
    throw "The settings file $settings is missing. Copy .env.example to .env and run .\scripts\lan-address.ps1."
}

# Reads a value out of the settings file.
function Read-Setting {
    param([string] $Name)
    foreach ($line in [IO.File]::ReadAllLines($settings)) {
        $trimmed = $line.Trim()
        if ($trimmed.StartsWith($Name + '=')) {
            return $trimmed.Substring($Name.Length + 1).Trim().Trim('"')
        }
    }
    return $null
}

$operator = Read-Setting 'SPO2_ADMIN_USERNAME'
if (-not $operator) { $operator = 'operator' }
$password = Read-Setting 'SPO2_ADMIN_PASSWORD'
if (-not $password) {
    throw 'The settings file carries no SPO2_ADMIN_PASSWORD.'
}
$port = Read-Setting 'SPO2_PORT'
if (-not $port) { $port = '8443' }
$base = "https://127.0.0.1:$port"

if (-not $Work) { $Work = Join-Path $Repository '.acceptance' }
New-Item -ItemType Directory -Force -Path $Work | Out-Null

# The tool that draws the QR code of a payload.
$tools = Join-Path $Work 'tools'
if (-not (Test-Path (Join-Path $tools 'node_modules\qrcode'))) {
    Write-Host 'Installing the QR tool of the codes' -ForegroundColor Cyan
    & npm install --no-fund --no-audit --prefix $tools qrcode 2>&1 | Select-Object -Last 2 | Write-Host
}

# Signs the operator in and returns the write token.
function Connect-Operator {
    $body = @{ username = $operator; password = $password } | ConvertTo-Json
    $answer = Invoke-RestMethod -Uri "$base/api/v1/admin/sessions" -Method Post -ContentType 'application/json' -Body $body -SessionVariable opened -SkipCertificateCheck
    $script:session = $opened
    return $answer.csrf_token
}

# Asks the service for a pairing code and returns its payload.
function New-Code {
    $headers = @{ 'x-csrf-token' = $writeToken }
    return Invoke-RestMethod -Uri "$base/api/v1/admin/pairing-codes" -Method Post -WebSession $session -Headers $headers -SkipCertificateCheck
}

$writeToken = Connect-Operator
for ($index = 1; $index -le $Count; $index++) {
    $payload = New-Code
    $label = if ($Count -eq 1) { $Name } else { "$Name-$index" }
$payloadFile = Join-Path $Work "$label.json"
$image = Join-Path $Work "$label.png"
    [IO.File]::WriteAllText($payloadFile, ($payload | ConvertTo-Json -Compress))
    # The payload reaches the tool through the file itself, so the QR carries
    # the payload of the contract and nothing else.
    $tool = Join-Path $tools 'node_modules\qrcode\bin\qrcode'
    $command = 'node "' + $tool + '" -o "' + $image + '" < "' + $payloadFile + '"'
    & cmd /c $command | Out-Null
    if (-not (Test-Path $image)) {
        throw "The QR code of $label was not drawn."
    }
    Write-Host "The code of $label is in $image" -ForegroundColor Green
    Write-Host "  endpoint    : $($payload.endpoint)"
    Write-Host "  fingerprint : $($payload.server_key_sha256)"
    Write-Host "  expires at  : $($payload.expires_at)"
}