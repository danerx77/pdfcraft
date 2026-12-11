@echo off
setlocal EnableExtensions EnableDelayedExpansion
rem ===========================================================================================
rem  build.bat - build PdfCraft on Windows, checking the prerequisites first and showing errors.
rem
rem  It checks Rust, Visual Studio's C++ tools, CMake and Git; offers to install what is missing
rem  with winget; fetches the OCR models; then builds. It never runs a test: build-test.bat does
rem  that, with this script's checks, log and window. Every step says what it is doing and how
rem  long it has been at it, and while a long step runs a line every few seconds shows it is still
rem  going. All cargo output goes to build-log.txt, and a failure prints the command, its exit code
rem  and the compiler lines that explain it. The window waits for a key at the end.
rem
rem  Usage:  build.bat [app|cli|all|check] [--debug|--release] [options]
rem
rem    app              the desktop app, apps\pdfcraft (default)
rem    cli              the command-line tool, apps\pdfcraft-cli
rem    all              app and cli
rem    check            check the prerequisites only; build nothing
rem
rem  Tests are build-test.bat's job; `build.bat test` still works and says so.
rem
rem    --debug          a debug build: faster to compile, slower to run
rem    --release        a release build (the default)
rem    --run            start the app when the build succeeds
rem    --with-fonts     clone craft-fonts beside the repository first, for the Japanese faces
rem    --with-i18n      clone craft-i18n beside the repository (the default), for the translated
rem                     interface: 36 languages, Polish among them
rem    --no-i18n        leave the translations out: the interface is English only and the build
rem                     is a little quicker
rem    --install-deps   install missing prerequisites with winget, without asking
rem    --no-models      skip fetching the OCR models
rem    --fast           compile quickly: debug settings, no LTO, many codegen units. The app
rem                     runs slower; the release build is untouched. Shares target\debug.
rem    --watch          after a successful build, wait for a source file to change and build
rem                     only what that changed, until Ctrl+C. Ends when the build fails.
rem    --help           this text
rem
rem  See docs\building.md for the same steps by hand and for what each error means.
rem
rem  Keep this file's lines ending in CRLF (.gitattributes: `*.bat text eol=crlf`). cmd.exe finds
rem  a label by line, and an LF batch file can stop at `The system cannot find the batch label`.
rem ===========================================================================================

rem A window opened by double-clicking closes the moment build.bat ends, taking the reason for a
rem failure with it. The build therefore runs once more inside `cmd /c`, whose copy holds the
rem screen at :hold at the end, so this window stays open whatever happened.
if /I "%~1"=="--in-window" goto run_here
if /I "%PDFCRAFT_BUILD_WINDOW%"=="1" goto run_here
set "PDFCRAFT_BUILD_WINDOW=1"
rem A window opened from build-held.txt in the repository root tells us the copy got to :hold.
set "HELD=%~dp0build-held.txt"
del "%HELD%" >nul 2>nul
rem A path with a space in it needs the pair of quotes: cmd /c "..." takes the whole script line.
set "SELF=%~f0"
cmd /c ""%SELF%" --in-window %*"
if not exist "%HELD%" goto outer_kept
del "%HELD%" >nul 2>nul
exit /b 0
:outer_kept
echo.
echo ------------------------------------------------------------------------------
echo  The build stopped on an error Windows itself reported above, before build.bat
echo  could say anything. If that line is not clear, build-log.txt has the steps that ran.
echo ------------------------------------------------------------------------------
goto hold
:run_here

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
set "WITH_I18N=1"
set "NO_I18N="
set "INSTALL_DEPS="
set "FETCH_MODELS=1"
set "FAST="
set "WATCH="
set "WATCHED_AT="
set "WATCHED_SOURCE="
rem The build script that started this run, told to the copy inside `cmd /c` above so it can warn
rem when an old build.bat is what ran. A script is read from disk as it goes, so a copy replaced
rem while it runs can pick up lines from the new file mid-step: a run of the old script then does
rem what the new one says (tests where the old one built), or behaves as neither. Every line below
rem is the same in the two scripts, so this marker surviving a reload means the file was replaced.
set "BUILD_SCRIPT_BEFORE=%~f0"

