//! The names under one location, as a tree (doc/fsch_core.md#the-index): an entry a file or a folder,
//! each knowing its folder by its index; entry 0 is the location itself. Its path is the location's
//! path as the person added it (`Z:\media`, never the server the drive is mapped to) and the names
//! under it, so every path shown, opened or copied begins as they typed it.
//!
//! Names are kept in two arenas, as written and in lower case (what a search ignoring case reads),
//! so a million entries are a few allocations. An entry taken out is marked gone, its room left: its
//! index never means another file while a search holding it is read (`epoch` changes only when the
//! tree is made again, by a new scan).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::error::{Result, external, invalid};

pub const FLAG_DIR: u8 = 1;
pub const FLAG_GONE: u8 = 2;
/// size and time are known (a walk reads them; a volume's file table read by its records does not)
pub const FLAG_STAT: u8 = 4;
/// a link or a junction: listed, never walked into
pub const FLAG_LINK: u8 = 8;

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub parent: u32,
    name_off: u32,
    lower_off: u32,
    name_len: u16,
    lower_len: u16,
    pub flags: u8,
    pub size: u64,
    /// modified, ms since 1970 (UTC); 0 when not known
    pub mtime: i64,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.flags & FLAG_DIR != 0
    }
    pub fn is_gone(&self) -> bool {
        self.flags & FLAG_GONE != 0
    }
}

/// the paths of the folders of a tree, as shown and in lower case, made once per version of it
#[derive(Default)]
pub struct DirCache {
    pub shown: HashMap<u32, Box<str>>,
    pub lower: HashMap<u32, Box<str>>,
}

pub struct Tree {
    /// the location's path as shown (`Z:\media`, `C:\`, `/Users/me`)
    pub root: String,
    pub sep: char,
    entries: Vec<Entry>,
    names: String,
    lowers: String,
    children: HashMap<u32, Vec<u32>>,
    /// changes when the tree is made again (a scan): indexes of an older epoch mean nothing here
    pub epoch: u64,
    /// changes with every change of an entry
    pub version: u64,
    gone_count: usize,
    dir_cache: Mutex<Option<(u64, Arc<DirCache>)>>,
    /// the volume's file references (a tree read from an NTFS file table): reference -> index
    pub frn: Option<HashMap<u64, u32>>,
    /// where in its volume's change journal the tree stands (a tree read from a file table): the next
    /// change not in it. Kept with the tree, so a start goes on from there instead of reading it anew
    pub journal: Option<Journal>,
    /// when it was read whole (a time as kept: 20261213_14050512+09)
    pub read_at: String,
}

/// a place in a volume's change journal
#[derive(Clone, Debug, PartialEq)]
pub struct Journal {
    /// `C:`
    pub volume: String,
    /// the journal's id: another id is another journal (the old one deleted), nothing to go on from
    pub id: u64,
    /// the number of the next change
    pub usn: i64,
}

pub fn sep_native() -> char {
    if cfg!(windows) { '\\' } else { '/' }
}

/// a path as a person typed it, made the form it is shown in: the system's separator, no separator at
/// its end (but a drive's root keeps it: `Z:\`), `Z:` read as `Z:\`
pub fn root_normal(said: &str, sep: char) -> String {
    let said = said.trim();
    // a share as other programs write it: smb://server/share, or server/share with no \\\\ before it
    // (a path on Windows begins with a drive's letter or a separator: anything else names a server)
    let said = said.strip_prefix("smb:").or_else(|| said.strip_prefix("file:")).unwrap_or(said);
    let is_share_bare = sep == '\\' && !said.is_empty() && !said.starts_with(['/', '\\']) && !(said.len() >= 2 && said.as_bytes()[1] == b':');
    let said = if is_share_bare { format!("//{said}") } else { said.to_string() };
    let mut text: String = said.chars().map(|one| if one == '/' || one == '\\' { sep } else { one }).collect();
    if sep == '\\' && text.len() == 2 && text.ends_with(':') {
        text.push('\\');
    }
    while text.len() > 1 && text.ends_with(sep) && !(sep == '\\' && text.len() == 3 && text.as_bytes()[1] == b':') && !(sep == '\\' && text == "\\\\") {
        text.pop();
    }
    if sep == '\\' && text.len() >= 2 && text.as_bytes()[1] == b':' {
        // the drive's letter as Windows writes it
        let mut chars: Vec<char> = text.chars().collect();
        chars[0] = chars[0].to_ascii_uppercase();
        text = chars.into_iter().collect();
    }
    text
}

