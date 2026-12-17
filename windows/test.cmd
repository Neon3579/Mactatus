@echo off
rem Runs the Mactatus.Core tests (parsers, store, metrics math).
rem Usage: test.cmd [name filter]
setlocal
cd /d "%~dp0"
set DOTNET_CLI_TELEMETRY_OPTOUT=1
set DOTNET_NOLOGO=1
dotnet run --project tests\Mactatus.Core.Tests -- %*
