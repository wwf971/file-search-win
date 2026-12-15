//! What the window asks of the system for the files a search found (doc/fsch_impl_window.md#files):
//! opened by the program the system opens them with, shown selected in their folder, put on the
//! clipboard as files (copied or cut, as the file manager does it, so it pastes them), their paths
//! put there as text, dragged out to another program, and drawn with the icons the file manager
//! shows for them (common-system's `file_icon_list`).
//!
//! Every path is the one the index shows (`Z:\media\a.jpg`, the drive as the person added it): the
//! system is handed that path, never the server a drive is mapped to, so the file manager opens on
//! `Z:\media` as well.

#[cfg(windows)]
mod win {
    use std::collections::BTreeMap;
    use std::path::Path;

    use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, POINT};
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
    use windows::Win32::System::Memory::{GHND, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, IDropSource};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{DROPFILES, ILCreateFromPathW, ILFindLastID, ILFree, SHCreateDataObject, SHDoDragDrop, SHOpenFolderAndSelectItems, ShellExecuteW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{BOOL, PCWSTR, w};

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// an item list of a path, freed when dropped
    struct Pidl(*mut ITEMIDLIST);
    impl Drop for Pidl {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { ILFree(Some(self.0)) };
            }
        }
    }

    fn pidl_of(path: &str) -> Result<Pidl, String> {
        let path_wide = wide(path);
        let pidl = unsafe { ILCreateFromPathW(PCWSTR(path_wide.as_ptr())) };
        if pidl.is_null() { Err(format!("{path} is not found")) } else { Ok(Pidl(pidl)) }
    }

    pub fn open(path: &str) -> Result<(), String> {
        let path_wide = wide(path);
        let done = unsafe { ShellExecuteW(None, w!("open"), PCWSTR(path_wide.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
        // a value above 32 is a success (the way ShellExecute says it)
        if done.0 as usize > 32 { Ok(()) } else { Err(format!("{path} could not be opened (the system answered {})", done.0 as usize)) }
    }

    /// the file manager opened on each folder, its files selected there
    pub fn reveal(path_list: &[String]) -> Result<(), String> {
        let mut by_folder: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for path in path_list {
            let parent = Path::new(path).parent().map(|one| one.to_string_lossy().to_string()).unwrap_or_default();
            by_folder.entry(parent).or_default().push(path.clone());
        }
        for (folder, item_list) in by_folder {
            let folder_pidl = pidl_of(&folder)?;
            let item_pidl_list: Vec<Pidl> = item_list.iter().filter_map(|path| pidl_of(path).ok()).collect();
            let child_list: Vec<*const ITEMIDLIST> = item_pidl_list.iter().map(|one| unsafe { ILFindLastID(one.0) as *const ITEMIDLIST }).collect();
            unsafe { SHOpenFolderAndSelectItems(folder_pidl.0, Some(&child_list), 0) }.map_err(|error| format!("{folder} could not be shown: {error}"))?;
        }
        Ok(())
    }

    fn global_of(bytes: &[u8]) -> Result<HGLOBAL, String> {
        unsafe {
            let memory = GlobalAlloc(GHND, bytes.len()).map_err(|error| format!("no memory for the clipboard: {error}"))?;
            let at = GlobalLock(memory) as *mut u8;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
            let _ = GlobalUnlock(memory);
            Ok(memory)
        }
    }

    /// what is put on the clipboard at once, each in its format
    fn clipboard_put(hwnd: HWND, part_list: &[(u32, Vec<u8>)]) -> Result<(), String> {
        unsafe {
            // another program may hold it a moment
            let mut opened = OpenClipboard(Some(hwnd));
            for _ in 0..10 {
                if opened.is_ok() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
                opened = OpenClipboard(Some(hwnd));
            }
            opened.map_err(|error| format!("the clipboard is held by another program: {error}"))?;
            let said = (|| {
                EmptyClipboard().map_err(|error| error.to_string())?;
                for (format, bytes) in part_list {
                    let memory = global_of(bytes)?;
                    SetClipboardData(*format, Some(HANDLE(memory.0))).map_err(|error| error.to_string())?;
                }
                Ok(())
            })();
            let _ = CloseClipboard();
            said
        }
    }

    /// files on the clipboard as the file manager puts them: pasted there (or in any program taking
    /// files), copied, or moved when cut
    pub fn files_copy(hwnd: HWND, path_list: &[String], is_cut: bool) -> Result<(), String> {
        let head = DROPFILES { pFiles: std::mem::size_of::<DROPFILES>() as u32, pt: POINT { x: 0, y: 0 }, fNC: BOOL(0), fWide: BOOL(1) };
        let mut bytes: Vec<u8> = unsafe { std::slice::from_raw_parts(&head as *const DROPFILES as *const u8, std::mem::size_of::<DROPFILES>()) }.to_vec();
        for path in path_list {
            for unit in path.encode_utf16().chain(std::iter::once(0)) {
                bytes.extend_from_slice(&unit.to_le_bytes());
            }
        }
        bytes.extend_from_slice(&[0, 0]);
        let effect_format = unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) };
        let effect: u32 = if is_cut { DROPEFFECT_MOVE.0 } else { DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0 };
        clipboard_put(hwnd, &[(CF_HDROP.0 as u32, bytes), (effect_format, effect.to_le_bytes().to_vec())])
    }

    pub fn text_copy(hwnd: HWND, text: &str) -> Result<(), String> {
        let bytes: Vec<u8> = text.encode_utf16().chain(std::iter::once(0)).flat_map(|unit| unit.to_le_bytes()).collect();
        clipboard_put(hwnd, &[(CF_UNICODETEXT.0 as u32, bytes)])
    }

    /// files dragged out of the window, as from the file manager: the data the shell itself makes of
    /// them (every format a program dropped on asks for), its drag image; the pointer's button is down
    /// when this is asked. Answers what the program they were dropped on did: copy | move | link | none
    pub fn drag_out(hwnd: HWND, path_list: &[String]) -> Result<String, String> {
        let pidl_list: Vec<Pidl> = path_list.iter().filter_map(|path| pidl_of(path).ok()).collect();
        if pidl_list.is_empty() {
            return Err("none of them is found".into());
        }
        let absolute: Vec<*const ITEMIDLIST> = pidl_list.iter().map(|one| one.0 as *const ITEMIDLIST).collect();
        unsafe {
            let data: IDataObject = SHCreateDataObject(None, Some(&absolute), None::<&IDataObject>).map_err(|error| format!("the files could not be dragged: {error}"))?;
            let effect = SHDoDragDrop(Some(hwnd), &data, None::<&IDropSource>, DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0)).map_err(|error| format!("the drag failed: {error}"))?;
            Ok(if effect.0 & DROPEFFECT_MOVE.0 != 0 {
                "move"
            } else if effect.0 & DROPEFFECT_COPY.0 != 0 {
                "copy"
            } else if effect.0 & DROPEFFECT_LINK.0 != 0 {
                "link"
            } else {
                "none"
            }
            .into())
        }
    }
}

