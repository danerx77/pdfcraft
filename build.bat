@echo off
setlocal EnableExtensions EnableDelayedExpansion
rem ===========================================================================================
rem  build.bat - build PdfCraft on Windows, checking the prerequisites first and showing errors.
rem
rem  It checks Rust, Visual Studio's C++ tools, CMake and Git; offers to install what is missing
rem  with winget; fetches the OCR models; then builds. A failure prints the command, its exit code
rem  and the compiler lines that explain it, and everything also goes to build-log.txt.
rem
rem  Usage:  build.bat [app|cli|all|test|check] [--debug|--release] [options]
rem
rem    app              the desktop app, apps\pdfcraft (default)
rem    cli              the command-line tool, apps\pdfcraft-cli
rem    all              app and cli
rem    test             build and run the tests
rem    check            check the prerequisites only; build nothing
rem
rem    --debug          a debug build: faster to compile, slower to run
rem    --release        a release build (the default)
rem    --run            start the app when the build succeeds
rem    --with-fonts     clone craft-fonts beside the repository first, for the Japanese faces
rem    --install-deps   install missing prerequisites with winget, without asking
rem    --no-models      skip fetching the OCR models
rem    --help           this text
rem
rem  See docs\building.md for the same steps by hand and for what each error means.
rem ===========================================================================================

set "ROOT=%~dp0"
if "%ROOT:~-1%"=="\" set "ROOT=%ROOT:~0,-1%"
set "LOG=%ROOT%\build-log.txt"
set "PF86=%ProgramFiles(x86)%"
set "FAILED="
set "FAILED_STEP="
set "KIND=app"
set "PROFILE=release"
set "PROFILE_FLAG=--release"
set "RUN_AFTER="
set "WITH_FONTS="
set "INSTALL_DEPS="
set "FETCH_MODELS=1"

:parse
if "%~1"=="" goto parsed
if /I "%~1"=="--help"        goto usage
if /I "%~1"=="-h"            goto usage
if /I "%~1"=="/?"            goto usage
if /I "%~1"=="app"           goto arg_app
if /I "%~1"=="cli"           goto arg_cli
if /I "%~1"=="all"           goto arg_all
if /I "%~1"=="test"          goto arg_test
if /I "%~1"=="check"         goto arg_check
if /I "%~1"=="--debug"       goto arg_debug
if /I "%~1"=="--release"     goto arg_release
if /I "%~1"=="--run"         goto arg_run
if /I "%~1"=="--with-fonts"  goto arg_fonts
if /I "%~1"=="--install-deps" goto arg_install
if /I "%~1"=="--no-models"   goto arg_nomodels
echo  warning: "%~1" is not an option build.bat knows, so it is ignored; build.bat --help lists them.
goto arg_next
:arg_app
set "KIND=app"
goto arg_next
:arg_cli
set "KIND=cli"
goto arg_next
:arg_all
set "KIND=all"
goto arg_next
:arg_test
set "KIND=test"
goto arg_next
:arg_check
set "KIND=check"
goto arg_next
:arg_debug
set "PROFILE=debug"
set "PROFILE_FLAG="
goto arg_next
:arg_release
set "PROFILE=release"
set "PROFILE_FLAG=--release"
goto arg_next
:arg_run
set "RUN_AFTER=1"
goto arg_next
:arg_fonts
set "WITH_FONTS=1"
goto arg_next
:arg_install
set "INSTALL_DEPS=1"
goto arg_next
:arg_nomodels
set "FETCH_MODELS="
:arg_next
shift
goto parse
:parsed

> "%LOG%" echo PdfCraft build - %DATE% %TIME%
>> "%LOG%" echo Working folder: %ROOT%
>> "%LOG%" echo Arguments: %*

echo.
echo ==============================================================================
echo  PdfCraft Windows build  -  %KIND%, %PROFILE%
echo ==============================================================================
echo  Log: %LOG%
echo.
call :step "Finding the repository"
if not exist "%ROOT%\Cargo.toml" goto no_repo
if not exist "%ROOT%\apps\pdfcraft\Cargo.toml" goto no_repo
echo     ok: %ROOT%