:parse
if "%~1"=="" goto parsed
if /I "%~1"=="--in-window" goto arg_next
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
if /I "%~1"=="--with-i18n"   goto arg_i18n
if /I "%~1"=="--no-i18n"     goto arg_no_i18n
if /I "%~1"=="--install-deps" goto arg_install
if /I "%~1"=="--no-models"   goto arg_nomodels
if /I "%~1"=="--fast"        goto arg_fast
if /I "%~1"=="--watch"       goto arg_watch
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
rem Tests have a script of their own; this one only builds. A run that asks for them here is sent
rem there, so the two never mix and neither silently builds without testing.
echo  Tests are build-test.bat's job: it runs the same checks, keeps the same log and holds the
echo  window open, then runs cargo test --workspace. This run builds the app only.
set "KIND=app"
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
:arg_i18n
set "WITH_I18N=1"
set "NO_I18N="
goto arg_next
:arg_no_i18n
set "WITH_I18N="
set "NO_I18N=1"
goto arg_next
:arg_install
set "INSTALL_DEPS=1"
goto arg_next
:arg_nomodels
set "FETCH_MODELS="
goto arg_next
:arg_fast
rem Debug settings are what make a rebuild quick, so --fast is the debug profile: sharing
rem target\debug with --debug means the two fill one build folder instead of two, and the
rem release build and the program it makes are left exactly as they are.
set "FAST=1"
set "PROFILE=debug"
set "PROFILE_FLAG="
goto arg_next
:arg_watch
set "WATCH=1"
goto arg_next
:arg_next
shift
goto parse
:parsed

> "%LOG%" echo PdfCraft build - %DATE% %TIME%
>> "%LOG%" echo Working folder: %ROOT%
>> "%LOG%" echo Arguments: %*
rem The exit code the run ends with, which :hold turns into what the window returns.
set "EXITCODE=0"

echo.
echo ==============================================================================
echo  PdfCraft Windows build  -  %KIND%, %PROFILE%
if defined FAST echo  Fast rebuild: debug settings, so this program runs slower than a release build.
if defined FAST echo  target\debug is shared with --debug, so the two never fill the disk twice.
if defined WATCH echo  Watch mode: after a successful build this window rebuilds as files change, until Ctrl+C.
echo ==============================================================================
rem A build.bat replaced while it runs: say so, and name the line that is not this file's. The
rem reload only shows when a line reached after the replacement differs, which is why the marker is
rem set at the top, before any step reads the disk again.
if not "%BUILD_SCRIPT_BEFORE%"=="%~f0" (
  echo  WARNING: build.bat was replaced while it ran. This window is running a mix of the old
  echo  script and the new one, so its steps may be wrong: for instance running tests where this
  echo  copy only builds. Close it and start build.bat again.
)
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

rem ---- craft-i18n, optional -------------------------------------------------------------------
rem The interface translations live in their own repository, at the commit craft-i18n.rev names: the
rem app looks its English strings up in them and falls back to English for any it is missing. Built
rem without them the interface is English only, which is what a build on this machine was showing.
if not defined WITH_I18N goto i18n_done
call :step "Fetching craft-i18n beside the repository, the interface translations"
if exist "%ROOT%\..\craft-i18n\locales" goto i18n_present
if exist "%ROOT%\craft-i18n\locales" goto i18n_present
rem The commit craft-i18n.rev names, so the interface matches this build's strings.
set "I18N_REV="
if exist "%ROOT%\craft-i18n.rev" set /p I18N_REV=<"%ROOT%\craft-i18n.rev"
if not defined I18N_REV echo     warning: craft-i18n.rev is missing, so the interface stays in English.
if not defined I18N_REV goto i18n_done
rem The clone and the checkout each answer once, into a flag: `if errorlevel 1 echo` sets
rem errorlevel itself, so a second `if errorlevel 1 goto` after it reads the echo's, not git's.
call git clone --filter=blob:none --no-checkout https://github.com/storytold/craft-i18n "%ROOT%\..\craft-i18n"
set "I18N_OK=1"
if errorlevel 1 set "I18N_OK="
if not defined I18N_OK echo     warning: craft-i18n could not be cloned; the interface stays in English.
if not defined I18N_OK goto i18n_done
call git -C "%ROOT%\..\craft-i18n" checkout --quiet %I18N_REV%
if errorlevel 1 echo     warning: craft-i18n has no commit %I18N_REV%; the interface stays in English.
:i18n_present
:i18n_done
set "CRAFT_I18N_DIR="
if exist "%ROOT%\..\craft-i18n\locales" set "CRAFT_I18N_DIR=%ROOT%\..\craft-i18n"
if exist "%ROOT%\craft-i18n\locales" set "CRAFT_I18N_DIR=%ROOT%\craft-i18n"
if defined CRAFT_I18N_DIR echo     craft-i18n:     %CRAFT_I18N_DIR%
if not defined CRAFT_I18N_DIR echo     craft-i18n:     none, so the interface is English only. Run build.bat without
if not defined CRAFT_I18N_DIR echo                     --no-i18n to fetch the translations.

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

