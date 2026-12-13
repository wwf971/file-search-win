// The settings (doc/fsch_impl_ui.md#settings), a dialog of one height with two tabs: Locations (the
// drives and folders searched, how each is read and kept current, what it leaves out) and General.
// A location's options are a draft until saved.
import { useEffect, useState } from 'react';
import { observer } from 'mobx-react-lite';
import Box from '@mui/material/Box';
import Button from '@mui/material/Button';
import Chip from '@mui/material/Chip';
import Divider from '@mui/material/Divider';
import Switch from '@mui/material/Switch';
import Tab from '@mui/material/Tab';
import Tabs from '@mui/material/Tabs';
import TextField from '@mui/material/TextField';
import ToggleButton from '@mui/material/ToggleButton';
import ToggleButtonGroup from '@mui/material/ToggleButtonGroup';
import Tooltip from '@mui/material/Tooltip';
import Typography from '@mui/material/Typography';
import AddOutlined from '@mui/icons-material/AddOutlined';
import CloudOutlined from '@mui/icons-material/CloudOutlined';
import StorageOutlined from '@mui/icons-material/StorageOutlined';
import { ActionButton, DataTable, DetailDialog, RowActions, SelectField, StatusChip } from '@wwf971/react-comp-misc/mui';
import { NumberField } from '@wwf971/react-comp-misc/mui/NumberField.jsx';
import { timeShort } from '@wwf971/react-comp-misc/mui/time-text.js';
import { call, folderPick, isWindow, textCopy } from '../api.js';
import { LANGUAGE_LIST, t } from '../i18n.js';
import { apiCommandOf, configSet, locationAdd, locationList, locationRemove, locationRescan, locationUpdate, ntfsHelperStart, ntfsTaskSet, store } from '../store.js';

const count = (value) => Number(value ?? 0).toLocaleString('en-US');

// a label at the left of its row, what it sets at the right (the kit's PropEditor aligns so)
// (isTop: what it sets is tall, its label stands at its top)
function SettingRow({ label, note, children, isTop = false }) {
  return (
    <Box sx={{ display: 'flex', alignItems: isTop ? 'flex-start' : 'center', gap: 2, py: 0.75, minHeight: 40 }}>
      <Box sx={{ flex: '1 1 auto', minWidth: 0 }}>
        <Typography variant="body2">{label}</Typography>
        {note ? <Typography variant="caption" color="text.secondary" sx={{ display: 'block', lineHeight: 1.35 }}>{note}</Typography> : null}
      </Box>
      <Box sx={{ flex: 'none', display: 'flex', alignItems: 'center', justifyContent: 'flex-end', gap: 1 }}>{children}</Box>
    </Box>
  );
}

// what a location leaves out, as lines (a name, a folder/, a path/under/it; / and \\ alike)
const excludeListOf = (text) => text.split(/[\n;]/).map((one) => one.trim()).filter(Boolean);
// the same rule however it is written: \\ as /, case ignored
const excludeKeyOf = (line) => line.trim().replace(/\\/g, '/').toLowerCase();
// what is often left out, offered a click away: the system's, a NAS's snapshots and recycle bins, a project's
export const EXCLUDE_COMMON_LIST = ['$RECYCLE.BIN', 'System Volume Information', '@Recently-Snapshot/', '@RecycleBin/', '#recycle/', '#snapshot/', '@eaDir/', '.@__thumb/', 'node_modules/', '.git/'];
export const EXCLUDE_DEFAULT_LIST = EXCLUDE_COMMON_LIST.slice(0, 2);

