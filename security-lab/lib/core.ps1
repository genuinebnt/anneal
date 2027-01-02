# Shared helpers: settings, messages, consent, downloads. Works in Windows PowerShell 5.1 and PowerShell 7.

$script:LabRoot = Split-Path -Parent $PSScriptRoot
$script:LabHome = if ($env:SECURITY_LAB_HOME) { $env:SECURITY_LAB_HOME } else { Join-Path $HOME 'SecurityLab' }

function Write-Step([string]$Text) { Write-Host "[+] $Text" -ForegroundColor Cyan }
function Write-Good([string]$Text) { Write-Host "[ok] $Text" -ForegroundColor Green }
function Write-Note([string]$Text) { Write-Host "    $Text" }
function Write-Warn([string]$Text) { Write-Host "[!] $Text" -ForegroundColor Yellow }

# Every change to something the owner made goes through here. -Yes on the command line answers yes to all of them.
function Confirm-Lab([string]$Question) {
    if ($script:AssumeYes) { return $true }
    $answer = Read-Host "$Question [y/N]"
    return $answer -match '^(y|yes)$'
}

function Get-LabPath([string]$Child) {
    $path = Join-Path $script:LabHome $Child
    New-Item -ItemType Directory -Force $path | Out-Null
    return $path
}

function Read-LabJson([string]$Name) {
    return Get-Content -Raw -Encoding UTF8 (Join-Path $script:LabRoot $Name) | ConvertFrom-Json
}

# Windows PowerShell's own "utf8" writes a byte order mark, which cloud-init and bash do not accept.
function Write-TextFile([string]$Path, [string]$Text, [switch]$Dos) {
    $Text = $Text -replace "`r`n", "`n"
    if ($Dos) { $Text = $Text -replace "`n", "`r`n" }
    [IO.File]::WriteAllText($Path, $Text, (New-Object Text.UTF8Encoding $false))
}

# The list of machines this lab knows about. Passwords are tied to this Windows account (DPAPI).
function Get-LabState {
    $file = Join-Path $script:LabHome 'lab.json'
    if (Test-Path $file) {
        $state = Get-Content -Raw -Encoding UTF8 $file | ConvertFrom-Json
        $state.machines = @($state.machines)
        return $state
    }
    $bytes = New-Object byte[] 14
    $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
    $rng.GetBytes($bytes)
    $hex = @('52', 'ab') + @($bytes | ForEach-Object { $_.ToString('x2') })
    return [pscustomobject]@{
        # Names the private network segment that sealed machines share.
        segment  = ($hex[0..7] -join ' ') + '-' + ($hex[8..15] -join ' ')
        machines = @()
    }
}

function Save-LabState($State) {
    New-Item -ItemType Directory -Force $script:LabHome | Out-Null
    $file = Join-Path $script:LabHome 'lab.json'
    Write-TextFile "$file.new" ($State | ConvertTo-Json -Depth 6)
    Move-Item -Force "$file.new" $file
}

function Get-Machine([string]$Name) {
    $found = @((Get-LabState).machines | Where-Object { $_.name -eq $Name })
    if (-not $found) { throw "There is no machine called '$Name'. '.\lab list' shows the ones you have." }
    return $found[0]
}

function Save-Machine($Machine) {
    $state = Get-LabState
    $state.machines = @(@($state.machines | Where-Object { $_.name -ne $Machine.name }) + $Machine)
    Save-LabState $state
}

function Protect-Password([string]$Plain) {
    return ConvertTo-SecureString $Plain -AsPlainText -Force | ConvertFrom-SecureString
}

function Unprotect-Password([string]$Stored) {
    return (New-Object Net.NetworkCredential('', (ConvertTo-SecureString $Stored))).Password
}

# Downloads once, resumes a broken download, and refuses a file whose hash is not the expected one.
function Get-LabFile([string]$Url, [string]$Sha256, [string]$Name) {
    if (-not $Name) { $Name = Split-Path -Leaf ([uri]$Url).AbsolutePath }
    $file = Join-Path (Get-LabPath 'downloads') $Name
    if (-not (Test-Path $file)) {
        Write-Step "Downloading $Name"
        $curl = if (Get-Command curl.exe -ErrorAction SilentlyContinue) { 'curl.exe' } else { 'curl' }
        & $curl --location --fail --retry 5 --continue-at - --progress-bar --output "$file.part" $Url
        if ($LASTEXITCODE -ne 0) { throw "Could not download $Url (curl error $LASTEXITCODE). Run the same command again to continue." }
        Move-Item -Force "$file.part" $file
    }
    if ($Sha256) {
        $actual = (Get-FileHash -Algorithm SHA256 $file).Hash
        if ($actual -ne $Sha256) {
            Move-Item -Force $file "$file.bad"
            throw "$Name does not have the expected SHA-256, so it was not used.`n  expected $Sha256`n  found    $actual`n  kept as  $file.bad"
        }
    }
    return $file
}