rem ---- Cargo.lock -----------------------------------------------------------------------------
call :step "Checking Cargo.lock against the project files"
call :check_lock
if defined LOCKED_FAILED goto summary
set "LOCKED_FAILED="

rem ---- the OCR models ------------------------------------------------------------------------
if not defined FETCH_MODELS goto models_skipped
call :step "Checking the OCR models, which Scan and OCR needs"
rem Both files present is the whole answer: asking the downloader every run spends a minute
rem starting cargo xtask on a checkout that already has them.
if exist "%ROOT%\assets\models\text-detection.onnx" if exist "%ROOT%\assets\models\text-recognition.onnx" goto models_here
call :step "Fetching the OCR models, which Scan and OCR needs"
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
:models_here
echo     ok: both files are already in assets\models, so nothing is downloaded
call :model_sizes
goto models_done
:models_skipped
echo     models:         skipped as asked; Scan and OCR will find none.
:models_done

rem ---- build ----------------------------------------------------------------------------------
call :step "Building"
echo     a first build compiles the crates apps\pdfcraft uses and can take 10-25 minutes. Every 30
echo     seconds a line appears with the time so far and the last thing cargo said; all of it is in
echo     the log. Nothing is written into the source folders: the result is a program in
echo     "%TARGETDIR%\%PROFILE%", and it exists only once this step says it succeeded.
if /I "%KIND%"=="app" call :run_cargo build %PROFILE_FLAG% --locked -p pdfcraft
if /I "%KIND%"=="cli" call :run_cargo build %PROFILE_FLAG% --locked -p pdfcraft-cli
if /I "%KIND%"=="all" call :run_cargo build %PROFILE_FLAG% --locked -p pdfcraft -p pdfcraft-cli
if defined FAILED goto summary
goto built
:built
echo.
call :step "Built"
if defined WATCH goto watch_loop
if /I "%KIND%"=="app" call :report "%TARGETDIR%\%PROFILE%\pdfcraft.exe" "the desktop app"
if /I "%KIND%"=="cli" call :report "%TARGETDIR%\%PROFILE%\pdfcraft-cli.exe" "the command-line tool"
if /I "%KIND%"=="all" call :report "%TARGETDIR%\%PROFILE%\pdfcraft.exe" "the desktop app"
if /I "%KIND%"=="all" call :report "%TARGETDIR%\%PROFILE%\pdfcraft-cli.exe" "the command-line tool"
if not defined RUN_AFTER goto summary
if not exist "%TARGETDIR%\%PROFILE%\pdfcraft.exe" goto nothing_to_run
call :step "Starting the app"
echo     ^> "%TARGETDIR%\%PROFILE%\pdfcraft.exe"
start "" /D "%TARGETDIR%\%PROFILE%" "%TARGETDIR%\%PROFILE%\pdfcraft.exe"
rem Windows' own words when it cannot start a program, not a silent return to the prompt.
if errorlevel 1 echo     warning: Windows did not start it. Run it from Explorer, or by hand in a new window:
if errorlevel 1 echo              "%TARGETDIR%\%PROFILE%\pdfcraft.exe"
goto summary

:nothing_to_run
call :step "Starting the app"
call :fail "there is nothing to run at %TARGETDIR%\%PROFILE%\pdfcraft.exe" "The build reported no program, so --run has nothing to start. The lines above say why: look for a FAILED step, or build-log.txt."
goto summary

:check_done
call :step "Every prerequisite is present; nothing was built, as asked"
echo     run build.bat app to build, or build.bat --help for the options
goto summary

