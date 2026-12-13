// The conditions of a query (doc/fsch_impl_ui.md#conditions): what the words cannot say, as a logic
// expression of the kit (LogicEditor: all of, any of, not, groups in groups), each condition a row of
// this app (a field, how it compares, a value). Closed, the conditions set are said in one line under
// the search, with the way to open or clear them.
import { observer } from 'mobx-react-lite';
import { toJS } from 'mobx';
import Box from '@mui/material/Box';
import Button from '@mui/material/Button';
import Checkbox from '@mui/material/Checkbox';
import FormControlLabel from '@mui/material/FormControlLabel';
import IconButton from '@mui/material/IconButton';
import TextField from '@mui/material/TextField';
import ToggleButton from '@mui/material/ToggleButton';
import Tooltip from '@mui/material/Tooltip';
import Typography from '@mui/material/Typography';
import CloseOutlined from '@mui/icons-material/CloseOutlined';
import FilterListOutlined from '@mui/icons-material/FilterListOutlined';
import { SelectField } from '@wwf971/react-comp-misc/mui';
import { LogicEditor } from '@wwf971/react-comp-misc/mui/LogicEditor.jsx';
import { NumberField } from '@wwf971/react-comp-misc/mui/NumberField.jsx';
import { logicEditStart } from '@wwf971/react-comp-misc/mui/logic-expr.js';
import { folderPick } from '../api.js';
import { t } from '../i18n.js';
import { exprText, FIELD_LIST, SIZE_OP_LIST, SIZE_UNIT_LIST, TEXT_OP_LIST, TIME_OP_LIST, TIME_UNIT_LIST } from '../query-word.js';
import { locationList, queryChange, store } from '../store.js';

const FIELD_SX = { '& .MuiInputBase-root': { fontSize: 13, height: 30 } };

// a condition as it starts when its field is chosen
export function leafOfField(field, leaf = {}) {
  switch (field) {
    case 'name': case 'path': case 'folder':
      return { field, op: ['contains', 'is', 'startsWith', 'endsWith', 'wildcard', 'regex'].includes(leaf.op) ? leaf.op : 'contains', value: typeof leaf.value === 'string' ? leaf.value : '', isCase: Boolean(leaf.isCase) };
    case 'ext': return { field, value: '' };
    case 'kind': return { field, value: 'file' };
    case 'size': return { field, op: '>', amount: 1, unit: 'MB' };
    case 'modified': return { field, op: 'within', amount: 7, unit: 'day', value: '' };
    case 'under': return { field, value: locationList()[0]?.path ?? '', isDeep: true };
    default: return { field: 'name', op: 'contains', value: '' };
  }
}

