//! The local api (doc/fsch_impl_api.md): the running app answers other programs of this machine (a
//! script, the command line `fsch`, an AI agent through `fsch mcp`) with the same apis its window
//! calls, over http on the loopback.
//!
//! ```text
//! POST http://127.0.0.1:{port}/api            { "name": "search/simple", "param": { "text": "report 2026" } }
//! Authorization: Bearer {token}               -> { "code": 0, "data": { "total": …, "rowList": [ … ] } }
//! ```
//!
//! Its port and token are written, while the app runs, to the discovery file of the person's own
//! folder (`discovery_file`: `%LOCALAPPDATA%\FileSearch\api.json` on Windows), which no other person
//! can read; a program reads them there. A request without the token, or from a page in a browser
//! (it would need the token, which no page has, and a host other than the loopback), is refused.
//!
//! What a program may do: search and read (setting `api.isOn`); change locations, bookmarks and the
//! recent queries too only when the person allows it (`api.isWriteAllowed`). Settings are never changed.

use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use serde_json::{Value, json};

use crate::api::{Api, answer_error};
use crate::error::{Result, external, refused};

/// what a program may always ask (reading)
pub const READ_LIST: &[&str] = &[
    "app/info", "config/get", "drive/list", "index/status", "query/check", "search/simple", "search/run", "search/rows", "search/paths", "search/locate",
    "bookmark/list", "bookmark/run", "recent/list",
];
/// what a program may ask when the person allows programs to change things
pub const WRITE_LIST: &[&str] = &[
    "location/add", "location/update", "location/remove", "location/rescan", "bookmark/add", "bookmark/folderAdd", "bookmark/update", "bookmark/move",
    "bookmark/remove", "bookmark/versionRestore", "recent/touch", "recent/remove", "recent/clear",
];

/// where the running app says how to reach it: FSCH_API_FILE, else the person's own folder
/// (`%LOCALAPPDATA%\FileSearch\api.json`, `~/Library/Application Support/FileSearch/api.json`,
/// `~/.local/share/FileSearch/api.json`)
pub fn discovery_file() -> PathBuf {
    if let Some(said) = std::env::var_os("FSCH_API_FILE") {
        return PathBuf::from(said);
    }
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library").join("Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share")))
    };
    base.unwrap_or_else(std::env::temp_dir).join("FileSearch").join("api.json")
}

pub struct LocalApi {
    server: Arc<tiny_http::Server>,
    pub port: u16,
    pub token: String,
    pub file: PathBuf,
    is_stopped: Arc<AtomicBool>,
}

impl LocalApi {
    pub fn view(&self) -> Value {
        json!({ "url": format!("http://127.0.0.1:{}/api", self.port), "port": self.port, "file": self.file.to_string_lossy() })
    }

    pub fn stop(&self) {
        self.is_stopped.store(true, Ordering::Relaxed);
        self.server.unblock();
        // the file names this run only: another run may have written its own since
        if let Ok(text) = std::fs::read_to_string(&self.file) {
            if text.contains(&self.token) {
                let _ = std::fs::remove_file(&self.file);
            }
        }
    }
}

/// the local api of a core: started, on a free port of the loopback, its discovery file written
pub fn start(core: Weak<Api>, file: PathBuf) -> Result<LocalApi> {
    let server = tiny_http::Server::http(("127.0.0.1", 0)).map_err(|error| external(format!("the local api found no port: {error}")))?;
    let port = server.server_addr().to_ip().map(|address| address.port()).unwrap_or(0);
    let token = crate::util::id_new() + &crate::util::id_new() + &crate::util::id_new();
    let server = Arc::new(server);
    let is_stopped = Arc::new(AtomicBool::new(false));
    for _ in 0..4 {
        let (server, core, token, is_stopped) = (Arc::clone(&server), core.clone(), token.clone(), Arc::clone(&is_stopped));
        std::thread::spawn(move || {
            while !is_stopped.load(Ordering::Relaxed) {
                let Ok(request) = server.recv() else { break };
                if is_stopped.load(Ordering::Relaxed) {
                    break;
                }
                let Some(core) = core.upgrade() else { break };
                respond(&core, &token, request);
            }
        });
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let said = json!({
        "url": format!("http://127.0.0.1:{port}/api"),
        "port": port,
        "token": token,
        "pid": std::process::id(),
        "version": env!("CARGO_PKG_VERSION"),
        "apiList": READ_LIST,
    });
    std::fs::write(&file, serde_json::to_string_pretty(&said).unwrap_or_default())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
    }
    Ok(LocalApi { server, port, token, file, is_stopped })
}

fn respond(core: &Api, token: &str, mut request: tiny_http::Request) {
    let header = |key: &str, value: &str| tiny_http::Header::from_bytes(key.as_bytes(), value.as_bytes()).unwrap();
    fn header_of(request: &tiny_http::Request, name: &'static str) -> String {
        request.headers().iter().find(|one| one.field.equiv(name)).map(|one| one.value.as_str().to_string()).unwrap_or_default()
    }
    let host = header_of(&request, "Host");
    let auth = header_of(&request, "Authorization");
    let mut body = Vec::new();
    let _ = request.as_reader().take(16 << 20).read_to_end(&mut body);
    let is_loopback = host.is_empty() || host.starts_with("127.0.0.1") || host.starts_with("localhost") || host.starts_with("[::1]");
    let (status, answer) = if !is_loopback {
        (403, answer_error(&refused("the local api answers only on this machine")))
    } else if auth.strip_prefix("Bearer ").map(str::trim) != Some(token) {
        (401, answer_error(&refused("no token, or another: read it from the discovery file of the running app")))
    } else if request.url() != "/api" || request.method() != &tiny_http::Method::Post {
        (404, answer_error(&crate::error::not_found("POST /api { name, param }")))
    } else {
        let said: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let name = said["name"].as_str().unwrap_or("");
        let is_write_allowed = core.config.get("api.isWriteAllowed").as_bool().unwrap_or(false);
        if READ_LIST.contains(&name) || (is_write_allowed && WRITE_LIST.contains(&name)) {
            (200, core.call(name, &said["param"]))
        } else if WRITE_LIST.contains(&name) {
            (200, answer_error(&refused(format!("{name} changes File Search: the person allows it in Settings > General > Other programs"))))
        } else {
            (200, answer_error(&refused(format!("{name} is not open to other programs"))))
        }
    };
    let response = tiny_http::Response::from_string(answer.to_string()).with_status_code(status).with_header(header("Content-Type", "application/json; charset=utf-8")).with_header(header("Cache-Control", "no-store"));
    let _ = request.respond(response);
}

/// the local api held by a core, started and stopped as its settings say
#[derive(Default)]
pub struct LocalApiHold {
    pub held: Mutex<Option<LocalApi>>,
    pub file: Mutex<Option<PathBuf>>,
    pub problem: Mutex<String>,
}

impl LocalApiHold {
    pub fn view(&self) -> Value {
        let held = self.held.lock().unwrap();
        json!({
            "isOn": held.is_some(),
            "url": held.as_ref().map(|one| format!("http://127.0.0.1:{}/api", one.port)),
            "file": self.file.lock().unwrap().as_ref().map(|one| one.to_string_lossy().to_string()),
            "problem": self.problem.lock().unwrap().clone(),
        })
    }
}
