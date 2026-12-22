@echo off
rem Runs the Rust tests: core (parsers, store, metrics math, island layout) and app.
rem Usage: test.cmd [name filter]
setlocal
cd /d "%~dp0"
set "CARGO_TARGET_DIR=%LOCALAPPDATA%\mactatus-target"
set "PATH=%USERPROFILE%\.rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;%PATH%"
rem Use the C runtime that ships with Rust even if another MinGW (Strawberry Perl, MSYS2) is on PATH.
set "RUSTFLAGS=-C link-self-contained=yes"
cargo test -p mactatus-core -p mactatus %*
