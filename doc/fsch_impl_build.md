<!-- Building, running and delivering File Search. Parent: fsch_impl.md -->

# Building and delivering

<a id="what-the-page-takes"></a>

## What the page takes

`app/script-build/locate.js` finds **react-comp-misc** (`FSCH_REACT_COMP_MISC`, else the checkout beside the year folders), whose Material UI kit the page is drawn with. The core takes **the crates of rust-common** by paths of its `Cargo.toml` (`../../../rust-common/{error,data-folder}`).

<a id="running-it-from-the-source"></a>

## Running it from the source

```sh
launch-dev fsch          # its window (tauri dev) over the page of vite (45441); data in data-dev/
launch-dev fsch-app      # the page in a browser: vite (45441) and fsch serve (45440)
```

In a browser what only the window does (files opened, put on the clipboard, dragged out) is refused, said; a test stands it in with `window.fschShell(name, param)`.

## Building

```sh
launch-dev fs                          # (file-search) the Windows exe, built here alone: nothing sent
launch-dev fs --target mac             # the mac app
cd app && node script-build/run-build.js win     # build/win/FileSearch.exe (the window) and fsch.exe (the command line), cross-built on macOS
```

The Windows build needs the Rust target `x86_64-pc-windows-msvc`, `cargo-xwin` and LLVM (`brew install llvm lld`), as Screen Capture's does. On the machine the exe needs the WebView2 runtime and nothing else. The icon: `app/icon/{date}/icon.svg`, its files derived by db-migration-tool's `icon_derive.py`.

<a id="delivering"></a>

## Delivering

```sh
launch-dev fs-win              # (file-search-win, fsch-win) build win, then ../copy_to_dest.py
```

`copy_to_dest.py` stands beside the repository (it names the test machine) and copies the exes (`FileSearch.exe`, `fsch.exe`) to `Project-Code/.cache/file-search/app/` on pc-x17 when they are newer; an `fsch.exe` in use (an agent's MCP server) is renamed and the new one put beside it. The data is in `.cache/file-search/data/` there, never touched. A copy running there is asked to quit (`FileSearch.exe --quit`, run in the desktop session by a scheduled task: what it holds is saved as it ends), ended by force when it does not, replaced, and started again; still running, its file is renamed and the new one put in place.

## Looking at it on Windows

The core alone over SSH (an administrator's session on pc-x17 is elevated: volumes are read in it): `cargo xwin build --release -p fsch --features dev-server --bin fsch --target x86_64-pc-windows-msvc`, copied to `.cache/fsch-test/`, `fsch ntfs C:`, or `fsch serve` with `FSCH_DATA_DIR` there and `ssh -L` to it. The window, the clipboard and drags only in the desktop session (a scheduled task, as Screen Capture's tests do): look whether the person is at the machine first (`quser`: idle "无" is someone there).
