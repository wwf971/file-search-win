//! The drives of the machine (doc/fsch_core.md#locations): what can be added as a location, whether a
//! path lies on a network drive (walked by more threads: each folder read waits on the network), and
//! whether it lies on a local NTFS volume (whose file table can be read whole).
//!
//! A mapped drive is kept as its letter: `Z:\` is shown, opened and copied as `Z:\`, its server
//! (`\\192.168.1.5\share`) only said beside it, so a person recognises it.

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub enum DriveKind {
    Fixed,
    Network,
    Removable,
    Other,
}

impl DriveKind {
    pub fn word(&self) -> &'static str {
        match self {
            DriveKind::Fixed => "fixed",
            DriveKind::Network => "network",
            DriveKind::Removable => "removable",
            DriveKind::Other => "other",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Drive {
    /// `C:\`, or a folder elsewhere (`/`, the home folder)
    pub path: String,
    pub kind: DriveKind,
    pub label: String,
    /// the file system (NTFS, exFAT, …), when the system says it
    pub file_system: String,
    /// a mapped drive's server and share (`\\192.168.1.5\media`)
    pub remote: String,
}

impl Drive {
    pub fn view(&self) -> Value {
        json!({ "path": self.path, "kind": self.kind.word(), "label": self.label, "fileSystem": self.file_system, "remote": self.remote })
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    use windows::core::PCWSTR;

    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;
    const DRIVE_REMOTE: u32 = 4;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn kind_of(root: &str) -> DriveKind {
        let root_wide = wide(root);
        match unsafe { GetDriveTypeW(PCWSTR(root_wide.as_ptr())) } {
            DRIVE_FIXED => DriveKind::Fixed,
            DRIVE_REMOTE => DriveKind::Network,
            DRIVE_REMOVABLE => DriveKind::Removable,
            _ => DriveKind::Other,
        }
    }

    pub fn volume_of(root: &str) -> (String, String) {
        let root_wide = wide(root);
        let mut label = [0u16; 261];
        let mut file_system = [0u16; 261];
        let done = unsafe { GetVolumeInformationW(PCWSTR(root_wide.as_ptr()), Some(&mut label), None, None, None, Some(&mut file_system)) };
        if done.is_err() {
            return (String::new(), String::new());
        }
        let text = |buffer: &[u16]| String::from_utf16_lossy(&buffer[..buffer.iter().position(|&one| one == 0).unwrap_or(buffer.len())]);
        (text(&label), text(&file_system))
    }

    pub fn remote_of(letter: &str) -> String {
        let letter_wide = wide(letter);
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let done = unsafe { WNetGetConnectionW(PCWSTR(letter_wide.as_ptr()), Some(windows::core::PWSTR(buffer.as_mut_ptr())), &mut len) };
        if done.0 != 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buffer[..buffer.iter().position(|&one| one == 0).unwrap_or(0)])
    }

    /// the network drives the person mapped and Windows remembers (`HKCU\Network`): its letter (`Z:`),
    /// its share, the user it was mapped as. A drive is remembered before it is connected again, and a
    /// process of another logon (one run as administrator) sees it only so
    pub fn remembered_list() -> Vec<(String, String, String)> {
        use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW};
        let mut out = Vec::new();
        unsafe {
            let mut key = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, windows::core::w!("Network"), None, KEY_READ, &mut key).0 != 0 {
                return out;
            }
            let value_of = |sub: &[u16], name: windows::core::PCWSTR| -> String {
                let mut buffer = [0u16; 1024];
                let mut len = (buffer.len() * 2) as u32;
                let done = RegGetValueW(key, PCWSTR(sub.as_ptr()), name, RRF_RT_REG_SZ, None, Some(buffer.as_mut_ptr() as *mut core::ffi::c_void), Some(&mut len));
                if done.0 != 0 {
                    return String::new();
                }
                String::from_utf16_lossy(&buffer[..buffer.iter().position(|&one| one == 0).unwrap_or(0)])
            };
            for at in 0..64u32 {
                let mut name = [0u16; 64];
                let mut len = name.len() as u32;
                if RegEnumKeyExW(key, at, Some(windows::core::PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None).0 != 0 {
                    break;
                }
                let letter = String::from_utf16_lossy(&name[..len as usize]);
                let sub: Vec<u16> = name[..len as usize].iter().copied().chain(std::iter::once(0)).collect();
                let remote = value_of(&sub, windows::core::w!("RemotePath"));
                if letter.len() == 1 && !remote.is_empty() {
                    out.push((format!("{}:", letter.to_ascii_uppercase()), remote, value_of(&sub, windows::core::w!("UserName"))));
                }
            }
            let _ = RegCloseKey(key);
        }
        out
    }

    /// a share connected in this process's logon, to a letter or to none, as the user it was mapped as
    /// (the password Windows keeps for them): not remembered anew, nothing of the person's mapping changed
    pub fn connect(letter: Option<&str>, remote: &str, user: &str) -> Result<(), String> {
        use windows::Win32::NetworkManagement::WNet::{NET_CONNECT_FLAGS, NETRESOURCEW, RESOURCETYPE_DISK, WNetAddConnection2W};
        let mut local: Vec<u16> = letter.unwrap_or("").encode_utf16().chain(std::iter::once(0)).collect();
        let mut remote_wide: Vec<u16> = remote.encode_utf16().chain(std::iter::once(0)).collect();
        let user_wide = wide(user);
        let resource = NETRESOURCEW {
            dwType: RESOURCETYPE_DISK,
            lpLocalName: if letter.is_some() { windows::core::PWSTR(local.as_mut_ptr()) } else { windows::core::PWSTR::null() },
            lpRemoteName: windows::core::PWSTR(remote_wide.as_mut_ptr()),
            ..Default::default()
        };
        let done = unsafe {
            WNetAddConnection2W(&resource, PCWSTR::null(), if user.is_empty() { PCWSTR::null() } else { PCWSTR(user_wide.as_ptr()) }, NET_CONNECT_FLAGS(0))
        };
        match done.0 {
            0 => Ok(()),
            // connected already (to this letter, or the share to another)
            85 | 1219 => Ok(()),
            code => Err(format!("{} (error {code})", std::io::Error::from_raw_os_error(code as i32))),
        }
    }

    /// a drive mapped and remembered connected again, as Explorer does when it is opened
    /// (`WNetRestoreSingleConnectionW` of mpr.dll, which the import libraries do not hold: found at run time)
    pub fn restore(letter: &str) -> Result<(), String> {
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        type Restore = unsafe extern "system" fn(windows::Win32::Foundation::HWND, PCWSTR, windows::core::BOOL) -> u32;
        let letter_wide = wide(letter);
        unsafe {
            let library = LoadLibraryW(windows::core::w!("mpr.dll")).map_err(|error| error.to_string())?;
            let found = GetProcAddress(library, windows::core::s!("WNetRestoreSingleConnectionW")).ok_or("mpr.dll has no WNetRestoreSingleConnectionW")?;
            let restore: Restore = std::mem::transmute(found);
            let done = restore(windows::Win32::Foundation::HWND::default(), PCWSTR(letter_wide.as_ptr()), windows::core::BOOL(0));
            if done == 0 { Ok(()) } else { Err(format!("{} (error {done})", std::io::Error::from_raw_os_error(done as i32))) }
        }
    }

    pub fn list() -> Vec<Drive> {
        let mask = unsafe { GetLogicalDrives() };
        let mut out = Vec::new();
        for bit in 0..26u32 {
            if mask & (1 << bit) == 0 {
                continue;
            }
            let letter = format!("{}:", (b'A' + bit as u8) as char);
            let root = format!("{letter}\\");
            let kind = kind_of(&root);
            let remote = if kind == DriveKind::Network { remote_of(&letter) } else { String::new() };
            // a network drive is not asked for its volume: a server not answering would hold the list
            let (label, file_system) = if kind == DriveKind::Network { (String::new(), String::new()) } else { volume_of(&root) };
            out.push(Drive { path: root, kind, label, file_system, remote });
        }
        // the network drives remembered and not connected here: listed too, connected when taken
        for (letter, remote, _) in remembered_list() {
            let root = format!("{letter}\\");
            if !out.iter().any(|one| one.path.eq_ignore_ascii_case(&root)) {
                out.push(Drive { path: root, kind: DriveKind::Network, label: String::new(), file_system: String::new(), remote });
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }
}

/// a path on a network made reachable before it is read: a drive the person mapped and Windows
/// remembers, not connected in this process's logon (not reconnected yet, or this process runs as an
/// administrator, whose logon sees no drive the person mapped), is connected to the same share; a
/// share (`\\server\share`) that refuses is connected once with the password Windows keeps. Nothing
/// of the person's own mapping changes
pub fn reachable_make(path: &str) -> crate::error::Result<()> {
    #[cfg(windows)]
    {
        let Some(root) = drive_root_of(path) else { return Ok(()) };
        if root.starts_with("\\\\") {
            if std::fs::metadata(&root).is_ok() {
                return Ok(());
            }
            return win::connect(None, root.trim_end_matches('\\'), "").map_err(|why| crate::error::external(format!("{} cannot be reached: {why}", root.trim_end_matches('\\'))));
        }
        const DRIVE_NO_ROOT_DIR: u32 = 1;
        const DRIVE_REMOTE: u32 = 4;
        let root_wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        let kind = unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(windows::core::PCWSTR(root_wide.as_ptr())) };
        let letter = &root[..2];
        if kind == DRIVE_REMOTE {
            // mapped, and not connected again since the person logged on (Explorer shows it crossed)
            if std::fs::metadata(&root).is_ok() {
                return Ok(());
            }
            return win::restore(letter).map_err(|why| crate::error::external(format!("{root} is the network drive {}, which could not be connected: {why}", win::remote_of(letter))));
        }
        if kind != DRIVE_NO_ROOT_DIR {
            return Ok(());
        }
        let Some((_, remote, user)) = win::remembered_list().into_iter().find(|(one, _, _)| one.eq_ignore_ascii_case(letter)) else { return Ok(()) };
        // as Windows remembers it (its user, the password kept for them), else to the same share anew
        if win::restore(letter).is_ok() && std::fs::metadata(&root).is_ok() {
            return Ok(());
        }
        win::connect(Some(letter), &remote, &user).map_err(|why| crate::error::external(format!("{root} is the network drive {remote}, which could not be connected: {why}")))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(())
    }
}

/// the drive part of a path: `Z:\` of `Z:\media`, `\\server\share\` of a network path
pub fn drive_root_of(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return Some(format!("{}:\\", (bytes[0] as char).to_ascii_uppercase()));
    }
    if let Some(rest) = path.strip_prefix("\\\\") {
        let mut part = rest.split('\\').filter(|one| !one.is_empty());
        let server = part.next()?;
        let share = part.next()?;
        return Some(format!("\\\\{server}\\{share}\\"));
    }
    None
}

/// the drives a location can be made of: fixed, network and removable drives (Windows); elsewhere the
/// root of the file system and the home folder
pub fn drive_list() -> Vec<Drive> {
    #[cfg(windows)]
    {
        win::list()
    }
    #[cfg(not(windows))]
    {
        let mut out = vec![Drive { path: "/".into(), kind: DriveKind::Fixed, label: String::new(), file_system: String::new(), remote: String::new() }];
        if let Some(home) = dirs_home() {
            out.push(Drive { path: home, kind: DriveKind::Fixed, label: String::new(), file_system: String::new(), remote: String::new() });
        }
        out
    }
}

#[cfg(not(windows))]
fn dirs_home() -> Option<String> {
    std::env::var("HOME").ok().filter(|home| !home.is_empty())
}

/// whether a path lies on a network drive (a mapped letter or `\\server\share`)
pub fn is_remote(path: &str) -> bool {
    if path.starts_with("\\\\") || path.starts_with("//") {
        return true;
    }
    #[cfg(windows)]
    {
        drive_root_of(path).is_some_and(|root| win::kind_of(&root) == DriveKind::Network || win::remembered_list().iter().any(|(one, _, _)| one.eq_ignore_ascii_case(&root[..2])))
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// the letter (`C:`) of a path on a local NTFS volume, whose file table can be read
pub fn ntfs_volume_of(path: &str) -> Option<String> {
    #[cfg(windows)]
    {
        let root = drive_root_of(path)?;
        if root.starts_with("\\\\") || win::kind_of(&root) != DriveKind::Fixed {
            return None;
        }
        let (_, file_system) = win::volume_of(&root);
        (file_system.eq_ignore_ascii_case("NTFS")).then(|| root[..2].to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// a mapped drive's server, said beside its letter (`\\192.168.1.5\media`); empty for any other path
pub fn remote_of(path: &str) -> String {
    #[cfg(windows)]
    {
        match drive_root_of(path) {
            Some(root) if !root.starts_with("\\\\") && win::kind_of(&root) == DriveKind::Network => win::remote_of(&root[..2]),
            Some(root) if !root.starts_with("\\\\") => win::remembered_list().into_iter().find(|(one, _, _)| one.eq_ignore_ascii_case(&root[..2])).map(|(_, remote, _)| remote).unwrap_or_default(),
            _ => String::new(),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roots() {
        assert_eq!(drive_root_of("z:\\media\\a").as_deref(), Some("Z:\\"));
        assert_eq!(drive_root_of("\\\\192.168.1.5\\media\\a").as_deref(), Some("\\\\192.168.1.5\\media\\"));
        assert_eq!(drive_root_of("/Users"), None);
        assert!(is_remote("\\\\nas\\share"));
    }
}
