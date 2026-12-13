<#
.SYNOPSIS
Obtains or renews the certificate of the backend from Let's Encrypt.

.DESCRIPTION
The service has no client for the challenges of a certificate authority, so the
certificate is obtained here, on the host, and the service only reads the files this
script writes.

The name of the certificate is the address the phones are told to reach, which is
SPO2_ADVERTISED_HOST in the .env file: a name under duckdns.org, because an authority
cannot issue a certificate for an address of the local network. The token of the
DuckDNS account is read from certs\duckdns.token and never passes a command line.

The certificate is issued for the key of the instance, which the service keeps in its
database. The key therefore stays the one a phone was paired with: the fingerprint in
the pairing code does not change, and a fresh code only hands over the new address.

The challenge of Let's Encrypt is a DNS record, so the name has to be the one of the
account whose token is in the file. A renewing client of the challenge stays in
certs\bin, its account and certificate in certs\lego, and the material the service
reads is certs\fullchain.pem with certs\instance.key.

.PARAMETER Email
The address Let's Encrypt may use to warn about an expiring certificate. Without one
the client registers an account without a contact, and the warnings go nowhere.

.PARAMETER Proxy
The proxy that reaches duckdns.org, for a machine that needs one. It applies to this
run only, so a scheduled renewal names it instead of relying on the environment of a
shell.

.PARAMETER Force
Obtains a certificate even when the stored one is not due for renewal.

.PARAMETER SkipRestart
Leaves the service running with the certificate it loaded. A new certificate needs a
restart to be served, so the restart happens by default.

.EXAMPLE
.\scripts\certificate.ps1

.EXAMPLE
.\scripts\certificate.ps1 -Force
#>
[CmdletBinding()]
param(
    [string] $EnvFile = (Join-Path $PSScriptRoot '..' '.env'),
    [string] $Email = $env:LEGO_EMAIL,
    [string] $Proxy = $env:HTTPS_PROXY,
    [string] $LegoVersion = 'v5.10.2',
    [switch] $Force,
    [switch] $SkipRestart
)

$ErrorActionPreference = 'Stop'

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$compose = Join-Path $repo 'docker-compose.yml'
$certs = Join-Path $repo 'certs'
$lego = Join-Path $certs (Join-Path 'bin' 'lego.exe')
$instanceKey = Join-Path $certs 'instance.key'
$certificate = Join-Path $certs 'fullchain.pem'
$tokenFile = Join-Path $certs 'duckdns.token'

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

# Writes a value into the environment file and keeps the other lines.
function Write-EnvValue {
    param([string] $Path, [string] $Name, [string] $Value)

    $lines = if (Test-Path $Path) { [System.IO.File]::ReadAllLines($Path) } else { @() }
    $seen = $false
    $result = foreach ($line in $lines) {
        if ($line.Trim().StartsWith($Name + '=')) {
            $seen = $true
            "$Name=$Value"
        } else {
            $line
        }
    }
    if (-not $seen) { $result = @($result) + "$Name=$Value" }
    [System.IO.File]::WriteAllLines($Path, $result)
}

# Reads a file as text without the newlines around it.
function Read-TrimmedText {
    param([string] $Path)

    if (-not (Test-Path $Path)) { return $null }
    return ([System.IO.File]::ReadAllText($Path)).Trim()
}

# Writes a text file with the newlines of the text, which a key file needs.
function Write-TextFile {
    param([string] $Path, [string] $Text)

    [System.IO.File]::WriteAllText($Path, $Text, [System.Text.UTF8Encoding]::new($false))
}

# The account of the certificate lives at duckdns.org, which some machines only reach
# through a proxy. The client reads the variable, so it is set for this run.
if ($Proxy) {
    $env:HTTPS_PROXY = $Proxy
    $env:HTTP_PROXY = $Proxy
}

New-Item -ItemType Directory -Force -Path $certs | Out-Null

