@echo off
REM Tersh build + package script (Windows).
REM   build.bat               checks, release build, zip + msi in dist\
REM   build.bat skip-checks   skip fmt/clippy/tests
setlocal enabledelayedexpansion
cd /d "%~dp0"

set SKIP=0
if /i "%~1"=="skip-checks" set SKIP=1

for /f "tokens=2 delims== " %%v in ('findstr /b /c:"version = " Cargo.toml') do (
  if not defined VERSION set VERSION=%%~v
)
if not defined VERSION ( echo cannot read version from Cargo.toml & exit /b 1 )
set ARCH=amd64
if /i "%PROCESSOR_ARCHITECTURE%"=="ARM64" set ARCH=arm64
echo ==^> Tersh v%VERSION% (windows/%ARCH%)

if "%SKIP%"=="0" (
  cargo fmt --all -- --check || exit /b 1
  cargo clippy --workspace --all-targets --locked -- -D warnings || exit /b 1
  cargo test --workspace --locked || exit /b 1
)
cargo build --release --locked -p tersh || exit /b 1

if exist dist rmdir /s /q dist
mkdir dist
set NAME=tersh-v%VERSION%-windows-%ARCH%
mkdir dist\%NAME%
copy target\release\tersh.exe dist\%NAME%\ >nul
copy README.md dist\%NAME%\ >nul
copy LICENSE dist\%NAME%\ >nul
copy CHANGELOG.md dist\%NAME%\ >nul
powershell -NoProfile -Command "Compress-Archive -Path 'dist\%NAME%' -DestinationPath 'dist\%NAME%.zip'" || exit /b 1
rmdir /s /q dist\%NAME%

REM MSI needs the WiX Toolset and cargo-wix (cargo install cargo-wix).
where cargo-wix >nul 2>nul
if %errorlevel%==0 (
  if not exist crates\tersh-tui\wix\main.wxs ( cargo wix init -p tersh || echo WARNING: cargo wix init failed )
  cargo wix -p tersh --no-build --nocapture -o dist\Tersh-%VERSION%-%ARCH%.msi || echo WARNING: the .msi could not be built, the .zip is still available
) else (
  echo skip .msi: cargo install cargo-wix ^(and install the WiX Toolset^)
)

powershell -NoProfile -Command "Get-ChildItem dist -File | ForEach-Object { '{0}  {1}' -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name } | Set-Content dist\SHA256SUMS"
echo ==^> Artifacts in dist:
dir /b dist
endlocal
