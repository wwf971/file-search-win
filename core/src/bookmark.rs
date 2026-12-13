//! Bookmarks and recent queries (doc/fsch_core.md#bookmarks).
//!
//! A bookmark is a query kept under a name, in folders nested as deep as wanted, in the person's own
//! order: a rank in its folder (`rank`, lexorank, given the first time an order has to be kept: the
//! page works the ranks out with the kit's `rankMove` and says them here). A bookmark keeps every
//! version of its query: a change of the query is a new version, never a change of an old one, and an
//! old version is taken back by making it the newest again (`version/restore`). Its name is no
//! version: renaming it changes no query.
//!
//! A query becomes recent when something was done with what it found (a file opened, its path copied,
//! files dragged out): searching alone keeps nothing. The recent are kept newest first, the same
//! query once, as many as `recent.max` says; they have no order of their own until bookmarked.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{Result, invalid, not_found};
use crate::query::Query;
use crate::util::{id_new, json_read, json_write, time_now};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Version {
    pub version: u32,
    pub time: String,
    pub query: Query,
    pub note: String,
    /// made by taking an older version back: which
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restored_from: Option<u32>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Bookmark {
    pub id: String,
    /// folder | query
    pub kind: String,
    pub parent_id: Option<String>,
    /// its place among those of its folder; none until an order was kept
    pub rank: Option<String>,
    pub name: String,
    pub created_at: String,
    /// a query's versions, oldest first; a folder has none
    pub version_list: Vec<Version>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct BookmarkFile {
    format_version: u32,
    item_list: Vec<Bookmark>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Recent {
    pub key: String,
    pub query: Query,
    pub time: String,
    pub count: u32,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct RecentFile {
    format_version: u32,
    item_list: Vec<Recent>,
}

/// what makes two queries the same one: its words as typed (spaces at the ends left out; / and \ alike
/// unless they are regular expressions) and how it is read
pub fn query_key(query: &Query) -> String {
    let mut value = serde_json::to_value(query).unwrap_or(Value::Null);
    let text = query.text.trim();
    value["text"] = json!(if query.is_regex { text.to_string() } else { text.replace('\\', "/") });
    if value["target"].as_str().unwrap_or("").is_empty() {
        value["target"] = json!("name");
    }
    if value["kind"].as_str().unwrap_or("").is_empty() {
        value["kind"] = json!("all");
    }
    if query.expr.as_ref().is_some_and(|expr| expr["op"].is_string() && expr["itemList"].as_array().is_some_and(|list| list.is_empty())) {
        value["expr"] = Value::Null;
    }
    value.to_string()
}

fn rank_check(rank: &str) -> Result<()> {
    let is_valid = !rank.is_empty() && rank.bytes().all(|one| one.is_ascii_digit() || one.is_ascii_lowercase()) && !rank.ends_with('0');
    if is_valid { Ok(()) } else { Err(invalid(format!("{rank} is no rank (0-9 a-z, not ending in 0)"))) }
}

pub struct BookmarkStore {
    file: PathBuf,
    recent_file: PathBuf,
    held: Mutex<BookmarkFile>,
    recent: Mutex<RecentFile>,
}

impl BookmarkStore {
    pub fn open(workspace: &Path) -> Result<BookmarkStore> {
        let file = workspace.join("bookmarks.json");
        let recent_file = workspace.join("recent.json");
        Ok(BookmarkStore { held: Mutex::new(json_read(&file)?.unwrap_or_default()), recent: Mutex::new(json_read(&recent_file)?.unwrap_or_default()), file, recent_file })
    }

    fn write(&self, held: &mut BookmarkFile) -> Result<()> {
        held.format_version = 1;
        json_write(&self.file, &*held)
    }

    pub fn list(&self) -> Value {
        json!({ "itemList": self.held.lock().unwrap().item_list })
    }

    fn folder_check(held: &BookmarkFile, parent_id: &Option<String>) -> Result<()> {
        match parent_id {
            None => Ok(()),
            Some(id) => match held.item_list.iter().find(|one| &one.id == id) {
                Some(one) if one.kind == "folder" => Ok(()),
                Some(_) => Err(invalid("a bookmark holds nothing: only a folder does")),
                None => Err(not_found(format!("there is no folder {id}"))),
            },
        }
    }

    fn parent_of(param: &Value) -> Option<String> {
        param["parentId"].as_str().filter(|one| !one.is_empty()).map(str::to_string)
    }

    /// a query bookmarked: its first version
    pub fn add(&self, param: &Value) -> Result<Bookmark> {
        let query: Query = serde_json::from_value(param["query"].clone()).map_err(|error| invalid(format!("the query cannot be read: {error}")))?;
        let parent_id = Self::parent_of(param);
        let rank = param["rank"].as_str().map(str::to_string);
        if let Some(rank) = &rank {
            rank_check(rank)?;
        }
        let mut held = self.held.lock().unwrap();
        Self::folder_check(&held, &parent_id)?;
        let name = param["name"].as_str().map(str::trim).filter(|one| !one.is_empty()).map(str::to_string).unwrap_or_else(|| name_default(&query));
        let time = time_now();
        let item = Bookmark {
            id: id_new(),
            kind: "query".into(),
            parent_id,
            rank,
            name,
            created_at: time.clone(),
            version_list: vec![Version { version: 1, time, query, note: param["note"].as_str().unwrap_or("").to_string(), restored_from: None }],
        };
        held.item_list.push(item.clone());
        self.rank_list_put(&mut held, param)?;
        self.write(&mut held)?;
        Ok(item)
    }

    pub fn folder_add(&self, param: &Value) -> Result<Bookmark> {
        let parent_id = Self::parent_of(param);
        let rank = param["rank"].as_str().map(str::to_string);
        if let Some(rank) = &rank {
            rank_check(rank)?;
        }
        let mut held = self.held.lock().unwrap();
        Self::folder_check(&held, &parent_id)?;
        let count = held.item_list.iter().filter(|one| one.kind == "folder").count();
        let name = param["name"].as_str().map(str::trim).filter(|one| !one.is_empty()).map(str::to_string).unwrap_or_else(|| format!("Folder {}", count + 1));
        let item = Bookmark { id: id_new(), kind: "folder".into(), parent_id, rank, name, created_at: time_now(), version_list: Vec::new() };
        held.item_list.push(item.clone());
        self.rank_list_put(&mut held, param)?;
        self.write(&mut held)?;
        Ok(item)
    }

    /// renamed, or its query changed: a new version (the same query as the newest makes none)
    pub fn update(&self, param: &Value) -> Result<Bookmark> {
        let id = param["id"].as_str().unwrap_or("");
        let mut held = self.held.lock().unwrap();
        let item = held.item_list.iter_mut().find(|one| one.id == id).ok_or_else(|| not_found(format!("there is no bookmark {id}")))?;
        if let Some(name) = param["name"].as_str() {
            let name = name.trim();
            if name.is_empty() {
                return Err(invalid("a bookmark needs a name"));
            }
            item.name = name.to_string();
        }
        if !param["query"].is_null() {
            if item.kind != "query" {
                return Err(invalid("a folder holds no query"));
            }
            let query: Query = serde_json::from_value(param["query"].clone()).map_err(|error| invalid(format!("the query cannot be read: {error}")))?;
            let is_same = item.version_list.last().is_some_and(|last| query_key(&last.query) == query_key(&query));
            if !is_same {
                let version = item.version_list.last().map_or(1, |last| last.version + 1);
                item.version_list.push(Version { version, time: time_now(), query, note: param["note"].as_str().unwrap_or("").to_string(), restored_from: None });
            }
        }
        let item = item.clone();
        self.write(&mut held)?;
        Ok(item)
    }

    /// an older version taken back: a new version, the same as it
    pub fn version_restore(&self, param: &Value) -> Result<Bookmark> {
        let id = param["id"].as_str().unwrap_or("");
        let version = param["version"].as_u64().ok_or_else(|| invalid("which version is to be taken back"))? as u32;
        let mut held = self.held.lock().unwrap();
        let item = held.item_list.iter_mut().find(|one| one.id == id).ok_or_else(|| not_found(format!("there is no bookmark {id}")))?;
        let old = item.version_list.iter().find(|one| one.version == version).cloned().ok_or_else(|| not_found(format!("{} has no version {version}", item.name)))?;
        let next = item.version_list.last().map_or(1, |last| last.version + 1);
        item.version_list.push(Version { version: next, time: time_now(), query: old.query, note: String::new(), restored_from: Some(version) });
        let item = item.clone();
        self.write(&mut held)?;
        Ok(item)
    }

    /// moved into a folder, or to another place among its neighbours: `rank` its rank there, and
    /// `rankList` ranks given at the same time to neighbours that had none
    pub fn move_to(&self, param: &Value) -> Result<()> {
        let id = param["id"].as_str().unwrap_or("").to_string();
        let parent_id = Self::parent_of(param);
        let mut held = self.held.lock().unwrap();
        Self::folder_check(&held, &parent_id)?;
        // a folder is never put into itself or what it holds
        let mut at = parent_id.clone();
        while let Some(one) = at {
            if one == id {
                return Err(invalid("a folder cannot hold itself"));
            }
            at = held.item_list.iter().find(|item| item.id == one).and_then(|item| item.parent_id.clone());
        }
        let rank = param["rank"].as_str().map(str::to_string);
        if let Some(rank) = &rank {
            rank_check(rank)?;
        }
        let item = held.item_list.iter_mut().find(|one| one.id == id).ok_or_else(|| not_found(format!("there is no bookmark {id}")))?;
        item.parent_id = parent_id;
        item.rank = rank;
        self.rank_list_put(&mut held, param)?;
        self.write(&mut held)
    }

    fn rank_list_put(&self, held: &mut BookmarkFile, param: &Value) -> Result<()> {
        for one in param["rankList"].as_array().into_iter().flatten() {
            let (Some(id), Some(rank)) = (one["id"].as_str(), one["rank"].as_str()) else { continue };
            rank_check(rank)?;
            if let Some(item) = held.item_list.iter_mut().find(|item| item.id == id) {
                item.rank = Some(rank.to_string());
            }
        }
        Ok(())
    }

    /// a bookmark removed; a folder with all it holds
    pub fn remove(&self, param: &Value) -> Result<usize> {
        let id = param["id"].as_str().unwrap_or("").to_string();
        let mut held = self.held.lock().unwrap();
        if !held.item_list.iter().any(|one| one.id == id) {
            return Err(not_found(format!("there is no bookmark {id}")));
        }
        let mut gone = vec![id];
        let mut at = 0;
        while at < gone.len() {
            let parent = gone[at].clone();
            gone.extend(held.item_list.iter().filter(|one| one.parent_id.as_deref() == Some(parent.as_str())).map(|one| one.id.clone()));
            at += 1;
        }
        held.item_list.retain(|one| !gone.contains(&one.id));
        self.write(&mut held)?;
        Ok(gone.len())
    }

    // ---- recent ----

    pub fn recent_list(&self) -> Value {
        json!({ "itemList": self.recent.lock().unwrap().item_list })
    }

    /// something was done with what a query found: it is the newest recent one
    pub fn recent_touch(&self, param: &Value, max: usize) -> Result<Recent> {
        let query: Query = serde_json::from_value(param["query"].clone()).map_err(|error| invalid(format!("the query cannot be read: {error}")))?;
        let key = query_key(&query);
        let mut held = self.recent.lock().unwrap();
        let count = held.item_list.iter().find(|one| one.key == key).map_or(0, |one| one.count);
        held.item_list.retain(|one| one.key != key);
        let item = Recent { key, query, time: time_now(), count: count + 1 };
        held.item_list.insert(0, item.clone());
        held.item_list.truncate(max.max(1));
        held.format_version = 1;
        json_write(&self.recent_file, &*held)?;
        Ok(item)
    }

    pub fn recent_remove(&self, param: &Value) -> Result<()> {
        let key = param["key"].as_str().unwrap_or("");
        let mut held = self.recent.lock().unwrap();
        held.item_list.retain(|one| one.key != key);
        json_write(&self.recent_file, &*held)
    }

    pub fn recent_clear(&self) -> Result<()> {
        let mut held = self.recent.lock().unwrap();
        held.item_list.clear();
        json_write(&self.recent_file, &*held)
    }

    pub fn recent_trim(&self, max: usize) -> Result<()> {
        let mut held = self.recent.lock().unwrap();
        if held.item_list.len() > max {
            held.item_list.truncate(max);
            json_write(&self.recent_file, &*held)?;
        }
        Ok(())
    }
}

/// the name a bookmark has when none is typed: the words of its query
pub fn name_default(query: &Query) -> String {
    let text = query.text.trim();
    if !text.is_empty() {
        return text.chars().take(60).collect();
    }
    if query.expr.is_some() { "Conditions".into() } else { "Everything".into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (BookmarkStore, PathBuf) {
        let dir = std::env::temp_dir().join(format!("fsch-bookmark-{}-{}", std::process::id(), id_new()));
        (BookmarkStore::open(&dir).unwrap(), dir)
    }

    #[test]
    fn versions_are_kept() {
        let (store, dir) = store();
        let folder = store.folder_add(&json!({ "name": "Work" })).unwrap();
        let item = store.add(&json!({ "query": { "text": "pdf" }, "parentId": folder.id, "rank": "i" })).unwrap();
        assert_eq!(item.name, "pdf");
        let item = store.update(&json!({ "id": item.id, "query": { "text": "pdf report" } })).unwrap();
        assert_eq!(item.version_list.len(), 2);
        let item = store.update(&json!({ "id": item.id, "query": { "text": " pdf report " }, "name": "Reports" })).unwrap();
        assert_eq!(item.version_list.len(), 2, "the same query makes no version");
        assert_eq!(item.name, "Reports");
        let item = store.version_restore(&json!({ "id": item.id, "version": 1 })).unwrap();
        assert_eq!(item.version_list.len(), 3);
        assert_eq!(item.version_list[2].query.text, "pdf");
        assert_eq!(item.version_list[2].restored_from, Some(1));
        // read back
        let again = BookmarkStore::open(&dir).unwrap();
        assert_eq!(again.list()["itemList"].as_array().unwrap().len(), 2);
        assert!(again.move_to(&json!({ "id": folder.id, "parentId": folder.id })).is_err());
        assert!(again.move_to(&json!({ "id": item.id, "parentId": null, "rank": "a0" })).is_err(), "a rank never ends in 0");
        again.move_to(&json!({ "id": item.id, "parentId": null, "rank": "a" })).unwrap();
        assert_eq!(again.remove(&json!({ "id": folder.id })).unwrap(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn recent_newest_first_once() {
        let (store, dir) = store();
        store.recent_touch(&json!({ "query": { "text": "a" } }), 2).unwrap();
        store.recent_touch(&json!({ "query": { "text": "b" } }), 2).unwrap();
        let again = store.recent_touch(&json!({ "query": { "text": "a " } }), 2).unwrap();
        assert_eq!(query_key(&serde_json::from_value(json!({ "text": "docs\\a" })).unwrap()), query_key(&serde_json::from_value(json!({ "text": "docs/a" })).unwrap()));
        assert_eq!(again.count, 2);
        store.recent_touch(&json!({ "query": { "text": "c" } }), 2).unwrap();
        let list = store.recent_list();
        let text: Vec<&str> = list["itemList"].as_array().unwrap().iter().map(|one| one["query"]["text"].as_str().unwrap()).collect();
        assert_eq!(text, vec!["c", "a "]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
