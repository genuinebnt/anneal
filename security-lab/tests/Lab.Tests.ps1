# Runs on Linux, as root:  pwsh -c "Invoke-Pester security-lab/tests"   Windows guests need Wine (with 32-bit support).
# VMware itself is replaced by tests/fake/vmrun.exe, so these prove the scripts' own logic, not VMware's behaviour.
BeforeDiscovery { $script:haveWine = [bool](Get-Command wine -ErrorAction SilentlyContinue) }

BeforeAll {
    $script:lab = Join-Path $PSScriptRoot '../lib/lab.ps1'
    $env:SECURITY_LAB_VMWARE = Join-Path $PSScriptRoot 'fake'
    $env:SECURITY_LAB_POLL = '0.2'
    $env:SECURITY_LAB_NO_BROWSER = '1'
    foreach ($part in 'core', 'vmware', 'iso', 'tools', 'build', 'challenges') { . (Join-Path $PSScriptRoot "../lib/$part.ps1") }

    # Not in Pester's own TestDrive: its clean-up follows links, and Wine links drive Z: to the whole of this computer's disk.
    $script:place = (New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) "security-lab-$PID")).FullName

    function New-Place {
        $env:FAKE_VMWARE = Join-Path $script:place ([guid]::NewGuid())
        $env:SECURITY_LAB_HOME = Join-Path $env:FAKE_VMWARE 'home'
        New-Item -ItemType Directory -Force (Join-Path $env:FAKE_VMWARE 'guests'), $env:SECURITY_LAB_HOME | Out-Null
        $script:LabHome = $env:SECURITY_LAB_HOME
    }
    function Use-Wine([string]$Prefix) {
        $clean = '-i', 'PATH=/usr/bin:/bin', "HOME=$env:FAKE_VMWARE", "WINEPREFIX=$Prefix", 'WINEDEBUG=-all'
        if ($Prefix -match 'win32|/xp') { $clean += 'WINEARCH=win32' }
        & env @clean @args *> $null
        & env @clean wineserver -w
        & find (Join-Path $Prefix 'dosdevices') -type l -not -name 'c:' -delete
    }
    function New-FakeVm([string]$Name, [string]$Guest, [string]$Extra = '') {
        $vmx = Join-Path $env:FAKE_VMWARE "$Name.vmx"
        Set-Content $vmx (@('.encoding = "UTF-8"', "displayName = `"$Name`"", "guestOS = `"$Guest`"", 'memsize = "1024"',
                'ethernet0.present = "TRUE"', 'ethernet0.connectionType = "nat"', 'annotation = "keep = me"', $Extra) | Where-Object { $_ })
        $root = Join-Path $env:FAKE_VMWARE "guests/$Name"
        if ($Guest -match 'win') {
            $prefix = Join-Path $script:place $(if ($Guest -match '64') { 'win64' } else { 'win32' })
            if (-not (Test-Path $prefix)) { Use-Wine $prefix wineboot -i }
            & cp -a $prefix $root
        } else {
            New-Item -ItemType Directory -Force (Join-Path $root 'etc'), (Join-Path $root 'tmp'), (Join-Path $root 'home/me') | Out-Null
            Set-Content (Join-Path $root 'etc/hostname') $Name
        }
        return $vmx
    }
    function Use-Lab {
        $out = & pwsh -NoProfile -File $script:lab @args *>&1 | Out-String
        $script:code = $LASTEXITCODE
        return $out
    }
    # Adopts a running machine and answers no to installing tools.
    function Use-LabNoTools([string]$Name, [string]$Vmx) {
        Invoke-Vmrun @('start', $Vmx) | Out-Null
        return & pwsh -NoProfile -Command "function global:Read-Host { 'n' }; & '$script:lab' adopt $Name -Vmx '$Vmx' -User me -Password pw" *>&1 | Out-String
    }
    function Get-Calls { return @(Get-Content (Join-Path $env:FAKE_VMWARE 'calls.log') | ConvertFrom-Json) }
    function Get-GuestPath([string]$Name, [string]$Path) { return Join-Path $env:FAKE_VMWARE "guests/$Name/$Path" }
}
AfterAll { & rm -rf --one-file-system $script:place }

