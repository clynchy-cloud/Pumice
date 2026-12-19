@echo off
setlocal
cd /d "%~dp0"
if defined VCToolsInstallDir goto ready
set "FINDER=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist "%FINDER%" exit /b 1
for /f "tokens=*" %%V in ('"%FINDER%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath') do set "VS=%%V"
if not defined VS for /f "tokens=*" %%V in ('"%FINDER%" -all -products * -property installationPath') do set "VS=%%V"
if not defined VS exit /b 1
for /d %%V in ("%VS%\VC\Tools\MSVC\*") do if exist "%%V\bin\Hostx64\x64\link.exe" set "VC=%%V"
set "KIT=%ProgramFiles(x86)%\Windows Kits\10"
for /d %%V in ("%KIT%\Include\10.*") do if exist "%KIT%\Lib\%%~nxV\um\x64\kernel32.lib" set "VER=%%~nxV"
if not defined VC exit /b 1
if not defined VER exit /b 1
set "PATH=%VC%\bin\Hostx64\x64;%KIT%\bin\%VER%\x64;%PATH%"
set "INCLUDE=%VC%\include;%KIT%\Include\%VER%\um;%KIT%\Include\%VER%\shared;%KIT%\Include\%VER%\ucrt;%KIT%\Include\%VER%\winrt;%INCLUDE%"
set "LIB=%VC%\lib\x64;%KIT%\Lib\%VER%\um\x64;%KIT%\Lib\%VER%\ucrt\x64;%LIB%"
set "RC=%KIT%\bin\%VER%\x64\rc.exe"
:ready
if not defined CARGO_BUILD_JOBS set "CARGO_BUILD_JOBS=6"
set "RUSTFLAGS=%RUSTFLAGS% --remap-path-prefix=%USERPROFILE%=user --remap-path-prefix=%CD%=project"
if /i "%~1"=="test" goto test
if /i "%~1"=="dev" goto dev
if /i "%~1"=="installer" goto installer
call npm.cmd run tauri build -- --no-bundle -- --locked
exit /b %errorlevel%
:installer
if /i "%~2"=="signed" goto signed
call npm.cmd run tauri build -- --bundles nsis -- --locked
exit /b %errorlevel%
:signed
call npm.cmd run tauri build -- --config src-tauri/updater.generated.json --bundles nsis -- --locked
exit /b %errorlevel%
:test
rem Tests ignore panic=abort. Skipping LTO changes link time only.
set "CARGO_PROFILE_RELEASE_LTO=off"
set "CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16"
cargo test --locked --release --manifest-path src-tauri/Cargo.toml
exit /b %errorlevel%
:dev
call npm.cmd run tauri dev
exit /b %errorlevel%
