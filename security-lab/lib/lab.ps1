<#
.SYNOPSIS
    Sets up and looks after the virtual machines for the security guide, on a Windows PC with VMware Workstation Pro.

.DESCRIPTION
    Machines you already have
        .\lab find                              Show the VMware machines on this PC
        .\lab adopt win7 -Vmx "D:\VMs\Windows 7\Windows 7.vmx"
                                                Take on a machine of yours: snapshot it, and show which tools it lacks
        .\lab check win7                        Show that again
        .\lab tools win7 [-Only x64dbg,die]     Install what is missing
        .\lab login win7                        Change the sign-in it uses for that machine
        .\lab cd xp                             Make a CD of the XP tools, to attach by hand if the above can't get in

    New machines
        .\lab new linux | kali | malware | kernel | all
                                                malware is two machines: win-mal and remnux. kernel is win-target.
        .\lab domain MINILAB                    Build the Active Directory lab with GOAD
        .\lab join kali                         Put a machine on the domain's network

    Challenges
        .\lab add <step id> [-On <machine>]     Fetch a step's files and put them on the right machine
        .\lab add <step id> -File <path>        The same with a file you downloaded yourself

    Every day
        .\lab list | start | stop <machine>
        .\lab snapshot <machine> | revert <machine>
        .\lab seal <machine>                    Cut a machine off from every network, this PC and the clipboard
        .\lab isolation <machine>               Prove that it is cut off
        .\lab kernel win-target [-Debugger pc | <machine>]
        .\lab forget <machine>                  Drop it from the list. Never deletes any files

    Game hacking, on the real PC
        .\lab pc list | install | uninstall [-Only x64dbg,hxd]

    -Yes answers yes to every question. Set SECURITY_LAB_HOME to keep machines and downloads on another drive.
#>
[CmdletBinding()]
param(
    [Parameter(Position = 0)][string]$Command = 'help',
    [Parameter(Position = 1)][string]$Name,
    [string]$Vmx,
    [string]$User,
    [string]$Password,
    [string]$On,
    [string]$File,
    [string]$Debugger = 'pc',
    [string[]]$Only,
    [switch]$Yes
)
# powershell -File hands over 'a,b' as one word.
$Only = @($Only | Where-Object { $_ } | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
foreach ($part in 'core', 'vmware', 'iso', 'tools', 'build', 'challenges', 'pc', 'domain') { . (Join-Path $PSScriptRoot "$part.ps1") }
$script:AssumeYes = [bool]$Yes
if ($env:SECURITY_LAB_POLL) { $script:PollSeconds = [double]$env:SECURITY_LAB_POLL }

function Assert-Name { if (-not $Name) { throw "Say which one: .\lab $Command <name>. '.\lab help' lists the commands." } }

function Read-SignIn($Machine) {
    $Machine.user = if ($User) { $User } else { Read-Host "User name in $($Machine.name) (one with administrator rights)" }
    $plain = if ($Password) { $Password } else {
        (New-Object Net.NetworkCredential('', (Read-Host -AsSecureString "Password for $($Machine.user)"))).Password
    }
    if (-not $plain) { throw "VMware can't sign in to an account without a password. Give $($Machine.user) one in $($Machine.name), then run this again." }
    if ($plain -match '"') { throw 'A password with a double quote in it does not survive the trip to VMware. Use another one.' }
    $Machine.password = Protect-Password $plain
}

function Find-Machines {
    $paths = @()
    $inventory = if ($env:APPDATA) { Join-Path $env:APPDATA 'VMware\inventory.vmls' } else { '' }
    if ($inventory -and (Test-Path $inventory)) {
        $paths += @(Get-Content $inventory | ForEach-Object { if ($_ -match '^vmlist\d+\.config\s*=\s*"(.+\.vmx)"') { $Matches[1] } })
    }
    foreach ($folder in (Join-Path $HOME 'Documents/Virtual Machines'), (Join-Path $HOME 'Virtual Machines')) {
        if (Test-Path $folder) { $paths += @(Get-ChildItem -Recurse -Path $folder -Filter '*.vmx' -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName }) }
    }
    return @($paths | Where-Object { Test-Path $_ } | Sort-Object -Unique)
}