Describe 'settings files' {
    BeforeEach { New-Place }
    It 'changes only what it was asked to change' {
        $vmx = New-FakeVm 'a' 'ubuntu-64'
        Set-Vmx $vmx @{ memsize = '2048'; 'ethernet0.connectiontype' = 'pvn'; 'new.key' = 'x'; guestOS = $null }
        $now = Get-Content $vmx
        $now | Should -Contain 'memsize = "2048"'
        $now | Should -Contain 'annotation = "keep = me"'
        $now | Should -Contain 'new.key = "x"'
        $now -match 'guestOS' | Should -BeNullOrEmpty
        @($now -match '(?i)connectiontype').Count | Should -Be 1
    }
    It 'keeps accented names whole in files that are not UTF-8' {
        $vmx = Join-Path $env:FAKE_VMWARE 'old.vmx'
        $latin = [Text.Encoding]::GetEncoding('windows-1252')
        [IO.File]::WriteAllText($vmx, ".encoding = `"windows-1252`"`r`nscsi0:0.fileName = `"D:\Mes syst`u{e8}mes\xp.vmdk`"`r`n", $latin)
        Set-Vmx $vmx @{ memsize = '512' }
        [IO.File]::ReadAllText($vmx, $latin) | Should -Match "syst`u{e8}mes"
    }
    It 'refuses to edit a running machine' {
        $vmx = New-FakeVm 'a' 'ubuntu-64'
        Invoke-Vmrun @('start', $vmx) | Out-Null
        { Set-Vmx $vmx @{ memsize = '1' } } | Should -Throw '*Shut the machine down*'
    }
}

Describe 'isolation' {
    BeforeAll { $segment = '52 ab 00 00 00 00 00 00-00 00 00 00 00 00 00 01' }
    BeforeEach { New-Place }
    It 'sees <type> as open' -ForEach @(@{ type = 'nat' }, @{ type = 'bridged' }, @{ type = 'hostonly' }, @{ type = 'custom' }, @{ type = 'pvn' }, @{ type = '' }) {
        $settings = @{ 'ethernet0.present' = 'TRUE'; 'ethernet0.connectiontype' = $type }
        @(Get-Exposure $settings $segment | Where-Object { $_ -match '^ethernet0' }).Count | Should -Be 1
    }
    It 'closes every card, shared folder and clipboard route' {
        $vmx = New-FakeVm 'a' 'windows9-64' "ethernet1.present = `"TRUE`"`nethernet1.connectionType = `"bridged`"`nsharedFolder0.present = `"TRUE`"`nsharedFolder0.enabled = `"TRUE`"`nsharedFolder0.hostPath = `"C:\Users`""
        @(Get-Exposure (Read-Vmx $vmx) $segment).Count | Should -BeGreaterThan 4
        Set-Vmx $vmx (Get-SealChanges (Read-Vmx $vmx) $segment)
        Get-Exposure (Read-Vmx $vmx) $segment | Should -BeNullOrEmpty
    }
    It 'will not start a sealed machine whose settings were opened again' {
        $vmx = New-FakeVm 'a' 'ubuntu-64'
        Use-Lab adopt a -Vmx $vmx -User root -Password pw -Yes -Only hex | Out-Null
        Use-Lab seal a -Yes | Should -Match 'is sealed'
        Use-Lab start a | Out-Null
        $code | Should -Be 0
        Use-Lab stop a | Out-Null
        Set-Vmx $vmx @{ 'ethernet0.connectionType' = 'nat' }
        Use-Lab start a | Should -Match 'is meant to be sealed but is not'
        $code | Should -Be 1
    }
    It 'notices when an old snapshot brings the network back' {
        $vmx = New-FakeVm 'a' 'ubuntu-64'
        Use-Lab adopt a -Vmx $vmx -User root -Password pw | Out-Null
        Invoke-Vmrun @('start', $vmx) | Out-Null
        Use-Lab adopt a -Vmx $vmx -User root -Password pw -Yes -Only hex | Out-Null
        Use-Lab seal a -Yes | Out-Null
        Use-Lab revert a -Yes | Should -Match 'from before a was sealed'
        (Get-Machine 'a').sealed | Should -BeFalse
    }
    It 'reports a machine that can still reach things' {
        $vmx = New-FakeVm 'a' 'ubuntu-64'
        Use-Lab adopt a -Vmx $vmx -User root -Password pw -Yes -Only hex | Out-Null
        Use-Lab isolation a | Should -Match 'NOT cut off'
        $code | Should -Be 1
    }
}

Describe 'a Linux machine of your own' {
    BeforeEach { New-Place; $vmx = New-FakeVm 'box' 'ubuntu-64' }
    It 'takes a snapshot before it touches anything, and keeps the settings file as it was' {
        $before = Get-Content -Raw $vmx
        Use-Lab adopt box -Vmx $vmx -User root -Password pw -Yes -Only hex | Should -Match 'missing'
        Get-Content -Raw $vmx | Should -Be $before
        $calls = @(Get-Calls | ForEach-Object { $_.args[0] })
        $calls.IndexOf('snapshot') | Should -BeGreaterThan -1
        foreach ($change in 'copyFileFromHostToGuest', 'createDirectoryInGuest', 'runProgramInGuest') { $calls.IndexOf('snapshot') | Should -BeLessThan $calls.IndexOf($change) }
    }
    It 'installs nothing unless it is told to' {
        Use-LabNoTools box $vmx | Should -Match 'Later: .\\lab tools box'
        Test-Path (Get-GuestPath 'box' 'tmp/lab/request.txt') | Should -BeFalse
    }
    It 'does not store the password in the clear in the machine' {
        Use-Lab adopt box -Vmx $vmx -User root -Password 'pa ss$1' -Yes -Only hex | Out-Null
        Test-Path (Get-GuestPath 'box' 'tmp/lab/password') | Should -BeFalse
        Test-Path (Join-Path $env:SECURITY_LAB_HOME 'work/password') | Should -BeFalse
    }
    It 'explains a refused sign-in' {
        Use-Lab adopt box -Vmx $vmx -User root -Password wrong -Yes | Should -Match 'was refused'
        $code | Should -Be 1
    }
    It 'refuses an encrypted machine' {
        Add-Content $vmx 'encryption.keySafe = "x"'
        Use-Lab adopt box -Vmx $vmx -User root -Password pw -Yes | Should -Match 'encrypted'
    }
    It 'forgets a machine without deleting it' {
        Use-Lab adopt box -Vmx $vmx -User root -Password pw -Yes -Only hex | Out-Null
        Use-Lab forget box | Out-Null
        Test-Path $vmx | Should -BeTrue
        Use-Lab list | Should -Match 'No machines yet'
    }
}

Describe 'Windows machines of your own' -Skip:(-not $haveWine) {
    BeforeEach { New-Place }
    It 'surveys a 32-bit XP machine, installs the tools that run there, and sees them afterwards' {
        $vmx = New-FakeVm 'xp' 'winXPPro'
        Use-Wine (Get-GuestPath 'xp' '') wine reg add 'HKCU\Software\Wine' /v Version /d winxp /f
        $cache = $env:LAB_TEST_DOWNLOADS
        if ($cache) { & cp -a $cache (Join-Path $env:SECURITY_LAB_HOME 'downloads') }
        $out = Use-Lab adopt xp -Vmx $vmx -User me -Password pw -Yes -Only 'ollydbg1,ollydbg2,die,pebear,depends,regshot,upx'
        $out | Should -Match 'Windows 5\.1.*32-bit'
        $out | Should -Match 'The tools are in C:\\Tools'
        $out | Should -Match 'can reach a network'
        Test-Path (Get-GuestPath 'xp' 'drive_c/Tools/ollydbg110/OLLYDBG.EXE') | Should -BeTrue
        $again = Use-Lab check xp
        $again | Should -Match 'there +OllyDbg 1.10'
        $again | Should -Match 'there +OllyDbg 2.01'
        $again | Should -Match 'there +Detect It Easy'
        $again | Should -Match 'missing +x64dbg'
        $again | Should -Not -Match 'Process Hacker'
    }
    It 'puts a challenge on it and hides the spoilers' {
        $vmx = New-FakeVm 'win10' 'windows9-64'
        $zip = Join-Path $TestDrive 'mine.zip'; Set-Content $zip 'zip'
        Use-LabNoTools win10 $vmx | Should -Match 'Windows 10\.0.*64-bit'
        Use-Lab add boss1 -On win10 | Should -Match 'is in C:\\challenges\\boss1 on win10'
        @(Get-ChildItem (Get-GuestPath 'win10' 'drive_c/challenges/boss1')).Count | Should -BeGreaterThan 0
        Use-Lab add rkr-easy-crack-100 -File $zip | Should -Match 'on win10'
        Test-Path (Get-GuestPath 'win10' 'drive_c/challenges/rkr-easy-crack-100/mine.zip') | Should -BeTrue
    }
}

Describe 'telling systems apart' {
    It '<version> is <os>' -ForEach @(
        @{ version = 'Microsoft Windows XP [Version 5.1.2600]'; os = 'xp' }, @{ version = 'Microsoft Windows [Version 6.1.7601]'; os = 'win7' },
        @{ version = 'Microsoft Windows [Version 10.0.19045.6456]'; os = 'win10' }, @{ version = 'Microsoft Windows [Version 10.0.26100.1742]'; os = 'win11' },
        @{ version = 'Microsoft Windows [versión 10.0.19045.1]'; os = 'win10' }, @{ version = 'kali 2026.4'; os = 'linux' }
    ) {
        (ConvertFrom-Survey @('@@version', $version, '@@bits', 'x86', '@@end')).Os | Should -Be $os
    }
    It 'gives XP only tools made for XP, and 32-bit Windows 7 only 32-bit ones' {
        @(Get-ToolList 'xp' 32 'core' | ForEach-Object { $_.id }) | Should -Not -Contain 'processhacker'
        @(Get-ToolList 'win7' 32 'core' | Where-Object { $_.bits -eq '64' }) | Should -BeNullOrEmpty
        @(Get-ToolList 'win10' 64 'core' | ForEach-Object { $_.id }) | Should -Contain 'windbg'
        @(Get-ToolList 'win10' 64 'core' | ForEach-Object { $_.id }) | Should -Not -Contain 'fakenet'
    }
    It 'does not take installers in its own folder for installed tools' {
        $survey = ConvertFrom-Survey @('@@version', 'Microsoft Windows [Version 10.0.19045]', '@@files', 'C:\lab\tools\die.exe', 'D:\x\HxD.exe', '@@end')
        $survey.Names.Contains('die.exe') | Should -BeFalse
        $survey.Names.Contains('hxd.exe') | Should -BeTrue
    }
}

Describe 'challenges' {
    BeforeEach { New-Place }
    It 'reads <url> as <kind>' -ForEach @(
        @{ url = 'https://github.com/a/b/tree/HEAD/What%20is/x'; kind = 'git' }, @{ url = 'https://github.com/a/b'; kind = 'git' },
        @{ url = 'https://github.com/a/b/releases/download/v1/c.tar.gz'; kind = 'file' }, @{ url = 'https://github.com/a/b/wiki/'; kind = 'page' },
        @{ url = 'https://csapp.cs.cmu.edu/3e/bomb.tar'; kind = 'file' }, @{ url = 'https://pwn.college/dojos'; kind = 'online' },
        @{ url = 'https://crackmes.one/crackme/1'; kind = 'page' }
    ) { (Get-Source ([pscustomobject]@{ url = $url })).Kind | Should -Be $kind }

    It 'puts only the handout in the open when there is one' {
        $from = Join-Path $TestDrive 'c1'; $to = Join-Path $TestDrive 'o1'
        foreach ($f in 'attachments/chal', 'src/chal.c', 'solution/solve.py', 'flag.txt', 'README.md') { New-Item -Force -Path (Join-Path $from $f) -Value x | Out-Null }
        Split-Spoilers $from $to | Should -Be 4
        @(Get-ChildItem -Recurse -File $to | ForEach-Object { $_.Name } | Sort-Object) | Should -Be @('chal', 'spoilers.zip')
    }
    It 'hides solutions by name when there is no handout folder, but never the challenge itself' {
        $from = Join-Path $TestDrive 'c2'; $to = Join-Path $TestDrive 'o2'
        foreach ($f in 'challenge', 'chall.exe', 'libc.so.6', 'solve.py', 'flag', 'writeup/a.png', 'Dockerfile') { New-Item -Force -Path (Join-Path $from $f) -Value x | Out-Null }
        Split-Spoilers $from $to | Out-Null
        @(Get-ChildItem -Recurse -File $to | ForEach-Object { $_.Name } | Sort-Object) | Should -Be @('chall.exe', 'challenge', 'Dockerfile', 'libc.so.6', 'spoilers.zip')
    }
    It 'fetches one folder of a repository and puts it on the Linux machine, ready to run' {
        $repo = Join-Path $env:FAKE_VMWARE 'repos/uclaacm/lactf-archive.git'
        $tree = Join-Path $env:FAKE_VMWARE 'tree'
        $step = (Read-LabJson 'catalog.json').steps.PSObject.Properties | Where-Object { $_.Value.url -like '*lactf-archive/tree*' -and $_.Value.platform -eq 'lin64' } | Select-Object -First 1
        $path = (Get-Source $step.Value).Path
        New-Item -ItemType Directory -Force (Join-Path $tree $path), (Join-Path $tree 'other') | Out-Null
        Copy-Item /bin/true (Join-Path $tree "$path/prog"); Set-Content (Join-Path $tree "$path/solve.py") 'x'; Set-Content (Join-Path $tree 'other/big') 'x'
        & git -C $tree init -q -b main; & git -C $tree add .; & git -C $tree -c user.name=t -c user.email=t@t commit -qm x; & git clone -q --bare $tree $repo
        & git -C $repo config uploadpack.allowFilter true
        $env:SECURITY_LAB_GIT = 'file://' + (Join-Path $env:FAKE_VMWARE 'repos') + '/'
        Use-Lab adopt linux -Vmx (New-FakeVm 'linux' 'ubuntu-64') -User me -Password pw -Yes -Only hex | Out-Null
        Use-Lab add $step.Name | Should -Match "is in /home/me/challenges/$($step.Name) on linux"
        $env:SECURITY_LAB_GIT = $null
        $there = Get-GuestPath 'linux' "home/me/challenges/$($step.Name)"
        & test -x "$there/prog"; $LASTEXITCODE | Should -Be 0
        Test-Path "$there/solve.py" | Should -BeFalse
        Test-Path "$there/spoilers.zip" | Should -BeTrue
        Test-Path (Join-Path $env:SECURITY_LAB_HOME 'repositories/uclaacm--lactf-archive/other') | Should -BeFalse
        (Get-Calls | Where-Object { $_.args[0] -eq 'snapshot' } | Select-Object -Last 1).args[2] | Should -BeLike "before $($step.Name)*"
    }
    It 'keeps malware off a machine that is not sealed' {
        $zip = Join-Path $TestDrive 'bad.zip'; Set-Content $zip 'x'
        Use-Lab adopt linux -Vmx (New-FakeVm 'linux' 'ubuntu-64') -User me -Password pw -Yes -Only hex | Out-Null
        Use-Lab add pmat-challenge-1-sillyputty -File $zip | Should -Match 'only goes on a sealed Windows machine'
        Use-Lab add pmat-challenge-1-sillyputty -On linux -File $zip | Should -Match 'is not sealed'
        Test-Path (Get-GuestPath 'linux' 'home/me/challenges') | Should -BeFalse
    }
    It 'opens the page when a site has no direct download' {
        Use-Lab adopt win10 -Vmx (New-FakeVm 'win10' 'ubuntu-64') -User me -Password pw -Yes -Only hex | Out-Null
        Use-Lab add rkr-easy-crack-100 -On win10 | Should -Match 'reversing.kr'
    }
    It 'suggests names for a step it does not know' { Use-Lab add bosss1 | Should -Match "No step called" ; Use-Lab add sillyputty | Should -Match 'Did you mean' }
    It 'can place every step of the guide, or says why not' {
        foreach ($p in (Read-LabJson 'catalog.json').steps.PSObject.Properties) { (Get-Source $p.Value).Kind | Should -BeIn 'own', 'git', 'file', 'page', 'online', 'none' }
    }
}

Describe 'building machines' {
    BeforeEach {
        New-Place
        # A copy of the lab whose downloads are tiny stand-ins, already fetched.
        $script:copy = Join-Path $env:FAKE_VMWARE 'lab'
        & cp -a (Join-Path $PSScriptRoot '..') $script:copy
        $store = New-Item -ItemType Directory (Join-Path $env:SECURITY_LAB_HOME 'downloads')
        $downloads = Get-Content -Raw "$script:copy/downloads.json" | ConvertFrom-Json
        $inside = New-Item -ItemType Directory (Join-Path $env:FAKE_VMWARE 'kali-src/kali.vmwarevm')
        Set-Content "$inside/kali.vmx" 'displayName = "x"', 'guestOS = "debian12-64"', 'ethernet0.present = "TRUE"', 'ethernet0.connectionType = "nat"'
        & 7z a "$store/kali.7z" "$inside" | Out-Null
        Set-Content "$store/7za.exe" '#!/bin/sh', 'exec 7z "$@"'; & chmod +x "$store/7za.exe"
        foreach ($d in $downloads.PSObject.Properties) {
            if ($d.Name -eq 'kali') { Move-Item "$store/kali.7z" "$store/$($d.Value.file)" -Force } else { Set-Content "$store/$($d.Value.file)" $d.Name }
            $d.Value.sha256 = (Get-FileHash "$store/$($d.Value.file)").Hash.ToLower()
        }
        $downloads | ConvertTo-Json -Depth 5 | Set-Content "$script:copy/downloads.json"
        $tools = Get-Content -Raw "$script:copy/tools.json" | ConvertFrom-Json
        $tools.linux = @($tools.linux | Where-Object { $_.id -eq 'hex' }); $tools.kali = $tools.linux
        $tools | ConvertTo-Json -Depth 6 | Set-Content "$script:copy/tools.json"
        function Build([string[]]$Names) {
            $list = ($Names | ForEach-Object { "'$_'" }) -join ','
            return & pwsh -NoProfile -Command "`$ErrorActionPreference = 'Stop'; foreach (`$p in 'core','vmware','iso','tools','build','challenges') { . ('$script:copy/lib/' + `$p + '.ps1') }; `$script:PollSeconds = 0.1; foreach (`$n in $list) { Build-Machine `$n (Read-LabJson 'machines.json').`$n }" *>&1 | Out-String
        }
        function New-LinuxGuest([string]$Name) {
            $root = Join-Path $env:FAKE_VMWARE "guests/$Name"
            New-Item -ItemType Directory -Force "$root/tmp", "$root/home/lab", "$root/usr/local/bin", "$root/var/lib/lab" | Out-Null
            & cp -a /etc "$root/etc"; Set-Content "$root/var/lib/lab/ready" ''
            & mkdir -p "$root/etc/netplan" "$root/etc/inetsim"
            Set-Content "$root/etc/netplan/50-old.yaml" 'old'; Set-Content "$root/etc/inetsim/inetsim.conf" '#service_bind_address 1.2.3.4', 'start_service dns'
        }
    }
    It 'makes the Linux machine from Ubuntu''s image, with a first-start disc, tools and a clean snapshot' {
        New-LinuxGuest 'linux'
        Build linux | Should -Match 'linux is ready'
        $vmx = Read-Vmx "$env:SECURITY_LAB_HOME/vms/linux/linux.vmx"
        $vmx['guestos'] | Should -Be 'ubuntu-64'
        $vmx['sata0:1.present'] | Should -Be 'FALSE'
        & 7z l "$env:SECURITY_LAB_HOME/vms/linux/answers.iso" | Out-String | Should -Match 'user-data'
        (Get-Machine 'linux').stage | Should -Be 'done'
        Get-Snapshots (Get-Machine 'linux') | Should -Match '^clean'
        Use-Lab list | Should -Match 'linux +linux +64-bit +off +made here'
    }
    It 'unpacks Kali and sets it up' {
        New-LinuxGuest 'kali'
        Build kali | Should -Match 'kali is ready'
        (Read-Vmx (Get-Machine 'kali').vmx)['displayname'] | Should -Be 'kali'
    }
    It 'carries on where it stopped' {
        New-LinuxGuest 'kali'
        Rename-Item "$env:FAKE_VMWARE/guests/kali/etc/hostname" 'hostname-x'
        $tools = Get-Content -Raw "$script:copy/tools.json"; Set-Content "$script:copy/tools.json" 'broken'
        Rename-Item "$env:FAKE_VMWARE/guests/kali/etc/hostname-x" 'hostname'
        Build kali | Should -Not -Match 'kali is ready'
        (Get-Machine 'kali').stage | Should -Be 'installed'
        Set-Content "$script:copy/tools.json" $tools
        Build kali | Should -Match 'kali is ready'
        @(Get-Calls | Where-Object { $_.args[0] -eq 'snapshot' }).Count | Should -Be 1
    }
    It 'never builds over a folder that is already there' {
        $mine = New-Item -Force -Path "$env:SECURITY_LAB_HOME/vms/linux/mine.txt" -Value 'mine'
        Build linux | Should -Match 'already exists'
        Get-Content $mine | Should -Be 'mine'
    }
    It 'makes the malware pair, cut off from everything but each other' -Skip:(-not $haveWine) {
        New-LinuxGuest 'remnux'
        Remove-Item (New-FakeVm 'win-mal' 'windows9-64')
        New-Item -Force -Path (Get-GuestPath 'win-mal' 'drive_c/lab/firstboot.done') | Out-Null
        $out = Build remnux, win-mal
        $out | Should -Match 'remnux is ready'
        $out | Should -Match 'win-mal is ready'
        @([regex]::Matches($out, 'switch Tamper Protection off')).Count | Should -Be 1
        $out | Should -Match 'switch Real-time protection off'
        Get-GuestPath 'win-mal' 'drive_c/lab/securityhealthsetup.exe' | Should -FileContentMatch 'windows-security'
        $out | Should -Match 'Microsoft Defender is off in win-mal'
        $out | Should -Match 'did not start the 90-day evaluation'
        foreach ($name in 'remnux', 'win-mal') {
            $machine = Get-Machine $name
            $machine.sealed | Should -BeTrue
            Get-Exposure (Read-Vmx $machine.vmx) (Get-LabState).segment | Should -BeNullOrEmpty
        }
        (Read-Vmx (Get-Machine 'remnux').vmx)['ethernet0.pvnid'] | Should -Be (Read-Vmx (Get-Machine 'win-mal').vmx)['ethernet0.pvnid']
        # The snapshot to go back to is taken after the seal, never before.
        $order = @(Get-Calls | Where-Object { $_.args[1] -like '*win-mal.vmx' -and $_.args[0] -in 'snapshot', 'stop' } | ForEach-Object { $_.args[0] })
        $order[-1] | Should -Be 'snapshot'
        Get-Content "$env:FAKE_VMWARE/guests/remnux/etc/netplan/99-lab.yaml" | Out-String | Should -Match '10\.77\.0\.1/24'
        Get-Content "$env:FAKE_VMWARE/guests/remnux/etc/inetsim/inetsim.conf" | Should -Contain 'service_bind_address 10.77.0.1'
        # Malware goes there and nowhere else.
        $zip = Join-Path $TestDrive 'bad.zip'; Set-Content $zip 'x'
        Use-Lab add pmat-challenge-1-sillyputty -File $zip | Should -Match 'on win-mal'
        Test-Path (Get-GuestPath 'win-mal' 'drive_c/challenges/pmat-challenge-1-sillyputty/bad.zip') | Should -BeTrue
    }
}

