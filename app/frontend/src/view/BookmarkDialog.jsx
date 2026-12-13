// A bookmark (doc/fsch_impl_ui.md#a-bookmark): its name and its query edited (a draft until saved: a
// changed query is kept as a new version, never written over an old one), and its versions, newest
// first, each compared with the newest, searched with, or taken back (made the newest again). A
// folder has a name alone.
import { useState } from 'react';
import { observer } from 'mobx-react-lite';
import { toJS } from 'mobx';
import Box from '@mui/material/Box';
import Button from '@mui/material/Button';
import Tab from '@mui/material/Tab';
import Tabs from '@mui/material/Tabs';
import TextField from '@mui/material/TextField';
import ToggleButton from '@mui/material/ToggleButton';
import ToggleButtonGroup from '@mui/material/ToggleButtonGroup';
import Typography from '@mui/material/Typography';
import { ActionButton, DetailDialog, FormDialog } from '@wwf971/react-comp-misc/mui';
import { LogicEditor } from '@wwf971/react-comp-misc/mui/LogicEditor.jsx';
import { logicEditStart } from '@wwf971/react-comp-misc/mui/logic-expr.js';
import { timeShort } from '@wwf971/react-comp-misc/mui/time-text.js';
import { t } from '../i18n.js';
import { queryLabel, queryLineList } from '../query-word.js';
import { bookmarkOf, bookmarkOpen, bookmarkUpdate, bookmarkVersionRestore, queryKey, queryOf, store, versionLastOf } from '../store.js';
import { bookmarkRemoveAsk } from './BookmarkRow.jsx';
import { LeafRow, leafOfField } from './QueryPanel.jsx';

const SEGMENT_SX = { textTransform: 'none', px: 1.25, height: 30 };

// a query edited in a form: the same pieces as the search, held in a draft
function QueryForm({ query, onChange }) {
  const set = (patch) => onChange({ ...query, ...patch });
  return (
    <Box sx={{ display: 'flex', flexDirection: 'column', gap: 1.25 }}>
      <TextField size="small" label={t('Words')} value={query.text} onChange={(event) => set({ text: event.target.value })} slotProps={{ htmlInput: { spellCheck: false } }} />
      <Box sx={{ display: 'flex', gap: 2, alignItems: 'center', flexWrap: 'wrap' }}>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.75 }}>
          <Typography variant="body2" color="text.secondary">{t('Match')}</Typography>
          <ToggleButtonGroup size="small" exclusive value={query.target === 'path' ? 'path' : 'name'} onChange={(event, target) => { if (target) set({ target }); }} aria-label={t('Match')}>
            <ToggleButton value="name" sx={SEGMENT_SX}>{t('Name')}</ToggleButton>
            <ToggleButton value="path" sx={SEGMENT_SX}>{t('Path')}</ToggleButton>
          </ToggleButtonGroup>
        </Box>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.75 }}>
          <Typography variant="body2" color="text.secondary">{t('Show')}</Typography>
          <ToggleButtonGroup size="small" exclusive value={query.kind || 'all'} onChange={(event, kind) => { if (kind) set({ kind }); }} aria-label={t('Show')}>
            <ToggleButton value="all" sx={SEGMENT_SX}>{t('All')}</ToggleButton>
            <ToggleButton value="file" sx={SEGMENT_SX}>{t('Files')}</ToggleButton>
            <ToggleButton value="folder" sx={SEGMENT_SX}>{t('Folders')}</ToggleButton>
          </ToggleButtonGroup>
        </Box>
        <ToggleButton value="case" size="small" selected={Boolean(query.isCase)} onChange={() => set({ isCase: !query.isCase })} sx={SEGMENT_SX}>{t('Match case')}</ToggleButton>
        <ToggleButton value="regex" size="small" selected={Boolean(query.isRegex)} onChange={() => set({ isRegex: !query.isRegex })} sx={SEGMENT_SX}>{t('Regular expressions')}</ToggleButton>
      </Box>
      <Box sx={{ border: 1, borderColor: 'divider', borderRadius: 1.5, p: 1 }}>
        <LogicEditor value={logicEditStart(query.expr)} onChange={(expr) => set({ expr })} leafNew={() => leafOfField('name')} leafAddLabel={t('Condition')}
          emptyText={t('No condition: the words alone decide.')} renderLeaf={({ leaf, onChange: leafChange, onRemove }) => <LeafRow leaf={leaf} onChange={leafChange} onRemove={onRemove} />} />
      </Box>
    </Box>
  );
}

