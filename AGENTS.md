# Agent guide

File Search (`fsch`): the files and folders of the locations a person adds (drives, folders, a network drive as they mapped it) found by their names at every letter typed, **kept current both as changes happen and on a schedule** (`doc/fsch_core.md#kept-current`); queries bookmarked in folders, with versions; queries recent once something was done with what they found. This repository is the app; the folder holding it (`../AGENTS.md`), the one above (`../../AGENTS.md`: rust-apps, and the Rust code its programs share in `rust-common/`) and react-doc-apps' guide (`@react-doc-apps/AGENTS.md`: the Material UI kit its page is drawn with) are read first.

```text
core/                    the crate fsch: every capability, an api each; no window (doc/fsch_impl.md)
  src/tree.rs            the names under one location (arenas, gone entries, folder paths, kept on disk)
  src/walk.rs            a location read by walking its folders (several threads; more for a network drive)
  src/ntfs.rs            a local NTFS volume read from its file table, its journal followed; the elevated helper
  src/index.rs           the locations: read back, scanned, watched, scanned again, saved
  src/query.rs           a query compiled: words, wildcards, regular expressions, the conditions' logic expression
  src/search.rs          a search over every tree (rayon), sorted, read a window of rows at a time, marks
  src/bookmark.rs        bookmarks (folders, ranks, versions) and recent queries
  src/config.rs          the settings, declared
  src/api.rs             the apis by name: { code, message, data }
  src/local_api.rs       the local api other programs ask (loopback, token, discovery file)
  src/client.rs          a program's side: the command line (fsch search …) and the MCP server (fsch mcp)
  src/bin/fsch.rs        the command line (tests, benchmarks; fsch serve for the page in a browser)
app/src-tauri/           the window (Tauri): api_call; shell.rs: files opened, shown, put on the clipboard, dragged out
app/frontend/            the page (doc/fsch_impl_ui.md)
app/script-build/        run-build.js (mac, win), locate.js (react-comp-misc)
doc/                     fsch_core.md (the model), fsch_impl*.md (a layer each), fsch_impl_TODO.md
```

## When about to do something, read this first

- **Anything**: `doc/fsch_core.md`: what a location, the index, a query, a search, a bookmark and a recent query are, and where each is kept.
- **A capability** (a way of reading a location, a word of a query, a condition, a setting): `doc/fsch_impl.md`. **It is an api of the core** (`core/src/api.rs`), tested by the tests of its module (`cargo test -p fsch`); the window and the page only call it. A setting is a declared key of `core/src/config.rs`.
- **A piece of UI**: `@react-doc-apps/AGENTS.md` (*The general components*), then `doc/fsch_impl_ui.md`. **The menu bar, the search field, the conditions, the bookmark bar, the results, the status bar, a menu at the pointer are components of react-comp-misc's Material UI kit** (`MenuBar`, `SearchField`, `LogicEditor`, `BookmarkBar`, `VirtualTable`, `MarkedText`, `StatusBar`, `PointMenu`); what they lack is added there, general. Every text goes through `t()` and has its Japanese and Chinese (`app/frontend/src/i18n-ja.js`, `i18n-zh.js`; `npm run test:frontend` holds them).
- **What the window does with files** (open, show in the folder, copy, cut, drag out): `doc/fsch_impl_window.md`. **A path is always the one the index shows** (the location as typed: `Z:\…`, never the server a drive is mapped to): never canonicalized.
- **A local NTFS volume read fast**: `doc/fsch_impl_ntfs.md`. It needs an administrator; the app runs as the person does and asks an elevated helper (itself, `--ntfs-helper`).
- **Other programs** (a script, the command line, an AI agent): `doc/fsch_impl_api.md`. **They ask the running app** through its local api (`fsch.exe` and `fsch.exe mcp` are its clients); an api open to them is a line of `READ_LIST` or `WRITE_LIST` of `core/src/local_api.rs`.
- **Build or deliver**: `doc/fsch_impl_build.md`. `launch-dev fs` (build here), `launch-dev fs-win` (build and send to the test machine).
- **What is not built yet**: `doc/fsch_impl_TODO.md`.

## Tests

```sh
cargo test -p fsch                    # the core: trees, walks, queries, searches, bookmarks, changes put in
cd app && npm run test:frontend       # the page: every word translated
```

A change is committed only when asked. A commit message is one line, highly summarized, the principal before its properties.
