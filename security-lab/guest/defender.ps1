# Keeps Microsoft Defender's scanning off in the malware machine, with Microsoft's own policies. FLARE-VM asks for that: Defender
# deletes its tools, and every sample. A person has to switch it off in the machine first: Windows refuses these settings while
# Tamper Protection is on, and Defender blocks this very script while real-time protection is on. Do not try to get around either.
# lab.ps1 asks, and runs this once defender-check.ps1 says that both are off.
$ErrorActionPreference = 'Stop'
$answer = 'C:\lab\defender.txt'
try {
    $policy = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender'
    foreach ($key in $policy, "$policy\Real-Time Protection", "$policy\Spynet") { if (-not (Test-Path $key)) { New-Item -Force $key | Out-Null } }
    foreach ($name in 'DisableRealtimeMonitoring', 'DisableBehaviorMonitoring', 'DisableOnAccessProtection', 'DisableScanOnRealtimeEnable', 'DisableIOAVProtection') {
        Set-ItemProperty "$policy\Real-Time Protection" $name 1 -Type DWord
    }
    # Never send a sample to Microsoft, and leave the disk alone in scheduled scans.
    Set-ItemProperty "$policy\Spynet" SpynetReporting 0 -Type DWord
    Set-ItemProperty "$policy\Spynet" SubmitSamplesConsent 2 -Type DWord
    Set-MpPreference -DisableRealtimeMonitoring $true
    Add-MpPreference -ExclusionPath 'C:\'
    Start-Sleep -Seconds 5
    $status = Get-MpComputerStatus
    Set-Content $answer $(if ($status.RealTimeProtectionEnabled) { 'on' } else { 'off' })
} catch { Set-Content $answer "failed: $($_.Exception.Message)" }
