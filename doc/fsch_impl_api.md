<!-- How other programs use File Search: the local api of the running app, the command line fsch, the MCP server for AI agents. Parent: fsch_impl.md -->

# Other programs

File Search keeps the index of the person's drives and folders in memory, current, and answers a search in milliseconds. A script, another program or an AI agent of the same machine gets the same: **it asks the running app**, which holds the index, and never reads the drives itself.

```text
an AI agent ──stdin/stdout (MCP)──> fsch.exe mcp ─┐
a script ────────────────────────> fsch.exe search ├──http, loopback, token──> FileSearch.exe (its core: the index)
any program ─────────────────────────────────────┘        the local api
```

Three ways in, one underneath:

| way | for | what it is |
| --- | --- | --- |
| **the local api** | any program that speaks http | `POST http://127.0.0.1:{port}/api` `{ name, param }` with the token, the same apis the window calls (`fsch_impl.md#the-apis`), answered `{ code, message?, data? }` |
| **`fsch.exe`**, beside `FileSearch.exe` | a script, a console, any program that runs a command | `fsch search report 2026 --limit 20`: a row a line, or `--json` |
| **`fsch.exe mcp`** | an AI agent (Claude Code, any MCP client) | an MCP server on stdin and stdout: the tools `search_files`, `run_bookmark`, `list_bookmarks`, `index_status` |

## Finding the app, and who may ask

