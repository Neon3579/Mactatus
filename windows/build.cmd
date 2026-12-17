@echo off
rem Builds Mactatus for Windows into build\Mactatus\Mactatus.exe
rem Usage: build.cmd [Release^|Debug]   (default: Release)
rem Comments stay in English: cmd.exe misreads UTF-8 text on Korean code pages.
setlocal
cd /d "%~dp0"
set "CONFIG=%~1"
if "%CONFIG%"=="" set "CONFIG=Release"
set DOTNET_CLI_TELEMETRY_OPTOUT=1
set DOTNET_NOLOGO=1
dotnet publish src\Mactatus.App\Mactatus.App.csproj -c %CONFIG% -o build\Mactatus
if errorlevel 1 exit /b 1
echo.
echo Built: %CD%\build\Mactatus\Mactatus.exe
