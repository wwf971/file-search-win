// What can be done, and by which key (doc/fsch_impl_ui.md#commands): the menus of the bar, the menu of a
// result, and the keys of the window. One list of commands, each said once, with its key and, when it
// cannot be done now, why.
import { createRef } from 'react';
import FolderOpenOutlined from '@mui/icons-material/FolderOpenOutlined';
import LaunchOutlined from '@mui/icons-material/LaunchOutlined';
import ContentCopyOutlined from '@mui/icons-material/ContentCopyOutlined';
import ContentCutOutlined from '@mui/icons-material/ContentCutOutlined';
import { isWindow, call } from './api.js';
import { t } from './i18n.js';
import {
  bookmarkActive, bookmarkAdd, bookmarkChildrenOf, bookmarkFolderAdd, bookmarkIsChanged, bookmarkOpen, bookmarkVersionSave, configSet, queryChange, queryEmpty, recentClear, recentOpen,
  recentShownList, resultCopyFiles, resultCopyText, resultOpen, resultReveal, searchRun, selectedCount, selectionSet, sortChange, store, locationRescan, versionLastOf,
} from './store.js';
import { selectionAll } from '@wwf971/react-comp-misc/mui/virtual-table-data.js';
import { queryLabel } from './query-word.js';

// the field the words are typed in, and the table of results (focus moved between them by keys)
export const searchInputRef = createRef();
export const tableActionRef = createRef();

const isMac = typeof navigator !== 'undefined' && /Mac/.test(navigator.platform);
export const keyText = (text) => (isMac ? text.replace('Ctrl+', '⌘').replace('Shift+', '⇧').replace('Alt+', '⌥') : text);

const nothingWhy = () => (selectedCount() ? '' : t('Nothing is selected: choose a result first.'));

// the commands done to the results selected: the menu of a result (a right click) and the menu Edit
export function resultItemList({ isPointMenu = false } = {}) {
  const why = nothingWhy();
  const count = selectedCount();
  return [
    { id: 'open', label: count > 1 ? t('Open {count}', { count }) : t('Open'), keyLabel: 'Enter', Icon: LaunchOutlined, isDisabled: Boolean(why), disabledWhy: why, act: () => resultOpen() },
    { id: 'reveal', label: t('Open the location'), keyLabel: keyText('Ctrl+Enter'), Icon: FolderOpenOutlined, isDisabled: Boolean(why), disabledWhy: why, act: () => resultReveal() },
    { kind: 'divider' },
    { id: 'copy', label: t('Copy'), keyLabel: keyText('Ctrl+C'), Icon: ContentCopyOutlined, isDisabled: Boolean(why), disabledWhy: why, act: () => resultCopyFiles(false) },
    { id: 'cut', label: t('Cut'), keyLabel: keyText('Ctrl+X'), Icon: ContentCutOutlined, isDisabled: Boolean(why) || !isWindow, disabledWhy: why || t('Files are moved by the window of the app.'), act: () => resultCopyFiles(true) },
    { kind: 'divider' },
    { id: 'copyName', label: t('Copy the name'), isDisabled: Boolean(why), disabledWhy: why, act: () => resultCopyText('name') },
    { id: 'copyPath', label: t('Copy the path'), keyLabel: keyText('Ctrl+Shift+C'), isDisabled: Boolean(why), disabledWhy: why, act: () => resultCopyText('path') },
    { id: 'copyFolder', label: t('Copy the folder\'s path'), isDisabled: Boolean(why), disabledWhy: why, act: () => resultCopyText('folder') },
    ...(isPointMenu ? [] : [{ kind: 'divider' }, { id: 'selectAll', label: t('Select all'), keyLabel: keyText('Ctrl+A'), isDisabled: !store.search.total, disabledWhy: t('Nothing is found.'), act: () => selectionSet(selectionAll(store.search.total)) }]),
  ];
}

export function resultMenuOpen(at) {
  store.menu = { at, itemList: resultItemList({ isPointMenu: true }), label: t('Result') };
}

// the bookmarks of a folder as entries of a menu: a folder a menu under it
function bookmarkMenuItemList(parentId) {
  const list = bookmarkChildrenOf(parentId);
  if (!list.length) return [{ id: `none-${parentId}`, label: t('No bookmark yet'), isDisabled: true, disabledWhy: t('Bookmark a query: Ctrl+D, or the star beside the search.') }];
  return list.map((one) => (one.kind === 'folder'
    ? { id: one.id, label: one.name, itemList: bookmarkMenuItemList(one.id) }
    : { id: one.id, label: one.name, isChecked: store.bookmarkActiveId === one.id ? true : undefined, act: () => bookmarkOpen(one) }));
}

