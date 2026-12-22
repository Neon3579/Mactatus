@echo off
rem Registers (or removes with -Uninstall) the Mactatus Sparse Package identity for real-time Windows notifications.
setlocal
rem When started from PowerShell 7, its module path keeps Windows PowerShell from loading the certificate commands.
set "PSModulePath="
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0register-identity.ps1" %*
set "CODE=%ERRORLEVEL%"
if "%CODE%" neq "0" (
    echo.
    pause
)
exit /b %CODE%
