@echo off
rem Starts lib\lab.ps1. Windows blocks .ps1 files by default; this allows this one, this time, and changes no setting.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0lib\lab.ps1" %*
