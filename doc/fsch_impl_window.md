<!-- The window of File Search: its command, what it does with files, its start and its end. Parent: fsch_impl.md -->

# The window

One Tauri window (`app/src-tauri/src/main.rs`) over the core: the page calls every api by one command, `api_call` (a search runs on a blocking thread, never the window's). A second start shows the first window (single instance, unless `FSCH_DATA_DIR` gives a copy its own data); `--quit` asks a running copy to end (a delivery); `--ntfs-helper` is the helper (`fsch_impl_ntfs.md`). What the locations hold is saved when the window ends.

`dragDropEnabled` is off: WebView2 then lets the page drag and drop by itself (the chips of the bookmark bar).

<a id="files"></a>

## Files

`shell.rs`, the apis `shell/*`. **Every path handed to the system is the one the index shows**: a location added as `Z:\media` gives `Z:\media\…`, so the file manager opens on `Z:\…` as well.

| api | Windows | elsewhere |
| --- | --- | --- |
| `shell/open` | `ShellExecuteW` open: a file with its program, a folder in the file manager | the opener plugin |
| `shell/reveal` | `SHOpenFolderAndSelectItems`: each folder opened in the file manager, its files selected there | the opener's reveal |
| `shell/copyFiles` | the clipboard as the file manager fills it: `CF_HDROP` (the paths) and `Preferred DropEffect` (copy, or move when cut): pasted in the file manager or any program taking files | the paths, as text (the page copies them) |
| `shell/copyText` | `CF_UNICODETEXT` | the page's clipboard |
| `shell/dragOut` | the shell's own data object of the files (`SHCreateDataObject` of their item lists: every format a program dropped on asks for) dragged by `SHDoDragDrop` (its own drag image and source), while the pointer's button is down | nothing |

The clipboard and the drag run on the window's thread (`run_on_main_thread`), where OLE is ready; the drag's loop holds that thread until the files are let go. The page starts a drag when a selected row is pressed and moved five pixels (`VirtualTable` `onDragOut`).