rem ---- Rust -----------------------------------------------------------------------------------
call :step "Looking for Rust"
set "CARGO=cargo"
where cargo >nul 2>nul
if errorlevel 1 goto rust_in_home
echo     ok: cargo
goto rust_checked
:rust_in_home
if not exist "%USERPROFILE%\.cargo\bin\cargo.exe" goto rust_missing
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
echo     ok: cargo in %USERPROFILE%\.cargo\bin, which was not on PATH
goto rust_checked
:rust_missing
call :missing "Rust, through the rustup installer" rust
if errorlevel 1 goto summary
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
if not exist "%USERPROFILE%\.cargo\bin\cargo.exe" goto rust_still_missing
:rust_checked
set "RUSTC_VERSION="
for /f "tokens=*" %%V in ('rustc --version 2^>nul') do set "RUSTC_VERSION=%%V"
if not defined RUSTC_VERSION goto rust_no_rustc
echo     ok: %RUSTC_VERSION%
rem Rust 1.95 or newer, the workspace's rust-version.
for /f "tokens=2" %%V in ("%RUSTC_VERSION%") do set "RUST_SEMVER=%%V"
for /f "tokens=1,2 delims=.-" %%A in ("%RUST_SEMVER%") do set "RUST_MAJOR=%%A" & set "RUST_MINOR=%%B"
if !RUST_MAJOR! GTR 1 goto rust_new_enough
if !RUST_MAJOR! EQU 1 if !RUST_MINOR! GEQ 95 goto rust_new_enough
call :fail "Rust %RUST_SEMVER% is older than 1.95" "PdfCraft needs Rust 1.95 or newer; run: rustup update stable"
goto summary
:rust_new_enough
echo     ok: 1.95 or newer

rem ---- Visual Studio C++ tools ----------------------------------------------------------------
call :step "Looking for the Visual Studio C++ tools, which build the MSVC linker's inputs"
set "VSWHERE=%PF86%\Microsoft Visual Studio\Installer\vswhere.exe"
call :find_vs
if defined VSDIR goto have_vs
call :missing "Visual Studio 2022 Build Tools with the Desktop development with C++ workload" vs
if errorlevel 1 goto summary
call :find_vs
if defined VSDIR goto have_vs
call :fail "the Visual Studio C++ tools are still missing" "The install may need a restart. Run the Visual Studio Installer, add Desktop development with C++, then run build.bat again."
goto summary
:have_vs
echo     ok: %VSDIR%
call :setup_msvc "%VSDIR%"

rem ---- CMake ----------------------------------------------------------------------------------
call :step "Looking for CMake, which the TLS and signature library builds with"
set "CMAKE="
where cmake >nul 2>nul
if not errorlevel 1 set "CMAKE=cmake"
if defined CMAKE goto have_cmake
rem The Visual Studio installer ships a CMake of its own.
if exist "%ProgramFiles%\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe" set "CMAKE=%ProgramFiles%\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe"
if defined CMAKE goto have_cmake
if exist "%ProgramFiles%\Microsoft Visual Studio\2022\Community\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe" set "CMAKE=%ProgramFiles%\Microsoft Visual Studio\2022\Community\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe"
rem CMake needs its own CMakeLists next to it: MSBuild's bin folder has cl.exe, not cmake.exe.
for /d %%D in ("%ProgramFiles%\Microsoft Visual Studio\2022\*") do if exist "%%D\CMake\bin\cmake.exe" set "CMAKE=%%D\CMake\bin\cmake.exe"
if defined CMAKE goto have_cmake
call :missing "CMake" cmake
if errorlevel 1 goto summary
if exist "%ProgramFiles%\CMake\bin\cmake.exe" set "PATH=%ProgramFiles%\CMake\bin;%PATH%"
set "CMAKE=cmake"
:have_cmake
echo     ok: %CMAKE%

rem ---- Git ------------------------------------------------------------------------------------
call :step "Looking for Git, which fetches the pinned dependencies"
where git >nul 2>nul
if not errorlevel 1 goto have_git
call :missing "Git" git
if errorlevel 1 goto summary
if exist "%ProgramFiles%\Git\cmd" set "PATH=%ProgramFiles%\Git\cmd;%PATH%"
:have_git
echo     ok: git

rem ---- craft-fonts, optional ------------------------------------------------------------------
if not defined WITH_FONTS goto fonts_done
call :step "Fetching craft-fonts beside the repository, an optional build input"
if exist "%ROOT%\..\craft-fonts\Cargo.toml" goto fonts_present
if exist "%ROOT%\craft-fonts\Cargo.toml" goto fonts_present
call git clone --depth 1 https://github.com/storytold/craft-fonts "%ROOT%\..\craft-fonts"
if errorlevel 1 echo     warning: craft-fonts could not be cloned; the build continues without it.
:fonts_present
:fonts_done
set "CRAFT_FONTS_DIR="
if exist "%ROOT%\..\craft-fonts\Cargo.toml" set "CRAFT_FONTS_DIR=%ROOT%\..\craft-fonts"
if exist "%ROOT%\craft-fonts\Cargo.toml" set "CRAFT_FONTS_DIR=%ROOT%\craft-fonts"
if defined CRAFT_FONTS_DIR echo     craft-fonts:    %CRAFT_FONTS_DIR%
if not defined CRAFT_FONTS_DIR echo     craft-fonts:    none, so the Japanese faces are left out; the build is still complete.