- **The discovery file.** While the app runs, its local api listens on a free port of the loopback and writes `{ url, port, token, pid, version }` to `%LOCALAPPDATA%\FileSearch\api.json` (macOS: `~/Library/Application Support/FileSearch/api.json`), which only the person can read; removed when the app ends. `FSCH_API_FILE` names another (a test copy writes its own, in its data folder, never taking the place of the person's).
- **The token.** Every request carries `Authorization: Bearer {token}`. A request without it, or with a `Host` other than the loopback, is refused: another person of the machine cannot read the token, and a page in a browser has neither (it would also need a preflight the api never answers).
- **What may be asked.** Searching and reading, as long as *Let programs search* is on (Settings › General › Other programs, `api.isOn`, on by default): `app/info`, `index/status`, `drive/list`, `config/get`, `query/check`, `search/simple`, `search/run`, `search/rows`, `search/paths`, `search/locate`, `bookmark/list`, `bookmark/run`, `recent/list`. Changing locations, bookmarks and the recent queries only when the person turns on *Let programs change locations and bookmarks* (`api.isWriteAllowed`, off). Settings are never changed by a program, and nothing opens a file on the person's screen.
- **The app not running.** `fsch` starts it (minimized: `FileSearch.exe --minimized`, beside it) and waits for its discovery file, unless `--no-start`. The index is read back at once (`fsch_core.md#the-index`), so the first search answers within seconds.

## The apis made for programs

The window reads a search a window of rows at a time (`search/run`, then `search/rows`); a program wants one call:

- **`search/simple`** `{ text, target?, kind?, isRegex?, isCase?, expr?, sort?, offset?, limit? }` (or the query whole as `query`) → `{ total, ms, offset, rowList: [{ path, name, folder, isDir, size, mtime }] }`; `limit` 100 by default, at most 10 000; `mtime` in ms since 1970. Nothing is kept.
- **`bookmark/run`** `{ name | id, sort?, offset?, limit? }` → the same, its bookmark (`{ id, name, version, query }`) with it: the newest version of a query the person keeps. A name of two bookmarks is refused, asking for the id.

The words are those the person types (`fsch_core.md#a-query`): a space is AND, `"a phrase"`, `a|b`, `!word`, `*.pdf`, a word holding `/` or `\` read in the whole path, `ext:pdf;docx`, `file:`, `folder:`. Paths come back as the person sees them: a mapped drive as `Z:\…`.

```sh
curl -s http://127.0.0.1:PORT/api -H "Authorization: Bearer TOKEN" -d '{"name":"search/simple","param":{"text":"report 2026","limit":5}}'
```

```powershell
$api = Get-Content "$env:LOCALAPPDATA\FileSearch\api.json" | ConvertFrom-Json
Invoke-RestMethod $api.url -Method Post -Headers @{ Authorization = "Bearer $($api.token)" } -Body '{"name":"search/simple","param":{"text":"ext:pdf invoice","limit":20}}'
```

<a id="the-command-line"></a>

## The command line

`fsch.exe` stands beside `FileSearch.exe` (delivered with it): a program of the console, so a console waits for it and a program reads what it prints. `FileSearch.exe` takes the same commands (it writes to the console it was started from), but a console does not wait for a program of the desktop: `fsch.exe` is the one to call.

```text
fsch search <words…> [--path] [--files|--folders] [--regex] [--case]
            [--sort name|path|size|modified] [--desc] [--limit N] [--offset N] [--json] [--no-start]
fsch bookmark <name> [--limit N] [--json]     a bookmark's newest query searched
fsch bookmarks [--json]                       the bookmarks: folder / name, words, version, id
fsch status [--json]                          the locations, what each holds, how it was read
fsch call <api> [json]                        any api open to programs, its data as json
fsch mcp                                      the MCP server
```

Without `--json` the first line says how many were found and which are shown, then a row a line: its path (a folder ends with its separator), its size, when it changed (with its zone), separated by tabs. Exit code 0 found (or nothing found), 1 refused (the app not running, a change not allowed), 2 a wrong command. Printed to a console, the text is shown as it is (Chinese and Japanese names too); printed to a pipe or a file, it is UTF-8 (PowerShell reads it so after `[Console]::OutputEncoding = [Text.Encoding]::UTF8`).

## The MCP server

`fsch.exe mcp` speaks the Model Context Protocol on stdin and stdout (JSON-RPC 2.0, a message a line). Registered once with an agent, as Settings › General › *Give it to an AI agent* copies it:

```sh
claude mcp add file-search -- "D:\Project-Code\.cache\file-search\app\fsch.exe" mcp
```

| tool | arguments | answers |
| --- | --- | --- |
| `search_files` | `query` (the words), `match` name \| path, `kind` all \| file \| folder, `regex`, `case_sensitive`, `sort`, `descending`, `limit` (50), `offset` | the rows as text (as the command line prints them) and as structured content |
| `run_bookmark` | `name`, `limit`, `offset`, `sort`, `descending` | the same, of a bookmark's newest query |
| `list_bookmarks` | | the bookmarks |
| `index_status` | | the locations and what they hold |

All are read-only (their annotations say so). The server connects to the app at the first call (starting it when it is not running) and again when it has ended since.

## Why so

- **The running app answers, nothing reads the drives twice.** The index is the app's: reading C: and a NAS again for each question would take minutes, and an index of its own per program would grow stale. A program asks for what the person sees, in the same words.
- **The loopback and a token, no port fixed.** Nothing of the network reaches it; the port is whatever is free; the token is read from a file only the person can read, as the app's own folders are. Its being off is a switch of the person's.
- **Reading by default, changing by the person's leave.** A search changes nothing; an agent adding a location or removing a bookmark does, so the person allows it, and never a setting.
- **A command line and an MCP server of the same client** (`core/src/client.rs`): a script and an agent see the same rows, the same errors.

## Where it is

`core/src/local_api.rs` (the server, the discovery file, what may be asked), `core/src/client.rs` (the client: finding or starting the app, the command line, the MCP server), `core/src/api.rs` (`search/simple`, `bookmark/run`), `core/src/bin/fsch.rs` and `app/src-tauri/src/main.rs` (both take the commands), `app/frontend/src/view/SettingsDialog.jsx` (*Other programs*). Tested on the Mac against `fsch serve` (which starts the local api too, its discovery file in its data folder): the command line, a refused change, a request without the token, the MCP session (initialize, tools/list, tools/call); and on pc-x17, over SSH, `fsch.exe status`, `search` and `mcp` against the app the person runs there (2026-12-13).
