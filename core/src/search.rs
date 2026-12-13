//! A search (doc/fsch_core.md#a-search): a compiled query judged against every entry of every location
//! at once (each tree split among the threads of the machine), what matched sorted, and kept: the page
//! reads it a window of rows at a time, as it scrolls, so a million results cost nothing to show.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

use rayon::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::query::{Compiled, Item};
use crate::tree::{DirCache, FLAG_STAT, Tree};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Sort {
    /// name | path | size | modified
    pub by: String,
    pub is_desc: bool,
    /// folders before files, whichever way the rest is sorted (a setting, not the page's)
    #[serde(skip)]
    pub is_folder_first: bool,
}

/// an entry found: which tree of the search, and where in it
#[derive(Clone, Copy, Debug)]
pub struct Ref {
    pub slot: u16,
    pub index: u32,
}

/// a location's tree as a search reads it
pub struct Slot {
    pub id: String,
    pub tree: Tree,
}

pub struct Found {
    pub id: u64,
    pub ref_list: Vec<Ref>,
    /// the trees it was made of: a location's id and the epoch of its tree then
    pub slot_list: Vec<(String, u64)>,
    pub compiled: Arc<Compiled>,
    pub sort: Sort,
    pub ms: u64,
}

/// the entries of the trees matching a query, sorted
pub fn run(slot_list: &[Slot], compiled: &Compiled, sort: &Sort) -> (Vec<Ref>, Vec<(String, u64)>) {
    let is_path_sort = sort.by == "path";
    let cache_list: Vec<Option<Arc<DirCache>>> = slot_list.iter().map(|slot| (compiled.is_folder_read || is_path_sort).then(|| slot.tree.dir_cache())).collect();
    let mut ref_list: Vec<Ref> = Vec::new();
    for (slot_index, slot) in slot_list.iter().enumerate() {
        let tree = &slot.tree;
        let entries = tree.entries();
        let cache = cache_list[slot_index].as_deref();
        let found: Vec<Ref> = (1..entries.len() as u32)
            .into_par_iter()
            .filter(|&index| {
                let entry = &entries[index as usize];
                if entry.is_gone() {
                    return false;
                }
                let (folder, folder_lower) = match cache {
                    Some(cache) => match (cache.shown.get(&entry.parent), cache.lower.get(&entry.parent)) {
                        (Some(shown), Some(lower)) => (shown.as_ref(), lower.as_ref()),
                        // its folder is not under the location (an entry of a file table left over)
                        _ => return false,
                    },
                    None => ("", ""),
                };
                compiled.is_match(&Item { name: tree.name(index), lower: tree.lower(index), folder, folder_lower, entry })
            })
            .map(|index| Ref { slot: slot_index as u16, index })
            .collect();
        ref_list.extend(found);
    }
    sort_apply(&mut ref_list, slot_list, &cache_list, sort);
    (ref_list, slot_list.iter().map(|slot| (slot.id.clone(), slot.tree.epoch)).collect())
}