rem ===========================================================================================
rem  --watch: build once, then wait for a source file to change and build again.
rem
rem  cargo already rebuilds only what a change touched; this loop only saves starting it by
rem  hand, and reuses :run_cargo so the log, the progress lines and the error report are the
rem  same as a normal build. It ends on Ctrl+C, or when a build fails: a broken tree that keeps
rem  rebuilding every few seconds is worse than one that stops and says what is wrong.
rem ===========================================================================================
:watch_loop
if defined RUN_AFTER if not defined STARTED call :watch_start
echo.
call :step "Watching for a change to a source file"
if defined RUN_AFTER echo     --run is on: the app is closed and started again after each rebuild.
if not defined RUN_AFTER echo     the built program is not started; add --run to start it after each rebuild.
call :watch_mark
:watch_wait
rem Two seconds, the shortest wait ping can do without the countdown it prints.
ping -n 3 127.0.0.1 >nul 2>nul
call :watch_stamp
if "%WATCHED_AT%"=="%WATCHED_SOURCE%" goto watch_wait
rem A file that has only just changed may still be being written, and a build started then reads
rem half of it and fails. The reading that changed is kept, the tree is read once more, and the
rem change counts only when the two agree: one save, one build.
set "WATCHED_SEEN=%WATCHED_AT%"
ping -n 3 127.0.0.1 >nul 2>nul
call :watch_stamp
if not "%WATCHED_AT%"=="%WATCHED_SEEN%" goto watch_wait
echo.
echo ==============================================================================
echo  A source file changed at %TIME:~0,8%, so this builds what it touched.
echo ==============================================================================
set "FAILED="
set "FAILED_STEP="
if /I "%KIND%"=="app" call :run_cargo build %PROFILE_FLAG% --locked -p pdfcraft
if /I "%KIND%"=="cli" call :run_cargo build %PROFILE_FLAG% --locked -p pdfcraft-cli
if /I "%KIND%"=="all" call :run_cargo build %PROFILE_FLAG% --locked -p pdfcraft -p pdfcraft-cli
if defined FAILED goto watch_failed
if /I "%KIND%"=="app" call :report "%TARGETDIR%\%PROFILE%\pdfcraft.exe" "the desktop app"
if /I "%KIND%"=="cli" call :report "%TARGETDIR%\%PROFILE%\pdfcraft-cli.exe" "the command-line tool"
if /I "%KIND%"=="all" call :report "%TARGETDIR%\%PROFILE%\pdfcraft.exe" "the desktop app"
if /I "%KIND%"=="all" call :report "%TARGETDIR%\%PROFILE%\pdfcraft-cli.exe" "the command-line tool"
call :watch_start
goto watch_loop
:watch_failed
echo.
echo     the build failed, so watching stops here: a tree that keeps rebuilding a failure every
echo     few seconds is worse than one that waits. Fix what is above and run build.bat again.
goto summary

rem Start the app for --run, and only when it asks to: the first start happens once (STARTED, so
rem the first look does not start it twice), and each rebuild replaces the copy it started,
rem because a running app holds its own image and Windows cannot replace that file on disk.
:watch_start
if not defined RUN_AFTER exit /b 0
if /I "%KIND%"=="cli" exit /b 0
if not exist "%TARGETDIR%\%PROFILE%\pdfcraft.exe" exit /b 0
if defined STARTED taskkill /IM pdfcraft.exe /F >nul 2>nul
set "STARTED=1"
echo     ^> "%TARGETDIR%\%PROFILE%\pdfcraft.exe"
start "" /D "%TARGETDIR%\%PROFILE%" "%TARGETDIR%\%PROFILE%\pdfcraft.exe"
exit /b 0

rem The newest write time under crates and apps, and the file it belongs to. `dir /b /s /a-d`
rem lists every file in the folders given, newest first, so the first line is the answer and the
rem loop only has to keep it. A timestamp has one-second resolution, which is why the file name
rem travels with it: two files written in the same second still compare differently.
:watch_stamp
set "WATCHED_AT="
set "WATCHED_NEW="
for /f "usebackq delims=" %%L in (`dir /b /s /a-d /o-d "%ROOT%\crates\*.rs" "%ROOT%\apps\*.rs" "%ROOT%\crates\*.toml" "%ROOT%\apps\*.toml" 2^>nul`) do (
  if not defined WATCHED_NEW set "WATCHED_NEW=%%L"
  if not defined WATCHED_AT set "WATCHED_AT=%%~tL"
)
if defined WATCHED_NEW set "WATCHED_AT=%WATCHED_AT% %WATCHED_NEW%"
exit /b 0

rem What the tree looked like once the build finished: the first change is measured from here.
:watch_mark
call :watch_stamp
set "WATCHED_SOURCE=%WATCHED_AT%"
exit /b 0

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
rem One read of the answer: `if errorlevel 1 echo` sets errorlevel itself, so a second test
rem after it asks about the echo, not about vcvars64.
if errorlevel 1 (
  echo     note: vcvars64.bat failed; building with whatever this shell has
  exit /b 0
)
echo     ok: the C++ compiler and linker are on PATH
exit /b 0

