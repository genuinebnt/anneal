# Installs the packages named in C:\lab\request.txt from FLARE-VM's own package list (github.com/mandiant/VM-Packages) and
# Chocolatey. It does not run FLARE-VM's installer, because that also changes the desktop, the firewall and Windows settings.
$ErrorActionPreference = 'Continue'
$ProgressPreference = 'SilentlyContinue'
$status = 'C:\lab\tools.status'
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    Set-Content $status 'waiting for you to press Yes on the Windows prompt in the machine'
    try { Start-Process powershell.exe -Verb RunAs -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $PSCommandPath }
    catch { Set-Content $status 'failed: the Windows prompt was refused'; Set-Content C:\lab\tools.done 'refused' }
    exit
}
Start-Transcript C:\lab\tools.log | Out-Null
Set-Content $status 'getting Chocolatey ready'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 3072
$choco = Join-Path $env:ProgramData 'chocolatey\bin\choco.exe'
if (-not (Test-Path $choco)) { Invoke-Expression ((New-Object Net.WebClient).DownloadString('https://community.chocolatey.org/install.ps1')) }
if (-not (Test-Path $choco)) {
    Add-Content $status 'failed: Chocolatey did not install. Is this machine online?'
    Set-Content C:\lab\tools.done 'no chocolatey'
    exit 1
}
# Where FLARE-VM's packages put things. A value that is already set stays.
$folders = @{ VM_COMMON_DIR = "$env:ProgramData\_VM"; TOOL_LIST_DIR = "$env:PUBLIC\Desktop\Tools"; RAW_TOOLS_DIR = "$env:SystemDrive\Tools" }
foreach ($name in $folders.Keys) {
    $value = [Environment]::GetEnvironmentVariable($name, 'Machine')
    if (-not $value) { $value = $folders[$name]; [Environment]::SetEnvironmentVariable($name, $value, 'Machine') }
    Set-Item "Env:$name" $value
    New-Item -ItemType Directory -Force $value | Out-Null
}
$sources = 'https://www.myget.org/F/vm-packages/api/v2;https://community.chocolatey.org/api/v2/'
$failed = 0
foreach ($package in @('common.vm') + @(Get-Content C:\lab\request.txt | Where-Object { $_ })) {
    Add-Content $status "installing $package"
    & $choco install $package -y --no-progress --source $sources
    if ($LASTEXITCODE -in 0, 1641, 3010) { Add-Content $status "ok $package" } else { Add-Content $status "failed $package"; $failed++ }
}
Stop-Transcript | Out-Null
Set-Content C:\lab\tools.done "$failed failed"
