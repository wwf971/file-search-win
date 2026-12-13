//! A local NTFS volume read from its file table (doc/fsch_impl_ntfs.md): every name of the volume
//! listed by the file system at once (`FSCTL_ENUM_USN_DATA`: a record a file, its name, its folder's
//! reference), a few seconds for a million files, where walking folders takes minutes; then the
//! volume's change journal followed (`FSCTL_READ_USN_JOURNAL`), which says every name created,
//! removed or renamed.
//!
//! Both need the permission of an administrator (the volume is opened itself, `\\.\C:`). The app runs
//! as the person does (so files are dragged to other programs, and a mapped drive is seen: an elevated
//! process sees neither), and asks a helper to read the volumes: the same executable started elevated
//! (`--ntfs-helper`, Windows asking the person once a run), which connects back to the app over the
//! loopback with a token the app gave it, and answers what it is asked. A process already elevated
//! (the command line run by an administrator) reads them itself.
//!
//! A record says no size and no time: a tree read so has neither until a row is shown (`search::rows`
//! reads them then). The tree knows each entry's file reference (`Tree::frn`), by which the journal's
//! changes find it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::error::{Result, conflict, refused};
use crate::tree::{FLAG_DIR, FLAG_LINK, Journal, Tree, sep_native};
use crate::walk::Exclude;

/// a record of the file table or of the journal
#[derive(Clone, Debug)]
pub struct Record {
    pub frn: u64,
    pub parent: u64,
    pub attrs: u32,
    /// the journal's reasons (0 for a record of the file table)
    pub reason: u32,
    pub name: String,
}

const ATTR_DIR: u32 = 0x10;
const ATTR_REPARSE: u32 = 0x400;
pub const REASON_CREATE: u32 = 0x100;
pub const REASON_DELETE: u32 = 0x200;
pub const REASON_RENAME_NEW: u32 = 0x2000;

/// the record number of a reference (its low 48 bits): the first 24 are the file system's own files
fn record_number(frn: u64) -> u64 {
    frn & 0x0000_FFFF_FFFF_FFFF
}

/// a function given the changes of a volume as they come, with the number of the next change after
/// them; false: no longer wanted
pub type ChangeSink = Box<dyn Fn(&[Record], i64) -> bool + Send + Sync>;
/// told once when a journal cannot be followed (deleted, made anew, read past what it still holds)
pub type FollowFail = Box<dyn FnOnce(String) + Send>;

/// what the app knows of reading volumes: whether it can, how (itself or a helper, started by asking
/// Windows or by the task set up once)
#[derive(Default)]
pub struct NtfsHub {
    inner: Arc<Mutex<HubInner>>,
}

#[derive(Default)]
struct HubInner {
    stop_by_id: HashMap<String, Arc<AtomicBool>>,
    helper: Option<Arc<helper::Conn>>,
    helper_state: String,
    problem: String,
}

impl NtfsHub {
    /// whether volumes can be read now: this process is elevated, or a helper is connected
    pub fn is_ready(&self) -> bool {
        is_elevated() || self.inner.lock().unwrap().helper.as_ref().is_some_and(|conn| conn.is_alive())
    }

    /// whether it is still being started: none | starting | connected | problem
    pub fn helper_state(&self) -> String {
        let inner = self.inner.lock().unwrap();
        if inner.helper.as_ref().is_some_and(|conn| conn.is_alive()) { "connected".into() } else { inner.helper_state.clone() }
    }

    pub fn status(&self) -> Value {
        let inner = self.inner.lock().unwrap();
        let is_helper = inner.helper.as_ref().is_some_and(|conn| conn.is_alive());
        json!({
            "isWindows": cfg!(windows),
            "isElevated": is_elevated(),
            "isReady": is_elevated() || is_helper,
            "helper": if is_helper { "connected" } else if inner.helper_state.is_empty() { "none" } else { inner.helper_state.as_str() },
            "problem": inner.problem,
        })
    }

    /// the helper started: by the task set up once when there is one for this executable (no question
    /// of Windows), else elevated by asking Windows; it connects back
    pub fn helper_start(&self, exe: &std::path::Path) -> Result<()> {
        if !cfg!(windows) {
            return Err(refused("a volume's file table is read on Windows"));
        }
        if self.is_ready() {
            return Ok(());
        }
        let is_task = task::state_of(exe) == "installed";
        self.inner.lock().unwrap().helper_state = "starting".into();
        let hub = Arc::clone(&self.inner);
        let exe = exe.to_path_buf();
        std::thread::spawn(move || {
            let said = helper::start(&exe, is_task);
            let mut inner = hub.lock().unwrap();
            match said {
                Ok(conn) => {
                    inner.helper = Some(conn);
                    inner.helper_state = "connected".into();
                    inner.problem.clear();
                }
                Err(error) => {
                    inner.helper_state = "problem".into();
                    inner.problem = error.message;
                }
            }
        });
        Ok(())
    }

