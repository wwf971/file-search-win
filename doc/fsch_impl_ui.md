<!-- The page of File Search: its parts, the store, the words. Parent: fsch_impl.md -->

# The page

`app/frontend/`: one page, drawn with react-comp-misc's Material UI kit; what it holds and does is `src/store.js` (mobx), what can be done and by which key `src/command.js`; no view calls the core itself.

<a id="the-window"></a>

From the top (`view/App.jsx`):

| part | what | kit |
| --- | --- | --- |
| the menu bar | File, Edit (what is done to the results selected), Search (how the words are read), Bookmarks (the bookmarks as menus, the recent), View (the order); the language at its right | `MenuBar`, `LanguageButton` |
| <a id="the-search"></a>the search (`SearchBar.jsx`) | the words, read at every letter (90 ms after the last); in the field, case (`Aa`, Alt+C) and regular expressions (`.*`, Alt+R); **Match** Name \| Path; **Show** All \| Files \| Folders; Conditions (Ctrl+Shift+F); the bookmark the query is: *Bookmark* (Ctrl+D) when it is none, its name when it is one, *Keep as version N* (Ctrl+S) and *Revert* when its query changed | `SearchField` (`end`) |
| <a id="conditions"></a>the conditions (`QueryPanel.jsx`) | a logic expression (all of, any of, not, groups) of conditions on the name, the path, the folder (contains, is, starts with, ends with, wildcards, regular expression; case), the extension, the kind, the size, the date modified (within the last, after, before), the folder it is in (with its subfolders or not). Closed, the conditions set are said in a line | `LogicEditor` |
| <a id="the-bookmark-bar"></a>the bookmark bar (`BookmarkRow.jsx`) | the bookmarks (folders open menus), dragged into order or into a folder; after a line the recent queries, newest first, dragged among the bookmarks to be kept; a menu on every chip and on the empty room | `BookmarkBar`, `PointMenu` |
| <a id="the-results"></a>the results (`ResultTable.jsx`) | Name (**the icon the file manager shows for it**, [fsch_impl_window.md](fsch_impl_window.md#icons); in a browser a mark by kind; what matched marked), Folder, Size, Date modified (with the zone); read a block of 100 rows at a time; selected as in a file manager; double click or Enter opens, Ctrl+Enter shows in the folder, Ctrl+C / Ctrl+X the files, Ctrl+Shift+C the paths, a drag takes the files out, the right button has the rest | `VirtualTable`, `MarkedText`, `PointMenu` |
| <a id="the-status-bar"></a>the status bar | found, how fast, selected, what the index holds or is reading (a click: the locations) | `StatusBar` |

Dialogs: the settings (`SettingsDialog.jsx`: Locations, with the drives of the machine to add at a click, each location's options a draft until saved; General), a bookmark (`BookmarkDialog.jsx`: its name and query, a draft until saved; its versions, each beside the newest, searched with, taken back), the bookmarks as a tree (`BookmarkManager.jsx`: `TreeView`, renamed in place, dragged), how words are read (`SyntaxDialog.jsx`), a removal asked first.

<a id="the-store"></a>

## The store

`store.query` is the query as edited; `store.search` the search made of it (id, total); `store.rowByAt` the rows read (`store.rowVersion` changes when rows come in: the table is drawn again); `store.selection` ranges of rows. Every second `index/status` is read; when its generation is not the search's, the search is made again (setting `search.isLive`; at most every 2 s, and never more than a twentieth of the time: a search of millions takes a moment), the rows selected found again by their keys (`search/locate`). **Made again, the search keeps the rows drawn until the new ones replace them**, and a row is replaced only where it differs: a drive whose files change all the time never makes the list flash empty. A row knows the search it was read of (`searchId`): what is done with the selection reads only rows of the search shown (`rowFreshAt`), else asks the core. An action on what was found (`resultOpen`, `resultReveal`, `resultCopyText`, `resultCopyFiles`, `resultDragOut`) makes the query recent (`recent/touch`). Bookmarks are put in order with the kit's `rankMove`: the page works out the ranks, the core keeps them.

<a id="a-query-in-words"></a>

## A query in words

`query-word.js`: a condition said in words, the conditions said by the kit's `logicText`, the label of a recent query, a query as lines (two versions compared).

<a id="words"></a>

## Words

Written in English where they are drawn, `t(text, values)`; their Japanese and Chinese in `src/i18n-ja.js` and `src/i18n-zh.js`, joined to the kit's own; `tests/i18n.test.mjs` finds every word and holds both.