// the lines left out, typed, and the common ones taken in or out by a click on their chip
function ExcludeField({ text, onChange, width = 300 }) {
  const keySet = new Set(excludeListOf(text).map(excludeKeyOf));
  const toggle = (line) => {
    const key = excludeKeyOf(line);
    const list = excludeListOf(text);
    onChange((keySet.has(key) ? list.filter((one) => excludeKeyOf(one) !== key) : [...list, line]).join('\n'));
  };
  return (
    <Box sx={{ display: 'flex', flexDirection: 'column', gap: 0.75, width }}>
      <TextField multiline minRows={3} maxRows={8} size="small" value={text} onChange={(event) => onChange(event.target.value)} placeholder="node_modules&#10;@RecycleBin/&#10;photos/cache"
        sx={{ '& textarea': { fontSize: 13 } }} slotProps={{ htmlInput: { 'aria-label': t('Left out'), spellCheck: false } }} />
      <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: 0.5 }}>
        {EXCLUDE_COMMON_LIST.map((line) => {
          const isIn = keySet.has(excludeKeyOf(line));
          return (
            <Chip key={line} size="small" label={line} variant={isIn ? 'filled' : 'outlined'} color={isIn ? 'primary' : 'default'} onClick={() => toggle(line)}
              title={isIn ? t('Left out: a click takes it back in') : t('A click leaves it out')} sx={{ height: 22, fontSize: 12 }} />
          );
        })}
      </Box>
    </Box>
  );
}

const excludeNote = () => t('One a line, / and \\ alike: a name (node_modules), with wildcards (*.tmp), a folder alone when it ends with / (@RecycleBin/), a path from the top of the location when / stands before or inside it (/@Recycle/, photos/cache; the whole path of the location may be written: Z:\\@Recycle). What is left out is left out with all it holds.');

function stateWordOf(location) {
  switch (location.state) {
    case 'loading': return t('Reading back');
    case 'scanning': return t('Reading: {count}', { count: count(location.progress) });
    case 'ready': return location.isSavedCopy ? t('Ready (as last read)') : t('Ready');
    case 'problem': return t('Problem');
    case 'off': return t('Off');
    default: return t('Waiting');
  }
}

const stateColorOf = (location) => ({ ready: 'success', problem: 'error', scanning: 'info', loading: 'info', off: 'default' }[location.state] ?? 'default');

// the options of one location, a draft until saved
const LocationOption = observer(function LocationOption({ location }) {
  const [draft, setDraft] = useState(null);
  useEffect(() => { setDraft(null); }, [location.id]);
  const now = draft ?? { method: location.method, isWatched: location.isWatched, rescanMinutes: location.rescanMinutes, excludeText: (location.excludeList ?? []).join('\n'), isEnabled: location.isEnabled };
  const set = (patch) => setDraft({ ...now, ...patch });
  const isDirty = draft !== null;
  const save = async () => {
    await locationUpdate(location.id, { method: now.method, isWatched: now.isWatched, rescanMinutes: Number(now.rescanMinutes) || 0, isEnabled: now.isEnabled, excludeList: excludeListOf(now.excludeText) });
    setDraft(null);
  };
  const ntfsWhy = !location.isNtfs ? t('{path} is not on a local NTFS drive: it is read by walking its folders.', { path: location.path }) : '';
  return (
    <Box sx={{ border: 1, borderColor: 'divider', borderRadius: 1.5, px: 1.5, py: 1 }}>
      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, mb: 0.5 }}>
        <Typography variant="subtitle2" sx={{ minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{location.path}</Typography>
        {location.remote ? <Typography variant="caption" color="text.secondary" noWrap>{location.remote}</Typography> : null}
        <Box sx={{ flex: 1 }} />
        <Typography variant="caption" color={isDirty ? 'warning.main' : 'text.secondary'}>{isDirty ? t('Not saved') : t('No changes')}</Typography>
        <Button size="small" color="inherit" disabled={!isDirty} onClick={() => setDraft(null)} sx={{ textTransform: 'none' }}>{t('Cancel')}</Button>
        <ActionButton size="small" variant="contained" disabled={!isDirty} disabledWhy={t('Nothing changed yet.')} onClick={save}>{t('Save')}</ActionButton>
      </Box>
      {location.problem ? <Typography variant="body2" color="error" sx={{ mb: 0.5 }}>{location.problem}</Typography> : null}
      <SettingRow label={t('How it is read')} note={now.method === 'walk' ? t('Every folder is listed: any drive, a network drive too. Kept current by what the system says changed.') : t('A local NTFS drive is read from its file table, a million names in seconds, when reading drives fast is allowed (General); else its folders are walked.')}>
        <ToggleButtonGroup size="small" exclusive value={now.method} onChange={(event, method) => { if (method) set({ method }); }} aria-label={t('How it is read')}>
          <ToggleButton value="auto" sx={{ textTransform: 'none', px: 1.25 }}>{t('Best way')}</ToggleButton>
          <ToggleButton value="walk" sx={{ textTransform: 'none', px: 1.25 }}>{t('Walk the folders')}</ToggleButton>
          <Tooltip title={ntfsWhy} disableInteractive><span><ToggleButton value="ntfs" disabled={Boolean(ntfsWhy)} sx={{ textTransform: 'none', px: 1.25 }}>{t('File table')}</ToggleButton></span></Tooltip>
        </ToggleButtonGroup>
      </SettingRow>
      <SettingRow label={t('Follow its changes')} note={location.watch && !['on', 'off'].includes(location.watch) ? t('The system refused: {problem}', { problem: location.watch }) : t('What is created, removed or renamed under it is put in at once.')}>
        <Switch checked={now.isWatched} onChange={(event) => set({ isWatched: event.target.checked })} slotProps={{ input: { 'aria-label': t('Follow its changes') } }} />
      </SettingRow>
      <SettingRow label={t('Read it again every')} note={t('Minutes; 0: never. A network share whose server does not say every change is read again so.')}>
        <NumberField ariaLabel={t('Read it again every')} value={now.rescanMinutes} min={0} max={43200} step={5} onChange={(rescanMinutes) => set({ rescanMinutes: rescanMinutes === '' ? 0 : rescanMinutes })} sx={{ width: 120 }} />
      </SettingRow>
      <SettingRow label={t('Left out')} note={excludeNote()} isTop>
        <ExcludeField text={now.excludeText} onChange={(excludeText) => set({ excludeText })} />
      </SettingRow>
      <SettingRow label={t('Searched')} note={t('Off: kept in the list, neither read nor searched.')}>
        <Switch checked={now.isEnabled} onChange={(event) => set({ isEnabled: event.target.checked })} slotProps={{ input: { 'aria-label': t('Searched') } }} />
      </SettingRow>
    </Box>
  );
});

