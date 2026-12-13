//! The apis of the core, by name (doc/fsch_impl.md#the-apis): every answer is `{ code, message?, data? }`,
//! code 0 a success. The window and the command line's dev server are clients of these alone.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::{Value, json};

use crate::bookmark::BookmarkStore;
use crate::config::Config;
use crate::error::{Error, Result, conflict, invalid, not_found};
use crate::index::Index;
use crate::query::{Compiled, Query};
use crate::search::{Found, Sort};
use crate::tree::sep_native;

/// how many searches are kept to be read (the newest)
const FOUND_KEEP: usize = 6;

pub struct Api {
    /// itself, for what it starts that outlives a call (the local api)
    self_weak: std::sync::OnceLock<std::sync::Weak<Api>>,
    /// the local api other programs search through, started and stopped as the settings say
    pub local_api: crate::local_api::LocalApiHold,
    pub data_dir: PathBuf,
    pub config: Config,
    pub index: Arc<Index>,
    pub bookmarks: BookmarkStore,
    found_list: Mutex<VecDeque<Arc<Found>>>,
    found_next: AtomicU64,
}

pub fn answer_ok(data: Value) -> Value {
    json!({ "code": 0, "data": data })
}

pub fn answer_error(error: &Error) -> Value {
    json!({ "code": error.code, "message": error.message })
}

impl Api {
    /// the core over a data folder: its `workspace/` holds what the app keeps
    pub fn open(data_dir: &Path) -> Result<Api> {
        let workspace = data_dir.join(common_data_folder::WORKSPACE);
        std::fs::create_dir_all(&workspace)?;
        let config = Config::open(&workspace)?;
        let index = Index::open(&workspace)?;
        index.is_scan_on_start.store(config.get("index.scanOnStart").as_bool().unwrap_or(true), Ordering::Relaxed);
        index.is_ntfs_fast.store(config.get("index.ntfsFast").as_bool().unwrap_or(false), Ordering::Relaxed);
        Ok(Api {
            self_weak: std::sync::OnceLock::new(),
            local_api: crate::local_api::LocalApiHold::default(),
            data_dir: data_dir.to_path_buf(),
            config,
            index,
            bookmarks: BookmarkStore::open(&workspace)?,
            found_list: Mutex::new(VecDeque::new()),
            found_next: AtomicU64::new(1),
        })
    }

    /// the locations read and watched; the local api started where the settings say (`api_file`: its
    /// discovery file, None: the person's own, `local_api::discovery_file`)
    pub fn start(self: &Arc<Self>, api_file: Option<PathBuf>) {
        let _ = self.self_weak.set(Arc::downgrade(self));
        *self.local_api.file.lock().unwrap() = Some(api_file.unwrap_or_else(crate::local_api::discovery_file));
        self.index.start();
        self.local_api_apply();
    }

    /// the local api started or stopped as the setting api.isOn says
    pub fn local_api_apply(&self) {
        let is_on = self.config.get("api.isOn").as_bool().unwrap_or(true);
        let mut held = self.local_api.held.lock().unwrap();
        if !is_on {
            if let Some(one) = held.take() {
                one.stop();
            }
            return;
        }
        if held.is_some() {
            return;
        }
        let (Some(weak), Some(file)) = (self.self_weak.get(), self.local_api.file.lock().unwrap().clone()) else { return };
        match crate::local_api::start(weak.clone(), file) {
            Ok(one) => {
                *held = Some(one);
                self.local_api.problem.lock().unwrap().clear();
            }
            Err(error) => *self.local_api.problem.lock().unwrap() = error.message,
        }
    }

    /// at the end of the app: the local api stopped, its discovery file taken away
    pub fn local_api_stop(&self) {
        if let Some(one) = self.local_api.held.lock().unwrap().take() {
            one.stop();
        }
    }

    /// the executable the helper reading volumes is started from (the window's own)
    pub fn helper_exe_set(&self, exe: PathBuf) {
        self.index.exe_set(exe);
    }

    pub fn call(&self, name: &str, param: &Value) -> Value {
        match self.dispatch(name, param) {
            Ok(data) => answer_ok(data),
            Err(error) => answer_error(&error),
        }
    }

