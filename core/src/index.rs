//! The index (doc/fsch_core.md#the-index): the locations a person added, each read into a tree and
//! kept current, searched together.
//!
//! A location is read when the app starts: its tree kept on disk at the last run is read back first,
//! so it is searched at once, while it is read again (scanned) in the background and replaced when
//! done. While the app runs, a location is watched (the system says what changed under it: on a
//! network share the server says it), and each change is put into its tree; what changed while it was
//! being scanned is put into the new tree again once it is in place. A location may be scanned again
//! every so many minutes (a share whose server says little), or by hand.
//!
//! How a location is read: by walking its folders (`walk.rs`), the way for any folder; or, a local
//! NTFS volume, from its file table, followed by its change journal (`ntfs.rs`), which needs the
//! permission of an administrator.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{Result, conflict, invalid, not_found};
use crate::search::Slot;
use crate::tree::{FLAG_DIR, FLAG_LINK, Tree, lower_of, root_normal, sep_native};
use crate::util::{id_new, json_read, json_write, time_now};
use crate::walk::{Exclude, WalkOption, child_of, walk, walk_under};

/// what a new location leaves out unless the person says otherwise
pub const EXCLUDE_DEFAULT: [&str; 2] = ["$RECYCLE.BIN", "System Volume Information"];

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Location {
    pub id: String,
    /// as shown, opened and copied: what the person added (`Z:\media`)
    pub path: String,
    /// auto | walk | ntfs: how it is read (auto: from the file table when it can be, else walked)
    pub method: String,
    pub exclude_list: Vec<String>,
    pub is_watched: bool,
    /// scanned again every so many minutes (0: never: watching keeps it current)
    pub rescan_minutes: u32,
    pub is_enabled: bool,
    pub created_at: String,
}