fn sort_apply(ref_list: &mut [Ref], slot_list: &[Slot], cache_list: &[Option<Arc<DirCache>>], sort: &Sort) {
    let name_order = |a: &Ref, b: &Ref| {
        let (tree_a, tree_b) = (&slot_list[a.slot as usize].tree, &slot_list[b.slot as usize].tree);
        tree_a.lower(a.index).cmp(tree_b.lower(b.index)).then_with(|| tree_a.name(a.index).cmp(tree_b.name(b.index)))
    };
    let folder_lower = |one: &Ref| -> &str {
        let entry = slot_list[one.slot as usize].tree.entry(one.index);
        cache_list[one.slot as usize].as_ref().and_then(|cache| cache.lower.get(&entry.parent)).map(|text| text.as_ref()).unwrap_or("")
    };
    let entry_of = |one: &Ref| *slot_list[one.slot as usize].tree.entry(one.index);
    let order = |a: &Ref, b: &Ref| -> Ordering {
        match sort.by.as_str() {
            "path" => folder_lower(a).cmp(folder_lower(b)).then_with(|| name_order(a, b)),
            // folders (no size) before files; a size not known after the known
            "size" => {
                let (entry_a, entry_b) = (entry_of(a), entry_of(b));
                let key = |entry: &crate::tree::Entry| (!entry.is_dir(), entry.flags & FLAG_STAT != 0, entry.size);
                key(&entry_a).cmp(&key(&entry_b)).then_with(|| name_order(a, b))
            }
            "modified" => entry_of(a).mtime.cmp(&entry_of(b).mtime).then_with(|| name_order(a, b)),
            _ => name_order(a, b),
        }
    };
    let folder_first = |a: &Ref, b: &Ref| if sort.is_folder_first { entry_of(b).is_dir().cmp(&entry_of(a).is_dir()) } else { Ordering::Equal };
    if sort.is_desc {
        ref_list.par_sort_by(|a, b| folder_first(a, b).then_with(|| order(b, a)));
    } else {
        ref_list.par_sort_by(|a, b| folder_first(a, b).then_with(|| order(a, b)));
    }
}

/// the rows of a window of a search: what the page draws
pub fn rows(found: &Found, slot_list: &[Slot], offset: usize, limit: usize) -> Value {
    let slot_by_id: HashMap<&str, &Slot> = slot_list.iter().map(|slot| (slot.id.as_str(), slot)).collect();
    let mut is_stale = false;
    let mut row_list = Vec::new();
    for (at, one) in found.ref_list.iter().enumerate().skip(offset).take(limit) {
        let (location_id, epoch) = &found.slot_list[one.slot as usize];
        let Some(slot) = slot_by_id.get(location_id.as_str()).filter(|slot| slot.tree.epoch == *epoch) else {
            // its location was read again (or removed) since: the search is made again by the page
            is_stale = true;
            row_list.push(json!({ "at": at, "isGone": true }));
            continue;
        };
        let tree = &slot.tree;
        let entry = *tree.entry(one.index);
        let name = tree.name(one.index);
        let folder = tree.path(entry.parent);
        let path = crate::tree::path_join(&folder, name, tree.sep);
        let (size, mtime) = if entry.flags & FLAG_STAT != 0 { (entry.size, entry.mtime) } else { stat_now(&path) };
        let (name_mark, folder_mark) = found.compiled.marks(name, &folder);
        row_list.push(json!({
            "at": at,
            "key": format!("{location_id}:{epoch}:{}", one.index),
            "name": name,
            "folder": folder,
            "path": path,
            "isDir": entry.is_dir(),
            "isGone": entry.is_gone(),
            "size": if entry.is_dir() { Value::Null } else { json!(size) },
            "mtime": if mtime == 0 { Value::Null } else { json!(mtime) },
            "nameMark": name_mark,
            "folderMark": folder_mark,
        }));
    }
    json!({ "rowList": row_list, "isStale": is_stale, "total": found.ref_list.len() })
}

/// size and time read now, for an entry whose listing did not give them (a file table's)
fn stat_now(path: &str) -> (u64, i64) {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => (meta.len(), meta.modified().map(crate::util::ms_of).unwrap_or(0)),
        Err(_) => (0, 0),
    }
}

/// the paths of rows of a search (ranges of rows: what is selected), at most `max`
pub fn paths(found: &Found, slot_list: &[Slot], range_list: &[(usize, usize)], max: usize) -> Vec<String> {
    let slot_by_id: HashMap<&str, &Slot> = slot_list.iter().map(|slot| (slot.id.as_str(), slot)).collect();
    let mut out = Vec::new();
    for &(start, end) in range_list {
        for one in found.ref_list.iter().take(end.saturating_add(1)).skip(start) {
            if out.len() >= max {
                return out;
            }
            let (location_id, epoch) = &found.slot_list[one.slot as usize];
            if let Some(slot) = slot_by_id.get(location_id.as_str()).filter(|slot| slot.tree.epoch == *epoch) {
                if !slot.tree.entry(one.index).is_gone() {
                    out.push(slot.tree.path(one.index));
                }
            }
        }
    }
    out
}

