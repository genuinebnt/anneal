# Says whether a person has switched Microsoft Defender off in this machine, for lab.ps1. It changes no setting of Defender.
# This edition of Windows comes without the Windows Security app, where the two switches are, so it installs Microsoft's own copy.
$ErrorActionPreference = 'Stop'
$answer = 'C:\lab\defender.txt'
try {
    $status = Get-MpComputerStatus
    if (-not $status.IsTamperProtected -and -not $status.RealTimeProtectionEnabled) { Set-Content $answer 'ready'; exit }
    $setup = 'C:\lab\securityhealthsetup.exe'
    if (-not (Get-AppxPackage -AllUsers Microsoft.SecHealthUI)) {
        # The app turns up about a minute after its installer has ended.
        if (-not (Test-Path "$setup.done")) { Start-Process $setup -Wait; Set-Content "$setup.done" (Get-Date) }
        Set-Content $answer 'installing'; exit
    }
    Set-Content $answer 'waiting'
} catch { Set-Content $answer "failed: $($_.Exception.Message)" }
