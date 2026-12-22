@echo off
rem Builds Mactatus for Windows (Rust) into build\Mactatus\Mactatus.exe
rem Usage: build.cmd [release^|debug]   (default: release)
rem Comments stay in English: cmd.exe misreads UTF-8 text on Korean code pages.
setlocal
cd /d "%~dp0"
set "PROFILE=%~1"
if "%PROFILE%"=="" set "PROFILE=release"
if /i "%PROFILE%"=="debug" (set "CARGO_FLAGS=") else (set "PROFILE=release" & set "CARGO_FLAGS=--release")
rem The repository path has Korean letters, which some gnu tools cannot handle: build outside it.
set "CARGO_TARGET_DIR=%LOCALAPPDATA%\mactatus-target"
rem dlltool and the linker that ship with the gnu toolchain
set "PATH=%USERPROFILE%\.rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;%PATH%"
rem Use the C runtime that ships with Rust even if another MinGW (Strawberry Perl, MSYS2) is on PATH.
set "RUSTFLAGS=-C link-self-contained=yes"
cargo build -p mactatus %CARGO_FLAGS%
if errorlevel 1 exit /b 1
if not exist build\Mactatus mkdir build\Mactatus
copy /y "%CARGO_TARGET_DIR%\%PROFILE%\mactatus.exe" build\Mactatus\Mactatus.exe >nul
if errorlevel 1 (
    echo Could not copy the build. Is Mactatus still running?
    exit /b 1
)
rem The licenses have to go with the app, for example in a release ZIP.
copy /y ..\LICENSE build\Mactatus\LICENSE.txt >nul && copy /y ..\THIRD-PARTY-NOTICES.md build\Mactatus\THIRD-PARTY-NOTICES.txt >nul
if errorlevel 1 (
    echo Could not copy the license files.
    exit /b 1
)
echo.
echo Built: %CD%\build\Mactatus\Mactatus.exe