/// where rows of an older search stand in this one, by their keys (`{location}:{epoch}:{index}`): what
/// was selected stays selected when a search is made again after the index changed (a location read
/// anew since has other indexes: its keys are found nowhere)
pub fn locate(found: &Found, key_list: &[String]) -> Vec<Option<usize>> {
    let slot_of: HashMap<String, u16> = found.slot_list.iter().enumerate().map(|(at, (id, epoch))| (format!("{id}:{epoch}"), at as u16)).collect();
    let mut wanted: HashMap<(u16, u32), Vec<usize>> = HashMap::new();
    for (order, key) in key_list.iter().enumerate() {
        let Some((tree, index)) = key.rsplit_once(':') else { continue };
        let (Some(&slot), Ok(index)) = (slot_of.get(tree), index.parse::<u32>()) else { continue };
        wanted.entry((slot, index)).or_default().push(order);
    }
    let mut out = vec![None; key_list.len()];
    if wanted.is_empty() {
        return out;
    }
    for (at, one) in found.ref_list.iter().enumerate() {
        if let Some(order_list) = wanted.get(&(one.slot, one.index)) {
            for &order in order_list {
                out[order] = Some(at);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::Query;
    use crate::tree::{FLAG_DIR, FLAG_STAT};

    fn slot_list() -> Vec<Slot> {
        let mut tree = Tree::new("Z:\\media", '\\');
        let photos = tree.add(0, "Photos", FLAG_DIR, 0, 0);
        tree.add(photos, "b trip.jpg", FLAG_STAT, 30, 3);
        tree.add(photos, "A trip.JPG", FLAG_STAT, 10, 2);
        tree.add(0, "trip notes.txt", FLAG_STAT, 20, 1);
        vec![Slot { id: "z".into(), tree }]
    }

    #[test]
    fn found_sorted_and_read() {
        let slot_list = slot_list();
        let compiled = Arc::new(Compiled::new(&Query { text: "trip".into(), ..Query::default() }, '\\').unwrap());
        let (ref_list, slot_ids) = run(&slot_list, &compiled, &Sort::default());
        assert_eq!(ref_list.len(), 3);
        let found = Found { id: 1, ref_list, slot_list: slot_ids, compiled: Arc::clone(&compiled), sort: Sort::default(), ms: 0 };
        let said = rows(&found, &slot_list, 0, 10);
        assert_eq!(said["rowList"][0]["name"], "A trip.JPG");
        assert_eq!(said["rowList"][0]["path"], "Z:\\media\\Photos\\A trip.JPG");
        assert_eq!(said["rowList"][0]["folder"], "Z:\\media\\Photos");
        assert_eq!(said["rowList"][0]["nameMark"], json!([[2, 6]]));
        let (by_size, _) = run(&slot_list, &compiled, &Sort { by: "size".into(), is_desc: true, ..Sort::default() });
        assert_eq!(slot_list[0].tree.name(by_size[0].index), "b trip.jpg");
        let (by_path, _) = run(&slot_list, &compiled, &Sort { by: "path".into(), ..Sort::default() });
        assert_eq!(slot_list[0].tree.name(by_path[0].index), "trip notes.txt");
        let found = Found { id: 2, ref_list: by_path, slot_list: vec![("z".into(), slot_list[0].tree.epoch)], compiled, sort: Sort::default(), ms: 0 };
        assert_eq!(paths(&found, &slot_list, &[(1, 2)], 10), vec!["Z:\\media\\Photos\\A trip.JPG", "Z:\\media\\Photos\\b trip.jpg"]);
        let key = rows(&found, &slot_list, 2, 1)["rowList"][0]["key"].as_str().unwrap().to_string();
        assert_eq!(locate(&found, &[key, "z:0:1".into(), "gone".into()]), vec![Some(2), None, None]);
    }
}
