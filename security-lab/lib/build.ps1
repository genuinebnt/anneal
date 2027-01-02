# Building the machines the owner does not have yet. Each step is remembered, so a build that stopped can be started again.

function New-VmxText([string]$Name, $Spec, [string]$GuestOs, [string[]]$Cds) {
    $lines = @(
        '.encoding = "UTF-8"', 'config.version = "8"', 'virtualHW.version = "19"', "displayName = `"$Name`"", "guestOS = `"$GuestOs`"",
        'firmware = "bios"', "memsize = `"$($Spec.memory)`"", "numvcpus = `"$($Spec.cpus)`"", "cpuid.coresPerSocket = `"$($Spec.cpus)`"",
        'pciBridge0.present = "TRUE"', 'hpet0.present = "TRUE"', 'vmci0.present = "TRUE"', 'usb.present = "TRUE"', 'ehci.present = "TRUE"',
        'svga.autodetect = "TRUE"', 'svga.vramSize = "268435456"', 'mks.enable3d = "FALSE"', 'tools.syncTime = "TRUE"', 'uuid.action = "create"',
        'sata0.present = "TRUE"', 'sata0:0.present = "TRUE"', 'sata0:0.fileName = "disk.vmdk"',
        'ethernet0.present = "TRUE"', 'ethernet0.virtualDev = "e1000e"', 'ethernet0.connectionType = "nat"', 'ethernet0.addressType = "generated"',
        'floppy0.present = "FALSE"', 'sound.present = "FALSE"',
        'serial0.present = "TRUE"', 'serial0.fileType = "file"', 'serial0.fileName = "serial.log"', 'serial0.startConnected = "TRUE"'
    )
    foreach ($bridge in 4, 5, 6, 7) {
        $lines += "pciBridge$bridge.present = `"TRUE`"", "pciBridge$bridge.virtualDev = `"pcieRootPort`"", "pciBridge$bridge.functions = `"8`""
    }
    $n = 1
    foreach ($cd in $Cds) {
        $lines += "sata0:$n.present = `"TRUE`"", "sata0:$n.deviceType = `"cdrom-image`"", "sata0:$n.fileName = `"$cd`"", "sata0:$n.startConnected = `"TRUE`""
        $n++
    }
    return ($lines -join "`n") + "`n"
}

function Invoke-DiskTool([string[]]$Arguments) {
    $tool = Get-VMwareTool 'vmware-vdiskmanager.exe'
    & $tool @Arguments | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "VMware's disk tool failed ($LASTEXITCODE): $($Arguments -join ' ')" }
}

function Get-Download([string]$Name) {
    $d = (Read-LabJson 'downloads.json').$Name
    return Get-LabFile $d.url $d.sha256 $d.file
}

function Format-Template([string]$Name, [string]$Computer, $Spec) {
    $text = [IO.File]::ReadAllText((Join-Path $script:LabRoot "templates/$Name"))
    $values = @{
        '@COMPUTER@' = $Computer; '@USER@' = $Spec.user; '@PASSWORD@' = $Spec.password
        '@IMAGE@' = "$((Read-LabJson 'downloads.json').windows.image)"
    }
    foreach ($key in $values.Keys) { $text = $text.Replace($key, $values[$key]) }
    return $text
}

function New-WindowsMachine([string]$Name, $Spec, [string]$Folder) {
    $windows = Get-Download 'windows'
    $tools = try { Get-VMwareTool 'windows.iso' } catch { Get-Download 'vmware-tools' }
    $answers = Join-Path (Get-LabPath 'work') "$Name-answers"
    New-Item -ItemType Directory -Force (Join-Path $answers 'lab') | Out-Null
    Write-TextFile (Join-Path $answers 'autounattend.xml') (Format-Template 'autounattend.xml' $Name $Spec) -Dos
    Write-TextFile (Join-Path $answers 'lab/firstboot.ps1') ([IO.File]::ReadAllText((Join-Path $script:LabRoot 'guest/firstboot.ps1'))) -Dos
    New-LabIso $answers (Join-Path $Folder 'answers.iso') 'LAB' | Out-Null
    Invoke-DiskTool @('-c', '-s', "$($Spec.disk)GB", '-a', 'lsilogic', '-t', '0', (Join-Path $Folder 'disk.vmdk'))
    # "windows9-64" is VMware's name for Windows 10 and newer. Its Windows 11 type insists on an encrypted VM with a TPM,
    # which vmrun can't work in.
    $vmx = Join-Path $Folder "$Name.vmx"
    Write-TextFile $vmx (New-VmxText $Name $Spec 'windows9-64' @($windows, 'answers.iso', $tools)) -Dos
    return $vmx
}

function New-UbuntuMachine([string]$Name, $Spec, [string]$Folder) {
    $image = Get-Download 'ubuntu'
    $seed = Join-Path (Get-LabPath 'work') "$Name-answers"
    New-Item -ItemType Directory -Force $seed | Out-Null
    Write-TextFile (Join-Path $seed 'user-data') (Format-Template 'user-data' $Name $Spec)
    Write-TextFile (Join-Path $seed 'meta-data') "instance-id: $Name`nlocal-hostname: $Name`n"
    New-LabIso $seed (Join-Path $Folder 'answers.iso') 'cidata' | Out-Null
    $disk = Join-Path $Folder 'disk.vmdk'
    Invoke-DiskTool @('-r', $image, '-t', '0', $disk)
    Invoke-DiskTool @('-x', "$($Spec.disk)GB", $disk)
    $vmx = Join-Path $Folder "$Name.vmx"
    Write-TextFile $vmx (New-VmxText $Name $Spec 'ubuntu-64' @('answers.iso')) -Dos
    return $vmx
}

function New-KaliMachine([string]$Name, $Spec, [string]$Folder) {
    Write-Step 'Unpacking Kali'
    & (Get-SevenZip) x -y "-o$Folder" (Get-Download 'kali') | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Could not unpack Kali ($LASTEXITCODE). Is the disk full?" }
    return Set-ImportedVm $Name $Spec $Folder
}

function New-RemnuxMachine([string]$Name, $Spec, [string]$Folder) {
    Write-Step 'Importing REMnux'
    & (Get-VMwareTool 'ovftool.exe') --acceptAllEulas "--name=$Name" (Get-Download 'remnux') $Folder | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "VMware's import tool failed ($LASTEXITCODE). Is the disk full?" }
    return Set-ImportedVm $Name $Spec $Folder
}

function Set-ImportedVm([string]$Name, $Spec, [string]$Folder) {
    $vmx = @(Get-ChildItem -Recurse -Path $Folder -Filter '*.vmx')[0].FullName
    Set-Vmx $vmx @{
        'displayName' = $Name; 'memsize' = "$($Spec.memory)"; 'numvcpus' = "$($Spec.cpus)"; 'uuid.action' = 'create'
        'ethernet0.present' = 'TRUE'; 'ethernet0.connectionType' = 'nat'
    }
    return $vmx
}

# One copy of the machine record with the built-in Administrator's sign-in, for the few things that need it.
function Get-AdminView($Machine) {
    $admin = $Machine.PSObject.Copy()
    $admin.user = 'Administrator'
    return $admin
}

function Set-UacPrompt($Machine, [int]$Value) {
    Invoke-Guest (Get-AdminView $Machine) 'C:\Windows\System32\reg.exe' @('add',
        'HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System', '/v', 'ConsentPromptBehaviorAdmin', '/t', 'REG_DWORD', '/d', "$Value", '/f') | Out-Null
}

function Start-Evaluation($Machine) {
    $admin = Get-AdminView $Machine
    New-GuestFolder $admin 'C:\lab'
    Send-Text $admin 'activate.cmd'
    Invoke-Guest $admin 'C:\Windows\System32\cmd.exe' @('/c', 'C:\lab\activate.cmd') -AllowFailure | Out-Null
    $local = Join-Path (Get-LabPath 'work') "$($Machine.name)-licence.txt"
    Copy-FromGuest $admin 'C:\lab\licence.txt' $local
    if (-not (Select-String -Quiet -Path $local -Pattern 'License Status: Licensed')) {
        Write-Warn "Microsoft did not start the 90-day evaluation in $($Machine.name). Until it does, Windows may shut itself down every hour. What it said is in $local"
    }
}

function Get-DefenderAnswer($Admin, [string]$Script) {
    Invoke-Guest $Admin 'C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe' @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "C:\lab\$Script") -AllowFailure | Out-Null
    $local = Join-Path (Get-LabPath 'work') "$($Admin.name)-defender.txt"
    Copy-FromGuest $Admin 'C:\lab\defender.txt' $local
    $answer = "$(Get-Content $local | Select-Object -First 1)"
    if ($answer -like 'failed*') { throw "Microsoft Defender could not be turned off in $($Admin.name) ($answer). It would delete the tools and every sample." }
    return $answer
}

# Only a person in the machine can switch Microsoft Defender off. This asks for that, and then makes it last.
function Stop-Defender($Machine) {
    $admin = Get-AdminView $Machine
    Copy-ToGuest $admin (Get-Download 'windows-security') 'C:\lab\securityhealthsetup.exe'
    Send-Text $admin 'defender-check.ps1'
    Send-Text $admin 'defender.ps1'
    $script:asked = $false
    Wait-Until -Minutes 240 -What "Microsoft Defender in $($Machine.name) to be switched off. Run the same command again when it is" {
        $answer = Get-DefenderAnswer $admin 'defender-check.ps1'
        if ($answer -eq 'ready') { return $true }
        if ($answer -eq 'waiting' -and -not $script:asked) {
            $script:asked = $true
            Write-Warn "Two switches only you can turn off, in the window of $($Machine.name):"
            Write-Note '1. Press Win+R, type  windowsdefender://threatsettings  and press Enter.'
            Write-Note '2. Scroll down and switch Tamper Protection off. Answer Yes.'
            Write-Note '3. Scroll back up and switch Real-time protection off. Answer Yes.'
            Write-Note 'This carries on by itself after that. Microsoft Defender has to be off in this machine, because it deletes the tools and the samples.'
        }
        return $false
    }
    $answer = Get-DefenderAnswer $admin 'defender.ps1'
    if ($answer -ne 'off') { throw "Microsoft Defender is still on in $($Machine.name). Switch both off there again, then run the same command." }
    Write-Good "Microsoft Defender is off in $($Machine.name)."
}

function Set-Stage($Machine, [string]$Stage) {
    $Machine.stage = $Stage
    Save-Machine $Machine
}

function Build-Machine([string]$Name, $Spec) {
    $folder = Join-Path (Get-LabPath 'vms') $Name
    $known = @((Get-LabState).machines | Where-Object { $_.name -eq $Name })
    if ($known) { $machine = $known[0] }
    else {
        if (Test-Path $folder) {
            throw "The folder $folder already exists, from a build that stopped early or a machine of your own. Move or delete it, then run this again."
        }
        New-Item -ItemType Directory -Force $folder | Out-Null
        Write-Step "Making $Name"
        $vmx = switch ($Spec.from) {
            'windows' { New-WindowsMachine $Name $Spec $folder }
            'ubuntu' { New-UbuntuMachine $Name $Spec $folder }
            'kali' { New-KaliMachine $Name $Spec $folder }
            'remnux' { New-RemnuxMachine $Name $Spec $folder }
        }
        $machine = [pscustomobject]@{
            name = $Name; vmx = $vmx; origin = 'built'; os = $(if ($Spec.from -eq 'windows') { 'win11' } else { 'linux' }); bits = 64
            kind = $(if ($Name -eq 'kali') { 'kali' } elseif ($Spec.sealed) { 'malware' } else { 'core' })
            user = $Spec.user; password = (Protect-Password $Spec.password); sealed = $false; stage = 'made'
        }
        Save-Machine $machine
    }

    if ($machine.stage -eq 'made') {
        Start-Vm $machine
        $wait = @{ windows = 'C:\lab\firstboot.done'; ubuntu = '/var/lib/lab/ready' }[$Spec.from]
        if ($wait) {
            Write-Step "$Name is installing itself. Nothing to press; this takes a while."
            Wait-Until -Minutes 180 -What "$Name to finish installing" { Test-GuestFile $machine $wait }
            Start-Sleep -Seconds ($script:PollSeconds * 6)
        }
        Wait-Guest $machine 20
        Set-Stage $machine 'installed'
    }
    if ($machine.stage -eq 'installed') {
        if ($Spec.from -eq 'windows') {
            Start-Vm $machine
            Wait-Guest $machine 20
            Start-Evaluation $machine
            if ($Spec.defender -eq 'off') { Stop-Defender $machine }
        }
        if ($Spec.tools) {
            Start-Vm $machine
            Wait-Guest $machine 20
            if ($machine.os -ne 'linux') { Set-UacPrompt $machine 0 }
            $survey = Get-Survey $machine
            $missing = Show-Tools $machine $survey
            if ($missing) { Install-Tools $machine $survey $missing }
            if ($machine.os -ne 'linux') { Set-UacPrompt $machine 5 }
        }
        Set-Stage $machine 'tools'
    }
    if ($machine.stage -eq 'tools') {
        if ($Spec.sealed) { Set-SealedNetwork $machine; Protect-Machine $machine }
        else { Stop-Vm $machine }
        # The installation discs are no longer needed, and a linked ISO would stop the machine if the file moved.
        if ($Spec.from -in 'windows', 'ubuntu') {
            Set-Vmx $machine.vmx @{ 'sata0:1.present' = 'FALSE'; 'sata0:2.present' = 'FALSE'; 'sata0:3.present' = 'FALSE' }
        }
        Save-Snapshot $machine 'clean' | Out-Null
        Set-Stage $machine 'done'
    }
    Write-Good "$Name is ready."
}

# The address inside the sealed segment. Done while the machine is still being built.
function Set-SealedNetwork($Machine) {
    Start-Vm $Machine
    Wait-Guest $Machine 20
    if ($Machine.os -eq 'linux') { Invoke-LinuxRoot $Machine 'remnux-network.sh' @() | Out-Null; return }
    $admin = Get-AdminView $Machine
    Send-Text $admin 'malware-network.cmd'
    Invoke-Guest $admin 'C:\Windows\System32\cmd.exe' @('/c', 'C:\lab\malware-network.cmd') -AllowFailure | Out-Null
}

# Takes a machine off every network but the lab's own segment, and closes the ways to this PC.
function Protect-Machine($Machine) {
    Stop-Vm $Machine
    Set-Vmx $Machine.vmx (Get-SealChanges (Read-Vmx $Machine.vmx) (Get-LabState).segment)
    Assert-Sealed $Machine
    $Machine.sealed = $true
    Save-Machine $Machine
    Write-Good "$($Machine.name) is sealed: no internet, no home network, no shared folders, no shared clipboard."
}

function Get-HostAddresses {
    return @([Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces() | ForEach-Object { $_.GetIPProperties().UnicastAddresses } |
        Where-Object { $_.Address.AddressFamily -eq 'InterNetwork' -and -not [Net.IPAddress]::IsLoopback($_.Address) } | ForEach-Object { $_.Address.ToString() })
}

# Reads the settings, then has the machine itself try the internet and this PC.
function Test-Isolation($Machine) {
    $open = @(Get-Exposure (Read-Vmx $Machine.vmx) (Get-LabState).segment)
    foreach ($line in $open) { Write-Warn $line }
    if (-not (Test-VmRunning $Machine.vmx)) {
        Write-Note "$($Machine.name) is off, so only its settings were checked. Start it and run this again to test it from the inside."
        return $open.Count -eq 0
    }
    Wait-Guest $Machine
    $addresses = Get-HostAddresses
    $folder = Get-GuestFolder $Machine
    New-GuestFolder $Machine $folder
    $local = Join-Path (Get-LabPath 'work') "$($Machine.name)-reach.txt"
    Write-Step "$($Machine.name) is now trying to reach the internet and this PC"
    if ($Machine.os -eq 'linux') {
        Send-Text $Machine 'linux-check.sh'
        Invoke-Guest $Machine '/bin/bash' @("$folder/linux-check.sh", ($addresses -join ',')) | Out-Null
        Copy-FromGuest $Machine "$folder/reach.txt" $local
    } else {
        Send-Text $Machine 'windows-check.cmd'
        Send-Text $Machine 'windows-check.ps1'
        Invoke-Guest $Machine 'C:\Windows\System32\cmd.exe' (@('/c', 'C:\lab\windows-check.cmd') + $addresses) -AllowFailure | Out-Null
        Copy-FromGuest $Machine "$folder\reach.txt" $local
    }
    $lines = @(Get-Content $local)
    if ($lines -notcontains '@@ports' -or $lines -notcontains '@@end') { throw 'The test did not finish in the machine, so nothing is proven. Run it again.' }
    $reached = @($lines | Where-Object { $_ -like 'reached *' })
    foreach ($line in $reached) { Write-Warn $line }
    $ok = -not $open -and -not $reached
    if ($ok) { Write-Good "$($Machine.name) reached nothing: not the internet, and none of this PC's addresses ($($addresses -join ', '))." }
    return $ok
}

# Lets a debugger on this PC or in another machine control the kernel of the target.
function Connect-Kernel($Target, [string]$Debugger) {
    $version = if ($Target.os -eq 'win7') { 'win7' } else { 'net' }
    if ($Target.os -in 'xp', 'linux') { throw "This sets up Windows 7, 10 and 11. For $($Target.os), see the README." }
    if (-not (Confirm-Lab "This switches $($Target.name) into debugging and test-signing mode, after a snapshot. Go on?")) { return }
    Save-Snapshot $Target 'before kernel debugging' | Out-Null
    $hevd = Join-Path (Get-LabPath 'work') 'hevd'
    Expand-Archive -Force (Get-Download 'hevd') $hevd
    $driver = Join-Path $hevd "driver/vulnerable/$(if ($Target.bits -eq 64) { 'x64' } else { 'x86' })/HEVD.sys"

    if ($version -eq 'win7') {
        # Windows 7 can't be debugged over a network, so it gets a serial port that ends in a pipe on this PC.
        Stop-Vm $Target
        $settings = Read-Vmx $Target.vmx
        $port = 0
        while ($settings["serial$port.present"] -eq 'TRUE') { $port++ }
        Set-Vmx $Target.vmx @{
            "serial$port.present" = 'TRUE'; "serial$port.fileType" = 'pipe'; "serial$port.fileName" = "\\.\pipe\$($Target.name)"
            "serial$port.pipe.endPoint" = 'server'; "serial$port.tryNoRxLoss" = 'TRUE'; "serial$port.startConnected" = 'TRUE'
        }
        $arguments = @('serial', "$($port + 1)")
        $command = "windbgx -k com:pipe,port=\\.\pipe\$($Target.name),resets=0,reconnect"
        $where = 'on this PC'
    } else {
        $random = New-Object Random
        $key = (1..4 | ForEach-Object { $random.Next(100000, 999999) }) -join '.'
        if ($Debugger -eq 'pc') {
            $address = @([Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces() | Where-Object { $_.Name -like '*VMnet8*' } |
                ForEach-Object { $_.GetIPProperties().UnicastAddresses } | Where-Object { $_.Address.AddressFamily -eq 'InterNetwork' } | ForEach-Object { $_.Address.ToString() })[0]
            if (-not $address) { throw "This PC has no VMnet8 network card. Turn it on in VMware's Virtual Network Editor, or name a machine with -Debugger." }
            $where = 'on this PC'
        } else {
            $other = Get-Machine $Debugger
            Start-Vm $other
            $address = (Invoke-Vmrun @('getGuestIPAddress', $other.vmx, '-wait')).Trim()
            $where = "in $Debugger"
        }
        $arguments = @('net', $address, $key)
        $command = "windbgx -k net:port=50000,key=$key"
    }

    Start-Vm $Target
    Wait-Guest $Target
    New-GuestFolder $Target 'C:\lab'
    Copy-ToGuest $Target $driver 'C:\lab\HEVD.sys'
    Send-Text $Target 'kernel-target.cmd'
    if ($Target.origin -eq 'built') {
        Invoke-Guest (Get-AdminView $Target) 'C:\Windows\System32\cmd.exe' (@('/c', 'C:\lab\kernel-target.cmd') + $arguments) -AllowFailure | Out-Null
    } else {
        Write-Step "Sign in to $($Target.name) and press Yes if Windows asks."
        Invoke-Guest $Target 'C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe' @('-NoProfile', '-Command',
            "Start-Process cmd.exe -Verb RunAs -Wait -ArgumentList '/c C:\lab\kernel-target.cmd $($arguments -join ' ')'") -OnScreen | Out-Null
    }
    $local = Join-Path (Get-LabPath 'work') "$($Target.name)-kernel.txt"
    Copy-FromGuest $Target 'C:\lab\kernel.txt' $local
    if (-not (Select-String -Quiet -Path $local -Pattern '^\s*debug\s+Yes')) { throw "Windows did not accept the debug settings. What it said is in $local" }
    Stop-Vm $Target
    Write-Good "$($Target.name) is set up. Now:"
    Write-Note "1. Start this $where`: $command"
    if ($version -eq 'net') { Write-Note '   Let WinDbg through the Windows firewall when it asks.' }
    Write-Note "2. Start the target: .\lab start $($Target.name)"
    Write-Note "3. In the target, as administrator: sc start HEVD"
}
