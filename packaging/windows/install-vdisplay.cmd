@echo off
rem SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
rem Installs the Dafeiyu virtual display driver (IddCx indirect display).
rem Run normally: the script re-launches itself elevated.
setlocal EnableExtensions
set HERE=%~dp0
set LOG=%HERE%install-vdisplay.log
echo ==== %DATE% %TIME% ====>>"%LOG%"

net session >nul 2>&1
if errorlevel 1 (
    echo Requesting administrator rights for the driver installation...
    powershell -NoProfile -ExecutionPolicy Bypass -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
    exit /b 0
)

echo --- test signing --->>"%LOG%"
bcdedit /enum {current} >>"%LOG%" 2>&1
bcdedit /enum {current} 2>nul | findstr /i "testsigning" | findstr /i "Yes" >nul
if errorlevel 1 (
    echo [WARNING] Windows test signing is not enabled.
    echo [WARNING] The Dafeiyu virtual display driver is test-signed; Windows will
    echo [WARNING] not load it until test signing is on:
    echo [WARNING]     bcdedit /set testsigning on
    echo [WARNING] and reboot. Secure Boot must be off for test signing.
    echo [WARNING] See docs\VIRTUAL-DISPLAY-WINDOWS.md for the production signing path.
    echo.
    echo Press Ctrl+C to stop, or any key to try the install anyway.
    pause >nul
)

if not exist "%HERE%dfy-vdisplay.inf" (
    echo [ERROR] dfy-vdisplay.inf not found next to this script.
    pause
    exit /b 1
)

echo Installing the driver package (pnputil)...
pnputil /add-driver "%HERE%dfy-vdisplay.inf" /install >>"%LOG%" 2>&1
if errorlevel 1 (
    echo [ERROR] pnputil failed to add the driver package. See "%LOG%".
    pause
    exit /b 1
)

set DEVCON=%~dp0..\tools\devcon.exe
if not exist "%DEVCON%" (
    where devcon.exe >nul 2>&1
    if errorlevel 1 (
        echo [ERROR] devcon.exe not found. It ships with the installer under
        echo [ERROR] tools\devcon.exe; copy it next to this script if missing.
        pause
        exit /b 1
    )
    set DEVCON=devcon.exe
)

echo Creating the Dafeiyu virtual display device...
"%DEVCON%" install "%HERE%dfy-vdisplay.inf" Root\dfyvdisplay >>"%LOG%" 2>&1

echo Checking device state...
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
  "$d = Get-PnpDevice -InstanceId 'ROOT\DISPLAY\0001' -ErrorAction SilentlyContinue; if ($d) { 'Status : ' + $d.Status + ' / ' + $d.Problem; } else { 'device node not found' }; Get-PnpDevice -Class Display | Select-Object Status,Problem,FriendlyName | Format-Table -AutoSize" 2>&1 | Tee-Object -FilePath "%LOG%" -Append

echo.
echo Done. Open Dafeiyu Remote, then Settings - Virtual display; the card should show the backend available.
echo Log: "%LOG%"
echo Docs: docs\VIRTUAL-DISPLAY-WINDOWS.md
pause
