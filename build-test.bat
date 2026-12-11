@echo off
setlocal EnableExtensions
rem ===========================================================================================
rem  build-test.bat - build PdfCraft and run its tests on Windows.
rem
rem  build.bat builds the app and never runs a test; this script runs the tests and nothing else.
rem  The work, the prerequisite checks, the log (build-log.txt) and the window that waits for a key
rem  are build.bat's: this script only picks the tests' mode for it, so the two runs stay separate.
rem
rem  Usage:  build-test.bat [options]
rem
rem    --debug          a debug build: faster to compile, slower to run
rem    --release        a release build (the default)
rem    --with-fonts     clone craft-fonts beside the repository first, for the Japanese faces
rem    --with-i18n      clone craft-i18n beside the repository (the default): 36 languages
rem    --no-i18n        English only; a little quicker to build
rem    --install-deps   install missing prerequisites with winget, without asking
rem    --no-models      skip fetching the OCR models
rem    --fast           compile the tests quickly: debug settings, no LTO, many codegen units
rem    --help           this text
rem
rem  The tests are the whole workspace (cargo test --workspace --no-fail-fast), so a few of them
rem  need inputs a source checkout may not have: the OCR models (below), a craft-i18n checkout for
rem  the translated-interface tests, and craft-fonts for the scripts' faces. A test whose input is
rem  missing says so on its own line ("skipped: ...") instead of failing.
rem
rem  See docs\building.md for the same steps by hand.
rem ===========================================================================================

rem The help is this script's, not build.bat's: build.bat would describe the build kinds.
if /I "%~1"=="--help" goto usage
if /I "%~1"=="-h" goto usage
if /I "%~1"=="/?" goto usage

rem build.bat opens a window of its own to hold the results, unless this marker says a window is
rem already holding them: this one is, and keeps the key press at the end.
set "PDFCRAFT_BUILD_WINDOW=1"
call "%~dp0build.bat" test %*
set "CODE=%ERRORLEVEL%"
exit /b %CODE%

:usage
echo.
echo  build-test.bat - build PdfCraft and run its tests on Windows.
echo.
echo  Usage: build-test.bat [--debug^|--release] [options]
echo.
echo    --debug          a debug build: faster to compile, slower to run
echo    --release        a release build, the default
echo    --with-fonts     clone craft-fonts beside the repository first, for the Japanese faces
echo    --with-i18n      clone craft-i18n beside the repository (the default): 36 languages
echo    --no-i18n        English only; a little quicker to build
echo    --install-deps   install missing prerequisites with winget, without asking
echo    --no-models      skip fetching the OCR models
echo    --fast           compile the tests quickly: debug settings, no LTO, many codegen units
echo    --help           this text
echo.
echo  build.bat alone builds the app and runs no tests.
echo.
echo  docs\building.md has the same steps by hand and what each error means.
echo.
exit /b 0