impl Default for Location {
    fn default() -> Self {
        Location { id: String::new(), path: String::new(), method: "auto".into(), exclude_list: Vec::new(), is_watched: true, rescan_minutes: 0, is_enabled: true, created_at: String::new() }
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct LocationFile {
    format_version: u32,
    location_list: Vec<Location>,
}

/// what a location is doing, said to the page
#[derive(Clone, Debug, Default)]
pub struct LocationState {
    /// waiting | loading | scanning | ready | problem | off
    pub state: String,
    /// walk | ntfs: how it was read
    pub source: String,
    pub scanned_at: String,
    pub scan_ms: u64,
    /// read back from the disk, not scanned yet in this run
    pub is_saved_copy: bool,
    pub problem: String,
    /// on | off | a problem
    pub watch: String,
    /// gone on from where its journal stood at the last run, nothing read anew
    pub is_resumed: bool,
    pub change_count: u64,
}

struct Runner {
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU64>,
    is_scanning: Arc<AtomicBool>,
    /// what changed while a scan goes, put into its tree once it is in place
    pending: Arc<Mutex<Vec<PathBuf>>>,
    watcher: Option<RecommendedWatcher>,
    scan_last: Instant,
    /// what the tree was when last saved: its version and its place in its journal
    saved_key: (u64, i64),
    saved_at: Instant,
}

pub struct Index {
    dir: PathBuf,
    location_file: PathBuf,
    pub slots: RwLock<Vec<Slot>>,
    /// changes whenever what a search finds may have changed
    pub generation: AtomicU64,
    location_list: Mutex<Vec<Location>>,
    state_by_id: Mutex<HashMap<String, LocationState>>,
    runner_by_id: Mutex<HashMap<String, Runner>>,
    /// a scan of every location when the app starts (config index.scanOnStart)
    pub is_scan_on_start: AtomicBool,
    /// local NTFS volumes read from their file table (config index.ntfsFast)
    pub is_ntfs_fast: AtomicBool,
    pub ntfs: crate::ntfs::NtfsHub,
    /// the executable the helper is started from (the window's own), and the state of the task set up
    /// once for it (none | installed | other), read once: asking the system takes a moment
    exe: Mutex<Option<PathBuf>>,
    task_state: Mutex<String>,
}

impl Index {
    pub fn open(workspace: &Path) -> Result<Arc<Index>> {
        let location_file = workspace.join("locations.json");
        let held: LocationFile = json_read(&location_file)?.unwrap_or_default();
        Ok(Arc::new(Index {
            dir: workspace.join("index"),
            location_file,
            slots: RwLock::new(Vec::new()),
            generation: AtomicU64::new(1),
            location_list: Mutex::new(held.location_list),
            state_by_id: Mutex::new(HashMap::new()),
            runner_by_id: Mutex::new(HashMap::new()),
            is_scan_on_start: AtomicBool::new(true),
            is_ntfs_fast: AtomicBool::new(false),
            ntfs: crate::ntfs::NtfsHub::default(),
            exe: Mutex::new(None),
            task_state: Mutex::new("none".into()),
        }))
    }

    fn location_save(&self) -> Result<()> {
        let list = self.location_list.lock().unwrap().clone();
        json_write(&self.location_file, &LocationFile { format_version: 1, location_list: list })
    }

    pub fn location_list(&self) -> Vec<Location> {
        self.location_list.lock().unwrap().clone()
    }

    fn location_of(&self, id: &str) -> Option<Location> {
        self.location_list.lock().unwrap().iter().find(|one| one.id == id).cloned()
    }

    fn snapshot_file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.idx"))
    }

    fn state_set(&self, id: &str, change: impl FnOnce(&mut LocationState)) {
        let mut held = self.state_by_id.lock().unwrap();
        change(held.entry(id.to_string()).or_default());
    }

    fn generation_bump(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    /// every location started: read back, watched, scanned; then the clock of rescans and saving
    pub fn start(self: &Arc<Self>) {
        for location in self.location_list() {
            self.location_start(&location, self.is_scan_on_start.load(Ordering::Relaxed));
        }
        let index = Arc::clone(self);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(20));
                index.tick();
            }
        });
    }

    /// what the clock does: a location due scanned again, a tree changed since it was saved saved
    fn tick(self: &Arc<Self>) {
        let mut due_list = Vec::new();
        let mut save_list = Vec::new();
        {
            let runner_by_id = self.runner_by_id.lock().unwrap();
            for location in self.location_list().iter().filter(|one| one.is_enabled) {
                let Some(runner) = runner_by_id.get(&location.id) else { continue };
                if location.rescan_minutes > 0 && !runner.is_scanning.load(Ordering::Relaxed) && runner.scan_last.elapsed() > Duration::from_secs(location.rescan_minutes as u64 * 60) {
                    due_list.push(location.id.clone());
                }
                if runner.saved_at.elapsed() > Duration::from_secs(120) {
                    save_list.push(location.id.clone());
                }
            }
        }
        for id in due_list {
            let _ = self.scan(&id);
        }
        for id in save_list {
            self.save(&id);
        }
    }

    /// a location's tree written to the disk, when it changed since it was last
    pub fn save(&self, id: &str) {
        let key = self.slots.read().unwrap().iter().find(|slot| slot.id == id).map(|slot| (slot.tree.version, slot.tree.journal.as_ref().map_or(0, |one| one.usn)));
        let Some(key) = key else { return };
        {
            let mut runner_by_id = self.runner_by_id.lock().unwrap();
            let Some(runner) = runner_by_id.get_mut(id) else { return };
            runner.saved_at = Instant::now();
            if runner.saved_key == key || runner.is_scanning.load(Ordering::Relaxed) {
                return;
            }
            runner.saved_key = key;
        }
        let slots = self.slots.read().unwrap();
        if let Some(slot) = slots.iter().find(|slot| slot.id == id) {
            let _ = slot.tree.save(&self.snapshot_file(id));
        }
    }

    pub fn save_all(&self) {
        for location in self.location_list() {
            self.save(&location.id);
        }
    }

    fn location_start(self: &Arc<Self>, location: &Location, is_scan: bool) {
        if !location.is_enabled {
            self.state_set(&location.id, |state| {
                *state = LocationState { state: "off".into(), ..LocationState::default() };
            });
            return;
        }
        let runner = Runner {
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(AtomicU64::new(0)),
            is_scanning: Arc::new(AtomicBool::new(false)),
            pending: Arc::new(Mutex::new(Vec::new())),
            watcher: None,
            scan_last: Instant::now(),
            saved_key: (0, 0),
            saved_at: Instant::now(),
        };
        self.runner_by_id.lock().unwrap().insert(location.id.clone(), runner);
        self.state_set(&location.id, |state| {
            *state = LocationState { state: "loading".into(), ..LocationState::default() };
        });
        let index = Arc::clone(self);
        let location = location.clone();
        std::thread::spawn(move || {
            // the tree of the last run, searched at once
            let file = index.snapshot_file(&location.id);
            let (is_read_back, has_journal) = match Tree::load(&file) {
                Ok(tree) if tree.root == root_normal(&location.path, sep_native()) => {
                    let key = (tree.version, tree.journal.as_ref().map_or(0, |one| one.usn));
                    let has_journal = tree.journal.is_some();
                    let read_at = tree.read_at.clone();
                    index.slot_put(&location.id, tree);
                    if let Some(runner) = index.runner_by_id.lock().unwrap().get_mut(&location.id) {
                        runner.saved_key = key;
                    }
                    index.state_set(&location.id, |state| {
                        state.state = "ready".into();
                        state.is_saved_copy = true;
                        state.scanned_at = read_at;
                    });
                    (true, has_journal)
                }
                _ => (false, false),
            };
            let source = index.source_of(&location);
            // read from its file table last time: it goes on from where its journal stood, as Everything
            // does, nothing read anew (now, or once the helper reading volumes is there)
            if index.ntfs_wanted(&location) && has_journal {
                if source == "ntfs" {
                    index.ntfs_resume(&location.id);
                } else {
                    index.state_set(&location.id, |state| state.watch = "waiting for the helper".into());
                }
                return;
            }
            if index.ntfs_wanted(&location) && is_read_back && !index.ntfs.is_ready() {
                // to be read from its file table once the helper is there: nothing walked meanwhile
                index.state_set(&location.id, |state| state.watch = "waiting for the helper".into());
                return;
            }
            if source == "walk" {
                let _ = crate::drive::reachable_make(&location.path);
                index.watch_start(&location);
            }
            if is_scan || !is_read_back {
                let _ = index.scan(&location.id);
            } else {
                index.state_set(&location.id, |state| state.source = source.into());
            }
        });
    }

    fn slot_put(&self, id: &str, tree: Tree) {
        let mut slots = self.slots.write().unwrap();
        match slots.iter_mut().find(|slot| slot.id == id) {
            Some(slot) => slot.tree = tree,
            None => slots.push(Slot { id: id.to_string(), tree }),
        }
        drop(slots);
        self.generation_bump();
    }

    fn location_stop(&self, id: &str) {
        if let Some(runner) = self.runner_by_id.lock().unwrap().remove(id) {
            runner.cancel.store(true, Ordering::Relaxed);
            drop(runner.watcher);
        }
        self.ntfs.stop(id);
    }

    /// how a location is read now: ntfs when it is a local NTFS volume, its method allows it and the
    /// file table can be read; else walk
    pub fn source_of(&self, location: &Location) -> &'static str {
        if self.ntfs_wanted(location) && self.ntfs.is_ready() { "ntfs" } else { "walk" }
    }

    /// whether a location is to be read from its volume's file table (when that can be done)
    pub fn ntfs_wanted(&self, location: &Location) -> bool {
        location.method != "walk" && (location.method == "ntfs" || self.is_ntfs_fast.load(Ordering::Relaxed)) && crate::drive::ntfs_volume_of(&location.path).is_some()
    }

    /// the executable the helper is started from: the state of its task read in the background
    pub fn exe_set(self: &Arc<Self>, exe: PathBuf) {
        *self.exe.lock().unwrap() = Some(exe);
        self.task_state_read();
    }

    pub fn exe(&self) -> Option<PathBuf> {
        self.exe.lock().unwrap().clone()
    }

    pub fn task_state_read(self: &Arc<Self>) {
        let index = Arc::clone(self);
        std::thread::spawn(move || {
            if let Some(exe) = index.exe() {
                *index.task_state.lock().unwrap() = crate::ntfs::task::state_of(&exe).into();
            }
        });
    }

    /// the helper reading volumes is there: each location waiting for it goes on from its journal, or is read
    pub fn ntfs_ready(self: &Arc<Self>) {
        for location in self.location_list().iter().filter(|one| one.is_enabled && self.ntfs_wanted(one)) {
            let has_journal = self.slots.read().unwrap().iter().any(|slot| slot.id == location.id && slot.tree.journal.is_some());
            if has_journal {
                self.ntfs_resume(&location.id);
            } else {
                let _ = self.scan(&location.id);
            }
        }
    }

    /// the helper did not come (the permission refused): the locations waiting for it are walked
    pub fn ntfs_unavailable(self: &Arc<Self>) {
        for location in self.location_list().iter().filter(|one| one.is_enabled && self.ntfs_wanted(one)) {
            let is_waiting = self.state_by_id.lock().unwrap().get(&location.id).is_some_and(|state| state.watch == "waiting for the helper");
            if is_waiting {
                let _ = crate::drive::reachable_make(&location.path);
                self.watch_start(location);
                let _ = self.scan(&location.id);
            }
        }
    }

    /// a location read from its file table before goes on from where its journal stood: the changes
    /// since are put into its tree, then it is followed. A journal that cannot be followed from there
    /// (deleted, made anew, overrun) has the location read whole
    pub fn ntfs_resume(self: &Arc<Self>, id: &str) {
        self.state_set(id, |state| {
            state.source = "ntfs".into();
            state.is_saved_copy = false;
            state.is_resumed = true;
        });
        self.ntfs_follow(id);
    }

    /// a location scanned again now, in the background
    pub fn scan(self: &Arc<Self>, id: &str) -> Result<()> {
        let location = self.location_of(id).ok_or_else(|| not_found(format!("there is no location {id}")))?;
        if !location.is_enabled {
            return Err(conflict(format!("{} is turned off", location.path)));
        }
        let (cancel, progress, is_scanning, pending) = {
            let mut runner_by_id = self.runner_by_id.lock().unwrap();
            let runner = runner_by_id.get_mut(id).ok_or_else(|| conflict(format!("{} is not started", location.path)))?;
            if runner.is_scanning.swap(true, Ordering::Relaxed) {
                return Ok(());
            }
            runner.scan_last = Instant::now();
            runner.progress.store(0, Ordering::Relaxed);
            runner.pending.lock().unwrap().clear();
            (Arc::clone(&runner.cancel), Arc::clone(&runner.progress), Arc::clone(&runner.is_scanning), Arc::clone(&runner.pending))
        };
        let source = self.source_of(&location);
        self.state_set(id, |state| {
            state.state = "scanning".into();
            state.source = source.into();
            state.problem.clear();
        });
        let index = Arc::clone(self);
        let id = id.to_string();
        std::thread::spawn(move || {
            let started = Instant::now();
            // a network drive not connected in this logon is connected first
            let reachable = crate::drive::reachable_make(&location.path);
            let said = if let Err(problem) = reachable {
                Err(problem)
            } else if source == "ntfs" {
                index.ntfs.read(&location.path, &Exclude::for_location(&location.exclude_list, &location.path), &progress, &cancel)
            } else {
                let is_remote = crate::drive::is_remote(&location.path);
                let mut option = WalkOption::new(Exclude::for_location(&location.exclude_list, &location.path), if is_remote { 16 } else { 6 });
                option.cancel = Arc::clone(&cancel);
                option.progress = Arc::clone(&progress);
                walk(&location.path, sep_native(), &option)
            };
            match said {
                Ok(tree) => {
                    index.slot_put(&id, tree);
                    // what changed meanwhile, put into the new tree
                    let pending_list: Vec<PathBuf> = std::mem::take(&mut *pending.lock().unwrap());
                    is_scanning.store(false, Ordering::Relaxed);
                    if !pending_list.is_empty() {
                        index.path_list_apply(&id, pending_list);
                    }
                    index.state_set(&id, |state| {
                        state.state = "ready".into();
                        state.scanned_at = time_now();
                        state.scan_ms = started.elapsed().as_millis() as u64;
                        state.is_saved_copy = false;
                        state.is_resumed = false;
                    });
                    if source == "ntfs" {
                        index.ntfs_follow(&id);
                    }
                    index.save(&id);
                }
                Err(error) => {
                    is_scanning.store(false, Ordering::Relaxed);
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    index.state_set(&id, |state| {
                        state.state = "problem".into();
                        state.problem = error.message.clone();
                    });
                }
            }
        });
        Ok(())
    }

    /// changes read from a volume's journal, put into the location's tree as they come, from where its
    /// tree stands in the journal (kept with it, so a next start goes on from there)
    fn ntfs_follow(self: &Arc<Self>, id: &str) {
        let journal = self.slots.read().unwrap().iter().find(|slot| slot.id == id).and_then(|slot| slot.tree.journal.clone());
        let Some(journal) = journal else {
            let _ = self.scan(id);
            return;
        };
        let index = Arc::clone(self);
        let id_owned = id.to_string();
        let exclude = self.location_of(id).map(|one| Exclude::for_location(&one.exclude_list, &one.path)).unwrap_or_default();
        let sink = Box::new(move |change_list: &[crate::ntfs::Record], usn: i64| {
            let mut slots = index.slots.write().unwrap();
            let Some(slot) = slots.iter_mut().find(|slot| slot.id == id_owned) else { return false };
            let applied = crate::ntfs::change_apply(&mut slot.tree, change_list, &exclude);
            if let Some(journal) = slot.tree.journal.as_mut() {
                journal.usn = usn;
            }
            drop(slots);
            if applied.count > 0 {
                index.generation_bump();
                index.state_set(&id_owned, |state| state.change_count += applied.count as u64);
            }
            if applied.is_whole_needed {
                // a folder came in from outside: what it holds is in no change
                let index = Arc::clone(&index);
                let id = id_owned.clone();
                std::thread::spawn(move || {
                    let _ = index.scan(&id);
                });
                return false;
            }
            true
        });
        let index = Arc::clone(self);
        let id_owned = id.to_string();
        let fail = Box::new(move |problem: String| {
            index.state_set(&id_owned, |state| {
                state.watch = format!("read whole again: {problem}");
                state.is_resumed = false;
            });
            let _ = index.scan(&id_owned);
        });
        self.ntfs.follow(id, &journal, sink, fail);
        self.state_set(id, |state| state.watch = "on".into());
    }

    fn watch_start(self: &Arc<Self>, location: &Location) {
        if !location.is_watched {
            self.state_set(&location.id, |state| state.watch = "off".into());
            return;
        }
        let (send, take) = crossbeam_channel::unbounded::<notify::Result<notify::Event>>();
        let watcher = notify::recommended_watcher(move |said| {
            let _ = send.send(said);
        })
        .and_then(|mut watcher| watcher.watch(Path::new(&location.path), RecursiveMode::Recursive).map(|_| watcher));
        let watcher = match watcher {
            Ok(watcher) => watcher,
            Err(error) => {
                let said = format!("{error}");
                self.state_set(&location.id, |state| state.watch = said);
                return;
            }
        };
        if let Some(runner) = self.runner_by_id.lock().unwrap().get_mut(&location.id) {
            runner.watcher = Some(watcher);
        }
        self.state_set(&location.id, |state| state.watch = "on".into());
        let index = Arc::clone(self);
        let id = location.id.clone();
        std::thread::spawn(move || {
            // changes come in bursts (a folder copied): gathered for a moment, then put in at once
            while let Ok(first) = take.recv() {
                let mut said_list = vec![first];
                let until = Instant::now() + Duration::from_millis(300);
                while let Ok(more) = take.recv_deadline(until) {
                    said_list.push(more);
                }
                let mut path_list = Vec::new();
                let mut is_rescan = false;
                for said in said_list {
                    match said {
                        Ok(event) => {
                            if event.need_rescan() {
                                is_rescan = true;
                            }
                            if matches!(event.kind, notify::EventKind::Access(_)) {
                                continue;
                            }
                            path_list.extend(event.paths);
                        }
                        Err(error) => {
                            let said = format!("{error}");
                            index.state_set(&id, |state| state.watch = said);
                        }
                    }
                }
                if !index.runner_by_id.lock().unwrap().contains_key(&id) {
                    break;
                }
                if is_rescan {
                    // the system lost count of the changes (too many at once): read it again
                    let _ = index.scan(&id);
                }
                if !path_list.is_empty() {
                    index.path_list_apply(&id, path_list);
                }
            }
        });
    }

    /// paths the system said changed, put into a location's tree: each looked at as it is now
    pub fn path_list_apply(self: &Arc<Self>, id: &str, mut path_list: Vec<PathBuf>) {
        path_list.sort();
        path_list.dedup();
        let Some(location) = self.location_of(id) else { return };
        // while a scan goes they are kept for the new tree too
        if let Some(runner) = self.runner_by_id.lock().unwrap().get(id) {
            if runner.is_scanning.load(Ordering::Relaxed) {
                runner.pending.lock().unwrap().extend(path_list.iter().cloned());
            }
        }
        let exclude = Exclude::for_location(&location.exclude_list, &location.path);
        let mut walk_list: Vec<(u32, u64, PathBuf, String)> = Vec::new();
        let mut count = 0u64;
        {
            let mut slots = self.slots.write().unwrap();
            let Some(slot) = slots.iter_mut().find(|slot| slot.id == id) else { return };
            for path in &path_list {
                count += path_apply(&mut slot.tree, path, &exclude, &mut walk_list) as u64;
            }
            let epoch = slot.tree.epoch;
            for one in walk_list.iter_mut() {
                one.1 = epoch;
            }
        }
        // folders that appeared are walked without holding the index, then grafted in
        for (at, epoch, path, rel) in walk_list {
            let mut sub = Tree::new(&path.to_string_lossy(), sep_native());
            let option = WalkOption::new(exclude.clone(), 2);
            if walk_under(&mut sub, 0, path.clone(), &rel, &option).is_err() {
                continue;
            }
            let mut slots = self.slots.write().unwrap();
            let Some(slot) = slots.iter_mut().find(|slot| slot.id == id) else { return };
            if slot.tree.epoch == epoch && !slot.tree.entry(at).is_gone() && slot.tree.children_of(at).is_empty() {
                count += graft(&mut slot.tree, at, &sub, 0) as u64;
            }
        }
        if count > 0 {
            self.generation_bump();
            self.state_set(id, |state| state.change_count += count);
        }
    }

    // ---- the locations, as the person changes them ----

    pub fn location_add(self: &Arc<Self>, param: &Value) -> Result<Location> {
        let said = param["path"].as_str().unwrap_or("").trim();
        if said.is_empty() {
            return Err(invalid("a location needs a path"));
        }
        let path = root_normal(said, sep_native());
        crate::drive::reachable_make(&path)?;
        match std::fs::metadata(&path) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(invalid(format!("{path} is no folder"))),
            Err(error) => return Err(not_found(format!("{path} cannot be read: {error}"))),
        }
        let lower = lower_of(&path);
        if let Some(same) = self.location_list().iter().find(|one| lower_of(&one.path) == lower) {
            return Err(conflict(format!("{} is a location already", same.path)));
        }
        let is_remote = crate::drive::is_remote(&path);
        let mut location = Location {
            id: id_new(),
            path,
            created_at: time_now(),
            exclude_list: EXCLUDE_DEFAULT.iter().map(|one| one.to_string()).collect(),
            // a share is scanned again each hour: its server may not say every change
            rescan_minutes: if is_remote { 60 } else { 0 },
            ..Location::default()
        };
        location_patch(&mut location, param)?;
        self.location_list.lock().unwrap().push(location.clone());
        self.location_save()?;
        self.location_start(&location, true);
        Ok(location)
    }

    pub fn location_update(self: &Arc<Self>, id: &str, param: &Value) -> Result<Location> {
        let (before, after) = {
            let mut list = self.location_list.lock().unwrap();
            let one = list.iter_mut().find(|one| one.id == id).ok_or_else(|| not_found(format!("there is no location {id}")))?;
            let before = one.clone();
            location_patch(one, param)?;
            (before, one.clone())
        };
        self.location_save()?;
        let is_read_changed = before.exclude_list != after.exclude_list || before.method != after.method || before.is_enabled != after.is_enabled;
        if is_read_changed || before.is_watched != after.is_watched {
            self.location_stop(id);
            if !after.is_enabled {
                self.slots.write().unwrap().retain(|slot| slot.id != id);
                self.generation_bump();
            }
            self.location_start(&after, is_read_changed);
        }
        Ok(after)
    }

    pub fn location_remove(&self, id: &str) -> Result<()> {
        let removed = {
            let mut list = self.location_list.lock().unwrap();
            let before = list.len();
            list.retain(|one| one.id != id);
            before != list.len()
        };
        if !removed {
            return Err(not_found(format!("there is no location {id}")));
        }
        self.location_save()?;
        self.location_stop(id);
        self.slots.write().unwrap().retain(|slot| slot.id != id);
        self.state_by_id.lock().unwrap().remove(id);
        let _ = std::fs::remove_file(self.snapshot_file(id));
        self.generation_bump();
        Ok(())
    }

    /// the locations with what each is doing
    pub fn status(&self) -> Value {
        let count_by_id: HashMap<String, usize> = self.slots.read().unwrap().iter().map(|slot| (slot.id.clone(), slot.tree.count())).collect();
        let state_by_id = self.state_by_id.lock().unwrap().clone();
        let progress_by_id: HashMap<String, u64> = self.runner_by_id.lock().unwrap().iter().map(|(id, runner)| (id.clone(), runner.progress.load(Ordering::Relaxed))).collect();
        let list: Vec<Value> = self
            .location_list()
            .iter()
            .map(|location| {
                let state = state_by_id.get(&location.id).cloned().unwrap_or_default();
                json!({
                    "id": location.id,
                    "path": location.path,
                    "method": location.method,
                    "excludeList": location.exclude_list,
                    "isWatched": location.is_watched,
                    "rescanMinutes": location.rescan_minutes,
                    "isEnabled": location.is_enabled,
                    "createdAt": location.created_at,
                    "remote": crate::drive::remote_of(&location.path),
                    "isRemote": crate::drive::is_remote(&location.path),
                    "isNtfs": crate::drive::ntfs_volume_of(&location.path).is_some(),
                    "state": state.state,
                    "source": state.source,
                    "count": count_by_id.get(&location.id).copied().unwrap_or(0),
                    "progress": progress_by_id.get(&location.id).copied().unwrap_or(0),
                    "scannedAt": state.scanned_at,
                    "scanMs": state.scan_ms,
                    "isSavedCopy": state.is_saved_copy,
                    "isResumed": state.is_resumed,
                    "problem": state.problem,
                    "watch": state.watch,
                    "changeCount": state.change_count,
                })
            })
            .collect();
        let item_count: usize = count_by_id.values().sum();
        json!({ "generation": self.generation.load(Ordering::Relaxed), "itemCount": item_count, "locationList": list, "ntfs": self.ntfs_status() })
    }
}

