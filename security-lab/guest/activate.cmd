@echo off
rem Starts the 90 days of Microsoft's evaluation. It needs the internet once, so it runs before a machine is sealed.
cscript //nologo %SystemRoot%\System32\slmgr.vbs /ato > C:\lab\licence.txt 2>&1
cscript //nologo %SystemRoot%\System32\slmgr.vbs /dli >> C:\lab\licence.txt 2>&1
