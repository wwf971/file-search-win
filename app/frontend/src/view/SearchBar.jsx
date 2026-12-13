// The search (doc/fsch_impl_ui.md#the-search): the words typed, read at every letter, and beside them
// how they are read (case, regular expressions: small toggles in the field), what they are matched
// against (Name | Path), what is shown (All | Files | Folders), the conditions' panel, and the bookmark
// the query is (or the way to keep it as one).
import { observer } from 'mobx-react-lite';
import Box from '@mui/material/Box';
import Button from '@mui/material/Button';
import ToggleButton from '@mui/material/ToggleButton';
import ToggleButtonGroup from '@mui/material/ToggleButtonGroup';
import Tooltip from '@mui/material/Tooltip';
import Typography from '@mui/material/Typography';
import BookmarkAddOutlined from '@mui/icons-material/BookmarkAddOutlined';
import BookmarkOutlined from '@mui/icons-material/BookmarkOutlined';
import FilterListOutlined from '@mui/icons-material/FilterListOutlined';
import SaveOutlined from '@mui/icons-material/SaveOutlined';
import UndoOutlined from '@mui/icons-material/UndoOutlined';
import { SearchField } from '@wwf971/react-comp-misc/mui';
import { t } from '../i18n.js';
import { keyText, searchInputRef, tableActionRef } from '../command.js';
import { bookmarkActive, bookmarkAdd, bookmarkIsChanged, bookmarkOpen, bookmarkVersionSave, queryChange, store, versionLastOf } from '../store.js';
import { selectionStep } from '@wwf971/react-comp-misc/mui/virtual-table-data.js';

const TOGGLE_SX = { px: '6px !important', py: '0 !important', height: '24px !important', minWidth: 26, fontSize: 12, fontWeight: 600, border: 'none !important', borderRadius: '4px !important' };

// a small toggle in the field: how the words are read
function WordToggle({ isOn, onChange, title, children }) {
  return (
    <Tooltip title={title} disableInteractive>
      <ToggleButton value="on" size="small" selected={isOn} onChange={() => onChange(!isOn)} aria-label={title} onMouseDown={(event) => event.preventDefault()} sx={TOGGLE_SX}>{children}</ToggleButton>
    </Tooltip>
  );
}

// a choice of a few, with its label: what it switches (ai-skills frontend-design.md#label-what-a-control-is-about)
function Choice({ label, value, optionList, onChange }) {
  return (
    <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.75, flex: 'none' }}>
      <Typography variant="body2" color="text.secondary" sx={{ fontSize: 12.5 }}>{label}</Typography>
      <ToggleButtonGroup size="small" exclusive value={value} onChange={(event, next) => { if (next) onChange(next); }} aria-label={label}>
        {optionList.map(([id, word, tip]) => (
          <ToggleButton key={id} value={id} sx={{ px: '9px !important', height: '30px !important', textTransform: 'none', fontSize: 12.5 }} onMouseDown={(event) => event.preventDefault()}>
            <Tooltip title={tip} disableInteractive><span>{word}</span></Tooltip>
          </ToggleButton>
        ))}
      </ToggleButtonGroup>
    </Box>
  );
}