impl Index {
    pub fn ntfs_status(&self) -> Value {
        let mut status = self.ntfs.status();
        status["task"] = json!(self.task_state.lock().unwrap().clone());
        status
    }
}

fn location_patch(location: &mut Location, param: &Value) -> Result<()> {
    if let Some(method) = param["method"].as_str() {
        if !["auto", "walk", "ntfs"].contains(&method) {
            return Err(invalid(format!("a location is read by auto, walk or ntfs, not {method}")));
        }
        location.method = method.to_string();
    }
    if let Some(list) = param["excludeList"].as_array() {
        location.exclude_list = list.iter().filter_map(Value::as_str).map(|one| one.trim().to_string()).filter(|one| !one.is_empty()).collect();
    }
    if let Some(is_watched) = param["isWatched"].as_bool() {
        location.is_watched = is_watched;
    }
    if let Some(minutes) = param["rescanMinutes"].as_u64() {
        location.rescan_minutes = minutes.min(60 * 24 * 30) as u32;
    }
    if let Some(is_enabled) = param["isEnabled"].as_bool() {
        location.is_enabled = is_enabled;
    }
    Ok(())
}

/// the parts of a path under a tree's location (none when it is the location, or not under it)
fn part_list_of(tree: &Tree, path: &Path) -> Option<Vec<String>> {
    let text = path.to_string_lossy();
    let root = tree.root.as_str();
    let rest = if tree.sep == '\\' {
        let lower = lower_of(&text);
        let root_lower = lower_of(root);
        if !lower.starts_with(&root_lower) {
            return None;
        }
        text.get(root.len()..)?.to_string()
    } else {
        text.strip_prefix(root)?.to_string()
    };
    if !rest.is_empty() && !root.ends_with(tree.sep) && !rest.starts_with(tree.sep) {
        return None;
    }
    Some(rest.split(tree.sep).filter(|one| !one.is_empty()).map(str::to_string).collect())
}

