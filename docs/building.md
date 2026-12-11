# Building PdfCraft from source

This page is the step-by-step recipe: what to install, the commands that build and run the app,
and what to do when a build fails. `AGENTS.md` holds the rules for changes and
`docs/development.md` the environment variables and log locations a build's app reads.

- [What you need](#what-you-need)
- [Windows: `build.bat`](#windows-buildbat)
- [macOS and Linux](#macos-and-linux)
- [What a build produces](#what-a-build-produces)
- [Optional build inputs](#optional-build-inputs)
- [Errors you are likely to meet](#errors-you-are-likely-to-meet)
- [Where the app writes its log](#where-the-app-writes-its-log)
- [Checks before a pull request](#checks-before-a-pull-request)

## What you need

| | Windows | macOS | Linux / FreeBSD |
|---|---|---|---|
| Rust | 1.95 or newer (rustc, cargo) | same | same |
| C/C++ compiler | Visual Studio 2022 Build Tools, "Desktop development with C++" | Xcode Command Line Tools (`xcode-select --install`) | `build-essential` (gcc, g++, make) |
| CMake | yes, on `PATH` (the Visual Studio installer ships one) | `brew install cmake` | `cmake` from the package manager |
| Git | yes | yes | yes |
| Network | the first build downloads crates from crates.io and the pinned `storytold` git dependencies | same | same |

Rust 1.95 is what the workspace's `rust-version` asks for: the UI crate and its `egui` and
`craft-ui` dependencies need it. `rustup` installs it and keeps it current:

```sh
rustup toolchain install stable
rustup default stable
rustup update
```

### Linux packages

Debian and Ubuntu:

```sh
sudo apt install build-essential cmake git pkg-config \
  libxkbcommon-dev libwayland-dev libx11-dev libxrandr-dev libxi-dev libgl1-mesa-dev \
  libgtk-3-dev libxkbcommon-x11-0
```

Fedora:

```sh
sudo dnf install gcc gcc-c++ make cmake git \
  libxkbcommon-devel wayland-devel libX11-devel libXrandr-devel libXi-devel mesa-libGL-devel \
  gtk3-devel
```

The X11 and Wayland development packages are needed to *build* the window; running a release
build needs only the runtime libraries. CI uses exactly these, on `ubuntu-24.04`
(`.github/workflows/ci.yml`).

## Windows: `build.bat`

`build.bat` in the repository root does the whole setup and build, and reports the exact line a
failure came from. It checks every prerequisite, and, with your permission, installs the missing
ones with `winget` (Rust through rustup, Visual Studio Build Tools, CMake and Git). It also:

- starts an elevated `cargo` if the Visual Studio environment is missing from your shell;
- fetches the OCR models with `cargo xtask models` (Scan & OCR needs them; the download is
  skipped when they are already in `assets/models`);
- checks out `craft-fonts` beside the repository on request, for the Japanese interface and
  Japanese text in edited PDFs (optional; the app builds and runs without it);
- writes a full transcript to `build-log.txt` and, when a step fails, prints the lines of it that
  explain the failure;
- checks `Cargo.lock` against the `Cargo.toml` files before building, and updates the lock when a
  merge left a dependency added or moved (`--locked` would otherwise stop the build at once);
- can build the release app, the CLI, the tests, or just check the prerequisites;
- keeps its window open when it ends, so a failure can be read rather than glimpsed.

Every step header carries the time it started, and a long step prints a line every 30 seconds with
the time so far, the size of the log and the last line cargo wrote — so the screen names the crate
being compiled and a quiet stretch is visibly a quiet stretch, not a hang. cargo's own output, one
line per crate compiled and each test binary's results, goes to `build-log.txt`; the screen shows
the heartbeat, and the log is always complete.

The OCR model download cannot show a percentage: `cargo xtask models` fetches through `curl`,
which reports no progress when it is not writing to a terminal. `build.bat` runs that fetch in the
background and prints the size of the file being written every ten seconds instead, then the size
of each finished model. A minute or two on the same size is a slow line, not a hang; after half an
hour with nothing arriving it stops waiting and the build carries on without the models.

The window ends with `Press any key to close this window`, and the exit code is the one the build
had: 0 when it worked, 1 when it did not, also when Windows itself reported an error that
`build.bat` never saw. Two settings change that, for scripts and unattended machines:

| Variable | Effect |
|---|---|
| `PDFCRAFT_NO_PAUSE=1` | end without waiting for a key, as a build server wants |
| `--in-window` | what `build.bat` passes to its own copy inside `cmd /c`; not for use by hand |

```bat
build.bat                     :: release desktop app (apps\pdfcraft) + OCR models
build.bat app --debug         :: a debug build, faster to link, slower to run
build.bat all                 :: app and pdfcraft-cli
build.bat check               :: prerequisites only, installs nothing
build.bat --install-deps      :: install missing prerequisites with winget, then build
build.bat --with-fonts        :: clone craft-fonts beside the repo first (a git clone)
build.bat --with-i18n         :: clone craft-i18n beside the repo first (a git clone)
build.bat --run               :: launch target\release\pdfcraft.exe when it is built
build.bat --fast              :: compile quickly (debug settings); shares target\debug
build.bat --fast --watch      :: rebuild what each saved change touched, until Ctrl+C
build-test.bat                :: build and run the workspace tests (a script of its own)
build-menu.bat                :: pick any of the above from a menu (for a double-click)
```

`build-menu.bat` asks what to build, at which profile and in which languages, then runs
`build.bat` with those answers, so a double-click and a typed command do the same thing. The
language question comes after the profile: all 36 languages (the default, Polish among them) or
English only, which skips the catalog clone and builds a little quicker. The answer is `build.bat`'s
own `--with-i18n` or `--no-i18n`, so the menu and a typed command build the same thing. Each answer
given on its own command line skips its question, so it also works unattended:

```bat
build-menu.bat                          :: the menu
build-menu.bat app --debug --no-pause   :: the debug app, nothing asked, no key at the end
build-menu.bat --no-i18n                :: English only, and the language question is skipped
```

It runs with the Command Prompt's own tools only (no PowerShell), so a machine with a fresh
Windows can start it. If Windows Defender's "controlled folder access" blocks the build
folder, it says so, with the folder to allow.

The summary prints the program's path only once the program is there, with its size and the time it
was written, so a copy left over from an earlier build is told apart from the one this run wrote,
and a run that built nothing says so instead of offering a file to click. `--run` starts the app
only after it has been built.

If `build.bat` itself cannot start (an old Windows without `winget`, or an execution policy that
blocks scripts), the manual steps are the ones below.

## macOS and Linux

```sh
# 1. Get the code
git clone https://github.com/storytold/pdfcraft
cd pdfcraft

# 2. OCR models: Scan & OCR needs them (skip it if you don't want OCR)
cargo xtask models

# 3. Build and run the desktop app
cargo run --release -p pdfcraft -- some.pdf     # without a file it opens the Home screen

# 4. Or the command-line tool
cargo build --release -p pdfcraft-cli
target/release/pdfcraft-cli --help
```

The first build compiles the whole workspace (a few hundred crates) and takes 10–25 minutes on a
modern machine; later builds are incremental. With little free disk space, use the opt-in
`low-disk` profile (`cargo build --profile low-disk -p pdfcraft-cli`, see
[`docs/development.md`](development.md#low-disk-cargo-profile)).

### A quick rebuild while changing code

`cargo` already rebuilds only the crates a change touched, so a second build compiles a few
crates and links, not the workspace. What makes a rebuild slow is the release profile:
`lto = "thin"` and `codegen-units = 1` (see the root `Cargo.toml`) hand one crate at a time to
the compiler and then optimise across crate boundaries. That is the right trade for a build
you ship and the wrong one for a build you repeat all day, so `build.bat` has two options for
the second case:

```bat
build.bat --fast              :: debug settings: no LTO, many codegen units, ~2-4x quicker
build.bat --fast --watch      :: the same, and again after every saved change, until Ctrl+C
```

`--fast` is the debug profile, so it shares `target\debug` with `--debug` and neither adds a
build folder of its own: switching between them costs no second compile, and `--release`
and the program it makes are left exactly as they are. The program from a fast build runs
slower than a release build; that is the trade, and the banner says so.

`--watch` builds once, then looks at the newest write time under `crates` and `apps` every
couple of seconds and rebuilds through the normal step (same log, same progress lines, same
error report) when it moves. Two writes in a row within a moment are treated as one so a
save is built once. It stops on Ctrl+C, or when a build fails: a broken tree that rebuilds
a failure every few seconds is worse than one that stops and says what is wrong. Add `--run`
to watch and restart the app each time instead of only building it.

### Why `target` grows to tens of gigabytes

A workspace this size keeps every intermediate file Cargo and the linker write: object
files, the rlibs of a few hundred crates, the incremental-compilation cache of the debug
profile, and the linked program. `--release`, `--debug` and any custom profile each get their
own folder (`target\release`, `target\debug`, `target\<profile>`), so building in more than
one profile multiplies the space. Twenty-odd gigabytes after a release build of a tree this
size is expected, not a leak.

To take the space back, remove the folder for the profile you do not need rather than the
whole `target` (which throws away the other profile's work too):

```bat
cargo clean --profile release   :: target\release only
cargo clean --profile dev       :: target\debug only
cargo clean                     :: everything, and the next build starts from nothing
```

Debug builds are much faster to compile and are what you want while changing code:

```sh
cargo run -p pdfcraft -- some.pdf
```

## What a build produces

| Binary | Path after `cargo build --release` | What it is |
|---|---|---|
| `pdfcraft` (Windows: `pdfcraft.exe`) | `target/release/` | the desktop app |
| `pdfcraft-cli` | `target/release/` | the command-line tool, `run` for batch work and `mcp` for MCP servers |

The app looks for the OCR models in `$PDFCRAFT_MODELS`, then `models/` beside the executable,
then `assets/models` in the source tree, so `cargo run` finds what `cargo xtask models`
downloaded. On Windows, `build.bat` reports when the models are missing and OCR will be turned
off in the app; nothing else depends on them.

The Windows build through `build.bat` writes the same two executables under `target\release`
(or `target\debug` with `--debug`), not the MSI and portable zip that
`packaging/windows/package.ps1` makes.

## Optional build inputs

Both are optional, and a build without them prints no error.

- **craft-fonts** — the Japanese interface faces and the Japanese, Thai, Hebrew and other
  document faces. `CRAFT_FONTS_DIR` points at a checkout
  (`git clone https://github.com/storytold/craft-fonts ../craft-fonts`); `.cargo/config.toml`
  already points at `../craft-fonts` when it exists. Without it, Japanese text in an edited PDF
  is refused with a message saying so, and the interface stays in the bundled Latin faces. Polish,
  Greek and Cyrillic text needs nothing extra: the bundled Inter face draws those letters.
- **craft-i18n** — the translated interface catalogs (`CRAFT_I18N_DIR`, at the commit in
  `craft-i18n.rev`). Without it the interface is English only, whatever the language preference
  says: a build prints `craft-i18n: none` and the app has no Polish, German or Japanese to show.
  `build.bat --with-i18n` clones the catalogs beside the repository and points the build at them
  (a local `../craft-i18n` or `./craft-i18n` checkout is used when it is there, without the flag);
  `CRAFT_I18N_REQUIRED=1` turns a missing catalog into an error, as releases do.

```sh
git clone https://github.com/storytold/craft-fonts ../craft-fonts
CRAFT_FONTS_DIR=../craft-fonts cargo run --release -p pdfcraft
```

## Errors you are likely to meet

**`Windows cannot find '…\target\release\pdfcraft.exe'. Make sure you typed the name correctly,
and then try again.` (Windows)** — the program has not been built yet, or that build did not finish:
the window is Windows' own answer to starting a file that is not there, so it is not something
`build.bat` printed and not a compiler error. `target\release\pdfcraft.exe` appears only after a
successful `build.bat` (a debug build's is at `target\debug\pdfcraft.exe`). Run `build.bat`, watch
for the `Built` step, and read `build-log.txt` if a step said `FAILED`. The summary avoids the
confusion by printing the path only when the file exists, with its size and time.

**`error: linker 'link.exe' not found` (Windows)** — the Visual Studio C++ workload is not
installed, or the build runs outside a "Developer Command Prompt". Run `build.bat`, which finds
Visual Studio and sets the environment, or install "Desktop development with C++" in the Visual
Studio Installer and retry from a Developer Command Prompt for VS 2022.

**`error: failed to run custom build command for 'aws-lc-sys'` (Windows)** — CMake is missing or
not on `PATH`. The Visual Studio installer ships one under
`…\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin`. Install CMake from
cmake.org or run `build.bat`, which finds that copy.

**`error: failed to run custom build command for 'aws-lc-sys'` (Linux)** — CMake, `make` and a
C compiler are needed (`build-essential cmake` on Debian and Ubuntu).

**`error: package 'pdfcraft' depends on … git … could not be found` / `failed to fetch`** — the
build needs the network the first time to fetch the pinned `storytold/craft-libs` dependencies.
Behind a proxy, set `HTTPS_PROXY`; on a machine with no network at all, build somewhere it is
available and copy the `target` folder and `~/.cargo` over.

**`error: rustc 1.9x is not supported by the following packages … requires rustc 1.95`** — update
Rust: `rustup update stable`.

**`error: linker 'cc' not found` (Linux)** — install a C compiler (`build-essential`).

**`Package libxkbcommon was not found` / `The system library 'gtk+-3.0' required by crate
'gtk-sys' was not found`** — install the development packages listed above.

**`error: cannot update the lock file … because --locked was passed`** — `Cargo.lock` no longer
matches the `Cargo.toml` files, which happens when a branch adds a dependency and the lock was not
committed with it. `build.bat` catches this before the build and writes the lock; by hand, run
`cargo metadata --format-version 1`, or delete `Cargo.lock` and let cargo write a fresh one. It
needs no network unless a new crate has to be downloaded.

**`warning: the models could not be fetched, so the build continues without them`** — the OCR
models are optional. The build finishes and the app starts, with Scan & OCR turned off. Run
`cargo xtask models` once the network or the proxy is sorted out; it only downloads what is
missing.

**`warning: building without craft-fonts: …`** — expected unless you supply a craft-fonts
checkout; the build succeeds (see [Optional build inputs](#optional-build-inputs)).

**`CRAFT_I18N_REQUIRED=1 but CRAFT_I18N_DIR is unset`** — you built as CI and releases do
without the translations. Unset `CRAFT_I18N_REQUIRED`, or set `CRAFT_I18N_DIR` to a craft-i18n
checkout (`build.bat --with-i18n` fetches one).

**The interface is in English and Preferences ▸ Language does not change it** — this build has no
catalogs: `build.bat` prints `craft-i18n: none` while looking for prerequisites. Run
`build.bat --with-i18n` (it clones `craft-i18n` beside the repository at the commit in
`craft-i18n.rev`) and build again; the setting then takes effect from the next start.

**`No space left on device`** — a full workspace build needs several GB. `cargo clean`, or use the
`low-disk` profile.

**A crash or a blank window at start** — the app writes a log; see below. Try
`PDFCRAFT_RENDERER=gl` to use OpenGL instead of wgpu, which helps on old GPUs and drivers.

## Where the app writes its log

`logs/pdfcraft.log` in the app's data folder:

- Linux and FreeBSD: `~/.local/share/pdfcraft/logs/` (or `$XDG_DATA_HOME/pdfcraft/logs/`)
- macOS: `~/Library/Application Support/PdfCraft/logs/`
- Windows: `%APPDATA%\PdfCraft\data\logs\`

Each start moves the previous log to `pdfcraft.1.log` (and that one to `pdfcraft.2.log`), so the
log of a run that crashed survives the next start; the file stops growing at 16 MiB. `RUST_LOG`
sets how much is recorded (`RUST_LOG=debug`, `RUST_LOG=warn,pdfcraft_render=trace`). The full list
of environment variables is in [`docs/development.md`](development.md). In a terminal, the same
records go to standard error.

## Checks before a pull request

For the crates you changed:

```sh
cargo fmt --check
cargo clippy -p <crate> -- -D warnings
cargo test -p <crate>
```

Repository-wide, when your change touches what they cover:

```sh
cargo xtask ci        # runs them all: fmt, clippy, tests, i18n report, layers, wasm, licences, parity
```

On Windows, `build-test.bat` builds and runs the workspace tests with `cargo test`. It is kept apart
from `build.bat`, which only builds the app: a build you run to look at a change never spends its
time on the suite, and a test run says so by being the run you started. Both keep `build-log.txt`.
(`build.bat test` still starts, but says the tests have their own script and builds the app only.)
