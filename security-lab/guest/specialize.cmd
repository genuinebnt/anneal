@echo off
rem Runs once while Windows installs, before anyone signs in. %1 is "off" on machines that must keep malware samples and
rem analysis tools: FLARE-VM requires Microsoft Defender to be off. Every other machine keeps it.
mkdir C:\lab 2>nul
echo specialize %1 > C:\lab\specialize.log
if not "%1"=="off" goto :eof
for %%s in (WinDefend WdFilter WdNisDrv WdNisSvc WdBoot Sense) do (
    reg add "HKLM\SYSTEM\CurrentControlSet\Services\%%s" /v Start /t REG_DWORD /d 4 /f >> C:\lab\specialize.log 2>&1
)
reg add "HKLM\SOFTWARE\Policies\Microsoft\Windows Defender" /v DisableAntiSpyware /t REG_DWORD /d 1 /f >> C:\lab\specialize.log 2>&1
