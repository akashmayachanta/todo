@echo off
rem Builds the sync server: target\release\tasks-server.exe
rem For a Linux server, use scripts/build-server-linux.sh on the Linux machine.
setlocal
cd /d "%~dp0.." || exit /b 1
set "ROOT=%CD%"

cargo build --release -p tasks-server || exit /b 1

rem The browser copy of the UI, served at http://<pc>:<port>/tasks-app/ from web\ next to the exe.
rem build:web also puts it in target\release\web.
pushd app || exit /b 1
call npm run build:web
if errorlevel 1 (
	popd
	exit /b 1
)
popd

echo.
echo Done: %ROOT%\target\release\tasks-server.exe
echo Web UI: %ROOT%\target\release\web, at http://^<this PC^>:8050/tasks-app/
echo Double-click it to start it in the tray. Use Exit on its icon before building again.
