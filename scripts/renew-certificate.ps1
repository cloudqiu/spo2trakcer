<#
.SYNOPSIS
Renews the certificate of the backend, which a scheduled task runs every month.

.DESCRIPTION
The certificate of the service comes from Let's Encrypt and it lives about ninety
days, so it has to be renewed before it expires, or the phones and the browsers
lose the trust they were given. scripts/certificate.ps1 does the work; this
wrapper gives a scheduled task one command without arguments to quote and keeps
the record of every run in certs\renewal.log, where a renewal that failed is
read afterwards.

The task itself is not part of the repository, because it belongs to the machine:
one task a month, on the first day at 03:30, runs

    pwsh -NoProfile -File scripts\renew-certificate.ps1 -Proxy http://127.0.0.1:7897

.PARAMETER Proxy
The proxy that reaches duckdns.org, for a machine that needs one.

.PARAMETER Log
The file that holds the record of the runs.

.EXAMPLE
.\scripts\renew-certificate.ps1 -Proxy http://127.0.0.1:7897
#>
[CmdletBinding()]
param(
    [string] $Proxy = $env:HTTPS_PROXY,
    [string] $Log = (Join-Path $PSScriptRoot '..' 'certs' 'renewal.log')
)

$ErrorActionPreference = 'Stop'

$directory = Split-Path -Parent $Log
New-Item -ItemType Directory -Force -Path $directory | Out-Null

$stamp = Get-Date -Format 'yyyy-MM-dd HH:mm:ss'
Add-Content -Path $Log -Value ('--- ' + $stamp + ' renewing the certificate')

try {
    $arguments = @{}
    if ($Proxy) { $arguments['Proxy'] = $Proxy }
    & (Join-Path $PSScriptRoot 'certificate.ps1') @arguments *>&1 | Add-Content -Path $Log
    Add-Content -Path $Log -Value ('--- the renewal ended with ' + $LASTEXITCODE)
} catch {
    Add-Content -Path $Log -Value ('--- the renewal failed: ' + $_.Exception.Message)
    Write-Output ('The renewal failed, see ' + $Log)
    exit 1
}

Write-Output ('The renewal ran, see ' + $Log)
