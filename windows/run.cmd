@echo off
rem Builds Mactatus, closes the running copy and starts the new build.
rem Usage: run.cmd [Release^|Debug]   (default: Release)
setlocal
cd /d "%~dp0"
rem Ask the running copy to quit, so it removes its tray icons (taskkill without /f did not
rem always close it on Windows). Force it only if it is still running.
rem start /wait: --quit waits up to 10 s for the running copy to exit.
tasklist /fi "imagename eq Mactatus.exe" 2>nul | find /i "Mactatus.exe" >nul
if not errorlevel 1 if exist build\Mactatus\Mactatus.exe start "" /wait build\Mactatus\Mactatus.exe --quit
taskkill /im Mactatus.exe /f >nul 2>&1
call build.cmd %1
if errorlevel 1 exit /b 1
start "" "%CD%\build\Mactatus\Mactatus.exe"