# The certificate covers the address the phones are told to reach, so that address has to
# be a name that an authority can issue for.
$name = Read-EnvValue -Path $EnvFile -Name 'SPO2_ADVERTISED_HOST'
if (-not $name) {
    Write-Error ("The .env file " + $EnvFile + " carries no SPO2_ADVERTISED_HOST.")
    exit 1
}
$name = $name.ToLowerInvariant()
if ($name -notmatch '^[a-z0-9]([a-z0-9-]*[a-z0-9])?\.duckdns\.org$') {
    Write-Error ("The address " + $name + " is not a name under duckdns.org, and a certificate of Let's Encrypt needs one. A name of the account is the free way to it.")
    exit 1
}

$token = Read-TrimmedText -Path $tokenFile
if (-not $token) {
    Write-Error ("The token of the DuckDNS account is missing. Write it as the only line of " + $tokenFile + ".")
    exit 1
}

# The certificate is issued for the key of the instance, so the fingerprint a phone keeps
# stays the same. The key of the database is the truth, and the file follows it.
Write-Output 'Reading the key of the instance from the database...'
$keyLines = & docker compose --file $compose exec -T backend sqlite3 /data/spo2-tracker.sqlite3 'select private_key_pem from server_identity;'
if ($LASTEXITCODE -ne 0) {
    Write-Error 'The key of the instance could not be read. Is the service running? Start it with scripts\start-backend.ps1.'
    exit 1
}
$newline = [string][char]10
$keyText = (($keyLines -join $newline).Trim()) + $newline
if ($keyText -notmatch 'PRIVATE KEY-----') {
    Write-Error 'The database answered no private key. Has the identity of the service been created?'
    exit 1
}

if (Test-Path $instanceKey) {
    $stored = Read-TrimmedText -Path $instanceKey
    if ($stored -ne $keyText.Trim()) {
        Write-Error ("The file " + $instanceKey + " carries another key than the database, and a certificate for it would break every phone that is paired. Move the file away and run this script again to take the key of the database.")
        exit 1
    }
    Write-Output ('The instance key is in ' + $instanceKey + '.')
} else {
    Write-TextFile -Path $instanceKey -Text $keyText
    Write-Output ('The instance key was written to ' + $instanceKey + '.')
}

# The client of the authority is downloaded once, so a renewal needs no tool of its own.
if (-not (Test-Path $lego)) {
    $archive = 'lego_' + $LegoVersion + '_windows_amd64.zip'
    $download = 'https://github.com/go-acme/lego/releases/download/' + $LegoVersion + '/' + $archive
    $path = Join-Path $certs $archive
    Write-Output ('The client of the authority is missing, so it is downloaded: ' + $download)
    $request = @{ Uri = $download; OutFile = $path; UseBasicParsing = $true }
    if ($env:HTTPS_PROXY) { $request['Proxy'] = $env:HTTPS_PROXY }
    try {
        Invoke-WebRequest @request
    } catch {
        Write-Error ('The client could not be downloaded: ' + $_.Exception.Message)
        exit 1
    }
    Expand-Archive -Path $path -DestinationPath (Join-Path $certs 'bin') -Force
    Write-Output ('The client is in ' + $lego + '.')
}

# The token goes to the client through its environment, never through a command line.
$env:DUCKDNS_TOKEN = $token
$legoArguments = @(
    'run',
    '--path', (Join-Path $certs 'lego'),
    '--accept-tos',
    '--dns', 'duckdns',
    '--domains', $name,
    '--private-key', $instanceKey,
    # The client checks the challenge record itself before it asks for the certificate, and a host
    # whose resolver answers every name through a tunnel sees no answer to that query, so the check
    # waits out its timeout. A fixed wait stands in for it, and the authority asks DuckDNS itself,
    # which is the check that decides.
    '--dns.propagation.wait', '15s'
)
if ($Email) { $legoArguments += @('--email', $Email) }
if ($Force) { $legoArguments += '--renew-force' }

