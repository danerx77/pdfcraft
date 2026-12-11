@echo off
setlocal EnableExtensions EnableDelayedExpansion
rem ===========================================================================================
rem  build-menu.bat - build PdfCraft by picking what to build, and hand the run to build.bat.
rem
rem  For a double-click: it asks what to build, at which optimisation, in which languages, and
rem  whether to run the result, then starts build.bat with the answers. Picking an answer runs the
rem  same script a typed command would, so the two never drift apart.
rem
rem  Usage:  build-menu.bat [what] [--debug|--release] [--run] [--with-i18n|--no-i18n]
rem                        [--no-pause] [build.bat options]
rem
rem    what             app (default), cli, all, tests, or check
rem    --debug          a debug build: faster to compile, slower to run
rem    --release        a release build (the default)
rem    --run            start the app when the build succeeds
rem    --no-i18n        English only: a little quicker to build, and Polish is left out
rem    --with-i18n      the interface in all 36 languages (the default), Polish among them
rem    --no-pause       end without the "press any key" at the end, as a script wants
rem    --help           this text
rem
rem  Anything else (--with-fonts, --install-deps, --no-models) goes to build.bat as it is. Every
rem  question is skipped when the answer is given on the command line, so a script asks for what it
rem  wants and waits for nothing.
rem
rem  See docs\building.md for the same steps by hand.
rem ===========================================================================================

set "ROOT=%~dp0"
if "%ROOT:~-1%"=="\" set "ROOT=%ROOT:~0,-1%"
set "WHAT="
set "PROFILE="
set "RUN_AFTER="
set "NO_PAUSE="
set "EXTRA="
set "I18N="

:parse
if "%~1"=="" goto parsed
rem Each test wraps its command in parentheses: `if cond cmd1 & cmd2` runs cmd2 whatever the
rem condition said, which here would shift past an option it did not take.
if /I "%~1"=="--help"     goto usage
if /I "%~1"=="-h"         goto usage
if /I "%~1"=="/?"         goto usage
if /I "%~1"=="--no-pause" ( set "NO_PAUSE=1" & shift & goto parse )
if /I "%~1"=="app"        ( set "WHAT=app" & shift & goto parse )
if /I "%~1"=="cli"        ( set "WHAT=cli" & shift & goto parse )
if /I "%~1"=="all"        ( set "WHAT=all" & shift & goto parse )
if /I "%~1"=="test"       ( set "WHAT=tests" & shift & goto parse )
if /I "%~1"=="tests"      ( set "WHAT=tests" & shift & goto parse )
if /I "%~1"=="check"      ( set "WHAT=check" & shift & goto parse )
if /I "%~1"=="--debug"    ( set "PROFILE=debug" & shift & goto parse )
if /I "%~1"=="--release"  ( set "PROFILE=release" & shift & goto parse )
if /I "%~1"=="--run"      ( set "RUN_AFTER=1" & shift & goto parse )
rem The language answer is build.bat's own option, so it is passed on as it stands and the language
rem question is not asked: a run that says what it wants waits for nothing.
if /I "%~1"=="--no-i18n"   ( set "I18N=given" & set "EXTRA=%EXTRA% --no-i18n" & shift & goto parse )
if /I "%~1"=="--with-i18n" ( set "I18N=given" & set "EXTRA=%EXTRA% --with-i18n" & shift & goto parse )
rem Everything else is build.bat's, kept in order.
set "EXTRA=%EXTRA% %~1"
shift
goto parse
:parsed

echo.
echo ==============================================================================
echo  PdfCraft - what shall I build?
echo ==============================================================================
echo.
echo   1  The desktop app            apps\pdfcraft          (the usual choice)
echo   2  The app, debug             faster to compile, slower to run
echo   3  The command-line tool      apps\pdfcraft-cli      (pdfcraft-cli.exe)
echo   4  Both                       app and cli
echo   5  Everything, and run it     the app, then start it
echo   6  The tests                  build-test.bat: cargo test --workspace
echo   7  Check the prerequisites    builds nothing
echo   8  The app, fast             quick to compile, slower to run (shares target\debug)
echo   9  Watch and rebuild         the app, rebuilt as you save files; Ctrl+C ends it
echo   0  Leave it
echo.
echo  The interface is built in 36 languages, Polish among them: the next question asks whether to
echo  keep them all or build English only.

if not defined WHAT goto ask_what
goto have_what

:ask_what
set "PICK="
set /p "PICK=Your choice [1-9, 0 to leave; Enter is 1]: "
if not defined PICK ( set "WHAT=app" & goto have_what )
if "%PICK%"=="0" goto nothing
if "%PICK%"=="1" ( set "WHAT=app" & goto have_what )
if "%PICK%"=="2" ( set "WHAT=app" & set "PROFILE=debug" & goto have_what )
if "%PICK%"=="3" ( set "WHAT=cli" & goto have_what )
if "%PICK%"=="4" ( set "WHAT=all" & goto have_what )
if "%PICK%"=="5" ( set "WHAT=app" & set "RUN_AFTER=1" & goto have_what )
if "%PICK%"=="6" ( set "WHAT=tests" & goto have_what )
if "%PICK%"=="7" ( set "WHAT=check" & goto have_what )
if "%PICK%"=="8" ( set "WHAT=app" & set "FAST=1" & set "PROFILE=debug" & goto have_what )
if "%PICK%"=="9" ( set "WHAT=app" & set "WATCH=1" & set "PROFILE=debug" & goto have_what )
echo  "%PICK%" is not one of the numbers; type a number from 0 to 9.
goto ask_what

