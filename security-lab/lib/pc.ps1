# Tools on the real Windows 11 PC, for game hacking only, because games need the real graphics card. It installs ordinary
# programs and nothing else: driver signing, memory integrity, Defender and the firewall are never touched. Our own kernel
# drivers belong in win-target, not here.

function Get-PcRecord {
    $file = Join-Path $script:LabHome 'pc.json'
    if (Test-Path $file) { return @(Get-Content -Raw $file | ConvertFrom-Json | ForEach-Object { $_ }) }
    return @()
}

function Save-PcRecord([string[]]$Ids) {
    New-Item -ItemType Directory -Force $script:LabHome | Out-Null
    Write-TextFile (Join-Path $script:LabHome 'pc.json') (ConvertTo-Json @($Ids))
}

function Assert-Winget {
    if (-not (Get-Command winget -ErrorAction SilentlyContinue)) { throw 'winget is missing on this PC. Get "App Installer" from the Microsoft Store, then run this again.' }
}

function Invoke-Winget([string[]]$Arguments) {
    Assert-Winget
    & winget @Arguments | Out-Host
    return $LASTEXITCODE
}

function Test-PcTool($Tool) {
    Assert-Winget
    & winget list --id $Tool.winget --exact --accept-source-agreements | Out-Null
    return $LASTEXITCODE -eq 0
}

function Use-Pc([string]$Action, [string[]]$Only) {
    $tools = @((Read-LabJson 'tools.json').pc)
    $unknown = @($Only | Where-Object { $_ -and @($tools.id) -notcontains $_ })
    if ($unknown) { throw "Not in the list: $($unknown -join ', '). '.\lab pc list' shows the names." }
    if ($Only) { $tools = @($tools | Where-Object { $Only -contains $_.id }) }
    $mine = @(Get-PcRecord)

    if ($Action -eq 'uninstall') {
        $tools = @($tools | Where-Object { $mine -contains $_.id })
        if (-not $tools) { Write-Host 'This script has not installed anything on this PC that is still here.'; return }
        Write-Host 'Will be removed. Programs you had before are not in this list:'
        foreach ($tool in $tools) { Write-Host "  $($tool.name)" }
        if (-not (Confirm-Lab 'Remove these?')) { return }
        foreach ($tool in $tools) {
            if ((Invoke-Winget @('uninstall', '--id', $tool.winget, '--exact')) -eq 0) { $mine = @($mine | Where-Object { $_ -ne $tool.id }); Save-PcRecord $mine }
            else { Write-Warn "$($tool.name) was not removed. Remove it in Settings > Apps." }
        }
        return
    }

    Write-Host 'Checking this PC...'
    $missing = @()
    foreach ($tool in $tools) {
        if ($tool.page) { Write-Host "  by hand  $($tool.name): $($tool.page)  $($tool.why)"; continue }
        if (Test-PcTool $tool) { Write-Host "  there    $($tool.name)" -ForegroundColor Green }
        else { Write-Host "  missing  $($tool.name)  ($($tool.id))" -ForegroundColor Yellow; $missing += $tool }
    }
    if ($Action -ne 'install') { return }
    if (-not $missing) { Write-Good 'Nothing to install.'; return }
    Write-Warn 'Online games with anti-cheat can ban you for having a debugger open. Close these tools before you play one.'
    if (-not (Confirm-Lab "Install the $($missing.Count) missing ones on this PC?")) { return }
    foreach ($tool in $missing) {
        $arguments = @('install', '--id', $tool.winget, '--exact', '--source', 'winget', '--accept-package-agreements', '--accept-source-agreements')
        if ($tool.extra) { $arguments += @('--override', $tool.extra) }
        if ((Invoke-Winget $arguments) -eq 0) { $mine += $tool.id; Save-PcRecord $mine }
        else { Write-Warn "$($tool.name) did not install." }
    }
    Write-Good "Done. To remove what this installed: .\lab pc uninstall"
}