const LocationTab = observer(function LocationTab() {
  const [typed, setTyped] = useState('');
  const [excludeText, setExcludeText] = useState(EXCLUDE_DEFAULT_LIST.join('\n'));
  const [chosenId, setChosenId] = useState(null);
  const [driveList, setDriveList] = useState([]);
  useEffect(() => { call('drive/list').then((said) => setDriveList(said.driveList)).catch(() => {}); }, []);
  const list = locationList();
  const chosen = list.find((one) => one.id === chosenId) ?? list[0] ?? null;
  const addedSet = new Set(list.map((one) => one.path.toLowerCase()));
  const add = async (path) => {
    const added = await locationAdd({ path, excludeList: excludeListOf(excludeText) });
    if (added) { setTyped(''); setExcludeText(EXCLUDE_DEFAULT_LIST.join('\n')); setChosenId(added.id); }
  };
  const columnList = [
    { key: 'path', title: t('Location'), render: (one) => (
      <Box sx={{ display: 'flex', alignItems: 'flex-start', gap: 0.75, minWidth: 0, maxWidth: 420 }}>
        {one.isRemote ? <CloudOutlined sx={{ fontSize: 16, color: 'info.main', mt: '2px' }} /> : <StorageOutlined sx={{ fontSize: 16, color: 'text.secondary', mt: '2px' }} />}
        <Box sx={{ minWidth: 0 }}>
          <Box sx={{ overflowWrap: 'anywhere' }}>{one.path}</Box>
          <Typography variant="caption" color="text.secondary" sx={{ display: 'block', overflowWrap: 'anywhere' }}>
            {[one.remote, one.watch === 'waiting for the helper' ? t('waits for the permission to read the file table') : one.isResumed ? t('went on from its change journal, nothing read anew') : one.source === 'ntfs' ? t('read from the file table') : one.source === 'walk' ? t('read by walking its folders') : ''].filter(Boolean).join(' · ')}
          </Typography>
        </Box>
      </Box>
    ) },
    { key: 'state', title: t('State'), widthSample: 'Reading: 1,000,000', render: (one) => <StatusChip status={one.state} color={stateColorOf(one)} label={stateWordOf(one)} /> },
    { key: 'count', title: t('Items'), isNum: true, widthSample: '10,000,000', render: (one) => count(one.count) },
    { key: 'scannedAt', title: t('Read at'), widthSample: '2026-12-13 14:05 +09', render: (one) => timeShort(one.scannedAt).replace(/(\d\d:\d\d):\d\d/, '$1') },
    { key: 'action', title: '', isTight: true, render: (one) => (
      <RowActions slotList={[
        <Tooltip key="rescan" title={t('Read it again now')} disableInteractive><span><Button size="small" color="inherit" disabled={!one.isEnabled || one.state === 'scanning'} onClick={(event) => { event.stopPropagation(); locationRescan(one.id); }} sx={{ textTransform: 'none', minWidth: 0 }}>{t('Read again')}</Button></span></Tooltip>,
        <Button key="remove" size="small" color="error" onClick={(event) => { event.stopPropagation(); store.dialog = { kind: 'confirm', back: { kind: 'settings', tab: 'locations' }, title: t('Remove {path}?', { path: one.path }), text: t('It is no longer searched; nothing on the drive changes.'), actionLabel: t('Remove'), act: () => locationRemove(one.id) }; }} sx={{ textTransform: 'none', minWidth: 0 }}>{t('Remove')}</Button>,
      ]} />
    ) },
  ];
  const suggestList = driveList.filter((one) => !addedSet.has(one.path.toLowerCase()));
  return (
    <Box sx={{ display: 'flex', flexDirection: 'column', gap: 1.25, minHeight: 0 }}>
      <Box sx={{ border: 1, borderColor: 'divider', borderRadius: 1.5, px: 1.5, py: 1, display: 'flex', flexDirection: 'column', gap: 1 }}>
        <Typography variant="subtitle2">{t('Add a location')}</Typography>
        {store.info?.isElevated ? <Typography variant="caption" color="text.secondary">{t('The app runs as an administrator: the network drives you mapped are connected again for it, to the same shares.')}</Typography> : null}
        <Box sx={{ display: 'flex', gap: 1, alignItems: 'center', flexWrap: 'wrap' }}>
          <TextField size="small" value={typed} onChange={(event) => setTyped(event.target.value)} placeholder={t('A folder or a share, as you write it (Z:\\photos, D:/work, \\\\192.168.1.4\\Data, 192.168.1.4/Data)')}
            onKeyDown={(event) => { if (event.key === 'Enter' && typed.trim()) add(typed.trim()); }}
            sx={{ flex: '1 1 320px', '& .MuiInputBase-root': { fontSize: 13 } }} slotProps={{ htmlInput: { 'aria-label': t('A folder to search'), spellCheck: false } }} />
          <Button variant="outlined" color="inherit" onClick={async () => { const picked = await folderPick({ title: t('Choose a folder to search') }); if (picked) setTyped(picked); }} sx={{ textTransform: 'none', borderColor: 'divider' }}>{t('Choose a folder…')}</Button>
        </Box>
        {suggestList.length ? (
          <Box sx={{ display: 'flex', gap: 0.75, alignItems: 'center', flexWrap: 'wrap' }}>
            <Typography variant="caption" color="text.secondary">{t('Drives of this machine')}:</Typography>
            {suggestList.map((one) => (
              <Chip key={one.path} size="small" variant={typed.trim().toLowerCase() === one.path.toLowerCase() ? 'filled' : 'outlined'} icon={one.kind === 'network' ? <CloudOutlined /> : <StorageOutlined />}
                label={[one.path, one.label, one.remote, one.fileSystem].filter(Boolean).join('  ')} onClick={() => setTyped(one.path)} title={t('Take {path}', { path: one.path })} />
            ))}
          </Box>
        ) : null}
        <SettingRow label={t('Left out')} note={excludeNote()} isTop>
          <ExcludeField text={excludeText} onChange={setExcludeText} />
        </SettingRow>
        <Box sx={{ display: 'flex', justifyContent: 'flex-end' }}>
          <ActionButton variant="contained" icon={<AddOutlined />} disabled={!typed.trim()} disabledWhy={t('Type a path first, or choose a folder or a drive.')} onClick={() => add(typed.trim())}>{t('Add')}</ActionButton>
        </Box>
      </Box>
      <DataTable tableId="location" columnList={columnList} rowList={list} rowKey={(one) => one.id} chosenKey={chosen?.id} onRowClick={(one) => setChosenId(one.id)}
        empty={t('No location yet: add a drive or a folder above.')} />
      {chosen ? <LocationOption key={chosen.id} location={chosen} /> : null}
    </Box>
  );
});

