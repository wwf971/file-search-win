<!-- The model of File Search: what a location, the index, a query, a search, a bookmark and a recent query are. Children: fsch_impl.md and the documents beside it -->

# File Search: the model

File Search finds the files and folders of the places a person chose by their names, at every letter typed: the names are read once into memory, kept current while the app runs, and every search reads all of them (millions in a few milliseconds). **Kept current in two ways at once: changes followed as they happen, and each location read again on a schedule** ([Kept current](#kept-current)).

<a id="locations"></a>

## Locations

A **location** is a folder the person added to be searched: a drive (`C:\`), a folder (`D:\work`), a network drive as they mapped it (`Z:\media`, or a folder in it). **Its path is kept as it was typed** (`/` and `\` alike: `Z:/media` is `Z:\media`; a share written without its `\\`, `192.168.1.4/Data` or `smb://192.168.1.4/Data`, is `\\192.168.1.4\Data`): every path under it is shown, opened and copied beginning with it, so a mapped drive stays `Z:\…` and never becomes the server it is mapped to (`\\192.168.1.5\media\…`): paths are never canonicalized. Its server is said beside it, so it is recognised.

**A network drive is connected before it is read** (`drive.rs` `reachable_make`): a drive the person mapped is seen by a process only while it is connected in that process's logon, and it is not when Windows has not reconnected it since the person logged on (Explorer shows it crossed), nor ever in a process run as an administrator (another logon). So the drives Windows remembers (`HKCU\Network`: letter, share, user) are listed with the others, and one not connected here is connected again (`WNetRestoreSingleConnection`, else `WNetAddConnection2` to the same share as the same user), for this process alone: nothing of the person's mapping changes. A share that refuses is connected once the same way.

A location holds: how it is read (*auto*: from its volume's file table when it is a local NTFS drive and that is allowed, else by walking; *walk*; *ntfs*), whether its changes are followed, how often it is read again (minutes; 0 never: a network share whose server does not report every change is read again each hour by default), what it leaves out, and whether it is searched at all. Kept in `workspace/locations.json`.

**What a location leaves out** is set when it is added and changed after, a line each, `/` and `\` alike, case ignored; what is left out is left out with all it holds (`walk.rs` `Exclude`, the same rules for a walk, a change followed and a file table):

| line | leaves out |
| --- | --- |
| `node_modules`, `$RECYCLE.BIN` | a file or a folder of this name, wherever it stands |
| `*.tmp`, `~$*` | a name matched by wildcards |
| `@Recently-Snapshot/`, `@RecycleBin\` | a folder of this name (a separator at its end: folders only; a file of the name stays) |
| `media/photos/cache` | a path under the location (a separator inside it: from the location down; `*` stays within a part, `**` crosses parts) |
| `/@Recycle/`, `\tmp` | at the top of the location only (a separator before it), however deep the location itself stands |
| `Z:\@Recycle`, `\\192.168.1.4\Data\@Recycle` | the location's own path written whole: the same as `/@Recycle`; a path of another place leaves nothing out |

A new location starts with `$RECYCLE.BIN` and `System Volume Information`; the common ones of the system, of a NAS (QNAP's `@Recently-Snapshot/`, `@RecycleBin/`, `.@__thumb/`; Synology's `#recycle/`, `#snapshot/`, `@eaDir/`) and of a project (`node_modules/`, `.git/`) are a click away.

<a id="the-index"></a>

## The index

The index is a **tree per location**: an entry per file or folder (its name, its folder, whether it is a folder, its size and time when known), entry 0 the location itself. Its names are kept as written and in lower case (what a search ignoring case reads).

- **Read back at a start**: each tree is written to `workspace/index/{location}.idx` (when it changed, every two minutes, and when the app ends) and read back when the app starts: the location is searched at once, as it was.
- **Gone on from at a start** (a drive read from its file table): the changes since the last run are read from the volume's change journal and put in, as Everything does; nothing is read anew (`fsch_impl_ntfs.md#going-on-at-a-start`).
- **Scanned**: read anew in the background (a walked location at a start, unless the setting says not; by hand; every so many minutes), the new tree replacing the old one when done. What changed while it was scanned is put into the new tree once it is in place.
- **Followed**: while the app runs, what the system says changed under a location (a file created, removed, renamed; a folder appeared, walked whole) is put into its tree at once. On a network drive the server says it (SMB change notifications); where it says too little or loses count, the location is scanned again.

<a id="kept-current"></a>

### Kept current: as changes happen, and on a schedule

**Both at once, set per location** (Settings › Locations):

| how | what happens | by default | where |
| --- | --- | --- | --- |
| **As they happen**: *Follow its changes* (`isWatched`) | while the app runs, what is created, removed or renamed is put in at once. A walked location: the system's change notifications (ReadDirectoryChangesW on Windows, FSEvents on a Mac; on a share, what its server sends), gathered 300 ms; told too many at once to tell apart, the location is scanned again whole. A location read from its file table: its volume's change journal, read every half second | on, every location | `index.rs` `watch_start`; `fsch_impl_ntfs.md#following` |
| **On a schedule**: *Read it again every … minutes* (`rescanMinutes`; 0 never) | the location scanned again whole, the clock looked at every 20 s | 0 for a local location; **60 for a network share** (its server may not say every change) | `index.rs` `tick` |
| **At a start** | a location read from its file table goes on from its change journal (only the changes); a walked one is scanned again (`index.scanOnStart`) | on | `fsch_impl_ntfs.md#going-on-at-a-start` |

Not yet (`fsch_impl_TODO.md`): a schedule by the clock ("every day at 3:00", a day of the week), as Everything has for its folder indexes; the schedule here is an interval. Changes are followed only while the app runs; the next start catches up.

How a location is read:

- **Walking its folders** (any folder, any drive): every folder listed, several at once (16 threads on a network drive, whose every listing waits on the network). A listing gives size and time with the names. Links and junctions are listed, never walked into.
- **From its volume's file table** (a local NTFS drive, Windows): every name of the volume in one go (a million in a few seconds), then the volume's change journal followed. It needs an administrator: an elevated helper reads the volumes for the app, started by asking Windows at each start, or by a task set up once (`fsch_impl_ntfs.md`). Sizes and times are read for the rows shown.

<a id="a-query"></a>

## A query

A query is: the **words** typed; **what they are matched against** (the names, or the whole paths); **what is shown** (files and folders, files, folders); whether **case** counts; whether every word is a **regular expression**; and **conditions** (a logic expression: all of, any of, not, nested; a condition on the name, the path, the folder, the extension, the kind, the size, the date modified, or the folder it is in, with or without its subfolders).

The words:

| typed | finds |
| --- | --- |
| `report 2026` | both words, in any order: a space is AND |
| `"annual report"` | the words together, the space kept |
| `jpg\|png`, `jpg \| png` | either |
| `!draft` | not this word |
| `*.pdf`, `IMG_????.jpg` | wildcards: the whole name (or path) matches |
| `photos/2026`, `docs\a` | a word holding a separator is looked for in the whole path (`/` and `\` alike) |
| `photos/20\d\d` (regular expressions on) | a `/` in a regular expression looks in the whole path, as the separator of the system |
| `ext:pdf;docx`, `file:`, `folder:`, `name:x`, `path:x`, `regex:x` | a word of a kind |

With regular expressions on, every word is one, still joined by spaces. What the words matched is marked in the rows (the same rule marks as matched).

<a id="a-search"></a>

## A search

A search is a query judged against every entry of every location searched, sorted (name, path, size, date modified; folders first if set), and kept by the core: the page reads it a window of rows at a time. When the index changes (a file created somewhere), the search is made again (unless turned off), what was selected staying selected.

<a id="bookmarks"></a>

## Bookmarks

A **bookmark** is a query kept under a name, in folders nested as deep as wanted, in the person's own order (a rank in its folder, lexorank, given the first time an order has to be kept: the kit's `rankMove`). **It keeps every version of its query**: changing its query keeps a new version (the same query twice makes none; `docs/a` and `docs\a` are the same words); an old version is taken back by making it the newest again; its name is no version. Kept in `workspace/bookmarks.json`.

A **recent query** is a query something was done with: a file it found opened, shown in its folder, copied or cut, its path or name copied, dragged out. Searching alone keeps nothing. Newest first, each once, as many as the setting keeps (20); they have no order of their own, and one dragged among the bookmarks is bookmarked there. Kept in `workspace/recent.json`.

<a id="settings"></a>

## Settings

`workspace/config.json` (only what differs from its default, `core/src/config.rs`): the language; whether a search is made again when the index changes; folders first; how many recent queries are kept; whether walked locations are read again at a start; whether local NTFS drives are read from their file table; whether other programs may search, and change (`fsch_impl_api.md`).

<a id="other-programs"></a>

## Other programs

A script, a console or an AI agent of the machine searches through the running app (`fsch_impl_api.md`): its local api on the loopback (a token only the person can read), `fsch.exe` beside the app (`fsch search report 2026`), and `fsch.exe mcp`, an MCP server for agents. Searching and reading by default; changing locations and bookmarks only when the person allows it.

<a id="the-data-folder"></a>

## The data folder

`FSCH_DATA_DIR`, else where `data-location.yaml` of the default folder says, else the default: `data/` beside the folder of the executable (`.cache/file-search/data/` on the test machine), `data-dev/` of the repository for a window developed here. What the app keeps is its `workspace/`.
