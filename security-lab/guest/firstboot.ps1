# First sign-in on a new Windows machine: VMware Tools, no surprise updates or sleep, then a marker file lab.ps1 waits for.
$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force C:\lab | Out-Null
Start-Transcript C:\lab\firstboot.log | Out-Null

# lab.ps1 works as Administrator, so that User Account Control can stay on for the everyday account.
net user Administrator /active:yes
Get-LocalUser | Where-Object Enabled | Set-LocalUser -PasswordNeverExpires $true

$update = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU'
New-Item -Force $update | Out-Null
Set-ItemProperty $update NoAutoUpdate 1 -Type DWord
powercfg /change standby-timeout-ac 0
powercfg /change monitor-timeout-ac 0
powercfg /hibernate off
New-ItemProperty -Force 'HKLM:\SYSTEM\CurrentControlSet\Control\Network' -Name NewNetworkWindowOff -Value '' -ErrorAction SilentlyContinue | Out-Null
Set-ExecutionPolicy -Scope LocalMachine RemoteSigned -Force -ErrorAction SilentlyContinue

$tools = Get-PSDrive -PSProvider FileSystem | ForEach-Object { Join-Path $_.Root 'setup.exe' } |
    Where-Object { (Test-Path $_) -and (Get-Item $_).VersionInfo.ProductName -like 'VMware Tools*' } | Select-Object -First 1
if ($tools) {
    Write-Output "Installing VMware Tools from $tools"
    $setup = Start-Process $tools -ArgumentList '/S', '/v"/qn REBOOT=ReallySuppress"' -Wait -PassThru
    Write-Output "VMware Tools: exit code $($setup.ExitCode)"
}
Stop-Transcript | Out-Null
Set-Content C:\lab\firstboot.done (Get-Date -Format s)
shutdown /r /t 5
