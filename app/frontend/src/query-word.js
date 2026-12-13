// A query and its conditions said in words (doc/fsch_impl_ui.md#a-query-in-words): the label of a recent
// query, the line of the conditions while their panel is closed, the versions of a bookmark compared.
import { logicText } from '@wwf971/react-comp-misc/mui/logic-expr.js';
import { t } from './i18n.js';

// the fields of a condition, its ways of comparing, and the words of each (QueryPanel draws them)
export const FIELD_LIST = [
  { id: 'name', label: 'Name' }, { id: 'path', label: 'Path' }, { id: 'folder', label: 'Folder' }, { id: 'ext', label: 'Extension' },
  { id: 'kind', label: 'Kind' }, { id: 'size', label: 'Size' }, { id: 'modified', label: 'Date modified' }, { id: 'under', label: 'In the folder' },
];
export const TEXT_OP_LIST = [
  { id: 'contains', label: 'contains' }, { id: 'is', label: 'is' }, { id: 'startsWith', label: 'starts with' }, { id: 'endsWith', label: 'ends with' },
  { id: 'wildcard', label: 'matches the wildcards' }, { id: 'regex', label: 'matches the regular expression' },
];
export const SIZE_OP_LIST = ['>', '>=', '<', '<=', '='];
export const SIZE_UNIT_LIST = ['B', 'KB', 'MB', 'GB', 'TB'];
export const TIME_OP_LIST = [{ id: 'within', label: 'within the last' }, { id: 'after', label: 'after' }, { id: 'before', label: 'before' }];
export const TIME_UNIT_LIST = [{ id: 'hour', label: 'hours' }, { id: 'day', label: 'days' }, { id: 'week', label: 'weeks' }, { id: 'month', label: 'months' }, { id: 'year', label: 'years' }];

const labelOf = (list, id) => t(list.find((one) => one.id === id)?.label ?? id);

// a condition in words: name contains "draft"
export function leafText(leaf) {
  const field = labelOf(FIELD_LIST, leaf.field).toLowerCase();
  switch (leaf.field) {
    case 'name': case 'path': case 'folder':
      return `${field} ${labelOf(TEXT_OP_LIST, leaf.op ?? 'contains')} "${leaf.value ?? ''}"${leaf.isCase ? ` (${t('case')})` : ''}`;
    case 'ext':
      return t('extension is {list}', { list: leaf.value ?? '' });
    case 'kind':
      return leaf.value === 'folder' ? t('folders') : t('files');
    case 'size':
      return `${field} ${leaf.op ?? '>'} ${leaf.amount ?? ''} ${leaf.unit ?? 'MB'}`;
    case 'modified':
      return leaf.op === 'within' ? `${field} ${labelOf(TIME_OP_LIST, 'within')} ${leaf.amount ?? ''} ${labelOf(TIME_UNIT_LIST, leaf.unit ?? 'day')}` : `${field} ${labelOf(TIME_OP_LIST, leaf.op)} ${leaf.value ?? ''}`;
    case 'under':
      return leaf.isDeep === false ? t('directly in {path}', { path: leaf.value ?? '' }) : t('in {path}', { path: leaf.value ?? '' });
    default:
      return '';
  }
}

export const LOGIC_WORD = { and: 'and', or: 'or', not: 'not ({text})' };
export const exprText = (expr) => logicText(expr, leafText, { word: (text) => t(text) });

// what a query is called where it is shown small (a recent query's chip)
export function queryLabel(query) {
  const partList = [];
  if (query?.text?.trim()) partList.push(query.text.trim());
  if (query?.kind === 'file') partList.push(t('files'));
  if (query?.kind === 'folder') partList.push(t('folders'));
  const conditions = query?.expr ? exprText(query.expr) : '';
  if (conditions) partList.push(conditions);
  return partList.join(' · ') || t('Everything indexed');
}

// a query as lines of text (two versions of a bookmark compared line by line)
export function queryLineList(query) {
  return [
    `${t('Words')}: ${query?.text ?? ''}`,
    `${t('Match')}: ${query?.target === 'path' ? t('Path') : t('Name')}`,
    `${t('Show')}: ${query?.kind === 'file' ? t('Files') : query?.kind === 'folder' ? t('Folders') : t('All')}`,
    `${t('Match case')}: ${query?.isCase ? t('yes') : t('no')}`,
    `${t('Regular expressions')}: ${query?.isRegex ? t('yes') : t('no')}`,
    `${t('Conditions')}: ${query?.expr ? exprText(query.expr) || '-' : '-'}`,
  ];
}
