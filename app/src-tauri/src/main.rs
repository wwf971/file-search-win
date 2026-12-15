//! The window of File Search (doc/fsch_impl_window.md): one window over the core, whose page calls the
//! core's apis through one command (`api_call`); the apis `shell/*` are the window's own (files opened,
//! shown, put on the clipboard, dragged out: `shell.rs`).
//!
//! ```text
//! FileSearch.exe                       the window (a second start shows the first one's)
//! FileSearch.exe --minimized           the window, minimized (started by a program that needs the index)
//! FileSearch.exe --quit                the copy running asked to end (a delivery replacing its file)
//! FileSearch.exe --ntfs-helper …       the helper reading NTFS volumes, started elevated by the window
//! FileSearch.exe --ntfs-helper-request the helper, started by the task set up once (no question of Windows)
//! FileSearch.exe search … | mcp | …    the command line (as fsch.exe beside it, which waits in a console)
//! ```
//!
//! While it runs, the window's core answers other programs over the loopback (the local api,
//! doc/fsch_impl_api.md): its discovery file is `%LOCALAPPDATA%\FileSearch\api.json` (a copy given
//! FSCH_DATA_DIR writes it in that folder instead, so it never takes the place of the person's own).
//!
//! The data: FSCH_DATA_DIR, else where `data-location.yaml` of the default folder says, else the default:
//! the folder `data` beside the folder of the executable (developed: `data-dev/` of the repository).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod shell;

use std::path::PathBuf;
use std::sync::Arc;

use fsch::api::{Api, answer_error, answer_ok};
use serde_json::Value;
use tauri::{AppHandle, Manager, RunEvent};

pub const MAIN: &str = "main";
/// what the page is told when its window's frame is pressed (the title bar), which it never sees itself
const EVENT_FRAME_PRESS: &str = "window-frame-press";

fn core_of(app: &AppHandle) -> Arc<Api> {
    Arc::clone(&app.state::<Arc<Api>>())
}

/// an api called by the page: the core's, or the window's own (`shell/*`)
#[tauri::command]
async fn api_call(app: AppHandle, name: String, param: Option<Value>) -> Result<Value, String> {
    let param = param.unwrap_or(Value::Null);
    if name.starts_with("shell/") {
        return Ok(match shell::call(&app, &name, &param).await {
            Ok(data) => answer_ok(data),
            Err(message) => answer_error(&fsch::error::external(message)),
        });
    }
    if name == "app/quit" {
        app.exit(0);
        return Ok(answer_ok(Value::Null));
    }
    let core = core_of(&app);
    // a search of millions of names takes a moment: never on the window's thread
    tauri::async_runtime::spawn_blocking(move || core.call(&name, &param)).await.map_err(|error| error.to_string())
}

fn data_dir_default() -> PathBuf {
    if cfg!(debug_assertions) {
        return PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("data-dev");
    }
    let exe_dir = std::env::current_exe().ok().and_then(|exe| exe.parent().map(PathBuf::from)).unwrap_or_else(|| PathBuf::from("."));
    exe_dir.parent().map(PathBuf::from).unwrap_or(exe_dir).join("data")
}

fn data_dir() -> PathBuf {
    if let Some(said) = std::env::var_os("FSCH_DATA_DIR") {
        let said = said.to_string_lossy().to_string();
        return fsch::util::path_expand(&said).unwrap_or_else(|_| PathBuf::from(said));
    }
    fsch::util::location_read(&data_dir_default())
}

/// a program run from a console: the window's executable has none of its own (it is a program of the
/// desktop), so it writes to the console it was started from
#[cfg(windows)]
fn console_attach() {
    use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
    use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
    unsafe {
        // started by a program reading what it prints (a pipe): it writes there already
        if GetStdHandle(STD_OUTPUT_HANDLE).is_ok_and(|handle| !handle.is_invalid() && !handle.0.is_null()) {
            return;
        }
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            return;
        }
        if let Ok(handle) = CreateFileW(windows::core::w!("CONOUT$"), (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) {
            let _ = SetStdHandle(STD_OUTPUT_HANDLE, handle);
            let _ = SetStdHandle(STD_ERROR_HANDLE, handle);
        }
    }
}

#[cfg(not(windows))]
fn console_attach() {}

