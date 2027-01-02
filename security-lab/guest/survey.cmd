@echo off
rem Lists what is on this Windows machine. Changes nothing. Plain cmd, because XP has nothing newer.
set out=C:\lab\survey.txt
echo @@version> %out%
ver>> %out%
echo @@bits>> %out%
if defined PROCESSOR_ARCHITEW6432 (echo %PROCESSOR_ARCHITEW6432%>> %out%) else (echo %PROCESSOR_ARCHITECTURE%>> %out%)
echo @@defender>> %out%
sc query WinDefend | find "RUNNING">> %out% 2>nul
echo @@packages>> %out%
dir /b "%ALLUSERSPROFILE%\chocolatey\lib">> %out% 2>nul
echo @@apps>> %out%
dir /b "%ProgramFiles%\WindowsApps">> %out% 2>nul
echo @@files>> %out%
dir /s /b "%SystemDrive%\*.exe" "%SystemDrive%\ghidraRun.bat" "%SystemDrive%\HookLibrary*.dll">> %out% 2>nul
echo @@end>> %out%