export function bookmarkCommandList() {
  const active = bookmarkActive();
  const isChanged = bookmarkIsChanged();
  const saveWhy = !active ? t('No bookmark is taken: open one first, then change its query.') : !isChanged ? t('The query is the same as the newest version of {name}.', { name: active.name }) : '';
  return [
    { id: 'bookmarkAdd', label: t('Bookmark this query'), keyLabel: keyText('Ctrl+D'), act: () => bookmarkAdd() },
    { id: 'bookmarkSave', label: active ? t('Keep as version {version} of {name}', { version: (versionLastOf(active)?.version ?? 0) + 1, name: active.name }) : t('Keep as a new version'), keyLabel: keyText('Ctrl+S'), isDisabled: Boolean(saveWhy), disabledWhy: saveWhy, act: () => bookmarkVersionSave() },
    { id: 'bookmarkEdit', label: t('Edit the bookmark…'), isDisabled: !active, disabledWhy: t('No bookmark is taken: open one first.'), act: () => { store.dialog = { kind: 'bookmark', id: active.id, tab: 'query' }; } },
  ];
}

export function menuListOf() {
  const query = store.query;
  const recentList = recentShownList();
  return [
    {
      id: 'file', label: t('File'), itemList: [
        { id: 'settings', label: t('Settings…'), keyLabel: keyText('Ctrl+,'), act: () => { store.dialog = { kind: 'settings', tab: 'general' }; } },
        { id: 'locations', label: t('Locations…'), act: () => { store.dialog = { kind: 'settings', tab: 'locations' }; } },
        { kind: 'divider' },
        { id: 'quit', label: t('Quit'), isDisabled: !isWindow, disabledWhy: t('A page in a browser is closed by its tab.'), act: () => call('app/quit') },
      ],
    },
    { id: 'edit', label: t('Edit'), itemList: resultItemList() },
    {
      id: 'search', label: t('Search'), itemList: [
        { id: 'focus', label: t('Type the words'), keyLabel: keyText('Ctrl+F'), act: () => searchInputRef.current?.focus() },
        { id: 'clear', label: t('Clear the search'), isDisabled: queryIsEmpty(), disabledWhy: t('Nothing is typed and no condition is set.'), act: () => { store.query = queryEmpty(); store.bookmarkActiveId = null; searchRun(); } },
        { kind: 'divider' },
        { id: 'targetName', label: t('Match the names'), isChecked: query.target !== 'path', act: () => queryChange({ target: 'name' }) },
        { id: 'targetPath', label: t('Match the whole paths'), isChecked: query.target === 'path', act: () => queryChange({ target: 'path' }) },
        { kind: 'divider' },
        { id: 'kindAll', label: t('Files and folders'), isChecked: query.kind === 'all', act: () => queryChange({ kind: 'all' }) },
        { id: 'kindFile', label: t('Files only'), isChecked: query.kind === 'file', act: () => queryChange({ kind: 'file' }) },
        { id: 'kindFolder', label: t('Folders only'), isChecked: query.kind === 'folder', act: () => queryChange({ kind: 'folder' }) },
        { kind: 'divider' },
        { id: 'case', label: t('Match case'), keyLabel: keyText('Alt+C'), isChecked: Boolean(query.isCase), act: () => queryChange({ isCase: !query.isCase }) },
        { id: 'regex', label: t('Regular expressions'), keyLabel: keyText('Alt+R'), isChecked: Boolean(query.isRegex), act: () => queryChange({ isRegex: !query.isRegex }) },
        { id: 'conditions', label: t('Conditions'), keyLabel: keyText('Ctrl+Shift+F'), isChecked: store.isAdvancedOpen, act: () => { store.isAdvancedOpen = !store.isAdvancedOpen; } },
        { kind: 'divider' },
        { id: 'syntax', label: t('How words are read…'), act: () => { store.dialog = { kind: 'syntax' }; } },
      ],
    },
    {
      id: 'bookmarks', label: t('Bookmarks'), itemList: [
        ...bookmarkCommandList(),
        { id: 'folderAdd', label: t('New folder'), act: () => bookmarkFolderAdd(null) },
        { id: 'manage', label: t('Manage bookmarks…'), act: () => { store.dialog = { kind: 'bookmarkManage' }; } },
        { kind: 'divider' },
        ...bookmarkMenuItemList(null),
        { kind: 'divider' },
        {
          id: 'recent', label: t('Recent'), itemList: recentList.length
            ? [...recentList.map((one) => ({ id: one.key, label: queryLabel(one.query), act: () => recentOpen(one) })), { kind: 'divider' }, { id: 'recentClear', label: t('Clear the recent queries'), act: () => recentClear() }]
            : [{ id: 'recentNone', label: t('None yet'), isDisabled: true, disabledWhy: t('A query is recent once something was done with what it found: a file opened, a path copied, files dragged out.') }],
        },
      ],
    },
    {
      id: 'view', label: t('View'), itemList: [
        ...[['name', 'Sort by name'], ['path', 'Sort by path'], ['size', 'Sort by size'], ['modified', 'Sort by date modified']].map(([by, word]) => ({ id: `sort-${by}`, label: t(word), isChecked: store.sort.by === by, act: () => sortChange(by) })),
        { id: 'sortDesc', label: t('Descending'), isChecked: Boolean(store.sort.isDesc), act: () => sortChange(store.sort.by) },
        { id: 'folderFirst', label: t('Folders first'), isChecked: store.settingOf('result.isFolderFirst') === true, act: () => configSet('result.isFolderFirst', store.settingOf('result.isFolderFirst') !== true) },
        { kind: 'divider' },
        { id: 'refresh', label: t('Search again'), keyLabel: 'F5', act: () => searchRun({ isRefresh: true }) },
        { id: 'rescan', label: t('Read every location again'), isDisabled: !store.status.locationList?.length, disabledWhy: t('No location is added yet.'), act: () => locationRescan('') },
      ],
    },
  ];
}

