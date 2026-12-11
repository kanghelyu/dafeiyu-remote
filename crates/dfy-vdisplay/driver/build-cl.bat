@echo off
rem SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
rem
rem build-cl.bat - build the Dafeiyu virtual display UMDF2/IddCx 1.2 driver DLL with
rem the VS 2022 Build Tools compiler directly (no MSBuild / no WDK VSIX required).
rem
rem Usage:  build-cl.bat [debug] [wpp]
rem   debug : /Od /Zi build
rem   wpp   : generate driver.tmh with tracewpp.exe instead of the no-trace stub
rem Output: out\x64\dfy-vdisplay.dll (+ dfy-vdisplay.pdb)
setlocal enabledelayedexpansion

set KITS=C:\Program Files (x86)\Windows Kits\10
set KVER=10.0.26100.0
set WDFVER=2.25
set IDDVER=1.2
set VCVARS=C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat

set HERE=%~dp0
set OUT=%HERE%out\x64
set WPPDIR=%OUT%\wpp
if not exist "%OUT%\obj" mkdir "%OUT%\obj"
if not exist "%WPPDIR%" mkdir "%WPPDIR%"

set OPT=/O2 /W3
set DBGDEF=/DDBG=0
if /I "%~1"=="debug" (
    set OPT=/Od /W3 /Zi
    set DBGDEF=/DDBG=1
)
if /I "%~2"=="wpp" set USE_WPP=1

call "%VCVARS%" >nul
if errorlevel 1 (
    echo [error] vcvars64.bat failed
    exit /b 1
)

rem --- driver.tmh: real WPP output, or a no-op stub so the tree compiles without WPP ---
if defined USE_WPP (
    echo === tracewpp ===
    "%KITS%\bin\%KVER%\x64\tracewpp.exe" -umdf -func:TraceEvents^
(LEVEL^,FLAGS^,MSG^,...^) -gen:{km:um} -o:"%WPPDIR%\driver.tmh" "%HERE%driver.c"
    if errorlevel 1 (
        echo [error] tracewpp failed
        exit /b 1
    )
) else (
    copy /y "%HERE%driver.tmh.stub" "%WPPDIR%\driver.tmh" >nul
    if errorlevel 1 (
        echo [error] could not install driver.tmh stub
        exit /b 1
    )
    echo [info] using no-trace stub driver.tmh in %WPPDIR%
)

set INC=/I "%WPPDIR%" /I "%KITS%\Include\wdf\umdf\%WDFVER%" /I "%KITS%\Include\%KVER%\um\iddcx\%IDDVER%"
set DEF=/DWIN32_LEAN_AND_MEAN /D_WIN32_WINNT=0x0A00 /DNTDDI_VERSION=0x0A000010 ^
 /DUMDF_DRIVER /DUMDF_VERSION_MAJOR=2 /DUMDF_VERSION_MINOR=25 ^
 /DWINAPI_FAMILY=WINAPI_FAMILY_DESKTOP_APP /D_CRT_SECURE_NO_WARNINGS %DBGDEF%

rem NOTE: IddCx headers (10.0.26100 iddcx\1.2) declare enums with a C++11
rem underlying type ("enum X : UINT"), so the driver must be compiled as C++ even
rem though this file is .c.  /TP forces C++ and the WDK sample driver is C++ too.
set CPPDEF=/TP /EHsc /std:c++17

echo === compile ===
cl /nologo /c %CPPDEF% %DEF% %INC% %OPT% /Fo"%OUT%\obj\\" /Fd"%OUT%\obj\dfy-vdisplay.pdb" "%HERE%driver.c"
if errorlevel 1 exit /b 1

echo === link ===
rem The PE entry point must be DllMain: the UMDF host LoadLibraryEx's this DLL and then
rem calls the exported FxDriverEntryUm.  /ENTRY:FxDriverEntryUm crashed WUDFHost because
rem the loader invoked the stub as DllMain with (hModule, DLL_PROCESS_ATTACH, NULL).
link /nologo /DLL /ENTRY:DllMain /SUBSYSTEM:WINDOWS /INCREMENTAL:NO /DEBUG ^
  /OUT:"%OUT%\dfy-vdisplay.dll" /PDB:"%OUT%\dfy-vdisplay.pdb" ^
  "%OUT%\obj\driver.obj" ^
  "%KITS%\Lib\wdf\umdf\x64\%WDFVER%\WdfDriverStubUm.lib" ^
  "%KITS%\Lib\%KVER%\um\x64\iddcx\%IDDVER%\iddcxstub.lib" ^
  ntdll.lib kernel32.lib ^
  d3d11.lib dxgi.lib dxguid.lib ole32.lib oleaut32.lib uuid.lib
if errorlevel 1 exit /b 1

echo.
echo built: %OUT%\dfy-vdisplay.dll
dir /b "%OUT%\dfy-vdisplay.dll"
endlocal
