@echo off
setlocal
cd /d "%~dp0"
rem Build only: do not install drivers, update the desktop shortcut, or restart the watcher.
cargo build --release --locked
exit /b %errorlevel%
