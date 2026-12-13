<#
.SYNOPSIS
Points the DuckDNS name of the certificate at the address of this machine.

.DESCRIPTION
The certificate of the service is issued for a name under duckdns.org, and a phone
reaches the backend through that name. The record of DuckDNS therefore has to carry
the address of the local network, which DHCP can change.

The script detects the address of the local network, sends it to DuckDNS with the
token of the account and reports what DuckDNS answered. The token is read from
certs\duckdns.token and never passes a command line, and neither the request nor its
address is printed.

.PARAMETER Address
The address the name should carry. The detected address of the local network is the
default.

.EXAMPLE
.\scripts\update-duckdns.ps1

.EXAMPLE
.\scripts\update-duckdns.ps1 -Address 192.168.0.109
#>
[CmdletBinding()]
param(
    [string] $EnvFile = (Join-Path $PSScriptRoot '..' '.env'),
    [string] $TokenFile = (Join-Path $PSScriptRoot '..' 'certs' 'duckdns.token'),
    [string] $Address
)

$ErrorActionPreference = 'Stop'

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

$name = Read-EnvValue -Path $EnvFile -Name 'SPO2_ADVERTISED_HOST'
if (-not $name) {
    Write-Error ("The .env file " + $EnvFile + " carries no SPO2_ADVERTISED_HOST.")
    exit 1
}

# DuckDNS takes the leftmost label of the name, without the domain.
if ($name -notmatch '^([a-z0-9]([a-z0-9-]*[a-z0-9])?)\.duckdns\.org$') {
    Write-Error ("The address " + $name + " is not a name under duckdns.org.")
    exit 1
}
$subdomain = $Matches[1]

if (-not (Test-Path $TokenFile)) {
    Write-Error ("The token of the DuckDNS account is missing. Write it as the only line of " + $TokenFile + ".")
    exit 1
}
$token = ([System.IO.File]::ReadAllText($TokenFile)).Trim()
if (-not $token) {
    Write-Error ("The file " + $TokenFile + " carries no token.")
    exit 1
}

if (-not $Address) {
    $detected = & (Join-Path $PSScriptRoot 'lan-address.ps1') -Report
    if ($LASTEXITCODE -ne 0 -or -not $detected) {
        Write-Error 'The address of the local network was not found, so the name was not updated.'
        exit 1
    }
    $Address = ([string]$detected).Trim()
}

if ($Address -notmatch '^[0-9]{1,3}(\.[0-9]{1,3}){3}$') {
    Write-Error ("The value " + $Address + " is not an IPv4 address.")
    exit 1
}

$query = 'domains=' + [uri]::EscapeDataString($subdomain) +
    '&token=' + [uri]::EscapeDataString($token) +
    '&ip=' + [uri]::EscapeDataString($Address)

$proxy = $env:HTTPS_PROXY
if (-not $proxy) { $proxy = $env:HTTP_PROXY }

try {
    $request = @{
        Uri                = 'https://www.duckdns.org/update?' + $query
        UseBasicParsing    = $true
        SkipHttpErrorCheck = $true
        TimeoutSec         = 30
    }
    if ($proxy) { $request['Proxy'] = $proxy }
    $body = (Invoke-WebRequest @request).Content
    # The answer is a short text, which arrives as text or as bytes depending on the client.
    if ($body -is [byte[]]) { $body = [System.Text.Encoding]::UTF8.GetString($body) }
    $answer = ([string]$body).Trim()
} catch {
    # The address of the request carries the token, so the failure is reported without it.
    Write-Error 'DuckDNS could not be reached. A machine behind a proxy needs HTTPS_PROXY.'
    exit 1
}

if ($answer -ne 'OK') {
    Write-Error ("DuckDNS refused the update and answered '" + $answer + "'. Is the token the one of the account?")
    exit 1
}

Write-Output ($name + ' carries the address ' + $Address + ' now.')
