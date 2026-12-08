@echo off
setlocal EnableExtensions EnableDelayedExpansion
rem ===========================================================================================
rem  build.bat - build PdfCraft on Windows, checking the prerequisites first and showing errors.
rem
rem  It checks Rust, Visual Studio's C++ tools, CMake and Git; offers to install what is missing
rem  with winget; fetches the OCR models; then builds. Every step says what it is doing and how
rem  long it has been at it, the output of each cargo command scrolls by as it arrives, and a
rem  failure prints the command, its exit code and the compiler lines that explain it. Everything
rem  also goes to build-log.txt.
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
echo  Each step prints a time as it starts, so a quiet step still shows it is alive.
echo  The full output of every cargo command is written to the log as it arrives.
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
call :fetch_models
if not errorlevel 1 goto models_fetched
set "FAILED="
set "FAILED_STEP="
echo     warning: the models could not be fetched, so the build continues without them.
echo     warning: Scan and OCR will find no models and will be turned off in the app.
echo     warning: to retry on their own, run:  cargo xtask models
goto models_done
:models_fetched
call :model_sizes
goto models_done
:models_present
call :model_sizes
goto models_done
:models_skipped
echo     models:         skipped as asked; Scan and OCR will find none.
:models_done

rem ---- build ----------------------------------------------------------------------------------
if /I "%KIND%"=="test" goto build_tests
call :step "Building"
echo     cargo prints a line as each crate it compiles finishes, so the screen keeps moving;
echo     a first build compiles a few hundred crates and can take 10-25 minutes, a good part
echo     of it silent while one large crate is built.
if /I "%KIND%"=="app" call :run_cargo build %PROFILE_FLAG% --locked -p pdfcraft
if /I "%KIND%"=="cli" call :run_cargo build %PROFILE_FLAG% --locked -p pdfcraft-cli
if /I "%KIND%"=="all" call :run_cargo build %PROFILE_FLAG% --locked -p pdfcraft -p pdfcraft-cli
if defined FAILED goto summary
goto built
:build_tests
call :step "Building and running the tests"
echo     the first run compiles the whole workspace and takes a while
echo     every test binary prints its results as it finishes; the log has all of it.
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