const GeneralTab = observer(function GeneralTab() {
  const value = (key) => store.settingOf(key);
  const ntfs = store.status.ntfs ?? {};
  return (
    <Box>
      <SettingRow label={t('Language')}>
        <SelectField isCompact label={t('Language')} value={value('app.language') ?? 'auto'} onChange={(said) => configSet('app.language', said)}
          optionList={LANGUAGE_LIST.map((one) => ({ value: one.id, label: one.id === 'auto' ? t('As the system') : one.label }))} sx={{ width: 160 }} />
      </SettingRow>
      <Divider />
      <SettingRow label={t('Search again when the index changes')} note={t('A file created, removed or renamed shows in the results at once; what is selected stays selected.')}>
        <Switch checked={value('search.isLive') !== false} onChange={(event) => configSet('search.isLive', event.target.checked)} slotProps={{ input: { 'aria-label': t('Search again when the index changes') } }} />
      </SettingRow>
      <SettingRow label={t('Folders first')} note={t('In the results, folders before files, whatever they are sorted by.')}>
        <Switch checked={value('result.isFolderFirst') === true} onChange={(event) => configSet('result.isFolderFirst', event.target.checked)} slotProps={{ input: { 'aria-label': t('Folders first') } }} />
      </SettingRow>
      <SettingRow label={t('Recent queries kept')} note={t('A query is recent once something was done with what it found: a file opened, a path copied, files dragged out.')}>
        <NumberField ariaLabel={t('Recent queries kept')} value={value('recent.max') ?? 20} min={1} max={200} onChange={(said) => { if (said !== '') configSet('recent.max', said); }} sx={{ width: 110 }} />
      </SettingRow>
      <Divider />
      <SettingRow label={t('Read walked locations again when the app starts')} note={t('What was read at the last run is searched at once either way. A drive read from its file table goes on from its change journal and is never read again; a walked location (a network drive) is read again in the background, so what changed while the app was closed is found. Off: only what changes while the app runs.')}>
        <Switch checked={value('index.scanOnStart') !== false} onChange={(event) => configSet('index.scanOnStart', event.target.checked)} slotProps={{ input: { 'aria-label': t('Read walked locations again when the app starts') } }} />
      </SettingRow>
      <SettingRow label={t('Read local NTFS drives fast')}
        note={!ntfs.isWindows ? t('On Windows only.') : ntfs.problem && !ntfs.isReady ? t('Not allowed: {problem}', { problem: ntfs.problem }) : t('A drive\'s file table is read in seconds where walking its folders takes minutes; at a start, a drive goes on from its change journal, as Everything does. It needs an administrator\'s permission.')}>
        {ntfs.isWindows && value('index.ntfsFast') === true && !ntfs.isReady && ntfs.task !== 'installed' ? <Button size="small" variant="outlined" disabled={!isWindow || ntfs.helper === 'starting'} onClick={() => ntfsHelperStart()} sx={{ textTransform: 'none' }}>{ntfs.helper === 'starting' ? t('Waiting for Windows…') : t('Allow now…')}</Button> : null}
        <Switch checked={value('index.ntfsFast') === true} disabled={!ntfs.isWindows} onChange={async (event) => { await configSet('index.ntfsFast', event.target.checked); if (event.target.checked && !ntfs.isReady && isWindow) ntfsHelperStart(); }} slotProps={{ input: { 'aria-label': t('Read local NTFS drives fast') } }} />
      </SettingRow>
      {ntfs.isWindows && value('index.ntfsFast') === true ? (
        <SettingRow label={t('Permission')}
          note={ntfs.task === 'installed' ? t('Set up once: the drives are read fast at every start, Windows asking nothing (a task of Windows starts the reading helper with the highest privileges).') : ntfs.task === 'other' ? t('Set up for a copy of the app in another folder: set it up again for this one.') : t('Asked at every start. Set up once instead: Windows asks now, and never again (as the service of Everything does).')}>
          <ToggleButtonGroup size="small" exclusive value={ntfs.task === 'installed' ? 'once' : 'start'} aria-label={t('Permission')}
            onChange={(event, next) => { if (next) ntfsTaskSet(next === 'once'); }} disabled={!isWindow || Boolean(store.busy.ntfsTask)}>
            <ToggleButton value="start" sx={{ textTransform: 'none', px: 1.25 }}>{t('Asked at every start')}</ToggleButton>
            <ToggleButton value="once" sx={{ textTransform: 'none', px: 1.25 }}>{t('Set up once')}</ToggleButton>
          </ToggleButtonGroup>
        </SettingRow>
      ) : null}
      <Divider />
      <Typography variant="subtitle2" sx={{ mt: 1.5 }}>{t('Other programs')}</Typography>
      <Typography variant="caption" color="text.secondary" sx={{ display: 'block' }}>{t('Scripts, the command line and AI agents of this machine search through the running app: fsch.exe beside it, an MCP server for agents, or its local api.')}</Typography>
      <SettingRow label={t('Let programs search')} note={store.info?.localApi?.url ? t('Answering at {url}; its token is in {file}, which only you can read.', { url: store.info.localApi.url, file: store.info.localApi.file }) : store.info?.localApi?.problem ? store.info.localApi.problem : t('Off: nothing answers other programs.')}>
        <Switch checked={value('api.isOn') !== false} onChange={(event) => configSet('api.isOn', event.target.checked)} slotProps={{ input: { 'aria-label': t('Let programs search') } }} />
      </SettingRow>
      <SettingRow label={t('Let programs change locations and bookmarks')} note={t('Off: they only search and read. Settings are never changed by a program.')}>
        <Switch checked={value('api.isWriteAllowed') === true} disabled={value('api.isOn') === false} onChange={(event) => configSet('api.isWriteAllowed', event.target.checked)} slotProps={{ input: { 'aria-label': t('Let programs change locations and bookmarks') } }} />
      </SettingRow>
      <SettingRow label={t('Give it to an AI agent')} note={apiCommandOf('mcp')}>
        <Button size="small" variant="outlined" color="inherit" onClick={async () => { await textCopy(apiCommandOf('mcp')); store.noticeSet('success', t('Copied: {text}', { text: apiCommandOf('mcp') })); }} sx={{ textTransform: 'none', borderColor: 'divider' }}>{t('Copy the command')}</Button>
      </SettingRow>
      <SettingRow label={t('Search from a console')} note={apiCommandOf('cli')}>
        <Button size="small" variant="outlined" color="inherit" onClick={async () => { await textCopy(apiCommandOf('cli')); store.noticeSet('success', t('Copied: {text}', { text: apiCommandOf('cli') })); }} sx={{ textTransform: 'none', borderColor: 'divider' }}>{t('Copy the command')}</Button>
      </SettingRow>
      {store.info ? <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mt: 2 }}>{t('Version {version}; data in {dir}', { version: store.info.version, dir: store.info.dataDir })}</Typography> : null}
    </Box>
  );
});

export const SettingsDialog = observer(function SettingsDialog({ tab = 'general' }) {
  const close = () => { store.dialog = null; };
  return (
    <DetailDialog title={t('Settings')} onClose={close} width="md">
      <Tabs value={tab} onChange={(event, next) => { store.dialog = { kind: 'settings', tab: next }; }} sx={{ minHeight: 36, borderBottom: 1, borderColor: 'divider', flex: 'none', '& .MuiTab-root': { minHeight: 36, textTransform: 'none' } }}>
        <Tab value="locations" label={t('Locations')} />
        <Tab value="general" label={t('General')} />
      </Tabs>
      <Box sx={{ flex: 1, minHeight: 0, overflowY: 'auto', overscrollBehaviorY: 'contain', pr: 0.5 }}>
        {tab === 'locations' ? <LocationTab /> : <GeneralTab />}
      </Box>
    </DetailDialog>
  );
});