Describe 'answer discs' {
    It 'come out as they went in' {
        $in = Join-Path $TestDrive 'in'; $out = Join-Path $TestDrive 'out'; $iso = Join-Path $TestDrive 't.iso'
        New-Item -Force -Path (Join-Path $in 'user-data') -Value "a`n" | Out-Null
        New-Item -Force -Path (Join-Path $in 'lab/deep/A long name with spaces.txt') -Value 'x' | Out-Null
        New-Item -Force -Path (Join-Path $in 'empty') | Out-Null
        1..60 | ForEach-Object { New-Item -Force -Path (Join-Path $in "lab/file_number_$_.txt") -Value "$_" | Out-Null }
        New-LabIso $in $iso 'cidata' | Out-Null
        & 7z x -y "-o$out" $iso | Out-Null
        & diff -r $in $out; $LASTEXITCODE | Should -Be 0
    }
}

Describe 'the real PC' {
    It 'never touches Windows security settings' {
        $code = Get-Content -Raw (Join-Path $PSScriptRoot '../lib/pc.ps1')
        ($code -split "`n" | Where-Object { $_ -notmatch '^\s*#' }) -join "`n" | Should -Not -Match '(?i)bcdedit|Set-MpPreference|DeviceGuard|reg(\.exe)? add|Set-ItemProperty|testsigning'
    }
}
