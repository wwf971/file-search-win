<!-- How the core of File Search is built: its modules, its apis, its command line. Parent: fsch_core.md. Beside it: fsch_impl_ui.md (the page), fsch_impl_window.md (the window), fsch_impl_ntfs.md (NTFS volumes), fsch_impl_build.md, fsch_impl_TODO.md -->

# The core

The crate `fsch` (`core/`) holds every capability as an api; it has no window. The window (`app/src-tauri/`) and the command line's dev server are its clients.

## The modules

| module | what |
| --- | --- |
| `tree.rs` | a location's names as a tree. Entries of 40 bytes (folder, offsets into two arenas of names, as written and in lower case, flags, size, time); an entry taken out is marked gone and its room kept, so an index a search holds never means another file; `epoch` changes only when the tree is made again. The paths of the folders, as shown and in lower case, made once per version of the tree (`dir_cache`). Saved and read back (`FSCHIDX1`: entries in an order where a folder comes before what it holds) |
| `walk.rs` | a location walked: workers list folders (`std::fs::read_dir`: on Windows the listing holds size and time), the walker adds what they found and hands them the folders found; links not walked into; names left out by `Exclude` (plain names, wildcards) |
| `ntfs.rs` | a local NTFS volume read from its file table and followed by its journal; the elevated helper and its connection (`fsch_impl_ntfs.md`) |
| `index.rs` | the locations and their trees: read back, scanned (walk or ntfs), watched (`notify`: ReadDirectoryChangesW on Windows, FSEvents on a Mac; changes gathered 300 ms, each path looked at as it is now, a folder that appeared walked apart and grafted in), scanned again on a clock (**both followed and scheduled: `fsch_core.md#kept-current`**), saved; `generation` changes whenever a search may find something else |
| `query.rs` | a query compiled: the words tokenized (quotes, `!`, `\|`, kinds of words), each a test (a substring found by `memchr`'s finder, or a regular expression: wildcards and anchored ops become one), the conditions of the logic expression; `marks`: where it matched, in UTF-16 units |
| `search.rs` | a search: every tree's entries judged in parallel (rayon), sorted (rayon), kept; `rows` (a window, with marks, size and time read for entries that have none), `paths` (of ranges), `locate` (rows of an older search found again by their keys `{location}:{epoch}:{index}`) |
| `bookmark.rs` | bookmarks with versions and ranks, recent queries; `query_key`: what makes two queries one |
| `config.rs` | the declared settings |
| `drive.rs` | the drives (kind, label, file system, a mapped drive's server), whether a path is on a network drive or a local NTFS volume |
| `api.rs` | the apis by name |
| `local_api.rs` | the local api other programs ask: its server on the loopback, its discovery file, what may be asked (`fsch_impl_api.md`) |
| `client.rs` | a program's side of it: the running app found (or started), the command line, the MCP server |

## The apis

Every answer is `{ code, message?, data? }`; code 0 a success, the codes of rust-common's error otherwise.

| api | param | data |
| --- | --- | --- |
| `app/info` | | `version`, `platform`, `sep`, `dataDir`, `isElevated` |
| `config/get`, `config/set` | `key`, `value` | `valueByKey`, `declList` |
| `drive/list` | | `driveList` |
| `index/status` | | `generation`, `itemCount`, `locationList` (each with its state, count, progress, when read, how, its watch), `ntfs` |
| `location/add` | `path`, options | `location` |
| `location/update` | `id`, options (`method`, `excludeList`, `isWatched`, `rescanMinutes`, `isEnabled`) | `location` |
| `location/remove`, `location/rescan` | `id` (rescan without: all) | |
| `ntfs/helperStart` | | the helper's state (the window gives the core its executable) |
| `query/check` | `query` | `problem` |
| `search/run` | `query`, `sort` | `searchId`, `total`, `ms`, `generation` |
| `search/simple` | `text` (or `query`), `sort`, `offset`, `limit` | `total`, `ms`, `rowList`: a search read in one call, kept nowhere (programs) |
| `bookmark/run` | `name` or `id`, `sort`, `offset`, `limit` | as `search/simple`, the bookmark with it |
| `ntfs/taskInstall`, `ntfs/taskRemove` | | the task set up once (or taken away): Windows asks |
| `search/rows` | `searchId`, `offset`, `limit` | `rowList` (`at`, `key`, `name`, `folder`, `path`, `isDir`, `isGone`, `size`, `mtime`, `nameMark`, `folderMark`), `isStale` |
| `search/paths` | `searchId`, `rangeList` | `pathList` |
| `search/locate` | `searchId`, `keyList` | `atList` |
| `bookmark/list`, `bookmark/add`, `bookmark/folderAdd`, `bookmark/update`, `bookmark/move`, `bookmark/remove`, `bookmark/versionRestore` | `id`, `name`, `query`, `parentId`, `rank`, `rankList`, `version` | `item`, `itemList` |
| `recent/list`, `recent/touch`, `recent/remove`, `recent/clear` | `query`, `key` | `item`, `itemList` |

The window adds `shell/open`, `shell/reveal`, `shell/copyFiles`, `shell/copyText`, `shell/dragOut`, `app/quit` (`fsch_impl_window.md`).

<a id="the-command-line"></a>

## The command line

```text
fsch search <words…> | bookmark <name> | bookmarks | status | call <api> [json] | mcp
                                             the running app asked (fsch_impl_api.md), delivered as fsch.exe
fsch serve [--port 45440] [--data DIR]       the apis over http for the page in a browser, and the local api
fsch core-call <api> [json] [--data DIR]     one api of a core opened here, its answer printed
fsch walk <folder>                           a folder walked: how many, how long
fsch walk-search <folder> <words> [--path] [--regex] [--limit N]
fsch ntfs <C:> [words]                       a volume's file table read (an administrator's shell)
```

Measured (2026-12-13): this Mac, `~/project` (1.17 M entries) walked in 9 s, searched in 4 ms (12 k found) to 70 ms (720 k found, sorted). pc-x17: `C:` read from its file table in 4.9 s (1.2 M records), `D:` in 10 s (2.7 M), `D:\Project-Code` walked in 2.4 s (361 k).