export const queryIsEmpty = () => !store.query.text.trim() && !store.query.expr?.itemList?.length && store.query.kind === 'all';

const isTyping = (target) => target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable);

// the keys of the window (a key of the results is the table's own: ResultTable)
export function keyHandle(event) {
  if (store.dialog) return;
  const isCtrl = event.ctrlKey || event.metaKey;
  const key = event.key.toLowerCase();
  if (isCtrl && !event.shiftKey && key === 'f') {
    event.preventDefault();
    searchInputRef.current?.focus();
    searchInputRef.current?.select();
  } else if (isCtrl && event.shiftKey && key === 'f') {
    event.preventDefault();
    store.isAdvancedOpen = !store.isAdvancedOpen;
  } else if (isCtrl && key === 'd') {
    event.preventDefault();
    bookmarkAdd();
  } else if (isCtrl && key === 's') {
    event.preventDefault();
    bookmarkVersionSave();
  } else if (isCtrl && key === ',') {
    event.preventDefault();
    store.dialog = { kind: 'settings', tab: 'general' };
  } else if (event.key === 'F5') {
    event.preventDefault();
    searchRun({ isRefresh: true });
  } else if (event.altKey && key === 'c' && !isCtrl) {
    event.preventDefault();
    queryChange({ isCase: !store.query.isCase });
  } else if (event.altKey && key === 'r' && !isCtrl) {
    event.preventDefault();
    queryChange({ isRegex: !store.query.isRegex });
  } else if (event.key === 'F3' && !isTyping(event.target)) {
    event.preventDefault();
    searchInputRef.current?.focus();
  }
}

// a key pressed while the table of results has the keyboard
export function tableKeyHandle(event) {
  const isCtrl = event.ctrlKey || event.metaKey;
  const key = event.key.toLowerCase();
  if (isCtrl && event.shiftKey && key === 'c') { event.preventDefault(); resultCopyText('path'); }
  else if (isCtrl && !event.shiftKey && key === 'c') { event.preventDefault(); resultCopyFiles(false); }
  else if (isCtrl && key === 'x') { event.preventDefault(); resultCopyFiles(true); }
  else if (isCtrl && event.key === 'Enter') { event.preventDefault(); resultReveal(); }
  else if (event.key === 'Enter' && !isCtrl && selectedCount() > 1) { event.preventDefault(); resultOpen(); }
  else if (event.key === 'Escape') { event.preventDefault(); searchInputRef.current?.focus(); }
  else if (event.key === 'ArrowUp' && store.selection.focus <= 0) { event.preventDefault(); searchInputRef.current?.focus(); }
}
