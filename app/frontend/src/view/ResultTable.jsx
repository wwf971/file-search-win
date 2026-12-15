// The results (doc/fsch_impl_ui.md#the-results): the kit's VirtualTable over the search, a window of rows
// read at a time as it scrolls. A row: its icon (the one the file manager shows; in a browser, a mark of
// its kind), its name and its folder with
// what the words matched marked, its size and the time it was changed (with the zone). Selected as in
// a file manager; a double click or Enter opens, Ctrl+Enter shows it in its folder, Ctrl+C and Ctrl+X
// put the files on the clipboard, a drag takes them to another program, the right button has the rest.
import { observer } from 'mobx-react-lite';
import Box from '@mui/material/Box';
import Button from '@mui/material/Button';
import Typography from '@mui/material/Typography';
import ArchiveOutlined from '@mui/icons-material/ArchiveOutlined';
import AudioFileOutlined from '@mui/icons-material/AudioFileOutlined';
import CodeOutlined from '@mui/icons-material/CodeOutlined';
import DescriptionOutlined from '@mui/icons-material/DescriptionOutlined';
import FolderOutlined from '@mui/icons-material/FolderOutlined';
import ImageOutlined from '@mui/icons-material/ImageOutlined';
import InsertDriveFileOutlined from '@mui/icons-material/InsertDriveFileOutlined';
import MovieOutlined from '@mui/icons-material/MovieOutlined';
import PictureAsPdfOutlined from '@mui/icons-material/PictureAsPdfOutlined';
import TableChartOutlined from '@mui/icons-material/TableChartOutlined';
import TerminalOutlined from '@mui/icons-material/TerminalOutlined';
import { sizeText } from '@wwf971/react-comp-misc/mui';
import { MarkedText } from '@wwf971/react-comp-misc/mui/MarkedText.jsx';
import { timeOfMs } from '@wwf971/react-comp-misc/mui/time-text.js';
import { VirtualTable } from '@wwf971/react-comp-misc/mui/VirtualTable.jsx';
import { t } from '../i18n.js';
import { resultMenuOpen, tableActionRef, tableKeyHandle } from '../command.js';
import { icon, iconTypeOf, resultDragOut, resultOpen, rowsNeed, selectionSet, sortChange, store } from '../store.js';

// the mark of a file by its extension, where the system gives no icon (a page in a browser)
const KIND_BY_EXT = new Map([
  ...['jpg', 'jpeg', 'png', 'gif', 'bmp', 'webp', 'svg', 'heic', 'tif', 'tiff', 'ico', 'raw', 'cr2', 'nef', 'psd'].map((one) => [one, [ImageOutlined, '#1e88e5']]),
  ...['mp4', 'mkv', 'mov', 'avi', 'wmv', 'webm', 'flv', 'm4v', 'ts'].map((one) => [one, [MovieOutlined, '#8e24aa']]),
  ...['mp3', 'flac', 'wav', 'aac', 'm4a', 'ogg', 'wma', 'opus'].map((one) => [one, [AudioFileOutlined, '#d81b60']]),
  ...['zip', 'rar', '7z', 'tar', 'gz', 'bz2', 'xz', 'iso', 'cab'].map((one) => [one, [ArchiveOutlined, '#6d4c41']]),
  ...['js', 'jsx', 'ts', 'tsx', 'rs', 'py', 'c', 'cpp', 'h', 'cs', 'java', 'go', 'rb', 'php', 'html', 'css', 'json', 'yaml', 'yml', 'toml', 'xml', 'sql', 'sh', 'md'].map((one) => [one, [CodeOutlined, '#00897b']]),
  ...['exe', 'msi', 'bat', 'cmd', 'ps1', 'dll', 'app'].map((one) => [one, [TerminalOutlined, '#546e7a']]),
  ...['xls', 'xlsx', 'csv', 'ods'].map((one) => [one, [TableChartOutlined, '#2e7d32']]),
  ...['doc', 'docx', 'txt', 'rtf', 'odt', 'ppt', 'pptx'].map((one) => [one, [DescriptionOutlined, '#3949ab']]),
  ['pdf', [PictureAsPdfOutlined, '#e53935']],
]);

