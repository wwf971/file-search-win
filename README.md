# File Search

`file-search-win`: a tool for Windows that finds files and folders by their names as you type, over the drives and folders you choose, a network drive included. Written in Rust with a Tauri window: the app is `FileSearch.exe`, with `fsch.exe` beside it, its command line for scripts and AI agents.

## Always current: changes followed as they happen, and read again on a schedule

**The index is kept up to date in two ways at once**, set per location (Settings › Locations):

| how | what happens | by default |
| --- | --- | --- |
| **As they happen** (*Follow its changes*) | while the app runs, a file or folder created, removed or renamed under a location is in the index at once. Windows says what changed (on a network share, what its server reports); a local NTFS drive read from its file table is followed by its change journal. When Windows reports too many changes at once to tell them apart, the location is read again whole | on, for every location |
| **On a schedule** (*Read it again every … minutes*) | the location read again whole, every so many minutes | off for a local folder or drive; **every 60 minutes for a network share**, whose server may not report every change |
| **At a start** | what changed while the app was closed: a local NTFS drive goes on from its change journal (only the changes are read); any other location is read again | on |

Two limits: changes are followed only while the app runs (the next start catches up), and the schedule is an interval in minutes, **not a time of day** ("every day at 3:00" is not built yet; Everything has it for its folder indexes). Details: [`doc/fsch_core.md#kept-current`](doc/fsch_core.md#kept-current).

## Its relationship with Everything

File Search is inspired by [Everything](https://www.voidtools.com/) by voidtools, the well-known instant file search for Windows, and works much the way it does. It is **an independent program written from scratch**: no code, binary, file format, icon or text of Everything is in it, and it is not affiliated with or endorsed by voidtools. Everything is freeware and closed source; what File Search shares with it are the ideas that are public and the facilities of Windows that anyone may use:

- the names of a whole NTFS volume read at once from its file table (`FSCTL_ENUM_USN_DATA`), a million in a few seconds, instead of walking every folder;
- the volume's change journal (`FSCTL_READ_USN_JOURNAL`) followed while it runs, and at a start gone on from where it stopped instead of reading again;
- the index kept in memory and on disk, every name searched at every letter;
- the permission of an administrator given once (Everything installs a service; File Search sets up a task of the Task Scheduler), the window itself running as you.

It was written to do a few things differently:

- **a mapped network drive stays as you mapped it**: `Z:\media\…` is shown, opened and copied as `Z:\…`, never as the server behind it (`\\192.168.1.5\…`); a remembered drive not connected yet is connected for it;
- **conditions in a modern panel** (all of / any of / not, nested) instead of the advanced search dialog;
- **bookmarks with versions**: saved searches in folders, dragged into your order, each keeping the history of its query; recent queries after them;
- **what a location leaves out** written per location, `/` and `\` alike (`@Recently-Snapshot/`, `/@Recycle/`);
- **other programs and AI agents** search through it: `fsch.exe search …`, an MCP server (`fsch.exe mcp`), a local api.

Everything does much that File Search does not (yet): searching inside files, its HTTP and ETP servers, its many options and years of polish. If what you need is Everything, use Everything.

## What it does

- **Indexes the locations you add**: a drive, a folder, a network drive as you mapped it. Their paths stay as you typed them (`Z:\media\…`), shown, opened and copied so. Local NTFS drives can be read from their file table (a million names in seconds, with the permission of an administrator); anything else is read by walking its folders. **Kept current both ways: changes followed as they happen, and each location read again on a schedule** (a network share every hour by default; see [above](#always-current-changes-followed-as-they-happen-and-read-again-on-a-schedule)). What was read is kept, so the next start searches at once.
- **Searches at every letter**: words joined by spaces (all must match, any order), quotes, `|` for either, `!` for not, `*` and `?` wildcards, regular expressions; names or whole paths (a word with `/` or `\` always reads the path); files, folders or both; case or not. What matched is marked.
- **Conditions** on the name, path, folder, extension, kind, size, date modified and folder it is in, joined by all of / any of / not, nested.
- **Works with the files** as a file manager does: double click opens, Ctrl+Enter shows it in its folder, Ctrl+C / Ctrl+X put the files on the clipboard (paste them in Explorer), Ctrl+Shift+C copies the paths, a drag takes them to another program; copy the name, the path or the folder's path from the menu.
- **Bookmarks** in a bar, in folders as deep as you want, dragged into your order; every bookmark keeps the versions of its query (change it, keep the next version, take an old one back). Queries you did something with are kept as recent, after the bookmarks, and one dragged among them is bookmarked.
- **Starts where it stopped**: what was read is kept, so a search works the moment the app opens; a drive read from its file table goes on from its change journal (only what changed since is read), as Everything does. The administrator's permission can be given once, for good.
- **Other programs use it**: `fsch.exe search report 2026` from a script or a console, `fsch.exe mcp` for an AI agent (an MCP server), or its local api (http on the loopback, a token only you can read). See [`doc/fsch_impl_api.md`](doc/fsch_impl_api.md).
- **English, 简体中文, 日本語**.

## How it is built

```text
core/                 the crate fsch: every capability as an api; a command line (src/bin/fsch.rs)
app/src-tauri/        the window (Tauri): files opened, shown, copied, cut, dragged out
app/frontend/         the page (React, Material UI)
doc/                  the model, the implementation of each layer, what is not built yet
```

Building needs Rust, Node.js, and checkouts of two sibling projects: `rust-common` (Rust code shared with other programs) and `react-comp-misc` (the UI kit); see [`doc/fsch_impl_build.md`](doc/fsch_impl_build.md).

```sh
cd app && npm install
node script-build/run-build.js win     # build/win/FileSearch.exe and fsch.exe, cross-built on macOS (cargo-xwin, LLVM)
cargo test -p fsch && npm run test:frontend
```

## Documents

- [`doc/fsch_core.md`](doc/fsch_core.md): what a location, the index, a query, a bookmark are.
- [`doc/fsch_impl.md`](doc/fsch_impl.md) and the documents beside it: how each layer works.
- [`doc/fsch_impl_TODO.md`](doc/fsch_impl_TODO.md): what is not built yet.
- [`AGENTS.md`](AGENTS.md): where a coding agent starts.