rem One cargo command, run in the background so the screen can say it is still going.
rem
rem cargo writes straight into build-log.txt, as it always did, so the log is complete and holds
rem every line cargo printed, the `!` in a quoted Rust snippet included. While it runs, build.bat
rem prints a line every five seconds with the elapsed time and the size of the log: that is the
rem sign of life a still screen cannot give. When it ends, the lines that explain a failure are
rem printed, so nothing has to be opened to see what went wrong.
rem
rem Why not show cargo's lines as they arrive? Every way of doing that in a batch file costs
rem something: a pipe cannot carry `!` through for /f, a second copy of the log can feed itself,
rem and `tee` is not a Windows program. A build that never loses its output beats one that shows
rem every line but sometimes goes quiet, so the log is the record and the heartbeat is the sign.
:run_cargo
echo.
echo     ^> cargo %*   (started %TIME:~0,8%; the log gets every line)
>> "%LOG%" echo.
>> "%LOG%" echo ^> cargo %*   (started %TIME:~0,8%)
set "STATUS=%TEMP%\pdfcraft-cargo-status.txt"
set "HELPER=%TEMP%\pdfcraft-cargo.cmd"
del "%STATUS%" >nul 2>nul
> "%HELPER%" echo @echo off
>> "%HELPER%" echo cargo %* ^>^> "%LOG%" 2^>^&1
>> "%HELPER%" echo ^> "%STATUS%" echo %%errorlevel%%
start "" /b cmd /c ""%HELPER%""
call :watch_cargo
set "WATCH=%errorlevel%"
set "CODE=1"
if exist "%STATUS%" set /p CODE=<"%STATUS%"
del "%HELPER%" >nul 2>nul
del "%STATUS%" >nul 2>nul
if not "%WATCH%"=="0" echo     note: gave up waiting for cargo after six hours; the log says how far it got.
if "!CODE!"=="0" goto run_cargo_ok
set "FAILED=1"
set "FAILED_STEP=cargo %*"
findstr /I /C:"because --locked was passed" "%LOG%" >nul 2>nul
if not errorlevel 1 echo     note: Cargo.lock no longer matches the Cargo.toml files; delete Cargo.lock and run build.bat again
echo.
echo     FAILED: cargo %*  -  exit code !CODE!
echo     ----------------------------------------------------------------
call :show_errors
call :hint
exit /b 1
:run_cargo_ok
echo     ok: cargo %*   (finished at %TIME:~0,8%)
>> "%LOG%" echo     ok: cargo %*   (finished at %TIME:~0,8%)
exit /b 0

rem Until the background cargo writes its exit code: every 30 seconds a line with the elapsed
rem time, the size of the log and the last line cargo wrote, so the screen always shows what the
rem build is doing right now instead of a still picture. 4320 looks are six hours, after which
rem cargo is treated as wedged rather than waited on.
:watch_cargo
set "TICKS=0"
set "QUIET=0"
set "LASTSIZE=-1"
:watch_cargo_loop
if exist "%STATUS%" exit /b 0
ping -n 6 127.0.0.1 >nul 2>nul
set /a TICKS+=1
set /a QUIET+=1
if !TICKS! GEQ 4320 exit /b 1
if !QUIET! LSS 6 goto watch_cargo_loop
set "QUIET=0"
call :elapsed
set "SIZE=0"
for %%F in ("%LOG%") do set /a SIZE=%%~zF/1024
echo     ... !CLOCK! so far, the log is !SIZE! KB; cargo last said:
call :last_line "%LOG%"
rem A release build spends minutes inside one crate and prints nothing meanwhile, so the same
rem size twice is normal; minutes of the same size is what a stuck build also looks like. Say it
rem once, naming the crate, instead of repeating the line with no explanation.
if not !SIZE! == !LASTSIZE! goto watch_cargo_moved
if !TICKS! LSS 24 goto watch_cargo_loop
echo       (the log has not grown for !MINS! min; the crate above is still compiling)
goto watch_cargo_loop
:watch_cargo_moved
set "LASTSIZE=!SIZE!"
goto watch_cargo_loop

rem Set %CLOCK% to the minutes and seconds the wait has taken, as m:ss, and %MINS% to the whole
rem minutes. Five seconds a look.
:elapsed
set /a SECS=TICKS*5
set /a MINS=SECS/60
set /a SS=SECS-MINS*60
if !SS! LSS 10 set "SS=0!SS!"
set "CLOCK=!MINS!:!SS!"
exit /b 0

rem Print the last line of %1, indented under the line above, to show what a background command
rem is doing. findstr numbers the lines, so the last one is the last with a number; the numbered
rem form also keeps blank lines out of the way. Nothing at all is printed when the file is empty,
rem so the screen does not claim cargo said something when it has not started.
:last_line
if not exist "%~1" exit /b 0
set "LASTLINE="
for /f "usebackq delims=" %%L in (`findstr /N "^" "%~1"`) do set "LASTLINE=%%L"
if not defined LASTLINE exit /b 0
set "LASTLINE=!LASTLINE:*:=!"
if not defined LASTLINE exit /b 0
echo       !LASTLINE!
exit /b 0