/// a press on the window's title bar (or its buttons, its edges) told to the page, which closes the menu
/// open: the page sees no press there, a desktop program's menu closes at one. Told from another thread,
/// as the window's own message is being handled
fn frame_press_follow(app: &AppHandle) {
    #[cfg(windows)]
    if let Some(window) = app.get_webview_window(MAIN) {
        let Ok(hwnd) = window.hwnd() else { return };
        let handle = app.clone();
        let told = move || {
            let handle = handle.clone();
            std::thread::spawn(move || {
                use tauri::Emitter;
                let _ = handle.emit_to(MAIN, EVENT_FRAME_PRESS, ());
            });
        };
        if let Err(error) = common_system::window_frame_press_follow(hwnd.0 as isize, told) {
            eprintln!("File Search: {}", error.message);
        }
    }
    #[cfg(not(windows))]
    let _ = (app, EVENT_FRAME_PRESS);
}

const CLI_COMMAND_LIST: &[&str] = &["search", "bookmark", "bookmarks", "status", "call", "mcp", "help", "--help"];

fn main() {
    let arg_list: Vec<String> = std::env::args().collect();
    // the helper reading NTFS volumes: no window, it answers the window that started it
    if arg_list.iter().any(|arg| arg == "--ntfs-helper") {
        let option = |name: &str| arg_list.iter().position(|arg| arg == name).and_then(|at| arg_list.get(at + 1)).cloned();
        let port = option("--port").and_then(|said| said.parse().ok()).unwrap_or(0);
        std::process::exit(fsch::ntfs::helper::main(port, &option("--token").unwrap_or_default()));
    }
    if arg_list.iter().any(|arg| arg == "--ntfs-helper-request") {
        std::process::exit(fsch::ntfs::helper::main_request());
    }
    // the command line: the running app asked, no window of this process
    if arg_list.get(1).is_some_and(|first| CLI_COMMAND_LIST.contains(&first.as_str())) {
        console_attach();
        std::process::exit(fsch::client::cli_main(&arg_list[1..]));
    }
    let is_minimized = arg_list.iter().any(|arg| arg == "--minimized");
    let is_quit = arg_list.iter().any(|arg| arg == "--quit");
    let data_dir = data_dir();
    let core = match Api::open(&data_dir) {
        Ok(core) => Arc::new(core),
        Err(error) => {
            eprintln!("File Search could not open its data folder {}: {}", data_dir.display(), error.message);
            std::process::exit(1);
        }
    };
    if let Ok(exe) = std::env::current_exe() {
        core.helper_exe_set(exe);
    }
    let builder = tauri::Builder::default();
    // one copy a data folder: a second start shows the first one's window (or, --quit, ends it). A copy
    // given a data folder of its own (FSCH_DATA_DIR: a test) runs beside it
    let builder = if std::env::var_os("FSCH_DATA_DIR").is_none() {
        builder.plugin(tauri_plugin_single_instance::init(|app, arg_list, _dir| {
            if arg_list.iter().any(|arg| arg == "--quit") {
                core_of(app).index.save_all();
                app.exit(0);
                return;
            }
            if let Some(window) = app.get_webview_window(MAIN) {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
    } else {
        builder
    };
    let core_setup = Arc::clone(&core);
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(core)
        .invoke_handler(tauri::generate_handler![api_call])
        .setup(move |app| {
            if is_quit {
                // --quit with no copy running: nothing to end
                app.handle().exit(0);
                return Ok(());
            }
            // the local api: its discovery file the person's own, or a copy's own in its data folder
            let api_file = std::env::var_os("FSCH_DATA_DIR").map(|_| core_setup.data_dir.join("api.json"));
            core_setup.start(api_file);
            if is_minimized {
                if let Some(window) = app.get_webview_window(MAIN) {
                    let _ = window.minimize();
                }
            }
            frame_press_follow(app.handle());
            // local NTFS drives read from their file table: the helper asked for at each start (Windows asks the person)
            if core_setup.config.get("index.ntfsFast").as_bool() == Some(true) && !fsch::ntfs::is_elevated() {
                let core = Arc::clone(&core_setup);
                std::thread::spawn(move || {
                    core.call("ntfs/helperStart", &Value::Null);
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the window of File Search could not be opened")
        .run(|app, event| {
            // what the locations hold kept for the next start, read back at once there
            if let RunEvent::Exit = event {
                let core = core_of(app);
                core.local_api_stop();
                core.index.save_all();
            }
        });
}