    fn dispatch(&self, name: &str, param: &Value) -> Result<Value> {
        let text = |key: &str| param[key].as_str().unwrap_or("").to_string();
        match name {
            "app/info" => Ok(json!({
                "version": env!("CARGO_PKG_VERSION"),
                "platform": std::env::consts::OS,
                "sep": sep_native().to_string(),
                "dataDir": self.data_dir.to_string_lossy(),
                "isElevated": crate::ntfs::is_elevated(),
                "localApi": self.local_api.view(),
                // the command line beside the executable (fsch.exe beside FileSearch.exe), for a program or an agent
                "cliPath": std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join(if cfg!(windows) { "fsch.exe" } else { "fsch" }))).filter(|one| one.exists()).map(|one| one.to_string_lossy().to_string()),
            })),
            "config/get" => Ok(self.config.view()),
            "config/set" => {
                let key = text("key");
                self.config.set(&key, &param["value"])?;
                match key.as_str() {
                    "recent.max" => self.bookmarks.recent_trim(param["value"].as_u64().unwrap_or(20) as usize)?,
                    "index.scanOnStart" => self.index.is_scan_on_start.store(param["value"].as_bool().unwrap_or(true), Ordering::Relaxed),
                    "index.ntfsFast" => self.index.is_ntfs_fast.store(param["value"].as_bool().unwrap_or(false), Ordering::Relaxed),
                    "api.isOn" => self.local_api_apply(),
                    _ => {}
                }
                Ok(self.config.view())
            }
            "drive/list" => Ok(json!({ "driveList": crate::drive::drive_list().iter().map(|one| one.view()).collect::<Vec<Value>>() })),
            "index/status" => Ok(self.index.status()),
            "location/add" => Ok(json!({ "location": self.index.location_add(param)? })),
            "location/update" => Ok(json!({ "location": self.index.location_update(&text("id"), param)? })),
            "location/remove" => {
                self.index.location_remove(&text("id"))?;
                Ok(json!({}))
            }
            "location/rescan" => {
                let id = text("id");
                if id.is_empty() {
                    for location in self.index.location_list().iter().filter(|one| one.is_enabled) {
                        let _ = self.index.scan(&location.id);
                    }
                } else {
                    self.index.scan(&id)?;
                }
                Ok(json!({}))
            }
            "ntfs/helperStart" => {
                let exe = self.index.exe().ok_or_else(|| conflict("only the window starts the helper reading volumes"))?;
                self.index.ntfs.helper_start(&exe)?;
                // once it is there, the locations it reads go on from their journals (or are read by it);
                // when it does not come, they are walked
                let index = Arc::clone(&self.index);
                std::thread::spawn(move || {
                    let until = Instant::now() + std::time::Duration::from_secs(150);
                    while Instant::now() < until && !index.ntfs.is_ready() && index.ntfs.helper_state() == "starting" {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                    }
                    if index.ntfs.is_ready() { index.ntfs_ready() } else { index.ntfs_unavailable() }
                });
                Ok(self.index.ntfs_status())
            }
            // the task set up once: Windows asks for permission once, and never again at a start
            "ntfs/taskInstall" => {
                let exe = self.index.exe().ok_or_else(|| conflict("only the window sets up the task of the helper"))?;
                crate::ntfs::task::install(&exe)?;
                self.index.task_state_read();
                std::thread::sleep(std::time::Duration::from_millis(600));
                Ok(self.index.ntfs_status())
            }
            "ntfs/taskRemove" => {
                crate::ntfs::task::remove()?;
                self.index.task_state_read();
                std::thread::sleep(std::time::Duration::from_millis(600));
                Ok(self.index.ntfs_status())
            }
            "query/check" => {
                let query: Query = serde_json::from_value(param["query"].clone()).map_err(|error| invalid(format!("the query cannot be read: {error}")))?;
                Ok(match Compiled::new(&query, sep_native()) {
                    Ok(_) => json!({ "problem": "" }),
                    Err(error) => json!({ "problem": error.message }),
                })
            }
            "search/run" => self.search_run(param),
            "search/simple" => self.search_simple(param),
            "bookmark/run" => self.bookmark_run(param),
            "search/rows" => {
                let found = self.found_of(param)?;
                let slots = self.index.slots.read().unwrap();
                let offset = param["offset"].as_u64().unwrap_or(0) as usize;
                let limit = param["limit"].as_u64().unwrap_or(100).min(2000) as usize;
                Ok(crate::search::rows(&found, &slots, offset, limit))
            }
            "search/paths" => {
                let found = self.found_of(param)?;
                let range_list: Vec<(usize, usize)> = param["rangeList"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|one| Some((one[0].as_u64()? as usize, one[1].as_u64()? as usize)))
                    .collect();
                let max = param["max"].as_u64().unwrap_or(100_000) as usize;
                let slots = self.index.slots.read().unwrap();
                Ok(json!({ "pathList": crate::search::paths(&found, &slots, &range_list, max) }))
            }
            "search/locate" => {
                let found = self.found_of(param)?;
                let key_list: Vec<String> = param["keyList"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
                Ok(json!({ "atList": crate::search::locate(&found, &key_list) }))
            }
            "bookmark/list" => Ok(self.bookmarks.list()),
            "bookmark/add" => Ok(json!({ "item": self.bookmarks.add(param)? })),
            "bookmark/folderAdd" => Ok(json!({ "item": self.bookmarks.folder_add(param)? })),
            "bookmark/update" => Ok(json!({ "item": self.bookmarks.update(param)? })),
            "bookmark/versionRestore" => Ok(json!({ "item": self.bookmarks.version_restore(param)? })),
            "bookmark/move" => {
                self.bookmarks.move_to(param)?;
                Ok(json!({}))
            }
            "bookmark/remove" => Ok(json!({ "removeCount": self.bookmarks.remove(param)? })),
            "recent/list" => Ok(self.bookmarks.recent_list()),
            "recent/touch" => {
                let max = self.config.get("recent.max").as_u64().unwrap_or(20) as usize;
                Ok(json!({ "item": self.bookmarks.recent_touch(param, max)? }))
            }
            "recent/remove" => {
                self.bookmarks.recent_remove(param)?;
                Ok(json!({}))
            }
            "recent/clear" => {
                self.bookmarks.recent_clear()?;
                Ok(json!({}))
            }
            _ => Err(not_found(format!("there is no api {name}"))),
        }
    }

    fn found_of(&self, param: &Value) -> Result<Arc<Found>> {
        let id = param["searchId"].as_u64().unwrap_or(0);
        self.found_list.lock().unwrap().iter().find(|one| one.id == id).cloned().ok_or_else(|| conflict(format!("the search {id} is no longer kept: search again")))
    }

    /// a search made and read in one call, kept nowhere (what a program asks): the query, or its words
    /// and options given flat (`text`, `target`, `kind`, `isRegex`, `isCase`, `expr`), `sort`, `offset`,
    /// `limit` (100; at most 10000) -> `{ total, ms, offset, rowList: [{ path, name, folder, isDir, size, mtime }] }`
    fn search_simple(&self, param: &Value) -> Result<Value> {
        let query_value = if param["query"].is_object() { param["query"].clone() } else { param.clone() };
        let query: Query = serde_json::from_value(query_value).map_err(|error| invalid(format!("the query cannot be read: {error}")))?;
        let mut sort: Sort = serde_json::from_value(param["sort"].clone()).unwrap_or_default();
        sort.is_folder_first = self.config.get("result.isFolderFirst").as_bool().unwrap_or(false);
        let offset = param["offset"].as_u64().unwrap_or(0) as usize;
        let limit = param["limit"].as_u64().unwrap_or(100).min(10_000) as usize;
        let compiled = Arc::new(Compiled::new(&query, sep_native())?);
        let started = Instant::now();
        let slots = self.index.slots.read().unwrap();
        let (ref_list, slot_list) = crate::search::run(&slots, &compiled, &sort);
        let ms = started.elapsed().as_millis() as u64;
        let total = ref_list.len();
        let found = Found { id: 0, ref_list, slot_list, compiled, sort, ms };
        let said = crate::search::rows(&found, &slots, offset, limit);
        let row_list: Vec<Value> = said["rowList"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|row| row["path"].is_string())
            .map(|row| json!({ "path": row["path"], "name": row["name"], "folder": row["folder"], "isDir": row["isDir"], "size": row["size"], "mtime": row["mtime"] }))
            .collect();
        Ok(json!({ "total": total, "ms": ms, "offset": offset, "rowList": row_list }))
    }

    /// a bookmark's newest query searched (by its `id`, or its `name`, case ignored): as search/simple
    fn bookmark_run(&self, param: &Value) -> Result<Value> {
        let list = self.bookmarks.list();
        let item_list = list["itemList"].as_array().cloned().unwrap_or_default();
        let id = param["id"].as_str().unwrap_or("");
        let name = param["name"].as_str().unwrap_or("").trim().to_lowercase();
        let found: Vec<&Value> = item_list
            .iter()
            .filter(|one| one["kind"] == "query" && (if !id.is_empty() { one["id"] == id } else { one["name"].as_str().unwrap_or("").to_lowercase() == name }))
            .collect();
        let item = match found.as_slice() {
            [one] => *one,
            [] => return Err(not_found(format!("there is no bookmark {}", if id.is_empty() { name.as_str() } else { id }))),
            _ => return Err(conflict(format!("{} bookmarks are named {name}: say which by its id", found.len()))),
        };
        let last = item["versionList"].as_array().and_then(|list| list.last()).cloned().unwrap_or(Value::Null);
        let mut asked = param.clone();
        asked["query"] = last["query"].clone();
        let mut said = self.search_simple(&asked)?;
        said["bookmark"] = json!({ "id": item["id"], "name": item["name"], "version": last["version"], "query": last["query"] });
        Ok(said)
    }

    fn search_run(&self, param: &Value) -> Result<Value> {
        let query: Query = serde_json::from_value(param["query"].clone()).map_err(|error| invalid(format!("the query cannot be read: {error}")))?;
        let mut sort: Sort = serde_json::from_value(param["sort"].clone()).unwrap_or_default();
        sort.is_folder_first = self.config.get("result.isFolderFirst").as_bool().unwrap_or(false);
        let compiled = Arc::new(Compiled::new(&query, sep_native())?);
        let started = Instant::now();
        let generation = self.index.generation.load(Ordering::Relaxed);
        let (ref_list, slot_list) = {
            let slots = self.index.slots.read().unwrap();
            crate::search::run(&slots, &compiled, &sort)
        };
        let ms = started.elapsed().as_millis() as u64;
        let id = self.found_next.fetch_add(1, Ordering::Relaxed);
        let total = ref_list.len();
        let found = Arc::new(Found { id, ref_list, slot_list, compiled, sort, ms });
        let mut list = self.found_list.lock().unwrap();
        list.push_back(found);
        while list.len() > FOUND_KEEP {
            list.pop_front();
        }
        Ok(json!({ "searchId": id, "total": total, "ms": ms, "generation": generation }))
    }
}