rem ---- the build folder -----------------------------------------------------------------------
call :step "Checking the build folder"
set "TARGETDIR=%ROOT%\target"
if defined CARGO_TARGET_DIR set "TARGETDIR=%CARGO_TARGET_DIR%"
if not exist "%TARGETDIR%" mkdir "%TARGETDIR%" >nul 2>nul
if exist "%TARGETDIR%" goto target_ok
call :fail "cannot create %TARGETDIR%" "Windows may block writes there, through Defender's controlled folder access, or the disk is full."
goto summary
:target_ok
echo     ok: %TARGETDIR%

if /I "%KIND%"=="check" goto check_done

rem ---- the OCR models ------------------------------------------------------------------------
if not defined FETCH_MODELS goto models_skipped
call :step "Fetching the OCR models, which Scan and OCR needs"
if exist "%ROOT%\assets\models\text-detection.onnx" if exist "%ROOT%\assets\models\text-recognition.onnx" goto models_present
call :run_cargo xtask models
if not errorlevel 1 goto models_done
set "FAILED="
set "FAILED_STEP="
echo     warning: the models could not be fetched; the build continues, and Scan and OCR will find none.
goto models_done
:models_present
echo     ok: assets\models already has them
goto models_done
:models_skipped
echo     models:         skipped as asked; Scan and OCR will find none.
:models_done

rem ---- build ----------------------------------------------------------------------------------
if /I "%KIND%"=="test" goto build_tests
call :step "Building"
if /I "%KIND%"=="app" call :run_cargo build %PROFILE_FLAG% --locked -p pdfcraft
if /I "%KIND%"=="cli" call :run_cargo build %PROFILE_FLAG% --locked -p pdfcraft-cli
if /I "%KIND%"=="all" call :run_cargo build %PROFILE_FLAG% --locked -p pdfcraft -p pdfcraft-cli
if defined FAILED goto summary
goto built
:build_tests
call :step "Building and running the tests"
echo     the first run compiles the whole workspace and takes a while
call :run_cargo test --workspace --locked --no-fail-fast
if defined FAILED goto summary
goto built

:built
echo.
call :step "Built"
if /I "%KIND%"=="app" call :report "%TARGETDIR%\%PROFILE%\pdfcraft.exe" "the desktop app"
if /I "%KIND%"=="cli" call :report "%TARGETDIR%\%PROFILE%\pdfcraft-cli.exe" "the command-line tool"
if /I "%KIND%"=="all" call :report "%TARGETDIR%\%PROFILE%\pdfcraft.exe" "the desktop app"
if /I "%KIND%"=="all" call :report "%TARGETDIR%\%PROFILE%\pdfcraft-cli.exe" "the command-line tool"
if not defined RUN_AFTER goto summary
if not exist "%TARGETDIR%\%PROFILE%\pdfcraft.exe" goto summary
call :step "Starting the app"
start "" "%TARGETDIR%\%PROFILE%\pdfcraft.exe"
goto summary

:check_done
call :step "Every prerequisite is present; nothing was built, as asked"
echo     run build.bat app to build, or build.bat --help for the options
goto summary