function Invoke-Adopt {
    Assert-Name
    if ($Name -notmatch '^[A-Za-z0-9-]+$') { throw 'Use letters, digits and dashes for the name.' }
    if ((Get-LabState).machines | Where-Object { $_.name -eq $Name }) { throw "There already is a machine called $Name. '.\lab check $Name' looks at it again." }
    if (-not $Vmx) { throw "Say where it is: .\lab adopt $Name -Vmx <path to its .vmx file>. '.\lab find' lists them." }
    $path = (Resolve-Path $Vmx).ProviderPath
    $settings = Read-Vmx $path
    if ($settings.ContainsKey('encryption.keysafe')) {
        throw 'This VM is encrypted, and vmrun cannot work in it. Remove the encryption in VM > Settings > Options > Access Control first.'
    }
    $machine = [pscustomobject]@{
        name = $Name; vmx = $path; origin = 'adopted'; os = $(if ($settings['guestos'] -match 'ubuntu|debian|linux|fedora|centos') { 'linux' } else { 'unknown' })
        bits = 0; kind = $(if ($settings['displayname'] -match 'kali') { 'kali' } else { 'core' }); user = ''; password = ''; sealed = $false; stage = 'done'
    }
    Read-SignIn $machine
    Write-Host "Nothing in $Name is deleted or rebuilt, and its settings stay as they are. First comes a snapshot, so you can go back."
    if (-not (Test-VmRunning $path) -and -not (Confirm-Lab "Start $Name now?")) { return }
    Start-Vm $machine
    Wait-Guest $machine
    Save-Snapshot $machine 'before the lab' | Out-Null
    $survey = Get-Survey $machine
    $machine.os = $survey.Os
    $machine.bits = $survey.Bits
    Save-Machine $machine
    Invoke-Tools $machine $survey
    if ($survey.Os -in 'xp', 'win7') {
        $open = @(Get-Exposure $settings (Get-LabState).segment | Where-Object { $_ -match 'internet|home network' })
        if ($open) { Write-Warn "$Name gets no more security updates and can reach a network: $($open -join '; '). To cut it off: .\lab seal $Name" }
    }
}

function Invoke-Tools($Machine, $Survey, [switch]$Direct) {
    $missing = @(Show-Tools $Machine $Survey)
    if ($Only) {
        $unknown = @($Only | Where-Object { @(Get-ToolList $Survey.Os $Survey.Bits (Get-MachineKind $Machine) | ForEach-Object { $_.id }) -notcontains $_ })
        if ($unknown) { throw "Not in the list for $($Machine.name): $($unknown -join ', ')" }
        $missing = @($missing | Where-Object { $Only -contains $_.id })
    }
    if (-not $missing) { Write-Good 'Nothing to install.'; return }
    if (-not (Confirm-Lab "Install the $($missing.Count) missing ones in $($Machine.name) now?")) {
        Write-Note "Later: .\lab tools $($Machine.name), or only some: .\lab tools $($Machine.name) -Only $($missing[0].id)"
        return
    }
    if ($Machine.sealed -and -not (Test-Legacy $Survey)) { throw "$($Machine.name) is sealed, so it can't download anything. Go back to an unsealed snapshot, or copy the tool in with -File." }
    if ($Direct) { Save-Snapshot $Machine 'before new tools' | Out-Null }
    Install-Tools $Machine $Survey $missing
}

