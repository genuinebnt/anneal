# Everything that talks to VMware Workstation: its command line tools and the .vmx settings file.

function Get-VMwareTool([string]$Name) {
    if ($env:SECURITY_LAB_VMWARE) { return Join-Path $env:SECURITY_LAB_VMWARE $Name }
    $folders = @()
    foreach ($key in 'HKLM:\SOFTWARE\WOW6432Node\VMware, Inc.\VMware Workstation', 'HKLM:\SOFTWARE\VMware, Inc.\VMware Workstation') {
        $item = Get-ItemProperty $key -ErrorAction SilentlyContinue
        if ($item -and $item.InstallPath) { $folders += $item.InstallPath }
    }
    foreach ($base in ${env:ProgramFiles(x86)}, $env:ProgramFiles) {
        if ($base) { $folders += (Join-Path $base 'VMware\VMware Workstation') }
    }
    foreach ($folder in $folders) {
        foreach ($path in (Join-Path $folder $Name), (Join-Path $folder "OVFTool\$Name")) {
            if (Test-Path $path) { return $path }
        }
    }
    throw "$Name was not found. Install VMware Workstation Pro first (free): https://www.vmware.com/products/desktop-hypervisor/workstation-and-fusion"
}

function Invoke-Vmrun {
    param([string[]]$Arguments, $Machine, [switch]$AllowFailure)
    $all = @('-T', 'ws')
    if ($Machine) {
        if (-not $Machine.user) { throw "No sign-in is stored for '$($Machine.name)'. Run: .\lab login $($Machine.name)" }
        $all += @('-gu', $Machine.user, '-gp', (Unprotect-Password $Machine.password))
    }
    $vmrun = Get-VMwareTool 'vmrun.exe'
    # Windows PowerShell turns anything a program writes to its error stream into an error of its own; the exit code decides here.
    $ErrorActionPreference = 'Continue'
    $output = (& $vmrun @all @Arguments 2>&1 | Out-String).Trim()
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($AllowFailure) { return [pscustomobject]@{ Ok = ($code -eq 0); Output = $output } }
    if ($code -ne 0) {
        $hint = switch -Regex ($output) {
            'Invalid user name or password' { "The stored sign-in was refused. Windows refuses accounts without a password here. Run: .\lab login $($Machine.name)" }
            'VMware Tools are not running' { 'VMware Tools is not running in the machine. Install it from the VM menu, restart the machine and try again.' }
            'encrypted|password is required' { 'This VM is encrypted, which vmrun cannot open. Remove the encryption in VM > Settings > Options > Access Control, or use another VM.' }
            default { '' }
        }
        throw "VMware could not do '$($Arguments[0])': $output`n$hint".Trim()
    }
    return $output
}

# VMware writes the file in the encoding its own .encoding line names, which on older machines is not UTF-8.
function Get-VmxEncoding([string]$Path) {
    $plain = New-Object Text.UTF8Encoding $false
    foreach ($line in [IO.File]::ReadAllLines($Path, [Text.Encoding]::ASCII)) {
        if ($line -match '^\s*\.encoding\s*=\s*"(.+)"' -and $Matches[1] -ne 'UTF-8') { try { return [Text.Encoding]::GetEncoding($Matches[1]) } catch { return $plain } }
    }
    return $plain
}

# A .vmx file is a list of  name = "value"  lines. Names are not case sensitive.
function Read-Vmx([string]$Path) {
    $settings = @{}
    foreach ($line in [IO.File]::ReadAllLines($Path, (Get-VmxEncoding $Path))) {
        if ($line -match '^\s*([^#=\s][^=]*?)\s*=\s*"(.*)"\s*$') { $settings[$Matches[1].ToLowerInvariant()] = $Matches[2] }
    }
    return $settings
}

# Changes the named settings and leaves every other line as it was. A $null value removes the setting.
function Set-Vmx([string]$Path, [hashtable]$Changes) {
    if (Test-VmRunning $Path) { throw "Shut the machine down before its settings are changed: $Path" }
    $todo = @{}
    foreach ($key in $Changes.Keys) { $todo[$key.ToLowerInvariant()] = @($key, $Changes[$key]) }
    $lines = New-Object Collections.Generic.List[string]
    $encoding = Get-VmxEncoding $Path
    foreach ($line in [IO.File]::ReadAllLines($Path, $encoding)) {
        $name = if ($line -match '^\s*([^#=\s][^=]*?)\s*=') { $Matches[1].ToLowerInvariant() } else { '' }
        if (-not $todo.ContainsKey($name)) { $lines.Add($line); continue }
        if ($null -ne $todo[$name][1]) { $lines.Add(('{0} = "{1}"' -f $todo[$name])) }
        $todo.Remove($name)
    }
    foreach ($name in @($todo.Keys | Sort-Object)) {
        if ($null -ne $todo[$name][1]) { $lines.Add(('{0} = "{1}"' -f $todo[$name])) }
    }
    [IO.File]::WriteAllText($Path, (($lines -join "`r`n") + "`r`n"), $encoding)
}