export const SearchBar = observer(function SearchBar() {
  const query = store.query;
  const active = bookmarkActive();
  const isChanged = bookmarkIsChanged();
  const conditionCount = query.expr?.itemList?.length ?? 0;
  return (
    <Box sx={{ px: 1.25, pt: 1, pb: 0.75 }}>
      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.25, flexWrap: 'wrap', rowGap: 0.75 }}>
        <SearchField value={query.text} onChange={(text) => queryChange({ text })} inputRef={searchInputRef} autoFocus
          placeholder={query.isRegex ? t('Regular expressions, a space between them: all must match') : t('Words, a space between them: all must match, in any order')}
          label={t('Search')} sx={{ flex: '1 1 360px', minWidth: 240, '& .MuiInputBase-root': { fontSize: 14, height: 34 } }}
          onKeyDown={(event) => {
            // a key that ends what an input method composes (Chinese, Japanese) is the method's
            if (event.nativeEvent?.isComposing || event.keyCode === 229) return;
            // down into the results, the first one chosen
            if (event.key === 'ArrowDown' || (event.key === 'Enter' && store.search.total)) {
              event.preventDefault();
              if (!store.search.total) return;
              if (store.selection.focus < 0) store.selection = selectionStep(store.selection, 0, { rowCount: store.search.total });
              tableActionRef.current?.focus();
            }
          }}
          end={(
            <>
              <WordToggle isOn={query.isCase} onChange={(isCase) => queryChange({ isCase })} title={`${t('Match case')} (${keyText('Alt+C')})`}>Aa</WordToggle>
              <WordToggle isOn={query.isRegex} onChange={(isRegex) => queryChange({ isRegex })} title={`${t('Regular expressions')} (${keyText('Alt+R')})`}>.*</WordToggle>
            </>
          )} />
        <Choice label={t('Match')} value={query.target === 'path' ? 'path' : 'name'} onChange={(target) => queryChange({ target })}
          optionList={[['name', t('Name'), t('A word is looked for in the names.')], ['path', t('Path'), t('A word is looked for in the whole path, its folders too. A word holding / or \\ always is.')]]} />
        <Choice label={t('Show')} value={query.kind || 'all'} onChange={(kind) => queryChange({ kind })}
          optionList={[['all', t('All'), t('Files and folders')], ['file', t('Files'), t('Files only')], ['folder', t('Folders'), t('Folders only')]]} />
        <Tooltip title={`${t('Conditions on the name, the path, the extension, the size, the date, the folder: joined by all of, any of, not')} (${keyText('Ctrl+Shift+F')})`} disableInteractive>
          <Button size="small" variant={store.isAdvancedOpen ? 'contained' : 'outlined'} color={store.isAdvancedOpen ? 'primary' : 'inherit'} disableElevation
            startIcon={<FilterListOutlined />} onClick={() => { store.isAdvancedOpen = !store.isAdvancedOpen; }} aria-expanded={store.isAdvancedOpen}
            sx={{ height: 30, textTransform: 'none', flex: 'none', borderColor: 'divider' }}>
            {conditionCount ? t('Conditions ({count})', { count: conditionCount }) : t('Conditions')}
          </Button>
        </Tooltip>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.5, flex: 'none' }}>
          {active && isChanged ? (
            <>
              <Tooltip title={t('The query changed since version {version} of {name}: keep it as the next version', { version: versionLastOf(active)?.version, name: active.name })} disableInteractive>
                <Button size="small" variant="contained" disableElevation startIcon={<SaveOutlined />} onClick={() => bookmarkVersionSave()} sx={{ height: 30, textTransform: 'none' }}>
                  {t('Keep as version {version}', { version: (versionLastOf(active)?.version ?? 0) + 1 })}
                </Button>
              </Tooltip>
              <Tooltip title={t('Back to version {version} of {name}', { version: versionLastOf(active)?.version, name: active.name })} disableInteractive>
                <Button size="small" color="inherit" startIcon={<UndoOutlined />} onClick={() => bookmarkOpen(active)} sx={{ height: 30, textTransform: 'none' }}>{t('Revert')}</Button>
              </Tooltip>
            </>
          ) : active ? (
            <Tooltip title={t('This query is the bookmark {name}, version {version}. A click shows its versions.', { name: active.name, version: versionLastOf(active)?.version })} disableInteractive>
              <Button size="small" color="inherit" startIcon={<BookmarkOutlined sx={{ color: 'warning.main' }} />} onClick={() => { store.dialog = { kind: 'bookmark', id: active.id, tab: 'query' }; }}
                sx={{ height: 30, textTransform: 'none', maxWidth: 220, '& .MuiButton-startIcon': { flex: 'none' } }}>
                <Box component="span" sx={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{active.name}</Box>
              </Button>
            </Tooltip>
          ) : (
            <Tooltip title={`${t('Bookmark this query')} (${keyText('Ctrl+D')})`} disableInteractive>
              <Button size="small" color="inherit" startIcon={<BookmarkAddOutlined />} onClick={() => bookmarkAdd()} sx={{ height: 30, textTransform: 'none' }}>{t('Bookmark')}</Button>
            </Tooltip>
          )}
        </Box>
      </Box>
      {store.search.problem ? <Typography variant="body2" color="error" sx={{ mt: 0.5, fontSize: 12.5 }}>{store.search.problem}</Typography> : null}
    </Box>
  );
});
