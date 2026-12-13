// How the words typed are read (doc/fsch_core.md#a-query): a table of what can be typed and what it
// finds, each with an example.
import { observer } from 'mobx-react-lite';
import Box from '@mui/material/Box';
import Typography from '@mui/material/Typography';
import { DetailDialog } from '@wwf971/react-comp-misc/mui';
import { t } from '../i18n.js';
import { store } from '../store.js';

const ROW_LIST = [
  ['report 2026', 'Both words, in any order: a space is AND.'],
  ['"annual report"', 'The words together, the space kept.'],
  ['jpg|png   jpg | png', 'Either word.'],
  ['!draft', 'Not this word.'],
  ['*.pdf   IMG_????.jpg', 'Wildcards: * any run of characters, ? one; the whole name must match.'],
  ['photos/2026   docs\\a', 'A word holding / or \\ is looked for in the whole path.'],
  ['ext:pdf;docx', 'Files of these extensions.'],
  ['file:   folder:', 'Files only, folders only (file:report: files whose name holds report).'],
  ['name:abc   path:abc', 'A word looked for in the name, or in the whole path, whatever is chosen beside the search.'],
  ['regex:^IMG_\\d+', 'A regular expression, without turning them on for every word.'],
];

export const SyntaxDialog = observer(function SyntaxDialog() {
  return (
    <DetailDialog title={t('How words are read')} onClose={() => { store.dialog = null; }} width="md">
      <Box sx={{ overflowY: 'auto', flex: 1, minHeight: 0 }}>
        <Box component="table" sx={{ borderCollapse: 'collapse', width: '100%', fontSize: 13, '& td': { borderBottom: 1, borderColor: 'divider', py: 0.75, px: 1, verticalAlign: 'top' } }}>
          <tbody>
            {ROW_LIST.map(([typed, said]) => (
              <tr key={typed}>
                <Box component="td" sx={{ width: 240, fontWeight: 600, whiteSpace: 'pre' }}>{typed}</Box>
                <td>{t(said)}</td>
              </tr>
            ))}
          </tbody>
        </Box>
        <Typography variant="body2" color="text.secondary" sx={{ mt: 1.5 }}>
          {t('With regular expressions on (.* beside the search), every word is one, still joined by spaces: write \\s or quotes for a space. Case is ignored unless Aa is on. The conditions (beside the search) say what words cannot: a size, a date, a folder, groups of all of, any of and not.')}
        </Typography>
      </Box>
    </DetailDialog>
  );
});
