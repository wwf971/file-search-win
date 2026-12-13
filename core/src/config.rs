//! The settings (doc/fsch_core.md#settings): each a declared key with its kind and default, kept in
//! `config.json` of the workspace (only what differs from its default). The page draws the settings
//! from these declarations.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Map, Value, json};

use crate::error::{Result, invalid};
use crate::util::{json_read, json_write};

pub struct Decl {
    pub key: &'static str,
    /// bool | int | choice
    pub kind: &'static str,
    pub default: fn() -> Value,
    pub choice_list: &'static [&'static str],
    pub min: i64,
    pub max: i64,
}

pub const DECL_LIST: &[Decl] = &[
    Decl { key: "app.language", kind: "choice", default: || json!("auto"), choice_list: &["auto", "en", "zh", "ja"], min: 0, max: 0 },
    Decl { key: "recent.max", kind: "int", default: || json!(20), choice_list: &[], min: 1, max: 200 },
    Decl { key: "search.isLive", kind: "bool", default: || json!(true), choice_list: &[], min: 0, max: 0 },
    Decl { key: "index.scanOnStart", kind: "bool", default: || json!(true), choice_list: &[], min: 0, max: 0 },
    Decl { key: "index.ntfsFast", kind: "bool", default: || json!(false), choice_list: &[], min: 0, max: 0 },
    Decl { key: "result.isFolderFirst", kind: "bool", default: || json!(false), choice_list: &[], min: 0, max: 0 },
    // other programs (the command line, AI agents): searching through the local api, and changing too
    Decl { key: "api.isOn", kind: "bool", default: || json!(true), choice_list: &[], min: 0, max: 0 },
    Decl { key: "api.isWriteAllowed", kind: "bool", default: || json!(false), choice_list: &[], min: 0, max: 0 },
];

pub struct Config {
    file: PathBuf,
    held: Mutex<Map<String, Value>>,
}

impl Config {
    pub fn open(workspace: &Path) -> Result<Config> {
        let file = workspace.join("config.json");
        let held: Map<String, Value> = json_read(&file)?.unwrap_or_default();
        Ok(Config { file, held: Mutex::new(held) })
    }

    pub fn get(&self, key: &str) -> Value {
        if let Some(value) = self.held.lock().unwrap().get(key) {
            return value.clone();
        }
        DECL_LIST.iter().find(|one| one.key == key).map(|one| (one.default)()).unwrap_or(Value::Null)
    }

    pub fn view(&self) -> Value {
        let mut value_by_key = Map::new();
        for decl in DECL_LIST {
            value_by_key.insert(decl.key.to_string(), self.get(decl.key));
        }
        let decl_list: Vec<Value> = DECL_LIST
            .iter()
            .map(|decl| json!({ "key": decl.key, "kind": decl.kind, "default": (decl.default)(), "choiceList": decl.choice_list, "min": decl.min, "max": decl.max }))
            .collect();
        json!({ "valueByKey": value_by_key, "declList": decl_list })
    }

    pub fn set(&self, key: &str, value: &Value) -> Result<()> {
        let decl = DECL_LIST.iter().find(|one| one.key == key).ok_or_else(|| invalid(format!("there is no setting {key}")))?;
        let is_valid = match decl.kind {
            "bool" => value.is_boolean(),
            "int" => value.as_i64().is_some_and(|number| number >= decl.min && number <= decl.max),
            _ => value.as_str().is_some_and(|text| decl.choice_list.contains(&text)),
        };
        if !is_valid {
            return Err(invalid(format!("{value} is no value of {key}")));
        }
        let mut held = self.held.lock().unwrap();
        if *value == (decl.default)() {
            held.remove(key);
        } else {
            held.insert(key.to_string(), value.clone());
        }
        json_write(&self.file, &*held)
    }
}