const QueryTab = observer(function QueryTab({ item }) {
  const last = versionLastOf(item);
  const [draft, setDraft] = useState(null);
  const now = draft ?? { name: item.name, query: queryOf(toJS(last?.query)) };
  const isNameChanged = now.name.trim() !== item.name;
  const isQueryChanged = item.kind !== 'folder' && queryKey(now.query) !== queryKey(last?.query);
  const isDirty = isNameChanged || isQueryChanged;
  const save = async () => {
    const saved = await bookmarkUpdate({ id: item.id, ...(isNameChanged ? { name: now.name.trim() } : {}), ...(isQueryChanged ? { query: now.query } : {}) });
    if (saved) {
      setDraft(null);
      if (isQueryChanged) store.noticeSet('success', t('{name}: version {version} kept.', { name: saved.name, version: versionLastOf(saved).version }));
    }
  };
  const nameWhy = !now.name.trim() ? t('A bookmark needs a name.') : !isDirty ? t('Nothing changed yet.') : '';
  return (
    <Box sx={{ display: 'flex', flexDirection: 'column', gap: 1.5 }}>
      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
        <Typography variant="caption" color={isDirty ? 'warning.main' : 'text.secondary'}>
          {isDirty ? (isQueryChanged ? t('Not saved: saving keeps the query as version {version}', { version: (last?.version ?? 0) + 1 }) : t('Not saved')) : t('No changes')}
        </Typography>
        <Box sx={{ flex: 1 }} />
        <Button size="small" color="inherit" disabled={!isDirty} onClick={() => setDraft(null)} sx={{ textTransform: 'none' }}>{t('Cancel')}</Button>
        <ActionButton size="small" variant="contained" disabled={Boolean(nameWhy)} disabledWhy={nameWhy} onClick={save}>{t('Save')}</ActionButton>
      </Box>
      <TextField size="small" label={t('Name')} value={now.name} onChange={(event) => setDraft({ ...now, name: event.target.value })} autoFocus={item.kind === 'folder'} />
      {item.kind === 'folder' ? null : <QueryForm query={now.query} onChange={(query) => setDraft({ ...now, query })} />}
    </Box>
  );
});

