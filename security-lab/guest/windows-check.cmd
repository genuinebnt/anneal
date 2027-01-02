@echo off
rem Can this machine reach anything it should not? The arguments are this PC's addresses.
echo start> C:\lab\reach.txt
for %%a in (1.1.1.1 8.8.8.8 %*) do (
    ping -n 1 -w 1000 %%a | find "TTL=" > nul && echo reached %%a>> C:\lab\reach.txt
)
set ps=%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe
if exist %ps% (%ps% -NoProfile -ExecutionPolicy Bypass -File C:\lab\windows-check.ps1 %*) else (echo @@ports>> C:\lab\reach.txt)
echo @@end>> C:\lab\reach.txt
