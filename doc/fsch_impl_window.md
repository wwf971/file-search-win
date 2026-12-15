<!-- The window of File Search: its command, what it does with files, its start and its end. Parent: fsch_impl.md -->

# The window

One Tauri window (`app/src-tauri/src/main.rs`) over the core: the page calls every api by one command, `api_call` (a search runs on a blocking thread, never the window's). A second start shows the first window (single instance, unless `FSCH_DATA_DIR` gives a copy its own data); `--quit` asks a running copy to end (a delivery); `--ntfs-helper` is the helper (`fsch_impl_ntfs.md`). What the locations hold is saved when the window ends.

`dragDropEnabled` is off: WebView2 then lets the page drag and drop by itself (the chips of the bookmark bar).

**A press on the window's frame** (its title bar, the buttons on it, its edges) never reaches the page; the window follows it (`common-system`'s `window_frame_press_follow`, a subclass of the window on Windows) and tells the page (the event `window-frame-press`), which closes the menu open (`menuAllClose` of the kit), as a press in the page does. Leaving the window (another program taken) closes it as well.

<a id="files"></a>

## Files

`shell.rs`, the apis `shell/*`. **Every path handed to the system is the one the index shows**: a location added as `Z:\media` gives `Z:\media\…`, so the file manager opens on `Z:\…` as well.

| api | Windows | elsewhere |
| --- | --- | --- |
| `shell/open` | `ShellExecuteW` open: a file with its program, a folder in the file manager | the opener plugin |
| `shell/reveal` | `SHOpenFolderAndSelectItems`: each folder opened in the file manager, its files selected there | the opener's reveal |
| `shell/copyFiles` | the clipboard as the file manager fills it: `CF_HDROP` (the paths) and `Preferred DropEffect` (copy, or move when cut): pasted in the file manager or any program taking files | the paths, as text (the page copies them) |
| `shell/copyText` | `CF_UNICODETEXT` | the page's clipboard |
| `shell/icons` | the icons the file manager shows ([below](#icons)) | none: the page draws its own marks |
| `shell/dragOut` | the shell's own data object of the files (`SHCreateDataObject` of their item lists: every format a program dropped on asks for) dragged by `SHDoDragDrop` (its own drag image and source), while the pointer's button is down | nothing |

The clipboard and the drag run on the window's thread (`run_on_main_thread`), where OLE is ready; the drag's loop holds that thread until the files are let go. The page starts a drag when a selected row is pressed and moved five pixels (`VirtualTable` `onDragOut`).

<a id="icons"></a>

## Icons

**A row shows the icon the file manager shows for it**, never one of the app's: rust-common's `common-system` (`file_icon_list`, `file_icon_png`: `SHGetFileInfoW` and the system's list of small icons, at the scaling of the screen). Two kinds of ask, each on a thread of its own so a slow drive never holds the first back:

- **by type** (`isByType`): nothing read, a name alone (a folder, a file of its extension). The page asks one row of each type it meets, once (`store.js` `iconsNeed`, `icon.keyByType`);
- **by path**: the file's own icon, for the types whose files each have one (the registry says so: `DefaultIcon` `%1` or an icon handler; a program, an icon file, a shortcut, drawn with its arrow when the type `IsShortcut`) and for every folder (one given an icon of its own, a drive). Until it comes, the row shows its type's; a file that cannot be read (gone, a drive away) keeps its type's (`icon.keyByPath`).

Each icon is a key (the same picture, the same key); the window sends the pictures the page has not got yet (`keyKnownList`) as PNGs in data URLs, which the page keeps for as long as it is open. A row that has no icon from the system, and every row in a browser, shows the page's mark of its kind.