rem One cargo command, its output on the screen while it runs and in the log in full.
rem
rem cargo itself writes the log, so the log holds exactly what it printed. The command runs in the
rem background and what it has added to the log is copied to the screen every few seconds, new
rem lines only: that is what makes a ten-minute compile show the crates it finishes instead of a
rem still screen. The lines the screen shows are also kept in a scratch file, and appended to the
rem log when the command ends, so the log reads in order even though a helper process wrote part
rem of it.
rem
rem A pipe would have been simpler, but for /f cannot pass a `!` through and cargo's error messages
rem quote Rust code, where `!` is everywhere.
:run_cargo
echo.
for /f "tokens=1" %%T in ("%TIME%") do set "CARGO_START=%%T"
echo     ^> cargo %*   (started !CARGO_START!; the log's new lines appear below as they arrive)
set "STATUS=%TEMP%\pdfcraft-cargo-status.txt"
set "HELPER=%TEMP%\pdfcraft-cargo.cmd"
rem The lines :show_new_log prints, kept so :settle_log can add them to the log in order. The
rem command's own heading is the first of them, so the log gets it in the same place.
set "MSGLOG=%TEMP%\pdfcraft-cargo-shown.txt"
del "%MSGLOG%" >nul 2>nul
> "%MSGLOG%" echo.
>> "%MSGLOG%" echo ^> cargo %*   (started !CARGO_START!)
del "%STATUS%" >nul 2>nul
call :log_lines
> "%HELPER%" echo @echo off
>> "%HELPER%" echo cargo %* ^>^> "%LOG%" 2^>^&1
>> "%HELPER%" echo ^> "%STATUS%" echo %%errorlevel%%
start "" /b cmd /c ""%HELPER%""
call :stream_log
call :settle_log
set "CODE=1"
if exist "%STATUS%" set /p CODE=<"%STATUS%"
del "%HELPER%" >nul 2>nul
del "%STATUS%" >nul 2>nul
if "!CODE!"=="0" goto run_cargo_ok
set "FAILED=1"
set "FAILED_STEP=cargo %*"
echo.
echo     FAILED: cargo %*
echo     ----------------------------------------------------------------
if exist "%LOG%" findstr /I /C:"error" /C:"panicked" /C:"could not compile" /C:"custom build command" /C:"CMake Error" /C:"LINK :" /C:"linker" /C:"No space left" "%LOG%" > "%TEMP%\pdfcraft-build-errors.txt"
if exist "%TEMP%\pdfcraft-build-errors.txt" call :tail "%TEMP%\pdfcraft-build-errors.txt" 40
if exist "%TEMP%\pdfcraft-build-errors.txt" del "%TEMP%\pdfcraft-build-errors.txt" >nul 2>nul
echo     ----------------------------------------------------------------
call :hint
exit /b 1
:run_cargo_ok
for /f "tokens=1" %%T in ("%TIME%") do set "CARGO_END=%%T"
echo     ok: cargo %*   (!CARGO_START! to !CARGO_END!)
>> "%LOG%" echo     ok: cargo %*   (!CARGO_START! to !CARGO_END!)
>> "%LOG%" echo.
exit /b 0

rem Show the log lines that are new since the last look, until the background command writes its
rem exit code to %STATUS%. The wait is five seconds, long enough that a build does not spend its
rem time copying the log and short enough that the screen moves. A crate that takes minutes to
rem compile prints nothing in that time, so every six minutes a line says how far the log has come,
rem and that line is what tells a long compile and a hang apart.
:stream_log
set "TW=0"
set "TW_TOTAL=0"
:stream_log_wait
call :show_new_log
if exist "%STATUS%" goto stream_log_flush
ping -n 6 127.0.0.1 >nul 2>nul
set /a TW+=1
set /a TW_TOTAL+=1
if !TW! GEQ 60 (set "TW=0" & echo     ... still working, the log now holds !SHOWN! lines)
rem Four hours with no exit code: cargo is wedged, or the helper never started. Say so and let the
rem build fail rather than wait for ever. 2880 looks are five seconds each.
if !TW_TOTAL! GEQ 2880 (echo     ... no result after four hours, so build.bat stops waiting. See the log. & exit /b 1)
goto stream_log_wait
:stream_log_flush
call :show_new_log
exit /b 0

:show_new_log
if not exist "%LOG%" exit /b 0
set "I=0"
for /f "usebackq delims=" %%L in ("%LOG%") do (
  set /a I+=1
  if !I! GTR !SHOWN! (
    rem Assign the line first: build output holds &, | and < >, which would run as commands if
    rem the line were expanded into the echo at parse time.
    set "CARGO_LINE=%%L"
    echo(!CARGO_LINE!
    rem A memory of what was printed, which :settle_log adds to the log once the command has ended.
    rem It is not read back while the command runs, so this copy cannot feed itself.
    if defined MSGLOG ( >> "!MSGLOG!" echo(!CARGO_LINE! )
  )
)
set "SHOWN=!I!"
exit /b 0

rem Copy the lines the poller printed into the log, and set %SHOWN% to the number of lines the log
rem holds now so that only later lines are shown.
:settle_log
if not exist "%MSGLOG%" goto log_lines
type "%MSGLOG%" >> "%LOG%"
del "%MSGLOG%" >nul 2>nul
:log_lines
set "SHOWN=0"
if not exist "%LOG%" exit /b 0
for /f "usebackq delims=" %%L in ("%LOG%") do set /a SHOWN+=1
exit /b 0

rem The OCR models, downloaded with the size of each file shown as it arrives. `cargo xtask models`
rem fetches through curl, which prints nothing while it transfers when its output is not a
rem terminal, so a 60 MB model on a slow line is minutes of still screen. Here the fetch runs in
rem the background and the growing ".part" files are listed every ten seconds instead: the sizes
rem moving is the proof that it is downloading, not hung.
:fetch_models
for /f "tokens=1" %%T in ("%TIME%") do set "CARGO_START=%%T"
echo     two files from ocrs-models.s3-accelerate.amazonaws.com, downloaded to assets\models:
echo       text-detection.onnx    finds the words on a page image
echo       text-recognition.onnx  reads them
echo     ^> cargo xtask models   (the progress lines below appear while it downloads)
set "MSTATUS=%TEMP%\pdfcraft-models-status.txt"
set "MHELPER=%TEMP%\pdfcraft-models.cmd"
del "%MSTATUS%" >nul 2>nul
rem As in :run_cargo, the lines shown are kept here and written to the log when the fetch ends.
set "MSGLOG=%TEMP%\pdfcraft-models-shown.txt"
del "%MSGLOG%" >nul 2>nul
> "%MSGLOG%" echo.
>> "%MSGLOG%" echo     ^> cargo xtask models   (started !CARGO_START!)
call :log_lines
> "%MHELPER%" echo @echo off
>> "%MHELPER%" echo cargo xtask models ^>^> "%LOG%" 2^>^&1
>> "%MHELPER%" echo ^> "%MSTATUS%" echo %%errorlevel%%
start "" /b cmd /c ""%MHELPER%""
call :models_progress
set "MGAVE=%errorlevel%"
set "MCODE=1"
if exist "%MSTATUS%" set /p MCODE=<"%MSTATUS%"
call :show_new_log
call :settle_log
del "%MHELPER%" >nul 2>nul
del "%MSTATUS%" >nul 2>nul
if not "%MGAVE%"=="0" goto fetch_models_gaveup
if not "%MCODE%"=="0" exit /b 1
for /f "tokens=1" %%T in ("%TIME%") do set "CARGO_END=%%T"
echo     ok: cargo xtask models finished   (!CARGO_START! to !CARGO_END!)
>> "%LOG%" echo     ok: cargo xtask models finished   (!CARGO_START! to !CARGO_END!)
exit /b 0
:fetch_models_gaveup
echo     note: gave up waiting after half an hour. The download is still running in the
echo     background, so the build carries on; run cargo xtask models again to be sure.
>> "%LOG%" echo     note: gave up waiting for cargo xtask models after half an hour
exit /b 1

rem Wait for the fetch above, listing the sizes the files it writes grow to. The loop ends when the
rem helper writes the status file, or gives up after half an hour with nothing arriving.
:models_progress
set "MSAME=0"
set "MLAST=-1"
set "MWAITS=0"
:models_wait
ping -n 11 127.0.0.1 >nul 2>nul
if exist "%MSTATUS%" exit /b 0
set /a MWAITS+=1
rem Half an hour with nothing arriving is a blocked network, not a download; stop rather than
rem sit here for ever, and exit with 2 so the caller can say the fetch is still running.
if !MWAITS! GEQ 180 exit /b 2
call :models_sizes
if not "!MTOTAL!"=="!MLAST!" set /a MWAITS=0
if "!MTOTAL!"=="!MLAST!" set /a MSAME+=1
if not "!MTOTAL!"=="!MLAST!" set "MSAME=0"
set "MLAST=!MTOTAL!"
if !MSAME! EQU 6 echo     ... the size has not moved for a minute: a slow or blocked line, not a hang
if !MSAME! EQU 12 echo     ... two minutes unchanged. Check the network or HTTPS_PROXY, or press Ctrl+C;
if !MSAME! EQU 12 echo     ... then run cargo xtask models by hand. The build works without the models.
goto models_wait

rem List each model file as it grows, and add the sizes up into %MTOTAL%.
:models_sizes
set "MTOTAL=0"
set "MLISTED="
if exist "%ROOT%\assets\models\*.part" for %%F in ("%ROOT%\assets\models\*.part") do (
  set "MBYTES=0"
  for %%B in ("%%~fF") do set "MBYTES=%%~zB"
  set /a MKILO=!MBYTES!/1024
  set /a MTOTAL+=!MBYTES!
  set "MLISTED=1"
  echo     downloading %%~nxF  !MKILO! KB so far
)
if defined MLISTED exit /b 0
rem Nothing is being written: either curl is verifying a finished file, or it has not started.
if exist "%ROOT%\assets\models\text-detection.onnx" set "MTOTAL=1"
if exist "%ROOT%\assets\models\text-recognition.onnx" set "MTOTAL=1"
if "%MTOTAL%"=="0" echo     ... waiting for the first bytes; curl is quiet until it starts writing
exit /b 0

rem The OCR models, with their size, as a check that a fetch really produced them.
:model_sizes
set "MDIR=%ROOT%\assets\models"
if not exist "%MDIR%\text-detection.onnx" goto model_sizes_partial
if not exist "%MDIR%\text-recognition.onnx" goto model_sizes_partial
for %%F in ("%MDIR%\text-detection.onnx" "%MDIR%\text-recognition.onnx") do (
  set "MKILO=0"
  for %%B in ("%%~fF") do set /a MKILO=%%~zB/1024
  echo     ok: assets\models\%%~nxF  (!MKILO! KB)
)
exit /b 0
:model_sizes_partial
echo     note: assets\models does not hold both model files
exit /b 0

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
rem %1 is the step's name. The clock time it starts at lets a quiet step be seen to be alive.
echo.
for /f "tokens=1" %%T in ("%TIME%") do echo ==^> %~1   ^(started %%T^)
for /f "tokens=1" %%T in ("%TIME%") do >> "%LOG%" echo ==^> %~1   ^(started %%T^)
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
