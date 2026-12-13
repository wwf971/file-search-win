//! The command line of File Search (doc/fsch_impl_api.md#the-command-line): a client of the running
//! app, delivered beside it (`fsch.exe`), for a program, a script or an AI agent; and the commands of
//! whoever develops the app.
//!
//! ```text
//! fsch search <words…> [options]                the running app asked (client.rs: CLI_HELP)
//! fsch bookmark <name> | bookmarks | status | call <api> [json]
//! fsch mcp                                      an MCP server on stdin/stdout, for an AI agent
//!
//! fsch serve [--port N] [--data DIR]            developed: the apis over http for the page in a browser
//! fsch walk <folder>                            developed: a folder walked: how many entries, how long
//! fsch walk-search <folder> <words> [--path] [--regex] [--limit N]
//! fsch ntfs <C:> [words]                        developed: a volume's file table read (an administrator's)
//! fsch core-call <api> [json] [--data DIR]      developed: one api of a core opened here (nothing started)
//! fsch --ntfs-helper --port N --token T         the helper reading volumes (started by the window, elevated)
//! ```
//!
//! The data folder of the developed commands: `--data`, else FSCH_DATA_DIR, else a folder of the
//! system's temporary files.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use fsch::api::Api;
use fsch::query::{Compiled, Query};
use fsch::search::{Found, Slot, Sort};
use fsch::tree::sep_native;
use fsch::walk::{Exclude, WalkOption, walk};
use serde_json::{Value, json};

fn option<'a>(arg_list: &'a [String], name: &str) -> Option<&'a str> {
    arg_list.iter().position(|arg| arg == name).and_then(|at| arg_list.get(at + 1)).map(String::as_str)
}

fn flag(arg_list: &[String], name: &str) -> bool {
    arg_list.iter().any(|arg| arg == name)
}

fn fail(message: impl std::fmt::Display) -> i32 {
    eprintln!("{message}");
    2
}

fn data_dir(arg_list: &[String]) -> PathBuf {
    if let Some(said) = option(arg_list, "--data") {
        return PathBuf::from(said);
    }
    if let Some(said) = std::env::var_os("FSCH_DATA_DIR") {
        return PathBuf::from(said);
    }
    std::env::temp_dir().join("fsch-dev-data")
}

fn search_print(slot_list: &[Slot], query: Query, limit: usize) -> i32 {
    let compiled = match Compiled::new(&query, sep_native()) {
        Ok(compiled) => Arc::new(compiled),
        Err(error) => return fail(error),
    };
    let started = Instant::now();
    let (ref_list, slot_ids) = fsch::search::run(slot_list, &compiled, &Sort::default());
    let ms = started.elapsed().as_millis();
    let found = Found { id: 1, ref_list, slot_list: slot_ids, compiled, sort: Sort::default(), ms: ms as u64 };
    let rows = fsch::search::rows(&found, slot_list, 0, limit);
    for row in rows["rowList"].as_array().into_iter().flatten() {
        println!("{}", row["path"].as_str().unwrap_or(""));
    }
    println!("found {} in {ms} ms", found.ref_list.len());
    0
}

fn serve(arg_list: &[String]) -> i32 {
    let port: u16 = option(arg_list, "--port").and_then(|said| said.parse().ok()).unwrap_or(45440);
    let server = match tiny_http::Server::http(("127.0.0.1", port)) {
        Ok(server) => Arc::new(server),
        Err(error) => return fail(format!("the port {port} could not be listened on: {error}")),
    };
    let core = match Api::open(&data_dir(arg_list)) {
        Ok(core) => Arc::new(core),
        Err(error) => return fail(error),
    };
    // its local api answers programs too, its discovery file in its data folder (FSCH_API_FILE names it)
    core.start(Some(std::env::var_os("FSCH_API_FILE").map(PathBuf::from).unwrap_or_else(|| core.data_dir.join("api.json"))));
    println!("fsch serve: http://127.0.0.1:{port}/api (POST {{ name, param }}), data in {}; local api: {}", core.data_dir.display(), core.local_api.view());
    let mut worker_list = Vec::new();
    for _ in 0..4 {
        let (server, core) = (Arc::clone(&server), Arc::clone(&core));
        worker_list.push(std::thread::spawn(move || {
            let header = |key: &str, value: &str| tiny_http::Header::from_bytes(key.as_bytes(), value.as_bytes()).unwrap();
            loop {
                let Ok(mut request) = server.recv() else { break };
                let mut body = Vec::new();
                let _ = request.as_reader().read_to_end(&mut body);
                let (status, answer) = if request.method() == &tiny_http::Method::Options {
                    (204, String::new())
                } else if request.url().starts_with("/api") {
                    let said: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                    (200, core.call(said["name"].as_str().unwrap_or(""), &said["param"]).to_string())
                } else {
                    (404, String::new())
                };
                let response = tiny_http::Response::from_string(answer)
                    .with_status_code(status)
                    .with_header(header("Content-Type", "application/json; charset=utf-8"))
                    .with_header(header("Access-Control-Allow-Origin", "*"))
                    .with_header(header("Access-Control-Allow-Headers", "content-type"))
                    .with_header(header("Cache-Control", "no-store"));
                let _ = request.respond(response);
            }
        }));
    }
    // what the locations hold is saved when the server is stopped (Ctrl+C): the next start reads it back
    let saver = Arc::clone(&core);
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
            saver.index.save_all();
        }
    });
    for worker in worker_list {
        let _ = worker.join();
    }
    0
}