rem ===========================================================================================
rem  helpers
rem ===========================================================================================
:find_vs
set "VSDIR="
if not exist "%VSWHERE%" exit /b 0
for /f "usebackq tokens=*" %%I in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2^>nul`) do set "VSDIR=%%I"
exit /b 0

:setup_msvc
set "VCVARS=%~1\VC\Auxiliary\Build\vcvars64.bat"
if not exist "%VCVARS%" echo     note: vcvars64.bat is not there; building with whatever this shell has
if not exist "%VCVARS%" exit /b 0
echo     setting up the Visual Studio environment with vcvars64.bat
call "%VCVARS%" >nul 2>&1
if errorlevel 1 echo     note: vcvars64.bat failed; building with whatever this shell has
if errorlevel 1 exit /b 0
echo     ok: the C++ compiler and linker are on PATH
exit /b 0

rem One cargo command, logged, with the useful part of a failure printed.
:run_cargo
echo.
echo     ^> cargo %*
>> "%LOG%" echo.
>> "%LOG%" echo ^> cargo %*
call cargo %* >> "%LOG%" 2>&1
set "CODE=!errorlevel!"
if "!CODE!"=="0" echo     ok
if "!CODE!"=="0" exit /b 0
set "FAILED=1"
set "FAILED_STEP=cargo %*"
echo.
echo     FAILED: cargo %*  -  exit code !CODE!
echo     ----------------------------------------------------------------
if exist "%LOG%" findstr /I /C:"error" /C:"panicked" /C:"could not compile" /C:"custom build command" /C:"CMake Error" /C:"LINK :" /C:"linker" /C:"No space left" "%LOG%" > "%TEMP%\pdfcraft-build-errors.txt"
if exist "%TEMP%\pdfcraft-build-errors.txt" call :tail "%TEMP%\pdfcraft-build-errors.txt" 40
if exist "%TEMP%\pdfcraft-build-errors.txt" del "%TEMP%\pdfcraft-build-errors.txt" >nul 2>nul
echo     ----------------------------------------------------------------
call :hint
exit /b 1

rem Up to %2 lines of the file %1.
:tail
if not exist "%~1" exit /b 0
setlocal EnableDelayedExpansion
set "COUNT=0"
for /f "usebackq delims=" %%L in ("%~1") do set /a COUNT+=1
set /a SKIP=COUNT-%~2
if !SKIP! LSS 0 set "SKIP=0"
set "I=0"
for /f "usebackq delims=" %%L in ("%~1") do (
  rem Assign the line first: compiler output holds &, | and < >, which would run as commands
  rem if the line were expanded into the echo at parse time.
  set "BUILD_LINE=%%L"
  if !I! GEQ !SKIP! echo(!BUILD_LINE!
  set /a I+=1
)
endlocal
exit /b 0

rem What the usual failures mean.
:hint
if not exist "%LOG%" goto hint_done
findstr /I /C:"link.exe" "%LOG%" >nul 2>nul
if not errorlevel 1 echo     Hint: the MSVC linker is missing here. Run build.bat again, which sets the Visual Studio environment.
findstr /I /C:"aws-lc-sys" "%LOG%" >nul 2>nul
if not errorlevel 1 echo     Hint: aws-lc-sys needs CMake and a C compiler. Install both, then run build.bat again.
findstr /I /C:"failed to fetch" "%LOG%" >nul 2>nul
if not errorlevel 1 echo     Hint: fetching the dependencies needs the network. Behind a proxy, set HTTPS_PROXY and retry.
findstr /I /C:"not supported by the following packages" "%LOG%" >nul 2>nul
if not errorlevel 1 echo     Hint: your Rust is older than 1.95. Run rustup update stable.
findstr /I /C:"Blocking waiting for file lock" "%LOG%" >nul 2>nul
if not errorlevel 1 echo     Hint: another cargo is building this folder. Close it, or run: taskkill /IM cargo.exe /F /T
findstr /I /C:"Access is denied" "%LOG%" >nul 2>nul
if not errorlevel 1 echo     Hint: Windows is blocking the build folder. Allow it in Windows Security, Virus and threat protection, Ransomware protection, or set CARGO_TARGET_DIR to a folder that is allowed.
:hint_done
echo     The full compiler output is in: %LOG%
exit /b 0

rem %1 is what is missing, %2 the key of the installer.
:missing
echo.
echo     MISSING: %1
call :install_line %2
if defined INSTALL_DEPS goto missing_install
echo     Install it now with winget?
choice /C YN /N /M "     [Y]es, install it now   [N]o, stop here: "
if errorlevel 2 goto missing_refused
:missing_install
echo.
call :do_install %2
if not errorlevel 1 goto missing_ok
set "WCODE=!errorlevel!"
set "FAILED=1"
set "FAILED_STEP=installing %1"
echo     FAILED: the install failed, exit code !WCODE!
echo     Install %1 from the vendor's download page, then run build.bat again; docs\building.md says which.
exit /b 1
:missing_ok
echo     installed: %1
exit /b 0
:missing_refused
echo.
echo     Nothing was installed. Install %1 by hand, then run build.bat again.
echo     docs\building.md lists what to install.
exit /b 1

rem Print the command that installs %1, so the log and the screen show what will run.
:install_line
if /I "%~1"=="rust" echo     winget install --id Rustlang.Rustup -e --accept-package-agreements --accept-source-agreements
if /I "%~1"=="cmake" echo     winget install --id Kitware.CMake -e --accept-package-agreements --accept-source-agreements
if /I "%~1"=="git" echo     winget install --id Git.Git -e --accept-package-agreements --accept-source-agreements
if /I "%~1"=="vs" echo     winget install --id Microsoft.VisualStudio.2022.BuildTools -e --accept-package-agreements --accept-source-agreements
if /I "%~1"=="vs" echo              --override "--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
if /I "%~1"=="vs" echo     the Build Tools download is about 3 GB and takes a while
exit /b 0

rem Run the installer for %1. Exit code 0 when it worked.
:do_install
if /I "%~1"=="rust" goto install_rust
if /I "%~1"=="cmake" goto install_cmake
if /I "%~1"=="git" goto install_git
if /I "%~1"=="vs" goto install_vs
exit /b 1
:install_rust
call winget install --id Rustlang.Rustup -e --accept-package-agreements --accept-source-agreements
exit /b %errorlevel%
:install_cmake
call winget install --id Kitware.CMake -e --accept-package-agreements --accept-source-agreements
exit /b %errorlevel%
:install_git
call winget install --id Git.Git -e --accept-package-agreements --accept-source-agreements
exit /b %errorlevel%
:install_vs
call winget install --id Microsoft.VisualStudio.2022.BuildTools -e --accept-package-agreements --accept-source-agreements --override "--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
exit /b %errorlevel%

:step
echo.
echo ==^> %~1
>> "%LOG%" echo ==^> %~1
exit /b 0

:fail
set "FAILED=1"
set "FAILED_STEP=%~1"
echo.
echo     FAILED: %~1
echo     %~2
>> "%LOG%" echo FAILED: %~1 - %~2
exit /b 1

:report
if not exist "%~1" echo     warning: %~1 was not produced
if not exist "%~1" exit /b 0
for %%S in ("%~1") do echo     ok: %~2 - %%~fS
exit /b 0

:no_repo
call :fail "Cargo.toml was not found in %ROOT%" "build.bat belongs in the PdfCraft repository root. Clone it with: git clone https://github.com/storytold/pdfcraft"
goto summary

:rust_still_missing
call :fail "Rust is installed but cargo is still not found" "Close this window, open a new Command Prompt, and run build.bat again."
goto summary

:rust_no_rustc
call :fail "rustc does not run" "Rust is installed but broken. Reinstall it: winget install Rustlang.Rustup"
goto summary

rem ===========================================================================================
:summary
echo.
if defined FAILED goto summary_failed
echo ==============================================================================
echo  Done.
if /I "%KIND%"=="app" echo  Run it:  "%TARGETDIR%\%PROFILE%\pdfcraft.exe"
if /I "%KIND%"=="cli" echo  Try it:  "%TARGETDIR%\%PROFILE%\pdfcraft-cli.exe" --help
if /I "%KIND%"=="all" echo  App:     "%TARGETDIR%\%PROFILE%\pdfcraft.exe"
if /I "%KIND%"=="all" echo  CLI:     "%TARGETDIR%\%PROFILE%\pdfcraft-cli.exe" --help
if /I "%KIND%"=="test" echo  The tests passed.
if /I "%KIND%"=="check" echo  Every prerequisite is present.
echo  Log:     %LOG%
echo ==============================================================================
endlocal
exit /b 0

:summary_failed
echo ==============================================================================
echo  The build did NOT finish.
echo  Failed step: %FAILED_STEP%
echo  Full log:    %LOG%
echo ==============================================================================
if not exist "%LOG%" goto summary_end
call :tail "%LOG%" 25
:summary_end
if /I "%KIND%"=="test" echo  Fix what the log shows, then run build.bat test again.
if /I "%KIND%"=="check" echo  Fix what the log shows, then run build.bat check again.
if /I "%KIND%"=="app" echo  Fix what the log shows, then run build.bat again.
endlocal
exit /b 1

:usage
echo.
echo  build.bat - build PdfCraft on Windows, checking the prerequisites first.
echo.
echo  Usage: build.bat [app^|cli^|all^|test^|check] [--debug^|--release] [options]
echo.
echo    app              the desktop app, the default
echo    cli              the command-line tool, pdfcraft-cli
echo    all              app and cli
echo    test             build and run the tests
echo    check            check the prerequisites only; build nothing
echo.
echo    --debug          a debug build: faster to compile, slower to run
echo    --release        a release build, the default
echo    --run            start the app when the build succeeds
echo    --with-fonts     clone craft-fonts beside the repository first, for the Japanese faces
echo    --install-deps   install missing prerequisites with winget, without asking
echo    --no-models      skip fetching the OCR models
echo    --help           this text
echo.
echo  docs\building.md has the same steps by hand and what each error means.
echo.
endlocal
exit /b 0