use serde_json::{Value, json};
use tauri::AppHandle;

fn path_list_of(param: &Value) -> Vec<String> {
    param["pathList"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

/// a call of the system run on the window's own thread (the clipboard and a drag want it), its answer awaited
#[cfg(windows)]
async fn on_main<T: Send + 'static>(app: &AppHandle, work: impl FnOnce(&AppHandle) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    let (send, take) = std::sync::mpsc::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let _ = send.send(work(&handle));
    })
    .map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || take.recv().map_err(|error| error.to_string())?).await.map_err(|error| error.to_string())?
}

#[cfg(windows)]
fn hwnd_of(app: &AppHandle) -> Result<windows::Win32::Foundation::HWND, String> {
    use tauri::Manager;
    let window = app.get_webview_window(crate::MAIN).ok_or("the window is gone")?;
    let hwnd = window.hwnd().map_err(|error| error.to_string())?;
    Ok(windows::Win32::Foundation::HWND(hwnd.0 as _))
}

/// the apis `shell/*`: what the window does with files (the core knows no window)
pub async fn call(app: &AppHandle, name: &str, param: &Value) -> Result<Value, String> {
    let path_list = path_list_of(param);
    match name {
        "shell/open" => {
            for path in &path_list {
                #[cfg(windows)]
                win::open(path)?;
                #[cfg(not(windows))]
                {
                    use tauri_plugin_opener::OpenerExt;
                    app.opener().open_path(path, None::<&str>).map_err(|error| error.to_string())?;
                }
            }
            Ok(json!({}))
        }
        "shell/reveal" => {
            #[cfg(windows)]
            {
                let list = path_list.clone();
                on_main(app, move |_| win::reveal(&list)).await?;
            }
            #[cfg(not(windows))]
            {
                use tauri_plugin_opener::OpenerExt;
                for path in &path_list {
                    app.opener().reveal_item_in_dir(path).map_err(|error| error.to_string())?;
                }
            }
            Ok(json!({}))
        }
        "shell/copyFiles" => {
            let is_cut = param["isCut"].as_bool().unwrap_or(false);
            #[cfg(windows)]
            {
                let list = path_list.clone();
                on_main(app, move |app| win::files_copy(hwnd_of(app)?, &list, is_cut)).await?;
                Ok(json!({ "isFiles": true }))
            }
            #[cfg(not(windows))]
            {
                // elsewhere the paths, as text
                let _ = (app, is_cut);
                Ok(json!({ "isFiles": false, "text": path_list.join("\n") }))
            }
        }
        "shell/copyText" => {
            let text = param["text"].as_str().unwrap_or("").to_string();
            #[cfg(windows)]
            {
                on_main(app, move |app| win::text_copy(hwnd_of(app)?, &text)).await?;
                Ok(json!({ "isCopied": true }))
            }
            #[cfg(not(windows))]
            {
                let _ = text;
                Ok(json!({ "isCopied": false }))
            }
        }
        // the icons of the file manager (doc/fsch_impl_window.md#icons): by type (nothing read), or each
        // file's own (a program, a shortcut, a folder); the pictures the page has not got yet, as PNGs
        "shell/icons" => {
            #[cfg(windows)]
            {
                use base64::Engine;
                let is_by_type = param["isByType"].as_bool().unwrap_or(false);
                let ask_list: Vec<common_system::FileIconAsk> = param["itemList"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|item| common_system::FileIconAsk { path: item["path"].as_str().unwrap_or("").to_string(), is_dir: item["isDir"].as_bool().unwrap_or(false) })
                    .collect();
                let known: std::collections::HashSet<String> = param["keyKnownList"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
                let (icon_list, image_by_key) = tauri::async_runtime::spawn_blocking(move || {
                    let icon_list = common_system::file_icon_list(&ask_list, is_by_type);
                    let mut image_by_key = serde_json::Map::new();
                    for icon in icon_list.iter().flatten() {
                        if known.contains(&icon.key) || image_by_key.contains_key(&icon.key) {
                            continue;
                        }
                        if let Some(png) = common_system::file_icon_png(&icon.key) {
                            image_by_key.insert(icon.key.clone(), json!(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png))));
                        }
                    }
                    (icon_list, image_by_key)
                })
                .await
                .map_err(|error| error.to_string())?;
                let icon_list: Vec<Value> = icon_list.iter().map(|icon| icon.as_ref().map(|icon| json!({ "key": icon.key, "isOwn": icon.is_own })).unwrap_or(Value::Null)).collect();
                Ok(json!({ "isSupported": true, "iconList": icon_list, "imageByKey": image_by_key }))
            }
            #[cfg(not(windows))]
            {
                // the page keeps its own marks
                Ok(json!({ "isSupported": false }))
            }
        }
        "shell/dragOut" => {
            #[cfg(windows)]
            {
                let list = path_list.clone();
                let effect = on_main(app, move |app| win::drag_out(hwnd_of(app)?, &list)).await?;
                Ok(json!({ "effect": effect }))
            }
            #[cfg(not(windows))]
            {
                Ok(json!({ "effect": "none" }))
            }
        }
        _ => Err(format!("there is no api {name}")),
    }
}