/// one changed path put into a tree; a folder that appeared is said in `walk_list` (walked after,
/// with its path under the location). Answers how many entries changed
fn path_apply(tree: &mut Tree, path: &Path, exclude: &Exclude, walk_list: &mut Vec<(u32, u64, PathBuf, String)>) -> usize {
    let Some(part_list) = part_list_of(tree, path) else { return 0 };
    if part_list.is_empty() {
        return 0;
    }
    let rel_of = |count: usize| part_list[..count].join("/");
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            let name = part_list.last().unwrap().clone();
            let child = child_of(name.clone(), &meta);
            // left out, or under what is left out: never put in
            let last = part_list.len() - 1;
            let is_out = part_list.iter().enumerate().any(|(at, part)| {
                let is_dir = at < last || child.flags & FLAG_DIR != 0;
                exclude.is_out(part, &if exclude.is_path_read() { rel_of(at + 1) } else { String::new() }, is_dir)
            });
            if is_out {
                return 0;
            }
            // its folders, added when they are not there yet (and walked: all they hold is new)
            let mut at = 0u32;
            let mut built = PathBuf::from(&tree.root);
            for (step, part) in part_list[..last].iter().enumerate() {
                built.push(part);
                match tree.child_find(at, part) {
                    Some(found) => at = found,
                    None => {
                        let Ok(folder_meta) = std::fs::symlink_metadata(&built) else { return 0 };
                        let folder = child_of(part.clone(), &folder_meta);
                        let added = tree.add(at, &folder.name, folder.flags, folder.size, folder.mtime);
                        walk_list.push((added, 0, built, rel_of(step + 1)));
                        return 1;
                    }
                }
            }
            let is_walked = child.flags & FLAG_DIR != 0 && child.flags & FLAG_LINK == 0;
            match tree.child_find(at, &name) {
                Some(found) => {
                    let entry = *tree.entry(found);
                    if entry.is_dir() != (child.flags & FLAG_DIR != 0) {
                        tree.remove(found);
                        let added = tree.add(at, &name, child.flags, child.size, child.mtime);
                        if is_walked {
                            walk_list.push((added, 0, path.to_path_buf(), rel_of(part_list.len())));
                        }
                        return 1;
                    }
                    if tree.name(found) != name {
                        // only its case changed (a rename on Windows)
                        tree.rename(found, at, &name);
                    }
                    if entry.size != child.size || entry.mtime != child.mtime {
                        tree.stat_set(found, child.size, child.mtime);
                        return 1;
                    }
                    0
                }
                None => {
                    let added = tree.add(at, &name, child.flags, child.size, child.mtime);
                    if is_walked {
                        walk_list.push((added, 0, path.to_path_buf(), rel_of(part_list.len())));
                    }
                    1
                }
            }
        }
        Err(_) => {
            let part_ref: Vec<&str> = part_list.iter().map(String::as_str).collect();
            match tree.find(&part_ref) {
                Some(found) => {
                    tree.remove(found);
                    1
                }
                None => 0,
            }
        }
    }
}

