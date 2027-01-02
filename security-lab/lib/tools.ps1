# Finding out what a machine has, and installing what it lacks.

# Runs the survey in the machine and returns what it found.
function Get-Survey($Machine) {
    $folder = Get-GuestFolder $Machine
    New-GuestFolder $Machine $folder
    $local = Join-Path (Get-LabPath 'work') "$($Machine.name)-survey.txt"
    Write-Step "Looking at what is on $($Machine.name) (this changes nothing)"
    if ($Machine.os -eq 'linux') {
        Send-Text $Machine 'survey.sh'
        Invoke-Guest $Machine '/bin/bash' @("$folder/survey.sh") | Out-Null
        Copy-FromGuest $Machine "$folder/survey.txt" $local
    } else {
        Send-Text $Machine 'survey.cmd'
        Invoke-Guest $Machine 'C:\Windows\System32\cmd.exe' @('/c', 'C:\lab\survey.cmd') -AllowFailure | Out-Null
        Copy-FromGuest $Machine "$folder\survey.txt" $local
    }
    return ConvertFrom-Survey ([IO.File]::ReadAllLines($local))
}

# Copies one of the scripts in guest\ into the machine, with the line ends its system wants.
function Send-Text($Machine, [string]$Name) {
    $text = [IO.File]::ReadAllText((Join-Path $script:LabRoot "guest/$Name"))
    $copy = Join-Path (Get-LabPath 'work') $Name
    Write-TextFile $copy $text -Dos:($Machine.os -ne 'linux')
    $slash = if ($Machine.os -eq 'linux') { '/' } else { '\' }
    Copy-ToGuest $Machine $copy ((Get-GuestFolder $Machine) + $slash + $Name)
}

function ConvertFrom-Survey([string[]]$Lines) {
    $parts = @{}
    $part = ''
    foreach ($line in $Lines) {
        if ($line -match '^@@(\w+)') { $part = $Matches[1]; $parts[$part] = New-Object Collections.Generic.List[string]; continue }
        if ($part -and $line.Trim()) { $parts[$part].Add($line.Trim()) }
    }
    if (-not $parts.ContainsKey('end')) { throw 'The survey did not finish in the machine. Run the command again.' }
    $version = $parts['version'] -join ' '
    $os = switch -Regex ($version) {
        '\b5\.1\.\d' { 'xp'; break }
        '\b6\.1\.\d' { 'win7'; break }
        '\b10\.0\.(\d+)' { if ([int]$Matches[1] -ge 22000) { 'win11' } else { 'win10' }; break }
        '^(ubuntu|debian|kali|remnux)' { 'linux'; break }
        default { 'unknown' }
    }
    $names = New-Object 'Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
    $paths = New-Object 'Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
    foreach ($path in @($parts['files'])) {
        # This lab's own working folder holds installers, not installed tools.
        if (-not $path -or $path -like 'C:\lab\*' -or $path -like 'C:\Windows\*') { continue }
        $paths.Add($path) | Out-Null
        $names.Add(($path -split '[\\/]')[-1]) | Out-Null
    }
    return [pscustomobject]@{
        Version  = $version
        Os       = $os
        Bits     = if (($parts['bits'] -join '') -match '64') { 64 } else { 32 }
        Names    = $names
        Paths    = $paths
        Packages = @($parts['packages'])
        Apps     = @($parts['apps'])
        Defender = [bool]@($parts['defender']).Count
    }
}

# Which of the lists in tools.json fits a machine.
function Get-ToolList([string]$Os, [int]$Bits, [string]$Kind) {
    $all = Read-LabJson 'tools.json'
    if ($Os -eq 'linux') { return @($(if ($Kind -eq 'kali') { $all.kali } else { $all.linux })) }
    if ($Os -in 'xp', 'win7' -or $Bits -eq 32) {
        $system = if ($Os -eq 'xp') { 'xp' } else { 'win7' }
        return @($all.legacy | Where-Object { $_.systems -contains $system -and $_.bits -in 'any', "$Bits" })
    }
    return @($all.windows | Where-Object { $Kind -eq 'malware' -or $_.group -eq 'core' })
}

function Test-ToolPresent($Tool, $Survey) {
    if ($Tool.package -and $Survey.Packages -contains $Tool.package) { return $true }
    if ($Tool.id -eq 'windbg' -and @($Survey.Apps | Where-Object { $_ -like 'Microsoft.WinDbg*' }).Count) { return $true }
    if ($Tool.installed -and $Survey.Paths.Contains($Tool.installed)) { return $true }
    if ($Tool.folder -and @($Survey.Paths | Where-Object { $_ -like "C:\Tools\$($Tool.folder)\*" }).Count) { return $true }
    $found = @($Tool.find | Where-Object { $_ -and $Survey.Names.Contains($_) })
    # On Linux every command has to be there; a Windows tool may be known by any one of its names.
    if ($Tool.apt -or $Survey.Os -eq 'linux') { return @($Tool.find).Count -gt 0 -and $found.Count -eq @($Tool.find).Count }
    return $found.Count -gt 0
}

function Get-MachineKind($Machine) {
    if ($Machine.kind) { return $Machine.kind }
    return 'core'
}

# Prints what is there and what is missing, and returns the missing tools.
function Show-Tools($Machine, $Survey) {
    $list = Get-ToolList $Survey.Os $Survey.Bits (Get-MachineKind $Machine)
    $missing = @($list | Where-Object { -not (Test-ToolPresent $_ $Survey) })
    Write-Host ''
    Write-Host "$($Machine.name): $($Survey.Version), $($Survey.Bits)-bit"
    foreach ($tool in $list) {
        if ($missing -contains $tool) { Write-Host "  missing  $($tool.name)  ($($tool.id))" -ForegroundColor Yellow }
        else { Write-Host "  there    $($tool.name)" -ForegroundColor Green }
    }
    Write-Host ''
    Write-Host "$($list.Count - $missing.Count) of $($list.Count) tools are there."
    return $missing
}

function Install-Tools($Machine, $Survey, $Tools) {
    if ($Survey.Os -eq 'linux') { Install-LinuxTools $Machine $Tools }
    elseif (Test-Legacy $Survey) { Install-LegacyTools $Machine $Tools }
    else { Install-WindowsTools $Machine $Survey $Tools }
}

function Test-Legacy($Survey) { return $Survey.Os -in 'xp', 'win7' -or ($Survey.Os -ne 'linux' -and $Survey.Bits -eq 32) }

# Follows a status file in the machine until the job's "done" file appears, printing each new line.
function Watch-Guest($Machine, [string]$StatusFile, [string]$DoneFile, [int]$Minutes) {
    $local = Join-Path (Get-LabPath 'work') "$($Machine.name)-status.txt"
    $script:shown = 0
    $print = {
        if ((Invoke-Vmrun @('copyFileFromGuestToHost', $Machine.vmx, $StatusFile, $local) -Machine $Machine -AllowFailure).Ok) {
            $lines = @(Get-Content $local)
            for (; $script:shown -lt $lines.Count; $script:shown++) { Write-Note $lines[$script:shown] }
        }
    }
    Wait-Until -Minutes $Minutes -What "$($Machine.name) to finish" { & $print; Test-GuestFile $Machine $DoneFile }
    & $print
    if (Test-Path $local) { return @(Get-Content $local | Where-Object { $_ -match '^failed' }) }
    return @()
}

function Install-WindowsTools($Machine, $Survey, $Tools) {
    if ($Survey.Defender -and $Machine.kind -ne 'malware') {
        Write-Warn "Microsoft Defender is on in $($Machine.name). It removes some of these tools. FLARE-VM asks for it to be off; this script leaves that to you."
    }
    $request = Join-Path (Get-LabPath 'work') 'request.txt'
    Write-TextFile $request ((@($Tools | ForEach-Object { $_.package }) -join "`n") + "`n") -Dos
    Copy-ToGuest $Machine $request 'C:\lab\request.txt'
    Send-Text $Machine 'windows-tools.ps1'
    Invoke-Guest $Machine 'C:\Windows\System32\cmd.exe' @('/c', 'del', 'C:\lab\tools.done', 'C:\lab\tools.status') -AllowFailure | Out-Null
    Write-Step "Installing $(@($Tools).Count) tools in $($Machine.name). Sign in there, and press Yes if Windows asks."
    Invoke-Guest $Machine 'C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe' `
        @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', 'C:\lab\windows-tools.ps1') -OnScreen -NoWait | Out-Null
    $failed = Watch-Guest $Machine 'C:\lab\tools.status' 'C:\lab\tools.done' 360
    if ($failed) { Write-Warn "$(@($failed).Count) did not install. Run the same command to try those again. The log is C:\lab\tools.log in the machine." }
}

function Install-LinuxTools($Machine, $Tools) {
    $lines = @($Tools | ForEach-Object { if ($_.apt) { "apt $($_.apt)" } else { "do $($_.id)" } })
    $work = Get-LabPath 'work'
    Write-TextFile (Join-Path $work 'request.txt') (($lines -join "`n") + "`n")
    Copy-ToGuest $Machine (Join-Path $work 'request.txt') '/tmp/lab/request.txt'
    Write-Step "Installing $(@($Tools).Count) groups of tools in $($Machine.name)"
    Invoke-LinuxRoot $Machine 'linux-tools.sh' @() '/tmp/lab/tools.status' 240 | Out-Null
}

# Runs one of the guest\*.sh scripts as root and waits for it.
function Invoke-LinuxRoot($Machine, [string]$Script, [string[]]$Arguments, [string]$StatusFile = '/tmp/lab/run.log', [int]$Minutes = 30) {
    New-GuestFolder $Machine '/tmp/lab'
    Send-Text $Machine $Script
    Send-Text $Machine 'run.sh'
    $secret = Join-Path (Get-LabPath 'work') 'password'
    try {
        Write-TextFile $secret (Unprotect-Password $Machine.password)
        Copy-ToGuest $Machine $secret '/tmp/lab/password'
    } finally { Remove-Item -Force -ErrorAction SilentlyContinue $secret }
    Invoke-Guest $Machine '/bin/rm' @('-f', '/tmp/lab/run.done') -AllowFailure | Out-Null
    Invoke-Guest $Machine '/bin/bash' (@('/tmp/lab/run.sh', "/tmp/lab/$Script") + $Arguments) -NoWait | Out-Null
    $failed = Watch-Guest $Machine $StatusFile '/tmp/lab/run.done' $Minutes
    $local = Join-Path (Get-LabPath 'work') "$($Machine.name)-run.done"
    Copy-FromGuest $Machine '/tmp/lab/run.done' $local
    $code = (Get-Content $local | Select-Object -First 1)
    if ($code -ne '0') { Write-Warn "$Script reported a problem ($code). The log is /tmp/lab/run.log in $($Machine.name)." }
    return $failed
}

# The tools for XP and Windows 7 are fetched and checked on this PC, because those systems can no longer open most download
# sites and should not be online. The result is a folder with a setup.cmd that also works when run by hand from a CD.
function New-LegacyBundle($Tools, [string]$Folder) {
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $Folder
    New-Item -ItemType Directory -Force $Folder | Out-Null
    Copy-Item (Get-SevenZip) (Join-Path $Folder '7za.exe')
    $lines = @(
        '@echo off', 'rem Made by lab.ps1. Unpacks each tool into C:\Tools and leaves everything else alone.',
        'if not exist C:\lab mkdir C:\lab', 'if not exist C:\Tools mkdir C:\Tools', 'echo started> C:\lab\tools.status'
    )
    foreach ($tool in $Tools) {
        Copy-Item (Get-LabFile $tool.url $tool.sha256 $tool.file) (Join-Path $Folder $tool.file)
        $file = '%~dp0' + $tool.file
        $lines += "echo installing $($tool.name)"
        $lines += if ($tool.run) { 'start "" /wait ' + $tool.run.Replace('{file}', $file) } else { "`"%~dp07za.exe`" x -y -o`"C:\Tools\$($tool.folder)`" `"$file`" > nul" }
        $lines += "if errorlevel 1 (echo failed $($tool.id)>> C:\lab\tools.status) else (echo ok $($tool.id)>> C:\lab\tools.status)"
    }
    $lines += @('echo done> C:\lab\tools.done', 'echo.', 'echo Finished. The tools are in C:\Tools.')
    Write-TextFile (Join-Path $Folder 'setup.cmd') (($lines -join "`n") + "`n") -Dos
    return $Folder
}

function Get-SevenZip {
    $d = (Read-LabJson 'downloads.json').'7zip'
    $exe = Join-Path (Get-LabPath 'downloads') '7za.exe'
    if (-not (Test-Path $exe)) { Expand-Archive -Force (Get-LabFile $d.url $d.sha256 $d.file) (Get-LabPath 'downloads') }
    return $exe
}

function Install-LegacyTools($Machine, $Tools) {
    $folder = New-LegacyBundle $Tools (Join-Path (Get-LabPath 'work') "$($Machine.name)-tools")
    Write-Step "Copying $(@($Tools).Count) tools into $($Machine.name)"
    New-GuestFolder $Machine 'C:\lab\tools'
    foreach ($file in Get-ChildItem $folder) { Copy-ToGuest $Machine $file.FullName "C:\lab\tools\$($file.Name)" }
    Invoke-Guest $Machine 'C:\Windows\System32\cmd.exe' @('/c', 'del', 'C:\lab\tools.done', 'C:\lab\tools.status') -AllowFailure | Out-Null
    Write-Step "Installing. Sign in to $($Machine.name), and press Yes if Windows asks."
    Invoke-Guest $Machine 'C:\Windows\System32\cmd.exe' @('/c', 'C:\lab\tools\setup.cmd') -OnScreen -NoWait | Out-Null
    $failed = Watch-Guest $Machine 'C:\lab\tools.status' 'C:\lab\tools.done' 45
    if ($failed) { Write-Warn 'Some did not install; the lines above say which. Run the same command to try those again.' }
    else { Write-Good 'The tools are in C:\Tools.' }
}

# For a machine vmrun can't work in: the same tools as a CD to attach by hand.
function New-LegacyCd([string]$System, [int]$Bits) {
    $tools = Get-ToolList $System $Bits 'core'
    $folder = New-LegacyBundle $tools (Join-Path (Get-LabPath 'work') "$System-$Bits-cd")
    $iso = Join-Path (Get-LabPath 'cds') "lab-tools-$System-$Bits.iso"
    New-LabIso $folder $iso 'LABTOOLS' | Out-Null
    return $iso
}
