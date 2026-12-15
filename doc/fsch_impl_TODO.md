<!-- What is not built yet. Parent: fsch_impl.md -->

# Not built yet

- **A schedule by the clock**: a location read again every day at a time, or on days of the week, and a time missed (the app closed) caught up at the next start, as Everything's folder indexes have it; today the schedule is an interval in minutes (`fsch_core.md#kept-current`).
- **A walked location gone on from at a start**: folders whose time is unchanged since the last run taken as they were (a listing a folder changed only), instead of reading it whole again.
- **Sizes and times of a volume read from its file table**: read from the `$STANDARD_INFORMATION` and `$FILE_NAME` of the raw file table (as fast as the names), so sorting by size or date and conditions on them know every entry, not only the rows shown.
- **A tree's arenas compacted**: entries taken out keep their room until the location is scanned again; a location changing all day for weeks grows.
- **The order by name kept**: a search of everything (an empty query over millions) sorts all it found each time; an order kept per version of the index would make it free.
- **Searching inside files** (content), and an index of it.
- **The system's icons** of each kind of file (`SHGetFileInfo`), instead of the marks by extension.
- **Keys chosen by the person** (react-doc's keyboard maps, the kit's `HotkeyTable`, as Screen Capture has), and a key of the whole system showing the window.
- **Columns chosen** (extension, date created, attributes) and their order.
- **Settings exported and imported**, the data folder moved from the settings (`common-data-folder` does it; Screen Capture's dialog shows how).
