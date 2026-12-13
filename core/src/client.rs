//! A program's side of the local api (doc/fsch_impl_api.md): the running app found by its discovery
//! file and asked over the loopback; the command line made of it (`fsch search …`), and an MCP server
//! (`fsch mcp`, JSON-RPC over stdin and stdout) through which an AI agent searches.
//!
//! The app holds the index: when it is not running, it is started (minimized) and waited for, unless
//! `--no-start` says not to.

use std::io::{BufRead, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::error::{Error, Result, conflict, external, invalid};

pub struct Client {
    port: u16,
    token: String,
}

impl Client {
    /// the running app, as its discovery file says (None: no file, or nobody answers there)
    pub fn find() -> Option<Client> {
        let file = crate::local_api::discovery_file();
        let said: Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
        let client = Client { port: said["port"].as_u64()? as u16, token: said["token"].as_str()?.to_string() };
        client.call("app/info", &json!({})).ok().map(|_| client)
    }

    /// an api of the running app: its data, or its refusal
    pub fn call(&self, name: &str, param: &Value) -> Result<Value> {
        let body = json!({ "name": name, "param": param }).to_string();
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).map_err(|error| conflict(format!("File Search does not answer: {error}")))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
        let head = format!(
            "POST /api HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            self.port,
            self.token,
            body.len()
        );
        stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(body.as_bytes())).map_err(|error| conflict(format!("File Search does not answer: {error}")))?;
        let mut said = Vec::new();
        stream.read_to_end(&mut said).map_err(|error| conflict(format!("File Search did not answer whole: {error}")))?;
        let split = said.windows(4).position(|one| one == b"\r\n\r\n").ok_or_else(|| external("File Search answered no http"))?;
        let head_text = String::from_utf8_lossy(&said[..split]).to_lowercase();
        let mut body = said[split + 4..].to_vec();
        if head_text.contains("transfer-encoding: chunked") {
            body = chunked_decode(&body);
        }
        let answer: Value = serde_json::from_slice(&body).map_err(|error| external(format!("File Search answered what is no json: {error}")))?;
        if answer["code"].as_i64() == Some(0) {
            Ok(answer["data"].clone())
        } else {
            Err(Error::new(answer["code"].as_i64().unwrap_or(-5) as i32, answer["message"].as_str().unwrap_or("refused").to_string()))
        }
    }
}

fn chunked_decode(mut bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let Some(line_end) = bytes.windows(2).position(|one| one == b"\r\n") else { break };
        let size = usize::from_str_radix(String::from_utf8_lossy(&bytes[..line_end]).trim(), 16).unwrap_or(0);
        if size == 0 || bytes.len() < line_end + 2 + size {
            break;
        }
        out.extend_from_slice(&bytes[line_end + 2..line_end + 2 + size]);
        bytes = &bytes[(line_end + 4 + size).min(bytes.len())..];
    }
    out
}

/// the window's executable: FSCH_APP, else beside this one (FileSearch.exe beside fsch.exe)
fn app_exe() -> Option<PathBuf> {
    if let Some(said) = std::env::var_os("FSCH_APP") {
        return Some(PathBuf::from(said));
    }
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let exe = dir.join(if cfg!(windows) { "FileSearch.exe" } else { "FileSearch" });
    exe.exists().then_some(exe)
}

/// the running app; when there is none and `is_start`, it is started minimized and waited for
pub fn connect(is_start: bool) -> Result<Client> {
    if let Some(client) = Client::find() {
        return Ok(client);
    }
    if !is_start {
        return Err(conflict("File Search is not running (or does not let programs search: Settings > General > Other programs)"));
    }
    let exe = app_exe().ok_or_else(|| conflict("File Search is not running, and its window (FileSearch.exe) is not beside this program to start it"))?;
    std::process::Command::new(&exe).arg("--minimized").spawn().map_err(|error| external(format!("{} could not be started: {error}", exe.display())))?;
    let until = Instant::now() + Duration::from_secs(60);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(400));
        if let Some(client) = Client::find() {
            return Ok(client);
        }
    }
    Err(conflict("File Search was started and did not answer within a minute (is its local api turned off?)"))
}

// ---- what is said of a row ----

/// a moment in ms since 1970, in this machine's zone: 2026-12-13 14:05 +09
pub fn time_text(ms: i64) -> String {
    use chrono::{Local, TimeZone};
    match Local.timestamp_millis_opt(ms).single() {
        Some(time) => {
            let offset = time.offset().local_minus_utc();
            let zone = if offset % 3600 == 0 { format!("{:+03}", offset / 3600) } else { format!("{:+03}{:02}", offset / 3600, (offset.abs() % 3600) / 60) };
            format!("{} {zone}", time.format("%Y-%m-%d %H:%M"))
        }
        None => String::new(),
    }
}

