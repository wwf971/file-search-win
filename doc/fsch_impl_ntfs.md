<!-- Local NTFS volumes read from their file table and followed by their journal; the elevated helper. Parent: fsch_impl.md -->

# NTFS volumes

## Reading

`FSCTL_ENUM_USN_DATA` on the volume (`\\.\C:`) lists a record per file of the volume (its reference, its folder's reference, its attributes, its name: `USN_RECORD_V2`), a megabyte at a time; the records of the file system's own files (record numbers under 24) are left out. A location's tree is made from them by walking down from the reference of the location's folder (read by opening it: `GetFileInformationByHandle`), so a location may be any folder of the volume; what it leaves out is left out with all it holds. The tree keeps each entry's reference (`Tree::frn`).

A record says no size and no time: a search reads them for the rows it shows (`search::rows`). Sorting by size or date, and conditions on them, know only what was read so far (TODO).

## Going on at a start

The tree of a location read so is kept with its place in the journal (the journal's id and the number of its next change) and the reference of each entry (`Tree::journal`, the saved index `FSCHIDX2`), updated as the changes are put in. At the next start it is read back and **goes on from there**, as Everything does: the changes since are read from the journal and put in (a second or two), nothing is read anew (`Index::ntfs_resume`; its row says *went on from its change journal*). It is read whole again only when it cannot go on: another journal (deleted and made anew), a place the journal no longer holds (it was overrun while the app was closed), or a folder moved in from outside the location (what it holds is in no change). A saved index of the first form (no journal) is read whole once.

## Following

`FSCTL_QUERY_USN_JOURNAL` gives the journal's id and the number of its next change when the volume is read; `FSCTL_READ_USN_JOURNAL` is then read from there every half second (creation, deletion, the new name of a rename), and each change is put into the tree by its reference: added under its folder when that is in the location, renamed or moved, taken out (moved out of the location is taken out).

## Who reads

Opening a volume needs an administrator. **The window runs as the person does**: an elevated process can neither drop files onto programs of the person (Windows refuses a drag from a higher level) nor see the drives the person mapped (they belong to the person's own logon). So the window asks a **helper**: the same executable started with `--ntfs-helper --port N --token T` by `ShellExecuteEx` with the verb `runas` (Windows asks the person once a run). It connects to the window over the loopback (a port the window listens on, a token it gave), and answers requests line by line (`read` a volume, `follow` its journal from a change, `stop`) with frames (`[kind][request][length][payload]`: records, a read done with the journal's id and next change, a problem, progress). It ends when the window does.

A process already elevated (the command line in an administrator's shell, or over SSH on pc-x17) reads the volumes itself.

**Asked once, or at every start.** Started by `runas`, Windows asks the person at every start of the app. Set up once instead (Settings › General › *Permission*: *Set up once*): the app asks Windows once to make a task of the Task Scheduler (`\FileSearch\NtfsHelper`, run with the highest privileges, its action `FileSearch.exe --ntfs-helper-request`), and at each start runs it (`schtasks /run`, no question), as Everything's service spares its person the question. The app leaves the port and the token in `%LOCALAPPDATA%\FileSearch\helper-request.json`, which the helper reads and removes. The task names the executable: the app delivered to another folder says the task is another's and offers to set it up again. Taken away the same way (Windows asks).

The setting `index.ntfsFast` turns it on (General): on, the helper is asked for at once and at every start; a location of method *auto* on a local NTFS drive then waits for it (searched as last read meanwhile, nothing walked), goes on from its journal or is read from its file table once it is there, and is walked if it does not come (the permission refused). Off, such a location is walked.