const VersionTab = observer(function VersionTab({ item }) {
  const versionList = [...(item.versionList ?? [])].reverse();
  const last = versionLastOf(item);
  const [chosen, setChosen] = useState(versionList[1]?.version ?? last?.version);
  const chosenVersion = item.versionList.find((one) => one.version === chosen) ?? last;
  const lineChosen = queryLineList(chosenVersion?.query);
  const lineLast = queryLineList(last?.query);
  return (
    <Box sx={{ display: 'flex', gap: 1.5, minHeight: 0, flex: 1 }}>
      <Box sx={{ width: 300, flex: 'none', overflowY: 'auto', overscrollBehaviorY: 'contain', borderRight: 1, borderColor: 'divider', pr: 1 }}>
        {versionList.map((one) => (
          <Box key={one.version} role="button" tabIndex={0} onClick={() => setChosen(one.version)} onKeyDown={(event) => { if (event.key === 'Enter') setChosen(one.version); }}
            sx={{ px: 1, py: 0.75, borderRadius: 1, cursor: 'pointer', bgcolor: one.version === chosen ? 'action.selected' : 'transparent', '&:hover': { bgcolor: one.version === chosen ? 'action.selected' : 'action.hover' } }}>
            <Box sx={{ display: 'flex', gap: 1, alignItems: 'baseline' }}>
              <Typography variant="body2" sx={{ fontWeight: 600 }}>{t('Version {version}', { version: one.version })}</Typography>
              {one.version === last.version ? <Typography variant="caption" color="success.main">{t('newest')}</Typography> : null}
              {one.restoredFrom ? <Typography variant="caption" color="text.secondary">{t('taken back from {version}', { version: one.restoredFrom })}</Typography> : null}
            </Box>
            <Typography variant="caption" color="text.secondary" sx={{ display: 'block', fontVariantNumeric: 'tabular-nums' }}>{timeShort(one.time)}</Typography>
            <Typography variant="caption" sx={{ display: 'block', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{queryLabel(one.query)}</Typography>
          </Box>
        ))}
      </Box>
      <Box sx={{ flex: 1, minWidth: 0, display: 'flex', flexDirection: 'column', gap: 1 }}>
        <Box sx={{ display: 'flex', gap: 1, alignItems: 'center', flexWrap: 'wrap' }}>
          <Typography variant="subtitle2">{chosenVersion.version === last.version ? t('Version {version}, the newest', { version: last.version }) : t('Version {version} beside the newest ({last})', { version: chosenVersion.version, last: last.version })}</Typography>
          <Box sx={{ flex: 1 }} />
          <Button size="small" variant="outlined" color="inherit" onClick={() => { bookmarkOpen(item, chosenVersion.version); store.dialog = null; }} sx={{ textTransform: 'none', borderColor: 'divider' }}>{t('Search with it')}</Button>
          <ActionButton size="small" variant="contained" disabled={chosenVersion.version === last.version} disabledWhy={t('It is the newest already.')} onClick={() => bookmarkVersionRestore(item, chosenVersion.version)}>{t('Take it back')}</ActionButton>
        </Box>
        <Box component="table" sx={{ borderCollapse: 'collapse', fontSize: 13, '& td': { borderBottom: 1, borderColor: 'divider', py: 0.75, px: 1, verticalAlign: 'top', overflowWrap: 'anywhere' } }}>
          <tbody>
            {lineChosen.map((line, at) => {
              const [label, ...rest] = line.split(': ');
              const restLast = lineLast[at].split(': ').slice(1).join(': ');
              const isChanged = rest.join(': ') !== restLast;
              return (
                <Box component="tr" key={label} sx={isChanged ? { bgcolor: 'rgba(var(--mui-palette-warning-mainChannel) / 0.12)' } : undefined}>
                  <td style={{ width: 150, color: 'var(--mui-palette-text-secondary)' }}>{label}</td>
                  <td>{rest.join(': ')}</td>
                  {chosenVersion.version === last.version ? null : <td style={{ color: isChanged ? undefined : 'var(--mui-palette-text-secondary)' }}>{isChanged ? `→ ${restLast}` : t('same')}</td>}
                </Box>
              );
            })}
          </tbody>
        </Box>
      </Box>
    </Box>
  );
});

export const BookmarkDialog = observer(function BookmarkDialog({ id, tab = 'query' }) {
  const item = bookmarkOf(id);
  const close = () => { store.dialog = null; };
  if (!item) return null;
  const isFolder = item.kind === 'folder';
  return (
    <DetailDialog title={isFolder ? t('Folder {name}', { name: item.name }) : t('Bookmark {name}', { name: item.name })} onClose={close} width="md"
      headerActions={<Button size="small" color="error" onClick={() => bookmarkRemoveAsk(item)} sx={{ textTransform: 'none' }}>{t('Remove…')}</Button>}>
      {isFolder ? null : (
        <Tabs value={tab} onChange={(event, next) => { store.dialog = { kind: 'bookmark', id, tab: next }; }} sx={{ minHeight: 36, borderBottom: 1, borderColor: 'divider', flex: 'none', '& .MuiTab-root': { minHeight: 36, textTransform: 'none' } }}>
          <Tab value="query" label={t('Query')} />
          <Tab value="version" label={t('Versions ({count})', { count: item.versionList?.length ?? 1 })} />
        </Tabs>
      )}
      <Box sx={{ flex: 1, minHeight: 0, overflowY: 'auto', overscrollBehaviorY: 'contain', display: 'flex', flexDirection: 'column' }}>
        {tab === 'version' && !isFolder ? <VersionTab item={item} /> : <QueryTab key={item.id} item={item} />}
      </Box>
    </DetailDialog>
  );
});

// asked before something is removed: what goes with it
export const ConfirmDialog = observer(function ConfirmDialog({ dialog }) {
  const close = () => { store.dialog = dialog.back ?? null; };
  return (
    <FormDialog title={dialog.title} onClose={close} actionLabel={dialog.actionLabel} actionColor="error" width="xs" onAction={async () => { close(); await dialog.act(); }}>
      <Typography variant="body2">{dialog.text}</Typography>
    </FormDialog>
  );
});
