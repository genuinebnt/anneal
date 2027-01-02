@echo off
rem Turns this machine into one a debugger can control: %1 "net" with %2 address and %3 key, or "serial" with %2 port number.
rem HEVD is the practice driver; it is test-signed, so Windows must allow test signatures. Run as administrator.
bcdedit /set testsigning on
bcdedit /debug on
if "%1"=="net" bcdedit /dbgsettings net hostip:%2 port:50000 key:%3
if "%1"=="serial" bcdedit /dbgsettings serial debugport:%2 baudrate:115200
if not "%1"=="serial" reg add "HKLM\SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity" /v Enabled /t REG_DWORD /d 0 /f
if exist C:\lab\HEVD.sys (
    sc query HEVD >nul 2>&1 || sc create HEVD type= kernel start= demand binPath= C:\lab\HEVD.sys
)
bcdedit > C:\lab\kernel.txt
bcdedit /dbgsettings >> C:\lab\kernel.txt