function Test-VmRunning([string]$Vmx) {
    $full = [IO.Path]::GetFullPath($Vmx)
    $running = (Invoke-Vmrun @('list')) -split "`r?`n" | Select-Object -Skip 1
    foreach ($path in $running) { if ($path.Trim() -and [IO.Path]::GetFullPath($path.Trim()) -eq $full) { return $true } }
    return $false
}

function Start-Vm($Machine) {
    if ($Machine.sealed) { Assert-Sealed $Machine }
    if (-not (Test-VmRunning $Machine.vmx)) {
        Write-Step "Starting $($Machine.name)"
        Invoke-Vmrun @('start', $Machine.vmx, 'gui') | Out-Null
    }
}

function Stop-Vm($Machine) {
    if (Test-VmRunning $Machine.vmx) {
        Write-Step "Shutting $($Machine.name) down"
        $soft = Invoke-Vmrun @('stop', $Machine.vmx, 'soft') -AllowFailure
        if (-not $soft.Ok) { throw "$($Machine.name) did not shut down by itself. Shut it down in its own window, then run this again." }
        Wait-Until { -not (Test-VmRunning $Machine.vmx) } -Minutes 5 -What "$($Machine.name) to shut down"
    }
}

function Save-Snapshot($Machine, [string]$Label) {
    $name = "$Label $(Get-Date -Format 'yyyy-MM-dd HH.mm.ss')"
    Write-Step "Taking a snapshot of $($Machine.name): $name"
    Invoke-Vmrun @('snapshot', $Machine.vmx, $name) | Out-Null
    return $name
}

function Get-Snapshots($Machine) {
    return @((Invoke-Vmrun @('listSnapshots', $Machine.vmx)) -split "`r?`n" | Select-Object -Skip 1 | Where-Object { $_.Trim() })
}

function Wait-Until([scriptblock]$Test, [int]$Minutes, [string]$What) {
    $end = (Get-Date).AddMinutes($Minutes)
    while (-not (& $Test)) {
        if ((Get-Date) -gt $end) { throw "Gave up after $Minutes minutes waiting for $What." }
        Start-Sleep -Seconds $script:PollSeconds
    }
}
$script:PollSeconds = 10

function Wait-Guest($Machine, [int]$Minutes = 10) {
    Write-Step "Waiting for $($Machine.name) to answer"
    $probe = if ($Machine.os -eq 'linux') { '/etc/hostname' } else { 'C:\boot.ini', 'C:\Windows\explorer.exe' }
    $script:lastAnswer = ''
    try {
        Wait-Until -Minutes $Minutes -What "$($Machine.name) to answer" {
            foreach ($path in $probe) {
                $answer = Invoke-Vmrun @('fileExistsInGuest', $Machine.vmx, $path) -Machine $Machine -AllowFailure
                $script:lastAnswer = $answer.Output
                if ($answer.Ok) { return $true }
                # A wrong password never fixes itself, so stop at once.
                if ($answer.Output -match 'Invalid user name or password') { throw "The sign-in for '$($Machine.name)' was refused. Windows refuses accounts without a password here. Run: .\lab login $($Machine.name)" }
            }
            return $false
        }
    } catch {
        if ($script:lastAnswer -match 'Tools are not running') { throw "VMware Tools is not running in $($Machine.name). Install it from the VM menu, restart the machine and try again." }
        throw
    }
}

function Test-GuestFile($Machine, [string]$Path) {
    return (Invoke-Vmrun @('fileExistsInGuest', $Machine.vmx, $Path) -Machine $Machine -AllowFailure).Ok
}

function Copy-ToGuest($Machine, [string]$From, [string]$To) {
    Invoke-Vmrun @('copyFileFromHostToGuest', $Machine.vmx, $From, $To) -Machine $Machine | Out-Null
}

function Copy-FromGuest($Machine, [string]$From, [string]$To) {
    Invoke-Vmrun @('copyFileFromGuestToHost', $Machine.vmx, $From, $To) -Machine $Machine | Out-Null
}