function Invoke-New {
    Assert-Name
    $specs = Read-LabJson 'machines.json'
    $groups = @{ malware = 'remnux', 'win-mal'; kernel = , 'win-target'; all = 'linux', 'kali', 'remnux', 'win-mal', 'win-target' }
    $names = @(if ($groups.ContainsKey($Name)) { $groups[$Name] } else { $Name })
    $bad = @($names | Where-Object { -not $specs.$_ })
    if ($bad) { throw "There is no plan for '$($bad -join ', ')'. Choose: linux, kali, malware, kernel, all." }
    $done = @((Get-LabState).machines | Where-Object { $_.stage -eq 'done' } | ForEach-Object { $_.name })
    foreach ($n in $names) { if ($done -contains $n) { Write-Good "$n is already there." } }
    $names = @($names | Where-Object { $done -notcontains $_ })
    if (-not $names) { return }
    Get-VMwareTool 'vmrun.exe' | Out-Null

    $disk = @{ windows = 60; ubuntu = 45; kali = 35; remnux = 40 }
    $need = 0
    Write-Host 'This makes:'
    foreach ($n in $names) { Write-Host "  $n  $($specs.$n.what). $($specs.$n.memory / 1024) GB of memory while it runs"; $need += $disk[$specs.$n.from] }
    New-Item -ItemType Directory -Force $script:LabHome | Out-Null
    $free = [Math]::Floor((New-Object IO.DriveInfo ([IO.Path]::GetPathRoot((Resolve-Path $script:LabHome).ProviderPath))).AvailableFreeSpace / 1GB)
    Write-Host "It needs about $need GB on the drive that holds $script:LabHome, which has $free GB free."
    if ($free -lt $need) { throw 'That is not enough. Free some space, or set SECURITY_LAB_HOME to a folder on a bigger drive.' }
    if (-not (Confirm-Lab 'Go on?')) { return }
    foreach ($n in $names) { Build-Machine $n $specs.$n }
    if ($names -contains 'win-mal' -or $names -contains 'remnux') {
        Write-Host ''
        Write-Host 'Before you open any malware, prove the seal: start both machines, then .\lab isolation win-mal'
        Write-Host 'To give win-mal a pretend internet, run lab-internet in a terminal on remnux.'
    }
}

function Show-List {
    $machines = @((Get-LabState).machines)
    if (-not $machines) { Write-Host "No machines yet. '.\lab find' shows the ones VMware has, and '.\lab new linux' makes one."; return }
    foreach ($m in $machines) {
        $state = if (-not (Test-Path $m.vmx)) { 'file is gone' } elseif (Test-VmRunning $m.vmx) { 'running' } else { 'off' }
        $notes = @($(if ($m.origin -eq 'adopted') { 'yours' } else { 'made here' }), $(if ($m.sealed) { 'sealed' }), $(if ($m.stage -ne 'done') { "unfinished, run: .\lab new $($m.name)" }) | Where-Object { $_ })
        Write-Host ('{0,-12} {1,-6} {2}-bit  {3,-8} {4}' -f $m.name, $m.os, $m.bits, $state, ($notes -join ', '))
    }
}

function Invoke-Revert {
    $machine = Get-Machine $Name
    $all = @(Get-Snapshots $machine)
    if (-not $all) { throw "$Name has no snapshot." }
    for ($i = 0; $i -lt $all.Count; $i++) { Write-Host "  $($i + 1)  $($all[$i])" }
    $clean = @($all | Where-Object { $_ -match '^clean' })
    $default = if ($clean) { [array]::IndexOf($all, $clean[-1]) + 1 } else { $all.Count }
    $pick = if ($script:AssumeYes) { '' } else { Read-Host "Go back to which one? [$default]" }
    if (-not $pick) { $pick = $default }
    $snapshot = $all[[int]$pick - 1]
    if (-not (Confirm-Lab "Everything in $Name since '$snapshot' will be lost. Go back?")) { return }
    Invoke-Vmrun @('revertToSnapshot', $machine.vmx, $snapshot) | Out-Null
    if ($machine.sealed) {
        # An older snapshot can bring back the old network card settings.
        $open = @(Get-Exposure (Read-Vmx $machine.vmx) (Get-LabState).segment)
        if ($open) { $machine.sealed = $false; Save-Machine $machine; Write-Warn "That snapshot is from before $Name was sealed. Seal it again before you use it: .\lab seal $Name" }
    }
    Write-Good "$Name is back at '$snapshot'."
}