pub fn size_text(size: u64) -> String {
    let unit_list = ["B", "KB", "MB", "GB", "TB"];
    let mut value = size as f64;
    let mut at = 0;
    while value >= 1024.0 && at < unit_list.len() - 1 {
        value /= 1024.0;
        at += 1;
    }
    if at == 0 { format!("{size} B") } else { format!("{value:.1} {}", unit_list[at]) }
}

/// a search's answer as lines: how many, then a row a line (a folder ends with its separator)
pub fn rows_text(said: &Value) -> String {
    let row_list = said["rowList"].as_array().cloned().unwrap_or_default();
    let total = said["total"].as_u64().unwrap_or(0);
    let offset = said["offset"].as_u64().unwrap_or(0);
    let mut out = if row_list.is_empty() {
        format!("{total} found\n")
    } else {
        format!("{total} found, {}–{} shown:\n", offset + 1, offset + row_list.len() as u64)
    };
    for row in &row_list {
        let path = row["path"].as_str().unwrap_or("");
        if row["isDir"].as_bool() == Some(true) {
            out.push_str(&format!("{path}{}\t\t{}\n", crate::tree::sep_native(), row["mtime"].as_i64().map(time_text).unwrap_or_default()));
        } else {
            out.push_str(&format!("{path}\t{}\t{}\n", row["size"].as_u64().map(size_text).unwrap_or_default(), row["mtime"].as_i64().map(time_text).unwrap_or_default()));
        }
    }
    out
}

// ---- the command line ----

fn option<'a>(arg_list: &'a [String], name: &str) -> Option<&'a str> {
    arg_list.iter().position(|arg| arg == name).and_then(|at| arg_list.get(at + 1)).map(String::as_str)
}

fn flag(arg_list: &[String], name: &str) -> bool {
    arg_list.iter().any(|arg| arg == name)
}

/// the words of a command line: what is not an option or the value of one
fn word_list(arg_list: &[String]) -> Vec<String> {
    let valued = ["--limit", "--offset", "--sort"];
    let mut out = Vec::new();
    let mut at = 0;
    while at < arg_list.len() {
        let arg = &arg_list[at];
        if valued.contains(&arg.as_str()) {
            at += 2;
            continue;
        }
        if !arg.starts_with("--") {
            out.push(arg.clone());
        }
        at += 1;
    }
    out
}

/// the query and its reading of a command line (search, and the MCP tool of the same name)
fn search_param(text: &str, arg_list: &[String]) -> Value {
    json!({
        "query": {
            "text": text,
            "target": if flag(arg_list, "--path") { "path" } else { "name" },
            "kind": if flag(arg_list, "--files") { "file" } else if flag(arg_list, "--folders") { "folder" } else { "all" },
            "isRegex": flag(arg_list, "--regex"),
            "isCase": flag(arg_list, "--case"),
        },
        "sort": { "by": option(arg_list, "--sort").unwrap_or("name"), "isDesc": flag(arg_list, "--desc") },
        "limit": option(arg_list, "--limit").and_then(|said| said.parse::<u64>().ok()).unwrap_or(100),
        "offset": option(arg_list, "--offset").and_then(|said| said.parse::<u64>().ok()).unwrap_or(0),
    })
}

pub const CLI_HELP: &str = "File Search from a program: the running app asked (started minimized when it is not, unless --no-start)

  search <words…> [--path] [--files|--folders] [--regex] [--case]
         [--sort name|path|size|modified] [--desc] [--limit N] [--offset N] [--json]
                                 the words as typed in the app: a space is AND, \"a phrase\", a|b, !not,
                                 *.pdf, photos/2026 (a path), ext:pdf
  bookmark <name> [--limit N] [--offset N] [--json]      a bookmark's newest query searched
  bookmarks [--json]             the bookmarks
  status [--json]                the locations and what they hold
  call <api> [json]              any api open to programs (doc/fsch_impl_api.md), its answer as json
  mcp                            an MCP server on stdin/stdout, for an AI agent

Without --json a row is a line: its path (a folder ends with its separator), its size, when it changed.";

