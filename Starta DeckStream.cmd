@echo off
setlocal
set "program=%~dp0deckstream.exe"
if not exist "%program%" set "program=%~dp0target\x86_64-pc-windows-msvc\release\deckstream.exe"
if not exist "%program%" set "program=%~dp0target\release\deckstream.exe"
if not exist "%program%" (
    echo Kunde inte hitta deckstream.exe. Packa upp hela Windows-paketet.
    pause
    exit /b 1
)
for %%I in ("%~dp0..\DeckStream-data") do set "existing=%%~fI"
if exist "%existing%\config.json" (
    start "" "%program%" --open --data-dir "%existing%"
) else (
    start "" "%program%" --open
)
