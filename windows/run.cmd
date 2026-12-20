@echo off
rem Builds Mactatus, closes the running copy and starts the new build.
rem Usage: run.cmd [release^|debug]   (default: release)
setlocal
cd /d "%~dp0"
rem Ask politely first (WM_CLOSE), so the tray icons are removed; force only if it is still running.
taskkill /im Mactatus.exe >nul 2>&1
timeout /t 2 /nobreak >nul
taskkill /im Mactatus.exe /f >nul 2>&1
call build.cmd %1
if errorlevel 1 exit /b 1
start "" "%CD%\build\Mactatus\Mactatus.exe"