rem The OCR models. `cargo xtask models` downloads through curl, which prints nothing while it
rem transfers when its output is not a terminal, so the step would otherwise sit silent for
rem minutes. It runs in the background here and every ten seconds prints how far the files it is
rem writing have come: a size that moves is the proof that it is downloading, not hung.
:fetch_models
echo     two files from ocrs-models.s3-accelerate.amazonaws.com, about 60 MB together:
echo       text-detection.onnx    finds the words on a page image
echo       text-recognition.onnx  reads them
echo     ^> cargo xtask models   (started %TIME:~0,8%; this can take a few minutes)
>> "%LOG%" echo.
>> "%LOG%" echo ^> cargo xtask models   (started %TIME:~0,8%)
set "MSTATUS=%TEMP%\pdfcraft-models-status.txt"
set "MHELPER=%TEMP%\pdfcraft-models.cmd"
del "%MSTATUS%" >nul 2>nul
> "%MHELPER%" echo @echo off
>> "%MHELPER%" echo cargo xtask models ^>^> "%LOG%" 2^>^&1
>> "%MHELPER%" echo ^> "%MSTATUS%" echo %%errorlevel%%
start "" /b cmd /c ""%MHELPER%""
call :watch_models
set "MGAVE=%errorlevel%"
set "MCODE=1"
if exist "%MSTATUS%" set /p MCODE=<"%MSTATUS%"
del "%MHELPER%" >nul 2>nul
del "%MSTATUS%" >nul 2>nul
if not "%MGAVE%"=="0" goto fetch_models_gaveup
if not "%MCODE%"=="0" goto fetch_models_failed
echo     ok: cargo xtask models finished   (finished at %TIME:~0,8%)
>> "%LOG%" echo     ok: cargo xtask models finished (finished at %TIME:~0,8%)
exit /b 0
:fetch_models_gaveup
echo     note: gave up waiting after half an hour without progress. The download may still be
echo     running, so the build carries on; run cargo xtask models again to be sure.
>> "%LOG%" echo     note: gave up waiting for cargo xtask models after half an hour
exit /b 1
:fetch_models_failed
echo     note: cargo xtask models ended with an error, and the log says why. Check that cargo
echo     runs at all (cargo --version) and that the network works, then run it by hand.
exit /b 1

rem Wait for cargo xtask models, printing the size of each file it is writing every ten seconds.
rem It ends when the helper writes the status file, or after half an hour with nothing arriving.
:watch_models
set "MWAITS=0"
set "MLAST=-1"
:watch_models_loop
if exist "%MSTATUS%" exit /b 0
ping -n 11 127.0.0.1 >nul 2>nul
set /a MWAITS+=1
if !MWAITS! GEQ 180 exit /b 1
set "MTOTAL=0"
set "MWRITING="
for %%F in ("%ROOT%\assets\models\*.part") do (
  set "MWRITING=1"
  set "MKILO=0"
  for %%B in ("%%~fF") do set /a MKILO=%%~zB/1024
  for %%B in ("%%~fF") do set /a MTOTAL+=%%~zB
  echo     downloading %%~nxF  !MKILO! KB so far
)
if defined MWRITING goto watch_models_moved
echo     ... no bytes yet: curl is quiet until it starts writing
if exist "%ROOT%\assets\models\text-detection.onnx" echo     ... text-detection.onnx is already here, so the second file is next
goto watch_models_loop
:watch_models_moved
rem A size that moved means the download is alive, so the half-hour clock starts again.
if not "!MTOTAL!"=="!MLAST!" set /a MWAITS=0
set "MLAST=!MTOTAL!"
goto watch_models_loop

rem The OCR models, with their size, as a check that a fetch really produced them.
:model_sizes
set "MDIR=%ROOT%\assets\models"
if not exist "%MDIR%\text-detection.onnx" goto model_sizes_partial
if not exist "%MDIR%\text-recognition.onnx" goto model_sizes_partial
for %%F in ("%MDIR%\text-detection.onnx" "%MDIR%\text-recognition.onnx") do (
  set "MBYTES=0"
  for %%B in ("%%~fF") do set "MBYTES=%%~zB"
  set /a MKILO=!MBYTES!/1024
  echo     ok: assets\models\%%~nxF  !MKILO! KB
)
exit /b 0
:model_sizes_partial
echo     note: assets\models does not hold both model files
exit /b 0