/// a command of the command line run: its exit code (0 done, 1 refused, 2 wrong command)
pub fn cli_main(arg_list: &[String]) -> i32 {
    let command = arg_list.first().map(String::as_str).unwrap_or("");
    let rest = arg_list.get(1..).unwrap_or(&[]);
    if command == "mcp" {
        return mcp_main();
    }
    if command.is_empty() || command == "help" || command == "--help" {
        println!("{CLI_HELP}");
        return if command.is_empty() { 2 } else { 0 };
    }
    let is_json = flag(rest, "--json");
    let said = connect(!flag(rest, "--no-start")).and_then(|client| match command {
        "search" => client.call("search/simple", &search_param(&word_list(rest).join(" "), rest)),
        "bookmark" => {
            let mut param = search_param("", rest);
            param["name"] = json!(word_list(rest).join(" "));
            client.call("bookmark/run", &param)
        }
        "bookmarks" => client.call("bookmark/list", &json!({})),
        "status" => client.call("index/status", &json!({})),
        "call" => {
            let param = rest.get(1).and_then(|text| serde_json::from_str(text).ok()).unwrap_or(json!({}));
            client.call(rest.first().map(String::as_str).unwrap_or(""), &param)
        }
        _ => Err(invalid(format!("{command} is no command\n\n{CLI_HELP}"))),
    });
    match said {
        Ok(data) => {
            if is_json || command == "call" {
                println!("{}", serde_json::to_string_pretty(&data).unwrap_or_default());
            } else {
                match command {
                    "search" | "bookmark" => print!("{}", rows_text(&data)),
                    "bookmarks" => print!("{}", bookmarks_text(&data)),
                    _ => print!("{}", status_text(&data)),
                }
            }
            let _ = std::io::stdout().flush();
            0
        }
        Err(error) => {
            eprintln!("{}", error.message);
            if error.code == crate::error::CODE_INVALID { 2 } else { 1 }
        }
    }
}

/// the bookmarks as lines: their folders, then each with its newest query
pub fn bookmarks_text(said: &Value) -> String {
    let item_list = said["itemList"].as_array().cloned().unwrap_or_default();
    let name_of = |id: &Value| item_list.iter().find(|one| &one["id"] == id).and_then(|one| one["name"].as_str()).unwrap_or("").to_string();
    let mut out = String::new();
    for item in item_list.iter().filter(|one| one["kind"] == "query") {
        let mut folder = Vec::new();
        let mut parent = item["parentId"].clone();
        while !parent.is_null() && folder.len() < 32 {
            folder.push(name_of(&parent));
            parent = item_list.iter().find(|one| one["id"] == parent).map(|one| one["parentId"].clone()).unwrap_or(Value::Null);
        }
        folder.reverse();
        let last = item["versionList"].as_array().and_then(|list| list.last()).cloned().unwrap_or(Value::Null);
        let place = if folder.is_empty() { String::new() } else { format!("{} / ", folder.join(" / ")) };
        out.push_str(&format!("{place}{}\t{}\t(version {}, id {})\n", item["name"].as_str().unwrap_or(""), last["query"]["text"].as_str().unwrap_or(""), last["version"], item["id"].as_str().unwrap_or("")));
    }
    if out.is_empty() { "no bookmark\n".into() } else { out }
}

pub fn status_text(said: &Value) -> String {
    let mut out = format!("{} indexed\n", said["itemCount"]);
    for one in said["locationList"].as_array().into_iter().flatten() {
        out.push_str(&format!("{}\t{}\t{} items\t{}\n", one["path"].as_str().unwrap_or(""), one["state"].as_str().unwrap_or(""), one["count"], one["source"].as_str().unwrap_or("")));
    }
    out
}

// ---- the MCP server ----

fn tool_list() -> Value {
    let query_schema = json!({
        "type": "object",
        "properties": {
            "query": { "type": "string", "description": "The words to find, as typed in File Search: a space is AND (any order), \"a phrase\", a|b (either), !word (not), wildcards *.pdf and IMG_????.jpg (the whole name), a word holding / or \\ is looked for in the whole path (photos/2026), ext:pdf;docx, file: or folder:. Empty: everything indexed." },
            "match": { "type": "string", "enum": ["name", "path"], "description": "What a word is looked for in: the names (default), or the whole paths." },
            "kind": { "type": "string", "enum": ["all", "file", "folder"], "description": "Files and folders (default), files only, folders only." },
            "regex": { "type": "boolean", "description": "Every word is a regular expression (still joined by spaces)." },
            "case_sensitive": { "type": "boolean" },
            "sort": { "type": "string", "enum": ["name", "path", "size", "modified"] },
            "descending": { "type": "boolean" },
            "limit": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "How many rows (default 50)." },
            "offset": { "type": "integer", "minimum": 0 }
        }
    });
    let mut bookmark_schema = query_schema.clone();
    bookmark_schema["properties"] = json!({
        "name": { "type": "string", "description": "The bookmark's name, as list_bookmarks says it." },
        "limit": query_schema["properties"]["limit"].clone(),
        "offset": query_schema["properties"]["offset"].clone(),
        "sort": query_schema["properties"]["sort"].clone(),
        "descending": query_schema["properties"]["descending"].clone()
    });
    bookmark_schema["required"] = json!(["name"]);
    json!([
        { "name": "search_files", "title": "Search files", "description": "Find files and folders by name or path among the drives and folders File Search indexes on this machine (network drives included, shown as mapped, e.g. Z:\\…). Answers at once: the index is in memory and kept current. Each row: the full path, its size, when it changed.", "inputSchema": query_schema, "annotations": { "readOnlyHint": true } },
        { "name": "run_bookmark", "title": "Search with a bookmark", "description": "Search with the newest version of a query the person bookmarked in File Search, by its name.", "inputSchema": bookmark_schema, "annotations": { "readOnlyHint": true } },
        { "name": "list_bookmarks", "title": "List bookmarks", "description": "The queries the person bookmarked in File Search: their folders, names and newest words.", "inputSchema": { "type": "object", "properties": {} }, "annotations": { "readOnlyHint": true } },
        { "name": "index_status", "title": "Index status", "description": "The drives and folders File Search indexes, how many items each holds, and whether one is being read.", "inputSchema": { "type": "object", "properties": {} }, "annotations": { "readOnlyHint": true } }
    ])
}