/// what a tree walked of one folder holds, put under an entry of another
fn graft(tree: &mut Tree, at: u32, sub: &Tree, sub_at: u32) -> usize {
    let mut count = 0;
    for &child in sub.children_of(sub_at) {
        let entry = sub.entry(child);
        let added = tree.add(at, sub.name(child), entry.flags, entry.size, entry.mtime);
        count += 1 + graft(tree, added, sub, child);
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_put_in() {
        let dir = std::env::temp_dir().join(format!("fsch-apply-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_string_lossy().to_string();
        let mut tree = Tree::new(&root, sep_native());
        let exclude = Exclude::new(&[]);
        let mut walk_list = Vec::new();
        std::fs::write(dir.join("a.txt"), "1").unwrap();
        assert_eq!(path_apply(&mut tree, &dir.join("a.txt"), &exclude, &mut walk_list), 1);
        std::fs::create_dir_all(dir.join("new/deep")).unwrap();
        std::fs::write(dir.join("new/deep/b.txt"), "22").unwrap();
        assert_eq!(path_apply(&mut tree, &dir.join("new/deep/b.txt"), &exclude, &mut walk_list), 1);
        assert_eq!(walk_list.len(), 1, "a folder that appeared is walked");
        let (at, _, path, rel) = walk_list.pop().unwrap();
        assert_eq!(rel, "new");
        let mut sub = Tree::new(&path.to_string_lossy(), sep_native());
        walk_under(&mut sub, 0, path, &rel, &WalkOption::new(exclude.clone(), 2)).unwrap();
        graft(&mut tree, at, &sub, 0);
        assert!(tree.find(&["new", "deep", "b.txt"]).is_some());
        std::fs::remove_file(dir.join("a.txt")).unwrap();
        assert_eq!(path_apply(&mut tree, &dir.join("a.txt"), &exclude, &mut walk_list), 1);
        assert_eq!(tree.count(), 3);
        // what the location leaves out stays out when it changes
        let exclude = Exclude::new(&["@Recently-Snapshot/".into(), "new\\skip".into()]);
        std::fs::create_dir_all(dir.join("@Recently-Snapshot/s1")).unwrap();
        std::fs::write(dir.join("@Recently-Snapshot/s1/f.txt"), "").unwrap();
        assert_eq!(path_apply(&mut tree, &dir.join("@Recently-Snapshot/s1/f.txt"), &exclude, &mut walk_list), 0);
        std::fs::create_dir_all(dir.join("new/skip")).unwrap();
        assert_eq!(path_apply(&mut tree, &dir.join("new/skip"), &exclude, &mut walk_list), 0);
        assert!(walk_list.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