export const LeafRow = observer(function LeafRow({ leaf, onChange, onRemove }) {
  const set = (patch) => onChange({ ...leaf, ...patch });
  const text = (value, placeholder, width = 220) => (
    <TextField size="small" value={value ?? ''} placeholder={placeholder} onChange={(event) => set({ value: event.target.value })} sx={{ ...FIELD_SX, width, flex: '1 1 auto', minWidth: 120, maxWidth: 460 }}
      slotProps={{ htmlInput: { 'aria-label': t('Value'), spellCheck: false } }} />
  );
  let body = null;
  if (['name', 'path', 'folder'].includes(leaf.field)) {
    body = (
      <>
        <SelectField isCompact label={t('How')} value={leaf.op ?? 'contains'} onChange={(op) => set({ op })} optionList={TEXT_OP_LIST.map((one) => ({ value: one.id, label: t(one.label) }))} sx={{ ...FIELD_SX, width: 230 }} />
        {text(leaf.value, leaf.op === 'regex' ? '^IMG_\\d+' : leaf.op === 'wildcard' ? '*.jpg' : '')}
        <Tooltip title={t('Match case')} disableInteractive>
          <ToggleButton value="case" size="small" selected={Boolean(leaf.isCase)} onChange={() => set({ isCase: !leaf.isCase })} aria-label={t('Match case')} sx={{ height: 30, px: 1, fontSize: 12, fontWeight: 600 }}>Aa</ToggleButton>
        </Tooltip>
      </>
    );
  } else if (leaf.field === 'ext') {
    body = text(leaf.value, t('pdf, docx'), 260);
  } else if (leaf.field === 'kind') {
    body = <SelectField isCompact label={t('Kind')} value={leaf.value ?? 'file'} onChange={(value) => set({ value })} optionList={[{ value: 'file', label: t('is a file') }, { value: 'folder', label: t('is a folder') }]} sx={{ ...FIELD_SX, width: 160 }} />;
  } else if (leaf.field === 'size') {
    body = (
      <>
        <SelectField isCompact label={t('How')} value={leaf.op ?? '>'} onChange={(op) => set({ op })} optionList={SIZE_OP_LIST.map((one) => ({ value: one, label: one }))} sx={{ ...FIELD_SX, width: 76 }} />
        <NumberField ariaLabel={t('Size')} value={leaf.amount ?? ''} min={0} max={1e9} step={1} onChange={(amount) => set({ amount })} sx={{ width: 120 }} />
        <SelectField isCompact label={t('Unit')} value={leaf.unit ?? 'MB'} onChange={(unit) => set({ unit })} optionList={SIZE_UNIT_LIST.map((one) => ({ value: one, label: one }))} sx={{ ...FIELD_SX, width: 84 }} />
      </>
    );
  } else if (leaf.field === 'modified') {
    body = (
      <>
        <SelectField isCompact label={t('How')} value={leaf.op ?? 'within'} onChange={(op) => set({ op })} optionList={TIME_OP_LIST.map((one) => ({ value: one.id, label: t(one.label) }))} sx={{ ...FIELD_SX, width: 150 }} />
        {leaf.op === 'within' || !leaf.op ? (
          <>
            <NumberField ariaLabel={t('How long')} value={leaf.amount ?? ''} min={0} max={100000} onChange={(amount) => set({ amount })} sx={{ width: 110 }} />
            <SelectField isCompact label={t('Unit')} value={leaf.unit ?? 'day'} onChange={(unit) => set({ unit })} optionList={TIME_UNIT_LIST.map((one) => ({ value: one.id, label: t(one.label) }))} sx={{ ...FIELD_SX, width: 110 }} />
          </>
        ) : (
          <TextField size="small" type="date" value={leaf.value ?? ''} onChange={(event) => set({ value: event.target.value })} sx={{ ...FIELD_SX, width: 170 }} slotProps={{ htmlInput: { 'aria-label': t('Day') } }} />
        )}
      </>
    );
  } else if (leaf.field === 'under') {
    const optionList = locationList().map((one) => one.path);
    body = (
      <>
        {text(leaf.value, optionList[0] ?? 'Z:\\', 300)}
        <Button size="small" color="inherit" onClick={async () => { const picked = await folderPick({ title: t('Choose a folder') }); if (picked) set({ value: picked }); }} sx={{ height: 30, textTransform: 'none', flex: 'none' }}>{t('Choose…')}</Button>
        <FormControlLabel control={<Checkbox size="small" checked={leaf.isDeep !== false} onChange={(event) => set({ isDeep: event.target.checked })} />} label={t('Its subfolders too')}
          sx={{ mr: 0, flex: 'none', '& .MuiFormControlLabel-label': { fontSize: 13 } }} />
      </>
    );
  }
  return (
    <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.75, flexWrap: 'wrap', rowGap: 0.5 }}>
      <SelectField isCompact label={t('Field')} value={leaf.field ?? 'name'} onChange={(field) => onChange(leafOfField(field, leaf))} optionList={FIELD_LIST.map((one) => ({ value: one.id, label: t(one.label) }))} sx={{ ...FIELD_SX, width: 150 }} />
      {body}
      <Tooltip title={t('Remove the condition')} disableInteractive>
        <IconButton size="small" aria-label={t('Remove the condition')} onClick={onRemove}><CloseOutlined sx={{ fontSize: 16 }} /></IconButton>
      </Tooltip>
    </Box>
  );
});

export const QueryPanel = observer(function QueryPanel() {
  const expr = store.query.expr;
  const count = expr?.itemList?.length ?? 0;
  if (!store.isAdvancedOpen) {
    if (!count) return null;
    const said = exprText(toJS(expr));
    return (
      <Box sx={{ px: 1.5, pb: 0.75, display: 'flex', alignItems: 'center', gap: 1, minWidth: 0 }}>
        <FilterListOutlined sx={{ fontSize: 16, color: 'text.secondary', flex: 'none' }} />
        <Typography variant="body2" sx={{ fontSize: 12.5, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }} title={said}>
          <Box component="span" sx={{ color: 'text.secondary' }}>{t('Conditions')}: </Box>{said || t('none filled in yet')}
        </Typography>
        <Button size="small" onClick={() => { store.isAdvancedOpen = true; }} sx={{ textTransform: 'none', flex: 'none', minWidth: 0 }}>{t('Edit')}</Button>
        <Button size="small" color="inherit" onClick={() => queryChange({ expr: null })} sx={{ textTransform: 'none', flex: 'none', minWidth: 0 }}>{t('Clear')}</Button>
      </Box>
    );
  }
  return (
    <Box sx={{ mx: 1.25, mb: 1, px: 1.25, py: 1, border: 1, borderColor: 'divider', borderRadius: 1.5, bgcolor: 'background.default', maxHeight: '38vh', overflowY: 'auto', overscrollBehaviorY: 'contain' }}>
      <LogicEditor value={logicEditStart(toJS(expr))} onChange={(next) => queryChange({ expr: next })}
        leafNew={() => leafOfField('name')} leafAddLabel={t('Condition')}
        emptyText={t('No condition: the words alone decide.')}
        renderLeaf={({ leaf, onChange, onRemove }) => <LeafRow leaf={leaf} onChange={onChange} onRemove={onRemove} />}
        topAction={count ? <Button size="small" color="inherit" onClick={() => queryChange({ expr: null })} sx={{ textTransform: 'none' }}>{t('Clear all')}</Button> : null} />
    </Box>
  );
});