rem The builds run with --locked, which fails in a second when Cargo.lock no longer matches the
rem Cargo.toml files: a dependency was added, removed or moved. That happens routinely after a
rem merge, and the error ("cannot update the lock file ... because --locked was passed") is not
rem something to hand to someone who just wants the app built. So the lock is checked and repaired
rem here first, and if that cannot be done the run says what to type instead of stopping later.
:check_lock
if not exist "%ROOT%\Cargo.lock" goto lock_missing
rem Both cargo probes print their own message into the probe file, which :show_log_tail_cargo
rem then prints: what cargo thought was wrong is more use than a summary of it.
set "LOCKERR=%TEMP%\pdfcraft-lock-probe.txt"
> "%LOCKERR%" echo.
rem cargo metadata reads every Cargo.toml and the lock without building anything.
cargo metadata --locked --format-version 1 >nul 2>> "%LOCKERR%"
if not errorlevel 1 goto lock_ok
findstr /I /C:"because --locked was passed" "%LOCKERR%" >nul 2>nul
if errorlevel 1 goto lock_other_error
echo     the lock is out of date with the Cargo.toml files, so cargo cannot build with --locked
echo     ... updating Cargo.lock; this only writes the lock, it builds nothing and needs no network
cargo metadata --format-version 1 >nul 2>> "%LOG%"
if errorlevel 1 goto lock_update_failed
echo     ok: Cargo.lock updated
>> "%LOG%" echo     ok: Cargo.lock updated for the Cargo.toml files
del "%LOCKERR%" >nul 2>nul
exit /b 0
:lock_update_failed
del "%LOCKERR%" >nul 2>nul
set "LOCKED_FAILED=1"
set "FAILED=1"
set "FAILED_STEP=updating Cargo.lock"
echo.
echo     FAILED: Cargo.lock is out of date and cargo could not update it.
echo     Run this once by hand, then run build.bat again:
echo         cargo metadata --format-version 1
echo     If that reports a package it cannot find, the network or a proxy is the problem.
call :show_log_tail_cargo
exit /b 1
:lock_other_error
echo     warning: cargo could not read the project files; the build below will say why
call :show_log_tail_cargo
del "%LOCKERR%" >nul 2>nul
exit /b 0
:lock_missing
echo     there is no Cargo.lock, so cargo writes one while it builds
>> "%LOG%" echo     note: Cargo.lock is missing; cargo will write one
exit /b 0
:lock_ok
echo     ok: Cargo.lock matches the Cargo.toml files
del "%LOCKERR%" >nul 2>nul
exit /b 0

rem What cargo said about the lock, in %LOCKERR%, and whether the file exists at all.
:show_log_tail_cargo
if not exist "%LOCKERR%" exit /b 0
call :tail "%LOCKERR%" 12
exit /b 0

rem The lines of the log that explain a failure. :tail prints them without delayed expansion, so
rem the `!` in cargo's quoted Rust code arrives intact.
:show_errors
if not exist "%LOG%" exit /b 0
rem A compiler error starts its line with "error" or "warning"; " --> file:line" names where it is.
rem Matching loose words such as "linker" or "error" anywhere pulled in step headers and notes,
rem which is how a run once printed its own progress lines instead of the reason it failed.
findstr /R /I /C:"^error" /C:"^warning:" /C:"^  -->" /C:"^panicked at" /C:"could not compile" /C:"CMake Error" /C:"LINK :" /C:"No space left" "%LOG%" > "%TEMP%\pdfcraft-build-errors.txt" 2>nul
if exist "%TEMP%\pdfcraft-build-errors.txt" call :tail "%TEMP%\pdfcraft-build-errors.txt" 24
if exist "%TEMP%\pdfcraft-build-errors.txt" del "%TEMP%\pdfcraft-build-errors.txt" >nul 2>nul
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
findstr /I /C:"because --locked was passed" "%LOG%" >nul 2>nul
if not errorlevel 1 echo     Hint: Cargo.lock no longer matches the Cargo.toml files. Delete Cargo.lock and run build.bat again; it writes a fresh one.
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
for /f "tokens=1" %%T in ("%TIME%") do echo ==^> %~1   [started %%T]
for /f "tokens=1" %%T in ("%TIME%") do >> "%LOG%" echo ==^> %~1   [started %%T]
exit /b 0

:fail
set "FAILED=1"
set "FAILED_STEP=%~1"
echo.
echo     FAILED: %~1
echo     %~2
>> "%LOG%" echo FAILED: %~1 - %~2
exit /b 1