    /// the records of a volume, and its journal then: (records, journal id, the next change's number)
    fn records(&self, volume: &str, progress: &AtomicU64) -> Result<(Vec<Record>, u64, i64)> {
        if is_elevated() {
            return volume_read(volume, &|count| progress.store(count, Ordering::Relaxed));
        }
        let conn = self.inner.lock().unwrap().helper.clone().ok_or_else(|| conflict("the helper reading volumes is not running"))?;
        conn.read(volume, progress)
    }

    /// a location on a local NTFS volume read into a tree, its place in the journal with it
    pub fn read(&self, path: &str, exclude: &Exclude, progress: &Arc<AtomicU64>, cancel: &Arc<AtomicBool>) -> Result<Tree> {
        let volume = crate::drive::ntfs_volume_of(path).ok_or_else(|| conflict(format!("{path} is not on a local NTFS volume")))?;
        let root_frn = frn_of(path)?;
        let (record_list, journal_id, next_usn) = self.records(&volume, progress)?;
        if cancel.load(Ordering::Relaxed) {
            return Err(conflict("the read was stopped"));
        }
        let mut tree = tree_build(path, root_frn, &record_list, exclude);
        tree.journal = Some(Journal { volume, id: journal_id, usn: next_usn });
        tree.read_at = crate::util::time_now();
        Ok(tree)
    }

    /// a location's journal followed from a place (where its tree stands), its changes given to `sink`;
    /// `fail` told when the journal cannot be followed from there
    pub fn follow(&self, id: &str, journal: &Journal, sink: ChangeSink, fail: FollowFail) {
        self.stop(id);
        let mut inner = self.inner.lock().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        inner.stop_by_id.insert(id.to_string(), Arc::clone(&stop));
        let journal = journal.clone();
        if is_elevated() {
            std::thread::spawn(move || {
                if let Err(error) = journal_follow(&journal.volume, journal.id, journal.usn, &stop, &|list, usn| sink(list, usn)) {
                    fail(error.message);
                }
            });
        } else if let Some(conn) = inner.helper.clone() {
            conn.follow(&journal, stop, sink, fail);
        } else {
            drop(inner);
            fail("the helper reading volumes is not running".into());
        }
    }