try {
    switch ($Command) {
        'help' { Get-Help $PSCommandPath | Out-String | ForEach-Object { ($_ -split 'DESCRIPTION', 2)[-1] } | Write-Host }
        'find' {
            $known = @((Get-LabState).machines | ForEach-Object { $_.vmx })
            $found = @(Find-Machines)
            if (-not $found) { Write-Host 'VMware lists no machines. Point at one yourself: .\lab adopt <name> -Vmx <path to the .vmx file>' }
            foreach ($path in $found) {
                $settings = Read-Vmx $path
                Write-Host "$($settings['displayname'])  ($($settings['guestos']))$(if ($known -contains $path) { '  already in the lab' })"
                if ($known -notcontains $path) { Write-Host "    .\lab adopt <name> -Vmx `"$path`"" }
            }
        }
        'adopt' { Invoke-Adopt }
        'check' { Assert-Name; $m = Get-Machine $Name; Start-Vm $m; Wait-Guest $m; Show-Tools $m (Get-Survey $m) | Out-Null }
        'tools' { Assert-Name; $m = Get-Machine $Name; Start-Vm $m; Wait-Guest $m; Invoke-Tools $m (Get-Survey $m) -Direct }
        'login' { Assert-Name; $m = Get-Machine $Name; Read-SignIn $m; Save-Machine $m; Write-Good 'Saved.' }
        'cd' {
            Assert-Name
            $system = switch -Regex ($Name) { '^xp$' { 'xp', 32 } '^win7$' { 'win7', 64 } '^win7-32$' { 'win7', 32 } default { throw 'Choose: xp, win7 or win7-32.' } }
            $iso = New-LegacyCd $system[0] $system[1]
            Write-Good "Attach this as the machine's CD, open the CD and run setup.cmd: $iso"
        }
        'new' { Invoke-New }
        'domain' { Assert-Name; New-DomainLab $Name }
        'join' { Assert-Name; Join-Domain (Get-Machine $Name) }
        'add' { Assert-Name; Add-Challenge $Name $On $File }
        'list' { Show-List }
        'start' { Assert-Name; Start-Vm (Get-Machine $Name) }
        'stop' { Assert-Name; Stop-Vm (Get-Machine $Name) }
        'snapshot' { Assert-Name; Save-Snapshot (Get-Machine $Name) 'mine' | Out-Null }
        'revert' { Assert-Name; Invoke-Revert }
        'seal' {
            Assert-Name
            $m = Get-Machine $Name
            if (-not (Confirm-Lab "This shuts $Name down, takes a snapshot, and changes its settings: no internet, no home network, no shared folders or clipboard. Go on?")) { return }
            Stop-Vm $m
            Save-Snapshot $m 'before sealing' | Out-Null
            Protect-Machine $m
        }
        'isolation' { Assert-Name; if (-not (Test-Isolation (Get-Machine $Name))) { throw "$Name is NOT cut off. Don't open malware in it." } }
        'kernel' { Assert-Name; Connect-Kernel (Get-Machine $Name) $Debugger }
        'forget' {
            Assert-Name
            Get-Machine $Name | Out-Null
            $state = Get-LabState
            $state.machines = @($state.machines | Where-Object { $_.name -ne $Name })
            Save-LabState $state
            Write-Good "$Name is off the list. Its files are untouched."
        }
        'pc' { if ($Name -notin 'list', 'install', 'uninstall') { throw 'Say: .\lab pc list, install or uninstall' }; Use-Pc $Name $Only }
        default { throw "There is no command '$Command'. '.\lab help' lists them." }
    }
} catch {
    if ($env:SECURITY_LAB_DEBUG) { Write-Host $_.ScriptStackTrace }
    Write-Host "[x] $($_.Exception.Message)" -ForegroundColor Red
    exit 1
}
