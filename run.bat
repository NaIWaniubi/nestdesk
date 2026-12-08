@echo off
setlocal
cd /d "%~dp0"
set "EXE=nestdesk-native\target\release\nestdesk-native.exe"
if not exist "%EXE%" set "EXE=release\v1.2-native\nestdesk-native.exe"
if not exist "%EXE%" (
    echo Building NestDesk Native release...
    cargo build --offline --release --manifest-path nestdesk-native\Cargo.toml
    if errorlevel 1 (
        echo Build failed. Please install Rust and retry.
        pause
        exit /b 1
    )
    set "EXE=nestdesk-native\target\release\nestdesk-native.exe"
)
start "" "%~dp0%EXE%" --ui