:have_what
rem A profile is asked for only where it means something, and only when it was not given. A check
rem builds nothing, so it asks about neither the profile nor the languages.
if /I "%WHAT%"=="check" goto run_check
if /I "%WHAT%"=="tests" goto ask_i18n
if defined PROFILE goto ask_i18n

echo.
echo   1  Release   the default: slower to compile, much faster to use
echo   2  Debug     faster to compile, slower to use, with the assertions on
echo.
set "PICK="
set /p "PICK=Build profile [1-2, Enter is 1]: "
if not defined PICK ( set "PROFILE=release" & goto ask_i18n )
if "%PICK%"=="1" ( set "PROFILE=release" & goto ask_i18n )
if "%PICK%"=="2" ( set "PROFILE=debug" & goto ask_i18n )
echo  "%PICK%" is not 1 or 2; release it is.
set "PROFILE=release"

:ask_i18n
rem Polish is in the catalogs, so a build with them starts in Polish; without them the interface is
rem English only and builds a little quicker. Both are build.bat's --with-i18n and --no-i18n, which
rem this hands on, so the scripts describe one behaviour and not two.
if defined I18N goto run
echo.
echo   1  All 36 languages   the default: Polish among them, and the build fetches the catalogs
echo   2  English only       a little quicker to build, and no Polish
echo.
set "PICK="
set /p "PICK=Interface languages [1-2, Enter is 1]: "
if not defined PICK ( set "I18N=all" & goto run )
if "%PICK%"=="1" ( set "I18N=all" & goto run )
if "%PICK%"=="2" ( set "I18N=off" & goto run )
echo  "%PICK%" is not 1 or 2; all 36 languages it is.
set "I18N=all"
goto run

:run_check
set "ARGS=check"
if defined NO_PAUSE set "PDFCRAFT_NO_PAUSE=1"
echo.
echo  Running:  build.bat %ARGS%%EXTRA%
echo.
call "%ROOT%\build.bat" %ARGS%%EXTRA%
goto done

:run
rem The tests have a script of their own (build-test.bat), and it takes build.bat's options.
if /I "%WHAT%"=="tests" goto run_tests
set "ARGS="
if /I not "%WHAT%"=="app" set "ARGS=%WHAT%"
rem --fast and --watch already mean debug settings and share target\debug, so the profile is
rem not asked for again and --debug is not added on top of them.
if defined FAST set "ARGS=%ARGS% --fast"
if defined WATCH set "ARGS=%ARGS% --watch"
if not defined FAST if /I "%PROFILE%"=="debug" set "ARGS=%ARGS% --debug"
if defined RUN_AFTER set "ARGS=%ARGS% --run"
if "%I18N%"=="off" set "ARGS=%ARGS% --no-i18n"
if "%I18N%"=="all" set "ARGS=%ARGS% --with-i18n"
if defined NO_PAUSE set "PDFCRAFT_NO_PAUSE=1"
echo.
echo  Running:  build.bat %ARGS%%EXTRA%
echo.
call "%ROOT%\build.bat" %ARGS%%EXTRA%
goto done

:run_tests
set "ARGS="
if /I "%PROFILE%"=="debug" set "ARGS=--debug"
rem The tests read the catalogs too, so the language answer goes to build-test.bat, which hands it
rem to build.bat as it stands.
if "%I18N%"=="off" set "ARGS=%ARGS% --no-i18n"
if "%I18N%"=="all" set "ARGS=%ARGS% --with-i18n"
if defined NO_PAUSE set "PDFCRAFT_NO_PAUSE=1"
echo.
echo  Running:  build-test.bat %ARGS%%EXTRA%
echo.
call "%ROOT%\build-test.bat" %ARGS%%EXTRA%
goto done

:nothing
echo.
echo  Nothing built.
echo.
goto done

:done
rem The scripts waited for their own key, so this window closes with their exit code; asking not
rem to wait passed PDFCRAFT_NO_PAUSE down to them.
exit /b %ERRORLEVEL%

:usage
echo.
echo  build-menu.bat - build PdfCraft by picking what to build.
echo.
echo  Usage: build-menu.bat [app^|cli^|all^|tests^|check] [--debug^|--release] [--run] [--no-pause]
echo.
echo    app              the desktop app, the default
echo    cli              the command-line tool, pdfcraft-cli
echo    all              app and cli
echo    tests            build and run the workspace tests (build-test.bat)
echo    check            check the prerequisites only; build nothing
echo.
echo    --debug          a debug build: faster to compile, slower to run
echo    --release        a release build, the default
echo    --run            start the app when the build succeeds
echo    --no-i18n        English only: a little quicker to build, and Polish is left out
echo    --with-i18n      the interface in all 36 languages (the default), Polish among them
echo    --no-pause       end without the "press any key", as a script wants
echo    --help           this text
echo.
echo  Any answer given here skips its question, so a script asks for what it wants and waits for
echo  nothing:  build-menu.bat app --debug --no-pause
echo.
echo  Other options (--with-fonts, --install-deps, --no-models) go to build.bat.
echo.
exit /b 0