fn tool_call(client: &Client, name: &str, said: &Value) -> Result<(String, Value)> {
    let read = |key: &str| said[key].clone();
    let sort = json!({ "by": read("sort").as_str().unwrap_or("name"), "isDesc": read("descending").as_bool().unwrap_or(false) });
    let limit = read("limit").as_u64().unwrap_or(50).min(1000);
    let offset = read("offset").as_u64().unwrap_or(0);
    match name {
        "search_files" => {
            let param = json!({
                "query": {
                    "text": read("query").as_str().unwrap_or(""),
                    "target": read("match").as_str().unwrap_or("name"),
                    "kind": read("kind").as_str().unwrap_or("all"),
                    "isRegex": read("regex").as_bool().unwrap_or(false),
                    "isCase": read("case_sensitive").as_bool().unwrap_or(false),
                },
                "sort": sort, "limit": limit, "offset": offset,
            });
            let data = client.call("search/simple", &param)?;
            Ok((rows_text(&data), data))
        }
        "run_bookmark" => {
            let data = client.call("bookmark/run", &json!({ "name": read("name").as_str().unwrap_or(""), "sort": sort, "limit": limit, "offset": offset }))?;
            Ok((rows_text(&data), data))
        }
        "list_bookmarks" => {
            let data = client.call("bookmark/list", &json!({}))?;
            Ok((bookmarks_text(&data), data))
        }
        "index_status" => {
            let data = client.call("index/status", &json!({}))?;
            Ok((status_text(&data), data))
        }
        _ => Err(invalid(format!("there is no tool {name}"))),
    }
}

/// an MCP server on stdin and stdout (JSON-RPC 2.0, a message a line): the tools above, answered by
/// the running app (started when it is not)
pub fn mcp_main() -> i32 {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut client: Option<Client> = None;
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            let _ = writeln!(stdout, "{}", json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "parse error" } }));
            let _ = stdout.flush();
            continue;
        };
        let id = message["id"].clone();
        // a notification (no id) needs no answer
        if id.is_null() {
            continue;
        }
        let method = message["method"].as_str().unwrap_or("");
        let result = match method {
            "initialize" => Ok(json!({
                "protocolVersion": message["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "file-search", "title": "File Search", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "File Search indexes the drives and folders the person chose on this machine (network drives as mapped) and finds files by name or path at once. Use search_files to find files; paths come back as the person sees them.",
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tool_list() })),
            "tools/call" => {
                let name = message["params"]["name"].as_str().unwrap_or("");
                let said = message["params"]["arguments"].clone();
                if client.is_none() {
                    client = connect(true).ok();
                }
                let answer = match client.as_ref() {
                    Some(client) => tool_call(client, name, &said),
                    None => connect(true).and_then(|one| {
                        let answer = tool_call(&one, name, &said);
                        client = Some(one);
                        answer
                    }),
                };
                Ok(match answer {
                    Ok((text, data)) => json!({ "content": [{ "type": "text", "text": text }], "structuredContent": data, "isError": false }),
                    Err(error) => {
                        // the app may have ended since: found again at the next call
                        if error.code == crate::error::CODE_CONFLICT {
                            client = None;
                        }
                        json!({ "content": [{ "type": "text", "text": error.message }], "isError": true })
                    }
                })
            }
            _ => Err(json!({ "code": -32601, "message": format!("there is no method {method}") })),
        };
        let answer = match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
        };
        let _ = writeln!(stdout, "{answer}");
        let _ = stdout.flush();
    }
    0
}