pub fn path_join(base: &str, name: &str, sep: char) -> String {
    let mut out = String::with_capacity(base.len() + name.len() + 1);
    out.push_str(base);
    if !base.ends_with(sep) {
        out.push(sep);
    }
    out.push_str(name);
    out
}

pub fn lower_of(text: &str) -> String {
    if text.is_ascii() { text.to_ascii_lowercase() } else { text.to_lowercase() }
}

impl Tree {
    pub fn new(root: &str, sep: char) -> Tree {
        let mut tree = Tree {
            root: root_normal(root, sep),
            sep,
            entries: Vec::new(),
            names: String::new(),
            lowers: String::new(),
            children: HashMap::new(),
            epoch: epoch_new(),
            version: 1,
            gone_count: 0,
            dir_cache: Mutex::new(None),
            frn: None,
            journal: None,
            read_at: String::new(),
        };
        tree.entries.push(Entry { parent: u32::MAX, name_off: 0, lower_off: 0, name_len: 0, lower_len: 0, flags: FLAG_DIR | FLAG_STAT, size: 0, mtime: 0 });
        tree
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// the entries there are, the location itself and those gone left out
    pub fn count(&self) -> usize {
        self.entries.len() - 1 - self.gone_count
    }

    pub fn entry(&self, index: u32) -> &Entry {
        &self.entries[index as usize]
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn name(&self, index: u32) -> &str {
        let entry = &self.entries[index as usize];
        &self.names[entry.name_off as usize..entry.name_off as usize + entry.name_len as usize]
    }

    pub fn lower(&self, index: u32) -> &str {
        let entry = &self.entries[index as usize];
        &self.lowers[entry.lower_off as usize..entry.lower_off as usize + entry.lower_len as usize]
    }

    /// an entry added under a folder: its index
    pub fn add(&mut self, parent: u32, name: &str, flags: u8, size: u64, mtime: i64) -> u32 {
        let name = if name.len() > u16::MAX as usize { &name[..name.floor_char_boundary(u16::MAX as usize)] } else { name };
        let lower = lower_of(name);
        let lower = if lower.len() > u16::MAX as usize { lower[..lower.floor_char_boundary(u16::MAX as usize)].to_string() } else { lower };
        let index = self.entries.len() as u32;
        self.entries.push(Entry {
            parent,
            name_off: self.names.len() as u32,
            lower_off: self.lowers.len() as u32,
            name_len: name.len() as u16,
            lower_len: lower.len() as u16,
            flags,
            size,
            mtime,
        });
        self.names.push_str(name);
        self.lowers.push_str(&lower);
        if parent != u32::MAX {
            self.children.entry(parent).or_default().push(index);
        }
        self.version += 1;
        index
    }

    pub fn children_of(&self, index: u32) -> &[u32] {
        self.children.get(&index).map(Vec::as_slice).unwrap_or(&[])
    }

    /// the entry of a folder holding this name (as the system compares names: ignoring case on Windows)
    pub fn child_find(&self, parent: u32, name: &str) -> Option<u32> {
        let list = self.children.get(&parent)?;
        if self.sep == '\\' {
            let lower = lower_of(name);
            list.iter().copied().find(|&one| !self.entries[one as usize].is_gone() && self.lower(one) == lower)
        } else {
            list.iter().copied().find(|&one| !self.entries[one as usize].is_gone() && self.name(one) == name)
        }
    }

    /// an entry taken out, and all it holds
    pub fn remove(&mut self, index: u32) {
        if index == 0 || self.entries[index as usize].is_gone() {
            return;
        }
        let parent = self.entries[index as usize].parent;
        if let Some(list) = self.children.get_mut(&parent) {
            list.retain(|&one| one != index);
        }
        let mut stack = vec![index];
        while let Some(one) = stack.pop() {
            let entry = &mut self.entries[one as usize];
            if entry.is_gone() {
                continue;
            }
            entry.flags |= FLAG_GONE;
            self.gone_count += 1;
            if let Some(list) = self.children.remove(&one) {
                stack.extend(list);
            }
        }
        self.version += 1;
    }

    pub fn stat_set(&mut self, index: u32, size: u64, mtime: i64) {
        let entry = &mut self.entries[index as usize];
        entry.size = size;
        entry.mtime = mtime;
        entry.flags |= FLAG_STAT;
        self.version += 1;
    }

    /// size and time of an entry read now, kept without counting as a change (rows shown of a tree read from a file table)
    pub fn stat_fill(&mut self, index: u32, size: u64, mtime: i64) {
        let entry = &mut self.entries[index as usize];
        entry.size = size;
        entry.mtime = mtime;
        entry.flags |= FLAG_STAT;
    }

    /// renamed, or moved to another folder (a change read from a volume's journal)
    pub fn rename(&mut self, index: u32, parent: u32, name: &str) {
        let old_parent = self.entries[index as usize].parent;
        if old_parent != parent {
            if let Some(list) = self.children.get_mut(&old_parent) {
                list.retain(|&one| one != index);
            }
            self.children.entry(parent).or_default().push(index);
        }
        let lower = lower_of(name);
        let entry = &mut self.entries[index as usize];
        entry.parent = parent;
        entry.name_off = self.names.len() as u32;
        entry.lower_off = self.lowers.len() as u32;
        entry.name_len = name.len().min(u16::MAX as usize) as u16;
        entry.lower_len = lower.len().min(u16::MAX as usize) as u16;
        self.names.push_str(&name[..entry.name_len as usize]);
        self.lowers.push_str(&lower[..entry.lower_len as usize]);
        self.version += 1;
    }

    /// whether an entry is the location or under it (an entry of a file table whose folders were lost is not)
    pub fn is_rooted(&self, mut index: u32) -> bool {
        let mut step = 0;
        while index != 0 {
            let entry = &self.entries[index as usize];
            if entry.is_gone() || entry.parent == u32::MAX || step > 4096 {
                return false;
            }
            index = entry.parent;
            step += 1;
        }
        true
    }

    /// the path of an entry as shown
    pub fn path(&self, index: u32) -> String {
        if index == 0 {
            return self.root.clone();
        }
        let mut chain = Vec::new();
        let mut at = index;
        while at != 0 && at != u32::MAX && chain.len() < 4096 {
            chain.push(at);
            at = self.entries[at as usize].parent;
        }
        let mut out = self.root.clone();
        for one in chain.iter().rev() {
            if !out.ends_with(self.sep) {
                out.push(self.sep);
            }
            out.push_str(self.name(*one));
        }
        out
    }

    /// the path of an entry under the location, `/` between its parts ("" for the location)
    pub fn rel_path(&self, index: u32) -> String {
        let mut chain = Vec::new();
        let mut at = index;
        while at != 0 && at != u32::MAX && chain.len() < 4096 {
            chain.push(self.name(at));
            at = self.entries[at as usize].parent;
        }
        chain.reverse();
        chain.join("/")
    }

    /// the entry at a path given relative to the location (its parts), when there is one
    pub fn find(&self, part_list: &[&str]) -> Option<u32> {
        let mut at = 0;
        for part in part_list {
            at = self.child_find(at, part)?;
        }
        Some(at)
    }

    /// the paths of every folder, as shown and in lower case, for this version of the tree
    pub fn dir_cache(&self) -> Arc<DirCache> {
        let mut held = self.dir_cache.lock().unwrap();
        if let Some((version, cache)) = held.as_ref() {
            if *version == self.version {
                return Arc::clone(cache);
            }
        }
        let mut cache = DirCache::default();
        cache.shown.insert(0, self.root.clone().into_boxed_str());
        cache.lower.insert(0, lower_of(&self.root).into_boxed_str());
        // folders in the order they were added: a folder is added before what it holds, except where a
        // file table gives them in any order: then by walking down from the location
        let mut stack = vec![0u32];
        while let Some(dir) = stack.pop() {
            let base_shown = cache.shown.get(&dir).cloned().unwrap_or_default();
            let base_lower = cache.lower.get(&dir).cloned().unwrap_or_default();
            for &child in self.children_of(dir) {
                let entry = &self.entries[child as usize];
                if entry.is_dir() && !entry.is_gone() {
                    cache.shown.insert(child, path_join(&base_shown, self.name(child), self.sep).into_boxed_str());
                    cache.lower.insert(child, path_join(&base_lower, self.lower(child), self.sep).into_boxed_str());
                    stack.push(child);
                }
            }
        }
        let cache = Arc::new(cache);
        *held = Some((self.version, Arc::clone(&cache)));
        cache
    }

    // ---- kept on disk: the tree read back at the next start, searched while it is scanned again ----

    pub fn save(&self, file: &Path) -> Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temp = file.with_extension("tmp");
        {
            let mut out = std::io::BufWriter::new(std::fs::File::create(&temp)?);
            out.write_all(SNAPSHOT_MAGIC)?;
            text_write(&mut out, &self.root)?;
            out.write_all(&(self.sep as u32).to_le_bytes())?;
            text_write(&mut out, &self.read_at)?;
            let journal = self.journal.clone().unwrap_or(Journal { volume: String::new(), id: 0, usn: 0 });
            text_write(&mut out, &journal.volume)?;
            out.write_all(&journal.id.to_le_bytes())?;
            out.write_all(&journal.usn.to_le_bytes())?;
            // the reference of each entry (a tree of a file table), by its index
            let mut frn_of: HashMap<u32, u64> = HashMap::new();
            if let Some(frn_map) = &self.frn {
                frn_of.reserve(frn_map.len());
                for (&frn, &index) in frn_map {
                    frn_of.insert(index, frn);
                }
            }
            out.write_all(&frn_of.get(&0).copied().unwrap_or(0).to_le_bytes())?;
            // entries gone are left out: indexes are made anew, a parent always before what it holds
            let mut index_new: HashMap<u32, u32> = HashMap::new();
            index_new.insert(0, 0);
            let mut order = Vec::with_capacity(self.count());
            let mut stack = vec![0u32];
            while let Some(dir) = stack.pop() {
                for &child in self.children_of(dir) {
                    if self.entries[child as usize].is_gone() {
                        continue;
                    }
                    index_new.insert(child, (order.len() + 1) as u32);
                    order.push(child);
                    if self.entries[child as usize].is_dir() {
                        stack.push(child);
                    }
                }
            }
            out.write_all(&(order.len() as u64).to_le_bytes())?;
            for &one in &order {
                let entry = &self.entries[one as usize];
                out.write_all(&index_new[&entry.parent].to_le_bytes())?;
                out.write_all(&[entry.flags])?;
                out.write_all(&entry.size.to_le_bytes())?;
                out.write_all(&entry.mtime.to_le_bytes())?;
                out.write_all(&frn_of.get(&one).copied().unwrap_or(0).to_le_bytes())?;
                text_write(&mut out, self.name(one))?;
            }
            out.flush()?;
        }
        std::fs::rename(&temp, file)?;
        Ok(())
    }

    pub fn load(file: &Path) -> Result<Tree> {
        let bytes = std::fs::read(file)?;
        let mut at = &bytes[..];
        let mut magic = [0u8; 8];
        at.read_exact(&mut magic)?;
        // the first form kept no journal and no references: read as it is, the location read anew
        let is_first = &magic == SNAPSHOT_MAGIC_FIRST;
        if &magic != SNAPSHOT_MAGIC && !is_first {
            return Err(invalid(format!("{} is not an index this version reads", file.display())));
        }
        let root = text_read(&mut at)?;
        let sep = char::from_u32(u32_read(&mut at)?).ok_or_else(|| invalid("a separator that is no character"))?;
        let mut read_at = String::new();
        let mut journal = None;
        let mut root_frn = 0u64;
        if !is_first {
            read_at = text_read(&mut at)?;
            let volume = text_read(&mut at)?;
            let id = u64_read(&mut at)?;
            let usn = u64_read(&mut at)? as i64;
            if !volume.is_empty() {
                journal = Some(Journal { volume, id, usn });
            }
            root_frn = u64_read(&mut at)?;
        }
        let count = u64_read(&mut at)? as usize;
        let mut tree = Tree::new(&root, sep);
        tree.root = root;
        tree.read_at = read_at;
        tree.entries.reserve(count);
        let mut frn_map: HashMap<u64, u32> = HashMap::new();
        if root_frn != 0 {
            frn_map.insert(root_frn, 0);
        }
        for _ in 0..count {
            let parent = u32_read(&mut at)?;
            let mut flags = [0u8; 1];
            at.read_exact(&mut flags)?;
            let size = u64_read(&mut at)?;
            let mtime = u64_read(&mut at)? as i64;
            let frn = if is_first { 0 } else { u64_read(&mut at)? };
            let name = text_read(&mut at)?;
            if parent as usize >= tree.entries.len() {
                return Err(external(format!("{} is broken: an entry before its folder", file.display())));
            }
            let added = tree.add(parent, &name, flags[0] & !FLAG_GONE, size, mtime);
            if frn != 0 {
                frn_map.insert(frn, added);
            }
        }
        // a journal without the references of its entries could not be followed: it is no journal
        if journal.is_some() && !frn_map.is_empty() {
            tree.frn = Some(frn_map);
            tree.journal = journal;
        }
        Ok(tree)
    }
}

const SNAPSHOT_MAGIC_FIRST: &[u8; 8] = b"FSCHIDX1";
const SNAPSHOT_MAGIC: &[u8; 8] = b"FSCHIDX2";

fn text_write(out: &mut impl Write, text: &str) -> std::io::Result<()> {
    out.write_all(&(text.len() as u32).to_le_bytes())?;
    out.write_all(text.as_bytes())
}

fn u32_read(at: &mut &[u8]) -> std::io::Result<u32> {
    let mut bytes = [0u8; 4];
    at.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

fn u64_read(at: &mut &[u8]) -> std::io::Result<u64> {
    let mut bytes = [0u8; 8];
    at.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}

fn text_read(at: &mut &[u8]) -> std::io::Result<String> {
    let len = u32_read(at)? as usize;
    if at.len() < len {
        return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "a name cut short"));
    }
    let text = String::from_utf8_lossy(&at[..len]).to_string();
    *at = &at[len..];
    Ok(text)
}

