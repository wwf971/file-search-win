// The bookmarks as a tree (doc/fsch_impl_ui.md#the-bookmarks-managed): the same things as the bar, each
// once, in the same order: the kit's TreeView, a bookmark searched by a click, renamed in its row (F2),
// dragged into another folder or another place (kept as ranks), the menu of a thing on its row and
// what can be made on the empty room.
import { useState } from 'react';
import { observer } from 'mobx-react-lite';
import Box from '@mui/material/Box';
import Button from '@mui/material/Button';
import BookmarkBorderOutlined from '@mui/icons-material/BookmarkBorderOutlined';
import CreateNewFolderOutlined from '@mui/icons-material/CreateNewFolderOutlined';
import FolderOpenOutlined from '@mui/icons-material/FolderOpenOutlined';
import FolderOutlined from '@mui/icons-material/FolderOutlined';
import { DetailDialog } from '@wwf971/react-comp-misc/mui';
import { TreeView } from '@wwf971/react-comp-misc/mui/TreeView.jsx';
import { t } from '../i18n.js';
import { queryLabel } from '../query-word.js';
import { bookmarkAdd, bookmarkFlatList, bookmarkFolderAdd, bookmarkMove, bookmarkOf, bookmarkOpen, bookmarkUpdate, store, versionLastOf } from '../store.js';
import { bookmarkRemoveAsk } from './BookmarkRow.jsx';

export const BookmarkManager = observer(function BookmarkManager() {
  const [foldedIdList, setFoldedIdList] = useState([]);
  const [renameAskId, setRenameAskId] = useState(null);
  const close = () => { store.dialog = null; };
  const back = { kind: 'bookmarkManage' };
  const itemList = bookmarkFlatList().map((one) => ({ id: one.id, parentId: one.parentId ?? null, name: one.name, isFolder: one.kind === 'folder' }));
  const folderNew = async (parentId) => {
    const made = await bookmarkFolderAdd(parentId);
    if (made) setRenameAskId(made.id);
  };
  const menuOf = (node) => {
    const item = bookmarkOf(node.id);
    if (!item) return [];
    const removeAsk = () => { bookmarkRemoveAsk(item); store.dialog = { ...store.dialog, back }; };
    if (item.kind === 'folder') {
      return [
        { label: t('New folder in it'), icon: <CreateNewFolderOutlined fontSize="small" />, onClick: () => folderNew(item.id) },
        { label: t('Bookmark this query in it'), icon: <BookmarkBorderOutlined fontSize="small" />, onClick: () => bookmarkAdd({ place: { parentId: item.id } }) },
        'divider',
        { label: t('Remove…'), color: 'error', onClick: removeAsk },
      ];
    }
    return [
      { label: t('Search'), onClick: () => { bookmarkOpen(item); close(); } },
      { label: t('Edit…'), onClick: () => { store.dialog = { kind: 'bookmark', id: item.id, tab: 'query' }; } },
      { label: t('Versions ({count})…', { count: item.versionList?.length ?? 1 }), onClick: () => { store.dialog = { kind: 'bookmark', id: item.id, tab: 'version' }; } },
      'divider',
      { label: t('Remove…'), color: 'error', onClick: removeAsk },
    ];
  };
  return (
    <DetailDialog title={t('Bookmarks')} onClose={close} width="sm"
      headerActions={(
        <>
          <Button size="small" color="inherit" startIcon={<CreateNewFolderOutlined />} onClick={() => folderNew(null)} sx={{ textTransform: 'none' }}>{t('New folder')}</Button>
          <Button size="small" color="inherit" startIcon={<BookmarkBorderOutlined />} onClick={() => bookmarkAdd()} sx={{ textTransform: 'none' }}>{t('Bookmark this query')}</Button>
        </>
      )}>
      <Box sx={{ flex: 1, minHeight: 0, overflowY: 'auto', overscrollBehaviorY: 'contain', display: 'flex', flexDirection: 'column' }}>
        <TreeView label={t('Bookmarks')} itemList={itemList} selectedId={store.bookmarkActiveId}
          foldedIdList={foldedIdList} onFoldedChange={setFoldedIdList} isSearchable searchPlaceholder={t('Find a bookmark by its name')}
          empty={t('No bookmark yet: Ctrl+D keeps the query as one.')}
          iconOf={(node, { isOpen }) => (node.isFolder ? (isOpen ? <FolderOpenOutlined sx={{ fontSize: 17, color: 'warning.main' }} /> : <FolderOutlined sx={{ fontSize: 17, color: 'warning.main' }} />) : <BookmarkBorderOutlined sx={{ fontSize: 17, color: 'text.secondary' }} />)}
          noteOf={(node) => {
            if (node.isFolder) return '';
            const item = bookmarkOf(node.id);
            return item ? `${queryLabel(versionLastOf(item)?.query)} · v${versionLastOf(item)?.version ?? 1}` : '';
          }}
          onOpen={(node) => { const item = bookmarkOf(node.id); if (item) { bookmarkOpen(item); close(); } }}
          onRename={(node, name) => { if (name.trim()) bookmarkUpdate({ id: node.id, name: name.trim() }); }}
          renameAskId={renameAskId} onRenameEnd={() => setRenameAskId(null)}
          onMove={(node, place) => { const item = bookmarkOf(node.id); if (item) bookmarkMove(item, { parentId: place.parentId ?? null, beforeId: place.beforeId, afterId: place.afterId }); }}
          canDrop={(node, { parentId }) => parentId === null || bookmarkOf(parentId)?.kind === 'folder'}
          menuOf={menuOf}
          spaceMenuOf={() => [
            { label: t('New folder'), icon: <CreateNewFolderOutlined fontSize="small" />, onClick: () => folderNew(null) },
            { label: t('Bookmark this query'), icon: <BookmarkBorderOutlined fontSize="small" />, onClick: () => bookmarkAdd() },
          ]}
          sx={{ flex: '1 0 auto' }} />
      </Box>
    </DetailDialog>
  );
});