rem Where the program is when it is there, and a plain sentence when it is not, so nothing in
rem the summary names a file to double-click that does not exist. %3 follows the path (--help
rem for the CLI); this is printed for people, not run as a command.
:run_line
if not exist "%~1" echo  Not built yet: there is no file at "%~1", so there is nothing to open
if not exist "%~1" exit /b 0
if "%~3"=="" echo  %~2"%~1"
if not "%~3"=="" echo  %~2"%~1"%~3
exit /b 0

:report
rem The file's name, place, size and time: a copy left from an earlier build is told apart from
rem the one this run wrote, and a path Windows would not find is shown as it is.
if not exist "%~1" echo     warning: %~1 was not produced
if not exist "%~1" exit /b 0
for %%S in ("%~1") do echo     ok: %~2 - %%~fS  (%%~zS bytes, written %%~tS)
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
rem A program's path is printed only when there is a program there: a path to a file that was
rem never built is something to double-click and get "Windows cannot find ..." from.
if /I "%KIND%"=="app" call :run_line "%TARGETDIR%\%PROFILE%\pdfcraft.exe" "Run it:  " ""
if /I "%KIND%"=="cli" call :run_line "%TARGETDIR%\%PROFILE%\pdfcraft-cli.exe" "Try it:  " " --help"
if /I "%KIND%"=="all" call :run_line "%TARGETDIR%\%PROFILE%\pdfcraft.exe" "App:     " ""
if /I "%KIND%"=="all" call :run_line "%TARGETDIR%\%PROFILE%\pdfcraft-cli.exe" "CLI:     " " --help"
if /I "%KIND%"=="check" echo  Every prerequisite is present.
echo  Log:     %LOG%
echo ==============================================================================
set "EXITCODE=0"
goto hold

:summary_failed
echo ==============================================================================
echo  The build did NOT finish.
echo  Failed step: %FAILED_STEP%
echo  Full log:    %LOG%
echo ==============================================================================
if not exist "%LOG%" goto summary_end
call :tail "%LOG%" 25
:summary_end
if /I "%KIND%"=="check" echo  Fix what the log shows, then run build.bat check again.
if /I "%KIND%"=="app" echo  Fix what the log shows, then run build.bat again.
echo ==============================================================================
set "EXITCODE=1"
goto hold

rem The last thing build.bat does. A window opened by double-clicking closes the instant the
rem script ends and takes the reason for a failure with it, so the window waits for a key.
rem
rem The prompt is in English on purpose: the rest of build.bat's output is English, and a Polish
rem prompt would come out as question marks on a console with the wrong code page.
rem PDFCRAFT_NO_PAUSE=1 makes the run end by itself, for a test or an unattended machine.
:hold
echo.
if defined PDFCRAFT_NO_PAUSE goto hold_end
if defined PDFCRAFT_BUILD_WINDOW if defined HELD > "%HELD%" echo held
rem One key, not a question: choice would need a Y or N from the keyboard, and pressing anything
rem else would leave this window waiting for a letter it never explains. pause takes any key, and
rem a key pressed during the run is not swallowed, so the window cannot walk past it.
echo Press any key to close this window.
pause >nul
:hold_end
rem No endlocal: the exit code has to survive it, and this is the end of the script anyway.
exit /b %EXITCODE%

:usage
echo.
echo  build.bat - build PdfCraft on Windows, checking the prerequisites first.
echo.
echo  Usage: build.bat [app^|cli^|all^|check] [--debug^|--release] [options]
echo.
echo    app              the desktop app, the default
echo    cli              the command-line tool, pdfcraft-cli
echo    all              app and cli
echo    check            check the prerequisites only; build nothing
echo.
echo    --debug          a debug build: faster to compile, slower to run
echo    --release        a release build, the default
echo    --run            start the app when the build succeeds
echo    --with-fonts     clone craft-fonts beside the repository first, for the Japanese faces
echo    --with-i18n      clone craft-i18n beside the repository (the default): 36 languages,
echo                     Polish among them
echo    --no-i18n        English only; a little quicker to build
echo    --install-deps   install missing prerequisites with winget, without asking
echo    --no-models      skip fetching the OCR models
echo    --fast           compile quickly: debug settings, no LTO, many codegen units; the app
echo                     runs slower and target\debug is shared with --debug
echo    --watch          keep rebuilding as source files change, until Ctrl+C
echo    --help           this text
echo.
echo  docs\building.md has the same steps by hand and what each error means.
echo.
set "EXITCODE=0"
goto hold
