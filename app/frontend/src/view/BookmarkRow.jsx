// The bookmark bar (doc/fsch_impl_ui.md#the-bookmark-bar): the kit's BookmarkBar holding the bookmarks
// (folders opening menus, dragged into the person's order, kept as ranks) and, after a line, the recent
// queries (newest first, no order of their own: one dragged among the bookmarks is bookmarked there).
// Each chip has its menu on the right button; the empty room offers what can be made.
import { observer } from 'mobx-react-lite';
import { toJS } from 'mobx';
import Box from '@mui/material/Box';
import { BookmarkBar } from '@wwf971/react-comp-misc/mui/BookmarkBar.jsx';
import { t } from '../i18n.js';
import { keyText } from '../command.js';
import { queryLabel } from '../query-word.js';
import {
  bookmarkAdd, bookmarkFlatList, bookmarkFolderAdd, bookmarkMove, bookmarkOf, bookmarkOpen, bookmarkRemove, recentClear, recentOpen, recentRemove, recentShownList, store, versionLastOf,
} from '../store.js';
import { timeShort } from '@wwf971/react-comp-misc/mui/time-text.js';

export function bookmarkRemoveAsk(item) {
  const isFolder = item.kind === 'folder';
  const count = isFolder ? bookmarkFlatList().filter((one) => { let at = one.parentId; while (at) { if (at === item.id) return true; at = bookmarkOf(at)?.parentId; } return false; }).length : 0;
  store.dialog = {
    kind: 'confirm',
    title: isFolder ? t('Remove the folder {name}?', { name: item.name }) : t('Remove the bookmark {name}?', { name: item.name }),
    text: isFolder ? (count ? t('The {count} bookmarks and folders it holds are removed with it.', { count }) : t('It holds nothing.')) : t('Its {count} versions are removed with it.', { count: item.versionList?.length ?? 1 }),
    actionLabel: t('Remove'),
    act: () => bookmarkRemove(item),
  };
}

function bookmarkMenuOf(item) {
  if (item.kind === 'folder') {
    return [
      { id: 'rename', label: t('Rename…'), act: () => { store.dialog = { kind: 'bookmark', id: item.id, tab: 'query' }; } },
      { id: 'folderAdd', label: t('New folder in it'), act: () => bookmarkFolderAdd(item.id) },
      { id: 'here', label: t('Bookmark this query in it'), act: () => bookmarkAdd({ place: { parentId: item.id } }) },
      { kind: 'divider' },
      { id: 'manage', label: t('Manage bookmarks…'), act: () => { store.dialog = { kind: 'bookmarkManage' }; } },
      { id: 'remove', label: t('Remove…'), act: () => bookmarkRemoveAsk(item) },
    ];
  }
  return [
    { id: 'open', label: t('Search'), act: () => bookmarkOpen(item) },
    { id: 'edit', label: t('Edit…'), act: () => { store.dialog = { kind: 'bookmark', id: item.id, tab: 'query' }; } },
    { id: 'versions', label: t('Versions ({count})…', { count: item.versionList?.length ?? 1 }), act: () => { store.dialog = { kind: 'bookmark', id: item.id, tab: 'version' }; } },
    { kind: 'divider' },
    { id: 'manage', label: t('Manage bookmarks…'), act: () => { store.dialog = { kind: 'bookmarkManage' }; } },
    { id: 'remove', label: t('Remove…'), act: () => bookmarkRemoveAsk(item) },
  ];
}

export const BookmarkRow = observer(function BookmarkRow() {
  const recentList = recentShownList();
  const recentByKey = new Map(recentList.map((one) => [one.key, one]));
  const itemList = bookmarkFlatList().map((one) => ({ id: one.id, parentId: one.parentId ?? null, isFolder: one.kind === 'folder', label: one.name }));
  const tailList = recentList.map((one) => ({ id: one.key, label: queryLabel(one.query), title: t('Recent, {time}: {label}. Drag it among the bookmarks to keep it.', { time: timeShort(one.time), label: queryLabel(one.query) }) }));
  const menuOpen = (target, at, group) => {
    if (group === 'tail') {
      const recent = recentByKey.get(target.id);
      store.menu = {
        at, label: t('Recent query'), itemList: [
          { id: 'open', label: t('Search'), act: () => recentOpen(recent) },
          { id: 'keep', label: t('Bookmark it'), act: () => bookmarkAdd({ query: toJS(recent.query), isActive: false }) },
          { kind: 'divider' },
          { id: 'remove', label: t('Remove from the recent'), act: () => recentRemove(recent) },
          { id: 'clear', label: t('Clear the recent queries'), act: () => recentClear() },
        ],
      };
      return;
    }
    if (group === 'item') {
      const item = bookmarkOf(target.id);
      if (item) store.menu = { at, label: item.name, itemList: bookmarkMenuOf(item) };
      return;
    }
    store.menu = {
      at, label: t('Bookmarks'), itemList: [
        { id: 'add', label: t('Bookmark this query'), keyLabel: keyText('Ctrl+D'), act: () => bookmarkAdd() },
        { id: 'folderAdd', label: t('New folder'), act: () => bookmarkFolderAdd(null) },
        { id: 'manage', label: t('Manage bookmarks…'), act: () => { store.dialog = { kind: 'bookmarkManage' }; } },
      ],
    };
  };
  return (
    <Box sx={{ minHeight: 30 }}>
      <BookmarkBar label={t('Bookmarks')} itemList={itemList} activeId={store.bookmarkActiveId}
        titleOf={(one) => {
          const item = bookmarkOf(one.id);
          if (!item || item.kind === 'folder') return item?.name;
          const last = versionLastOf(item);
          return `${item.name}: ${queryLabel(last?.query)} (${t('version {version}', { version: last?.version })})`;
        }}
        onOpen={(one) => { const item = bookmarkOf(one.id); if (item) bookmarkOpen(item); }}
        onMove={(one, place) => { const item = bookmarkOf(one.id); if (item) bookmarkMove(item, place); }}
        tailList={tailList}
        onTailOpen={(tail) => { const recent = recentByKey.get(tail.id); if (recent) recentOpen(recent); }}
        onTailDrop={(tail, place) => { const recent = recentByKey.get(tail.id); if (recent) bookmarkAdd({ query: toJS(recent.query), place, isActive: false }); }}
        onMenu={menuOpen}
        empty={t('No bookmark yet: Ctrl+D keeps the query as one. A query is recent once something was done with what it found.')}
        folderEmpty={t('Empty')} />
    </Box>
  );
});