    pub fn stop(&self, id: &str) {
        if let Some(stop) = self.inner.lock().unwrap().stop_by_id.remove(id) {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

/// the tree of a location from the records of its volume: what is under the location's folder
pub fn tree_build(path: &str, root_frn: u64, record_list: &[Record], exclude: &Exclude) -> Tree {
    let mut children: HashMap<u64, Vec<usize>> = HashMap::new();
    for (at, record) in record_list.iter().enumerate() {
        if record_number(record.frn) < 24 || record.frn == record.parent {
            continue;
        }
        children.entry(record.parent).or_default().push(at);
    }
    let mut tree = Tree::new(path, sep_native());
    let mut frn_map = HashMap::with_capacity(record_list.len());
    frn_map.insert(root_frn, 0u32);
    // the path under the location is made only when a rule of what is left out reads it
    let is_rel_kept = exclude.is_path_read();
    let mut stack = vec![(root_frn, 0u32, String::new())];
    while let Some((frn, at, rel)) = stack.pop() {
        for &one in children.get(&frn).map(Vec::as_slice).unwrap_or(&[]) {
            let record = &record_list[one];
            let flags = flags_of(record.attrs);
            let child_rel = if is_rel_kept { crate::walk::rel_join(&rel, &record.name) } else { String::new() };
            if exclude.is_out(&record.name, &child_rel, flags & FLAG_DIR != 0) {
                continue;
            }
            let added = tree.add(at, &record.name, flags, 0, 0);
            frn_map.insert(record.frn, added);
            if flags & FLAG_DIR != 0 && flags & FLAG_LINK == 0 {
                stack.push((record.frn, added, child_rel));
            }
        }
    }
    tree.frn = Some(frn_map);
    tree
}

fn flags_of(attrs: u32) -> u8 {
    let mut flags = 0;
    if attrs & ATTR_DIR != 0 {
        flags |= FLAG_DIR;
    }
    if attrs & ATTR_REPARSE != 0 {
        flags |= FLAG_LINK;
    }
    flags
}

/// what changes of a journal did to a tree
#[derive(Debug, Default, PartialEq)]
pub struct Applied {
    /// how many entries changed
    pub count: usize,
    /// a folder came in from outside the location: what it holds is in no change, the location is read whole
    pub is_whole_needed: bool,
}

/// changes of the journal put into a location's tree (what it leaves out left out)
pub fn change_apply(tree: &mut Tree, change_list: &[Record], exclude: &Exclude) -> Applied {
    let mut count = 0;
    let mut is_whole_needed = false;
    for change in change_list {
        let Some(frn_map) = tree.frn.as_ref() else { return Applied { count, is_whole_needed } };
        let known = frn_map.get(&change.frn).copied();
        if change.reason & REASON_DELETE != 0 {
            if let Some(at) = known {
                tree.remove(at);
                tree.frn.as_mut().unwrap().remove(&change.frn);
                count += 1;
            }
            continue;
        }
        if change.reason & (REASON_CREATE | REASON_RENAME_NEW) == 0 {
            continue;
        }
        let mut parent = frn_map.get(&change.parent).copied().filter(|&at| !tree.entry(at).is_gone());
        // renamed or made under a name the location leaves out: as if it went out of it
        if let Some(at) = parent {
            let rel = if exclude.is_path_read() { crate::walk::rel_join(&tree.rel_path(at), &change.name) } else { String::new() };
            if exclude.is_out(&change.name, &rel, change.attrs & ATTR_DIR != 0) {
                parent = None;
            }
        }
        match (known, parent) {
            // renamed, or moved within the location
            (Some(at), Some(parent)) if !tree.entry(at).is_gone() => {
                if tree.name(at) != change.name || tree.entry(at).parent != parent {
                    tree.rename(at, parent, &change.name);
                    count += 1;
                }
            }
            // moved out of the location
            (Some(at), None) => {
                tree.remove(at);
                tree.frn.as_mut().unwrap().remove(&change.frn);
                count += 1;
            }
            (_, Some(parent)) => {
                let added = tree.add(parent, &change.name, flags_of(change.attrs), 0, 0);
                tree.frn.as_mut().unwrap().insert(change.frn, added);
                count += 1;
                // a folder moved in (no creation of it here): what it holds was never in a change
                if change.attrs & ATTR_DIR != 0 && change.reason & REASON_CREATE == 0 {
                    is_whole_needed = true;
                }
            }
            _ => {}
        }
    }
    Applied { count, is_whole_needed }
}

/// whether this process runs with the permission of an administrator
pub fn is_elevated() -> bool {
    #[cfg(windows)]
    {
        win::is_elevated()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// a file's reference on its volume
pub fn frn_of(path: &str) -> Result<u64> {
    #[cfg(windows)]
    {
        win::frn_of(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err(refused("a volume's file table is read on Windows"))
    }
}

/// every record of a volume (`C:`), and its journal: `(records, journal id, next change)`
pub fn volume_read(volume: &str, progress: &dyn Fn(u64)) -> Result<(Vec<Record>, u64, i64)> {
    #[cfg(windows)]
    {
        win::volume_read(volume, progress)
    }
    #[cfg(not(windows))]
    {
        let _ = (volume, progress);
        Err(refused("a volume's file table is read on Windows"))
    }
}

/// a volume's journal read from a change on, until `stop`: its changes given as they come
pub fn journal_follow(volume: &str, journal_id: u64, usn: i64, stop: &AtomicBool, sink: &dyn Fn(&[Record], i64) -> bool) -> Result<()> {
    #[cfg(windows)]
    {
        win::journal_follow(volume, journal_id, usn, stop, sink)
    }
    #[cfg(not(windows))]
    {
        let _ = (volume, journal_id, usn, stop, sink);
        Err(refused("a volume's journal is read on Windows"))
    }
}

/// records written as bytes (between the helper and the app)
pub fn records_encode(list: &[Record], out: &mut Vec<u8>) {
    for record in list {
        out.extend_from_slice(&record.frn.to_le_bytes());
        out.extend_from_slice(&record.parent.to_le_bytes());
        out.extend_from_slice(&record.attrs.to_le_bytes());
        out.extend_from_slice(&record.reason.to_le_bytes());
        let name = record.name.as_bytes();
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(name);
    }
}

pub fn records_decode(mut bytes: &[u8]) -> Vec<Record> {
    let mut out = Vec::new();
    while bytes.len() >= 26 {
        let frn = u64::from_le_bytes(bytes[0..8].try_into().unwrap());
        let parent = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
        let attrs = u32::from_le_bytes(bytes[16..20].try_into().unwrap());
        let reason = u32::from_le_bytes(bytes[20..24].try_into().unwrap());
        let len = u16::from_le_bytes(bytes[24..26].try_into().unwrap()) as usize;
        if bytes.len() < 26 + len {
            break;
        }
        let name = String::from_utf8_lossy(&bytes[26..26 + len]).to_string();
        out.push(Record { frn, parent, attrs, reason, name });
        bytes = &bytes[26 + len..];
    }
    out
}

#[cfg(windows)]
mod win {
    use super::*;
    use crate::error::{external, refused};
    use windows::Win32::Foundation::{CloseHandle, ERROR_HANDLE_EOF, GENERIC_READ, HANDLE};
    use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::System::Ioctl::{FSCTL_ENUM_USN_DATA, FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_USN_JOURNAL, MFT_ENUM_DATA_V0, READ_USN_JOURNAL_DATA_V0, USN_JOURNAL_DATA_V0};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::core::PCWSTR;

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn is_elevated() -> bool {
        unsafe {
            let mut token = HANDLE::default();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
                return false;
            }
            let token = Handle(token);
            let mut elevation = TOKEN_ELEVATION::default();
            let mut len = 0u32;
            let done = GetTokenInformation(token.0, TokenElevation, Some(&mut elevation as *mut _ as *mut core::ffi::c_void), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut len);
            done.is_ok() && elevation.TokenIsElevated != 0
        }
    }

    pub fn frn_of(path: &str) -> Result<u64> {
        let path_wide = wide(path);
        unsafe {
            let handle = CreateFileW(PCWSTR(path_wide.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None)
                .map_err(|error| external(format!("{path} cannot be opened: {error}")))?;
            let handle = Handle(handle);
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            GetFileInformationByHandle(handle.0, &mut info).map_err(|error| external(format!("{path} cannot be read: {error}")))?;
            Ok(((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64)
        }
    }

    fn volume_open(volume: &str) -> Result<Handle> {
        let name = wide(&format!("\\\\.\\{volume}"));
        unsafe {
            CreateFileW(PCWSTR(name.as_ptr()), GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
                .map(Handle)
                .map_err(|error| refused(format!("the volume {volume} cannot be opened ({error}): reading it needs the permission of an administrator")))
        }
    }

    fn journal_query(handle: &Handle, volume: &str) -> Result<USN_JOURNAL_DATA_V0> {
        let mut journal = USN_JOURNAL_DATA_V0::default();
        let mut returned = 0u32;
        unsafe {
            DeviceIoControl(handle.0, FSCTL_QUERY_USN_JOURNAL, None, 0, Some(&mut journal as *mut _ as *mut core::ffi::c_void), std::mem::size_of::<USN_JOURNAL_DATA_V0>() as u32, Some(&mut returned), None)
                .map_err(|error| external(format!("the change journal of {volume} cannot be read ({error})")))?;
        }
        Ok(journal)
    }

    /// the USN_RECORD_V2 records of a buffer, after its first 8 bytes
    fn records_parse(buffer: &[u8], out: &mut Vec<Record>) {
        let mut at = 8usize;
        while at + 60 <= buffer.len() {
            let len = u32::from_le_bytes(buffer[at..at + 4].try_into().unwrap()) as usize;
            if len < 60 || at + len > buffer.len() {
                break;
            }
            let major = u16::from_le_bytes(buffer[at + 4..at + 6].try_into().unwrap());
            if major == 2 {
                let frn = u64::from_le_bytes(buffer[at + 8..at + 16].try_into().unwrap());
                let parent = u64::from_le_bytes(buffer[at + 16..at + 24].try_into().unwrap());
                let reason = u32::from_le_bytes(buffer[at + 40..at + 44].try_into().unwrap());
                let attrs = u32::from_le_bytes(buffer[at + 52..at + 56].try_into().unwrap());
                let name_len = u16::from_le_bytes(buffer[at + 56..at + 58].try_into().unwrap()) as usize;
                let name_off = u16::from_le_bytes(buffer[at + 58..at + 60].try_into().unwrap()) as usize;
                if at + name_off + name_len <= buffer.len() {
                    let unit_list: Vec<u16> = buffer[at + name_off..at + name_off + name_len].chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
                    out.push(Record { frn, parent, attrs, reason, name: String::from_utf16_lossy(&unit_list) });
                }
            }
            at += len;
        }
    }

    pub fn volume_read(volume: &str, progress: &dyn Fn(u64)) -> Result<(Vec<Record>, u64, i64)> {
        let handle = volume_open(volume)?;
        let journal = journal_query(&handle, volume)?;
        let mut enum_data = MFT_ENUM_DATA_V0 { StartFileReferenceNumber: 0, LowUsn: 0, HighUsn: journal.NextUsn };
        let mut buffer = vec![0u8; 1 << 20];
        let mut out = Vec::with_capacity(1 << 20);
        loop {
            let mut returned = 0u32;
            let said = unsafe {
                DeviceIoControl(
                    handle.0,
                    FSCTL_ENUM_USN_DATA,
                    Some(&enum_data as *const _ as *const core::ffi::c_void),
                    std::mem::size_of::<MFT_ENUM_DATA_V0>() as u32,
                    Some(buffer.as_mut_ptr() as *mut core::ffi::c_void),
                    buffer.len() as u32,
                    Some(&mut returned),
                    None,
                )
            };
            if let Err(error) = said {
                if error.code() == ERROR_HANDLE_EOF.to_hresult() {
                    break;
                }
                return Err(external(format!("the file table of {volume} cannot be read ({error})")));
            }
            if returned < 8 {
                break;
            }
            records_parse(&buffer[..returned as usize], &mut out);
            enum_data.StartFileReferenceNumber = u64::from_le_bytes(buffer[0..8].try_into().unwrap());
            progress(out.len() as u64);
        }
        Ok((out, journal.UsnJournalID, journal.NextUsn))
    }

    pub fn journal_follow(volume: &str, journal_id: u64, usn: i64, stop: &AtomicBool, sink: &dyn Fn(&[Record], i64) -> bool) -> Result<()> {
        let handle = volume_open(volume)?;
        let mut reported = usn;
        let mut read = READ_USN_JOURNAL_DATA_V0 { StartUsn: usn, ReasonMask: REASON_CREATE | REASON_DELETE | REASON_RENAME_NEW, ReturnOnlyOnClose: 0, Timeout: 0, BytesToWaitFor: 0, UsnJournalID: journal_id };
        let mut buffer = vec![0u8; 1 << 16];
        while !stop.load(Ordering::Relaxed) {
            let mut returned = 0u32;
            let said = unsafe {
                DeviceIoControl(
                    handle.0,
                    FSCTL_READ_USN_JOURNAL,
                    Some(&read as *const _ as *const core::ffi::c_void),
                    std::mem::size_of::<READ_USN_JOURNAL_DATA_V0>() as u32,
                    Some(buffer.as_mut_ptr() as *mut core::ffi::c_void),
                    buffer.len() as u32,
                    Some(&mut returned),
                    None,
                )
            };
            if let Err(error) = said {
                return Err(external(format!("the change journal of {volume} cannot be read ({error})")));
            }
            if returned < 8 {
                std::thread::sleep(std::time::Duration::from_millis(500));
                continue;
            }
            let next = i64::from_le_bytes(buffer[0..8].try_into().unwrap());
            let mut list = Vec::new();
            records_parse(&buffer[..returned as usize], &mut list);
            read.StartUsn = next;
            // the changes, or only where the journal is now (changes of no interest passed): kept with the tree
            if !list.is_empty() || next != reported {
                reported = next;
                if !sink(&list, next) {
                    return Ok(());
                }
            }
            if list.is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        }
        Ok(())
    }
}

/// the helper: the app's executable started elevated, reading volumes for the app over the loopback
pub mod helper {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::AtomicU32;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Duration;

    const KIND_RECORDS: u8 = 1;
    const KIND_DONE: u8 = 2;
    const KIND_PROBLEM: u8 = 3;
    const KIND_PROGRESS: u8 = 4;

    fn frame_write(stream: &Mutex<TcpStream>, kind: u8, req: u32, payload: &[u8]) -> std::io::Result<()> {
        let mut stream = stream.lock().unwrap();
        let mut head = Vec::with_capacity(9);
        head.push(kind);
        head.extend_from_slice(&req.to_le_bytes());
        head.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        stream.write_all(&head)?;
        stream.write_all(payload)
    }

    fn frame_read(stream: &mut impl Read) -> std::io::Result<(u8, u32, Vec<u8>)> {
        let mut head = [0u8; 9];
        stream.read_exact(&mut head)?;
        let req = u32::from_le_bytes(head[1..5].try_into().unwrap());
        let len = u32::from_le_bytes(head[5..9].try_into().unwrap()) as usize;
        let mut payload = vec![0u8; len];
        stream.read_exact(&mut payload)?;
        Ok((head[0], req, payload))
    }

    /// the app's side of the connection
    pub struct Conn {
        stream: Mutex<TcpStream>,
        waiter_by_req: Mutex<HashMap<u32, Sender<(u8, Vec<u8>)>>>,
        req_next: AtomicU32,
        is_alive: AtomicBool,
    }

    impl Conn {
        pub fn is_alive(&self) -> bool {
            self.is_alive.load(Ordering::Relaxed)
        }

        fn ask(&self, value: Value) -> Result<(u32, Receiver<(u8, Vec<u8>)>)> {
            let req = self.req_next.fetch_add(1, Ordering::Relaxed);
            let (send, take) = channel();
            self.waiter_by_req.lock().unwrap().insert(req, send);
            let mut value = value;
            value["req"] = json!(req);
            let line = format!("{value}\n");
            self.stream.lock().unwrap().write_all(line.as_bytes()).map_err(|error| conflict(format!("the helper reading volumes is gone ({error})")))?;
            Ok((req, take))
        }

        pub fn read(&self, volume: &str, progress: &AtomicU64) -> Result<(Vec<Record>, u64, i64)> {
            let (req, take) = self.ask(json!({ "cmd": "read", "volume": volume }))?;
            let mut out = Vec::new();
            let answer = loop {
                let Ok((kind, payload)) = take.recv() else { break Err(conflict("the helper reading volumes is gone")) };
                match kind {
                    KIND_RECORDS => out.extend(records_decode(&payload)),
                    KIND_PROGRESS => progress.store(u64::from_le_bytes(payload[..8].try_into().unwrap_or([0; 8])), Ordering::Relaxed),
                    KIND_DONE => {
                        let journal_id = u64::from_le_bytes(payload[0..8].try_into().unwrap());
                        let usn = i64::from_le_bytes(payload[8..16].try_into().unwrap());
                        break Ok((std::mem::take(&mut out), journal_id, usn));
                    }
                    _ => break Err(crate::error::external(String::from_utf8_lossy(&payload).to_string())),
                }
            };
            self.waiter_by_req.lock().unwrap().remove(&req);
            answer
        }

        /// a journal followed by the helper: each frame of changes begins with the number of the next change
        pub fn follow(self: &Arc<Self>, journal: &Journal, stop: Arc<AtomicBool>, sink: ChangeSink, fail: FollowFail) {
            let asked = self.ask(json!({ "cmd": "follow", "volume": journal.volume, "journalId": journal.id.to_string(), "usn": journal.usn.to_string() }));
            let (req, take) = match asked {
                Ok(one) => one,
                Err(error) => return fail(error.message),
            };
            let conn = Arc::clone(self);
            std::thread::spawn(move || {
                let mut problem = None;
                loop {
                    match take.recv_timeout(Duration::from_millis(500)) {
                        Ok((KIND_RECORDS, payload)) if payload.len() >= 8 => {
                            let usn = i64::from_le_bytes(payload[0..8].try_into().unwrap());
                            if !sink(&records_decode(&payload[8..]), usn) {
                                break;
                            }
                        }
                        Ok((KIND_PROBLEM, payload)) => {
                            problem = Some(String::from_utf8_lossy(&payload).to_string());
                            break;
                        }
                        Ok(_) => {}
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(_) => {
                            problem = Some("the helper reading volumes is gone".into());
                            break;
                        }
                    }
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                }
                let _ = conn.ask(json!({ "cmd": "stop", "of": req }));
                conn.waiter_by_req.lock().unwrap().remove(&req);
                if let Some(problem) = problem {
                    if !stop.load(Ordering::Relaxed) {
                        fail(problem);
                    }
                }
            });
        }
    }

    /// the helper started elevated and its connection taken: by the task set up once (`is_task`: no
    /// question of Windows; the port and token left in the request file the helper reads), else by
    /// asking Windows, the port and token given on its command line
    pub fn start(exe: &std::path::Path, is_task: bool) -> Result<Arc<Conn>> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|error| crate::error::external(format!("no port for the helper: {error}")))?;
        let port = listener.local_addr().map(|one| one.port()).unwrap_or(0);
        let token = crate::util::id_new() + &crate::util::id_new();
        let by_task = is_task && super::task::request_write(port, &token).is_ok() && super::task::run().is_ok();
        if !by_task {
            run_elevated(exe, &format!("--ntfs-helper --port {port} --token {token}"))?;
        }
        listener.set_nonblocking(true).ok();
        let until = std::time::Instant::now() + Duration::from_secs(120);
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false).ok();
                    let mut line = String::new();
                    let mut reader = BufReader::new(stream.try_clone().map_err(|error| crate::error::external(error.to_string()))?);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                    if reader.read_line(&mut line).is_ok() && line.trim() == format!("FSCH-NTFS 1 {token}") {
                        let _ = stream.set_read_timeout(None);
                        break stream;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if std::time::Instant::now() > until {
                        return Err(conflict("the helper reading volumes did not start (was the permission refused?)"));
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(error) => return Err(crate::error::external(error.to_string())),
            }
        };
        let read_stream = stream.try_clone().map_err(|error| crate::error::external(error.to_string()))?;
        let conn = Arc::new(Conn { stream: Mutex::new(stream), waiter_by_req: Mutex::new(HashMap::new()), req_next: AtomicU32::new(1), is_alive: AtomicBool::new(true) });
        let reader_conn = Arc::clone(&conn);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(read_stream);
            while let Ok((kind, req, payload)) = frame_read(&mut reader) {
                let waiter = reader_conn.waiter_by_req.lock().unwrap().get(&req).cloned();
                if let Some(waiter) = waiter {
                    let _ = waiter.send((kind, payload));
                }
            }
            reader_conn.is_alive.store(false, Ordering::Relaxed);
            reader_conn.waiter_by_req.lock().unwrap().clear();
        });
        Ok(conn)
    }

    #[cfg(windows)]
    pub fn run_elevated(exe: &std::path::Path, param: &str) -> Result<()> {
        use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
        use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
        use windows::core::PCWSTR;
        let verb: Vec<u16> = "runas\0".encode_utf16().collect();
        let file: Vec<u16> = exe.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
        let param: Vec<u16> = param.encode_utf16().chain(std::iter::once(0)).collect();
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(param.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        unsafe { ShellExecuteExW(&mut info) }.map_err(|error| refused(format!("the helper reading volumes was not started: {error}")))
    }

    #[cfg(not(windows))]
    pub fn run_elevated(_exe: &std::path::Path, _param: &str) -> Result<()> {
        Err(refused("a volume's file table is read on Windows"))
    }

    /// the helper started by the task (`--ntfs-helper-request`): the port and token are in the request file
    pub fn main_request() -> i32 {
        match super::task::request_take() {
            Some((port, token)) => main(port, &token),
            None => 2,
        }
    }

    /// the helper's own run (`--ntfs-helper --port N --token T`): connect to the app, answer it until it is gone
    pub fn main(port: u16, token: &str) -> i32 {
        let Ok(stream) = TcpStream::connect(("127.0.0.1", port)) else { return 2 };
        let stream = Arc::new(Mutex::new(stream));
        if stream.lock().unwrap().write_all(format!("FSCH-NTFS 1 {token}\n").as_bytes()).is_err() {
            return 2;
        }
        let Ok(read_stream) = stream.lock().unwrap().try_clone() else { return 2 };
        let stop_by_req: Arc<Mutex<HashMap<u32, Arc<AtomicBool>>>> = Arc::new(Mutex::new(HashMap::new()));
        for line in BufReader::new(read_stream).lines() {
            let Ok(line) = line else { break };
            let Ok(asked) = serde_json::from_str::<Value>(&line) else { continue };
            let req = asked["req"].as_u64().unwrap_or(0) as u32;
            let volume = asked["volume"].as_str().unwrap_or("").to_string();
            let stream = Arc::clone(&stream);
            match asked["cmd"].as_str().unwrap_or("") {
                "read" => {
                    std::thread::spawn(move || {
                        let progress_stream = Arc::clone(&stream);
                        let said = volume_read(&volume, &move |count| {
                            let _ = frame_write(&progress_stream, KIND_PROGRESS, req, &count.to_le_bytes());
                        });
                        match said {
                            Ok((list, journal_id, usn)) => {
                                for chunk in list.chunks(20000) {
                                    let mut bytes = Vec::new();
                                    records_encode(chunk, &mut bytes);
                                    if frame_write(&stream, KIND_RECORDS, req, &bytes).is_err() {
                                        return;
                                    }
                                }
                                let mut done = journal_id.to_le_bytes().to_vec();
                                done.extend_from_slice(&usn.to_le_bytes());
                                let _ = frame_write(&stream, KIND_DONE, req, &done);
                            }
                            Err(error) => {
                                let _ = frame_write(&stream, KIND_PROBLEM, req, error.message.as_bytes());
                            }
                        }
                    });
                }
                "follow" => {
                    let journal_id: u64 = asked["journalId"].as_str().and_then(|text| text.parse().ok()).unwrap_or(0);
                    let usn: i64 = asked["usn"].as_str().and_then(|text| text.parse().ok()).unwrap_or(0);
                    let stop = Arc::new(AtomicBool::new(false));
                    stop_by_req.lock().unwrap().insert(req, Arc::clone(&stop));
                    std::thread::spawn(move || {
                        let sink_stream = Arc::clone(&stream);
                        let said = journal_follow(&volume, journal_id, usn, &stop, &|list, next| {
                            let mut bytes = next.to_le_bytes().to_vec();
                            records_encode(list, &mut bytes);
                            frame_write(&sink_stream, KIND_RECORDS, req, &bytes).is_ok()
                        });
                        if let Err(error) = said {
                            let _ = frame_write(&stream, KIND_PROBLEM, req, error.message.as_bytes());
                        }
                    });
                }
                "stop" => {
                    let of = asked["of"].as_u64().unwrap_or(0) as u32;
                    if let Some(stop) = stop_by_req.lock().unwrap().remove(&of) {
                        stop.store(true, Ordering::Relaxed);
                    }
                }
                _ => {}
            }
        }
        // the app is gone: so is the helper
        for stop in stop_by_req.lock().unwrap().values() {
            stop.store(true, Ordering::Relaxed);
        }
        0
    }
}

/// the task set up once (Windows asking once, ever): it starts the helper with the highest privileges
/// when the app runs it (`schtasks /run`, no question), as Everything's service spares its person the
/// question. It names the executable it starts: a delivery to another folder needs it set up again.
/// The app leaves the port and token the helper connects with in a request file of the person's own
/// folder (`%LOCALAPPDATA%\\FileSearch\\helper-request.json`), which the helper reads and removes.
pub mod task {
    use super::*;
    use std::path::{Path, PathBuf};

    pub const NAME: &str = "\\FileSearch\\NtfsHelper";

    fn folder() -> Option<PathBuf> {
        std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("FileSearch"))
    }

    pub fn request_write(port: u16, token: &str) -> Result<()> {
        let dir = folder().ok_or_else(|| conflict("no folder of the person's own (LOCALAPPDATA)"))?;
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("helper-request.json"), json!({ "port": port, "token": token }).to_string())?;
        Ok(())
    }

    /// the port and token of the request left by the app, the file removed
    pub fn request_take() -> Option<(u16, String)> {
        let file = folder()?.join("helper-request.json");
        let said: Value = serde_json::from_str(&std::fs::read_to_string(&file).ok()?).ok()?;
        let _ = std::fs::remove_file(&file);
        Some((said["port"].as_u64()? as u16, said["token"].as_str()?.to_string()))
    }

    /// a program of the system run, its window never shown: what it printed, and whether it succeeded
    #[cfg(windows)]
    fn quiet(program: &str, arg_list: &[&str]) -> (bool, String) {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        match std::process::Command::new(program).args(arg_list).creation_flags(CREATE_NO_WINDOW).output() {
            Ok(done) => (done.status.success(), String::from_utf8_lossy(&done.stdout).to_string()),
            Err(error) => (false, error.to_string()),
        }
    }

    /// none | installed | other (a task starting another executable: set up again)
    pub fn state_of(exe: &Path) -> &'static str {
        #[cfg(windows)]
        {
            let (is_done, xml) = quiet("schtasks", &["/query", "/tn", NAME, "/xml"]);
            if !is_done {
                return "none";
            }
            let command = xml.split("<Command>").nth(1).and_then(|rest| rest.split("</Command>").next()).unwrap_or("").replace("&quot;", "").trim_matches('"').to_string();
            if command.eq_ignore_ascii_case(&exe.to_string_lossy()) { "installed" } else { "other" }
        }
        #[cfg(not(windows))]
        {
            let _ = exe;
            "none"
        }
    }

    /// the task run: the helper starts with the highest privileges, no question asked
    pub fn run() -> Result<()> {
        #[cfg(windows)]
        {
            let (is_done, said) = quiet("schtasks", &["/run", "/tn", NAME]);
            if is_done { Ok(()) } else { Err(conflict(format!("the task {NAME} did not run: {said}"))) }
        }
        #[cfg(not(windows))]
        {
            Err(refused("a volume's file table is read on Windows"))
        }
    }

    /// the task set up (Windows asks once) or taken away (Windows asks too): waits for it to be done
    pub fn install(exe: &Path) -> Result<()> {
        let command = format!("\\\"{}\\\" --ntfs-helper-request", exe.to_string_lossy());
        elevated_wait("schtasks", &format!("/create /tn \"{NAME}\" /tr \"{command}\" /sc once /st 00:00 /rl highest /it /f"))
    }

    pub fn remove() -> Result<()> {
        elevated_wait("schtasks", &format!("/delete /tn \"{NAME}\" /f"))
    }

    #[cfg(windows)]
    fn elevated_wait(program: &str, param: &str) -> Result<()> {
        use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
        use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
        use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
        use windows::core::PCWSTR;
        let verb: Vec<u16> = "runas\0".encode_utf16().collect();
        let file: Vec<u16> = program.encode_utf16().chain(std::iter::once(0)).collect();
        let param_wide: Vec<u16> = param.encode_utf16().chain(std::iter::once(0)).collect();
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(param_wide.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        unsafe {
            ShellExecuteExW(&mut info).map_err(|error| refused(format!("Windows did not give the permission: {error}")))?;
            if info.hProcess.is_invalid() {
                return Ok(());
            }
            let mut code = 1u32;
            if WaitForSingleObject(info.hProcess, INFINITE) == WAIT_OBJECT_0 {
                let _ = GetExitCodeProcess(info.hProcess, &mut code);
            }
            let _ = CloseHandle(info.hProcess);
            if code == 0 { Ok(()) } else { Err(crate::error::external(format!("{program} {param} failed (exit {code})"))) }
        }
    }

    #[cfg(not(windows))]
    fn elevated_wait(_program: &str, _param: &str) -> Result<()> {
        Err(refused("a volume's file table is read on Windows"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(frn: u64, parent: u64, name: &str, is_dir: bool) -> Record {
        Record { frn: frn | (1 << 48), parent: parent | (1 << 48), attrs: if is_dir { ATTR_DIR } else { 0x20 }, reason: 0, name: name.into() }
    }

    #[test]
    fn a_tree_of_records_and_its_changes() {
        let root = 100 | (1 << 48);
        let list = vec![record(101, 100, "docs", true), record(102, 101, "a.pdf", false), record(103, 100, "node_modules", true), record(104, 103, "x.js", false), record(105, 999, "elsewhere.txt", false)];
        let mut tree = tree_build("D:\\work", root, &list, &Exclude::new(&["node_modules".into()]));
        assert_eq!(tree.count(), 2);
        assert_eq!(tree.path(tree.find(&["docs", "a.pdf"]).unwrap()), "D:\\work\\docs\\a.pdf".replace('\\', &sep_native().to_string()));
        let change = |frn: u64, parent: u64, name: &str, reason: u32| Record { frn: frn | (1 << 48), parent: parent | (1 << 48), attrs: 0x20, reason, name: name.into() };
        assert_eq!(change_apply(&mut tree, &[change(106, 101, "b.pdf", REASON_CREATE)], &Exclude::new(&[])).count, 1);
        assert_eq!(change_apply(&mut tree, &[change(102, 100, "a2.pdf", REASON_RENAME_NEW)], &Exclude::new(&[])).count, 1);
        assert!(tree.find(&["a2.pdf"]).is_some());
        assert_eq!(change_apply(&mut tree, &[change(106, 101, "b.pdf", REASON_DELETE)], &Exclude::new(&[])).count, 1);
        assert_eq!(change_apply(&mut tree, &[change(102, 999, "a2.pdf", REASON_RENAME_NEW)], &Exclude::new(&[])).count, 1, "moved out of the location");
        assert_eq!(tree.count(), 1);
        let exclude = Exclude::new(&["docs/tmp".into(), "*.part".into()]);
        assert_eq!(change_apply(&mut tree, &[change(107, 101, "x.part", REASON_CREATE)], &exclude).count, 0, "a name left out");
        assert_eq!(change_apply(&mut tree, &[change(108, 101, "tmp", REASON_CREATE)], &exclude).count, 0, "a path left out");
        let folder_in = Record { frn: 109 | (1 << 48), parent: 101 | (1 << 48), attrs: ATTR_DIR, reason: REASON_RENAME_NEW, name: "moved in".into() };
        assert_eq!(change_apply(&mut tree, &[folder_in], &Exclude::new(&[])), Applied { count: 1, is_whole_needed: true }, "a folder moved in: read whole");
        let mut bytes = Vec::new();
        records_encode(&list, &mut bytes);
        assert_eq!(records_decode(&bytes).len(), 5);
    }
}