fn main() {
    let arg_list: Vec<String> = std::env::args().skip(1).collect();
    if flag(&arg_list, "--ntfs-helper") {
        let port = option(&arg_list, "--port").and_then(|said| said.parse().ok()).unwrap_or(0);
        std::process::exit(fsch::ntfs::helper::main(port, option(&arg_list, "--token").unwrap_or("")));
    }
    if flag(&arg_list, "--ntfs-helper-request") {
        std::process::exit(fsch::ntfs::helper::main_request());
    }
    let rest = arg_list.get(1..).unwrap_or(&[]);
    let code = match arg_list.first().map(String::as_str) {
        Some("serve") => serve(rest),
        Some("core-call") => match Api::open(&data_dir(rest)) {
            Ok(core) => {
                let param: Value = rest.get(1).filter(|one| !one.starts_with("--")).and_then(|text| serde_json::from_str(text).ok()).unwrap_or(json!({}));
                let answer = core.call(rest.first().map(String::as_str).unwrap_or(""), &param);
                println!("{}", serde_json::to_string_pretty(&answer).unwrap_or_default());
                if answer["code"] == 0 { 0 } else { 1 }
            }
            Err(error) => fail(error),
        },
        Some("walk") | Some("walk-search") => {
            let Some(folder) = rest.first() else { std::process::exit(fail("which folder")) };
            let started = Instant::now();
            let walk_option = WalkOption::new(Exclude::new(&[]), if fsch::drive::is_remote(folder) { 16 } else { 6 });
            match walk(folder, sep_native(), &walk_option) {
                Ok(tree) => {
                    println!("walked {} entries of {} in {} ms", tree.count(), tree.root, started.elapsed().as_millis());
                    if arg_list[0] == "walk" {
                        0
                    } else {
                        let query = Query {
                            text: rest.get(1).cloned().unwrap_or_default(),
                            target: if flag(rest, "--path") { "path".into() } else { "name".into() },
                            is_regex: flag(rest, "--regex"),
                            ..Query::default()
                        };
                        let limit = option(rest, "--limit").and_then(|said| said.parse().ok()).unwrap_or(20);
                        search_print(&[Slot { id: "cli".into(), tree }], query, limit)
                    }
                }
                Err(error) => fail(error),
            }
        }
        Some("ntfs") => {
            let volume = rest.first().map(String::as_str).unwrap_or("C:");
            let started = Instant::now();
            match fsch::ntfs::volume_read(volume, &|_| {}) {
                Ok((list, journal_id, usn)) => {
                    println!("read {} records of {volume} in {} ms (journal {journal_id}, next change {usn})", list.len(), started.elapsed().as_millis());
                    let root = format!("{volume}\\");
                    match fsch::ntfs::frn_of(&root) {
                        Ok(frn) => {
                            let built = Instant::now();
                            let tree = fsch::ntfs::tree_build(&root, frn, &list, &Exclude::new(&[]));
                            println!("a tree of {} entries made in {} ms", tree.count(), built.elapsed().as_millis());
                            match rest.get(1) {
                                Some(words) => search_print(&[Slot { id: "cli".into(), tree }], Query { text: words.clone(), ..Query::default() }, 20),
                                None => 0,
                            }
                        }
                        Err(error) => fail(error),
                    }
                }
                Err(error) => fail(error),
            }
        }
        // the running app asked: search, bookmark, bookmarks, status, call, mcp, help
        _ => fsch::client::cli_main(&arg_list),
    };
    std::process::exit(code);
}
