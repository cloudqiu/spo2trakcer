<#
.SYNOPSIS
Fills the LAN address of this machine into the .env file of the repository.

.DESCRIPTION
The backend tells the phones and the dashboard which address to reach, so the
address has to be the one of the local network and not the one of a virtual
adapter. The script takes the address of the first adapter that carries a
private address and is not a virtual one, and writes it as SPO2_ADVERTISED_HOST.

An address that is already in the .env file is a manual override and stays as it
is. Use -Force to replace it with the detected address.

With -Report the script prints the detected address and writes nothing, so another
script can ask for it without touching the file.

.EXAMPLE
.\scripts\lan-address.ps1

.EXAMPLE
.\scripts\lan-address.ps1 -Report
#>
[CmdletBinding()]
param(
    [string] $EnvFile = (Join-Path $PSScriptRoot '..' '.env'),
    [switch] $Force,
    [switch] $Report
)

$ErrorActionPreference = 'Stop'

# The adapters that do not carry the address of the local network.
$virtual = 'loopback|docker|ws[l2]|hyper-v|virtualbox|vmware|vethernet|vpn|tailscale|wintun|zerotier|openvpn|wireguard|utun|hamachi|tunnel'

# Reports whether an address belongs to a private network.
function Test-PrivateAddress {
    param([string] $Address)

    if ($Address -like '10.*') { return $true }
    if ($Address -like '192.168.*') { return $true }
    if ($Address -match '^172\.(1[6-9]|2[0-9]|3[01])\.') { return $true }
    return $false
}

# Finds the address of the local network.
#
# Only the adapters of real hardware are asked, so the virtual adapters of
# Docker, Hyper-V, VMware, VirtualBox and of the tunnel of a proxy are left
# out. An adapter that is down carries no address of the network either.
function Get-LanAddress {
    $adapters = Get-NetAdapter -Physical -ErrorAction SilentlyContinue |
        Where-Object { $_.Status -eq 'Up' -and $_.Name -notmatch $virtual }

    foreach ($adapter in $adapters) {
        $addresses = Get-NetIPAddress -InterfaceIndex $adapter.ifIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue
        foreach ($address in $addresses) {
            if ($address.IPAddress -like '169.254.*') { continue }
            if (-not (Test-PrivateAddress $address.IPAddress)) { continue }
            return $address.IPAddress
        }
    }
    return $null
}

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

$detected = Get-LanAddress
if ($null -eq $detected) {
    Write-Error 'No address of the local network was found. Set SPO2_ADVERTISED_HOST in the .env file by hand.'
    exit 1
}

if ($Report) {
    Write-Output $detected
    exit 0
}

$current = Read-EnvValue -Path $EnvFile -Name 'SPO2_ADVERTISED_HOST'
if ($current -and $current -ne $detected -and -not $Force) {
    Write-Output "The .env file keeps the address $current, and $detected is the address of this machine."
    Write-Output 'Use -Force to replace it with the detected address.'
    exit 0
}

Write-EnvValue -Path $EnvFile -Name 'SPO2_ADVERTISED_HOST' -Value $detected
Write-Output "The address of the local network is $detected and is written into $EnvFile."