Write-Output ('Asking Let''s Encrypt for a certificate for ' + $name + '...')
& $lego @legoArguments
$legoExit = $LASTEXITCODE
$env:DUCKDNS_TOKEN = $null
if ($legoExit -ne 0) {
    Write-Error 'The client did not obtain a certificate. Its message above names the reason.'
    exit 1
}

# The client stores a certificate under the first domain it covers.
$issued = Join-Path $certs (Join-Path 'lego' (Join-Path 'certificates' ($name + '.crt')))
if (-not (Test-Path $issued)) {
    Write-Error ('The client wrote no certificate at ' + $issued + '.')
    exit 1
}

$issuedText = [System.IO.File]::ReadAllText($issued)
$renewed = $false
if ((Test-Path $certificate) -and ([System.IO.File]::ReadAllText($certificate) -eq $issuedText)) {
    Write-Output 'The certificate is not due for renewal, so nothing changed.'
} else {
    [System.IO.File]::Copy($issued, $certificate, $true)
    $renewed = $true
    Write-Output ('The certificate was written to ' + $certificate + '.')
}

# The service serves the certificate only with its key, so both are checked before it is
# told to use them.
$openssl = Get-Command openssl -ErrorAction SilentlyContinue
$opensslPath = if ($openssl) { $openssl.Source } else { 'C:\Program Files\Git\usr\bin\openssl.exe' }
if (-not (Test-Path $opensslPath)) {
    Write-Error 'openssl was not found, so the certificate could not be checked.'
    exit 1
}

$certificateKey = ((& $opensslPath x509 -in $certificate -noout -pubkey 2>$null) -join '').Trim()
$instancePublicKey = ((& $opensslPath pkey -in $instanceKey -pubout 2>$null) -join '').Trim()
if ($certificateKey -ne $instancePublicKey) {
    Write-Error ('The certificate at ' + $certificate + ' does not carry the key of the instance, so the service would not serve it.')
    exit 1
}

$names = ((& $opensslPath x509 -in $certificate -noout -ext subjectAltName 2>$null) -join ' ')
if ($names -notmatch [regex]::Escape('DNS:' + $name)) {
    Write-Error ('The certificate at ' + $certificate + ' does not cover ' + $name + ', so the phones would refuse it.')
    exit 1
}

$issuer = ((& $opensslPath x509 -in $certificate -noout -issuer 2>$null) -join ' ')
$expires = ((& $opensslPath x509 -in $certificate -noout -enddate 2>$null) -join ' ')
Write-Output ('The certificate carries the key of the instance and covers ' + $name + '.')
Write-Output ('Issuer: ' + $issuer.Replace('issuer=', ''))
Write-Output ('Expires: ' + $expires.Replace('notAfter=', ''))

# The service reads the files at the paths inside the container, which the .env file names.
# A renewal a month from now changes the file and nothing else, so the service is restarted
# only when something it reads has moved.
$wanted = [ordered]@{
    'SPO2_TLS_CERTIFICATE_PATH' = '/certs/fullchain.pem'
    'SPO2_TLS_PRIVATE_KEY_PATH'  = '/certs/instance.key'
}
$changed = $renewed
foreach ($setting in $wanted.Keys) {
    if ((Read-EnvValue -Path $EnvFile -Name $setting) -ne $wanted[$setting]) { $changed = $true }
    Write-EnvValue -Path $EnvFile -Name $setting -Value $wanted[$setting]
}
Write-Output 'The .env file names the certificate and the key of the container.'

if ($SkipRestart) {
    Write-Output 'The service serves the new certificate after the next start.'
    exit 0
}

if (-not $changed) {
    Write-Output 'The service serves this certificate already, so it was not restarted.'
    exit 0
}

Write-Output 'Restarting the service with the new certificate...'
& (Join-Path $PSScriptRoot 'start-backend.ps1') -EnvFile $EnvFile
exit $LASTEXITCODE