const ICON_SX = { width: 16, height: 16, flex: 'none' };

// the icon the file manager shows: the file's own, else its type's; its room kept while it is asked
const RowIcon = observer(function RowIcon({ row }) {
  if (icon.isSupported) {
    const key = icon.keyByPath.get(row.path) ?? icon.keyByType.get(iconTypeOf(row));
    const url = key ? icon.imageByKey.get(key) : null;
    if (url) return <Box component="img" src={url} alt="" draggable={false} sx={ICON_SX} />;
    if (key === undefined) return <Box sx={ICON_SX} />;
  }
  return <RowMark row={row} />;
});

function RowMark({ row }) {
  if (row.isDir) return <FolderOutlined sx={{ fontSize: 17, color: '#f0a30a', flex: 'none' }} />;
  const at = row.name.lastIndexOf('.');
  const [Icon, color] = KIND_BY_EXT.get(at > 0 ? row.name.slice(at + 1).toLowerCase() : '') ?? [InsertDriveFileOutlined, 'var(--mui-palette-text-secondary)'];
  return <Icon sx={{ fontSize: 17, color, flex: 'none' }} />;
}

const CUT = { overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', minWidth: 0 };

const COLUMN_LIST = [
  { id: 'name', label: 'Name', width: 300, isSortable: true, render: (row) => (<><RowIcon row={row} /><MarkedText text={row.name} markList={row.nameMark} style={CUT} /></>) },
  { id: 'path', label: 'Folder', width: 440, isSortable: true, render: (row) => <MarkedText text={row.folder} markList={row.folderMark} style={{ ...CUT, color: 'var(--mui-palette-text-secondary)' }} /> },
  { id: 'size', label: 'Size', width: 92, align: 'right', isSortable: true, render: (row) => (row.size === null || row.size === undefined ? '' : sizeText(row.size)) },
  { id: 'modified', label: 'Date modified', width: 158, isSortable: true, render: (row) => <Box component="span" sx={CUT}>{timeOfMs(row.mtime)}</Box> },
];

const EmptyResult = observer(function EmptyResult() {
  const locationCount = store.status.locationList?.length ?? 0;
  if (!store.isStarted) return t('Reading…');
  if (!locationCount) {
    return (
      <Box sx={{ display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 1.25, pt: 3 }}>
        <Typography variant="body1">{t('No folder is indexed yet.')}</Typography>
        <Typography variant="body2" color="text.secondary">{t('Add the drives and folders to search: a local drive, a folder, a network drive as you mapped it (Z:\\).')}</Typography>
        <Button variant="contained" disableElevation onClick={() => { store.dialog = { kind: 'settings', tab: 'locations' }; }} sx={{ textTransform: 'none' }}>{t('Add a location…')}</Button>
      </Box>
    );
  }
  if (store.search.problem) return store.search.problem;
  const isReading = store.status.locationList.some((one) => ['loading', 'scanning'].includes(one.state));
  return isReading && !store.status.itemCount ? t('The locations are being read…') : t('Nothing found.');
});

export const ResultTable = observer(function ResultTable() {
  const search = store.search;
  return (
    <Box sx={{ flex: '1 1 0', minHeight: 0, display: 'flex', flexDirection: 'column', bgcolor: 'background.paper' }}>
      <VirtualTable tableId="result" label={t('Results')} actionRef={tableActionRef}
        columnList={COLUMN_LIST.map((col) => ({ ...col, label: t(col.label) }))}
        rowCount={search.total} rowAt={(at) => store.rowByAt.get(at)} onRangeNeed={rowsNeed} scrollKey={`${search.key}|${store.scrollKey}`} readKey={search.id} rowVersion={store.rowVersion}
        selection={store.selection} onSelectionChange={selectionSet}
        sort={store.sort} onSortChange={sortChange}
        onOpen={(at) => resultOpen(at)}
        onRowContextMenu={(at, point) => resultMenuOpen(point)}
        onDragOut={() => resultDragOut()}
        onKeyDown={tableKeyHandle}
        isDimmedOf={(row) => row.isGone}
        empty={<EmptyResult />} />
    </Box>
  );
});
