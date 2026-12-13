//! Small things every part of the core uses: ids, times with their zone, json files written whole.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{DateTime, FixedOffset, Local};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::{Result, external};

/// a new id: 0-9 a-z, random, meaning nothing (ai-skills id-format.md)
pub fn id_new() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u64(COUNT.fetch_add(1, Ordering::Relaxed));
    hasher.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|one| one.as_nanos()).unwrap_or(0));
    let mut value = hasher.finish();
    let digit = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = String::with_capacity(12);
    for _ in 0..12 {
        out.push(digit[(value % 36) as usize] as char);
        value /= 36;
    }
    out
}

/// a time as kept: `20261213_14050512+09` (ai-skills time-format.md), in the machine's zone
pub fn time_text(time: &DateTime<FixedOffset>) -> String {
    let offset = time.offset().local_minus_utc();
    let hour = offset / 3600;
    let centi = time.timestamp_subsec_millis() / 10;
    format!("{}{centi:02}{}{:02}", time.format("%Y%m%d_%H%M%S"), if offset < 0 { '-' } else { '+' }, hour.abs())
}

pub fn time_now() -> String {
    time_text(&Local::now().fixed_offset())
}

pub fn ms_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|one| one.as_millis() as i64).unwrap_or(0)
}

/// ms since 1970 of a time the system gave
pub fn ms_of(time: std::time::SystemTime) -> i64 {
    match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(span) => span.as_millis() as i64,
        Err(before) => -(before.duration().as_millis() as i64),
    }
}

/// a path as a person types it (`~`, `%NAME%`, `$NAME`): an absolute path
pub fn path_expand(said: &str) -> Result<std::path::PathBuf> {
    common_data_folder::path_expand(said)
}

/// where the data folder is, as `data-location.yaml` of the default folder says (else the default)
pub fn location_read(default_dir: &Path) -> std::path::PathBuf {
    common_data_folder::location_read(default_dir).0
}

/// a json file read, or `None` when it is not there
pub fn json_read<T: DeserializeOwned>(file: &Path) -> Result<Option<T>> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(external(format!("{} could not be read: {error}", file.display()))),
    };
    serde_json::from_str(&text).map(Some).map_err(|error| external(format!("{} could not be read: {error}", file.display())))
}

/// a json file written whole: to a file beside it, then put in its place
pub fn json_write<T: Serialize>(file: &Path, value: &T) -> Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|error| external(format!("{} could not be written: {error}", file.display())))?;
    let temp = file.with_extension("json.tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, file)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn time_has_its_zone() {
        let zone = FixedOffset::east_opt(9 * 3600).unwrap();
        let time = zone.with_ymd_and_hms(2026, 5, 20, 23, 25, 5).unwrap() + chrono::Duration::milliseconds(300);
        assert_eq!(time_text(&time), "20260520_23250530+09");
    }

    #[test]
    fn ids_differ() {
        let one = id_new();
        assert_eq!(one.len(), 12);
        assert_ne!(one, id_new());
    }
}