fn epoch_new() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_is_kept_as_typed() {
        assert_eq!(root_normal("Z:/media/", '\\'), "Z:\\media");
        assert_eq!(root_normal("z:", '\\'), "Z:\\");
        assert_eq!(root_normal("Z:\\", '\\'), "Z:\\");
        assert_eq!(root_normal("/Users/me/", '/'), "/Users/me");
        assert_eq!(root_normal("/", '/'), "/");
        assert_eq!(root_normal("192.168.1.4/Data/", '\\'), "\\\\192.168.1.4\\Data");
        assert_eq!(root_normal("//192.168.1.4/Data", '\\'), "\\\\192.168.1.4\\Data");
        assert_eq!(root_normal("smb://nas/media/photos", '\\'), "\\\\nas\\media\\photos");
        assert_eq!(root_normal("\\\\nas\\media\\", '\\'), "\\\\nas\\media");
    }

    #[test]
    fn paths_and_removal() {
        let mut tree = Tree::new("Z:\\media", '\\');
        let a = tree.add(0, "Photos", FLAG_DIR, 0, 0);
        let b = tree.add(a, "Trip.JPG", FLAG_STAT, 10, 5);
        assert_eq!(tree.path(b), "Z:\\media\\Photos\\Trip.JPG");
        assert_eq!(tree.lower(b), "trip.jpg");
        assert_eq!(tree.find(&["photos", "trip.jpg"]), Some(b));
        assert_eq!(tree.dir_cache().shown[&a].as_ref(), "Z:\\media\\Photos");
        tree.remove(a);
        assert!(tree.entry(b).is_gone());
        assert_eq!(tree.count(), 0);
    }

    #[test]
    fn saved_and_read_back() {
        let dir = std::env::temp_dir().join(format!("fsch-tree-{}", std::process::id()));
        let mut tree = Tree::new("/data", '/');
        let a = tree.add(0, "a", FLAG_DIR, 0, 0);
        tree.add(a, "b.txt", FLAG_STAT, 3, 1700000000000);
        let gone = tree.add(0, "gone", 0, 0, 0);
        tree.remove(gone);
        let file = dir.join("t.idx");
        tree.save(&file).unwrap();
        let back = Tree::load(&file).unwrap();
        assert_eq!(back.count(), 2);
        assert_eq!(back.path(2), "/data/a/b.txt");
        assert_eq!(back.entry(2).mtime, 1700000000000);
        assert!(back.journal.is_none());
        // a tree of a file table keeps its place in the journal and the reference of each entry
        let mut tree = Tree::new("C:\\work", '\\');
        let a = tree.add(0, "a", FLAG_DIR, 0, 0);
        let b = tree.add(a, "b.txt", 0, 0, 0);
        tree.frn = Some([(500u64, 0u32), (501, a), (502, b)].into_iter().collect());
        tree.journal = Some(Journal { volume: "C:".into(), id: 77, usn: 12345 });
        tree.read_at = "20261213_14050512+09".into();
        tree.save(&file).unwrap();
        let back = Tree::load(&file).unwrap();
        assert_eq!(back.journal, Some(Journal { volume: "C:".into(), id: 77, usn: 12345 }));
        assert_eq!(back.read_at, "20261213_14050512+09");
        let frn = back.frn.as_ref().unwrap();
        assert_eq!(back.name(frn[&502]), "b.txt");
        assert_eq!(frn[&500], 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