function New-GuestFolder($Machine, [string]$Path) {
    $known = Invoke-Vmrun @('directoryExistsInGuest', $Machine.vmx, $Path) -Machine $Machine -AllowFailure
    if (-not $known.Ok) { Invoke-Vmrun @('createDirectoryInGuest', $Machine.vmx, $Path) -Machine $Machine | Out-Null }
}

function Invoke-Guest($Machine, [string]$Program, [string[]]$Arguments, [switch]$OnScreen, [switch]$NoWait, [switch]$AllowFailure) {
    $command = @('runProgramInGuest', $Machine.vmx)
    if ($NoWait) { $command += '-noWait' }
    if ($OnScreen) { $command += @('-activeWindow', '-interactive') }
    return Invoke-Vmrun ($command + $Program + $Arguments) -Machine $Machine -AllowFailure:$AllowFailure
}

# The folder in the machine that this lab works in.
function Get-GuestFolder($Machine) {
    if ($Machine.os -eq 'linux') { return '/tmp/lab' }
    return 'C:\lab'
}

# Which networks a machine can reach, read from its settings file, without starting it.
function Get-Exposure([hashtable]$Settings, [string]$Segment) {
    $found = @()
    foreach ($name in @($Settings.Keys | Where-Object { $_ -match '^ethernet\d+\.present$' } | Sort-Object)) {
        if ($Settings[$name] -ne 'TRUE') { continue }
        $card = $name.Split('.')[0]
        $type = $Settings["$card.connectiontype"]
        if (-not $type) { $type = 'bridged' }
        if ($type -eq 'pvn' -and $Segment -and $Settings["$card.pvnid"] -eq $Segment) { continue }
        $found += switch ($type) {
            'nat' { "$card uses NAT: it can reach the internet and your home network" }
            'bridged' { "$card is bridged: it is on your home network" }
            'hostonly' { "$card is host-only: it can reach this PC" }
            'pvn' { "$card is on another private segment" }
            default { "$card is on a custom network ($($Settings["$card.vnet"])): it may reach this PC or more" }
        }
    }
    for ($i = 0; $i -lt 16; $i++) {
        if ($Settings["sharedfolder$i.present"] -eq 'TRUE' -and $Settings["sharedfolder$i.enabled"] -ne 'FALSE') {
            $found += "shared folder '$($Settings["sharedfolder$i.hostpath"])' is open to it"
        }
    }
    if ($Settings['isolation.tools.hgfs.disable'] -ne 'TRUE') { $found += 'shared folders are not switched off' }
    if ($Settings['isolation.tools.copy.disable'] -ne 'TRUE' -or $Settings['isolation.tools.paste.disable'] -ne 'TRUE') { $found += 'the clipboard is shared with this PC' }
    if ($Settings['isolation.tools.dnd.disable'] -ne 'TRUE') { $found += 'drag and drop to this PC is on' }
    return $found
}

function Assert-Sealed($Machine) {
    $open = @(Get-Exposure (Read-Vmx $Machine.vmx) (Get-LabState).segment)
    if ($open) {
        throw "$($Machine.name) is meant to be sealed but is not:`n  - $($open -join "`n  - ")`nRun: .\lab seal $($Machine.name)"
    }
}

# The settings that take a machine off every network except the lab's private segment, which this PC is not on either.
function Get-SealChanges([hashtable]$Settings, [string]$Segment) {
    $changes = @{
        'isolation.tools.hgfs.disable'          = 'TRUE'
        'isolation.tools.copy.disable'          = 'TRUE'
        'isolation.tools.paste.disable'         = 'TRUE'
        'isolation.tools.dnd.disable'           = 'TRUE'
        'isolation.tools.setGUIOptions.enable'  = 'FALSE'
    }
    $first = $true
    foreach ($name in @($Settings.Keys | Where-Object { $_ -match '^ethernet\d+\.present$' } | Sort-Object)) {
        $card = $name.Split('.')[0]
        if (-not $first) { $changes["$card.present"] = 'FALSE'; continue }
        $first = $false
        $changes["$card.connectionType"] = 'pvn'
        $changes["$card.pvnID"] = $Segment
        $changes["$card.vnet"] = $null
    }
    foreach ($name in @($Settings.Keys | Where-Object { $_ -match '^sharedfolder\d+\.(present|enabled)$' })) { $changes[$name] = 'FALSE' }
    return $changes
}
